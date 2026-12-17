//! Loopback-only HTTP adapter for the native editor API and bundled webview UI.

use crate::{
    editor::{Editor, Reply},
    lan::Lan,
    releases::{Component, Releases, Target},
};
use base64::{Engine, engine::general_purpose::STANDARD};
use gamewaffle_compiler::project::Error;
use serde::Deserialize;
use std::{
    collections::HashMap,
    fs,
    io::{Cursor, Read},
    path::{Path, PathBuf},
    process::{Child, Command},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::Duration,
};
use tiny_http::{Header, Method, Request, Response, Server};
use url::Url;

type Result<T> = std::result::Result<T, Error>;
const MAX_BODY: u64 = 32 * 1024 * 1024;

struct Playtest {
    child: Child,
    _files: tempfile::TempDir,
}

impl Playtest {
    fn start(player: &Path, bytes: &[u8], room: Option<&str>) -> Result<Self> {
        let files = tempfile::tempdir()?;
        let cartridge = files.path().join("playtest.waffle");
        fs::write(&cartridge, bytes)?;
        let mut command = Command::new(player);
        command.arg("--playtest");
        if let Some(room) = room {
            command.args(["--room", room]);
        }
        let child = command.arg(cartridge).spawn()?;
        Ok(Self { child, _files: files })
    }
}

impl Drop for Playtest {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[derive(Deserialize)]
struct PlaytestRequest {
    room: Option<String>,
    player: Option<PlaytestPlayerRequest>,
}

#[derive(Deserialize)]
struct PlaytestPlayerRequest {
    room: String,
    entity: String,
}

enum Session {
    Project(Box<Editor>),
    Cartridge(Arc<[u8]>),
}

impl Session {
    fn request(
        &mut self,
        method: &Method,
        path: &str,
        parameters: &HashMap<String, String>,
        body: &[u8],
    ) -> Reply {
        match self {
            Self::Project(editor) => {
                let Ok(method) =
                    gamewaffle_studio_core::Method::from_bytes(method.as_str().as_bytes())
                else {
                    return Reply::error(405, "Method not allowed");
                };
                editor.request(&method, path, parameters, body)
            }
            Self::Cartridge(bytes)
                if matches!(path, "/game.waffle" | "/demo.waffle" | "/lan.waffle")
                    && matches!(method, Method::Get | Method::Head) =>
            {
                if parameters.contains_key("locale") {
                    Reply::error(400, "Choose the export language from the source project")
                } else {
                    Reply::new(200, "application/octet-stream", Arc::clone(bytes))
                }
            }
            Self::Cartridge(_) => Reply::error(403, "Open the source project to use the editor"),
        }
    }

    fn cartridge(&mut self) -> Option<Arc<[u8]>> {
        let reply = self.request(&Method::Get, "/game.waffle", &HashMap::new(), &[]);
        (reply.status == 200).then_some(reply.bytes)
    }

    fn poll(&mut self) {
        if let Self::Project(editor) = self {
            editor.poll_external_changes();
        }
    }
}

pub struct EditorServer {
    pub url: String,
    stop: Arc<AtomicBool>,
}

impl EditorServer {
    pub fn start(root: &Path, project: &Path, home: &Path, launcher: &str) -> Result<Self> {
        Self::start_with_lan(root, project, home, launcher, None)
    }

    pub fn start_with_lan(
        root: &Path,
        project: &Path,
        home: &Path,
        launcher: &str,
        lan: Option<u16>,
    ) -> Result<Self> {
        let editor = Session::Project(Box::new(Editor::open_background(project, home)?));
        Self::serve(root, home, launcher, editor, lan)
    }

    pub fn start_cartridge(
        root: &Path,
        cartridge: &Path,
        home: &Path,
        launcher: &str,
        lan: Option<u16>,
    ) -> Result<Self> {
        let bytes = fs::read(cartridge)?;
        gamewaffle_runtime::verify_cartridge(&bytes)?;
        Self::serve(root, home, launcher, Session::Cartridge(bytes.into()), lan)
    }

