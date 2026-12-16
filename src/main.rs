use std::{
    collections::HashMap,
    convert::Infallible,
    net::SocketAddr,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

use async_compression::{Level, tokio::write::BrotliEncoder};
use axum::{
    Router,
    body::Body,
    extract::{Path, State},
    http::{HeaderMap, StatusCode, header},
    response::{
        Html, IntoResponse, Response,
        sse::{Event, KeepAlive, Sse},
    },
    routing::{get, post},
};
use bytes::Bytes;
use tokio::io::AsyncWriteExt;
use tokio::sync::{mpsc, watch};
use tokio_stream::{
    StreamExt,
    wrappers::{ReceiverStream, WatchStream},
};
use tower_http::compression::CompressionLayer;

const TICK_RATE_HZ: u64 = 30;
const VIRTUAL_WIDTH: f64 = 1280.0;
const VIRTUAL_HEIGHT: f64 = 720.0;
const BORDER_PX: f64 = 4.0;
const HALF_W: f64 = (VIRTUAL_WIDTH - BORDER_PX * 2.0) * 0.5;
const HALF_H: f64 = (VIRTUAL_HEIGHT - BORDER_PX * 2.0) * 0.5;

const MAX_PLAYERS: usize = 4;
const PLAYER_WIDTH: f64 = 44.0;
const PLAYER_HEIGHT: f64 = 36.0;
const PLAYER_SPEED: f64 = 11.0;
const PLAYER_Y: f64 = HALF_H - 52.0;
const FIRE_COOLDOWN_TICKS: u32 = 6;
const INVULN_TICKS: u32 = 45;

const INVADER_ROWS: usize = 3;
const INVADER_COLS: usize = 8;
const INVADER_WIDTH: f64 = 44.0;
const INVADER_HEIGHT: f64 = 32.0;
const INVADER_SPACING_X: f64 = 88.0;
const INVADER_SPACING_Y: f64 = 56.0;

const BULLET_WIDTH: f64 = 8.0;
const BULLET_HEIGHT: f64 = 20.0;
const PLAYER_BULLET_SPEED: f64 = 20.0;
const ENEMY_BULLET_SPEED: f64 = 9.5;

const DATASTAR_CDN: &str =
    "https://cdn.jsdelivr.net/gh/starfederation/datastar@v1.0.5/bundles/datastar.js";

const PLAYER_COLORS: [&str; MAX_PLAYERS] = ["#38bdf8", "#34d399", "#fbbf24", "#fb7185"];
const PLAYER_SPAWN_X: [f64; MAX_PLAYERS] = [-360.0, -120.0, 120.0, 360.0];

static NEXT_CLIENT_ID: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Copy, Default, Debug)]
struct PlayerInput {
    left: bool,
    right: bool,
    up: bool,
    down: bool,
    shoot: bool,
}

impl PlayerInput {
    fn set(&mut self, key: &str, pressed: bool) -> bool {
        match key {
            "a" | "arrowleft" => self.left = pressed,
            "d" | "arrowright" => self.right = pressed,
            "w" | "arrowup" => self.up = pressed,
            "s" | "arrowdown" => self.down = pressed,
            "space" => self.shoot = pressed,
            _ => return false,
        }
        true
    }

    fn direction(&self) -> (f64, f64) {
        let dx = (self.right as i32 - self.left as i32) as f64;
        let dy = (self.down as i32 - self.up as i32) as f64;
        let len = (dx * dx + dy * dy).sqrt();
        if len > 0.0 {
            (dx / len, dy / len)
        } else {
            (0.0, 0.0)
        }
    }
}

#[derive(Clone, Debug)]
struct Player {
    slot: usize, // 0..4
    client_id: u64,
    x: f64,
    y: f64,
    lives: u8,
    cooldown: u32,
    invuln: u32,
    input: PlayerInput,
}

#[derive(Clone, Debug)]
struct Invader {
    id: String,
    row: usize,
    x: f64,
    y: f64,
}

