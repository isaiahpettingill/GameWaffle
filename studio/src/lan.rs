//! A read-only LAN player host with authoritative native simulation.

use axum::{
    Router,
    body::{Body, Bytes},
    extract::{
        State, WebSocketUpgrade,
        ws::{Message, WebSocket},
    },
    http::{HeaderMap, StatusCode, Uri, header},
    response::{IntoResponse, Response},
    routing::get,
};
use gamewaffle_compiler::project::Error;
use gamewaffle_runtime::{Runtime, RuntimeEvent, SoundCommand};
use serde::Deserialize;
use serde_json::json;
use std::{
    collections::{BTreeMap, HashMap},
    net::{Ipv4Addr, TcpListener},
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};
use tokio::sync::{broadcast, oneshot, watch};

type Result<T> = std::result::Result<T, Error>;
const TICK: Duration = Duration::from_nanos(1_000_000_000 / 60);
const BUTTONS: [&str; 8] = ["up", "down", "left", "right", "a", "b", "x", "menu"];

pub struct Lan {
    state: Shared,
    shutdown: Option<oneshot::Sender<()>>,
    pub port: u16,
}

#[derive(Clone)]
struct Shared {
    inner: Arc<Mutex<Seats>>,
    snapshots: broadcast::Sender<Bytes>,
    stopping: Arc<AtomicBool>,
    bundled: PathBuf,
}

struct Seats {
    next_id: u64,
    latest: Arc<[u8]>,
    active: Option<Arc<[u8]>>,
    peers: BTreeMap<u64, Peer>,
}

struct Peer {
    desired: usize,
    seats: Vec<usize>,
    slots: watch::Sender<Option<Vec<usize>>>,
    held: [u8; 4],
    pressed: [u8; 4],
}

impl Seats {
    fn join(&mut self) -> Option<(u64, watch::Receiver<Option<Vec<usize>>>)> {
        if self.peers.len() >= 12 {
            return None;
        }
        let id = self.next_id;
        self.next_id += 1;
        if self.peers.is_empty() {
            self.active = Some(Arc::clone(&self.latest));
        }
        let (slots, changes) = watch::channel(None);
        self.peers.insert(
            id,
            Peer {
                desired: 0,
                seats: vec![],
                slots,
                held: [0; 4],
                pressed: [0; 4],
            },
        );
        Some((id, changes))
    }

    fn leave(&mut self, id: u64) {
        self.peers.remove(&id);
        if self.peers.is_empty() {
            self.active = None;
        }
        self.assign(None);
    }

    fn assign(&mut self, reply: Option<u64>) {
        let mut open = [true; 4];
        for peer in self.peers.values() {
            for &seat in &peer.seats {
                open[seat] = false;
            }
        }
        for (&id, peer) in &mut self.peers {
            let before = peer.seats.len();
            while peer.seats.len() < peer.desired {
                let Some(seat) = open.iter().position(|open| *open) else {
                    break;
                };
                open[seat] = false;
                peer.seats.push(seat);
            }
            if reply == Some(id) || peer.seats.len() != before {
                peer.slots.send_replace(Some(peer.seats.clone()));
            }
        }
    }

    fn message(&mut self, id: u64, message: Wire) {
        let Some(peer) = self.peers.get_mut(&id) else {
            return;
        };
        match message {
            Wire::Join { players } => {
                peer.desired = players.unwrap_or(1).clamp(1, 4) as usize;
                while peer.seats.len() > peer.desired {
                    let seat = peer.seats.pop().unwrap();
                    peer.held[seat] = 0;
                    peer.pressed[seat] = 0;
                }
                self.assign(Some(id));
            }
            Wire::Input { slots, input } => {
                if slots.as_ref().is_some_and(|slots| slots != &peer.seats) {
                    return;
                }
                for (index, &seat) in peer.seats.iter().enumerate() {
                    let mut bits = 0u8;
                    if let Some(entry) = input.get(index) {
                        for (bit, button) in BUTTONS.iter().enumerate() {
                            if entry.get(*button).is_some_and(|value| value == true) {
                                bits |= 1 << bit;
                            }
                        }
                    }
                    peer.pressed[seat] |= bits & !peer.held[seat];
                    peer.held[seat] = bits;
                }
            }
        }
    }

