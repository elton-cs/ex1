use std::{
    convert::Infallible,
    net::SocketAddr,
    sync::{Arc, Mutex},
    time::Duration,
};

use axum::{
    Router,
    extract::{Path, State},
    http::StatusCode,
    response::{
        Html,
        sse::{Event, KeepAlive, Sse},
    },
    routing::{get, post},
};
use tokio::sync::watch;
use tokio_stream::{Stream, StreamExt, wrappers::WatchStream};

const TICK_RATE_HZ: u64 = 30;
const DEGREES_PER_TICK: u64 = 10;
const MOVE_PX_PER_TICK: f64 = 72.0;
const SQUARE_SIZE_PX: f64 = 140.0;
const BORDER_PX: u32 = 4;
const DATASTAR_CDN: &str =
    "https://cdn.jsdelivr.net/gh/starfederation/datastar@v1.0.5/bundles/datastar.js";

#[derive(Clone, Copy, Debug, PartialEq)]
struct SquareState {
    angle_deg: u64,
    x: f64,
    y: f64,
}

#[derive(Clone, Copy, Debug)]
struct Viewport {
    width: f64,
    height: f64,
}

impl Default for Viewport {
    fn default() -> Self {
        Self {
            width: 800.0,
            height: 600.0,
        }
    }
}

impl SquareState {
    /// Clamps (x, y) so all four corners of the rotated square stay inside the box.
    fn clamp_to_box(&mut self, viewport: Viewport) {
        let rad = (self.angle_deg as f64).to_radians();
        let half_extent = (SQUARE_SIZE_PX * 0.5) * (rad.cos().abs() + rad.sin().abs());
        let max_x = (viewport.width * 0.5 - half_extent).max(0.0);
        let max_y = (viewport.height * 0.5 - half_extent).max(0.0);

        self.x = self.x.clamp(-max_x, max_x);
        self.y = self.y.clamp(-max_y, max_y);
    }
}

#[derive(Default, Debug)]
struct HeldKeys {
    w: bool,
    a: bool,
    s: bool,
    d: bool,
}

impl HeldKeys {
    fn set(&mut self, key: &str, pressed: bool) -> bool {
        match key {
            "w" => self.w = pressed,
            "a" => self.a = pressed,
            "s" => self.s = pressed,
            "d" => self.d = pressed,
            _ => return false,
        }
        true
    }

    fn clear(&mut self) {
        *self = Self::default();
    }

    /// Returns a unit-length (or zero) movement vector supporting cardinal and diagonal input.
    fn direction(&self) -> (f64, f64) {
        let dx = (self.d as i32 - self.a as i32) as f64;
        let dy = (self.s as i32 - self.w as i32) as f64;
        let len = (dx * dx + dy * dy).sqrt();
        if len > 0.0 {
            (dx / len, dy / len)
        } else {
            (0.0, 0.0)
        }
    }
}

#[derive(Clone)]
struct AppState {
    state_tx: watch::Sender<SquareState>,
    held_keys: Arc<Mutex<HeldKeys>>,
    viewport: Arc<Mutex<Viewport>>,
}

#[tokio::main]
async fn main() {
    let (state_tx, _) = watch::channel(SquareState {
        angle_deg: 0,
        x: 0.0,
        y: 0.0,
    });
    let held_keys = Arc::new(Mutex::new(HeldKeys::default()));
    let viewport = Arc::new(Mutex::new(Viewport::default()));

    // Backend owns the authoritative square state and advances rotation + movement at 30 ticks/sec.
    let ticker_tx = state_tx.clone();
    let ticker_keys = Arc::clone(&held_keys);
    let ticker_viewport = Arc::clone(&viewport);
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(Duration::from_micros(1_000_000 / TICK_RATE_HZ));
        loop {
            interval.tick().await;
            let (dx, dy) = ticker_keys
                .lock()
                .expect("held_keys mutex poisoned")
                .direction();
            let current_viewport = *ticker_viewport.lock().expect("viewport mutex poisoned");

            ticker_tx.send_modify(|s| {
                s.angle_deg += DEGREES_PER_TICK;
                s.x += dx * MOVE_PX_PER_TICK;
                s.y += dy * MOVE_PX_PER_TICK;
                s.clamp_to_box(current_viewport);
            });
        }
    });

    let app = Router::new()
        .route("/", get(index))
        .route("/stream", get(stream))
        .route("/input/{key}/{action}", post(handle_key_input))
        .route("/input/clear", post(clear_inputs))
        .route("/viewport/{width}/{height}", post(update_viewport))
        .with_state(AppState {
            state_tx,
            held_keys,
            viewport,
        });

    let addr = SocketAddr::from(([127, 0, 0, 1], 7001));
    let listener = tokio::net::TcpListener::bind(addr)
        .await
        .expect("failed to bind 127.0.0.1:7001");
    println!("Listening on http://{addr}");

    axum::serve(listener, app).await.expect("server error");
}