    fn serve(
        root: &Path,
        home: &Path,
        launcher: &str,
        mut session: Session,
        lan_port: Option<u16>,
    ) -> Result<Self> {
        let server = Server::http("127.0.0.1:0")?;
        let address = server
            .server_addr()
            .to_ip()
            .ok_or("Missing Studio address")?;
        let host = address.to_string();
        let url = format!("http://{host}");
        let origin = url.clone();
        let bundled = root.join("web-built");
        let launcher = Url::parse(launcher)?;
        let releases = Releases::new(root, home);
        let mut published = lan_port.and_then(|_| session.cartridge());
        let lan = lan_port
            .map(|port| Lan::start(port, bundled.clone(), published.clone().unwrap_or_default()))
            .transpose()?;
        let lan_origin = lan.as_ref().map(|lan| {
            eprintln!("Studio LAN player is available on port {}", lan.port);
            format!("http://127.0.0.1:{}", lan.port)
        });
        let stop = Arc::new(AtomicBool::new(false));
        let stopping = Arc::clone(&stop);
        thread::Builder::new()
            .name("native-project-editor".into())
            .spawn(move || {
                let mut playtest: Option<Playtest> = None;
                let mut next_poll = std::time::Instant::now();
                while !stopping.load(Ordering::Relaxed) {
                    let now = std::time::Instant::now();
                    if now >= next_poll {
                        if playtest.as_mut().is_some_and(|player| player.child.try_wait().ok().flatten().is_some()) {
                            playtest = None;
                        }
                        session.poll();
                        next_poll = now + Duration::from_millis(500);
                    }
                    match server.recv_timeout(Duration::from_millis(200)) {
                        Ok(Some(request)) => dispatch(
                            request,
                            &mut session,
                            &bundled,
                            &launcher,
                            &origin,
                            &host,
                            &releases,
                            &mut playtest,
                            lan_origin.as_deref(),
                        ),
                        Ok(None) => (),
                        Err(error) => {
                            eprintln!("Studio project server: {error}");
                            break;
                        }
                    }
                    if let Some(lan) = &lan {
                        if let Some(cartridge) = session.cartridge()
                            && published.as_ref().is_none_or(|old| !Arc::ptr_eq(old, &cartridge))
                        {
                            lan.update(Arc::clone(&cartridge));
                            published = Some(cartridge);
                        }
                    }
                }
            })?;
        Ok(Self { url, stop })
    }
}

impl Drop for EditorServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

#[allow(clippy::too_many_arguments)]
fn dispatch(
    mut request: Request,
    session: &mut Session,
    bundled: &Path,
    launcher: &Url,
    origin: &str,
    host: &str,
    releases: &Releases,
    playtest: &mut Option<Playtest>,
    lan: Option<&str>,
) {
    let header = |name: &'static str| {
        request
            .headers()
            .iter()
            .find(|header| header.field.equiv(name))
            .map(|header| header.value.as_str())
    };
    if header("Host") != Some(host)
        || (request.method() != &Method::Get
            && request.method() != &Method::Head
            && header("Origin") != Some(origin))
        || header("Origin").is_some_and(|value| value != origin)
    {
        respond(
            request,
            403,
            "application/json",
            json_error("The editor is available on the host computer"),
            None,
        );
        return;
    }
    let request_url = request.url();
    let (path, query) = request_url.split_once('?').unwrap_or((request_url, ""));
    let path = path.to_owned();
    let open_cartridge = path == "/" && matches!(session, Session::Cartridge(_));
    if matches!(request.method(), Method::Get | Method::Head)
        && (open_cartridge || path == "/player.html" && lan.is_some())
    {
        let mut redirect = Url::parse(lan.unwrap_or(origin)).expect("valid Studio URL");
        redirect.set_path("/player.html");
        if !query.is_empty() {
            redirect.set_query(Some(query));
        }
        if open_cartridge {
            redirect.query_pairs_mut().append_pair("play", "1");
        }
        respond(
            request,
            302,
            "text/plain",
            Arc::from([]),
            Some(redirect.as_str()),
        );
        return;
    }
    if path == "/projects" {
        let mut redirect = launcher.clone();
        if !query.is_empty() {
            redirect.set_query(Some(query));
        }
        respond(
            request,
            302,
            "text/plain",
            Arc::from([]),
            Some(redirect.as_str()),
        );
        return;
    }
    let method = request.method().clone();
    let get = matches!(method, Method::Get | Method::Head);
    if path == "/export.html" && get {
        let parameters: HashMap<_, _> = url::form_urlencoded::parse(query.as_bytes())
            .into_owned()
            .collect();
        let reply = session.request(&Method::Get, "/game.waffle", &parameters, &[]);
        if reply.status != 200 {
            respond(request, reply.status, reply.mime, reply.bytes, None);
            return;
        }
        match standalone(
            &bundled.join("standalone/player-template.html"),
            &reply.bytes,
        ) {
            Ok(html) => respond(
                request,
                200,
                "text/html; charset=utf-8",
                html.into_bytes().into(),
                None,
            ),
            Err(error) => respond(
                request,
                400,
                "application/json",
                json_error(&error.to_string()),
                None,
            ),
        }
        return;
    }
    if path.starts_with("/api/") && matches!(session, Session::Cartridge(_)) {
        let reply = Reply::error(403, "Open the source project to use the editor");
        respond(request, reply.status, reply.mime, reply.bytes, None);
        return;
    }
    if path.starts_with("/api/")
        || matches!(
            path.as_str(),
            "/game.waffle" | "/demo.waffle" | "/lan.waffle"
        )
    {
        let parameters: HashMap<_, _> = url::form_urlencoded::parse(query.as_bytes())
            .into_owned()
            .collect();
        let limit = if matches!(path.as_str(), "/api/assets" | "/api/import") {
            65 * 1024 * 1024
        } else {
            MAX_BODY
        };
        let mut body = Vec::new();
        if !get
            && (request
                .as_reader()
                .take(limit + 1)
                .read_to_end(&mut body)
                .is_err()
                || body.len() as u64 > limit)
        {
            respond(
                request,
                413,
                "application/json",
                json_error("Request exceeds the size limit"),
                None,
            );
            return;
        }
        let mut restart = false;
        let reply = match (method, path.as_str()) {
            (Method::Post, "/api/playtest") => {
                let result = (|| -> Result<Reply> {
                    let request: PlaytestRequest = serde_json::from_slice(&body)?;
                    let mut cart = session.request(&Method::Get, "/game.waffle", &HashMap::new(), &[]);
                    if cart.status != 200 { return Ok(cart); }
                    let native = releases.playtest_player(&cart.bytes)?;
                    if let Some(player) = request.player {
                        let parameters = HashMap::from([
                            ("room".into(), request.room.clone().ok_or("Choose a room for playtest")?),
                            ("playerRoom".into(), player.room),
                            ("playerEntity".into(), player.entity),
                        ]);
                        cart = session.request(&Method::Get, "/api/playtest-cartridge", &parameters, &[]);
                        if cart.status != 200 { return Ok(cart); }
                    }
                    let child = Playtest::start(&native, &cart.bytes, request.room.as_deref())?;
                    *playtest = Some(child);
                    Reply::json(&serde_json::json!({"started": true}))
                })();
                result.unwrap_or_else(|error| Reply::error(400, error))
            }
            (Method::Get | Method::Head, "/api/desktop") => {
                let cart = session.request(&Method::Get, "/game.waffle", &parameters, &[]);
                if cart.status == 200 {
                    match Target::parse(parameters.get("target").map(String::as_str))
                        .and_then(|target| releases.desktop(&cart.bytes, target))
                    {
                        Ok(zip) => Reply::new(200, "application/zip", zip),
                        Err(error) => Reply::error(400, error),
                    }
                } else {
                    cart
                }
            }
            (Method::Post, "/api/update") => match release_update(releases, &body) {
                Ok((reply, exit)) => {
                    restart = exit;
                    reply
                }
                Err(error) => Reply::error(400, error),
            },
            (method, _) => session.request(&method, &path, &parameters, &body),
        };
        respond(request, reply.status, reply.mime, reply.bytes, None);
        if restart {
            std::process::exit(0);
        }
        return;
    }
    if !get {
        respond(
            request,
            405,
            "application/json",
            json_error("Method not allowed"),
            None,
        );
        return;
    }
    if let Some((file, mime)) = bundled_file(bundled, &path)
        && let Ok(data) = fs::read(file)
    {
        respond(request, 200, mime, data.into(), None);
    } else {
        respond(
            request,
            404,
            "application/json",
            json_error("Page not found"),
            None,
        );
    }
}

