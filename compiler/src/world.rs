//! Compile room placements, tile layers, and frame atlases.

mod effects;
mod seams;
mod styles;

use crate::{
    art::{self, Pixels},
    assets::{self, Assets, Frame, FrameArt, Mode, Physics},
    bytecode::{CompiledScript, Usage},
    font::{self, Font},
    game::GameDeclarations,
    generated_cache::GeneratedCache,
    initial::Scope,
    project::{Error, ProjectStore},
    source::read_script,
};
use gamewaffle_asset_codec::color::{ColorProfile, convert_layer};
use indexmap::IndexMap;
use serde::Serialize;
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet, HashSet};

type Result<T> = std::result::Result<T, Error>;
type Object = Map<String, Value>;
type Images = IndexMap<String, FrameArt>;
const DIRECTIONS: [&str; 4] = ["left", "right", "up", "down"];

#[derive(Clone, Serialize)]
pub struct Atlas {
    pub entries: BTreeMap<String, [u32; 4]>,
    #[serde(with = "serde_bytes")]
    pub png: Vec<u8>,
}

fn room_atlas(images: &Images, profile: ColorProfile, terminal: bool) -> Result<Atlas> {
    static CACHE: GeneratedCache<Atlas> = GeneratedCache::new(48 * 1024 * 1024);
    let mut hash = Sha256::new();
    hash.update([u8::from(terminal)]);
    hash.update(format!("{profile:?}"));
    for (name, frame) in images {
        hash.update((name.len() as u64).to_le_bytes());
        hash.update(name.as_bytes());
        hash.update(frame.width.to_le_bytes());
        hash.update(frame.height.to_le_bytes());
        hash.update(frame.pixels.rgba());
    }
    CACHE.get_or_build(hash.finalize().into(), || {
        let converted: Images = images.iter().map(|(name, frame)| {
            let mut frame = frame.clone();
            let terminal = terminal && !["ui/font", "shader/", "post/"].iter().any(|prefix| name.starts_with(prefix));
            if !name.starts_with("ui/font-mask") && (terminal || profile != ColorProfile::Original) {
                let mut rgba = frame.pixels.rgba().to_vec();
                convert_layer(profile, terminal, &mut rgba);
                frame.pixels = Pixels::owned(rgba);
            }
            (name.clone(), frame)
        }).collect();
        let atlas = art::pack_atlas(converted.iter().map(|(name, image)| (name.as_str(), image.image())))?;
        let entries: BTreeMap<_, _> = atlas.entries.iter()
            .map(|entry| (entry.id.to_owned(), entry.rect)).collect();
        let bytes = atlas.png.len() + entries.keys().map(|name| name.len() + 64).sum::<usize>();
        Ok((Atlas { entries, png: atlas.png }, bytes))
    })
}

pub(crate) fn display_profile(project: &Value) -> Result<(ColorProfile, &str, &str)> {
    let field = |name: &str, default| match &project[name] {
        Value::Null => Ok(default),
        Value::String(value) => Ok(value.as_str()),
        _ => Err(format!("Expected a string for {name}")),
    };
    let mode = field("displayMode", "standard")?;
    if !matches!(mode, "standard" | "ascii" | "pixel") {
        return Err(format!("Unknown display mode: {mode}").into());
    }
    let name = field("colorProfile", if mode == "pixel" { "black-white" } else { "original" })?;
    Ok((ColorProfile::parse(name)?, mode, name))
}

pub struct World {
    pub rooms: BTreeMap<String, Value>,
    pub tile_cells: BTreeMap<String, BTreeMap<u32, Vec<Value>>>,
    pub views: BTreeMap<String, Value>,
    pub atlases: BTreeMap<String, Atlas>,
    pub authoring: BTreeMap<String, Value>,
    pub start: String,
    pub carry_players: bool,
    pub font: Font,
    pub named_fonts: BTreeMap<String, Font>,
    pub font_fallback: Option<Font>,
    pub shader_assets: BTreeSet<String>,
    pub types_text: bool,
    pub math_sign: bool,
    pub command_abi: u32,
}

#[derive(Clone)]
struct Authored {
    script: Option<CompiledScript>,
    exits: Object,
    background: Option<String>,
    background_image: Option<String>,
}

