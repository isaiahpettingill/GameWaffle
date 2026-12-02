//! Loopback-only HTTP adapter for the native editor API and bundled webview UI.

use crate::{
    editor::{Editor, Reply},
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
            Self::Project(editor) => editor.request(method, path, parameters, body),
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
        let editor = Session::Project(Box::new(Editor::open(project, home)?));
        Self::serve(root, home, launcher, editor)
    }

    pub fn start_cartridge(
        root: &Path,
        cartridge: &Path,
        home: &Path,
        launcher: &str,
    ) -> Result<Self> {
        let bytes = fs::read(cartridge)?;
        gamewaffle_runtime::verify_cartridge(&bytes)?;
        Self::serve(root, home, launcher, Session::Cartridge(bytes.into()))
    }

    fn serve(root: &Path, home: &Path, launcher: &str, mut session: Session) -> Result<Self> {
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
        let stop = Arc::new(AtomicBool::new(false));
        let stopping = Arc::clone(&stop);
        thread::Builder::new()
            .name("native-project-editor".into())
            .spawn(move || {
                let mut next_poll = std::time::Instant::now();
                while !stopping.load(Ordering::Relaxed) {
                    let now = std::time::Instant::now();
                    if now >= next_poll {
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
                        ),
                        Ok(None) => (),
                        Err(error) => {
                            eprintln!("Studio project server: {error}");
                            break;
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

fn dispatch(
    mut request: Request,
    session: &mut Session,
    bundled: &Path,
    launcher: &Url,
    origin: &str,
    host: &str,
    releases: &Releases,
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
    let path = if path == "/" && matches!(session, Session::Cartridge(_)) {
        "/player.html".to_owned()
    } else {
        path.to_owned()
    };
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
        let reply = match (method, path.as_str()) {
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
                Ok(reply) => reply,
                Err(error) => Reply::error(400, error),
            },
            (method, _) => session.request(&method, &path, &parameters, &body),
        };
        respond(request, reply.status, reply.mime, reply.bytes, None);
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

fn release_update(releases: &Releases, body: &[u8]) -> Result<Reply> {
    let input: UpdateRequest = serde_json::from_slice(body)?;
    let target = Target::parse(input.target.as_deref())?;
    let update = if input.install {
        releases.update(input.component, target)?
    } else {
        releases.check(input.component, target)?
    };
    Reply::json(&update)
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

fn bundled_file(bundled: &Path, request: &str) -> Option<(PathBuf, &'static str)> {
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
    let root = if relative == "gamewaffle-player.html" {
        bundled.join("standalone")
    } else {
        bundled.join("site")
    };
    let path = root.join(relative);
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
        let result = exchange(host, "/api/rebuild", "POST", Some(&process.url), "");
        assert!(result.starts_with("HTTP/1.1 200"), "{result}");
        let result = exchange(host, "/projects?action=open", "GET", None, "");
        assert!(
            result.contains("Location: http://127.0.0.1:9999/?action=open"),
            "{result}"
        );
    }
}