#[derive(Clone, Debug)]
struct Bullet {
    id: u64,
    x: f64,
    y: f64,
    dy: f64,
    from_player: bool,
    owner_slot: usize,
}

#[derive(Clone, Debug)]
struct GameState {
    players: Vec<Player>,
    invaders: Vec<Invader>,
    bullets: Vec<Bullet>,
    invader_dir: f64,
    wave: u32,
    score: u32,
    game_over: bool,
    tick: u64,
    next_bullet_id: u64,
    rng_state: u64,
}

impl GameState {
    fn new() -> Self {
        let mut state = Self {
            players: Vec::new(),
            invaders: Vec::new(),
            bullets: Vec::new(),
            invader_dir: 1.0,
            wave: 1,
            score: 0,
            game_over: false,
            tick: 0,
            next_bullet_id: 1,
            rng_state: 0x9E37_79B9_7F4A_7C15,
        };
        state.spawn_wave(1);
        state
    }

    fn next_rand(&mut self) -> u64 {
        // xorshift64* for deterministic lightweight enemy fire selection
        let mut x = self.rng_state;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.rng_state = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    fn spawn_wave(&mut self, wave: u32) {
        self.wave = wave;
        self.invaders.clear();
        self.bullets.clear();
        self.invader_dir = 1.0;

        let start_x = -((INVADER_COLS as f64 - 1.0) * INVADER_SPACING_X) * 0.5;
        let start_y = -HALF_H + 110.0;

        for row in 0..INVADER_ROWS {
            for col in 0..INVADER_COLS {
                self.invaders.push(Invader {
                    id: format!("inv-{wave}-{row}-{col}"),
                    row,
                    x: start_x + col as f64 * INVADER_SPACING_X,
                    y: start_y + row as f64 * INVADER_SPACING_Y,
                });
            }
        }
    }

    fn reset_game(&mut self) {
        self.score = 0;
        self.game_over = false;
        for p in &mut self.players {
            p.x = PLAYER_SPAWN_X[p.slot];
            p.y = PLAYER_Y;
            p.lives = 3;
            p.cooldown = 0;
            p.invuln = 0;
        }
        self.spawn_wave(1);
    }

    fn add_player(&mut self, client_id: u64) -> Option<usize> {
        if let Some(existing) = self.players.iter().find(|p| p.client_id == client_id) {
            return Some(existing.slot);
        }
        let used: [bool; MAX_PLAYERS] = {
            let mut arr = [false; MAX_PLAYERS];
            for p in &self.players {
                arr[p.slot] = true;
            }
            arr
        };
        let slot = used.iter().position(|&u| !u)?;
        self.players.push(Player {
            slot,
            client_id,
            x: PLAYER_SPAWN_X[slot],
            y: PLAYER_Y,
            lives: 3,
            cooldown: 0,
            invuln: 0,
            input: PlayerInput::default(),
        });
        self.players.sort_by_key(|p| p.slot);
        Some(slot)
    }

    fn remove_player(&mut self, client_id: u64) {
        self.players.retain(|p| p.client_id != client_id);
    }

    fn step(&mut self) {
        self.tick += 1;
        if self.game_over || self.players.is_empty() {
            return;
        }

        // 1. Update players (movement + shooting)
        let mut new_bullets = Vec::new();
        for p in &mut self.players {
            if p.lives == 0 {
                continue;
            }
            if p.cooldown > 0 {
                p.cooldown -= 1;
            }
            if p.invuln > 0 {
                p.invuln -= 1;
            }
            let (dx, dy) = p.input.direction();
            p.x = (p.x + dx * PLAYER_SPEED).clamp(
                -HALF_W + PLAYER_WIDTH * 0.5 + 8.0,
                HALF_W - PLAYER_WIDTH * 0.5 - 8.0,
            );
            p.y = (p.y + dy * PLAYER_SPEED).clamp(
                40.0,
                HALF_H - PLAYER_HEIGHT * 0.5 - 12.0,
            );

            if p.input.shoot && p.cooldown == 0 {
                p.cooldown = FIRE_COOLDOWN_TICKS;
                let id = self.next_bullet_id;
                self.next_bullet_id += 1;
                new_bullets.push(Bullet {
                    id,
                    x: p.x,
                    y: p.y - PLAYER_HEIGHT * 0.5 - 8.0,
                    dy: -PLAYER_BULLET_SPEED,
                    from_player: true,
                    owner_slot: p.slot,
                });
            }
        }
        self.bullets.extend(new_bullets);

        // 2. Move invaders horizontally; drop and reverse at walls
        let total = (INVADER_ROWS * INVADER_COLS) as f64;
        let remaining = self.invaders.len().max(1) as f64;
        let speed_boost = 1.0 + (total - remaining) / total * 1.8;
        let wave_speed = (2.0 + (self.wave as f64 - 1.0) * 0.6) * speed_boost;

        let mut hit_edge = false;
        for inv in &mut self.invaders {
            inv.x += self.invader_dir * wave_speed;
            if inv.x.abs() > HALF_W - INVADER_WIDTH * 0.5 - 16.0 {
                hit_edge = true;
            }
        }
        if hit_edge {
            self.invader_dir = -self.invader_dir;
            for inv in &mut self.invaders {
                inv.x = inv.x.clamp(
                    -HALF_W + INVADER_WIDTH * 0.5 + 16.0,
                    HALF_W - INVADER_WIDTH * 0.5 - 16.0,
                );
                inv.y += 22.0;
                if inv.y + INVADER_HEIGHT * 0.5 >= PLAYER_Y - PLAYER_HEIGHT * 0.5 {
                    self.game_over = true;
                }
            }
        }

        // 3. Periodic enemy fire from a random living invader
        let fire_interval = (24_u64.saturating_sub(self.wave as u64 * 2)).max(8);
        if !self.invaders.is_empty() && self.tick % fire_interval == 0 {
            let idx = (self.next_rand() as usize) % self.invaders.len();
            let shooter = &self.invaders[idx];
            let id = self.next_bullet_id;
            self.next_bullet_id += 1;
            self.bullets.push(Bullet {
                id,
                x: shooter.x,
                y: shooter.y + INVADER_HEIGHT * 0.5 + 6.0,
                dy: ENEMY_BULLET_SPEED,
                from_player: false,
                owner_slot: 0,
            });
        }

        // 4. Move bullets and resolve collisions
        for b in &mut self.bullets {
            b.y += b.dy;
        }

        let mut dead_bullets = vec![false; self.bullets.len()];
        let mut dead_invaders = vec![false; self.invaders.len()];

        for (bi, b) in self.bullets.iter().enumerate() {
            if b.y < -HALF_H - 20.0 || b.y > HALF_H + 20.0 {
                dead_bullets[bi] = true;
                continue;
            }
            if b.from_player {
                for (ii, inv) in self.invaders.iter().enumerate() {
                    if dead_invaders[ii] {
                        continue;
                    }
                    if (b.x - inv.x).abs() < (INVADER_WIDTH + BULLET_WIDTH) * 0.5
                        && (b.y - inv.y).abs() < (INVADER_HEIGHT + BULLET_HEIGHT) * 0.5
                    {
                        dead_bullets[bi] = true;
                        dead_invaders[ii] = true;
                        self.score += (3 - inv.row as u32) * 10 + 10;
                        break;
                    }
                }
            } else {
                for p in &mut self.players {
                    if p.lives == 0 || p.invuln > 0 {
                        continue;
                    }
                    if (b.x - p.x).abs() < (PLAYER_WIDTH + BULLET_WIDTH) * 0.5
                        && (b.y - p.y).abs() < (PLAYER_HEIGHT + BULLET_HEIGHT) * 0.5
                    {
                        dead_bullets[bi] = true;
                        p.lives -= 1;
                        p.invuln = INVULN_TICKS;
                        break;
                    }
                }
            }
        }

        let mut bi = 0;
        self.bullets.retain(|_| {
            let keep = !dead_bullets[bi];
            bi += 1;
            keep
        });
        let mut ii = 0;
        self.invaders.retain(|_| {
            let keep = !dead_invaders[ii];
            ii += 1;
            keep
        });

        // 5. Check wave clear or all players defeated
        if self.players.iter().all(|p| p.lives == 0) {
            self.game_over = true;
        } else if self.invaders.is_empty() {
            let next_wave = self.wave + 1;
            self.spawn_wave(next_wave);
        }
    }
}

#[derive(Clone)]
struct AppState {
    game: Arc<Mutex<GameState>>,
    html_tx: watch::Sender<Arc<String>>,
    /// Maps client_id -> active slot (for cleanup on disconnect)
    active_clients: Arc<Mutex<HashMap<u64, usize>>>,
}

#[tokio::main]
async fn main() {
    let initial = GameState::new();
    let initial_html = Arc::new(render_stage(&initial));
    let game = Arc::new(Mutex::new(initial));
    let (html_tx, _) = watch::channel(initial_html);
    let active_clients = Arc::new(Mutex::new(HashMap::new()));

    // Authoritative 30 Hz game loop
    let loop_game = Arc::clone(&game);
    let loop_tx = html_tx.clone();
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(Duration::from_micros(1_000_000 / TICK_RATE_HZ));
        loop {
            interval.tick().await;
            let rendered = {
                let mut g = loop_game.lock().expect("game mutex poisoned");
                g.step();
                render_stage(&g)
            };
            let _ = loop_tx.send(Arc::new(rendered));
        }
    });

    let app = Router::new()
        .route("/", get(index))
        .route("/stream/{pid}", get(stream))
        .route("/input/{pid}/{key}/{action}", post(handle_key_input))
        .route("/input/{pid}/clear", post(clear_inputs))
        .route("/restart", post(restart_game))
        .layer(CompressionLayer::new())
        .with_state(AppState {
            game,
            html_tx,
            active_clients,
        });

    let addr = SocketAddr::from(([0, 0, 0, 0], 7001));
    let listener = tokio::net::TcpListener::bind(addr)
        .await
        .expect("failed to bind 0.0.0.0:7001");
    println!("Listening on http://{addr}");

    axum::serve(listener, app).await.expect("server error");
}

