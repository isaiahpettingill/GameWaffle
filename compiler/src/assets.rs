//! Compile project entity and tile artwork, animation clips, and body definitions.

use crate::{
    art::{self, Art, Image, Pixels, Sheet},
    bytecode::{MapPrograms, Usage},
    collider::{Collider, Colliders, DrawnShape, Silhouette, compile_colliders, tile_colliders},
    game::GameDeclarations,
    initial::Scope,
    project::{Error, ProjectStore},
    source::{read_script, read_tile_source},
};
use serde::Serialize;
use serde_json::{Map, Value, json};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    path::Path,
    sync::Arc,
};

type Result<T> = std::result::Result<T, Error>;
type Fields = Map<String, Value>;

#[derive(Clone)]
pub struct FrameArt {
    pub width: u32,
    pub height: u32,
    pub pixels: Pixels,
}

impl FrameArt {
    pub fn image(&self) -> Image<'_> {
        Image {
            width: self.width,
            height: self.height,
            rgba: self.pixels.rgba(),
        }
    }
}

#[derive(Clone, Serialize)]
pub struct Frame {
    pub image: String,
    pub ms: u16,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub collider: Vec<Collider>,
}

#[derive(Clone, Serialize)]
pub struct Clip {
    pub frames: Vec<Frame>,
    pub repeat: u16,
    #[serde(rename = "durationMs")]
    pub duration_ms: u64,
}

impl Clip {
    pub fn new(frames: Vec<Frame>, repeat: u16) -> Self {
        let duration_ms = frames.iter().map(|frame| u64::from(frame.ms.max(1))).sum();
        Self {
            frames,
            repeat,
            duration_ms,
        }
    }
}

#[derive(Clone, Copy, Serialize, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    None,
    Static,
    Dynamic,
    Kinematic,
    Sensor,
    Ladder,
    OneWay,
    Breakable,
    Fluid,
}

impl Mode {
    pub fn name(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Static => "static",
            Self::Dynamic => "dynamic",
            Self::Kinematic => "kinematic",
            Self::Sensor => "sensor",
            Self::Ladder => "ladder",
            Self::OneWay => "one_way",
            Self::Breakable => "breakable",
            Self::Fluid => "fluid",
        }
    }

    fn parse(value: &str) -> Result<Self> {
        Ok(match value {
            "none" => Self::None,
            "static" => Self::Static,
            "dynamic" => Self::Dynamic,
            "kinematic" => Self::Kinematic,
            "sensor" => Self::Sensor,
            "ladder" => Self::Ladder,
            "one_way" => Self::OneWay,
            "breakable" => Self::Breakable,
            "fluid" => Self::Fluid,
            _ => return Err(format!("Unknown physics mode: {value}").into()),
        })
    }
}

#[derive(Clone, Serialize, PartialEq)]
pub struct Physics {
    pub mode: Mode,
    pub mass: Option<f64>,
    pub density: f64,
    pub friction: f64,
    pub elasticity: f64,
    pub category: u16,
    pub mask: u16,
    pub group: i16,
    pub gravity: f64,
    pub fixed: bool,
    pub health: f64,
    pub buoyancy: f64,
    pub drag: f64,
    pub damage: f64,
}