#[derive(Deserialize)]
struct UpdateRequest {
    component: Component,
    target: Option<String>,
    #[serde(default)]
    install: bool,
}

fn release_update(releases: &Releases, body: &[u8]) -> Result<(Reply, bool)> {
    let input: UpdateRequest = serde_json::from_slice(body)?;
    let target = Target::parse(input.target.as_deref())?;
    let update = if input.install {
        releases.update(input.component, target)?
    } else {
        releases.check(input.component, target)?
    };
    let restart = cfg!(windows) && input.install && input.component == Component::Studio;
    Ok((Reply::json(&update)?, restart))
}

fn standalone(path: &Path, cartridge: &[u8]) -> Result<String> {
    let template = fs::read_to_string(path).map_err(|error| {
        format!("Build the standalone player before exporting a web game: {error}")
    })?;
    let aot = gamewaffle_runtime::compile_aot_scripts(cartridge)?;
    let replacements = [
        (
            "__GAMEWAFFLE_CARTRIDGE_BASE64__",
            STANDARD.encode(cartridge),
        ),
        ("__GAMEWAFFLE_AOT_BASE64__", STANDARD.encode(aot)),
    ];
    let mut template = template;
    for (marker, bytes) in replacements {
        if template.matches(marker).count() != 1 {
            return Err("The standalone player template has an invalid cartridge marker".into());
        }
        template = template.replacen(marker, &bytes, 1);
    }
    Ok(template)
}

