//! Assemble a cartridge from a project on the native compiler path.

use crate::{
    assets::{self, Assets, Mode, Physics, Sprite},
    audio::{midi_to_qoa, wav_to_qoa},
    cartridge,
    game::GameDeclarations,
    project::{Error, ProjectStore},
    world::{Atlas, World},
};
use ed25519_dalek::SigningKey;
use serde::Serialize;
use serde_json::{Map, Value, json};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    path::Path,
};

type Result<T> = std::result::Result<T, Error>;
type Object = Map<String, Value>;
pub const RUNTIME_ABI: u32 = 48;

#[derive(Serialize)]
pub struct Audio {
    pub format: String,
    #[serde(with = "serde_bytes")]
    pub data: Vec<u8>,
}

#[derive(Serialize)]
struct Simulation<'a> {
    #[serde(flatten)]
    fields: Object,
    sprites: &'a BTreeMap<String, Sprite>,
    rooms: BTreeMap<&'a str, RoomSimulation<'a>>,
}

#[derive(Serialize)]
struct RoomSimulation<'a> {
    #[serde(flatten)]
    room: &'a Value,
    #[serde(rename = "tileCells", skip_serializing_if = "Option::is_none")]
    tile_cells: Option<&'a BTreeMap<u32, Vec<Value>>>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Media<'a> {
    #[serde(skip_serializing_if = "str::is_empty")]
    display_mode: &'a str,
    #[serde(skip_serializing_if = "str::is_empty")]
    color_profile: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    default_text_color: Option<[u8; 3]>,
    start: &'a str,
    rooms: &'a BTreeMap<String, Value>,
    atlases: &'a BTreeMap<String, Atlas>,
    audio: &'a BTreeMap<String, Audio>,
    camera: &'a Value,
    fonts: Object,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    shaders: BTreeMap<&'a str, &'a crate::shader::Shader>,
    font_glyphs: &'a BTreeMap<char, usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    font_layout: Option<crate::font::Layout>,
    #[serde(skip_serializing_if = "Option::is_none")]
    font_fallback_glyphs: Option<&'a BTreeMap<char, usize>>,
    #[serde(skip_serializing_if = "Value::is_null")]
    minimap: Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    tile_previews: Option<&'a BTreeMap<String, TilePreview>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    sprite_previews: Option<&'a BTreeMap<String, serde_bytes::ByteBuf>>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TilePreview {
    pub mode: Mode,
    pub authored_variants: usize,
    pub variant_modes: Vec<Mode>,
    pub variants: Vec<serde_bytes::ByteBuf>,
}

#[derive(Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Thumbnails {
    pub tile_previews: BTreeMap<String, TilePreview>,
    pub sprite_previews: BTreeMap<String, serde_bytes::ByteBuf>,
    pub sprite_sizes: BTreeMap<String, [f64; 2]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cover_art: Option<serde_bytes::ByteBuf>,
}

pub struct EditorBuild {
    pub cartridge: Vec<u8>,
    pub preview: Vec<u8>,
    pub thumbnails: Thumbnails,
    pub room_authoring: BTreeMap<String, Value>,
    pub shader_definitions: BTreeMap<String, Value>,
    pub entity_behavior: BTreeMap<String, (bool, bool)>,
    pub warnings: Vec<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Card<'a> {
    name: &'a str,
    runtime_abi: u32,
    shareable: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    locale: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    cover_art: Option<&'a serde_bytes::Bytes>,
}

pub fn compile_cartridge(
    store: &ProjectStore,
    locale: Option<&str>,
    key: &SigningKey,
) -> Result<Vec<u8>> {
    Ok(build(store, locale, key, None)?.cartridge)
}

pub struct PlaytestPlayer<'a> {
    pub room: &'a str,
    pub source_room: &'a str,
    pub entity: &'a str,
    pub spawn_cell: Option<[u32; 2]>,
}

