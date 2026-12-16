use std::{convert::Infallible, net::SocketAddr, time::Duration};

use axum::{
    Router,
    extract::State,
    response::{
        Html,
        sse::{Event, KeepAlive, Sse},
    },
    routing::get,
};
use tokio::sync::watch;
use tokio_stream::{Stream, StreamExt, wrappers::WatchStream};

const TICK_RATE_HZ: u64 = 60;
const DEGREES_PER_TICK: u64 = 10;
const DATASTAR_CDN: &str =
    "https://cdn.jsdelivr.net/gh/starfederation/datastar@v1.0.5/bundles/datastar.js";

#[derive(Clone)]
struct AppState {
    angle_rx: watch::Receiver<u64>,
}

#[tokio::main]
async fn main() {
    let (angle_tx, angle_rx) = watch::channel(0_u64);

    // Backend owns the authoritative rotation state and advances it at 60 ticks/sec.
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(Duration::from_micros(1_000_000 / TICK_RATE_HZ));
        let mut angle = 0_u64;
        loop {
            interval.tick().await;
            angle += DEGREES_PER_TICK;
            let _ = angle_tx.send(angle);
        }
    });

    let app = Router::new()
        .route("/", get(index))
        .route("/stream", get(stream))
        .with_state(AppState { angle_rx });

    let addr = SocketAddr::from(([127, 0, 0, 1], 7001));
    let listener = tokio::net::TcpListener::bind(addr)
        .await
        .expect("failed to bind 127.0.0.1:7001");
    println!("Listening on http://{addr}");

    axum::serve(listener, app).await.expect("server error");
}

/// Renders the morphable stage container as a single-line HTML fragment for Datastar.
fn render_stage(angle_deg: u64) -> String {
    format!(
        r#"<main id="stage"><div id="square" style="transform: rotate({angle_deg}deg);"></div></main>"#
    )
}

async fn index(State(state): State<AppState>) -> Html<String> {
    let angle = *state.angle_rx.borrow();
    let stage = render_stage(angle);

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
    }}
    #stage {{
      min-height: 100vh;
      display: grid;
      place-items: center;
    }}
    #square {{
      width: 140px;
      height: 140px;
      background: #38bdf8;
      border-radius: 12px;
      box-shadow: 0 12px 32px rgba(56, 189, 248, 0.35);
      transition: transform calc(1000ms / 60) linear;
      will-change: transform;
    }}
  </style>
</head>
<body data-init="@get('/stream')">
  {stage}
</body>
</html>
"#
    ))
}

async fn stream(
    State(state): State<AppState>,
) -> Sse<impl Stream<Item = Result<Event, Infallible>>> {
    let stream = WatchStream::new(state.angle_rx).map(|angle| {
        let html = render_stage(angle);
        let event = Event::default()
            .event("datastar-patch-elements")
            .data(format!("elements {html}"));
        Ok(event)
    });

    Sse::new(stream).keep_alive(KeepAlive::default())
}