impl World {
    pub fn compile(
        project: &Value,
        store: &ProjectStore,
        game: &GameDeclarations,
        assets: &mut Assets<'_>,
    ) -> Result<Self> {
        let (profile, display_mode, _) = display_profile(project)?;
        let default_background = if display_mode == "pixel" && profile == ColorProfile::BlackWhite {
            "#ffffff"
        } else {
            "#101a23"
        };
        let size = assets::tile_size(project)?;
        let rooms = project["rooms"]
            .as_object()
            .filter(|rooms| !rooms.is_empty())
            .ok_or("Choose a valid starting room")?;
        let start = project["start"]
            .as_str()
            .unwrap_or_else(|| rooms.keys().next().unwrap())
            .to_owned();
        if !rooms.contains_key(&start) {
            return Err("Choose a valid starting room".into());
        }
        let mut scripts = BTreeMap::new();
        let mut hud = BTreeSet::new();
        let mut shader_assets = BTreeSet::new();
        let mut font_ids = BTreeSet::new();
        let mut uses_text_color = false;
        let mut types_text = false;
        let mut math_sign = false;
        let mut command_abi = 0u32;
        let mut tile_sensing = false;
        let mut assigns_player = false;
        let mut script_border = false;
        if let Some(startup) = &game.startup {
            hud.extend(startup.usage.hud_sprites.iter().cloned());
            shader_assets.extend(startup.usage.shader_assets.iter().cloned());
            font_ids.extend(startup.usage.fonts.iter().cloned());
            uses_text_color |= startup.usage.text_color;
            types_text |= startup.usage.type_text;
            math_sign |= startup.usage.math_sign;
            command_abi = command_abi.max(startup.usage.command_abi);
            tile_sensing |= startup.usage.tile_sensing;
            assigns_player |= startup.usage.assigns_player;
            script_border |= startup.usage.script_border;
        }
        for sprite in assets.sprites.values() {
            hud.extend(sprite.usage.hud_sprites.iter().cloned());
            shader_assets.extend(sprite.usage.shader_assets.iter().cloned());
            font_ids.extend(sprite.usage.fonts.iter().cloned());
            uses_text_color |= sprite.usage.text_color;
            types_text |= sprite.usage.type_text;
            math_sign |= sprite.usage.math_sign;
            command_abi = command_abi.max(sprite.usage.command_abi);
            for shape in sprite.clips.values().flat_map(|clip| &clip.frames).flat_map(|frame| &frame.collider) {
                command_abi = command_abi.max(shape.tile_abi());
            }
            tile_sensing |= sprite.usage.tile_sensing;
            assigns_player |= sprite.usage.assigns_player;
        }
        for (id, room) in rooms {
            assets::validate_id(id, "room")?;
            let source = read_room(id, room, store, game)?;
            if let Some(script) = &source.script {
                hud.extend(script.usage.hud_sprites.iter().cloned());
                shader_assets.extend(script.usage.shader_assets.iter().cloned());
                font_ids.extend(script.usage.fonts.iter().cloned());
                uses_text_color |= script.usage.text_color;
                types_text |= script.usage.type_text;
                math_sign |= script.usage.math_sign;
                command_abi = command_abi.max(script.usage.command_abi);
                tile_sensing |= script.usage.tile_sensing;
                assigns_player |= script.usage.assigns_player;
            }
            scripts.insert(id.clone(), source);
        }
        let map = seams::Map::new(rooms, &scripts, &start, size)?;
        let plan = styles::plan(rooms, &scripts, size)?;
        let encounters = styles::encounters(&project["encounters"], &assets.sprites)?;
        let mut player_types = BTreeSet::new();
        if assigns_player {
            player_types.extend(assets.entity_settings.keys().cloned());
        }
        for (id, room) in rooms {
            for (name, entity) in names(list(room, "entities"))
                .into_iter()
                .zip(list(room, "entities"))
            {
                let definition = scripts[id]
                    .script
                    .as_ref()
                    .and_then(|script| script.initial.instances.get(&name))
                    .and_then(Value::as_object);
                let placement = definition.map_or_else(
                    || entity.clone(),
                    |definition| assets::placement(entity, definition),
                );
                if !placement["player"].is_null()
                    && let Some(sprite) = placement["sprite"].as_str()
                {
                    player_types.insert(sprite.to_owned());
                }
            }
        }
        let carry_players = (rooms.len() > 1 || !plan.roots.is_empty()) && !player_types.is_empty();
        let mut global_images = Images::new();
        for name in &hud {
            include_sprite(assets, &mut global_images, name, &mut HashSet::new())?;
        }
        if let Some(items) = project["items"].as_object() {
            for (id, item) in items {
                if let Some(file) = item["icon"].as_str().filter(|file| !file.is_empty()) {
                    let art = assets.art(file, false)?;
                    global_images.insert(
                        format!("ui/item/{id}"),
                        FrameArt {
                            width: art.width,
                            height: art.height,
                            pixels: art.frames[0].pixels.clone(),
                        },
                    );
                }
            }
        }
        let builtin = font::builtin()?;
        let default_id = game
            .startup
            .as_ref()
            .and_then(|script| script.initial.definition.get("default_font"))
            .or_else(|| project.get("activeBitfont"))
            .and_then(Value::as_str)
            .unwrap_or_default();
        let mut named_fonts = BTreeMap::new();
        let default = if !matches!(default_id, "" | "builtin" | "legacy") {
            let config = project["bitfonts"]
                .get(default_id)
                .ok_or("Choose an installed bitfont")?;
            let font = use_font(font::read_bitfont(config, store, assets), assets, default_id, &builtin)?;
            named_fonts.insert(default_id.into(), font.clone());
            font
        } else if let Some(source) = project["font"].as_str().filter(|_| default_id != "builtin") {
            let result = font::legacy(
                assets,
                source,
                project["fontCharacters"].as_str().unwrap_or_default(),
            );
            use_font(result, assets, source, &builtin)?
        } else {
            builtin.clone()
        };
        for id in &font_ids {
            if !named_fonts.contains_key(id) {
                let font = if id == "builtin" {
                    builtin.clone()
                } else {
                    use_font(font::read_bitfont(&project["bitfonts"][id], store, assets), assets, id, &builtin)?
                };
                named_fonts.insert(id.clone(), font);
            }
        }
        let fallback = (default.layout.is_some() || !font_ids.is_empty()).then_some(builtin);
        if let Some(fallback) = &fallback {
            global_images.insert("ui/font-fallback".into(), fallback.art.clone());
        }
        for id in &font_ids {
            global_images.insert(format!("ui/font/{id}"), named_fonts[id].art.clone());
        }
        global_images.insert("ui/font".into(), default.art.clone());
        if !project["fontColor"].is_null()
            || (uses_text_color && !matches!(profile, ColorProfile::Original | ColorProfile::Grayscale))
        {
            let masks: Vec<_> = global_images.iter().filter_map(|(id, frame)| {
                let suffix = id.strip_prefix("ui/font")?;
                let mut frame = frame.clone();
                let mut rgba = frame.pixels.rgba().to_vec();
                for pixel in rgba.chunks_exact_mut(4) {
                    pixel[..3].fill(255);
                }
                frame.pixels = Pixels::owned(rgba);
                Some((format!("ui/font-mask{suffix}"), frame))
            }).collect();
            global_images.extend(masks);
        }

        let mut world = Self {
            rooms: BTreeMap::new(),
            tile_cells: BTreeMap::new(),
            views: BTreeMap::new(),
            atlases: BTreeMap::new(),
            authoring: BTreeMap::new(),
            start,
            carry_players,
            font: default,
            named_fonts,
            font_fallback: fallback,
            shader_assets,
            types_text,
            math_sign,
            command_abi,
        };
        let mut compiled = BTreeMap::new();
        for (id, original) in rooms {
            let source = scripts[id].clone();
            let room = RoomBuilder::build(
                id,
                original,
                source,
                size,
                game,
                assets,
                global_images.clone(),
                &player_types,
                carry_players,
                tile_sensing,
                script_border,
                rooms,
                &map,
                &encounters,
                default_background,
                0,
            )?;
            compiled.insert(id.clone(), room);
        }
        for (id, copy) in &plan.rooms {
            let original = styles::rotate(&rooms[&copy.source], size, copy.turns)?;
            let mut source = scripts[&copy.source].clone();
            source.exits.clear();
            let room = RoomBuilder::build(
                id,
                &original,
                source,
                size,
                game,
                assets,
                global_images.clone(),
                &player_types,
                carry_players,
                tile_sensing,
                script_border,
                rooms,
                &map,
                &encounters,
                default_background,
                copy.turns,
            )?;
            compiled.insert(id.clone(), room);
        }
        for (id, generation) in plan.roots {
            compiled.get_mut(&id).unwrap().room["generation"] = generation.clone();
            if generation["kind"] == "roguelike" {
                let templates = std::iter::once(id.as_str()).chain(
                    list(&generation, "candidates")
                        .iter()
                        .flat_map(|candidate| list(candidate, "rooms"))
                        .filter_map(Value::as_str),
                );
                for template in templates {
                    let room = compiled.get_mut(template).unwrap();
                    if room.room["portals"].is_null() {
                        room.room["portals"] = styles::portals(&room.room, &assets.sprites);
                    }
                }
                let room = compiled.get_mut(&id).unwrap();
                room.authoring["portals"] = room.room["portals"].clone();
                continue;
            }
            let sections: Vec<_> = list(&generation, "sections")
                .iter()
                .filter_map(Value::as_str)
                .collect();
            let originals: Vec<_> = sections
                .iter()
                .map(|id| {
                    let source = &compiled[*id];
                    (source.room.clone(), source.images.clone())
                })
                .collect();
            for (index, section) in sections.iter().enumerate() {
                let previous = (index + sections.len() - 1) % sections.len();
                let next = (index + 1) % sections.len();
                let room = compiled.get_mut(*section).unwrap();
                styles::stitch(
                    room,
                    (&originals[previous].0, &originals[previous].1),
                    (&originals[next].0, &originals[next].1),
                    generation["direction"].as_str().unwrap(),
                    &assets.frames,
                )?;
                let mut neighbors = Vec::new();
                for neighbor in [sections[previous], sections[next]] {
                    if neighbor != *section && !neighbors.contains(&neighbor) {
                        neighbors.push(neighbor);
                    }
                }
                room.room["neighbors"] = json!(neighbors);
                room.view["neighbors"] = json!(neighbors);
                layout_key(&mut room.room)?;
            }
        }
        for (id, mut room) in compiled {
            world.command_abi = world.command_abi.max(room.tile_collider_abi);
            world.atlases.insert(id.clone(), room_atlas(&room.images, profile, display_mode == "ascii")?);
            if profile != ColorProfile::Original {
                if let Some(rgb) = room.view["background"].as_str().and_then(|color| {
                    let digits = color.strip_prefix('#').filter(|value| value.len() == 6)?;
                    let packed = u32::from_str_radix(digits, 16).ok()?;
                    Some([(packed >> 16) as u8, (packed >> 8) as u8, packed as u8])
                }) {
                    let [r, g, b] = profile.background(rgb);
                    let color = json!(format!("#{r:02x}{g:02x}{b:02x}"));
                    room.view["background"] = color.clone();
                    room.room["background"] = color;
                }
            }
            world.views.insert(id.clone(), room.view);
            world.rooms.insert(id.clone(), room.room);
            if !room.tile_cells.is_empty() {
                world.tile_cells.insert(id.clone(), room.tile_cells);
            }
            if rooms.contains_key(&id) {
                world.authoring.insert(id, room.authoring);
            }
        }
        Ok(world)
    }
}