/// Renders the entire 16:9 game stage as a single-line HTML fragment for Datastar fat morph.
fn render_stage(g: &GameState) -> String {
    let mut out = String::with_capacity(4096);
    out.push_str(r#"<main id="stage">"#);

    // HUD
    let alive_players = g.players.iter().filter(|p| p.lives > 0).count();
    out.push_str(&format!(
        r#"<header id="hud"><span>SCORE: {}</span><span>WAVE: {}</span><span>PLAYERS: {}/{} (ALIVE: {})</span><span class="hint">WASD/ARROWS: MOVE &bull; SPACE: SHOOT &bull; R: RESTART</span></header>"#,
        g.score, g.wave, g.players.len(), MAX_PLAYERS, alive_players
    ));

    // Invaders
    for inv in &g.invaders {
        let row_class = match inv.row {
            0 => "inv-top",
            1 => "inv-mid",
            _ => "inv-bot",
        };
        out.push_str(&format!(
            r#"<div id="{}" class="invader {}" style="transform: translate({:.1}px, {:.1}px);"></div>"#,
            inv.id, row_class, inv.x, inv.y
        ));
    }

    // Bullets
    for b in &g.bullets {
        let cls = if b.from_player {
            format!("bullet p-bullet p{}", b.owner_slot + 1)
        } else {
            "bullet e-bullet".to_string()
        };
        out.push_str(&format!(
            r#"<div id="b-{}" class="{}" style="transform: translate({:.1}px, {:.1}px);"></div>"#,
            b.id, cls, b.x, b.y
        ));
    }

    // Players
    for p in &g.players {
        let dead_cls = if p.lives == 0 {
            " dead"
        } else if p.invuln > 0 && (p.invuln / 3) % 2 == 1 {
            " blink"
        } else {
            ""
        };
        out.push_str(&format!(
            r#"<div id="player-{}" class="ship p{}{}" style="transform: translate({:.1}px, {:.1}px);"><span>P{} ({})</span></div>"#,
            p.slot + 1,
            p.slot + 1,
            dead_cls,
            p.x,
            p.y,
            p.slot + 1,
            p.lives
        ));
    }

    // Overlay for Game Over or Waiting for Players
    if g.game_over {
        out.push_str(&format!(
            r#"<div id="overlay"><h1>GAME OVER</h1><p>FINAL SCORE: {} &bull; WAVE {}</p><button data-on:click="@post('/restart')">PLAY AGAIN (R)</button></div>"#,
            g.score, g.wave
        ));
    } else if g.players.is_empty() {
        out.push_str(r#"<div id="overlay"><p>JOINING SQUADRON...</p></div>"#);
    }

    out.push_str("</main>");
    out
}

async fn index(State(state): State<AppState>) -> Html<String> {
    let pid = NEXT_CLIENT_ID.fetch_add(1, Ordering::Relaxed);
    let stage = {
        let g = state.game.lock().expect("game mutex poisoned");
        render_stage(&g)
    };

    Html(format!(
        r#"<!DOCTYPE html>
<html lang="en">
<head>
  <meta charset="utf-8" />
  <meta name="viewport" content="width=device-width, initial-scale=1.0" />
  <title>Co-op Space Invaders (Up to 4 Players) - Datastar + Axum</title>
  <script type="module" src="{DATASTAR_CDN}"></script>
  <style>
    * {{ box-sizing: border-box; }}
    html, body {{
      margin: 0;
      width: 100vw;
      height: 100vh;
      background: #020617;
      overflow: hidden;
      font-family: ui-monospace, SFMono-Regular, Menlo, Monaco, Consolas, monospace;
      color: #e2e8f0;
    }}
    #stage {{
      position: fixed;
      left: 50%;
      top: 50%;
      width: {VIRTUAL_WIDTH}px;
      height: {VIRTUAL_HEIGHT}px;
      border: {BORDER_PX}px solid #334155;
      background: radial-gradient(circle at 50% 30%, #0f172a 0%, #020617 100%);
      display: grid;
      place-items: center;
      overflow: hidden;
      transform: translate(-50%, -50%) scale(var(--scale, 1));
      transform-origin: center;
    }}
    #hud {{
      position: absolute;
      top: 0;
      left: 0;
      right: 0;
      height: 44px;
      padding: 0 20px;
      display: flex;
      align-items: center;
      justify-content: space-between;
      background: rgba(15, 23, 42, 0.85);
      border-bottom: 1px solid #1e293b;
      font-size: 14px;
      font-weight: 700;
      letter-spacing: 0.05em;
      z-index: 10;
    }}
    #hud .hint {{
      color: #94a3b8;
      font-weight: 500;
      font-size: 12px;
    }}
    .invader, .bullet, .ship {{
      position: absolute;
      transition: transform calc(1000ms / {TICK_RATE_HZ}) linear;
      will-change: transform;
    }}
    .invader {{
      width: {INVADER_WIDTH}px;
      height: {INVADER_HEIGHT}px;
      border-radius: 6px 6px 2px 2px;
      box-shadow: 0 0 12px rgba(255, 255, 255, 0.15);
    }}
    .inv-top {{ background: #f43f5e; border-bottom: 4px solid #be123c; }}
    .inv-mid {{ background: #a855f7; border-bottom: 4px solid #7e22ce; }}
    .inv-bot {{ background: #f97316; border-bottom: 4px solid #c2410c; }}
    .bullet {{
      width: {BULLET_WIDTH}px;
      height: {BULLET_HEIGHT}px;
      border-radius: 4px;
    }}
    .e-bullet {{
      background: #ef4444;
      box-shadow: 0 0 10px #ef4444;
    }}
    .p-bullet.p1 {{ background: {p1}; box-shadow: 0 0 10px {p1}; }}
    .p-bullet.p2 {{ background: {p2}; box-shadow: 0 0 10px {p2}; }}
    .p-bullet.p3 {{ background: {p3}; box-shadow: 0 0 10px {p3}; }}
    .p-bullet.p4 {{ background: {p4}; box-shadow: 0 0 10px {p4}; }}
    .ship {{
      width: {PLAYER_WIDTH}px;
      height: {PLAYER_HEIGHT}px;
      clip-path: polygon(50% 0%, 100% 100%, 75% 85%, 25% 85%, 0% 100%);
      display: grid;
      place-items: end center;
    }}
    .ship span {{
      position: relative;
      top: 20px;
      font-size: 11px;
      font-weight: 700;
      white-space: nowrap;
      text-shadow: 0 1px 3px #000;
    }}
    .ship.p1 {{ background: {p1}; color: {p1}; }}
    .ship.p2 {{ background: {p2}; color: {p2}; }}
    .ship.p3 {{ background: {p3}; color: {p3}; }}
    .ship.p4 {{ background: {p4}; color: {p4}; }}
    .ship.blink {{ opacity: 0.35; }}
    .ship.dead {{ opacity: 0.15; filter: grayscale(1); }}
    #overlay {{
      position: absolute;
      inset: 0;
      display: grid;
      place-content: center;
      text-align: center;
      gap: 12px;
      background: rgba(2, 6, 23, 0.72);
      z-index: 20;
    }}
    #overlay h1 {{
      margin: 0;
      font-size: 48px;
      color: #f43f5e;
      letter-spacing: 0.12em;
    }}
    #overlay button {{
      justify-self: center;
      padding: 12px 24px;
      font: inherit;
      font-weight: 700;
      background: #38bdf8;
      color: #020617;
      border: none;
      border-radius: 6px;
      cursor: pointer;
    }}
  </style>
