//! The desktop editor's native project API and compilation state.

use crate::{names, uploads};
use ed25519_dalek::SigningKey;
#[cfg(not(target_arch = "wasm32"))]
use ed25519_dalek::pkcs8::DecodePrivateKey;
#[cfg(not(target_arch = "wasm32"))]
use gamewaffle_compiler::build::compile_editor_with_previews;
use gamewaffle_compiler::{
    build::{EditorBuild, PlaytestPlayer, Thumbnails, compile_cartridge, compile_editor, playtest_cartridge},
    font,
    format::format_script,
    game::GameDeclarations,
    initial::Scope,
    modules::load_modules_for,
    project::{Changes, Error, ProjectStore},
    script::parse_script_with_locations,
    seeds,
    source::{assembly_metadata,assembly_metadata_document,decode_assembly_with_metadata,metadata_path,read_script, read_tile_source, text_with_layout},
};
use http::Method;
use serde::Serialize;
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, HashMap, VecDeque},
    io,
    path::{Path, PathBuf},
    sync::Arc,
};
#[cfg(not(target_arch = "wasm32"))]
use std::{fs, io::Write, sync::OnceLock};
#[cfg(not(target_arch = "wasm32"))]
use tempfile::NamedTempFile;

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
    fn binary(value: &impl Serialize) -> Result<Self> {
        let mut data = Vec::new();
        ciborium::into_writer(value, &mut data)?;
        Ok(Self::new(200, "application/octet-stream", data))
    }

    pub fn json(value: &impl Serialize) -> Result<Self> {
        Ok(Self::new(
            200,
            "application/json",
            serde_json::to_vec(value)?,
        ))
    }

    pub fn new(status: u16, mime: &'static str, bytes: impl Into<Arc<[u8]>>) -> Self {
        Self {
            status,
            mime,
            bytes: bytes.into(),
        }
    }

    pub fn error(status: u16, error: impl std::fmt::Display) -> Self {
        Self::new(
            status,
            "application/json",
            json!({"error":error.to_string()}).to_string().into_bytes(),
        )
    }
}

#[derive(Default)]
struct Build {
    game: Arc<[u8]>,
    preview: Arc<[u8]>,
    thumbnails: Arc<[u8]>,
    preview_key: String,
    room_authoring: std::collections::BTreeMap<String, Value>,
    shader_definitions: std::collections::BTreeMap<String, Value>,
    entity_behavior: std::collections::BTreeMap<String, (bool, bool)>,
    warnings: Vec<String>,
}

impl Build {
    fn compile(store: &ProjectStore, key: &SigningKey) -> Result<Self> {
        Self::from_compiled(compile_editor(store, key)?)
    }

    fn encode_previews(thumbnails: &Thumbnails) -> Result<(Arc<[u8]>, String)> {
        let mut data = Vec::new();
        ciborium::into_writer(thumbnails, &mut data)?;
        let key = format!("{:x}", Sha256::digest(&data));
        Ok((data.into(), key))
    }

    fn from_compiled(compiled: EditorBuild) -> Result<Self> {
        let EditorBuild {
            cartridge,
            preview,
            thumbnails,
            room_authoring,
            shader_definitions,
            entity_behavior,
            warnings,
        } = compiled;
        gamewaffle_runtime::Runtime::validate_project_cartridge(&cartridge)?;
        let (thumbnails, preview_key) = Self::encode_previews(&thumbnails)?;
        Ok(Self {
            game: cartridge.into(),
            preview: preview.into(),
            thumbnails,
            preview_key,
            room_authoring,
            shader_definitions,
            entity_behavior,
            warnings,
        })
    }
}

#[cfg(not(target_arch = "wasm32"))]
enum InitialBuild {
    Previews(Arc<[u8]>, String),
    Complete(Result<Build>),
}

#[cfg(not(target_arch = "wasm32"))]
fn signing_key() -> Result<SigningKey> {
    static KEY: OnceLock<SigningKey> = OnceLock::new();
    if let Some(key) = KEY.get() {
        return Ok(key.clone());
    }
    let key = if let Some(path) = std::env::var_os("GAMEWAFFLE_SIGNING_KEY") {
        let data = fs::read(path)?;
        if data.starts_with(b"-----BEGIN") {
            SigningKey::from_pkcs8_pem(std::str::from_utf8(&data)?)
        } else {
            SigningKey::from_pkcs8_der(&data)
        }
        .map_err(|_| "Use an Ed25519 PKCS#8 cartridge signing key")?
    } else {
        let mut random = [0u8; 32];
        getrandom::fill(&mut random)?;
        SigningKey::from_bytes(&random)
    };
    Ok(KEY.get_or_init(|| key).clone())
}

pub struct Editor {
    store: ProjectStore,
    display_path: PathBuf,
    key: SigningKey,
    build: Build,
    #[cfg(not(target_arch = "wasm32"))]
    initial_build: Option<std::sync::mpsc::Receiver<InitialBuild>>,
    #[cfg(not(target_arch = "wasm32"))]
    initial_build_pending: bool,
    revision: u64,
    source_error: String,
    #[cfg(not(target_arch = "wasm32"))]
    recovery: PathBuf,
    history: History,
    #[cfg(not(target_arch = "wasm32"))]
    directory: Option<DirectoryState>,
    #[cfg(not(target_arch = "wasm32"))]
    external_edits: HashMap<String, ExternalEdit>,
}

#[cfg(not(target_arch = "wasm32"))]
struct ExternalEdit {
    _directory: tempfile::TempDir,
    file: PathBuf,
    saved: Vec<u8>,
    observed: Option<FileStamp>,
}

#[derive(PartialEq, Eq)]
#[cfg(not(target_arch = "wasm32"))]
struct FileStamp {
    modified: std::time::SystemTime,
    bytes: u64,
}

#[cfg(not(target_arch = "wasm32"))]
impl FileStamp {
    fn read(path: &Path) -> Option<Self> {
        let file = fs::metadata(path).ok()?;
        Some(Self {
            modified: file.modified().ok()?,
            bytes: file.len(),
        })
    }
}

#[cfg(not(target_arch = "wasm32"))]
struct DirectoryState {
    files: HashMap<String, FileStamp>,
}

#[cfg(not(target_arch = "wasm32"))]
impl DirectoryState {
    fn scan(store: &ProjectStore) -> Result<Self> {
        let mut state = Self {
            files: HashMap::new(),
        };
        let mut sources = files(store, "assets")?;
        sources.extend(files(store, "scripts")?);
        sources.push(MANIFEST.into());
        for file in sources {
            if let Some(stamp) = FileStamp::read(&store.root().join(&file)) {
                state.files.insert(file, stamp);
            }
        }
        Ok(state)
    }
}