impl Physics {
    pub fn compile(
        source: &Value,
        default: Mode,
        inherited: Option<&Physics>,
        game: &GameDeclarations,
        label: &str,
    ) -> Result<Self> {
        let get = |key: &str| source.get(key).filter(|value| !value.is_null());
        let number = |key: &str, min, max, fallback| match get(key) {
            Some(value) => bounded(value, min, max, key),
            None => Ok(fallback),
        };
        let integer = |key: &str, min, max, fallback| match get(key) {
            Some(value) => whole(value, min, max, key),
            None => Ok(fallback),
        };
        let mode = get("mode")
            .map(|value| Mode::parse(value.as_str().unwrap_or_default()))
            .transpose()?
            .or_else(|| inherited.map(|body| body.mode))
            .unwrap_or(default);
        let base = inherited.cloned().unwrap_or(Self {
            mode,
            mass: None,
            density: 1.0,
            friction: 0.35,
            elasticity: 0.0,
            category: 1,
            mask: 65535,
            group: 0,
            gravity: 1.0,
            fixed: true,
            health: 1.0,
            buoyancy: if game.pixel_units { 1.0 } else { 0.75 },
            drag: 2.0,
            damage: 0.0,
        });
        let mass = match source.get("mass") {
            Some(value) if value.is_null() => None,
            Some(value) => Some(bounded(value, 0.0001, 100_000.0, "mass")?),
            None => base.mass,
        };
        if game.collider_mass && mass.is_some() {
            if get("density").is_some() {
                return Err(format!(
                    "{label}: choose fixed mass or density, not both. Remove one property."
                )
                .into());
            }
            if mode != Mode::Dynamic {
                return Err(format!("{label}: fixed mass requires a Dynamic body.").into());
            }
        }
        Ok(Self {
            mode,
            mass,
            density: number("density", 0.0001, 100_000.0, base.density)?,
            friction: number("friction", 0.0, f64::from(f32::MAX), base.friction)?,
            elasticity: number("elasticity", 0.0, 1.0, base.elasticity)?,
            category: integer("category", 1, 65535, i64::from(base.category))? as u16,
            mask: integer("mask", 0, 65535, i64::from(base.mask))? as u16,
            group: integer("group", -32768, 32767, i64::from(base.group))? as i16,
            gravity: number("gravity", -8.0, 8.0, base.gravity)?,
            fixed: get("fixed").and_then(Value::as_bool).unwrap_or(base.fixed),
            health: number("health", 0.001, 1_000_000.0, base.health)?,
            buoyancy: number("buoyancy", 0.0, 4.0, base.buoyancy)?,
            drag: number("drag", 0.0, 20.0, base.drag)?,
            damage: number("damage", 0.0, 100_000.0, base.damage)?,
        })
    }
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Sprite {
    pub clips: BTreeMap<String, Clip>,
    pub program: MapPrograms,
    pub physics: Physics,
    pub width: f64,
    pub height: f64,
    pub layer: i32,
    pub animation: String,
    pub team: i32,
    pub components: Vec<String>,
    pub respawn: Value,
    pub emitter: Value,
    pub always_active: bool,
    pub projectile: Option<String>,
    pub script_jump: bool,
    pub script_gravity: bool,
    #[serde(flatten)]
    pub colliders: Colliders,
    #[serde(skip)]
    pub usage: Usage,
}

pub struct Tile {
    pub variants: Vec<Vec<Frame>>,
    pub authored_variants: usize,
    pub physics: Physics,
    pub variant_physics: Option<Physics>,
    pub inert: bool,
    pub settings: Value,
    pub hosts: Vec<String>,
}

pub struct Assets<'a> {
    pub sprites: BTreeMap<String, Sprite>,
    pub entity_settings: BTreeMap<String, Value>,
    pub tiles: BTreeMap<String, Tile>,
    pub frames: BTreeMap<String, FrameArt>,
    pub cover: Option<Vec<u8>>,
    source: HashMap<(String, bool), Arc<Art>>,
    project: &'a Value,
    store: &'a ProjectStore,
    game: &'a GameDeclarations,
    pub(crate) warnings: Option<Vec<String>>,
}

impl<'a> Assets<'a> {
    pub fn compile(
        project: &'a Value,
        store: &'a ProjectStore,
        game: &'a GameDeclarations,
    ) -> Result<Self> {
        Self::compile_with_fallbacks(project, store, game, false)
    }