pub fn playtest_cartridge(bytes: &[u8], key: &SigningKey, player: PlaytestPlayer<'_>) -> Result<Vec<u8>> {
    use ciborium::Value as Cbor;
    use serde::Deserialize;
    use sha2::{Digest, Sha256};
    type Fields = BTreeMap<String, Cbor>;

    #[derive(Deserialize, Serialize)]
    struct Scene {
        entities: Vec<Fields>,
        #[serde(flatten)]
        fields: Fields,
    }

    #[derive(Deserialize, Serialize)]
    struct Simulation {
        rooms: BTreeMap<String, Scene>,
        #[serde(flatten)]
        fields: Fields,
    }

    let PlaytestPlayer { room, source_room, entity, spawn_cell } = player;
    let invalid = || "Choose a player from another room".to_owned();
    if room == source_room || room.starts_with('@') || source_room.starts_with('@') {
        return Err(invalid().into());
    }
    fn named(spawn: &Fields, name: &str) -> bool {
        spawn.get("name").and_then(Cbor::as_text) == Some(name)
    }
    let is_player = |spawn: &Fields| spawn.get("player").is_some_and(|value| !value.is_null());
    Ok(cartridge::rewrite_simulation(bytes, key, |simulation: &mut Simulation| {
        let mut spawn = simulation.rooms.get(source_room).ok_or_else(invalid)?.entities.iter()
            .find(|spawn| named(spawn, entity) && is_player(spawn)).cloned().ok_or_else(invalid)?;
        let target = simulation.rooms.get_mut(room).ok_or_else(invalid)?;
        if target.entities.iter().any(is_player) { return Err("This room already has a player".into()); }
        if target.entities.iter().any(|spawn| named(spawn, entity)) {
            let name = (1..).map(|index| format!("playtest_player_{index}"))
                .find(|name| !target.entities.iter().any(|spawn| named(spawn, name.as_str()))).unwrap();
            spawn.insert("name".into(), Cbor::Text(name));
        }
        let dimension = |field| target.fields.get(field).and_then(|value| value.as_float()
            .or_else(|| value.as_integer().map(|n| i128::from(n) as f64))).ok_or("Invalid room dimensions");
        let size = dimension("size")?;
        let cols = dimension("cols")?;
        let rows = dimension("rows")?;
        let [x, y] = spawn_cell.filter(|&[x,y]| f64::from(x) < cols && f64::from(y) < rows)
            .map_or([cols * size / 2.0, rows * size / 2.0], |[x,y]| [(f64::from(x) + 0.5) * size, (f64::from(y) + 0.5) * size]);
        spawn.extend([
            ("x".into(), Cbor::Float(x)),
            ("y".into(), Cbor::Float(y)),
            ("player".into(), Cbor::Integer(0.into())),
            ("spawnWhenConnected".into(), Cbor::Bool(false)),
            ("conditions".into(), Cbor::Array(Vec::new())),
            ("persistence".into(), Cbor::Null),
        ]);
        let mut hash = Sha256::new();
        if let Some(key) = target.fields.get("layoutKey").and_then(Cbor::as_text) { hash.update(key); }
        ciborium::into_writer(&spawn, &mut hash).map_err(|error| error.to_string())?;
        target.fields.insert("layoutKey".into(), Cbor::Text(format!("{:x}", hash.finalize())));
        target.entities.push(spawn);
        Ok(())
    })?)
}

pub fn compile_editor(store: &ProjectStore, key: &SigningKey) -> Result<EditorBuild> {
    compile_editor_with_previews(store, key, &|_| Ok(()))
}

pub fn compile_editor_with_previews(
    store: &ProjectStore,
    key: &SigningKey,
    previews: &dyn Fn(&Thumbnails) -> Result<()>,
) -> Result<EditorBuild> {
    build(store, None, key, Some(previews))
}

fn build(
    store: &ProjectStore,
    locale: Option<&str>,
    key: &SigningKey,
    previews: Option<&dyn Fn(&Thumbnails) -> Result<()>>,
) -> Result<EditorBuild> {
    let manifest = store.read("project.json")?;
    let project: Value = serde_json::from_slice(&manifest)?;
    if !project["scriptRuntime"].is_null() && !matches!(project["scriptRuntime"].as_str(),Some("v2"|"v3")) {return Err("Unknown script runtime".into());}
    let tolerate = previews.is_some();
    let audio = || compile_audio(&project["audio"], store, tolerate);
    #[cfg(not(target_arch = "wasm32"))]
    if previews.is_some() && project["audio"].as_object().is_some_and(|audio| !audio.is_empty()) {
        return std::thread::scope(|scope| {
            let audio = scope.spawn(audio);
            assemble(store, locale, key, &project, previews, || {
                audio.join().map_err(|_| "The audio build worker stopped")?
            })
        });
    }
    assemble(store, locale, key, &project, previews, audio)
}

