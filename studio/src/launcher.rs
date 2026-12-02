use crate::starter_project::{self, Error};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    fs,
    io::{self, BufRead, BufReader, Read, Write},
    path::{MAIN_SEPARATOR, Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::Duration,
};
use tempfile::NamedTempFile;
use tiny_http::{Header, Method, Request, Response, Server};
use url::form_urlencoded;

type Result<T> = std::result::Result<T, Error>;

pub struct Launcher {
    pub url: String,
    stop: Arc<AtomicBool>,
}

impl Drop for Launcher {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

impl Launcher {
    pub fn start(root: PathBuf, args: Vec<std::ffi::OsString>) -> Result<Self> {
        let server = Server::http("127.0.0.1:0")?;
        let port = server
            .server_addr()
            .to_ip()
            .ok_or("Missing launcher address")?
            .port();
        let mut state = State::new(root, port)?;
        let direct = args.iter().any(|arg| arg == "--project" || arg == "--cart");
        let url = if direct {
            let session = Session::start(&state.root, &state.origin, args)?;
            let url = session.url.clone();
            state.direct = Some(session);
            url
        } else {
            state.origin.clone()
        };
        let stop = Arc::new(AtomicBool::new(false));
        let shutdown = Arc::clone(&stop);
        thread::Builder::new()
            .name("studio-launcher".into())
            .spawn(move || {
                while !shutdown.load(Ordering::Relaxed) {
                    match server.recv_timeout(Duration::from_millis(200)) {
                        Ok(Some(request)) => state.respond(request),
                        Ok(None) => (),
                        Err(error) => {
                            eprintln!("Studio project launcher: {error}");
                            break;
                        }
                    }
                }
            })?;
        Ok(Self { url, stop })
    }
}

#[derive(Serialize, Deserialize)]
struct Recent {
    path: PathBuf,
    name: String,
}

#[derive(Serialize, Deserialize)]
struct Settings {
    folder: PathBuf,
    #[serde(default)]
    recent: Vec<Recent>,
}

struct State {
    root: PathBuf,
    site: PathBuf,
    origin: String,
    host: String,
    home: PathBuf,
    settings_path: PathBuf,
    settings: Settings,
    sessions: HashMap<PathBuf, Session>,
    direct: Option<Session>,
}

impl State {
    fn new(root: PathBuf, port: u16) -> Result<Self> {
        let home = dirs::home_dir().ok_or("Could not find your home folder")?;
        let default = home.join("GameWaffle");
        fs::create_dir_all(&default)?;
        let settings_path = default.join(".studio-location.json");
        let mut settings = fs::read(&settings_path)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<Settings>(&bytes).ok())
            .unwrap_or_else(|| Settings {
                folder: default.clone(),
                recent: Vec::new(),
            });
        if !settings.folder.is_absolute() || !settings.folder.is_dir() {
            settings.folder = default;
        }
        settings.recent.retain(|entry| entry.path.is_absolute());
        settings.recent.truncate(20);
        let host = format!("127.0.0.1:{port}");
        Ok(Self {
            site: root.join("web-built/site"),
            root,
            origin: format!("http://{host}"),
            host,
            home,
            settings_path,
            settings,
            sessions: HashMap::new(),
            direct: None,
        })
    }

    fn respond(&mut self, mut request: Request) {
        let host = request.headers().iter().find(|h| h.field.equiv("Host"));
        if !host.is_some_and(|header| header.value.as_str() == self.host) {
            reply(
                request,
                403,
                "text/plain; charset=utf-8",
                b"Open Studio on this computer".to_vec(),
            );
            return;
        }
        if request.method() == &Method::Get {
            let path = request.url().split('?').next().unwrap_or("/");
            let file = match path {
                "/" | "/projects" => Some(("projects.html", "text/html; charset=utf-8")),
                path => static_asset(path),
            };
            if let Some((file, mime)) = file {
                if let Ok(data) = fs::read(self.site.join(file)) {
                    reply(request, 200, mime, data);
                    return;
                }
            }
            reply(
                request,
                404,
                "text/plain; charset=utf-8",
                b"Page not found".to_vec(),
            );
            return;
        }
        let origin = request.headers().iter().find(|h| h.field.equiv("Origin"));
        if request.method() != &Method::Post
            || request.url() != "/"
            || !origin.is_some_and(|header| header.value.as_str() == self.origin)
        {
            reply(
                request,
                403,
                "text/plain; charset=utf-8",
                b"Open Studio on this computer".to_vec(),
            );
            return;
        }
        let result = (|| {
            let mut body = Vec::new();
            std::io::Read::take(request.as_reader(), 8193).read_to_end(&mut body)?;
            if body.len() > 8192 {
                return Err("Project path too long".into());
            }
            let mut form = HashMap::new();
            for (key, value) in form_urlencoded::parse(&body) {
                form.entry(key).or_insert(value);
            }
            self.action(|key| form.get(key).map(|value| value.as_ref()).unwrap_or(""))
        })();
        match result {
            Ok(value) => reply(
                request,
                200,
                "application/json",
                value.to_string().into_bytes(),
            ),
            Err(error) => {
                let message = match error.downcast_ref::<io::Error>().map(io::Error::kind) {
                    Some(io::ErrorKind::NotFound) => {
                        "The file or folder is missing. Browse to its current location.".into()
                    }
                    _ => error.to_string(),
                };
                reply(
                    request,
                    400,
                    "text/plain; charset=utf-8",
                    message.into_bytes(),
                );
            }
        }
    }