    pub(crate) fn compile_with_fallbacks(
        project: &'a Value, store: &'a ProjectStore, game: &'a GameDeclarations, tolerate: bool,
    ) -> Result<Self> {
        let mut assets = Self {
            sprites: BTreeMap::new(),
            entity_settings: BTreeMap::new(),
            tiles: BTreeMap::new(),
            frames: BTreeMap::new(),
            cover: None,
            source: HashMap::new(),
            project,
            store,
            game,
            warnings: tolerate.then(Vec::new),
        };
        if let Some(definitions) = project["sprites"].as_object() {
            for (id, settings) in definitions {
                assets.sprite(id, settings)?;
            }
        }
        if let Some(definitions) = project["tiles"].as_object() {
            let size = tile_size(project)?;
            for (id, settings) in definitions {
                assets.tile(id, settings, size)?;
            }
        }
        if let Some(file) = project["coverImage"]
            .as_str()
            .filter(|file| !file.is_empty())
        {
            let crop = &project["coverCrop"];
            let art = assets.art(file, false)?;
            assets.cover = Some(art.cover_png(art::CoverCrop {
                x: crop["x"].as_f64().unwrap_or(0.5),
                y: crop["y"].as_f64().unwrap_or(0.5),
                zoom: crop["zoom"].as_f64().unwrap_or(1.0),
            })?);
        }
        for (id, sprite) in &assets.sprites {
            for target in &sprite.usage.dependencies {
                if !assets.sprites.contains_key(target) {
                    return Err(format!(
                        "Sprite \"{id}\" adds an instance of unknown sprite \"{target}\""
                    )
                    .into());
                }
            }
        }
        Ok(assets)
    }

    pub fn art(&mut self, file: &str, tiled: bool) -> Result<Arc<Art>> {
        if !file.starts_with("assets/") {
            return Err("Choose a project image".into());
        }
        let key = (file.to_owned(), tiled);
        if let Some(art) = self.source.get(&key) {
            return Ok(Arc::clone(art));
        }
        let result = self.decode_art(file, tiled);
        let art = match result {
            Ok(art) => art,
            Err(error) if !tiled && self.warnings.is_some() => {
                self.warn(file, error);
                Self::placeholder(1)
            }
            Err(error) => return Err(error),
        };
        self.source.insert(key, Arc::clone(&art));
        Ok(art)
    }

    fn decode_art(&self, file: &str, tiled: bool) -> Result<Arc<Art>> {
        let data = self.store.read(file)?;
        let sheet = self.project["assetInfo"][file]["sheet"].clone();
        let sheet: Option<Sheet> = if tiled && !sheet.is_null() {
            Some(serde_json::from_value(sheet)?)
        } else {
            None
        };
        let extension = Path::new(file)
            .extension()
            .and_then(|extension| extension.to_str())
            .unwrap_or("");
        Ok(Arc::new(
            art::read_art(extension, &data, sheet.as_ref())
                .map_err(|error| format!("{file}: {error}"))?,
        ))
    }

    pub(crate) fn warn(&mut self, asset: &str, error: impl std::fmt::Display) {
        if let Some(warnings) = &mut self.warnings {
            let message = format!("{asset}: {error}");
            if !warnings.contains(&message) {
                warnings.push(message);
            }
        }
    }

    fn placeholder(size: u32) -> Arc<Art> {
        Arc::new(Art {
            width: size, height: size, tags: Vec::new(),
            frames: vec![art::AnimationFrame {
                duration: 100, pixels: art::Pixels::owned(vec![0; (size * size * 4) as usize]),
            }],
        })
    }

    fn frame(&mut self, id: String, art: &Art, index: usize, flags: u8) -> Frame {
        let frame = &art.frames[index];
        let (width, height, pixels) = if flags == 0 {
            (art.width, art.height, frame.pixels.clone())
        } else {
            art::transform(
                Image {
                    width: art.width,
                    height: art.height,
                    rgba: frame.pixels.rgba(),
                },
                flags,
            )
        };
        self.frames.insert(
            id.clone(),
            FrameArt {
                width,
                height,
                pixels,
            },
        );
        Frame {
            image: id,
            ms: frame.duration,
            collider: Vec::new(),
        }
    }

