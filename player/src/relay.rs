use crate::Error;
use gamewaffle_runtime::cartridge::{MAX_CARTRIDGE, Sections};
use serde::Deserialize;
use serde_json::json;
use sha2::{Digest, Sha256};
use std::{
    collections::VecDeque,
    io::Read,
    path::Path,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU32, Ordering::Relaxed},
        mpsc::{self, Receiver, TryRecvError},
    },
    time::{Duration, Instant},
};
use ureq::{Agent, Body, http::Response};
use url::Url;

const REQUEST_TIME: Duration = Duration::from_secs(5);
const TRANSFER_TIME: Duration = Duration::from_secs(120);
const POLL_TIME: Duration = Duration::from_millis(21);
const FRAME_LEN: usize = 5;
const BATCH_LEN: usize = 512 * FRAME_LEN;

pub fn origin(text: &str) -> Result<String, Error> {
    let text = text.trim();
    let url = Url::parse(text)?;
    if !(url.scheme() == "https"
        || (url.scheme() == "http"
            && matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"))))
        || url.host().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.path() != "/"
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err("Enter the server's HTTPS address without a path".into());
    }
    Ok(url.origin().ascii_serialization())
}

#[derive(Clone)]
pub struct Server {
    agent: Agent,
    address: String,
    token: String,
}

#[derive(Clone, Deserialize)]
pub struct Listing {
    pub id: String,
    pub name: String,
    pub host: String,
    pub hash: String,
    pub shareable: bool,
    pub players: u8,
    pub capacity: u8,
    nonce: Option<String>,
}
#[derive(Deserialize)]
struct Seat {
    key: String,
    seed: u32,
    slot: u8,
}
#[derive(Deserialize)]
struct ErrorMessage {
    error: String,
}
#[derive(Deserialize)]
struct Token {
    token: String,
}

fn checked(result: Result<Response<Body>, ureq::Error>) -> Result<Response<Body>, Error> {
    let mut response = result?;
    if response.status().is_success() {
        return Ok(response);
    }
    let status = response.status();
    let message = response
        .body_mut()
        .with_config()
        .limit(4096)
        .read_json::<ErrorMessage>()
        .map(|body| body.error)
        .unwrap_or_else(|_| format!("Relay returned HTTP {}", status.as_u16()));
    Err(message.into())
}

impl Server {
    pub fn new(address: &str) -> Result<Self, Error> {
        let address = origin(address)?;
        let config = Agent::config_builder()
            .http_status_as_error(false)
            .max_redirects(0)
            .timeout_connect(Some(REQUEST_TIME))
            .timeout_global(Some(REQUEST_TIME))
            .build();
        Ok(Self {
            agent: config.into(),
            address,
            token: String::new(),
        })
    }

    pub fn login_url(&self) -> String {
        self.address.clone() + "/login"
    }

    pub fn sign_in(mut self, code: &str) -> Result<Self, Error> {
        let url = self.address.clone() + "/api/session";
        let response = self.agent.post(&url).send_json(json!({"code":code.trim()}));
        self.token = checked(response)?
            .body_mut()
            .with_config()
            .limit(4096)
            .read_json::<Token>()?
            .token;
        Ok(self)
    }

    pub fn games(&self) -> Result<Vec<Listing>, Error> {
        let response = self
            .agent
            .get(self.address.clone() + "/api/games")
            .header("Authorization", self.bearer())
            .call();
        let games = checked(response)?
            .body_mut()
            .with_config()
            .limit(256 * 1024)
            .read_json()?;
        Ok(games)
    }

    fn bearer(&self) -> String {
        format!("Bearer {}", self.token)
    }

    fn game_url(&self, id: &str, action: &str) -> Result<String, Error> {
        if id.len() != 16
            || !id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
        {
            return Err("Invalid relay game ID".into());
        }
        Ok(format!("{}/api/games/{id}/{action}", self.address))
    }

    fn enter(&self, listing: &Listing, bytes: Vec<u8>) -> Result<Active, Error> {
        let proof = if listing.shareable {
            None
        } else {
            let nonce = listing
                .nonce
                .as_ref()
                .filter(|nonce| nonce.len() == 32)
                .ok_or("Relay did not send the private cartridge challenge")?;
            let mut digest = Sha256::new();
            digest.update(nonce.as_bytes());
            digest.update(&bytes);
            Some(format!("{:x}", digest.finalize()))
        };
        let response = self
            .agent
            .post(self.game_url(&listing.id, "join")?)
            .header("Authorization", self.bearer())
            .send_json(json!({"hash":listing.hash,"proof":proof}));
        let seat: Seat = checked(response)?
            .body_mut()
            .with_config()
            .limit(4096)
            .read_json()?;
        let seed = seat.seed;
        let session = Session::start(self.clone(), &listing.id, seat)?;
        Ok(Active {
            bytes,
            seed,
            session,
        })
    }

    pub fn host(&self, path: &Path) -> Result<Active, Error> {
        let bytes = read_cartridge(path)?;
        let payload = gamewaffle_runtime::verify_cartridge(&bytes)?;
        let hash = cartridge_hash(&bytes);
        #[derive(Deserialize)]
        struct Card {
            name: String,
            shareable: Option<bool>,
        }
        let card = Sections::read(payload)?
            .card
            .map(ciborium::from_reader::<Card, _>)
            .transpose()?;
        let (name, shareable) = card
            .map(|card| (card.name, card.shareable.unwrap_or(true)))
            .unwrap_or_else(|| {
                (
                    path.file_stem()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .into_owned(),
                    true,
                )
            });
        let response = self
            .agent
            .post(self.address.clone() + "/api/games")
            .header("Authorization", self.bearer())
            .send_json(json!({"hash":hash, "name":name, "shareable":shareable}));
        let listing: Listing = checked(response)?
            .body_mut()
            .with_config()
            .limit(4096)
            .read_json()?;
        if shareable {
            let response = self
                .agent
                .put(self.game_url(&listing.id, "cartridge")?)
                .header("Authorization", self.bearer())
                .config()
                .timeout_global(Some(TRANSFER_TIME))
                .build()
                .send(bytes.as_slice());
            checked(response)?;
        }
        self.enter(&listing, bytes)
    }

    pub fn join(&self, listing: &Listing, path: Option<&Path>) -> Result<Active, Error> {
        let local = path.map(read_cartridge).transpose();
        let bytes = match local {
            Ok(Some(bytes)) if cartridge_hash(&bytes) == listing.hash => bytes,
            _ if listing.shareable => {
                let response = self
                    .agent
                    .get(self.game_url(&listing.id, "cartridge")?)
                    .header("Authorization", self.bearer())
                    .config()
                    .timeout_global(Some(TRANSFER_TIME))
                    .build()
                    .call();
                let mut response = checked(response)?;
                let mut bytes = Vec::new();
                response
                    .body_mut()
                    .with_config()
                    .limit(MAX_CARTRIDGE as u64)
                    .reader()
                    .read_to_end(&mut bytes)?;
                if cartridge_hash(&bytes) != listing.hash {
                    return Err(
                        "Downloaded cartridge does not match the host's SHA-256 hash".into(),
                    );
                }
                bytes
            }
            Err(error) => return Err(error),
            _ => {
                return Err(
                    "Open the exact cartridge used by the host, then join this game".into(),
                );
            }
        };
        gamewaffle_runtime::verify_cartridge(&bytes)?;
        self.enter(listing, bytes)
    }

    fn leave(&self, id: &str, key: &str) {
        if let Ok(url) = self.game_url(id, "leave") {
            let _ = self
                .agent
                .post(url)
                .header("Authorization", self.bearer())
                .send_json(json!({"key":key}));
        }
    }

    fn frames(
        &self,
        url: &str,
        key: &str,
        cursor: u32,
        sequence: u32,
        held: u8,
        pressed: u8,
    ) -> Result<(u32, Vec<Frame>), Error> {
        let mut response = checked(
            self.agent
                .post(url)
                .header("Authorization", self.bearer())
                .send_json(json!({"key":key, "cursor":cursor, "sequence":sequence, "held":held, "pressed":pressed})),
        )?;
        let tick: u32 = response
            .headers()
            .get("X-GameWaffle-Tick")
            .ok_or("Relay returned no frame cursor")?
            .to_str()?
            .parse()?;
        let mut buffer = [0; BATCH_LEN + 1];
        let mut reader = response.body_mut().with_config().limit(buffer.len() as u64).reader();
        let mut len = 0;
        while len < buffer.len() {
            let read = reader.read(&mut buffer[len..])?;
            if read == 0 { break; }
            len += read;
        }
        if len > BATCH_LEN || len % FRAME_LEN != 0
            || tick < cursor.saturating_add((len / FRAME_LEN) as u32)
        {
            return Err("Relay returned invalid frames".into());
        }
        let frames = buffer[..len]
            .chunks_exact(FRAME_LEN)
            .map(|value| Frame {
                connected: value[0],
                buttons: value[1..].try_into().unwrap(),
            })
            .collect();
        Ok((tick, frames))
    }
}

fn read_cartridge(path: &Path) -> Result<Vec<u8>, Error> {
    let mut bytes = Vec::new();
    let file = std::fs::File::open(path)?;
    if file.metadata()?.len() > MAX_CARTRIDGE as u64 {
        return Err("Cartridge exceeds 256 MiB".into());
    }
    file.take(MAX_CARTRIDGE as u64 + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() > MAX_CARTRIDGE {
        return Err("Cartridge exceeds 256 MiB".into());
    }
    Ok(bytes)
}

pub(crate) fn cartridge_hash(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

pub struct Active {
    pub bytes: Vec<u8>,
    pub seed: u32,
    pub session: Session,
}

#[derive(Clone, Copy)]
pub struct Frame {
    pub connected: u8,
    pub buttons: [u8; 4],
}

struct Worker {
    controls: Mutex<Controls>,
    tick: AtomicU32,
    stop: AtomicBool,
}
struct Controls {
    held: u8,
    pressed: u8,
    sampled: Instant,
}
pub struct Session {
    worker: Arc<Worker>,
    frames: Receiver<Result<Vec<Frame>, String>>,
    closed: Receiver<()>,
    available: VecDeque<Frame>,
    cursor: u32,
    pub slot: u8,
}

impl Session {
    fn start(server: Server, id: &str, seat: Seat) -> Result<Self, Error> {
        let slot = seat.slot;
        let id = id.to_owned();
        let url = server.game_url(&id, "frames")?;
        let worker = Arc::new(Worker {
            controls: Mutex::new(Controls {
                held: 0,
                pressed: 0,
                sampled: Instant::now(),
            }),
            tick: AtomicU32::new(0),
            stop: AtomicBool::new(false),
        });
        let control = worker.clone();
        let (output, frames) = mpsc::sync_channel(8);
        let (finished, closed) = mpsc::channel();
        std::thread::Builder::new()
            .name("gamewaffle-relay".into())
            .spawn(move || {
                let mut cursor = 0;
                let mut sequence = 0;
                'session: while !control.stop.load(Relaxed) {
                    let started = Instant::now();
                    let (held, pressed) = {
                        let mut input = control.controls.lock().unwrap();
                        let pressed = std::mem::take(&mut input.pressed);
                        // A backgrounded or paused client can keep its seat without holding a button.
                        if started.saturating_duration_since(input.sampled)
                            < Duration::from_millis(200)
                        {
                            (input.held, pressed)
                        } else {
                            (0, 0)
                        }
                    };
                    sequence += 1;
                    let mut retries = 0;
                    let response = loop {
                        let result =
                            server.frames(&url, &seat.key, cursor, sequence, held, pressed);
                        if !result
                            .as_ref()
                            .is_err_and(|error| error.is::<ureq::Error>())
                            || retries == 2
                        {
                            break result;
                        }
                        if control.stop.load(Relaxed) {
                            break 'session;
                        }
                        retries += 1;
                        std::thread::sleep(Duration::from_millis(100));
                    };
                    match response {
                        Ok((tick, batch)) => {
                            control.tick.store(tick, Relaxed);
                            cursor += batch.len() as u32;
                            if !batch.is_empty() && output.send(Ok(batch)).is_err() {
                                break;
                            }
                            if cursor >= tick {
                                std::thread::sleep(POLL_TIME.saturating_sub(started.elapsed()));
                            }
                        }
                        Err(error) => {
                            let _ = output.send(Err(error.to_string()));
                            break;
                        }
                    }
                }
                server.leave(&id, &seat.key);
                let _ = finished.send(());
            })?;
        Ok(Self {
            worker,
            frames,
            closed,
            available: VecDeque::new(),
            cursor: 0,
            slot,
        })
    }

    pub fn controls(&self, held: u8, pressed: u8) {
        let mut input = self.worker.controls.lock().unwrap();
        input.held = held;
        input.pressed |= pressed;
        input.sampled = Instant::now();
    }

    pub fn backlog(&self) -> u32 {
        self.worker.tick.load(Relaxed).saturating_sub(self.cursor)
    }

    pub fn poll(&mut self) -> Result<Option<Frame>, Error> {
        if self.available.is_empty() {
            match self.frames.try_recv() {
                Ok(batch) => self.available = batch?.into(),
                Err(TryRecvError::Empty) => return Ok(None),
                Err(TryRecvError::Disconnected) => return Err("The relay connection closed".into()),
            }
        }
        self.cursor += 1;
        Ok(self.available.pop_front())
    }

    pub fn close(mut self) {
        self.worker.stop.store(true, Relaxed);
        self.frames = mpsc::channel().1;
        let _ = self.closed.recv_timeout(Duration::from_millis(400));
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.worker.stop.store(true, Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gamewaffle_runtime::{Input, Runtime};

    fn read_frame(session: &mut Session) -> Frame {
        let until = Instant::now() + Duration::from_secs(3);
        loop {
            if let Some(frame) = session.poll().unwrap() {
                return frame;
            }
            assert!(
                Instant::now() < until,
                "Timed out waiting for a relay frame"
            );
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    #[test]
    #[ignore = "Start the mock OAuth relay with packaging/check-relay.mjs"]
    fn plays_hosted_game() {
        let variable = |key| std::env::var(key).unwrap();
        let address = variable("RELAY_TEST_ADDRESS");
        let host = Server::new(&address)
            .unwrap()
            .sign_in(&variable("RELAY_TEST_HOST"))
            .unwrap();
        let guest = Server::new(&address)
            .unwrap()
            .sign_in(&variable("RELAY_TEST_GUEST"))
            .unwrap();
        let path = variable("RELAY_TEST_CARTRIDGE");
        let mut host = host.host(Path::new(&path)).unwrap();
        host.session.controls(8, 16);
        std::thread::sleep(Duration::from_millis(140));
        let mut games = guest.games().unwrap();
        assert_eq!(games.len(), 1);
        let mut guest = guest.join(&games.remove(0), None).unwrap();
        assert_eq!(host.bytes, guest.bytes);
        assert_eq!(host.seed, guest.seed);
        guest.session.controls(4, 32);
        let mut host_runtime = Runtime::from_network_cartridge(&host.bytes, 1, host.seed).unwrap();
        let mut guest_runtime =
            Runtime::from_network_cartridge(&guest.bytes, 1, guest.seed).unwrap();
        let mut guest_connected = false;
        for _ in 0..60 {
            let h = read_frame(&mut host.session);
            let g = read_frame(&mut guest.session);
            assert_eq!(h.connected, g.connected);
            assert_eq!(h.buttons, g.buttons);
            guest_connected |= h.connected == 3;
            for (runtime, frame) in [(&mut host_runtime, h), (&mut guest_runtime, g)] {
                runtime.set_view_size(320, 240);
                runtime.set_connected_players(frame.connected);
                runtime
                    .step_inputs(frame.buttons.map(Input::from_bits))
                    .unwrap();
            }
        }
        assert!(guest_connected);
        assert_eq!(
            host_runtime.snapshot().unwrap(),
            guest_runtime.snapshot().unwrap()
        );
    }
}
