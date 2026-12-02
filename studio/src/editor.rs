//! The desktop editor's native project API and compilation state.

use ed25519_dalek::SigningKey;
use gamewaffle_compiler::{
    build::{EditorBuild, compile_cartridge, compile_editor},
    format::format_script,
    project::{Changes, Error, ProjectStore},
    source::{read_script, text_with_layout},
};
use serde::Serialize;
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::{HashMap, VecDeque},
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
    sync::Arc,
};
use tempfile::NamedTempFile;
use tiny_http::Method;

type Result<T> = std::result::Result<T, Error>;
type Object = Map<String, Value>;
const MANIFEST: &str = "project.json";
const HISTORY_BYTES: usize = 96 * 1024 * 1024;

pub struct Reply {
    pub status: u16,
    pub mime: &'static str,
    pub bytes: Arc<[u8]>,
}

impl Reply {
    pub fn json(value: &impl Serialize) -> Result<Self> {
        Ok(Self::new(
            200,
            "application/json",
            serde_json::to_vec(value)?,
        ))
    }

    fn new(status: u16, mime: &'static str, bytes: impl Into<Arc<[u8]>>) -> Self {
        Self {
            status,
            mime,
            bytes: bytes.into(),
        }
    }

    fn error(status: u16, error: impl std::fmt::Display) -> Self {
        Self::new(
            status,
            "application/json",
            json!({"error":error.to_string()}).to_string().into_bytes(),
        )
    }
}

struct Build {
    game: Arc<[u8]>,
    preview: Arc<[u8]>,
    thumbnails: Arc<[u8]>,
    preview_key: String,
    room_authoring: std::collections::BTreeMap<String, Value>,
    shader_definitions: std::collections::BTreeMap<String, Value>,
}

impl Build {
    fn compile(store: &ProjectStore, key: &SigningKey) -> Result<Self> {
        let EditorBuild {
            cartridge,
            preview,
            thumbnails,
            room_authoring,
            shader_definitions,
        } = compile_editor(store, key)?;
        let mut data = Vec::new();
        ciborium::into_writer(&thumbnails, &mut data)?;
        let preview_key = format!("{:x}", Sha256::digest(&data));
        Ok(Self {
            game: cartridge.into(),
            preview: preview.into(),
            thumbnails: data.into(),
            preview_key,
            room_authoring,
            shader_definitions,
        })
    }
}

pub struct Editor {
    store: ProjectStore,
    display_path: PathBuf,
    key: SigningKey,
    build: Build,
    revision: u64,
    source_error: String,
    recovery: PathBuf,
    history: History,
}

impl Editor {
    pub fn open(project: &Path, home: &Path) -> Result<Self> {
        let store = ProjectStore::open(project)?;
        let mut random = [0u8; 32];
        getrandom::fill(&mut random)?;
        let key = SigningKey::from_bytes(&random);
        let build = Build::compile(&store, &key)?;
        let id = format!("{:x}", Sha256::digest(project.to_string_lossy().as_bytes()));
        Ok(Self {
            store,
            display_path: project.to_owned(),
            key,
            build,
            revision: 0,
            source_error: String::new(),
            recovery: home.join(".gamewaffle/recovery").join(id),
            history: History::default(),
        })
    }

    pub fn request(
        &mut self,
        method: &Method,
        path: &str,
        parameters: &HashMap<String, String>,
        data: &[u8],
    ) -> Reply {
        match self.route(method, path, parameters, data) {
            Ok(reply) => reply,
            Err(error) => Reply::error(400, error),
        }
    }