fn use_font(result: Result<Font>, assets: &mut Assets<'_>, name: &str, builtin: &Font) -> Result<Font> {
    match result {
        Err(error) if assets.warnings.is_some() => {
            assets.warn(name, error);
            Ok(builtin.clone())
        }
        other => other,
    }
}

fn read_room(
    id: &str,
    room: &Value,
    store: &ProjectStore,
    game: &GameDeclarations,
) -> Result<Authored> {
    let path = format!("scripts/rooms/{id}.ws");
    let legacy = format!("scripts/rooms/{id}.cbor");
    let explicit = room["script"].as_str();
    let source = read_script(
        store,
        explicit.unwrap_or(&path),
        explicit.is_none().then_some(&legacy),
    )?;
    let setting = |op: &str, field: &str, legacy: &str| {
        if let Some(source) = &source {
            list(&source.unit["events"], "init")
                .iter()
                .flat_map(|row| {
                    if row["op"] == "init_properties" { list(row, "body") }
                    else { std::slice::from_ref(row) }
                })
                .rfind(|row| row["op"] == op)
                .and_then(|row| row[field].as_str())
                .map(str::to_owned)
        } else {
            room[legacy].as_str().map(str::to_owned)
        }
    };
    let background = setting("set_room_background", "color", "background");
    let background_image = setting("set_room_background_image", "image", "backgroundImage");
    let script = source.map(|source| game.compile(&source.debug_unit(), store, Scope::Room, &format!("room:{id}"))).transpose()?;
    let mut exits = room["exits"].as_object().cloned().unwrap_or_default();
    if let Some(script) = &script {
        for (edge, exit) in &script.initial.exits {
            if list(exit, "targets").is_empty() {
                exits.shift_remove(edge);
            } else {
                exits.insert(edge.clone(), exit.clone());
            }
        }
    }
    Ok(Authored { script, exits, background, background_image })
}