    fn save_settings(&self) -> Result<()> {
        let folder = self
            .settings_path
            .parent()
            .expect("settings file has parent");
        let mut temp = NamedTempFile::new_in(folder)?;
        serde_json::to_writer(&mut temp, &self.settings)?;
        temp.flush()?;
        temp.persist(&self.settings_path)
            .map_err(|error| error.error)?;
        Ok(())
    }

    fn action<'a>(&mut self, value: impl Fn(&str) -> &'a str) -> Result<Value> {
        let path = Path::new(value("path"));
        match value("action") {
            "settings" => Ok(json!({"home":self.home,"location":self.settings.folder,
                "sep":MAIN_SEPARATOR.to_string(),"recent":self.settings.recent})),
            "forget" => {
                self.settings.recent.retain(|entry| entry.path != path);
                self.save_settings()?;
                Ok(json!({"recent":self.settings.recent}))
            }
            "browse" => {
                let folder = if path.as_os_str().is_empty() {
                    &self.settings.folder
                } else {
                    path
                };
                if !folder.is_absolute() {
                    return Err("Enter a full folder path.".into());
                }
                browse(&std::path::absolute(folder)?)
            }
            "location" => {
                self.settings.folder = folder(path)?;
                self.save_settings()?;
                Ok(json!({"location":self.settings.folder}))
            }
            "open" => {
                if !path.is_absolute() {
                    return Err("Select a project folder or file.".into());
                }
                let path = std::path::absolute(path)?;
                let title = starter_project::title(&path)?.unwrap_or_else(|| {
                    path.file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .into_owned()
                });
                self.open(path, title)
            }
            "new" => {
                let name = value("name").trim();
                if name.is_empty()
                    || name.encode_utf16().count() > 80
                    || name.chars().any(char::is_control)
                {
                    return Err("Enter a game name of up to 80 characters.".into());
                }
                let destination = value("parent");
                let destination = if destination.is_empty() {
                    &self.settings.folder
                } else {
                    Path::new(destination)
                };
                let path = starter_project::create(
                    &self.site,
                    &folder(destination)?,
                    name,
                    value("view"),
                    value("storage") == "archive",
                )?;
                self.open(path, name.to_owned())
            }
            _ => Err("Unknown project action".into()),
        }
    }

    fn open(&mut self, path: PathBuf, name: String) -> Result<Value> {
        self.sessions
            .retain(|_, session| matches!(session.process.try_wait(), Ok(None)));
        let url = match self.sessions.entry(path.clone()) {
            std::collections::hash_map::Entry::Occupied(entry) => entry.get().url.clone(),
            std::collections::hash_map::Entry::Vacant(entry) => {
                let args = ["--project".into(), path.as_os_str().to_owned()];
                entry
                    .insert(Session::start(&self.root, &self.origin, args)?)
                    .url
                    .clone()
            }
        };
        if let Some(parent) = path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
        {
            self.settings.folder = parent.to_owned();
        }
        self.settings.recent.retain(|entry| entry.path != path);
        self.settings.recent.insert(0, Recent { path, name });
        self.settings.recent.truncate(20);
        self.save_settings()?;
        Ok(json!({ "url":url }))
    }
}

fn folder(path: &Path) -> Result<PathBuf> {
    if !path.is_absolute() || !path.is_dir() {
        return Err("Select a project location.".into());
    }
    Ok(std::path::absolute(path)?)
}