    fn route(
        &mut self,
        method: &Method,
        path: &str,
        parameters: &HashMap<String, String>,
        data: &[u8],
    ) -> Result<Reply> {
        match (method, path) {
            (&Method::Get, "/api/status") => {
                Reply::json(&json!({"revision":self.revision,"sourceError":self.source_error}))
            }
            (&Method::Get, "/api/project") => self.describe(),
            (&Method::Put, "/api/project") => {
                let value: Value = serde_json::from_slice(data)?;
                let changes = Changes::from([(MANIFEST.into(), Some(manifest_bytes(&value)?))]);
                self.commit(changes)?;
                Reply::json(&json!({"ok":true,"roomAuthoring":self.build.room_authoring}))
            }
            (&Method::Get, "/api/archive") => Ok(Reply::new(
                200,
                "application/octet-stream",
                self.store.export()?,
            )),
            (&Method::Get, "/api/thumbnails") => Ok(Reply::new(
                200,
                "application/octet-stream",
                Arc::clone(&self.build.thumbnails),
            )),
            (&Method::Get, "/api/preview") => Ok(Reply::new(
                200,
                "application/octet-stream",
                Arc::clone(&self.build.preview),
            )),
            (&Method::Get, "/game.waffle" | "/demo.waffle" | "/lan.waffle") => {
                let bytes = if let Some(locale) = parameters.get("locale") {
                    Arc::<[u8]>::from(compile_cartridge(&self.store, Some(locale), &self.key)?)
                } else {
                    Arc::clone(&self.build.game)
                };
                Ok(Reply::new(200, "application/octet-stream", bytes))
            }
            (&Method::Post, "/api/rebuild") => {
                self.reload()?;
                Reply::json(&json!({"ok":true}))
            }
            (&Method::Post, "/api/file-history") => {
                let input: Value = serde_json::from_slice(data)?;
                let id = input["id"].as_str().ok_or("File history has expired")?;
                let back = input["back"] == true;
                let changes = self.history.restore(id, back, &self.store)?;
                let project_changed = changes.contains_key(MANIFEST);
                self.commit(changes)?;
                Reply::json(&json!({"ok":true,"manifestChanged":project_changed}))
            }
            (&Method::Get, "/api/modules") => {
                let modules: Vec<_> = files(&self.store, "scripts/modules")?
                    .into_iter()
                    .filter_map(|path| {
                        let id = path.strip_prefix("scripts/modules/")?.strip_suffix(".ws")?;
                        valid_id(id).then(|| id.to_owned())
                    })
                    .collect();
                Reply::json(&modules)
            }
            (_, path) if path.starts_with("/api/recovery/") => recover(
                &self.recovery,
                method,
                &path["/api/recovery/".len()..],
                data,
            ),
            (_, path) if ScriptPath::parse(path).is_some() => {
                self.script(method, ScriptPath::parse(path).unwrap(), data)
            }
            _ => Ok(Reply::error(404, "Unknown editor route")),
        }
    }

    fn project(&self) -> Result<Value> {
        Ok(serde_json::from_slice(&self.store.read(MANIFEST)?)?)
    }