    fn sprite(&mut self, id: &str, authored: &Value) -> Result<()> {
        validate_id(id, "sprite")?;
        let file = authored["source"]
            .as_str()
            .ok_or("Choose an entity image")?;
        let (art, missing_art) = match self.art(file, true) {
            Ok(art) => (art, false),
            Err(error) if self.warnings.is_some() => {
                self.warn(file, error);
                (Self::placeholder(16), true)
            }
            Err(error) => return Err(error),
        };
        let frames: Vec<_> = (0..art.frames.len())
            .map(|index| self.frame(format!("sprite/{id}/{index}"), &art, index, 0))
            .collect();
        let first_row = (!self.project["assetInfo"][file]["sheet"].is_null())
            .then(|| art.tags.first())
            .flatten();
        let default = first_row.map_or(frames.as_slice(), |tag| &frames[..usize::from(tag.to) + 1]);
        let mut clips = BTreeMap::from([("default".into(), Clip::new(default.to_vec(), 0))]);
        for tag in &art.tags {
            clips.insert(
                tag.name.clone(),
                Clip::new(
                    tag.indices()
                        .into_iter()
                        .map(|frame| frames[frame].clone())
                        .collect(),
                    tag.repeat,
                ),
            );
        }
        let script = if let Some(file) = authored["script"].as_str() {
            read_script(self.store, file, None)?.map(|script| script.debug_unit())
        } else {
            None
        };
        let unit = script.unwrap_or_else(|| implicit_entity_script(authored));
        let script = self.game.compile(&unit, self.store, Scope::Entity, &format!("entity:{id}"))?;
        let settings = placement(authored, &script.initial.definition);
        let scale = value_bounded(
            &settings["scale"],
            f64::MIN_POSITIVE,
            8192.0,
            1.0,
            "sprite scale",
        )?;
        let width = value_bounded(
            &settings["width"],
            1.0,
            8192.0,
            f64::from(art.width),
            "sprite width",
        )? * scale;
        let height = value_bounded(
            &settings["height"],
            1.0,
            8192.0,
            f64::from(art.height),
            "sprite height",
        )? * scale;
        if !(1.0..=8192.0).contains(&width) || !(1.0..=8192.0).contains(&height) {
            return Err("Invalid scaled sprite dimensions".into());
        }
        let animation = settings["animation"]
            .as_str()
            .unwrap_or("default")
            .to_owned();
        let start_frame = clips.get(&animation).unwrap_or(&clips["default"]).frames[0]
            .image
            .rsplit('/')
            .next()
            .unwrap()
            .parse::<usize>()?;
        let drawn: BTreeMap<usize, Vec<DrawnShape>> = if missing_art || authored["frameColliders"].is_null() {
            BTreeMap::new()
        } else {
            serde_json::from_value(authored["frameColliders"].clone())?
        };
        let colliders = compile_colliders(
            id,
            &art,
            [width, height],
            start_frame,
            match (missing_art, settings["collider"].as_str()) {
                (true, _) | (_, Some("box")) => Silhouette::Off,
                (_, Some("fixed_silhouette")) => Silhouette::Fixed,
                _ => Silhouette::Animated,
            },
            &drawn,
        )?;
        let physics_source = overlay(&settings["physics"], &script.initial.physics);
        let physics = Physics::compile(&physics_source, Mode::None, None, self.game, id)?;
        let script_gravity = match settings["gravityMode"].as_str() {
            Some("room") if self.game.collider_mass && script.usage.script_gravity => {
                return Err(format!("{id}: apply_gravity requires Script-controlled gravity. Change Gravity control or remove the call.").into());
            }
            Some("room") => false,
            Some("script") => true,
            Some(_) => return Err(format!("Invalid gravity control for {id}").into()),
            None => settings["scriptGravity"] == true || script.usage.script_gravity,
        };
        let script_jump = settings["legacyBuiltInJump"]
            .as_bool()
            .map_or(script.usage.script_jump, |value| !value);
        self.sprites.insert(
            id.into(),
            Sprite {
                clips,
                program: script.events,
                physics,
                width,
                height,
                animation,
                layer: settings["layer"].as_i64().unwrap_or(0) as i32,
                team: settings["team"].as_i64().unwrap_or(0) as i32,
                components: components(&settings["components"])?,
                respawn: respawn(&settings["respawn"], &self.game.flags)?,
                emitter: emitter(&settings["emitter"], id)?,
                always_active: settings["alwaysActive"] == true,
                projectile: settings["projectile"].as_str().map(str::to_owned),
                script_jump,
                script_gravity,
                colliders,
                usage: script.usage,
            },
        );
        self.entity_settings.insert(id.into(), settings);
        Ok(())
    }