fn assemble(
    store: &ProjectStore,
    locale: Option<&str>,
    key: &SigningKey,
    project: &Value,
    previews: Option<&dyn Fn(&Thumbnails) -> Result<()>>,
    audio: impl FnOnce() -> Result<(BTreeMap<String, Audio>, Vec<String>)>,
) -> Result<EditorBuild> {
    let editor = previews.is_some();
    #[cfg(not(target_arch="wasm32"))]
    if project["scriptRuntime"]=="v3"{crate::source::prefetch_assembly(store);}
    let game = GameDeclarations::load_with_fallbacks(project, store, editor)?;
    let default_text_color = if project["fontColor"].is_null() {
        None
    } else {
        let hex = project["fontColor"].as_str()
            .and_then(|value| value.strip_prefix('#'))
            .filter(|value| value.len() == 6 && value.bytes().all(|byte| byte.is_ascii_hexdigit()))
            .ok_or("Choose a font color such as #a6e3a1")?;
        let [_, r, g, b] = u32::from_str_radix(hex, 16).unwrap().to_be_bytes();
        Some([r, g, b])
    };
    let mut assets = Assets::compile_with_fallbacks(project, store, &game, editor)?;
    let startup_menu = game
        .startup
        .as_ref()
        .and_then(|script| script.initial.definition.get("startup_menu"))
        .or_else(|| project.get("startupMenu"))
        .and_then(Value::as_str)
        .unwrap_or_default();
    if !startup_menu.is_empty()
        && game
            .menus
            .get(startup_menu)
            .is_none_or(|menu| menu["fullScreen"] != true)
    {
        return Err("Choose a full-screen menu for Startup menu screen".into());
    }
    let startup = game.startup.as_ref().map(|script| &script.events);
    if startup.is_some_and(|program| !program.is_empty()) || !startup_menu.is_empty() {
        let physics = Physics::compile(&Value::Null, Mode::None, None, &game, "Game script")?;
        let program = startup.cloned().unwrap_or_default();
        assets
            .sprites
            .insert("@game".into(), assets::helper_sprite(physics, program, 1.0));
    }
    let thumbnails = if let Some(previews) = previews {
        let thumbnails = thumbnails(&assets)?;
        previews(&thumbnails)?;
        thumbnails
    } else {
        Thumbnails::default()
    };
    let world = World::compile(project, store, &game, &mut assets)?;
    if project["scriptRuntime"] == "v3" {crate::v3::attach(store,&mut assets.sprites)?;}
    let (audio, mut warnings) = audio()?;
    warnings.extend(assets.warnings.take().unwrap_or_default());
    warnings.extend(game.unavailable_shaders.values().cloned());
    for (room, view) in &world.views {
        for id in [view["music"].as_str(), view["ambience"].as_str()]
            .into_iter()
            .flatten()
        {
            if !id.is_empty() && !audio.contains_key(id)
                && !(editor && project["audio"].get(id).is_some())
            {
                return Err(format!("Unknown room audio in {room}: {id}").into());
            }
        }
    }
    let camera = compile_camera(if game.source.is_some() {
        &Value::Null
    } else {
        &project["camera"]
    })?;
    let mode = if game.source.is_some() {
        "off"
    } else {
        project["minimap"].as_str().unwrap_or("off")
    };
    let minimap = minimap(&world, mode, game.source.is_some())?;
    let locale = locale.or_else(|| {
        (!game.localization.default.is_empty()).then_some(game.localization.default.as_str())
    });
    let strings = game.localization.strings(locale)?;
    let menus = localize_menus(&game.menus, &strings);
    let items = compile_items(&project["items"], &strings)?;
    let events: Vec<_> = game.events.keys().collect();
    let collider_mass = game.collider_mass
        && (assets
            .sprites
            .values()
            .any(|sprite| sprite.physics.mass.is_some())
            || world
                .rooms
                .values()
                .filter_map(|room| room["entities"].as_array())
                .flatten()
                .any(|entity| entity["physics"]["mass"].is_number()));
    let dead_zone = if project["cameraDeadZoneY"].is_null() { 0 }
        else { assets::whole(&project["cameraDeadZoneY"], 0, 64, "vertical camera dead zone")? };
    let fields = json!({"start":world.start,"id":game.save_id,"camera":camera,"cameraDeadZoneY":dead_zone,
        "pixelUnits":game.pixel_units,"colliderMass":collider_mass,"carryPlayers":world.carry_players,
        "globals":game.legacy_globals,"initialGlobals":game.initial_globals,"flags":game.flags,
        "events":events,"controls":game.controls,"collections":game.schema.runtime(),
        "startupMenu":startup_menu,"items":items,"text":strings,"menus":menus,"minimap":mode,
        "fonts":world.named_fonts.keys().collect::<Vec<_>>()})
        .as_object_mut().map(std::mem::take).unwrap();
    let simulation = Simulation {
        fields,
        sprites: &assets.sprites,
        rooms: world
            .rooms
            .iter()
            .map(|(id, room)| {
                (
                    id.as_str(),
                    RoomSimulation {
                        room,
                        tile_cells: world.tile_cells.get(id),
                    },
                )
            })
            .collect(),
    };
    let (_, display_mode, color_profile) = crate::world::display_profile(project)?;
    let mut media = Media {
        display_mode: if display_mode == "standard" { "" } else { display_mode },
        color_profile: if color_profile == "original" { "" } else { color_profile },
        default_text_color,
        start: &world.start,
        rooms: &world.views,
        atlases: &world.atlases,
        audio: &audio,
        camera: &camera,
        fonts: world
            .named_fonts
            .iter()
            .map(|(id, font)| {
                (
                    id.clone(),
                    json!({"layout":font.layout,"glyphs":font.glyphs}),
                )
            })
            .collect(),
        shaders: world
            .shader_assets
            .iter()
            .map(|id| (id.as_str(), &game.shaders[id]))
            .collect(),
        font_glyphs: &world.font.glyphs,
        font_layout: world.font.layout,
        font_fallback_glyphs: world.font_fallback.as_ref().map(|font| &font.glyphs),
        minimap,
        tile_previews: None,
        sprite_previews: None,
    };
    if display_mode == "ascii" {
        media.shaders.insert("@display/ascii", crate::shader::ascii_display()?);
    }
    let card = Card {
        name: &game.name,
        runtime_abi: if project["scriptRuntime"] == "v3" {48} else if dead_zone != 0 { world.command_abi.max(47) } else if world.command_abi != 0 { world.command_abi } else if world.math_sign { 42 } else if world.types_text { 41 } else if default_text_color.is_some() { 40 } else if display_mode != "standard" { 39 } else if color_profile != "original" { 38 } else { 37 },
        shareable: project["shareable"] != false,
        locale,
        cover_art: assets.cover.as_deref().map(serde_bytes::Bytes::new),
    };
    let prepared = cartridge::prepare(&card, &simulation)?;
    let cartridge = prepared.pack(&media, key)?;
    let preview = if editor {
        media.tile_previews = Some(&thumbnails.tile_previews);
        media.sprite_previews = Some(&thumbnails.sprite_previews);
        prepared.pack(&media, key)?
    } else {
        Vec::new()
    };
    let entity_behavior = if editor {
        assets
            .sprites
            .iter()
            .filter(|(id, _)| !id.starts_with('@'))
            .map(|(id, sprite)| (id.clone(), (sprite.script_gravity, sprite.script_jump)))
            .collect()
    } else {
        BTreeMap::new()
    };
    let shader_definitions = game.shaders.into_iter().map(|(id, shader)| {
        let data = Value::Object(shader.descriptor);
        (id,json!({"title":data["title"],"uniformSize":data["uniformSize"],"parameters":data["parameters"]}))
    }).collect();
    Ok(EditorBuild {
        cartridge,
        preview,
        thumbnails,
        room_authoring: world.authoring,
        shader_definitions,
        entity_behavior,
        warnings,
    })
}