impl Editor {
    #[cfg(not(target_arch = "wasm32"))]
    pub fn open(project: &Path, home: &Path) -> Result<Self> {
        let mut editor = Self::open_manifest(project, home)?;
        editor.build = Build::compile(&editor.store, &editor.key)?;
        Ok(editor)
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn open_background(project: &Path, home: &Path) -> Result<Self> {
        let mut editor = Self::open_manifest(project, home)?;
        editor.initial_build_pending = true;
        Ok(editor)
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn start_initial_build(&mut self) -> Result<()> {
        if !std::mem::take(&mut self.initial_build_pending) {
            return Ok(());
        }
        let project = self.store.root().to_owned();
        let key = self.key.clone();
        let (sender, receiver) = std::sync::mpsc::channel();
        std::thread::Builder::new().name("studio-initial-build".into()).spawn(move || {
            let result = ProjectStore::open(&project).and_then(|store| {
                let compiled = compile_editor_with_previews(&store, &key, &|thumbnails| {
                    let (bytes, key) = Build::encode_previews(thumbnails)?;
                    sender.send(InitialBuild::Previews(bytes, key)).map_err(|_| "Project closed")?;
                    Ok(())
                })?;
                Build::from_compiled(compiled)
            });
            let _ = sender.send(InitialBuild::Complete(result));
        })?;
        self.initial_build = Some(receiver);
        Ok(())
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn open_manifest(project: &Path, home: &Path) -> Result<Self> {
        let store = ProjectStore::open(project)?;
        let manifest: Value = serde_json::from_slice(&store.read(MANIFEST)?)?;
        if !manifest["rooms"].as_object().is_some_and(|rooms| !rooms.is_empty()) {
            return Err("The project needs at least one room".into());
        }
        let key = signing_key()?;
        let directory = if store.is_archive() {
            None
        } else {
            Some(DirectoryState::scan(&store)?)
        };
        let id = format!("{:x}", Sha256::digest(project.to_string_lossy().as_bytes()));
        Ok(Self {
            store,
            display_path: project.to_owned(),
            key,
            build: Build::default(),
            initial_build: None,
            initial_build_pending: false,
            revision: 0,
            source_error: String::new(),
            recovery: home.join(".gamewaffle/recovery").join(id),
            history: History::default(),
            directory,
            external_edits: HashMap::new(),
        })
    }

    #[cfg(target_arch = "wasm32")]
    pub fn open_memory(
        store: ProjectStore,
        label: &str,
        signing_seed: [u8; 32],
        revision: u64,
    ) -> Result<Self> {
        let key = SigningKey::from_bytes(&signing_seed);
        let build = Build::compile(&store, &key)?;
        Ok(Self {
            store,
            display_path: label.into(),
            key,
            build,
            revision,
            source_error: String::new(),
            history: History::default(),
        })
    }

    #[cfg(target_arch = "wasm32")]
    pub fn take_changes(&mut self) -> Changes {
        self.store.take_changes()
    }

    #[cfg(target_arch = "wasm32")]
    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn request(
        &mut self,
        method: &Method,
        path: &str,
        parameters: &HashMap<String, String>,
        data: &[u8],
    ) -> Reply {
        #[cfg(not(target_arch = "wasm32"))]
        {
            let needs_build = matches!(path, "/api/thumbnails" | "/api/preview" | "/api/playtest-cartridge" | "/game.waffle" | "/demo.waffle" | "/lan.waffle")
                || (path == "/api/project" && !parameters.contains_key("manifest"));
            if needs_build && method == Method::GET && let Err(error) = self.start_initial_build() {
                self.source_error = error.to_string();
                self.revision += 1;
            }
            self.finish_initial_build();
        }
        if self.is_building() && method != Method::GET && !path.starts_with("/api/recovery/")
            && !matches!(path, "/api/modules" | "/api/tile-previews" | "/api/bitfont")
        {
            return Reply::error(503, "Studio is preparing the project's first build");
        }
        if (path == "/api/thumbnails" && self.build.thumbnails.is_empty())
            || (self.build.game.is_empty()
                && matches!(path, "/api/preview" | "/api/playtest-cartridge" | "/game.waffle" | "/demo.waffle" | "/lan.waffle"))
        {
            return if self.is_building() {
                Reply::error(503, "Studio is preparing the project's first build")
            } else {
                Reply::error(422, &self.source_error)
            };
        }
        match self.route(method, path, parameters, data) {
            Ok(reply) => reply,
            Err(error) => Reply::error(400, error),
        }
    }

    fn is_building(&self) -> bool {
        #[cfg(not(target_arch = "wasm32"))]
        { self.initial_build_pending || self.initial_build.is_some() }
        #[cfg(target_arch = "wasm32")]
        { false }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn finish_initial_build(&mut self) {
        let Some(worker) = &self.initial_build else { return };
        let result = loop {
            match worker.try_recv() {
                Ok(InitialBuild::Previews(bytes, key)) => {
                    self.build.thumbnails = bytes;
                    self.build.preview_key = key;
                }
                Ok(InitialBuild::Complete(result)) => break result,
                Err(std::sync::mpsc::TryRecvError::Empty) => return,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => break Err("The project build worker stopped".into()),
            }
        };
        self.initial_build = None;
        match result {
            Ok(build) => self.update(build),
            Err(error) => {
                self.source_error = error.to_string();
                self.revision += 1;
            }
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
            (&Method::GET, "/api/status") => {
                Reply::json(&json!({"revision":self.revision,"previewKey":self.build.preview_key,"sourceError":self.source_error,"assetWarnings":self.build.warnings,"building":self.is_building()}))
            }
            (&Method::GET, "/api/project") if parameters.contains_key("manifest") => Reply::json(&json!({
                "path":self.display_path,"project":self.describe_behavior(self.project()?),"building":self.is_building(),
                "previewKey":self.build.preview_key,"assemblyScript":gamewaffle_compiler::v3::available()
            })),
            (&Method::GET, "/api/project") => self.describe(),
            (&Method::PUT, "/api/project") => {
                let value: Value = serde_json::from_slice(data)?;
                let changes = self.project_changes(&value)?;
                self.commit(changes)?;
                Reply::json(&json!({"ok":true,"roomAuthoring":self.build.room_authoring}))
            }
            #[cfg(not(target_arch = "wasm32"))]
            (&Method::POST, "/api/open-asset") => {
                if data.len() > 8192 {
                    return Err("Choose a project asset".into());
                }
                let input: Value = serde_json::from_slice(data)?;
                let path = input["path"].as_str().ok_or("Choose a project asset")?;
                self.open_asset(path)?;
                Reply::json(&json!({"ok":true}))
            }
            (&Method::POST, "/api/assets") => self.upload(ciborium::from_reader(data)?),
            (&Method::POST, "/api/import") => self.import(parameters, data),
            (&Method::POST, "/api/shaders/preview") => {
                if data.len() > 65536 {
                    return Err("Shader graph exceeds 64 KiB".into());
                }
                Reply::json(
                    &gamewaffle_compiler::shader::compile_graph(&serde_json::from_slice(data)?)?
                        .preview,
                )
            }
            (&Method::POST, "/api/shaders") => {
                if data.len() > 65536 {
                    return Err("Shader graph exceeds 64 KiB".into());
                }
                self.save_shader(&serde_json::from_slice(data)?)
            }
            (&Method::POST, "/api/bitfont") => {
                let config: Value = serde_json::from_slice(data)?;
                let path = config["source"]
                    .as_str()
                    .filter(|file| file.starts_with("assets/"))
                    .ok_or("Choose a YAFF, Aseprite, or PNG font source")?;
                Reply::json(&font::inspect(
                    &config,
                    &uploads::extension(path),
                    &self.store.read(path)?,
                )?)
            }
            (&Method::POST, "/api/tile-previews") => Reply::binary(&uploads::tile_previews(
                &serde_json::from_slice(data)?,
                &self.store,
            )?),
            (&Method::GET, "/api/room-art") => {
                let file = parameters.get("path").ok_or("Choose a project image")?;
                let mut frame = 0;
                let mut sheet = Value::Null;
                if let Some(value) = parameters.get("frame") {
                    frame = value
                        .parse()
                        .map_err(|_| "Choose an available image frame")?;
                    sheet = self.project()?["assetInfo"][file]["sheet"].clone();
                }
                let png = uploads::project_art(file, &self.store, &sheet)?.frame_png(frame)?;
                Ok(Reply::new(200, "image/png", png))
            }
            (&Method::POST, "/api/modules") => {
                let input: Value = serde_json::from_slice(data)?;
                Reply::json(&load_modules_for(
                    &input,
                    &self.store,
                    input["moduleName"].as_str(),
                )?)
            }
            (&Method::POST, path) if path.starts_with("/api/room-copy/") => self.room_copy(
                &path["/api/room-copy/".len()..],
                &serde_json::from_slice(data)?,
            ),
            (&Method::POST, path) if path.starts_with("/api/room-player/") => self.room_player(
                &path["/api/room-player/".len()..],
                &serde_json::from_slice(data)?,
            ),
            (&Method::GET, "/api/archive") => Ok(Reply::new(
                200,
                "application/octet-stream",
                self.store.export()?,
            )),
            (&Method::GET, "/api/thumbnails") => Ok(Reply::new(
                200,
                "application/octet-stream",
                Arc::clone(&self.build.thumbnails),
            )),
            (&Method::GET, "/api/preview") => Ok(Reply::new(
                200,
                "application/octet-stream",
                Arc::clone(&self.build.preview),
            )),
            (&Method::GET, "/api/playtest-cartridge") => {
                let field = |name| parameters.get(name).map(String::as_str).filter(|value| !value.is_empty())
                    .ok_or("Choose a player from another room");
                let room = field("room")?;
                let spawn_cell = self.build.room_authoring.get(room).and_then(|room| room["playtestSpawn"].as_array())
                    .and_then(|point| Some([u32::try_from(point.first()?.as_u64()?).ok()?, u32::try_from(point.get(1)?.as_u64()?).ok()?]));
                let player = PlaytestPlayer { room, source_room: field("playerRoom")?, entity: field("playerEntity")?, spawn_cell };
                let bytes = playtest_cartridge(&self.build.game, &self.key, player)?;
                Ok(Reply::new(200, "application/octet-stream", bytes))
            }
            (&Method::GET, "/game.waffle" | "/demo.waffle" | "/lan.waffle") => {
                let bytes = if let Some(locale) = parameters.get("locale") {
                    Arc::<[u8]>::from(compile_cartridge(&self.store, Some(locale), &self.key)?)
                } else {
                    Arc::clone(&self.build.game)
                };
                Ok(Reply::new(200, "application/octet-stream", bytes))
            }
            (&Method::POST, "/api/rebuild") => {
                self.reload()?;
                Reply::json(&json!({"ok":true}))
            }
            (&Method::POST, "/api/file-history") => {
                let input: Value = serde_json::from_slice(data)?;
                let id = input["id"].as_str().ok_or("File history has expired")?;
                let back = input["back"] == true;
                let changes = self.history.restore(id, back, &self.store)?;
                let project_changed = changes.contains_key(MANIFEST);
                self.commit(changes)?;
                Reply::json(&json!({"ok":true,"manifestChanged":project_changed}))
            }
            (&Method::GET, "/api/modules") => {
                let modules: std::collections::BTreeSet<_> = files(&self.store, "scripts/modules")?
                    .into_iter()
                    .filter_map(|path| {
                        let rest=path.strip_prefix("scripts/modules/")?;let id=rest.strip_suffix(".as").or_else(||rest.strip_suffix(".ws"))?;
                        valid_id(id).then(|| id.to_owned())
                    })
                    .collect();
                Reply::json(&modules)
            }
            #[cfg(not(target_arch = "wasm32"))]
            (_, path) if path.starts_with("/api/recovery/") => recover(
                &self.recovery,
                method,
                &path["/api/recovery/".len()..],
                data,
            ),
            (_, path) if ScriptPath::parse(path).is_some() => self.script(
                method,
                ScriptPath::parse(path).unwrap(),
                data,
                parameters.contains_key("debug"),
            ),
            _ => Ok(Reply::error(404, "Unknown editor route")),
        }
    }

    fn project(&self) -> Result<Value> {
        Ok(serde_json::from_slice(&self.store.read(MANIFEST)?)?)
    }

    fn describe(&self) -> Result<Reply> {
        Reply::json(&self.description(self.project()?)?)
    }

    fn describe_behavior(&self, mut project: Value) -> Value {
        let players: std::collections::HashSet<_> = project["rooms"]
            .as_object()
            .into_iter()
            .flat_map(|rooms| rooms.values())
            .flat_map(|room| room["entities"].as_array().into_iter().flatten())
            .filter(|entity| entity["standardMovement"] == true)
            .filter_map(|entity| entity["sprite"].as_str().map(str::to_owned))
            .collect();
        if let Some(sprites) = project["sprites"].as_object_mut() {
            for (id, entity) in sprites {
                if let Some(&(gravity, jump)) = self.build.entity_behavior.get(id) {
                    if entity["gravityMode"].is_null() {
                        entity["gravityMode"] = if gravity { "script" } else { "room" }.into();
                    }
                    if players.contains(id) && entity["legacyBuiltInJump"].is_null() {
                        entity["legacyBuiltInJump"] = (!jump).into();
                    }
                }
            }
        }
        project
    }

    fn description(&self, project: Value) -> Result<Value> {
        let project = self.describe_behavior(project);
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
        let module_types=if project["scriptRuntime"]=="v3" {
            gamewaffle_compiler::game::module_classes(&self.store)?
        } else {Object::new()};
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
                let tag_frames: BTreeMap<_, _> = image.tags.iter().map(|tag| (&tag.name, tag.indices())).collect();
                Ok(json!({"tags":image.tags.iter().map(|tag|&tag.name).collect::<Vec<_>>(),"tagFrames":tag_frames,
                    "width":image.width,"height":image.height,"frames":image.frames.len(),"revision":revision}))
            }).unwrap_or_else(|error|json!({"error":error.to_string(),"tags":[]}));
            Some((file.clone(),description))
        }).collect();
        Ok(
            json!({"path":self.display_path,"project":project,"gameScript":script,"moduleTypes":module_types,
            "revision":self.revision,"previewKey":self.build.preview_key,"roomAuthoring":self.build.room_authoring,"building":self.is_building(),
            "assetWarnings":self.build.warnings,
            "roomBackgrounds":backgrounds,"shaderDefinitions":self.build.shader_definitions,"assets":assets,"art":art}),
        )
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn open_asset(&mut self, path: &str) -> Result<()> {
        if !uploads::listed(&uploads::extension(path))
            || !files(&self.store, "assets")?
                .iter()
                .any(|file| file == path)
        {
            return Err("Choose an asset from the project".into());
        }
        let file = if self.store.is_archive() {
            if !self.external_edits.contains_key(path) {
                let directory = tempfile::Builder::new()
                    .prefix("gamewaffle-art-")
                    .tempdir()?;
                let file = directory
                    .path()
                    .join(Path::new(path).file_name().ok_or("Missing asset name")?);
                let saved = self.store.read(path)?.into_owned();
                fs::write(&file, &saved)?;
                let observed = FileStamp::read(&file);
                self.external_edits.insert(
                    path.into(),
                    ExternalEdit {
                        _directory: directory,
                        file,
                        saved,
                        observed,
                    },
                );
            }
            self.external_edits[path].file.clone()
        } else {
            let file = self.store.root().join(path).canonicalize()?;
            if !file.starts_with(self.store.root())
                || uploads::extension(path) != uploads::extension(&file.to_string_lossy())
            {
                return Err("Choose a project asset with a matching extension".into());
            }
            file
        };
        open::that_detached(file)?;
        Ok(())
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn poll_external_changes(&mut self) {
        self.finish_initial_build();
        if self.is_building() {
            return;
        }
        if let Err(error) = self.refresh_external_changes() {
            self.source_error = error.to_string();
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn refresh_external_changes(&mut self) -> Result<()> {
        if let Some(directory) = &mut self.directory {
            let next = DirectoryState::scan(&self.store)?;
            if next.files != directory.files {
                self.directory = Some(next);
                self.reload()?;
            }
        }
        let mut pending = Vec::new();
        for (path, edit) in &mut self.external_edits {
            let observed = FileStamp::read(&edit.file);
            if observed == edit.observed || observed.is_none() {
                continue;
            }
            let bytes = fs::read(&edit.file)?;
            edit.observed = observed;
            if bytes == edit.saved {
                continue;
            }
            if self.store.read(path)?.as_ref() != edit.saved {
                return Err(format!(
                    "The project also changed this asset. Your edit is still at {}",
                    edit.file.display()
                )
                .into());
            }
            pending.push((path.clone(), bytes));
        }
        for (path, bytes) in pending {
            self.commit(Changes::from([(path.clone(), Some(bytes.clone()))]))
                .map_err(|error| format!("{path}: {error}"))?;
            self.external_edits.get_mut(&path).unwrap().saved = bytes;
        }
        Ok(())
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn sync_directory(&mut self, paths: &[String]) {
        if let Some(directory) = &mut self.directory {
            for path in paths {
                if let Some(stamp) = FileStamp::read(&self.store.root().join(path)) {
                    directory.files.insert(path.clone(), stamp);
                } else {
                    directory.files.remove(path);
                }
            }
        }
    }

    fn reload(&mut self) -> Result<()> {
        if self.store.is_archive() && !self.store.is_memory() {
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
        self.commit_validated(changes, None)
    }

    fn commit_validated(&mut self, changes: Changes, module: Option<&str>) -> Result<()> {
        let key = &self.key;
        #[cfg(not(target_arch = "wasm32"))]
        let paths: Vec<_> = changes.keys().cloned().collect();
        let build = self.store.save_validated(changes, |draft| {
            if let Some(module) = module {
                let project = serde_json::from_slice(&draft.read(MANIFEST)?)?;
                let declarations = GameDeclarations::load(&project, draft)?;
                declarations.validate_module(module, draft)?;
            }
            Build::compile(draft, key)
        })?;
        #[cfg(not(target_arch = "wasm32"))]
        self.sync_directory(&paths);
        self.update(build);
        Ok(())
    }

    fn commit_edit(&mut self, changes: Changes) -> Result<String> {
        self.commit_edit_validated(changes, None)
    }

    fn commit_edit_validated(&mut self, changes: Changes, module: Option<&str>) -> Result<String> {
        let records = self.history.plan(&self.store, &changes)?;
        self.commit_validated(changes, module)?;
        Ok(self.history.record(records))
    }

    fn project_changes(&self, project: &Value) -> Result<Changes> {
        let old = self.project()?;
        let mut manifest=project.clone();
        let v3=project["scriptRuntime"]=="v3";
        let mut changes = Changes::from([(MANIFEST.into(), Some(manifest_bytes(project)?))]);
        let configure = read_script(&self.store, "scripts/modules/room_defaults.as", Some("scripts/modules/room_defaults.ws"))?
            .is_some_and(|source| {
                source.unit["routines"]["configure"]["body"].is_array()
                    && source.unit["routines"]["configure"]["params"]
                        .as_array()
                        .is_some_and(Vec::is_empty)
            });
        if let Some(rooms) = project["rooms"].as_object() {
            for (id, room) in rooms {
                if old["rooms"].get(id).is_none() && room["script"].is_null() {
                    let mut path = ScriptPath::Room(id).default_path();
                    if v3 {path=path.trim_end_matches(".ws").to_owned()+".as";manifest["rooms"][id]["script"]=path.clone().into();}
                    if !valid_id(id) {
                        return Err("Invalid room name".into());
                    }
                    // A removed room can be restored through manifest undo. Keep its script.
                    if read_optional(&self.store, &path)?.is_some() {
                        continue;
                    }
                    let mut unit = seeds::room(room, &project["roomDefaults"]);
                    if configure {
                        unit["imports"] = json!(["room_defaults"]);
                        unit["events"]["init"]
                            .as_array_mut()
                            .unwrap()
                            .push(json!({"op":"call","name":"room_defaults.configure","args":[]}));
                    }
                    if v3{changes.insert(metadata_path(&path),Some(serde_json::to_vec_pretty(&assembly_metadata(&unit,None,false))?));}
                    changes.insert(path, Some(if v3{assembly_metadata_document(&unit,None)?}else{format_script(&unit)?}.into_bytes()));
                }
            }
        }
        if let Some(tiles) = project["tiles"].as_object() {
            for (id, tile) in tiles {
                if old["tiles"].get(id).is_none()
                    && tile["script"].is_null()
                    && seeds::animated(tile)
                {
                    if !valid_id(id) {
                        return Err("Invalid tile name".into());
                    }
                    let mut path = ScriptPath::Tile(id).default_path();
                    if v3 {path=path.trim_end_matches(".ws").to_owned()+".as";manifest["tiles"][id]["script"]=path.clone().into();}
                    if read_optional(&self.store, &path)?.is_none() {
                        let unit=seeds::tile(tile);
                        if v3{changes.insert(metadata_path(&path),Some(serde_json::to_vec_pretty(&assembly_metadata(&unit,None,false))?));}
                    changes.insert(path, Some(if v3{assembly_metadata_document(&unit,None)?}else{format_script(&unit)?}.into_bytes()));
                    }
                }
            }
        }
        if v3{changes.insert(MANIFEST.into(),Some(manifest_bytes(&manifest)?));}
        Ok(changes)
    }

    fn upload(&mut self, input: uploads::Upload) -> Result<Reply> {
        let mut project = self.project()?;
        let (path, mut changes) =
            uploads::prepare(&mut project, &files(&self.store, "assets")?, input)?;
        changes.insert(MANIFEST.into(), Some(manifest_bytes(&project)?));
        let edit = self.commit_edit(changes)?;
        let mut output = self.description(project)?;
        output["path"] = path.into();
        output["edit"] = edit.into();
        Reply::json(&output)
    }

    fn save_shader(&mut self, input: &Value) -> Result<Reply> {
        let title = uploads::title(input["name"].as_str().unwrap_or_default())?;
        let graph = &input["graph"];
        let shader = gamewaffle_compiler::shader::compile_graph(graph)?;
        let mut project = self.project()?;
        let (id, path) = if let Some(id) = input["id"].as_str() {
            let old = &project["shaders"][id];
            let file = old["source"]
                .as_str()
                .filter(|source| {
                    old["graph"].is_object()
                        && source.starts_with("assets/shaders/")
                        && source.ends_with(".spv")
                })
                .ok_or("Choose a shader created in Studio")?;
            (id.to_owned(), file.to_owned())
        } else {
            let imports: std::collections::HashSet<_> = files(&self.store, "assets")?
                .into_iter()
                .map(|file| file.to_lowercase())
                .collect();
            let base = format!("assets/shaders/{}", names::basename(title));
            let file = names::unique(&base, '-', ".spv", |file| imports.contains(file));
            (
                names::resource(title, "shader", &[&project["shaders"]]),
                file,
            )
        };
        project["shaders"][&id] = json!({"source":path,"title":title,"graph":graph});
        project["assetInfo"][&path]["kind"] = "shader".into();
        project["assetInfo"][&path]["name"] = title.into();
        let changes = Changes::from([
            (path.clone(), Some(shader.spirv)),
            (MANIFEST.into(), Some(manifest_bytes(&project)?)),
        ]);
        let edit = self.commit_edit(changes)?;
        let mut reply = self.description(project)?;
        reply["id"] = id.into();
        reply["path"] = path.into();
        reply["edit"] = edit.into();
        Reply::json(&reply)
    }

    fn import(&mut self, parameters: &HashMap<String, String>, data: &[u8]) -> Result<Reply> {
        let name = parameters.get("name").ok_or("Choose a file to upload")?;
        let kind = parameters.get("kind").map(String::as_str).unwrap_or("");
        let (stem, extension) = uploads::filename(name)?;
        let ext = extension.as_str();
        let limit = if ext == "sf2" { 64 } else { 32 };
        if data.is_empty() || data.len() > limit * 1024 * 1024 {
            return Err(format!("Choose a file up to {limit} MiB").into());
        }
        let original;
        let data = match kind {
            "font" if uploads::font_source(ext) => {
                original = ciborium::from_reader::<uploads::FontImport, _>(data)?;
                font::inspect(&original.font_config, ext, &original.data)?;
                &original.data[..]
            }
            "cover" | "background" if uploads::image(ext) => {
                let image = gamewaffle_compiler::art::read_art(ext, data, None)?;
                if kind == "cover" && parameters.get("preview").is_some_and(|value| value == "1") {
                    return Ok(Reply::new(200, "image/png", image.frame_png(0)?));
                }
                data
            }
            "font" | "cover" | "background" => {
                return Err("Choose a file that matches the asset type".into());
            }
            _ if uploads::audio(ext) || matches!(ext, "png" | "ase" | "aseprite") => data,
            _ => return Err("Select an image or sound file".into()),
        };
        let folder = match kind {
            "font" => "fonts",
            "cover" => "covers",
            "background" => "backgrounds",
            _ if uploads::audio(ext) => "audio",
            "tile" => "tiles",
            _ => "sprites",
        };
        let name = if matches!(kind, "font" | "cover" | "background")
            || matches!(ext, "mid" | "midi" | "sf2")
        {
            format!("{}.{ext}", names::basename(stem))
        } else {
            name.to_owned()
        };
        let base = format!("assets/{folder}/{name}");
        let files: HashMap<_, _> = files(&self.store, "assets")?
            .into_iter()
            .map(|file| (file.to_lowercase(), file))
            .collect();
        let mut path = base.clone();
        let mut digest = String::new();
        for index in 0.. {
            let Some(existing) = files.get(&path.to_lowercase()) else {
                break;
            };
            if self.store.read(existing)?.as_ref() == data {
                return Reply::json(&json!({"path":existing}));
            }
            if digest.is_empty() {
                digest = format!("{:x}", Sha256::digest(data));
                digest.truncate(12);
            }
            let (stem, ext) = base.rsplit_once('.').unwrap();
            path = if index == 0 {
                format!("{stem}-{digest}.{ext}")
            } else {
                format!("{stem}-{digest}-{index}.{ext}")
            };
        }
        let changes = Changes::from([(path.clone(), Some(data.to_vec()))]);
        let records = self.history.plan(&self.store, &changes)?;
        self.store.save(changes)?;
        #[cfg(not(target_arch = "wasm32"))]
        self.sync_directory(std::slice::from_ref(&path));
        self.revision += 1;
        let edit = self.history.record(records);
        Reply::json(&json!({"path":path,"edit":edit}))
    }

    fn room_copy(&mut self, source: &str, input: &Value) -> Result<Reply> {
        let title = uploads::title(input["name"].as_str().unwrap_or_default())?;
        if !valid_id(source) {
            return Err("Choose a room to duplicate".into());
        }
        let mut project = self.project()?;
        let original = project["rooms"][source]
            .as_object()
            .ok_or("Choose a room to duplicate")?;
        let mut copy = original.clone();
        copy.insert("title".into(), title.into());
        for key in ["mapPosition", "generation", "script"] {
            copy.shift_remove(key);
        }
        let id = names::resource(title, "room", &[&project["rooms"]]);
        let (path, fallback) = ScriptPath::Room(source).paths(&project)?;
        let mut changes = Changes::new();
        if let Some(source) = read_script(&self.store, &path, fallback.as_deref())? {
            let extension = uploads::extension(&source.path);
            let new = format!("scripts/rooms/{id}.{extension}");
            if extension=="as"{
                changes.insert(metadata_path(&new),Some(serde_json::to_vec_pretty(&assembly_metadata(&source.unit,source.layout.as_ref(),false))?));
                changes.insert(new.clone(),Some(assembly_metadata_document(&source.unit,source.layout.as_ref())?.into_bytes()));
            }else{
                changes.insert(new.clone(),Some(self.store.read(&source.path)?.into_owned()));
            }
            copy.insert("script".into(), new.into());
        }
        project["rooms"][&id] = copy.into();
        changes.insert(MANIFEST.into(), Some(manifest_bytes(&project)?));
        let edit = self.commit_edit(changes)?;
        Reply::json(
            &json!({"id":id,"project":project,"edit":edit,"roomAuthoring":self.build.room_authoring}),
        )
    }

    fn room_player(&mut self, id: &str, input: &Value) -> Result<Reply> {
        if !valid_id(id) {
            return Err("Choose a room".into());
        }
        let existing = !input["index"].is_null();
        let slot = input["slot"]
            .as_u64()
            .filter(|slot| ((if existing { 0 } else { 1 })..=4).contains(slot))
            .ok_or("Choose a player slot")?;
        let mut project = self.project()?;
        let room = &project["rooms"][id];
        if !room.is_object() {
            return Err("Choose a room".into());
        }
        let placement = if existing {
            let index = input["index"].as_u64().and_then(|i| usize::try_from(i).ok())
                .ok_or("Choose a placed entity")?;
            room["entities"].get(index).ok_or("Choose a placed entity")?
        } else {
            &input["placement"]
        };
        let name = placement["name"].as_str().or_else(|| existing.then(|| input["name"].as_str()).flatten())
            .filter(|name| !name.trim().is_empty())
            .ok_or("Name the player instance")?;
        let sprite = placement["sprite"].as_str().ok_or("Choose an entity type")?;
        if project["sprites"].get(sprite).is_none() {
            return Err("Choose an entity type".into());
        }
        let name = name.to_owned();
        let new_placement = (!existing)
            .then(|| json!({"name":name,"sprite":sprite,"x":placement["x"],"y":placement["y"]}));
        let script = ScriptPath::Room(id);
        let (preferred, fallback) = script.paths(&project)?;
        let stored = read_script(&self.store, &preferred, fallback.as_deref())?;
        let layout = stored.as_ref().and_then(|source| source.layout.clone());
        let mut unit = stored.map_or_else(
            || seeds::room(&project["rooms"][id], &Value::Null),
            |source| source.unit,
        );
        let events = &mut unit["events"];
        if !events["init"].is_array() {
            events["init"] = json!([]);
        }
        let init = events["init"].as_array_mut().unwrap();
        if init
            .first()
            .is_none_or(|row| row["op"] != "init_properties")
        {
            init.insert(0, json!({"op":"init_properties","body":[]}));
        }
        let body = init[0]["body"]
            .as_array_mut()
            .ok_or("Expected a list of initial properties")?;
        for (field, value) in [
            ("player", Value::from(slot)),
            ("spawn_when_connected", Value::Bool(slot != 0)),
        ] {
            body.retain(|row| {
                !(row["op"] == "instance_property"
                    && row["name"] == field
                    && row["instance"] == name)
            });
            body.push(json!({"op":"instance_property","instance":name,"name":field,"value":value}));
        }
        if let Some(placement) = new_placement {
            let entities = &mut project["rooms"][id]["entities"];
            if entities.is_null() {
                *entities = json!([]);
            }
            entities.as_array_mut().ok_or("Choose a room with entity placements")?.push(placement);
        }
        let v3=project["scriptRuntime"]=="v3";
        let path = if v3 {script.default_path().trim_end_matches(".ws").to_owned()+".as"} else if prefer_native_text(&preferred) {
            preferred
        } else {
            script.default_path()
        };
        script.update_project(&mut project, &path);
        let mut changes = Changes::from([
            (
                path.clone(),
                Some(if v3{assembly_metadata_document(&unit,layout.as_ref())?}else{text_with_layout(&format_script(&unit)?, layout.as_ref())?}.into_bytes()),
            ),
            (MANIFEST.into(), Some(manifest_bytes(&project)?)),
        ]);
        if v3{changes.insert(metadata_path(&path),Some(serde_json::to_vec_pretty(&assembly_metadata(&unit,layout.as_ref(),false))?));}
        let edit = self.commit_edit(changes)?;
        Reply::json(
            &json!({"room":project["rooms"][id],"edit":edit,"roomAuthoring":self.build.room_authoring}),
        )
    }

    fn script_trace(
        &self,
        project: &Value,
        script: ScriptPath<'_>,
        file: &str,
        unit: &Value,
    ) -> Result<Reply> {
        let formatted;
        let text = if let Some(text) = unit["source"].as_str() {
            text
        } else {
            formatted = format_script(unit)?;
            &formatted
        };
        let mut sources = HashMap::from([(
            file.to_owned(),
            text.lines().map(str::to_owned).collect::<Vec<_>>(),
        )]);
        let unit = parse_script_with_locations(text, file)?;
        let mut modules = load_modules_for(&unit, &self.store, None)?;
        for (id, module) in &mut modules {
            let file = format!("scripts/modules/{id}.ws");
            let bytes = self.store.read(&file)?;
            let text = std::str::from_utf8(&bytes)?;
            *module = parse_script_with_locations(text, &file)?;
            sources.insert(file, text.lines().map(str::to_owned).collect());
        }
        let declarations = GameDeclarations::load(project, &self.store)?;
        let scope = match script {
            ScriptPath::Game => Scope::Game,
            ScriptPath::Room(_) => Scope::Room,
            ScriptPath::Tile(_) => Scope::Tile,
            _ => Scope::Entity,
        };
        let static_owner = match script {
            ScriptPath::Game => "game".into(),
            ScriptPath::Room(id) => format!("room:{id}"),
            ScriptPath::Tile(id) => format!("tile:{id}"),
            ScriptPath::Entity(id) => format!("entity:{id}"),
            ScriptPath::Module(id) => format!("module:{id}"),
        };
        let compiled = declarations.compile_linked(&unit, &modules, scope, &static_owner)?;
        let mut output = Object::new();
        for (event, program) in &compiled.events {
            let mut lines = Vec::new();
            for offset in gamewaffle_runtime::instruction_offsets(&program.code)? {
                let opcode = program.code[offset];
                let label = program
                    .debug
                    .iter()
                    .find(|line| (line.from..line.to).contains(&offset));
                let op = match opcode {
                    10 => "constant",
                    11 => "load",
                    12 => "store",
                    13 => "calculate",
                    14 => "branch",
                    15 => "jump",
                    16 => "wait",
                    17 => "real",
                    47 => "string",
                    48 => "localized text",
                    49 => "text command",
                    50 => "entity query",
                    _ => label.map_or("command", |line| line.op.as_str()),
                };
                if let Some(line) = label {
                    let text = sources[&line.file]
                        .get(line.line.saturating_sub(1) as usize)
                        .map_or("", |line| line.trim());
                    lines.push(json!({"file":line.file,"line":line.line,"text":text,"op":op}));
                } else {
                    lines.push(json!({"file":file,"line":1,"text":"","op":op}));
                }
            }
            output.insert(event.clone(), lines.into());
        }
        Reply::json(&output)
    }

    fn script(
        &mut self,
        method: &Method,
        script: ScriptPath<'_>,
        data: &[u8],
        debug: bool,
    ) -> Result<Reply> {
        let mut project = self.project()?;
        if method == &Method::PUT && !matches!(script, ScriptPath::Module(_)) {
            project = self.describe_behavior(project);
        }
        let (preferred, fallback) = script.paths(&project)?;
        let stored = if let ScriptPath::Tile(id) = script {
            read_tile_source(
                &self.store,
                id,
                &project["tiles"][id],
                &preferred,
                fallback.as_deref(),
            )?
        } else {
            read_script(&self.store, &preferred, fallback.as_deref())?
        };
        match *method {
            Method::GET => {
                let file = stored
                    .as_ref()
                    .map_or(preferred.as_str(), |source| source.path.as_str())
                    .to_owned();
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
                    .unwrap_or_else(|| match script {
                        ScriptPath::Game => seeds::game(&project),
                        ScriptPath::Room(id) => {
                            seeds::room(&project["rooms"][id], &project["roomDefaults"])
                        }
                        ScriptPath::Entity(id) => seeds::entity(&project["sprites"][id]),
                        ScriptPath::Tile(id) => seeds::tile(&project["tiles"][id]),
                        ScriptPath::Module(_) => json!({"events":{},"routines":{},"imports":[]}),
                    });
                if matches!(script, ScriptPath::Game) {
                    let mut inherited = Object::new();
                    for key in ["menus", "controls"] {
                        if unit["declarations"].get(key).is_none()
                            && project[key]
                                .as_object()
                                .is_some_and(|values| !values.is_empty())
                        {
                            inherited.insert(key.into(), project[key].clone());
                            unit["declarations"][key] = project[key].clone();
                        }
                    }
                    if !inherited.is_empty()
                        && let Some(source) = unit["source"].as_str()
                    {
                        unit["source"] = format!(
                            "{}\n{source}",
                            format_script(&json!({"declarations":inherited}))?
                        )
                        .into();
                    }
                }
                if debug {
                    return self.script_trace(&project, script, &file, &unit);
                }
                Reply::json(&unit)
            }
            Method::PUT => {
                let unit: Value = serde_json::from_slice(data)?;
                if !matches!(script, ScriptPath::Game)
                    && (unit.get("declarations").is_some() || unit.get("collections").is_some()
                        && !(matches!(script,ScriptPath::Module(_)) && project["scriptRuntime"]=="v3"))
                {
                    return Err("Move game declarations into the Game script".into());
                }
                let (file,persisted,text)=if project["scriptRuntime"]=="v3"{
                    let file=script.default_path().trim_end_matches(".ws").to_owned()+".as";
                    let document=unit["assemblyDocument"].as_str().ok_or("V3 edits require an AssemblyScript document")?;
                    let metadata=assembly_metadata(&unit,unit.get("layout"),matches!(script,ScriptPath::Module(_)));
                    let decoded=decode_assembly_with_metadata(&file,document.as_bytes(),Some(&metadata))?;
                    if matches!(script,ScriptPath::Module(_))&&decoded.unit["events"].as_object().is_some_and(|events|!events.is_empty()){
                        return Err("Modules can contain procedures and functions only".into());
                    }
                    (file,decoded.unit["v3Source"].as_str().unwrap_or_default().to_owned(),decoded.unit["v3Source"].as_str().unwrap_or_default().to_owned())
                }else{
                    let formatted=format_script(&unit)?;
                    let text=unit["source"].as_str().unwrap_or(&formatted);
                    let parsed=gamewaffle_compiler::script::parse_script(text)?;
                    let has_blocks=unit.get("events").is_some()||unit.get("routines").is_some();
                    if unit["source"].is_string()&&has_blocks&&format_script(&parsed)?!=formatted{return Err("Text and blocks differ".into());}
                    if matches!(script,ScriptPath::Module(_))&&parsed["events"].as_object().is_some_and(|events|!events.is_empty()){return Err("Modules can contain procedures and functions only".into());}
                    let file=if prefer_native_text(&preferred){preferred.clone()}else{script.default_path()};
                    (file,text_with_layout(text,unit.get("layout"))?,text.to_owned())
                };
                let mut changes = Changes::from([(file.clone(), Some(persisted.into_bytes()))]);
                if project["scriptRuntime"]=="v3" {
                    changes.insert(metadata_path(&file),Some(serde_json::to_vec_pretty(&assembly_metadata(&unit,unit.get("layout"),matches!(script,ScriptPath::Module(_))))?));
                    if let Some(old)=stored.as_ref().map(|s|&s.path).filter(|old|old.as_str()!=file.as_str()) {changes.insert(old.clone(),None);if old.ends_with(".as")&&read_optional(&self.store,&metadata_path(old))?.is_some(){changes.insert(metadata_path(old),None);}}
                }
                let module = if let ScriptPath::Module(id) = script {
                    Some(id)
                } else {
                    script.update_project(&mut project, &file);
                    changes.insert(MANIFEST.into(), Some(manifest_bytes(&project)?));
                    None
                };
                let edit = self.commit_edit_validated(changes, module)?;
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
        if matches!(self,Self::Module(_)) && project["scriptRuntime"]=="v3" {return Ok((path.trim_end_matches(".ws").to_owned()+".as",Some(path)));}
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

#[cfg(not(target_arch = "wasm32"))]
fn recover(folder: &Path, method: &Method, key: &str, data: &[u8]) -> Result<Reply> {
    let file = folder.join(format!("{:x}.json", Sha256::digest(key.as_bytes())));
    match *method {
        Method::GET => match fs::read(&file) {
            Ok(data) => Ok(Reply::new(200, "application/json", data)),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Reply::json(&Value::Null),
            Err(error) => Err(error.into()),
        },
        Method::DELETE => {
            if let Err(error) = fs::remove_file(file)
                && error.kind() != io::ErrorKind::NotFound
            {
                return Err(error.into());
            }
            Reply::json(&Value::Null)
        }
        Method::PUT => {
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
    fn exposes_manifest_and_thumbnails_before_playtest_finishes() {
        let (folder, project) = fixture();
        let mut editor = Editor::open_manifest(&project, folder.path()).unwrap();
        let (worker, receiver) = std::sync::mpsc::channel();
        editor.initial_build = Some(receiver);
        let manifest = json_reply(editor.request(
            &Method::GET, "/api/project", &HashMap::from([("manifest".into(), "1".into())]), &[],
        ));
        assert_eq!(manifest["project"]["name"], "Native Studio test");
        assert_eq!(manifest["building"], true);
        assert_eq!(send(&mut editor, Method::GET, "/game.waffle", Value::Null).status, 503);
        let build = Build::compile(&editor.store, &editor.key).unwrap();
        worker.send(InitialBuild::Previews(build.thumbnails.clone(), build.preview_key.clone())).ok().unwrap();
        assert_eq!(send(&mut editor, Method::GET, "/api/thumbnails", Value::Null).status, 200);
        assert_eq!(send(&mut editor, Method::GET, "/game.waffle", Value::Null).status, 503);
        worker.send(InitialBuild::Complete(Ok(build))).ok().unwrap();
        assert_eq!(send(&mut editor, Method::GET, "/game.waffle", Value::Null).status, 200);
    }

    #[test]
    fn playtest_imports_the_chosen_player_without_editing_the_project() {
        let (folder, project) = fixture();
        fs::write(project.join("actor.png"), include_bytes!("../../../compiler/data/builtin-font.png")).unwrap();
        let manifest = json!({
            "name":"Room playtest", "start":"first", "tileSize":16,
            "sprites":{"actor":{"source":"actor.png"}},
            "rooms":{
                "first":{"cols":24,"rows":16,"entities":[
                    {"sprite":"actor","name":"Other","x":32,"y":32,"player":0},
                    {"sprite":"actor","name":"Chosen","x":32,"y":32,"player":2,"spawnWhenConnected":true}
                ]},
                "empty":{"cols":24,"rows":16,"playtestSpawn":[2,4]},
                "unmarked":{"cols":24,"rows":16}
            }
        });
        let original = serde_json::to_vec(&manifest).unwrap();
        fs::write(project.join(MANIFEST), &original).unwrap();
        let mut editor = Editor::open(&project, folder.path()).unwrap();
        // The playtest should use the finished build, not re-read or recompile its assets.
        fs::remove_file(project.join("actor.png")).unwrap();
        let mut parameters = HashMap::from([
            ("room".into(), "empty".into()),
            ("playerRoom".into(), "first".into()),
            ("playerEntity".into(), "Chosen".into()),
        ]);
        let playtest = editor.request(&Method::GET, "/api/playtest-cartridge", &parameters, &[]);
        assert_eq!(playtest.status, 200, "{}", String::from_utf8_lossy(&playtest.bytes));
        let launch = |reply: &Reply| gamewaffle_runtime::Runtime::from_cartridge(&reply.bytes, Some("empty".into())).unwrap();
        let test = launch(&playtest);
        assert_eq!(test.room(), "empty");
        let view = test.view();
        let actors: Vec<_> = view.actors.iter().filter(|actor| actor.player.is_some()).collect();
        assert_eq!(actors.len(), 1);
        assert_eq!((actors[0].name, actors[0].player), (Some("Chosen"), Some(0)));
        assert_eq!((actors[0].x, actors[0].y), (40., 72.));
        assert!(!actors[0].image.is_empty());
        parameters.insert("room".into(), "unmarked".into());
        let unmarked = editor.request(&Method::GET, "/api/playtest-cartridge", &parameters, &[]);
        let test = gamewaffle_runtime::Runtime::from_cartridge(&unmarked.bytes, Some("unmarked".into())).unwrap();
        let view = test.view();
        let actor = view.actors.iter().find(|actor| actor.player == Some(0)).unwrap();
        assert_eq!((actor.x, actor.y), (192., 128.));
        let regular = send(&mut editor, Method::GET, "/game.waffle", Value::Null);
        assert!(launch(&regular).view().actors.iter().all(|actor| actor.player.is_none()));
        assert_eq!(fs::read(project.join(MANIFEST)).unwrap(), original);
        parameters.insert("playerEntity".into(), "Not a player".into());
        assert_eq!(editor.request(&Method::GET, "/api/playtest-cartridge", &parameters, &[]).status, 400);
    }

    #[test]
    fn fetching_the_manifest_leaves_the_initial_build_deferred() {
        let (folder, project) = fixture();
        let mut editor = Editor::open_background(&project, folder.path()).unwrap();
        let manifest = json_reply(editor.request(
            &Method::GET, "/api/project", &HashMap::from([("manifest".into(), "1".into())]), &[],
        ));
        assert_eq!(manifest["building"], true);
        editor.poll_external_changes();
        assert!(editor.initial_build_pending);
        assert!(editor.initial_build.is_none());
        assert_eq!(send(&mut editor, Method::GET, "/api/project", Value::Null).status, 200);
        assert!(!editor.initial_build_pending);
    }

    #[test]
    fn broken_asset_components_do_not_prevent_playtest() {
        let (folder, project) = fixture();
        let mut manifest: Value = serde_json::from_slice(&fs::read(project.join(MANIFEST)).unwrap()).unwrap();
        manifest["sprites"]["hero"] = json!({"source":"assets/missing.png"});
        manifest["tiles"]["ground"] = json!({"source":"assets/missing-tile.png","tag":"grass"});
        manifest["audio"]["song"] = json!({"source":"assets/missing.mid"});
        manifest["shaders"]["effect"] = json!({"source":"assets/missing.spv"});
        manifest["rooms"]["first"]["music"] = "song".into();
        manifest["rooms"]["first"]["entities"] = json!([{"sprite":"hero","x":24,"y":24}]);
        manifest["rooms"]["first"]["layers"] = json!([{"name":"Ground","cells":[[0,2,"ground",3]]}]);
        fs::write(project.join(MANIFEST), manifest_bytes(&manifest).unwrap()).unwrap();
        let mut editor = Editor::open(&project, folder.path()).unwrap();
        let status = json_reply(send(&mut editor, Method::GET, "/api/status", Value::Null));
        let warnings = status["assetWarnings"].as_array().unwrap();
        for name in ["missing.png", "missing-tile.png", "song", "effect"] {
            assert!(warnings.iter().any(|warning| warning.as_str().unwrap().contains(name)), "{warnings:?}");
        }
        assert_eq!(send(&mut editor, Method::GET, "/game.waffle", Value::Null).status, 200);
        assert!(compile_cartridge(&editor.store, None, &editor.key).is_err());
    }

    #[test]
    fn adds_new_room_defaults_and_imports_undoable_art() {
        let (folder, project) = fixture();
        let mut editor = Editor::open(&project, folder.path()).unwrap();
        let mut manifest = editor.project().unwrap();
        manifest["roomDefaults"] = json!({"cameraZoom":3});
        manifest["rooms"]["second"] = json!({"cols":12,"rows":12,"entities":[],"layers":[]});
        json_reply(send(&mut editor, Method::PUT, "/api/project", manifest));
        let unit = json_reply(send(
            &mut editor,
            Method::GET,
            "/api/room-script/second",
            Value::Null,
        ));
        assert!(
            unit["events"]["init"][0]["body"]
                .as_array()
                .unwrap()
                .iter()
                .any(|row| row["op"] == "camera_zoom" && row["zoom"] == 3)
        );

        #[derive(Serialize)]
        struct Upload<'a> {
            kind: &'a str,
            filename: &'a str,
            name: &'a str,
            data: &'a serde_bytes::Bytes,
        }
        let original = include_bytes!("../../../compiler/data/builtin-font.png");
        let upload = Upload {
            kind: "sprite",
            filename: "duck.png",
            name: "Dück!",
            data: serde_bytes::Bytes::new(original),
        };
        let mut body = Vec::new();
        ciborium::into_writer(&upload, &mut body).unwrap();
        let reply =
            json_reply(editor.request(&Method::POST, "/api/assets", &HashMap::new(), &body));
        let asset = reply["path"].as_str().unwrap();
        assert_eq!(asset, "assets/sprites/duck.png");
        assert_eq!(reply["project"]["sprites"]["duck"]["source"], asset);
        let parameters = HashMap::from([("path".to_owned(), asset.to_owned())]);
        let preview = editor.request(&Method::GET, "/api/room-art", &parameters, &[]);
        assert_eq!(preview.mime, "image/png");
        json_reply(send(
            &mut editor,
            Method::POST,
            "/api/file-history",
            json!({"id":reply["edit"],"back":true}),
        ));
        assert!(!project.join(asset).exists());
        assert!(editor.project().unwrap()["sprites"]["duck"].is_null());
    }

    #[test]
    fn runs_procedural_rooms_and_preserves_source_debug_locations() {
        let (folder, project) = fixture();
        let mut editor = Editor::open(&project, folder.path()).unwrap();
        let mut manifest = editor.project().unwrap();
        manifest["rooms"]["first"]["cols"] = 24.into();
        manifest["rooms"]["first"]["view"] = "top_down".into();
        manifest["rooms"]["first"]["generation"] = json!({
            "kind":"roguelike","columns":2,"rows":2,"templates":[{"room":"first","rotations":[0,90]}],
        });
        manifest["rooms"]["run"] = json!({
            "cols":24,"rows":16,"view":"platformer","entities":[],"layers":[],
            "generation":{"kind":"scroll","direction":"right","templates":[]}
        });
        json_reply(send(&mut editor, Method::PUT, "/api/project", manifest));
        let script = "# Start here\non tick\n  wait(1)\nend\n";
        let response = send(
            &mut editor,
            Method::PUT,
            "/api/room-script/first",
            json!({"source":script}),
        );
        json_reply(response);
        let parameters = HashMap::from([("debug".into(), String::new())]);
        let trace =
            json_reply(editor.request(&Method::GET, "/api/room-script/first", &parameters, &[]));
        assert_eq!(trace["tick"][1]["line"], 3);
        assert_eq!(trace["tick"][1]["op"], "wait");
        assert_eq!(trace["tick"][1]["text"], "wait(1)");
        let response = editor.request(&Method::GET, "/game.waffle", &HashMap::new(), &[]);
        for room in ["first", "run"] {
            let mut runtime =
                gamewaffle_runtime::Runtime::from_cartridge(&response.bytes, Some(room.into()))
                    .unwrap();
            runtime.advance_buttons(0, 2).unwrap();
        }
    }

    #[test]
    fn rejects_invalid_unused_modules_before_writing() {
        let (folder, project) = fixture();
        let mut editor = Editor::open(&project, folder.path()).unwrap();
        let invalid = send(
            &mut editor,
            Method::PUT,
            "/api/module/unused",
            json!({"source":"proc helper()\n  emit_event(\"unknown\")\nend\n"}),
        );
        assert_eq!(invalid.status, 400);
        assert!(!project.join("scripts/modules/unused.ws").exists());
        let valid = send(
            &mut editor,
            Method::PUT,
            "/api/module/unused",
            json!({"source":"proc helper()\n  wait(1)\nend\n"}),
        );
        json_reply(valid);
        assert!(project.join("scripts/modules/unused.ws").exists());
    }

    #[test]
    fn tile_sensing_cells_load_with_integer_keys() {
        let (folder, project) = fixture();
        let mut editor = Editor::open(&project, folder.path()).unwrap();
        let mut manifest = editor.project().unwrap();
        let demo =
            ProjectStore::open(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../demo")).unwrap();
        let demo_manifest: Value = serde_json::from_slice(&demo.read(MANIFEST).unwrap()).unwrap();
        let original = demo_manifest["tiles"]
            .as_object()
            .unwrap()
            .values()
            .next()
            .unwrap();
        let original_source = original["source"].as_str().unwrap();
        let extension = uploads::extension(original_source);
        let asset = format!("assets/tiles/ground.{extension}");
        manifest["tileSize"] = demo_manifest["tileSize"].clone();
        manifest["tiles"]["ground"] = original.clone();
        manifest["tiles"]["ground"]["source"] = asset.clone().into();
        manifest["rooms"]["first"]["layers"] =
            json!([{"name":"Ground","collidable":true,"cells":[[0,1,"ground",0]]}]);
        let changes=Changes::from([
            (MANIFEST.into(),Some(manifest_bytes(&manifest).unwrap())),
            (asset,Some(demo.read(original_source).unwrap().into_owned())),
            ("scripts/rooms/first.ws".into(),Some(b"on tick\n  if tile.touching_kind(0, \"solid\", \"any\")\n    wait(1)\n  end\nend\n".to_vec())),
        ]);
        editor.commit(changes).unwrap();
    }

    #[test]
    fn edits_projects_and_keeps_invalid_drafts_off_disk() {
        let (folder, project) = fixture();
        let mut editor = Editor::open(&project, folder.path()).unwrap();
        let initial = json_reply(send(&mut editor, Method::GET, "/api/project", Value::Null));
        let original = fs::read(project.join(MANIFEST)).unwrap();
        let mut change = initial["project"].clone();
        change["start"] = "missing".into();
        assert_eq!(
            send(&mut editor, Method::PUT, "/api/project", change.clone()).status,
            400
        );
        assert_eq!(fs::read(project.join(MANIFEST)).unwrap(), original);
        change["start"] = "first".into();
        change["name"] = "Renamed".into();
        assert!(json_reply(send(&mut editor, Method::PUT, "/api/project", change))["ok"] == true);
        let output = json_reply(send(&mut editor, Method::GET, "/api/project", Value::Null));
        assert_eq!(output["project"]["name"], "Renamed");
        assert_eq!(output["revision"], 1);
        let preview = send(&mut editor, Method::GET, "/api/preview", Value::Null);
        assert_eq!(&preview.bytes[..6], b"GWAF\0\x03");
    }

    #[test]
    fn saves_source_layout_and_can_undo_and_redo() {
        let (folder, project) = fixture();
        let mut editor = Editor::open(&project, folder.path()).unwrap();
        let source = "on init\n camera_zoom(2)\nend\n";
        let edit = json_reply(send(
            &mut editor,
            Method::PUT,
            "/api/room-script/first",
            json!({
                "source":source,"layout":{"init":[30,40]}
            }),
        ));
        let saved = json_reply(send(
            &mut editor,
            Method::GET,
            "/api/room-script/first",
            Value::Null,
        ));
        assert_eq!(saved["source"], source);
        assert_eq!(saved["layout"], json!({"init":[30,40]}));
        let undo = json_reply(send(
            &mut editor,
            Method::POST,
            "/api/file-history",
            json!({"id":edit["edit"],"back":true}),
        ));
        assert!(undo["manifestChanged"] == true);
        assert!(!project.join("scripts/rooms/first.ws").exists());
        json_reply(send(
            &mut editor,
            Method::POST,
            "/api/file-history",
            json!({"id":edit["edit"],"back":false}),
        ));
        assert!(project.join("scripts/rooms/first.ws").is_file());
    }
}