    fn tile(&mut self, id: &str, authored: &Value, size: u32) -> Result<()> {
        validate_id(id, "tile")?;
        let file = authored["source"].as_str().ok_or("Choose a tile image")?;
        let source = self.art(file, true).and_then(|art| {
            let clips = art.tile_clips(id, file, authored["tag"].as_str().unwrap_or_default(), size)?;
            Ok((art, clips))
        });
        let missing_art = source.is_err();
        let (art, clips) = match source {
            Ok(source) => source,
            Err(error) if self.warnings.is_some() => {
                self.warn(file, error);
                let art = Self::placeholder(size);
                let clips = art.tile_clips(id, file, "", size)?;
                (art, clips)
            }
            Err(error) => return Err(error),
        };
        let mode = Mode::parse(clips.mode)?;
        let drawn = if missing_art || authored["frameColliders"].is_null() { BTreeMap::new() }
            else { serde_json::from_value(authored["frameColliders"].clone())? };
        let shapes = tile_colliders(&art, authored["collider"] != "box", &drawn)?;
        let mut variants = Vec::new();
        for (group, flags) in clips.groups.into_iter().enumerate() {
            for (variant, indices) in clips.clips.iter().enumerate() {
                let index = group * clips.clips.len() + variant;
                let frames = indices
                    .iter()
                    .enumerate()
                    .map(|(frame, &source)| {
                        let mut frame = self.frame(format!("tile/{id}/{index}/{frame}"), &art, source, flags);
                        frame.collider = shapes[source].iter().map(|shape| shape.transformed(flags)).collect();
                        frame
                    })
                    .collect();
                variants.push(frames);
            }
        }
        let preferred = format!("scripts/tiles/{id}.ws");
        let fallback = format!("scripts/tiles/{id}.cbor");
        let path = authored["script"].as_str();
        let source = read_tile_source(
            self.store,
            id,
            authored,
            path.unwrap_or(&preferred),
            path.is_none().then_some(&fallback),
        )?;
        let script = source
            .map(|source| self.game.compile(&source.debug_unit(), self.store, Scope::Tile, &format!("tile:{id}")))
            .transpose()?;
        let initial = script.as_ref().map(|script| &script.initial);
        let physics = if clips.inert {
            Physics::compile(&Value::Null, mode, None, self.game, id)?
        } else {
            Physics::compile(&authored["physics"], mode, None, self.game, id)?
        };
        let settings = initial.map_or_else(
            || authored.clone(),
            |initial| placement(authored, &initial.definition),
        );
        let variant_physics = if clips.inert {
            None
        } else if let Some(initial) = initial {
            let body = overlay(&authored["physics"], &initial.physics);
            Some(Physics::compile(&body, mode, None, self.game, id)?)
        } else {
            None
        };
        let mut hosts = Vec::new();
        if let Some(script) = script {
            if self.game.collider_mass && script.usage.script_gravity {
                return Err(format!("{id}: apply_gravity is not supported on tiles.").into());
            }
            if !script.events.is_empty() {
                for (variant, frames) in variants.iter().enumerate() {
                    let frames: &Vec<Frame> = frames;
                    let group = variant / clips.clips.len();
                    let sequence: Vec<_> = variants
                        [group * clips.clips.len()..(group + 1) * clips.clips.len()]
                        .iter()
                        .flatten()
                        .cloned()
                        .collect();
                    let mut animations = BTreeMap::from([
                        ("default".into(), Clip::new(vec![frames[0].clone()], 0)),
                        ("sequence".into(), Clip::new(sequence.clone(), 0)),
                    ]);
                    for (index, frame) in sequence.into_iter().enumerate() {
                        animations.insert(format!("frame_{index}"), Clip::new(vec![frame], 0));
                    }
                    let name = format!("@tile/{id}/{variant}");
                    let mut sprite = helper_sprite(
                        variant_physics.as_ref().unwrap_or(&physics).clone(),
                        script.events.clone(),
                        f64::from(size),
                    );
                    sprite.usage = script.usage.clone();
                    sprite.clips = animations;
                    self.sprites.insert(name.clone(), sprite);
                    hosts.push(name);
                }
            }
        }
        self.tiles.insert(
            id.into(),
            Tile {
                variants,
                authored_variants: clips.clips.len(),
                physics,
                variant_physics,
                inert: clips.inert,
                settings,
                hosts,
            },
        );
        Ok(())
    }
}