/// Renders the morphable stage container as a single-line HTML fragment for Datastar.
fn render_stage(s: SquareState) -> String {
    format!(
        r#"<main id="stage"><div id="square" style="transform: translate({:.2}px, {:.2}px) rotate({}deg);"></div></main>"#,
        s.x, s.y, s.angle_deg
    )
}

async fn index(State(state): State<AppState>) -> Html<String> {
    let current = *state.state_tx.borrow();
    let stage = render_stage(current);

    Html(format!(
        r#"<!DOCTYPE html>
<html lang="en">
<head>
  <meta charset="utf-8" />
  <meta name="viewport" content="width=device-width, initial-scale=1.0" />
  <title>Datastar + Axum Rotating Square</title>
  <script type="module" src="{DATASTAR_CDN}"></script>
  <style>
    * {{
      box-sizing: border-box;
    }}
    html, body {{
      margin: 0;
      height: 100%;
      background: #0f172a;
      overflow: hidden;
    }}
    #stage {{
      width: 100vw;
      height: 100vh;
      border: {BORDER_PX}px solid #475569;
      background: #0b1120;
      display: grid;
      place-items: center;
      overflow: hidden;
    }}
    #square {{
      width: {SQUARE_SIZE_PX}px;
      height: {SQUARE_SIZE_PX}px;
      background: #38bdf8;
      border-radius: 12px;
      box-shadow: 0 12px 32px rgba(56, 189, 248, 0.35);
      transition: transform calc(1000ms / {TICK_RATE_HZ}) linear;
      will-change: transform;
    }}
  </style>
</head>
<body
  data-init="@post('/viewport/' + document.getElementById('stage').clientWidth + '/' + document.getElementById('stage').clientHeight); @get('/stream')"
  data-on:resize__window="@post('/viewport/' + document.getElementById('stage').clientWidth + '/' + document.getElementById('stage').clientHeight)"
  data-on:keydown__window="!evt.repeat && ['w','a','s','d'].includes(evt.key.toLowerCase()) && @post('/input/' + evt.key.toLowerCase() + '/down')"
  data-on:keyup__window="['w','a','s','d'].includes(evt.key.toLowerCase()) && @post('/input/' + evt.key.toLowerCase() + '/up')"
  data-on:blur__window="@post('/input/clear')"
>
  {stage}
</body>
</html>
"#
    ))
}

async fn update_viewport(
    Path((width, height)): Path<(f64, f64)>,
    State(state): State<AppState>,
) -> StatusCode {
    if !width.is_finite() || !height.is_finite() || width <= 0.0 || height <= 0.0 {
        return StatusCode::BAD_REQUEST;
    }

    let new_viewport = Viewport { width, height };
    *state.viewport.lock().expect("viewport mutex poisoned") = new_viewport;
    state
        .state_tx
        .send_modify(|s| s.clamp_to_box(new_viewport));

    StatusCode::NO_CONTENT
}

async fn handle_key_input(
    Path((key, action)): Path<(String, String)>,
    State(state): State<AppState>,
) -> StatusCode {
    let pressed = match action.as_str() {
        "down" => true,
        "up" => false,
        _ => return StatusCode::BAD_REQUEST,
    };

    let valid = state
        .held_keys
        .lock()
        .expect("held_keys mutex poisoned")
        .set(&key, pressed);

    if valid {
        StatusCode::NO_CONTENT
    } else {
        StatusCode::BAD_REQUEST
    }
}

async fn clear_inputs(State(state): State<AppState>) -> StatusCode {
    state
        .held_keys
        .lock()
        .expect("held_keys mutex poisoned")
        .clear();
    StatusCode::NO_CONTENT
}

async fn stream(
    State(state): State<AppState>,
) -> Sse<impl Stream<Item = Result<Event, Infallible>>> {
    let stream = WatchStream::new(state.state_tx.subscribe()).map(|s| {
        let html = render_stage(s);
        let event = Event::default()
            .event("datastar-patch-elements")
            .data(format!("elements {html}"));
        Ok(event)
    });

    Sse::new(stream).keep_alive(KeepAlive::default())
}