fn thumbnails(assets: &Assets<'_>) -> Result<Thumbnails> {
    let mut output = Thumbnails {
        cover_art: assets.cover.clone().map(serde_bytes::ByteBuf::from),
        ..Default::default()
    };
    let thumbnail = |frame: &crate::assets::Frame| -> Result<serde_bytes::ByteBuf> {
        let image = &assets.frames[&frame.image];
        Ok(
            gamewaffle_asset_codec::encode_png(image.width, image.height, image.pixels.rgba())?
                .into(),
        )
    };
    for (id, tile) in &assets.tiles {
        let mode = tile.variant_physics.as_ref().unwrap_or(&tile.physics).mode;
        let variants = tile
            .variants
            .iter()
            .map(|clip| thumbnail(&clip[0]))
            .collect::<Result<_>>()?;
        output.tile_previews.insert(
            id.clone(),
            TilePreview {
                mode: tile.physics.mode,
                authored_variants: tile.authored_variants,
                variant_modes: vec![mode; tile.variants.len()],
                variants,
            },
        );
    }
    for (id, sprite) in assets.sprites.iter().filter(|(id, _)| !id.starts_with('@')) {
        let frame = &sprite
            .clips
            .get(&sprite.animation)
            .unwrap_or(&sprite.clips["default"])
            .frames[0];
        output.sprite_previews.insert(id.clone(), thumbnail(frame)?);
        output
            .sprite_sizes
            .insert(id.clone(), [sprite.width, sprite.height]);
    }
    Ok(output)
}