pub fn helper_sprite(physics: Physics, program: MapPrograms, size: f64) -> Sprite {
    Sprite {
        clips: BTreeMap::new(),
        program,
        physics,
        width: size,
        height: size,
        layer: 0,
        animation: "default".into(),
        team: 0,
        components: Vec::new(),
        respawn: Value::Null,
        emitter: Value::Null,
        always_active: false,
        projectile: None,
        script_jump: false,
        script_gravity: false,
        colliders: Colliders::default(),
        usage: Usage::default(),
    }
}

pub fn tile_size(project: &Value) -> Result<u32> {
    match project
        .get("tileSize")
        .filter(|value| !value.is_null())
        .map(Value::as_u64)
        .unwrap_or(Some(24))
    {
        Some(size @ (8 | 16 | 24 | 32)) => Ok(size as u32),
        _ => Err("Set the tile size to 8, 16, 24, or 32 pixels".into()),
    }
}

pub fn validate_id(name: &str, kind: &str) -> Result<()> {
    if name.is_empty()
        || matches!(name, "__proto__" | "constructor" | "prototype")
        || name
            .bytes()
            .any(|byte| !byte.is_ascii_alphanumeric() && !matches!(byte, b'-' | b'_'))
    {
        return Err(format!("Invalid {kind} ID: {name}").into());
    }
    Ok(())
}

pub fn bounded(value: &Value, min: f64, max: f64, label: &str) -> Result<f64> {
    value
        .as_f64()
        .filter(|value| (min..=max).contains(value))
        .ok_or_else(|| format!("Invalid {label}: {value}").into())
}

pub fn whole(value: &Value, min: i64, max: i64, label: &str) -> Result<i64> {
    let value = value
        .as_i64()
        .ok_or_else(|| format!("Expected an integer for {label}"))?;
    if !(min..=max).contains(&value) {
        return Err(format!("Invalid {label}: {value}").into());
    }
    Ok(value)
}

fn value_bounded(value: &Value, min: f64, max: f64, fallback: f64, label: &str) -> Result<f64> {
    if value.is_null() {
        Ok(fallback)
    } else {
        bounded(value, min, max, label)
    }
}

pub fn overlay(value: &Value, extension: &Fields) -> Value {
    let mut entries = value.as_object().cloned().unwrap_or_default();
    entries.extend(extension.clone());
    Value::Object(entries)
}

pub fn placement(base: &Value, compiled: &Fields) -> Value {
    let mut data = base.as_object().cloned().unwrap_or_default();
    for (source, destination) in [
        ("spawn_flag", "flag"),
        ("spawn_when", "when"),
        ("remember_state", "rememberState"),
        ("remember_removal", "persistRemoval"),
        ("flip_x", "flipX"),
        ("standard_movement", "standardMovement"),
        ("spawn_when_connected", "spawnWhenConnected"),
        ("layer", "layer"),
        ("animation", "animation"),
        ("scale", "scale"),
        ("width", "width"),
        ("height", "height"),
        ("gravity_mode", "gravityMode"),
        ("collider", "collider"),
        ("always_active", "alwaysActive"),
        ("collidable", "collidable"),
    ] {
        if let Some(value) = compiled.get(source) {
            data.insert(destination.into(), value.clone());
        }
    }
    if let Some(health) = compiled.get("health") {
        let body = data.entry("physics").or_insert_with(|| json!({}));
        body["health"] = health.clone();
    }
    if let Some(player) = compiled.get("player").and_then(Value::as_i64) {
        data.insert(
            "player".into(),
            if player == 0 {
                Value::Null
            } else {
                Value::from(player - 1)
            },
        );
    }
    for (source, destination) in [
        ("respawn_mode", "mode"),
        ("respawn_ticks", "ticks"),
        ("respawn_flag", "flag"),
        ("respawn_when", "when"),
    ] {
        if let Some(value) = compiled.get(source) {
            data.entry("respawn").or_insert_with(|| json!({}))[destination] = value.clone();
        }
    }
    Value::Object(data)
}