struct RoomBuilder {
    images: Images,
    tile_collider_abi: u32,
    tile_cells: BTreeMap<u32, Vec<Value>>,
    room: Value,
    view: Value,
    authoring: Value,
}

#[derive(Default)]
struct Geometry {
    tile_collider_abi: u32,
    entities: Vec<Value>,
    baked: Vec<Value>,
    solids: Vec<Value>,
    blockers: BTreeSet<u32>,
    tile_cells: BTreeMap<u32, Vec<Value>>,
    collision: Vec<bool>,
    players: BTreeMap<String, i64>,
}

#[derive(Clone, Copy)]
struct Dimensions {
    cols: u32,
    rows: u32,
    size: u32,
}

impl Dimensions {
    fn width(self) -> u32 {
        self.cols * self.size
    }
    fn height(self) -> u32 {
        self.rows * self.size
    }
    fn center(self, x: u32, y: u32) -> [f64; 2] {
        let size = f64::from(self.size);
        [(f64::from(x) + 0.5) * size, (f64::from(y) + 0.5) * size]
    }
}

impl RoomBuilder {
    #[allow(clippy::too_many_arguments)]
    fn build(
        id: &str,
        room: &Value,
        mut authored: Authored,
        size: u32,
        game: &GameDeclarations,
        assets: &mut Assets<'_>,
        mut images: Images,
        player_types: &BTreeSet<String>,
        carry_players: bool,
        tile_sensing: bool,
        script_border: bool,
        all_rooms: &Object,
        map: &seams::Map,
        encounters: &BTreeMap<String, Value>,
        default_background: &str,
        turns: u8,
    ) -> Result<Self> {
        let limit = i64::from(4096 / size);
        let dimensions = Dimensions {
            cols: assets::whole(&room["cols"], 1, limit, "room columns")? as u32,
            rows: assets::whole(&room["rows"], 1, limit, "room rows")? as u32,
            size,
        };
        let (cols, rows, width, height) = (
            dimensions.cols,
            dimensions.rows,
            dimensions.width(),
            dimensions.height(),
        );
        let settings = if authored.script.is_some() {
            &Value::Null
        } else {
            room
        };
        let init = authored.script.as_ref().map(|script| &script.initial);
        let kind = init
            .and_then(|init| init.definition.get("room_view"))
            .and_then(Value::as_str)
            .or_else(|| room["view"].as_str())
            .unwrap_or_else(|| {
                if room["gravity"].as_f64().unwrap_or(16.0).abs() < 0.01 {
                    "top_down"
                } else {
                    "platformer"
                }
            })
            .to_owned();
        if !matches!(kind.as_str(), "platformer" | "top_down") {
            return Err(format!("Unknown room view: {kind}").into());
        }
        let scale = if game.pixel_units { 24.0 } else { 1.0 };
        let top_down = kind == "top_down";
        let gravity = if top_down {
            0.0
        } else {
            optional_number(
                settings,
                "gravity",
                -100.0 * scale,
                100.0 * scale,
                16.0 * scale,
                "room gravity",
            )? / scale
        };
        let camera_zoom = optional_number(
            settings,
            "cameraZoom",
            0.25,
            4.0,
            1.0,
            "default camera zoom",
        )?;
        let inset = settings["cameraBottomInset"].as_i64().unwrap_or(0);
        if !(0..=1023).contains(&inset) {
            return Err("Invalid bottom camera inset".into());
        }
        let inset = (inset as u32).min(rows - 1);
        let camera_height = if inset == 0 {
            Value::Null
        } else {
            Value::from(height - inset * size)
        };
        let y_sort = settings["ySort"].as_bool().unwrap_or(top_down);
        let mut used = HashSet::new();
        if carry_players {
            for sprite in player_types {
                include_sprite(assets, &mut images, sprite, &mut used)?;
            }
        }
        let mut geometry = Geometry::default();
        if let Some(file) = settings["backgroundImage"]
            .as_str()
            .filter(|file| !file.is_empty())
        {
            let art = assets.art(file, false)?;
            images.insert(
                "room/background".into(),
                FrameArt {
                    width: art.width,
                    height: art.height,
                    pixels: art.frames[0].pixels.clone(),
                },
            );
            let parallax = optional_number(
                settings,
                "backgroundParallax",
                0.0,
                1.0,
                1.0,
                "background scroll",
            )?;
            geometry.baked.push(json!({"image":"room/background","layer":-10001,"x":0,"y":0,"width":width,"height":height,"parallax":parallax}));
        }
        if let Some(startup) = &game.startup {
            add_script_images(assets, &mut images, &startup.usage)?;
            for sprite in &startup.usage.dependencies {
                include_sprite(assets, &mut images, sprite, &mut used)?;
            }
        }
        let mut scope_border = script_border;
        let mut sensing = tile_sensing;
        if let Some(script) = &authored.script {
            add_script_images(assets, &mut images, &script.usage)?;
            for sprite in &script.usage.dependencies {
                include_sprite(assets, &mut images, sprite, &mut used)?;
            }
            scope_border |= script.usage.script_border;
            sensing |= script.usage.tile_sensing;
        }
        for (name, entity) in names(list(room, "entities"))
            .into_iter()
            .zip(list(room, "entities"))
        {
            let source = init
                .and_then(|init| init.instances.get(&name))
                .and_then(Value::as_object);
            let mut entry = source.map_or_else(
                || entity.clone(),
                |source| assets::placement(entity, source),
            );
            let sprite = entry["sprite"]
                .as_str()
                .ok_or("Choose an entity to place")?;
            include_sprite(assets, &mut images, sprite, &mut used)?;
            if !entry["encounter"].is_null() {
                if !entry["player"].is_null() {
                    return Err(format!("Do not randomize a player placement: {name}").into());
                }
                let choices = entry["encounter"]
                    .as_str()
                    .and_then(|table| encounters.get(table));
                let choices = if let Some(choices) = choices {
                    choices.clone()
                } else {
                    styles::encounter(
                        &entry["encounter"],
                        &assets.sprites,
                        &format!("{id}: {name}"),
                    )?
                };
                for target in choices
                    .as_array()
                    .unwrap()
                    .iter()
                    .filter_map(|entry| entry["sprite"].as_str())
                {
                    include_sprite(assets, &mut images, target, &mut used)?;
                }
                entry["encounter"] = choices;
            } else if let Some(entry) = entry.as_object_mut() {
                entry.shift_remove("encounter");
            }
            geometry.place_entity(id, &name, entry, dimensions, game, assets)?;
        }
        for (index, layer) in list(room, "layers").iter().enumerate() {
            let definition = layer["name"]
                .as_str()
                .and_then(|name| init?.layers.get(name))
                .and_then(Value::as_object);
            let layer = definition.map_or_else(
                || layer.clone(),
                |definition| assets::placement(layer, definition),
            );
            geometry.add_layer(
                id,
                index,
                &layer,
                dimensions,
                assets,
                game,
                &mut images,
                &mut used,
                sensing,
                turns,
            )?;
        }
        let exits = compile_exits(id, &authored.exits, all_rooms, &game.flags)?;
        let mut spans = BTreeMap::new();
        let mut runtime_exits = Object::new();
        let mut neighbors = Vec::new();
        for (edge, exit) in &exits {
            let mut entry = exit.clone();
            if let Some(target) = seams::neighbor(exit).filter(|target| *target != id) {
                let span = map.span(id, edge, target);
                spans.insert(edge.as_str(), span);
                let Some(span) = span else {
                    continue;
                };
                entry["seamSpan"] = json!([span.offset, span.start, span.end]);
                if !neighbors.contains(&target) {
                    neighbors.push(target);
                }
            } else {
                entry["crossThrough"] = true.into();
            }
            runtime_exits.insert(edge.clone(), entry);
        }
        geometry.borders(
            settings,
            dimensions,
            top_down,
            scope_border,
            &exits,
            &spans,
            game,
        )?;
        let generation = init.and_then(|init| init.generation.clone());
        let host = authored.script.take().and_then(|script| {
            if script.events.is_empty() {
                return None;
            }
            Some(script.events)
        });
        let host = if let Some(program) = host {
            let key = format!("@room/{id}");
            let physics = Physics::compile(&Value::Null, Mode::None, None, game, id)?;
            assets
                .sprites
                .insert(key.clone(), assets::helper_sprite(physics, program, 1.0));
            Some(key)
        } else {
            None
        };
        let effects = effects::legacy(&settings["shader"], &mut images)?;
        let view = json!({
            "title": room["title"].as_str().unwrap_or(id), "width":width,"height":height,"size":size,"baked":geometry.baked,
            "background":settings["background"].as_str().unwrap_or(default_background), "music":settings["music"], "ambience":settings["ambience"],
            "cameraHeight":camera_height,"ySort":y_sort,"seams":{},"neighbors":neighbors,"ripple":effects.ripple,"shader":effects.shader,"hd":effects.hd
        });
        let mut simulation = view.clone();
        let mut fields = json!({
            "scriptHost":host,"cols":cols,"rows":rows,"gravity":gravity,"view":kind,
            "entities":geometry.entities,"solids":geometry.solids,"blockers":geometry.blockers,
            "exits":runtime_exits,"cameraZoom":camera_zoom,
            "groupCameraOverride":settings["groupCamera"],
            "group_camera":settings["groupCamera"].as_bool().or(game.group_camera).unwrap_or(false)
        });
        simulation
            .as_object_mut()
            .unwrap()
            .extend(std::mem::take(fields.as_object_mut().unwrap()));
        layout_key(&mut simulation)?;
        let mut authoring = json!({"view":kind,"exits":exits,"collision":geometry.collision,"players":geometry.players,
            "background":authored.background,"backgroundImage":authored.background_image});
        if !id.starts_with('@') && !room["playtestSpawn"].is_null() {
            let point = room["playtestSpawn"].as_array().filter(|point| point.len() == 2)
                .ok_or("Choose a room tile for the playtest spawn")?;
            let x = assets::whole(&point[0], 0, i64::from(cols - 1), "playtest spawn column")?;
            let y = assets::whole(&point[1], 0, i64::from(rows - 1), "playtest spawn row")?;
            authoring["playtestSpawn"] = json!([x, y]);
        }
        if let Some(generation) = generation {
            authoring["generation"] = generation;
        }
        Ok(Self {
            images,
            tile_collider_abi: geometry.tile_collider_abi,
            tile_cells: geometry.tile_cells,
            room: simulation,
            view,
            authoring,
        })
    }
}