    fn input(&mut self) -> (u8, u32) {
        let mut connected = 0;
        let mut buttons = 0;
        for peer in self.peers.values_mut() {
            for &seat in &peer.seats {
                connected |= 1 << seat;
                let mask = peer.held[seat] | std::mem::take(&mut peer.pressed[seat]);
                buttons |= u32::from(mask) << (seat * 8);
            }
        }
        (connected, buttons)
    }
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
enum Wire {
    Join {
        players: Option<i64>,
    },
    Input {
        slots: Option<Vec<usize>>,
        input: Vec<HashMap<String, serde_json::Value>>,
    },
}

impl Lan {
    pub fn start(port: u16, bundled: PathBuf, bytes: Arc<[u8]>) -> Result<Self> {
        let listener = TcpListener::bind((Ipv4Addr::UNSPECIFIED, port))?;
        let port = listener.local_addr()?.port();
        listener.set_nonblocking(true)?;
        let state = Shared {
            inner: Arc::new(Mutex::new(Seats {
                next_id: 1,
                latest: bytes,
                active: None,
                peers: BTreeMap::new(),
            })),
            snapshots: broadcast::channel(2).0,
            stopping: Arc::new(AtomicBool::new(false)),
            bundled,
        };
        let (shutdown, close) = oneshot::channel();
        let server = state.clone();
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()?;
        thread::Builder::new()
            .name("studio-lan-http".into())
            .spawn(move || {
                runtime.block_on(async move {
                    let listener =
                        tokio::net::TcpListener::from_std(listener).expect("valid LAN socket");
                    let router = Router::new()
                        .route("/lan", get(websocket))
                        .route("/lan.waffle", get(cartridge))
                        .route("/game.waffle", get(cartridge))
                        .route("/demo.waffle", get(cartridge))
                        .fallback(get(asset))
                        .with_state(server);
                    let server = axum::serve(listener, router);
                    tokio::select! { _ = close => {}, result = server => {
                        if let Err(error)=result { eprintln!("Studio LAN server: {error}"); }
                    }}
                });
            })?;
        let lan = Self {
            state,
            shutdown: Some(shutdown),
            port,
        };
        let simulation = lan.state.clone();
        thread::Builder::new()
            .name("studio-lan-game".into())
            .spawn(move || simulate(simulation))?;
        Ok(lan)
    }