    fn describe(&self) -> Result<Reply> {
        let project = self.project()?;
        let mut backgrounds = Object::new();
        if let Some(rooms) = project["rooms"].as_object() {
            for (id, room) in rooms {
                let path = ScriptPath::Room(id);
                let (preferred, fallback) = path.paths(&project)?;
                let source = read_script(&self.store, &preferred, fallback.as_deref())?;
                let value = if let Some(source) = source {
                    source.unit["events"]["init"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .flat_map(|row| {
                            if row["op"] == "init_properties" {
                                row["body"].as_array().map_or(&[][..], Vec::as_slice).iter()
                            } else {
                                std::slice::from_ref(row).iter()
                            }
                        })
                        .filter(|row| row["op"] == "set_room_background_image")
                        .filter_map(|row| row["image"].as_str())
                        .next_back()
                        .unwrap_or_default()
                        .to_owned()
                } else {
                    room["backgroundImage"]
                        .as_str()
                        .unwrap_or_default()
                        .to_owned()
                };
                backgrounds.insert(id.clone(), value.into());
            }
        }
        let (preferred, fallback) = ScriptPath::Game.paths(&project)?;
        let script = read_script(&self.store, &preferred, fallback.as_deref())?.map(|source| {
            let mut out = Object::new();
            for key in ["declarations", "constants", "collections"] {
                if let Some(value) = source.unit.get(key) {
                    out.insert(key.into(), value.clone());
                }
            }
            Value::Object(out)
        });
        let assets: Vec<_> = files(&self.store, "assets")?
            .into_iter()
            .filter(|path| {
                suffix(path).is_some_and(|extension| {
                    matches!(
                        extension.as_str(),
                        "ase"
                            | "aseprite"
                            | "png"
                            | "jpg"
                            | "jpeg"
                            | "yaff"
                            | "wav"
                            | "opus"
                            | "ogg"
                            | "oga"
                            | "qoa"
                            | "mid"
                            | "midi"
                            | "sf2"
                            | "spv"
                            | "spirv"
                    )
                })
            })
            .collect();
        let art: Object = assets.iter().filter_map(|file|{
            let extension=suffix(file)?;
            if !matches!(extension.as_str(),"ase"|"aseprite"|"png"|"jpg"|"jpeg"){return None;}
            let description = self.store.read(file).and_then(|bytes|{
                let sheet = project["assetInfo"][file].get("sheet").cloned().map(serde_json::from_value).transpose()?;
                let image = gamewaffle_compiler::art::read_art(&extension,&bytes,sheet.as_ref())?;
                let revision = format!("{:x}",Sha256::digest(&bytes));
                Ok(json!({"tags":image.tags.iter().map(|tag|&tag.name).collect::<Vec<_>>(),
                    "width":image.width,"height":image.height,"frames":image.frames.len(),"revision":revision}))
            }).unwrap_or_else(|error|json!({"error":error.to_string(),"tags":[]}));
            Some((file.clone(),description))
        }).collect();
        Reply::json(
            &json!({"path":self.display_path,"project":project,"gameScript":script,
            "revision":self.revision,"previewKey":self.build.preview_key,"roomAuthoring":self.build.room_authoring,
            "roomBackgrounds":backgrounds,"shaderDefinitions":self.build.shader_definitions,"assets":assets,"art":art}),
        )
    }

    fn reload(&mut self) -> Result<()> {
        if self.store.is_archive() {
            let reopened = ProjectStore::open(&self.display_path)?;
            let build = Build::compile(&reopened, &self.key)?;
            self.store = reopened;
            self.update(build);
        } else {
            let build = Build::compile(&self.store, &self.key)?;
            self.update(build);
        }
        Ok(())
    }

    fn update(&mut self, build: Build) {
        self.build = build;
        self.revision += 1;
        self.source_error.clear();
    }

    fn commit(&mut self, changes: Changes) -> Result<()> {
        let key = &self.key;
        let build = self
            .store
            .save_validated(changes, |draft| Build::compile(draft, key))?;
        self.update(build);
        Ok(())
    }

    fn script(&mut self, method: &Method, script: ScriptPath<'_>, data: &[u8]) -> Result<Reply> {
        let mut project = self.project()?;
        let (preferred, fallback) = script.paths(&project)?;
        let stored = read_script(&self.store, &preferred, fallback.as_deref())?;
        match *method {
            Method::Get => {
                let mut unit = stored
                    .map(|source| {
                        let mut unit = source.unit;
                        if let Some(text) = source.text {
                            unit["source"] = text.into();
                        }
                        if let Some(layout) = source.layout {
                            unit["layout"] = layout;
                        }
                        unit
                    })
                    .unwrap_or_else(|| json!({"events":{},"routines":{},"imports":[]}));
                if matches!(script, ScriptPath::Game) {
                    for key in ["menus", "controls"] {
                        if unit["declarations"].get(key).is_none() && !project[key].is_null() {
                            unit["declarations"][key] = project[key].clone();
                        }
                    }
                }
                Reply::json(&unit)
            }
            Method::Put => {
                let unit: Value = serde_json::from_slice(data)?;
                if !matches!(script, ScriptPath::Game)
                    && (unit.get("declarations").is_some() || unit.get("collections").is_some())
                {
                    return Err("Move game declarations into the Game script".into());
                }
                let formatted = format_script(&unit)?;
                let text = unit["source"].as_str().unwrap_or(&formatted);
                let parsed = gamewaffle_compiler::script::parse_script(text)?;
                let has_blocks = unit.get("events").is_some() || unit.get("routines").is_some();
                if unit["source"].is_string() && has_blocks && format_script(&parsed)? != formatted
                {
                    return Err("Text and blocks differ".into());
                }
                if matches!(script, ScriptPath::Module(_))
                    && parsed["events"]
                        .as_object()
                        .is_some_and(|events| !events.is_empty())
                {
                    return Err("Modules can contain procedures and functions only".into());
                }
                let file = if prefer_native_text(&preferred) {
                    preferred
                } else {
                    script.default_path()
                };
                let persisted = text_with_layout(text, unit.get("layout"))?;
                script.update_project(&mut project, &file);
                let changes = Changes::from([
                    (file.clone(), Some(persisted.into_bytes())),
                    (MANIFEST.into(), Some(manifest_bytes(&project)?)),
                ]);
                let records = self.history.plan(&self.store, &changes)?;
                self.commit(changes)?;
                let edit = self.history.record(records);
                Reply::json(
                    &json!({"ok":true,"path":file,"source":text,"edit":edit,"roomAuthoring":self.build.room_authoring}),
                )
            }
            _ => Ok(Reply::error(405, "Method not allowed")),
        }
    }
}

#[derive(Clone, Copy)]
enum ScriptPath<'a> {
    Game,
    Room(&'a str),
    Entity(&'a str),
    Tile(&'a str),
    Module(&'a str),
}

impl<'a> ScriptPath<'a> {
    fn parse(path: &'a str) -> Option<Self> {
        let route = path.strip_prefix("/api/")?;
        if route == "game-script" {
            return Some(Self::Game);
        }
        let (kind, rest) = route.split_once('/')?;
        let id = if kind == "tile-script" {
            if let Some((id, variant)) = rest.split_once('/') {
                if !(1..=4).contains(&variant.len())
                    || !variant.bytes().all(|byte| byte.is_ascii_digit())
                {
                    return None;
                }
                id
            } else {
                rest
            }
        } else {
            rest
        };
        if !valid_id(id) {
            return None;
        }
        Some(match kind {
            "room-script" => Self::Room(id),
            "script" => Self::Entity(id),
            "tile-script" => Self::Tile(id),
            "module" => Self::Module(id),
            _ => return None,
        })
    }

    fn default_path(self) -> String {
        match self {
            Self::Game => "scripts/game.ws".into(),
            Self::Room(id) => format!("scripts/rooms/{id}.ws"),
            Self::Entity(id) => format!("scripts/sprites/{id}.ws"),
            Self::Tile(id) => format!("scripts/tiles/{id}.ws"),
            Self::Module(id) => format!("scripts/modules/{id}.ws"),
        }
    }

    fn project_key(self) -> Option<(&'static str, &'a str)> {
        match self {
            Self::Room(id) => Some(("rooms", id)),
            Self::Entity(id) => Some(("sprites", id)),
            Self::Tile(id) => Some(("tiles", id)),
            _ => None,
        }
    }

    fn paths(self, project: &Value) -> Result<(String, Option<String>)> {
        let configured = if matches!(self, Self::Game) {
            project["gameScript"].as_str()
        } else if let Some((collection, id)) = self.project_key() {
            project[collection].get(id).ok_or(match self {
                Self::Room(..) => "Unknown room",
                Self::Tile(..) => "Unknown tile tag",
                _ => "Unknown entity type",
            })?["script"]
                .as_str()
        } else {
            None
        };
        if let Some(path) = configured {
            return Ok((path.into(), None));
        }
        let path = self.default_path();
        let legacy = if matches!(self, Self::Game | Self::Room(..) | Self::Tile(..)) {
            Some(path.trim_end_matches(".ws").to_owned() + ".cbor")
        } else {
            None
        };
        Ok((path, legacy))
    }

    fn update_project(self, project: &mut Value, file: &str) {
        if matches!(self, Self::Game) {
            project["gameScript"] = file.into();
            if let Some(project) = project.as_object_mut() {
                for key in [
                    "variables",
                    "flags",
                    "events",
                    "controls",
                    "menus",
                    "camera",
                    "minimap",
                ] {
                    project.shift_remove(key);
                }
            }
        } else if let Some((collection, id)) = self.project_key() {
            project[collection][id]["script"] = file.into();
            if matches!(self, Self::Room(..))
                && let Some(room) = project[collection][id].as_object_mut()
            {
                for key in [
                    "cameraZoom",
                    "cameraBottomInset",
                    "border",
                    "closedEdges",
                    "gravity",
                    "background",
                    "backgroundImage",
                    "backgroundParallax",
                    "ySort",
                    "music",
                    "ambience",
                    "shader",
                    "groupCamera",
                ] {
                    room.shift_remove(key);
                }
            }
        }
    }
}

fn prefer_native_text(path: &str) -> bool {
    path.ends_with(".ws")
}

fn recover(folder: &Path, method: &Method, key: &str, data: &[u8]) -> Result<Reply> {
    let file = folder.join(format!("{:x}.json", Sha256::digest(key.as_bytes())));
    match *method {
        Method::Get => match fs::read(&file) {
            Ok(data) => Ok(Reply::new(200, "application/json", data)),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Reply::json(&Value::Null),
            Err(error) => Err(error.into()),
        },
        Method::Delete => {
            if let Err(error) = fs::remove_file(file)
                && error.kind() != io::ErrorKind::NotFound
            {
                return Err(error.into());
            }
            Reply::json(&Value::Null)
        }
        Method::Put => {
            let _: Value = serde_json::from_slice(data)?;
            fs::create_dir_all(folder)?;
            let mut temp = NamedTempFile::new_in(folder)?;
            temp.write_all(data)?;
            temp.persist(file).map_err(|error| error.error)?;
            Reply::json(&Value::Null)
        }
        _ => Ok(Reply::error(405, "Method not allowed")),
    }
}

fn files(store: &ProjectStore, folder: &str) -> Result<Vec<String>> {
    match store.list(folder) {
        Ok(files) => Ok(files),
        Err(error) if missing(error.as_ref()) => Ok(Vec::new()),
        Err(error) => Err(error),
    }
}

fn missing(error: &(dyn std::error::Error + 'static)) -> bool {
    error
        .downcast_ref::<io::Error>()
        .is_some_and(|error| error.kind() == io::ErrorKind::NotFound)
}

fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
}

fn suffix(path: &str) -> Option<String> {
    Path::new(path)
        .extension()?
        .to_str()
        .map(str::to_ascii_lowercase)
}

fn manifest_bytes(value: &Value) -> Result<Vec<u8>> {
    let mut bytes = serde_json::to_vec_pretty(value)?;
    bytes.push(b'\n');
    Ok(bytes)
}

#[derive(Default)]
struct History {
    entries: VecDeque<Edit>,
    bytes: usize,
    next: u64,
}

struct Edit {
    id: String,
    files: Vec<EditFile>,
    size: usize,
}

struct EditFile {
    path: String,
    before: Option<Vec<u8>>,
    after: Option<Vec<u8>>,
}

impl History {
    fn plan(&self, store: &ProjectStore, changes: &Changes) -> Result<Vec<EditFile>> {
        changes
            .iter()
            .map(|(path, after)| {
                Ok(EditFile {
                    path: path.clone(),
                    before: read_optional(store, path)?,
                    after: after.clone(),
                })
            })
            .collect()
    }

    fn record(&mut self, files: Vec<EditFile>) -> String {
        self.next += 1;
        let id = self.next.to_string();
        let size = files
            .iter()
            .map(|file| {
                file.before.as_ref().map_or(0, Vec::len) + file.after.as_ref().map_or(0, Vec::len)
            })
            .sum();
        self.entries.push_back(Edit {
            id: id.clone(),
            files,
            size,
        });
        self.bytes += size;
        while self.bytes > HISTORY_BYTES || self.entries.len() > 50 {
            self.bytes -= self.entries.pop_front().expect("nonempty history").size;
        }
        id
    }

    fn restore(&self, id: &str, back: bool, store: &ProjectStore) -> Result<Changes> {
        let entry = self
            .entries
            .iter()
            .find(|entry| entry.id == id)
            .ok_or("File history has expired")?;
        entry
            .files
            .iter()
            .map(|file| {
                let (expected, updated) = if back {
                    (&file.after, &file.before)
                } else {
                    (&file.before, &file.after)
                };
                if &read_optional(store, &file.path)? != expected {
                    return Err(format!(
                        "The source file changed outside this edit: {}",
                        file.path
                    )
                    .into());
                }
                Ok((file.path.clone(), updated.clone()))
            })
            .collect()
    }
}

fn read_optional(store: &ProjectStore, path: &str) -> Result<Option<Vec<u8>>> {
    match store.read(path) {
        Ok(value) => Ok(Some(value.into_owned())),
        Err(error) if missing(error.as_ref()) => Ok(None),
        Err(error) => Err(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> (tempfile::TempDir, PathBuf) {
        let folder = tempfile::tempdir().unwrap();
        let project = folder.path().join("project");
        fs::create_dir(&project).unwrap();
        fs::write(
            project.join(MANIFEST),
            r#"{
            "name":"Native Studio test","start":"first","tileSize":16,
            "rooms":{"first":{"cols":24,"rows":16,"entities":[],"layers":[]}}
        }"#,
        )
        .unwrap();
        (folder, project)
    }

    fn send(editor: &mut Editor, method: Method, path: &str, value: Value) -> Reply {
        editor.request(
            &method,
            path,
            &HashMap::new(),
            &serde_json::to_vec(&value).unwrap(),
        )
    }

    fn json_reply(response: Reply) -> Value {
        assert_eq!(
            response.status,
            200,
            "{}",
            String::from_utf8_lossy(&response.bytes)
        );
        serde_json::from_slice(&response.bytes).unwrap()
    }

    #[test]
    fn edits_projects_and_keeps_invalid_drafts_off_disk() {
        let (folder, project) = fixture();
        let mut editor = Editor::open(&project, folder.path()).unwrap();
        let initial = json_reply(send(&mut editor, Method::Get, "/api/project", Value::Null));
        let original = fs::read(project.join(MANIFEST)).unwrap();
        let mut change = initial["project"].clone();
        change["start"] = "missing".into();
        assert_eq!(
            send(&mut editor, Method::Put, "/api/project", change.clone()).status,
            400
        );
        assert_eq!(fs::read(project.join(MANIFEST)).unwrap(), original);
        change["start"] = "first".into();
        change["name"] = "Renamed".into();
        assert!(json_reply(send(&mut editor, Method::Put, "/api/project", change))["ok"] == true);
        let output = json_reply(send(&mut editor, Method::Get, "/api/project", Value::Null));
        assert_eq!(output["project"]["name"], "Renamed");
        assert_eq!(output["revision"], 1);
        let preview = send(&mut editor, Method::Get, "/api/preview", Value::Null);
        assert_eq!(&preview.bytes[..6], b"GWAF\0\x03");
    }

    #[test]
    fn saves_source_layout_and_can_undo_and_redo() {
        let (folder, project) = fixture();
        let mut editor = Editor::open(&project, folder.path()).unwrap();
        let source = "on init\n camera_zoom(2)\nend\n";
        let edit = json_reply(send(
            &mut editor,
            Method::Put,
            "/api/room-script/first",
            json!({
                "source":source,"layout":{"init":[30,40]}
            }),
        ));
        let saved = json_reply(send(
            &mut editor,
            Method::Get,
            "/api/room-script/first",
            Value::Null,
        ));
        assert_eq!(saved["source"], source);
        assert_eq!(saved["layout"], json!({"init":[30,40]}));
        let undo = json_reply(send(
            &mut editor,
            Method::Post,
            "/api/file-history",
            json!({"id":edit["edit"],"back":true}),
        ));
        assert!(undo["manifestChanged"] == true);
        assert!(!project.join("scripts/rooms/first.ws").exists());
        json_reply(send(
            &mut editor,
            Method::Post,
            "/api/file-history",
            json!({"id":edit["edit"],"back":false}),
        ));
        assert!(project.join("scripts/rooms/first.ws").is_file());
    }
}