fn browse(folder: &Path) -> Result<Value> {
    let mut items = Vec::new();
    let mut project = false;
    for entry in fs::read_dir(folder)? {
        let entry = entry?;
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        project |= name == "project.json";
        let kind = entry.file_type()?;
        let kind = if kind.is_symlink() {
            let Ok(metadata) = fs::metadata(&path) else {
                continue;
            };
            metadata.file_type()
        } else {
            kind
        };
        if kind.is_dir() || (kind.is_file() && name.ends_with(".waffleproj")) {
            items.push((
                !kind.is_dir(),
                name.to_lowercase(),
                json!({"name":name,"path":path,"folder":kind.is_dir()}),
            ));
        }
    }
    items.sort_by(|a, b| (&a.0, &a.1).cmp(&(&b.0, &b.1)));
    #[cfg(windows)]
    let drives: Vec<_> = ('A'..='Z')
        .map(|drive| format!("{drive}:\\"))
        .filter(|drive| Path::new(drive).is_dir())
        .collect();
    #[cfg(not(windows))]
    let drives: Vec<String> = Vec::new();
    Ok(
        json!({"folder":folder,"parent":folder.parent().unwrap_or(folder),"project":project,
        "drives":drives,"items":items.into_iter().map(|(_, _, row)| row).collect::<Vec<_>>()}),
    )
}

fn static_asset(path: &str) -> Option<(&str, &'static str)> {
    let file = path.strip_prefix("/assets/")?;
    if !file
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
    {
        return None;
    }
    let mime = match file.rsplit_once('.')?.1 {
        "js" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "svg" => "image/svg+xml",
        _ => return None,
    };
    Some((path.strip_prefix('/')?, mime))
}

fn reply(request: Request, status: u16, mime: &str, body: Vec<u8>) {
    let _ = request.respond(
        Response::from_data(body)
            .with_status_code(status)
            .with_header(Header::from_bytes("Content-Type", mime).expect("valid content type"))
            .with_header(
                Header::from_bytes("X-Content-Type-Options", "nosniff").expect("valid header"),
            ),
    );
}

// The desktop project compiler still runs in this child while its APIs are being ported.
struct Session {
    process: Child,
    url: String,
}

impl Session {
    fn start(
        root: &Path,
        origin: &str,
        args: impl IntoIterator<Item = std::ffi::OsString>,
    ) -> Result<Self> {
        let bundled = root.join(if cfg!(windows) { "node.exe" } else { "node" });
        let executable = if bundled.is_file() {
            &bundled
        } else {
            Path::new("node")
        };
        let mut command = Command::new(executable);
        command
            .current_dir(root)
            .args(["src/server.mjs", "--port", "0"])
            .args(args)
            .env("GW_PARENT_PIPE", "1")
            .env("GAMEWAFFLE_LAUNCHER", origin)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x08000000);
        }
        let mut session = Self {
            process: command.spawn()?,
            url: String::new(),
        };
        let stdout = session
            .process
            .stdout
            .take()
            .ok_or("Missing Studio output")?;
        let mut stderr = session
            .process
            .stderr
            .take()
            .ok_or("Missing Studio error log")?;
        let log = Arc::new(Mutex::new(Vec::new()));
        let startup_log = Arc::clone(&log);
        let error_reader = thread::spawn(move || {
            let mut buffer = [0; 1024];
            while let Ok(length) = stderr.read(&mut buffer) {
                if length == 0 {
                    break;
                }
                let chunk = &buffer[..length];
                let _ = io::stderr().write_all(chunk);
                if let Ok(mut log) = startup_log.lock() {
                    log.extend_from_slice(chunk);
                    let excess = log.len().saturating_sub(2000);
                    log.drain(..excess);
                }
            }
        });
        let (send, receive) = mpsc::sync_channel(1);
        thread::spawn(move || {
            let mut port_sender = Some(send);
            for line in BufReader::new(stdout)
                .lines()
                .map_while(std::result::Result::ok)
            {
                if let Some(port) = line
                    .strip_prefix("GameWaffle listening on http://localhost:")
                    .and_then(|port| port.parse::<u16>().ok())
                {
                    if let Some(sender) = port_sender.take() {
                        let _ = sender.send(port);
                    }
                } else {
                    eprintln!("{line}");
                }
            }
        });
        let port = match receive.recv_timeout(Duration::from_secs(90)) {
            Ok(port) => port,
            Err(_) => {
                drop(session);
                let _ = error_reader.join();
                let log = log.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
                let text = String::from_utf8_lossy(&log);
                return Err(if text.trim().is_empty() {
                    "Could not start the project editor. Check the Studio log.".into()
                } else {
                    text.trim().to_owned().into()
                });
            }
        };
        session.url = format!("http://127.0.0.1:{port}");
        Ok(session)
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        let _ = self.process.kill();
        let _ = self.process.wait();
    }
}