pub fn components(value: &Value) -> Result<Vec<String>> {
    if value.is_null() {
        return Ok(Vec::new());
    }
    let values = value
        .as_array()
        .filter(|values| values.len() <= 32)
        .ok_or("Use up to 32 entity tag names with letters, numbers, and underscores")?;
    let mut found = HashSet::new();
    let mut components = Vec::new();
    for name in values {
        let name = name
            .as_str()
            .filter(|name| crate::expression::variable_name(name))
            .ok_or("Use up to 32 entity tag names with letters, numbers, and underscores")?;
        if found.insert(name) {
            components.push(name.to_owned());
        }
    }
    Ok(components)
}

pub fn respawn(value: &Value, flags: &Fields) -> Result<Value> {
    if value.is_null() || value["mode"] == "default" {
        return Ok(Value::Null);
    }
    match value["mode"].as_str() {
        Some(mode @ ("never" | "on_entry")) => Ok(json!({"mode":mode})),
        Some("delay") => {
            let default = Value::from(60);
            let ticks = whole(
                value
                    .get("ticks")
                    .filter(|v| !v.is_null())
                    .unwrap_or(&default),
                1,
                216000,
                "respawn delay",
            )?;
            if let Some(flag) = value["flag"].as_str().filter(|flag| !flag.is_empty())
                && !flags.contains_key(flag)
            {
                return Err(format!("Unknown respawn flag: {flag}").into());
            }
            Ok(
                json!({"mode":"delay","ticks":ticks,"flag":value["flag"],"when":value["when"].as_bool().unwrap_or(true)}),
            )
        }
        _ => Err("Choose a respawn rule".into()),
    }
}

fn emitter(value: &Value, id: &str) -> Result<Value> {
    if value.is_null() {
        return Ok(Value::Null);
    }
    let effect = value["effect"].as_str().filter(|effect| {
        matches!(
            *effect,
            "sparks" | "dust" | "smoke" | "flame" | "bubbles" | "rain" | "snow"
        )
    });
    let rate = value["rate"]
        .as_u64()
        .filter(|rate| (1..=240).contains(rate));
    let offset = value["offset"].as_array();
    let valid_offset = value["offset"].is_null()
        || offset.is_some_and(|values| {
            values.len() == 2
                && values
                    .iter()
                    .all(|value| value.as_f64().is_some_and(|value| value.abs() <= 4096.0))
        });
    if effect.is_none() || rate.is_none() || !valid_offset {
        return Err(format!("Invalid particle emitter for {id}").into());
    }
    Ok(
        json!({"effect":effect,"rate":rate,"offset":offset.cloned().unwrap_or(vec![0.into(),0.into()])}),
    )
}

fn implicit_entity_script(asset: &Value) -> Value {
    let mut init = Vec::new();
    if let Some(animation) = asset["animation"].as_str().filter(|name| !name.is_empty()) {
        init.push(json!({"op":"animate","tag":animation}));
    }
    if let Some(team) = asset["team"].as_i64() {
        init.push(json!({"op":"set_entity_team","entity":{"actor":"id"},"team":team}));
    }
    if !asset["emitter"].is_null() {
        init.push(json!({"op":"set_emitter","effect":asset["emitter"]["effect"],"rate":asset["emitter"]["rate"],
            "x":asset["emitter"]["offset"][0].as_f64().unwrap_or(0.0),"y":asset["emitter"]["offset"][1].as_f64().unwrap_or(0.0)}));
    }
    let mut script = json!({"events":{"init":[{"op":"init_properties","body":init}]}});
    if asset["scriptGravity"] == true && asset["gravityMode"] != "room" {
        script["events"]["tick"] = json!([{"op":"apply_gravity","modifier":null}]);
    }
    script
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compiles_demo_sprite_tile_and_animation_assets() {
        let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../demo");
        let store = ProjectStore::open(&folder).unwrap();
        let project: Value = serde_json::from_slice(&store.read("project.json").unwrap()).unwrap();
        let game = GameDeclarations::load(&project, &store).unwrap();
        let assets = Assets::compile(&project, &store, &game).unwrap();
        assert_eq!(
            assets.sprites.len(),
            project["sprites"].as_object().unwrap().len()
        );
        assert_eq!(
            assets.tiles.len(),
            project["tiles"].as_object().unwrap().len()
        );
        assert!(!assets.sprites["guardian"].program.is_empty());
        assert!(assets.frames.contains_key("sprite/runner/0"));
    }
}