pub(crate) fn bundled_file(bundled: &Path, request: &str) -> Option<(PathBuf, &'static str)> {
    let name = request.strip_prefix('/')?;
    let relative = if name.is_empty() { "index.html" } else { name };
    if relative.split('/').any(|part| {
        matches!(part, "" | "." | "..")
            || !part
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-' | b'.'))
    }) {
        return None;
    }
    let path = match relative {
        "gamewaffle-player.html" => bundled.join("standalone").join(relative),
        "offline.html" => bundled.join("standalone/player.html"),
        _ => bundled.join("site").join(relative),
    };
    let mime = match path.extension()?.to_str()? {
        "html" => "text/html; charset=utf-8",
        "js" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "gif" => "image/gif",
        "cur" => "image/x-icon",
        "mp3" => "audio/mpeg",
        "ogg" => "audio/ogg",
        "wav" => "audio/wav",
        "wasm" => "application/wasm",
        "txt" => "text/plain; charset=utf-8",
        _ => return None,
    };
    Some((path, mime))
}

fn json_error(error: &str) -> Arc<[u8]> {
    serde_json::json!({"error":error})
        .to_string()
        .into_bytes()
        .into()
}

fn respond(request: Request, status: u16, mime: &str, bytes: Arc<[u8]>, location: Option<&str>) {
    let headers = if let Some(location) = location {
        vec![header("Location", location)]
    } else {
        Vec::new()
    }
    .into_iter()
    .chain([
        header("Content-Type", mime),
        header("X-Content-Type-Options", "nosniff"),
        header("Cross-Origin-Opener-Policy", "same-origin"),
        header("Cross-Origin-Embedder-Policy", "require-corp"),
        header("Cache-Control", "no-store"),
    ])
    .collect::<Vec<_>>();
    let length = bytes.len();
    let _ = request.respond(Response::new(
        status.into(),
        headers,
        Cursor::new(bytes),
        Some(length),
        None,
    ));
}