</head>
<body
  data-init="document.documentElement.style.setProperty('--scale', Math.min(window.innerWidth / {VIRTUAL_WIDTH}, window.innerHeight / {VIRTUAL_HEIGHT})); @get('/stream/{pid}')"
  data-on:resize__window="document.documentElement.style.setProperty('--scale', Math.min(window.innerWidth / {VIRTUAL_WIDTH}, window.innerHeight / {VIRTUAL_HEIGHT}))"
  data-on:keydown__window="!evt.repeat && ((k) => k === 'r' ? @post('/restart') : ['w','a','s','d','arrowup','arrowdown','arrowleft','arrowright',' '].includes(k) && (evt.preventDefault(), @post('/input/{pid}/' + (k === ' ' ? 'space' : k) + '/down')))(evt.key.toLowerCase())"
  data-on:keyup__window="((k) => ['w','a','s','d','arrowup','arrowdown','arrowleft','arrowright',' '].includes(k) && @post('/input/{pid}/' + (k === ' ' ? 'space' : k) + '/up'))(evt.key.toLowerCase())"
  data-on:blur__window="@post('/input/{pid}/clear')"
>
  {stage}
</body>
</html>
"#,
        p1 = PLAYER_COLORS[0],
        p2 = PLAYER_COLORS[1],
        p3 = PLAYER_COLORS[2],
        p4 = PLAYER_COLORS[3],
    ))
}