    pub fn update(&self, bytes: Arc<[u8]>) {
        if let Ok(mut seats) = self.state.inner.lock() {
            seats.latest = bytes;
        }
    }
}

impl Drop for Lan {
    fn drop(&mut self) {
        self.state.stopping.store(true, Ordering::Relaxed);
        if let Some(stop) = self.shutdown.take() {
            let _ = stop.send(());
        }
    }
}

async fn cartridge(State(state): State<Shared>) -> Response {
    let data = if let Ok(seats) = state.inner.lock() {
        Arc::clone(seats.active.as_ref().unwrap_or(&seats.latest))
    } else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    if data.is_empty() {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    }
    response("application/octet-stream", Bytes::from_owner(data))
}

async fn asset(State(state): State<Shared>, uri: Uri) -> Response {
    let path = match uri.path() {
        "/" | "/player.html" => "/player.html",
        file if file.starts_with("/assets/") => file,
        _ => return StatusCode::NOT_FOUND.into_response(),
    };
    if let Some((file, mime)) = super::http::bundled_file(&state.bundled, path)
        && let Ok(data) = tokio::fs::read(file).await
    {
        return response(mime, data);
    }
    StatusCode::NOT_FOUND.into_response()
}

fn response(mime: &'static str, data: impl Into<Body>) -> Response {
    Response::builder()
        .header(header::CONTENT_TYPE, mime)
        .header(header::CACHE_CONTROL, "no-store")
        .header("X-Content-Type-Options", "nosniff")
        .header("Cross-Origin-Opener-Policy", "same-origin")
        .header("Cross-Origin-Embedder-Policy", "require-corp")
        .body(data.into())
        .unwrap()
}

async fn websocket(
    State(state): State<Shared>,
    headers: HeaderMap,
    socket: WebSocketUpgrade,
) -> Response {
    let host = headers
        .get(header::HOST)
        .and_then(|value| value.to_str().ok());
    let origin = headers
        .get(header::ORIGIN)
        .and_then(|value| value.to_str().ok());
    if origin.is_some_and(|origin| {
        origin
            .split_once("://")
            .and_then(|(scheme, host)| matches!(scheme, "http" | "https").then_some(host))
            != host
    }) {
        return StatusCode::FORBIDDEN.into_response();
    }
    socket
        .max_frame_size(4096)
        .max_message_size(4096)
        .on_upgrade(move |socket| peer(socket, state))
}

async fn peer(mut connection: WebSocket, state: Shared) {
    let Some((id, mut seats)) = state.inner.lock().ok().and_then(|mut seats| seats.join()) else {
        return;
    };
    let mut frames = state.snapshots.subscribe();
    let mut keepalive = tokio::time::interval(Duration::from_secs(15));
    keepalive.tick().await;
    let mut alive = true;
    loop {
        let outbound = tokio::select! {
            biased;
            change=seats.changed()=>{
                if change.is_err(){break;}
                let slots=seats.borrow_and_update().clone().unwrap_or_default();
                Message::Text(json!({"kind":"slots","slots":slots}).to_string().into())
            }
            frame=frames.recv() => match frame {
                Ok(frame)=>Message::Binary(frame),
                Err(broadcast::error::RecvError::Lagged(_))=>continue,
                Err(_)=>break,
            },
            incoming=connection.recv()=> {
                match incoming {
                    Some(Ok(Message::Text(body)))=>{
                        if let Ok(message)=serde_json::from_str(&body) && let Ok(mut seats)=state.inner.lock() {seats.message(id,message);}
                    }
                    Some(Ok(Message::Pong(_)))=>alive=true,
                    Some(Ok(Message::Close(_)))|Some(Err(_))|None=>break,
                    _=>{},
                }
                continue;
            }
            _=keepalive.tick()=>{
                if !alive {break;}
                alive=false;
                Message::Ping(Vec::new().into())
            }
        };
        if !matches!(
            tokio::time::timeout(Duration::from_secs(3), connection.send(outbound)).await,
            Ok(Ok(()))
        ) {
            break;
        }
    }
    if let Ok(mut seats) = state.inner.lock() {
        seats.leave(id);
    }
}

fn simulate(state: Shared) {
    let mut runtime = None;
    let mut loaded: Option<Arc<[u8]>> = None;
    let mut sounds: Vec<SoundCommand> = Vec::new();
    let mut events: Vec<RuntimeEvent> = Vec::new();
    let mut publish = false;
    let mut next = Instant::now() + TICK;
    while !state.stopping.load(Ordering::Relaxed) {
        thread::sleep(next.saturating_duration_since(Instant::now()));
        next = (next + TICK).max(Instant::now());
        let Ok((active, connected, buttons)) = state.inner.lock().map(|mut seats| {
            let active = seats.active.clone();
            let (connected, buttons) = seats.input();
            (active, connected, buttons)
        }) else {
            break;
        };
        let Some(active) = active else {
            loaded = None;
            runtime = None;
            continue;
        };
        if loaded
            .as_ref()
            .is_none_or(|loaded| !Arc::ptr_eq(loaded, &active))
        {
            let mut seed = [0; 4];
            let _ = getrandom::fill(&mut seed);
            runtime = match Runtime::from_network_cartridge(&active, 0, u32::from_le_bytes(seed)) {
                Ok(runtime) => Some(runtime),
                Err(error) => {
                    eprintln!("Studio LAN cartridge: {error}");
                    None
                }
            };
            loaded = Some(active);
            sounds.clear();
            events.clear();
        }
        let Some(runtime) = &mut runtime else {
            continue;
        };
        runtime.set_connected_players(connected);
        if connected == 0 {
            continue;
        }
        if let Err(error) = runtime.advance_buttons(buttons, 1) {
            eprintln!("Studio LAN step: {error}");
            continue;
        }
        let mut view = runtime.view();
        sounds.extend_from_slice(view.sounds);
        events.extend_from_slice(view.events);
        publish = !publish;
        if !publish {
            continue;
        }
        view.sounds = &sounds;
        view.events = &events;
        let mut frame = Vec::new();
        if ciborium::into_writer(&view, &mut frame).is_ok() {
            let _ = state.snapshots.send(frame.into());
        }
        sounds.clear();
        events.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn serves_runtime_frames_over_the_public_socket() {
        use gamewaffle_compiler::{build::compile_cartridge, project::ProjectStore};
        use std::path::Path;
        let project = Path::new(env!("CARGO_MANIFEST_DIR")).join("../demo");
        let store = ProjectStore::open(&project).unwrap();
        let bytes = compile_cartridge(
            &store,
            None,
            &ed25519_dalek::SigningKey::from_bytes(&[42; 32]),
        )
        .unwrap();
        let host = Lan::start(0, project, bytes.into()).unwrap();
        let url = format!("ws://127.0.0.1:{}/lan", host.port);
        let (mut socket, _) = tungstenite::connect(url).unwrap();
        if let tungstenite::stream::MaybeTlsStream::Plain(stream) = socket.get_mut() {
            stream
                .set_read_timeout(Some(Duration::from_secs(4)))
                .unwrap();
        }
        socket
            .send(tungstenite::Message::Text(
                r#"{"kind":"join","players":2}"#.into(),
            ))
            .unwrap();
        let change = socket.read().unwrap();
        assert_eq!(
            change.to_text().unwrap(),
            r#"{"kind":"slots","slots":[0,1]}"#
        );
        let data = socket.read().unwrap();
        let bytes = data.into_data();
        let frame: ciborium::Value = ciborium::from_reader(bytes.as_ref()).unwrap();
        let map = frame.as_map().unwrap();
        assert!(
            map.iter()
                .any(|(key, value)| key.as_text() == Some("tick") && value.as_integer().is_some())
        );
        socket.close(None).unwrap();
    }

    #[test]
    fn reallocates_slots_and_preserves_taps_between_ticks() {
        let mut room = Seats {
            next_id: 1,
            latest: Arc::from([]),
            active: None,
            peers: BTreeMap::new(),
        };
        let (a, _) = room.join().unwrap();
        let (b, _) = room.join().unwrap();
        room.message(a, Wire::Join { players: Some(3) });
        room.message(b, Wire::Join { players: Some(2) });
        assert_eq!(room.peers[&b].seats, [3]);
        room.message(
            b,
            Wire::Input {
                slots: Some(vec![3]),
                input: vec![HashMap::from([("a".into(), true.into())])],
            },
        );
        room.message(
            b,
            Wire::Input {
                slots: Some(vec![3]),
                input: vec![],
            },
        );
        assert_eq!(room.input(), (15, 1 << 28));
        assert_eq!(room.input(), (15, 0));
        room.leave(a);
        assert_eq!(room.peers[&b].seats, [3, 0]);
    }
}