fn header(name: &str, value: &str) -> Header {
    Header::from_bytes(name, value).expect("valid Studio response header")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{io::Write, net::TcpStream};

    fn exchange(
        address: &str,
        path: &str,
        method: &str,
        origin: Option<&str>,
        body: &str,
    ) -> String {
        let mut client = TcpStream::connect(address).unwrap();
        client
            .set_read_timeout(Some(Duration::from_secs(8)))
            .unwrap();
        let origin = origin.map_or_else(String::new, |origin| format!("Origin: {origin}\r\n"));
        write!(client,"{method} {path} HTTP/1.1\r\nHost: {address}\r\n{origin}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",body.len()).unwrap();
        let mut bytes = Vec::new();
        client.read_to_end(&mut bytes).unwrap();
        String::from_utf8_lossy(&bytes).into_owned()
    }

    #[test]
    fn opening_a_cartridge_loads_it_in_the_player() {
        use gamewaffle_compiler::{build::compile_cartridge, project::ProjectStore};
        let temp = tempfile::tempdir().unwrap();
        let demo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../demo");
        let store = ProjectStore::open(&demo).unwrap();
        let key = ed25519_dalek::SigningKey::from_bytes(&[5; 32]);
        let bytes = compile_cartridge(&store, None, &key).unwrap();
        let cart = temp.path().join("game.waffle");
        fs::write(&cart, &bytes).unwrap();
        let server = EditorServer::start_cartridge(
            temp.path(),
            &cart,
            temp.path(),
            "http://127.0.0.1:7000",
            None,
        )
        .unwrap();
        let address = server.url.trim_start_matches("http://");
        let response = exchange(address, "/?room=yard", "GET", None, "");
        assert!(response.starts_with("HTTP/1.1 302"));
        assert!(response.contains("/player.html?room=yard&play=1"));
        let response = exchange(address, "/api/project", "GET", None, "");
        assert!(response.starts_with("HTTP/1.1 403"));
    }

    #[test]
    fn standalone_embeds_native_cartridge_and_aot_companion() {
        use gamewaffle_compiler::{build::compile_cartridge, project::ProjectStore};
        let temp = tempfile::tempdir().unwrap();
        let manifest = serde_json::json!({
            "name":"Standalone test","start":"room","rooms":{"room":{"cols":24,"rows":16}},
        });
        fs::write(temp.path().join("project.json"), manifest.to_string()).unwrap();
        fs::create_dir(temp.path().join("scripts")).unwrap();
        fs::write(
            temp.path().join("scripts/game.ws"),
            "global x = 1.0\non tick\n  global_real.x = (((((global_real.x * 1.25 + 0.25) * 1.5 + 0.5) * 2.0 + 0.25) * 0.75 + 1.0))\nend\n",
        )
        .unwrap();
        let project = ProjectStore::open(temp.path()).unwrap();
        let key = ed25519_dalek::SigningKey::from_bytes(&[4; 32]);
        let bytes = compile_cartridge(&project, None, &key).unwrap();
        let template = temp.path().join("player-template.html");
        fs::write(
            &template,
            "__GAMEWAFFLE_CARTRIDGE_BASE64__\n__GAMEWAFFLE_AOT_BASE64__",
        )
        .unwrap();
        let output = standalone(&template, &bytes).unwrap();
        let mut lines = output.lines();
        assert_eq!(STANDARD.decode(lines.next().unwrap()).unwrap(), bytes);
        let aot = STANDARD.decode(lines.next().unwrap()).unwrap();
        assert!(aot.starts_with(b"GW-AOT\x03"));
        assert_eq!(&aot[7..71], &bytes[bytes.len() - 64..]);
        assert!(aot[71..].starts_with(b"\0asm"));
    }

    #[test]
    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    fn playtest_launches_the_native_player_with_the_selected_room() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let project = dir.path().join("project");
        fs::create_dir(&project).unwrap();
        fs::write(project.join("project.json"),
            r#"{"name":"Native playtest","start":"first","rooms":{"first":{"cols":24,"rows":16},"next":{"cols":24,"rows":16}}}"#).unwrap();
        let player = dir.path().join("gamewaffle-player");
        let record = dir.path().join("args");
        fs::write(&player, format!(
            "#!/bin/sh\n[ -s \"$4\" ] || exit 1\nprintf '%s\\n' \"$1\" \"$2\" \"$3\" > '{}'\n# GAMEWAFFLE_RUNTIME_ABI_37\0GAMEWAFFLE_NATIVE_PLAYTEST_1\0",
            record.display(),
        )).unwrap();
        fs::set_permissions(&player, fs::Permissions::from_mode(0o755)).unwrap();
        let checkout_player = dir.path().join("player/target/release/gamewaffle-player");
        fs::create_dir_all(checkout_player.parent().unwrap()).unwrap();
        fs::write(&checkout_player, format!(
            "#!/bin/sh\nexit 1\n# GAMEWAFFLE_RUNTIME_ABI_{}\0GAMEWAFFLE_NATIVE_PLAYTEST_1\0",
            gamewaffle_compiler::build::RUNTIME_ABI,
        )).unwrap();
        fs::set_permissions(&checkout_player, fs::Permissions::from_mode(0o755)).unwrap();
        let server = EditorServer::start(dir.path(), &project, dir.path(), "http://127.0.0.1:9999/").unwrap();
        let host = server.url.trim_start_matches("http://");
        let denied = exchange(host, "/api/playtest", "POST", Some("https://example.invalid"), r#"{"room":"next"}"#);
        assert!(denied.starts_with("HTTP/1.1 403"), "{denied}");
        let manifest = exchange(host, "/api/project?manifest=1", "GET", None, "");
        assert!(manifest.contains("\"building\":true"), "{manifest}");
        let details = exchange(host, "/api/project", "GET", None, "");
        assert!(details.starts_with("HTTP/1.1 200"), "{details}");
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        loop {
            let status = exchange(host, "/api/status", "GET", None, "");
            if status.contains("\"building\":false") { break; }
            assert!(std::time::Instant::now() < deadline, "{status}");
            thread::sleep(Duration::from_millis(10));
        }
        let result = exchange(host, "/api/playtest", "POST", Some(&server.url), r#"{"room":"next"}"#);
        assert!(result.starts_with("HTTP/1.1 200"), "{result}");
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        loop {
            if let Ok(args) = fs::read_to_string(&record) && !args.is_empty() {
                assert_eq!(args, "--playtest\n--room\nnext\n");
                break;
            }
            assert!(std::time::Instant::now() < deadline, "Native child did not receive playtest arguments");
            thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    fn serves_a_native_loopback_session_and_checks_mutation_origin() {
        let dir = tempfile::tempdir().unwrap();
        let project = dir.path().join("project");
        fs::create_dir(&project).unwrap();
        fs::write(
            project.join("project.json"),
            r#"{"name":"Native","rooms":{"room":{"cols":24,"rows":16}}}"#,
        )
        .unwrap();
        let assets = dir.path().join("web-built/site");
        fs::create_dir_all(&assets).unwrap();
        fs::write(assets.join("index.html"), "Native studio").unwrap();
        let process =
            EditorServer::start(dir.path(), &project, dir.path(), "http://127.0.0.1:9999/")
                .unwrap();
        let host = process.url.trim_start_matches("http://");
        let page = exchange(host, "/", "GET", None, "");
        assert!(page.starts_with("HTTP/1.1 200"), "{page}");
        assert!(page.ends_with("Native studio"));
        let result = exchange(host, "/api/project", "GET", None, "");
        assert!(result.starts_with("HTTP/1.1 200"), "{result}");
        assert!(result.contains("\"name\":\"Native\""));
        let result = exchange(
            host,
            "/api/rebuild",
            "POST",
            Some("https://example.invalid"),
            "",
        );
        assert!(result.starts_with("HTTP/1.1 403"), "{result}");
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        loop {
            let status = exchange(host, "/api/status", "GET", None, "");
            if status.contains("\"building\":false") {
                break;
            }
            assert!(std::time::Instant::now() < deadline, "{status}");
            thread::sleep(Duration::from_millis(10));
        }
        let result = exchange(host, "/api/rebuild", "POST", Some(&process.url), "");
        assert!(result.starts_with("HTTP/1.1 200"), "{result}");
        let result = exchange(host, "/projects?action=open", "GET", None, "");
        assert!(
            result.contains("Location: http://127.0.0.1:9999/?action=open"),
            "{result}"
        );
    }
}