async fn handle_key_input(
    Path((pid, key, action)): Path<(u64, String, String)>,
    State(state): State<AppState>,
) -> StatusCode {
    let pressed = match action.as_str() {
        "down" => true,
        "up" => false,
        _ => return StatusCode::BAD_REQUEST,
    };

    let mut g = state.game.lock().expect("game mutex poisoned");
    if let Some(p) = g.players.iter_mut().find(|p| p.client_id == pid) {
        if p.input.set(&key, pressed) {
            return StatusCode::NO_CONTENT;
        }
        return StatusCode::BAD_REQUEST;
    }
    StatusCode::NO_CONTENT
}

async fn clear_inputs(Path(pid): Path<u64>, State(state): State<AppState>) -> StatusCode {
    let mut g = state.game.lock().expect("game mutex poisoned");
    if let Some(p) = g.players.iter_mut().find(|p| p.client_id == pid) {
        p.input = PlayerInput::default();
    }
    StatusCode::NO_CONTENT
}

async fn restart_game(State(state): State<AppState>) -> StatusCode {
    let mut g = state.game.lock().expect("game mutex poisoned");
    g.reset_game();
    StatusCode::NO_CONTENT
}

struct PlayerGuard {
    pid: u64,
    state: AppState,
}

impl Drop for PlayerGuard {
    fn drop(&mut self) {
        self.state
            .active_clients
            .lock()
            .expect("active_clients mutex poisoned")
            .remove(&self.pid);
        self.state
            .game
            .lock()
            .expect("game mutex poisoned")
            .remove_player(self.pid);
    }
}