fn compile_audio(value: &Value, store: &ProjectStore, tolerate: bool) -> Result<(BTreeMap<String, Audio>, Vec<String>)> {
    let mut audio = BTreeMap::new();
    let mut warnings = Vec::new();
    let Some(values) = value.as_object() else {
        return Ok((audio, warnings));
    };
    for (id, config) in values {
        assets::validate_id(id, "audio")?;
        match read_audio(config, store, id) {
            Ok(sound) => { audio.insert(id.clone(), sound); }
            Err(error) if tolerate => warnings.push(format!("Audio {id}: {error}")),
            Err(error) => return Err(error),
        }
    }
    Ok((audio, warnings))
}

fn read_audio(config: &Value, store: &ProjectStore, id: &str) -> Result<Audio> {
    let path = config
        .as_str()
        .or(config["source"].as_str())
        .ok_or("Choose a sound asset")?;
    let kind = Path::new(path)
        .extension()
        .and_then(|extension| extension.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    let data = store.read(path)?;
    let (format, data) = match kind.as_str() {
        "wav" if config["compress"] != false => ("qoa".into(), wav_to_qoa(&data)?),
        "midi" | "mid" => {
            let path = config["soundFont"]
                .as_str()
                .filter(|path| path.to_ascii_lowercase().ends_with(".sf2"))
                .ok_or_else(|| format!("Choose a SoundFont (.sf2) for {id}"))?;
            ("qoa".into(), midi_to_qoa(&data, &store.read(path)?)?)
        }
        "wav" | "ogg" | "oga" | "opus" | "qoa" => (kind, data.into_owned()),
        _ => return Err(format!("Unsupported audio format: {kind}").into()),
    };
    Ok(Audio { format, data })
}

fn localize(label: &str, strings: &Object) -> String {
    label
        .strip_prefix("text.")
        .and_then(|key| strings.get(key))
        .and_then(Value::as_str)
        .unwrap_or(label)
        .into()
}

fn localize_menus(menus: &Object, strings: &Object) -> Object {
    menus
        .iter()
        .map(|(id, definition)| {
            let mut menu = definition.clone();
            menu["title"] = localize(definition["title"].as_str().unwrap(), strings).into();
            menu["options"] = definition["options"]
                .as_array()
                .unwrap()
                .iter()
                .map(|label| Value::from(localize(label.as_str().unwrap(), strings)))
                .collect();
            (id.clone(), menu)
        })
        .collect()
}

fn compile_items(items: &Value, strings: &Object) -> Result<Object> {
    let mut definitions = Map::new();
    let Some(items) = items.as_object() else {
        return Ok(definitions);
    };
    for (id, value) in items {
        if !crate::expression::variable_name(id) {
            return Err(format!("Invalid item ID {id}").into());
        }
        let flag = value["flag"].as_str().filter(|flag| !flag.is_empty());
        if flag.is_some_and(|flag| !crate::expression::variable_name(flag)) {
            return Err(format!("Invalid item flag {flag:?}").into());
        }
        let label = value["label"].as_str().filter(|label| !label.is_empty());
        if let Some(key) = label.and_then(|label| label.strip_prefix("text."))
            && !strings.contains_key(key)
        {
            return Err(format!("Add text key {key} for item {id}").into());
        }
        let label = label.map(|label| localize(label, strings));
        definitions.insert(
            id.clone(),
            json!({"consumable":value["consumable"]==true,"flag":flag,"label":label}),
        );
    }
    Ok(definitions)
}

fn compile_camera(value: &Value) -> Result<Value> {
    let field = |name: &str, default, min, max| {
        if value[name].is_null() {
            Ok(default)
        } else {
            assets::whole(&value[name], min, max, name)
        }
    };
    let mut camera = json!({"min_width":field("min_width",128,128,512)?,"min_height":field("min_height",128,128,512)?,
        "max_width":field("max_width",512,128,512)?,"max_height":field("max_height",512,128,512)?,
        "zoom":field("zoom",2,1,8)?});
    for (min, max) in [("min_width", "max_width"), ("min_height", "max_height")] {
        if camera[min].as_i64() > camera[max].as_i64() {
            return Err("Camera minimum exceeds maximum".into());
        }
    }
    if !value["resolution"].is_null() {
        let Some([width, height]) = value["resolution"].as_array().map(Vec::as_slice) else {
            return Err("Set the resolution width and height".into());
        };
        camera["resolution"] = json!([
            assets::whole(width, 64, 512, "screen resolution")?,
            assets::whole(height, 64, 512, "screen resolution")?
        ]);
    }
    Ok(camera)
}

fn minimap(world: &World, mode: &str, scripted: bool) -> Result<Value> {
    if !matches!(mode, "off" | "world" | "explored" | "") {
        return Err("Choose World, Explored, or Off for the minimap".into());
    }
    if !scripted && matches!(mode, "off" | "") {
        return Ok(Value::Null);
    }
    let mut links: HashMap<&str, Vec<(&str, i64, i64)>> = world
        .rooms
        .keys()
        .filter(|id| !id.starts_with('@'))
        .map(|id| (id.as_str(), Vec::new()))
        .collect();
    let mut edges = Vec::new();
    let mut drawn = HashSet::new();
    for (id, room) in world.rooms.iter().filter(|(id, _)| !id.starts_with('@')) {
        if let Some(exits) = room["exits"].as_object() {
            for (edge, route) in exits {
                let (dx, dy) = match edge.as_str() {
                    "left" => (-1, 0),
                    "right" => (1, 0),
                    "up" => (0, -1),
                    "down" => (0, 1),
                    _ => continue,
                };
                for target in route["targets"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                {
                    links.get_mut(id.as_str()).unwrap().push((target, dx, dy));
                    links.get_mut(target).unwrap().push((id, -dx, -dy));
                    let mut pair = [id.as_str(), target];
                    pair.sort_unstable();
                    if id != target && drawn.insert(pair) {
                        edges.push(pair);
                    }
                }
            }
        }
    }
    let mut occupied = HashSet::new();
    let mut positions = BTreeMap::new();
    let mut right = 0;
    for root in std::iter::once(world.start.as_str()).chain(
        links
            .keys()
            .copied()
            .collect::<std::collections::BTreeSet<_>>(),
    ) {
        if positions.contains_key(root) {
            continue;
        }
        let root_x = right;
        occupied.insert((root_x, 0i64));
        positions.insert(root, (root_x, 0i64));
        let mut queue = std::collections::VecDeque::from([root]);
        while let Some(id) = queue.pop_front() {
            let (x, y) = positions[id];
            right = right.max(x + 3);
            for &(target, dx, dy) in &links[id] {
                if positions.contains_key(target) {
                    continue;
                }
                let (mut x, mut y) = (x + dx, y + dy);
                let mut n = 0;
                while occupied.contains(&(x, y)) {
                    n += 1;
                    let delta = if n % 2 == 1 { n } else { -n };
                    if dx != 0 {
                        y += delta;
                    } else {
                        x += delta;
                    }
                }
                occupied.insert((x, y));
                positions.insert(target, (x, y));
                queue.push_back(target);
            }
        }
    }
    let rooms: BTreeMap<_, _> = positions
        .into_iter()
        .map(|(id, (x, y))| (id, [x * 4, y * 4, 3, 3]))
        .collect();
    Ok(json!({"mode":mode,"rooms":rooms,"edges":edges}))
}

#[cfg(test)]
mod tests {
    use super::*;
    use ciborium::value::Value as Cbor;
    use miniz_oxide::inflate::decompress_to_vec;

    #[test]
    fn scripted_save_requires_a_player_that_can_persist_it() {
        let store = ProjectStore::from_memory(BTreeMap::from([
            ("project.json".into(),
                br#"{"name":"Save game","rooms":{"room":{"cols":16,"rows":12}}}"#.to_vec()),
            ("scripts/rooms/room.ws".into(), b"on start\n  save_game()\nend\n".to_vec()),
        ])).unwrap();
        let bytes = compile_cartridge(&store, None, &SigningKey::from_bytes(&[7; 32])).unwrap();
        let size = u32::from_le_bytes(bytes[14..18].try_into().unwrap()) as usize;
        let card: Value = ciborium::from_reader(&bytes[22..22 + size]).unwrap();
        assert_eq!(card["runtimeAbi"], 45);
    }

    #[test]
    fn ascii_cartridge_includes_the_compiled_glyph_shader() {
        let store = ProjectStore::from_memory(BTreeMap::from([(
            "project.json".into(),
            br#"{"name":"ASCII","displayMode":"ascii","rooms":{"room":{"cols":16,"rows":12}}}"#.to_vec(),
        )])).unwrap();
        let bytes = compile_cartridge(&store, None, &SigningKey::from_bytes(&[7; 32])).unwrap();
        let header = |offset| u32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap()) as usize;
        let media_start = 22 + header(14) + header(6);
        let media = &bytes[media_start..bytes.len() - 96];
        let expanded;
        let media = if header(18) != 0 {
            expanded = decompress_to_vec(media).unwrap();
            expanded.as_slice()
        } else {
            media
        };
        let media: Cbor = ciborium::from_reader(media).unwrap();
        let shaders = media.as_map().unwrap().iter()
            .find(|(key, _)| key.as_text() == Some("shaders")).unwrap().1.as_map().unwrap();
        assert!(shaders.iter().any(|(key, _)| key.as_text() == Some("@display/ascii")));
    }

    #[test]
    fn compiles_and_signs_the_demo_from_its_source_project() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../demo");
        let store = ProjectStore::open(&root).unwrap();
        let key = SigningKey::from_bytes(&[7; 32]);
        let bytes = compile_cartridge(&store, None, &key).unwrap();
        let header =
            |offset| u32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap()) as usize;
        let card_end = 22 + header(14);
        let cbor = decompress_to_vec(&bytes[card_end..card_end + header(6)]).unwrap();
        let simulation: Cbor = ciborium::from_reader(cbor.as_slice()).unwrap();
        let field = |name| {
            simulation
                .as_map()
                .unwrap()
                .iter()
                .find(|(key, _)| key.as_text() == Some(name))
                .map(|(_, value)| value)
                .unwrap()
        };
        assert_eq!(field("start").as_text(), Some("yard"));
        assert_eq!(field("rooms").as_map().unwrap().len(), 4);
        assert!(
            field("sprites")
                .as_map()
                .unwrap()
                .iter()
                .any(|(key, _)| key.as_text() == Some("guardian"))
        );
        let end = bytes.len() - 96;
        let signature = ed25519_dalek::Signature::from_bytes(bytes[end + 32..].try_into().unwrap());
        key.verifying_key()
            .verify_strict(&bytes[..end], &signature)
            .unwrap();
    }
}