impl Geometry {
    fn place_entity(
        &mut self,
        room: &str,
        name: &str,
        mut entry: Value,
        dimensions: Dimensions,
        game: &GameDeclarations,
        assets: &Assets<'_>,
    ) -> Result<()> {
        if name.trim().is_empty()
            || name.encode_utf16().count() > 64
            || name.bytes().any(|byte| byte <= 31 || byte == 127)
        {
            return Err(format!("Invalid instance name in room \"{room}\"").into());
        }
        if self.entities.iter().any(|entity| entity["name"] == name) {
            return Err(format!("Duplicate instance name \"{name}\" in room \"{room}\"").into());
        }
        let sprite = entry["sprite"]
            .as_str()
            .ok_or("Choose an entity to place")?;
        let definition = &assets.sprites[sprite];
        let entity = &assets.entity_settings[sprite];
        if !entry["layer"].is_null() {
            assets::whole(&entry["layer"], -10000, 10000, "instance visual layer")?;
        }
        if !entry["flipX"].is_null() && !entry["flipX"].is_boolean() {
            return Err(format!("Invalid facing for instance \"{name}\"").into());
        }
        assets::bounded(&entry["x"], 0.0, f64::from(dimensions.width()), "entity x")?;
        assets::bounded(&entry["y"], 0.0, f64::from(dimensions.height()), "entity y")?;
        if !entry["player"].is_null() {
            let player = assets::whole(&entry["player"], 0, 3, "player slot")?;
            if self.players.values().any(|&existing| existing == player) {
                return Err(format!("Duplicate player slot in {room}").into());
            }
            self.players.insert(name.to_owned(), player);
        } else if entry["spawnWhenConnected"] == true {
            return Err(format!(
                "Assign a player slot to {name} before using spawn_when_connected"
            )
            .into());
        }
        let animation = entry["animation"]
            .as_str()
            .filter(|animation| definition.clips.contains_key(*animation))
            .map(str::to_owned);
        let physics = if entry["physics"].is_null() {
            Value::Null
        } else {
            serde_json::to_value(Physics::compile(
                &entry["physics"],
                definition.physics.mode,
                Some(&definition.physics),
                game,
                &format!("{room}: {name}"),
            )?)?
        };
        let remembers = entry["rememberState"]
            .as_bool()
            .unwrap_or(entry["persistRemoval"] == true || entity["rememberState"] == true);
        let removal = entry["persistRemoval"] == true && entry["rememberState"].is_null();
        let gates = conditions([entity, &entry], &game.flags)?;
        let standard_respawn = entry["respawn"]["mode"] == "default";
        let respawn = assets::respawn(
            if entry["respawn"].is_null() {
                &entity["respawn"]
            } else {
                &entry["respawn"]
            },
            &game.flags,
        )?;
        let components = assets::components(&entry["components"])?;
        entry["components"] = serde_json::to_value(components)?;
        entry["name"] = name.into();
        entry["animation"] = serde_json::to_value(animation)?;
        entry["physics"] = physics;
        entry["standardRespawn"] = standard_respawn.into();
        entry["respawn"] = respawn;
        entry["conditions"] = gates;
        entry["persistence"] = if remembers {
            format!("sprite/{name}").into()
        } else {
            Value::Null
        };
        if remembers && !removal {
            entry["rememberRemoval"] = false.into();
        }
        self.entities.push(entry);
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn add_layer(
        &mut self,
        room: &str,
        index: usize,
        layer: &Value,
        dimensions: Dimensions,
        assets: &mut Assets<'_>,
        game: &GameDeclarations,
        images: &mut Images,
        used: &mut HashSet<String>,
        sense: bool,
        turns: u8,
    ) -> Result<()> {
        let order = layer["order"].as_i64().unwrap_or(index as i64);
        if !(-10000..=10000).contains(&order) {
            return Err("Invalid visual layer".into());
        }
        let collidable = layer["collidable"].as_bool().unwrap_or(false);
        self.collision.push(collidable);
        let mut cells = HashSet::new();
        let mut zone = BTreeMap::new();
        let mut chunks = IndexMap::new();
        let size = dimensions.size;
        let chunk_size = 256 / size;
        for cell in list(layer, "cells") {
            let x = assets::whole(&cell[0], 0, i64::from(dimensions.cols - 1), "tile x")? as u32;
            let y = assets::whole(&cell[1], 0, i64::from(dimensions.rows - 1), "tile y")? as u32;
            let position = y * dimensions.cols + x;
            if !cells.insert(position) {
                return Err(format!("Duplicate tile in room {room} at {x}, {y}").into());
            }
            let id = cell[2].as_str().ok_or("Choose an available tile")?;
            let tile = assets
                .tiles
                .get(id)
                .ok_or_else(|| format!("Unknown tile: {id}"))?;
            let sample_x = cell[4].as_u64().unwrap_or(u64::from(x)) as usize;
            let sample_y = cell[5].as_u64().unwrap_or(u64::from(y)) as usize;
            let variant = cell[3].as_u64().map_or(
                (sample_x * 37 + sample_y * 17) % tile.authored_variants,
                |variant| variant as usize,
            );
            let variant = if assets.warnings.is_some() && variant >= tile.variants.len() { 0 } else { variant };
            let clip = tile
                .variants
                .get(variant)
                .ok_or_else(|| format!("Unknown variant for {id}"))?;
            let body = tile.variant_physics.as_ref().unwrap_or(&tile.physics);
            let mut physics = body.clone();
            if !collidable {
                physics.mode = Mode::None;
            }
            let gates = conditions([layer, &tile.settings], &game.flags)?;
            let gated = !gates.as_array().unwrap().is_empty();
            let host = tile.hosts.get(variant).cloned();
            let clip = clip
                .iter()
                .map(|frame| styles::rotated_frame(&mut assets.frames, frame, turns))
                .collect::<Result<Vec<_>>>()?;
            let shaped = clip.iter().any(|frame| !frame.collider.is_empty());
            if host.is_none() && clip.iter().all(|frame| matches!(frame.collider.as_slice(), [crate::collider::Collider::Empty])) {
                physics.mode = Mode::None;
            }
            let baked = host.is_none()
                && !gated
                && matches!(physics.mode, Mode::None | Mode::Static)
                && clip.len() == 1;
            let mark = if sense {
                json!({"tile":id,"mode":physics.mode})
            } else {
                Value::Null
            };
            let shaped_solid = baked && physics.mode == Mode::Static && shaped;
            if host.is_none() && (!baked || shaped_solid) {
                for shape in clip.iter().flat_map(|frame| &frame.collider) {
                    self.tile_collider_abi = self.tile_collider_abi.max(shape.tile_abi());
                }
            }
            if sense && baked && !shaped_solid {
                self.tile_cells
                    .entry(position)
                    .or_default()
                    .push(mark.clone());
            }
            let persistence = if tile.settings["persistRemoval"] == true {
                Value::from(format!("tile/{index}/{x}/{y}"))
            } else {
                Value::Null
            };
            let [center_x, center_y] = dimensions.center(x, y);
            if let Some(host) = host.as_ref() {
                let host = if turns == 0 {
                    host.clone()
                } else {
                    let rotated = format!("{host}/rotate{turns}");
                    if !assets.sprites.contains_key(&rotated) {
                        let mut sprite = assets.sprites[host].clone();
                        for clip in sprite.clips.values_mut() {
                            for frame in &mut clip.frames {
                                *frame = styles::rotated_frame(&mut assets.frames, frame, turns)?;
                            }
                        }
                        assets.sprites.insert(rotated.clone(), sprite);
                    }
                    rotated
                };
                include_sprite(assets, images, &host, used)?;
                let mut placed = physics.clone();
                if placed.mode == Mode::None && !tile.inert {
                    placed.mode = Mode::Sensor;
                }
                self.entities.push(
                    json!({"x":center_x,"y":center_y,"sprite":host,"tileMark":mark,
                    "persistence":persistence,"conditions":gates,"layer":order,"physics":placed}),
                );
            } else if baked {
                let col = x / chunk_size * chunk_size;
                let row = y / chunk_size * chunk_size;
                let chunk = chunks.entry((col, row)).or_insert_with(|| {
                    Chunk::new(
                        col * size,
                        row * size,
                        chunk_size.min(dimensions.cols - col) * size,
                        chunk_size.min(dimensions.rows - row) * size,
                    )
                });
                chunk.blit(&assets.frames[&clip[0].image], x * size, y * size);
            } else {
                for frame in &clip {
                    include_frame(assets, images, frame)?;
                }
                let mut placed = physics.clone();
                if !gated && placed.mode == Mode::Static && !shaped {
                    placed.mode = Mode::None;
                }
                let blocker = (gated && physics.mode == Mode::Static).then_some(position);
                self.entities.push(json!({"x":center_x,"y":center_y,"tile":id,"clip":clip,"tileMark":mark,
                    "persistence":persistence,"conditions":gates,"blocker":blocker,"physics":placed,"layer":order}));
            }
            if !gated && physics.mode == Mode::Static && host.is_none() {
                self.blockers.insert(position);
                if !shaped {
                    zone.insert(position, (id, physics));
                } else if baked {
                    self.solids.push(json!({"x":center_x,"y":center_y,"width":size,"height":size,
                        "physics":physics,"collider":clip[0].collider,"tileMark":mark}));
                }
            }
        }
        for ((col, row), chunk) in chunks {
            let id = format!("layer/{index}/{col}/{row}");
            self.baked
                .push(json!({"image":id,"layer":order,"x":chunk.x,"y":chunk.y}));
            images.insert(id, chunk.image());
        }
        for y in 0..dimensions.rows {
            let mut x = 0;
            while x < dimensions.cols {
                let Some((tile, physics)) = zone.get(&(y * dimensions.cols + x)) else {
                    x += 1;
                    continue;
                };
                let mut end = x + 1;
                while end < dimensions.cols
                    && zone
                        .get(&(y * dimensions.cols + end))
                        .is_some_and(|(source, body)| tile == source && physics == body)
                {
                    end += 1;
                }
                self.solids.push(json!({"x":f64::from((x+end)*size)/2.0,"y":dimensions.center(x,y)[1],"width":(end-x)*size,"height":size,"physics":physics}));
                x = end;
            }
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn borders(
        &mut self,
        settings: &Value,
        size: Dimensions,
        top_down: bool,
        scripted: bool,
        exits: &Object,
        seams: &BTreeMap<&str, Option<seams::Span>>,
        game: &GameDeclarations,
    ) -> Result<()> {
        let border = settings["border"].as_str().unwrap_or_else(|| {
            settings["closedEdges"].as_bool().map_or(
                if top_down { "closed" } else { "sides" },
                |closed| {
                    if closed { "closed" } else { "open" }
                },
            )
        });
        if !matches!(border, "closed" | "sides" | "open") {
            return Err("Invalid room border".into());
        }
        let width = f64::from(size.width());
        let height = f64::from(size.height());
        let size = f64::from(size.size);
        let physics = Physics::compile(&Value::Null, Mode::Static, None, game, "room border")?;
        for edge in DIRECTIONS {
            let side = matches!(edge, "left" | "right");
            let initial = border == "closed" || (border == "sides" && side);
            let length = if side { height } else { width };
            let extra = if side { size * 8.0 } else { 0.0 };
            let wall = |from: f64, to: f64| {
                let center = (from + to) / 2.0;
                let extent = to - from;
                if side {
                    json!({"x":if edge=="left"{-size/2.0}else{width+size/2.0},"y":center,"width":size,"height":extent,"physics":physics})
                } else {
                    json!({"x":center,"y":if edge=="up"{-size/2.0}else{height+size/2.0},"width":extent,"height":size,"physics":physics})
                }
            };
            let span = if let Some(span) = seams.get(edge) {
                span.map(|span| (span.start as f64, span.end as f64))
            } else {
                exits.contains_key(edge).then_some((0.0, length))
            };
            if initial || scripted {
                let mut append = |from, to| {
                    let mut solid = wall(from, to);
                    if scripted {
                        solid["border"] = if side { 1.into() } else { 2.into() };
                        solid["disabled"] = (!initial).into();
                    }
                    self.solids.push(solid);
                };
                if let Some((from, to)) = span {
                    if from > 0.0 {
                        append(-extra, from);
                    }
                    if to < length {
                        append(to, length + extra);
                    }
                } else {
                    append(-extra, length + extra);
                }
            }
            if let Some((from, to)) = span
                && let Some(flag) = exits.get(edge).and_then(|exit| exit["flag"].as_str())
            {
                let mut solid = wall(from, to);
                solid["seamGate"] = json!([flag, exits[edge]["when"]]);
                self.solids.push(solid);
            }
        }
        Ok(())
    }
}

struct Chunk {
    x: u32,
    y: u32,
    width: u32,
    height: u32,
    bytes: Vec<u8>,
}

impl Chunk {
    fn new(x: u32, y: u32, width: u32, height: u32) -> Self {
        Self {
            x,
            y,
            width,
            height,
            bytes: vec![0; (width * height * 4) as usize],
        }
    }
    fn blit(&mut self, image: &FrameArt, x: u32, y: u32) {
        let stride = (image.width * 4) as usize;
        for (row, pixels) in image.pixels.rgba().chunks_exact(stride).enumerate() {
            let index = ((y - self.y + row as u32) * self.width + x - self.x) as usize * 4;
            self.bytes[index..index + stride].copy_from_slice(pixels);
        }
    }
    fn image(self) -> FrameArt {
        FrameArt {
            width: self.width,
            height: self.height,
            pixels: Pixels::owned(self.bytes),
        }
    }
}

fn list<'a>(value: &'a Value, name: &str) -> &'a [Value] {
    value[name].as_array().map_or(&[], Vec::as_slice)
}

fn names(entities: &[Value]) -> Vec<String> {
    let mut used: HashSet<_> = entities
        .iter()
        .filter_map(|entity| entity["name"].as_str())
        .filter(|name| !name.is_empty())
        .map(str::to_owned)
        .collect();
    entities
        .iter()
        .map(|entity| {
            if let Some(name) = entity["name"].as_str().filter(|name| !name.is_empty()) {
                return name.to_owned();
            }
            let base = entity["sprite"].as_str().unwrap_or("Instance");
            let truncated = |length| base.chars().take(length).collect::<String>();
            let mut name = truncated(64);
            let mut index = 2;
            while used.contains(&name) {
                let suffix = format!(" {index}");
                name = truncated(64 - suffix.len()) + &suffix;
                index += 1;
            }
            used.insert(name.clone());
            name
        })
        .collect()
}

fn conditions<const N: usize>(records: [&Value; N], flags: &Object) -> Result<Value> {
    let mut values = Vec::new();
    for value in records {
        if let Some(flag) = value["flag"].as_str().filter(|flag| !flag.is_empty()) {
            if !flags.contains_key(flag) {
                return Err(format!("Unknown condition flag: {flag}").into());
            }
            values.push(json!([flag, value["when"].as_bool().unwrap_or(true)]));
        }
    }
    Ok(Value::Array(values))
}

fn include_frame(assets: &Assets<'_>, images: &mut Images, frame: &Frame) -> Result<()> {
    if !images.contains_key(&frame.image) {
        let art = assets
            .frames
            .get(&frame.image)
            .ok_or_else(|| format!("Missing image {}", frame.image))?;
        images.insert(frame.image.clone(), art.clone());
    }
    Ok(())
}

fn include_sprite(
    assets: &Assets<'_>,
    images: &mut Images,
    id: &str,
    used: &mut HashSet<String>,
) -> Result<()> {
    if !used.insert(id.into()) {
        return Ok(());
    }
    let sprite = assets
        .sprites
        .get(id)
        .ok_or_else(|| format!("Unknown sprite: {id}"))?;
    for frame in sprite.clips.values().flat_map(|clip| &clip.frames) {
        include_frame(assets, images, frame)?;
    }
    for target in sprite
        .usage
        .dependencies
        .iter()
        .map(String::as_str)
        .chain(sprite.projectile.as_deref())
    {
        include_sprite(assets, images, target, used)?;
    }
    Ok(())
}

fn add_script_images(assets: &mut Assets<'_>, images: &mut Images, usage: &Usage) -> Result<()> {
    for kind in &usage.shader_presets {
        effects::preset(kind, images)?;
    }
    for id in &usage.background_sprites {
        include_sprite(assets, images, id, &mut HashSet::new())?;
    }
    for file in &usage.background_images {
        let art = assets.art(file, false)?;
        // The runtime uses the asset path to address scripted backgrounds.
        images.insert(
            format!("room/background/{file}"),
            FrameArt {
                width: art.width,
                height: art.height,
                pixels: art.frames[0].pixels.clone(),
            },
        );
    }
    Ok(())
}

fn layout_key(room: &mut Value) -> Result<()> {
    let layout = json!({"size":room["size"],"gravity":room["gravity"],"cols":room["cols"],"rows":room["rows"],
        "solids":room["solids"],"entities":room["entities"],"scriptHost":room["scriptHost"]});
    let key = Sha256::digest(serde_json::to_vec(&layout)?);
    room["layoutKey"] = format!("{key:x}").into();
    Ok(())
}

fn compile_exits(id: &str, source: &Object, rooms: &Object, flags: &Object) -> Result<Object> {
    let mut exits = Map::new();
    for (edge, value) in source {
        if !DIRECTIONS.contains(&edge.as_str())
            || !matches!(value["mode"].as_str(), Some("fixed" | "save" | "crossing"))
            || list(value, "targets").is_empty()
            || list(value, "targets").iter().any(|target| {
                !target
                    .as_str()
                    .is_some_and(|target| rooms.contains_key(target))
            })
        {
            return Err(format!("Invalid exit in {id}").into());
        }
        let flag = value["flag"].as_str().filter(|flag| !flag.is_empty());
        if flag.is_some_and(|flag| !flags.contains_key(flag)) {
            return Err(format!("Unknown exit flag in {id}").into());
        }
        exits.insert(edge.clone(),json!({"targets":value["targets"],"mode":value["mode"],"flag":flag,"when":value["when"].as_bool().unwrap_or(true),"adjacent":value["adjacent"].as_bool().unwrap_or(false)}));
    }
    Ok(exits)
}

fn optional_number(
    value: &Value,
    key: &str,
    min: f64,
    max: f64,
    fallback: f64,
    label: &str,
) -> Result<f64> {
    if value[key].is_null() {
        Ok(fallback)
    } else {
        assets::bounded(&value[key], min, max, label)
    }
}