async fn stream(
    Path(pid): Path<u64>,
    headers: HeaderMap,
    State(state): State<AppState>,
) -> Response {
    // Register player slot (if < 4 players active); spectators still receive the stream
    if let Some(slot) = state
        .game
        .lock()
        .expect("game mutex poisoned")
        .add_player(pid)
    {
        state
            .active_clients
            .lock()
            .expect("active_clients mutex poisoned")
            .insert(pid, slot);
    }

    let guard = PlayerGuard {
        pid,
        state: state.clone(),
    };

    let accepts_br = headers
        .get(header::ACCEPT_ENCODING)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.split(',').any(|enc| enc.trim() == "br"));

    if accepts_br {
        let (tx, rx) = mpsc::channel::<Result<Bytes, Infallible>>(16);
        let mut watch_rx = WatchStream::new(state.html_tx.subscribe());

        tokio::spawn(async move {
            let _guard = guard;
            let mut encoder = BrotliEncoder::with_quality(Vec::new(), Level::Fastest);
            while let Some(stage_html) = watch_rx.next().await {
                let frame = format!("event: datastar-patch-elements\ndata: elements {stage_html}\n\n");
                if encoder.write_all(frame.as_bytes()).await.is_err()
                    || encoder.flush().await.is_err()
                {
                    break;
                }
                let compressed = std::mem::take(encoder.get_mut());
                if !compressed.is_empty() && tx.send(Ok(Bytes::from(compressed))).await.is_err() {
                    break;
                }
            }
        });

        return Response::builder()
            .status(StatusCode::OK)
            .header(header::CONTENT_TYPE, "text/event-stream")
            .header(header::CACHE_CONTROL, "no-cache")
            .header(header::CONTENT_ENCODING, "br")
            .header(header::VARY, "accept-encoding")
            .body(Body::from_stream(ReceiverStream::new(rx)))
            .expect("valid SSE response");
    }

    let (tx, rx) = mpsc::channel::<Result<Event, Infallible>>(16);
    let mut watch_rx = WatchStream::new(state.html_tx.subscribe());
    tokio::spawn(async move {
        let _guard = guard;
        while let Some(stage_html) = watch_rx.next().await {
            let event = Event::default()
                .event("datastar-patch-elements")
                .data(format!("elements {stage_html}"));
            if tx.send(Ok(event)).await.is_err() {
                break;
            }
        }
    });

    Sse::new(ReceiverStream::new(rx))
        .keep_alive(KeepAlive::default())
        .into_response()
}
