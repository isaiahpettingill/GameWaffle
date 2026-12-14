//! Resolve the static parts of Init properties before emitting event bytecode.

use serde_json::{Map, Value, json};
use std::borrow::Cow;

type Object = Map<String, Value>;
type Result<T> = std::result::Result<T, String>;
const EDGES: &[&str] = &["left", "right", "up", "down"];
const PHYSICS: &[&str] = &[
    "density",
    "mass",
    "friction",
    "elasticity",
    "gravity",
    "health",
    "buoyancy",
    "drag",
    "damage",
    "category",
    "mask",
    "group",
    "fixed",
    "mode",
];
const ENTITY: &[&str] = &[
    "spawn_flag",
    "spawn_when",
    "respawn_mode",
    "respawn_ticks",
    "respawn_flag",
    "respawn_when",
    "scale",
    "width",
    "height",
    "gravity_mode",
    "collider",
    "always_active",
    "remember_state",
];
const TILE: &[&str] = &["spawn_flag", "spawn_when", "remember_removal"];
const GAME: &[&str] = &["default_font", "startup_menu"];
const ROOM: &[&str] = &["room_view"];
const INSTANCE: &[&str] = &[
    "spawn_flag",
    "spawn_when",
    "respawn_mode",
    "respawn_ticks",
    "respawn_flag",
    "respawn_when",
    "remember_state",
    "layer",
    "health",
    "animation",
    "flip_x",
    "standard_movement",
    "player",
    "spawn_when_connected",
];
const LAYER: &[&str] = &["spawn_flag", "spawn_when", "collidable"];
const GAME_COMMANDS: &[&str] = &[
    "set_text_color",
    "set_display_resolution",
    "set_adaptive_display",
    "set_default_camera",
    "set_minimap",
    "set_first_controller",
    "set_split_screen",
    "apply_shaders",
    "draw_hud_sprite",
    "set_air_drag",
];
const ROOM_COMMANDS: &[&str] = &[
    "set_text_color",
    "camera_follow_entity",
    "camera_zoom",
    "reset_room_camera",
    "set_room_gravity",
    "set_air_drag",
    "set_room_background",
    "set_room_depth_sort",
    "set_room_music",
    "set_room_ambience",
    "set_room_shader",
    "reset_room_shader",
    "set_room_background_image",
    "set_camera_bottom_inset",
    "set_room_border",
    "set_room_exit",
    "set_background_gradient",
    "set_gradient_axis",
    "set_gradient_stop",
    "set_gradient_focus",
    "set_gradient_palette_color",
    "clear_gradient_slot",
    "set_room_wind",
    "set_room_weather",
    "set_background_image_transform",
    "draw_background_sprite",
    "apply_shaders",
    "apply_background_shaders",
    "camera",
    "follow_player",
    "group_camera",
    "release_camera",
    "draw_hud_sprite",
];
const ENTITY_COMMANDS: &[&str] = &[
    "set_text_color",
    "animate",
    "set_emitter",
    "set_sprite_shadow",
    "set_health_bar",
    "flip_sprite_x",
    "flip_sprite_y",
    "set_sprite_rotation",
    "set_entity_visible",
    "set_entity_team",
    "set_entity_layer",
    "set_entity_persistence",
    "set_entity_always_active",
    "set_entity_max_health",
    "set_entity_integer",
    "set_entity_real",
    "set_entity_boolean",
    "set_entity_string",
    "add_component",
    "remove_component",
    "set_respawn",
    "respawn_when",
];
const TILE_COMMANDS: &[&str] = &["set_text_color", "set_tile_playback", "set_tile_frame"];

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    Game,
    Room,
    Entity,
    Tile,
}

impl Scope {
    fn definition(self) -> &'static [&'static str] {
        match self {
            Self::Game => GAME,
            Self::Room => ROOM,
            Self::Entity => ENTITY,
            Self::Tile => TILE,
        }
    }

    fn commands(self) -> &'static [&'static str] {
        match self {
            Self::Game => GAME_COMMANDS,
            Self::Room => ROOM_COMMANDS,
            Self::Entity => ENTITY_COMMANDS,
            Self::Tile => TILE_COMMANDS,
        }
    }
}

#[derive(Clone, Default)]
pub struct Initial {
    pub physics: Object,
    pub definition: Object,
    pub instances: Object,
    pub layers: Object,
    pub exits: Object,
    pub generation: Option<Value>,
}

const SCOPES: [Scope; 4] = [Scope::Game, Scope::Room, Scope::Entity, Scope::Tile];

pub fn extract(events: &Object, scope: Option<Scope>) -> Result<(Cow<'_, Object>, Initial)> {
    let is_group = |event: &str| {
        events
            .get(event)
            .is_some_and(|event| event[0]["op"] == "init_properties")
    };
    if !is_group("init") && !is_group("game_startup") {
        return Ok((Cow::Borrowed(events), Initial::default()));
    }
    let mut initial = Initial::default();
    let mut output = events.clone();
    for event in ["init", "game_startup"] {
        if !is_group(event) {
            continue;
        }
        if event == "game_startup" && scope.is_some_and(|scope| scope != Scope::Game) {
            return Err("Game startup properties belong in the Game script".into());
        }
        let rows = events[event]
            .as_array()
            .expect("an event with a first block");
        let options = rows[0]["body"]
            .as_array()
            .ok_or("Expected a list of initial properties")?;
        let mut executable = Vec::new();
        for row in options {
            let op = row["op"].as_str().unwrap_or_default();
            match op {
                "init_property" => initial.property(row, scope)?,
                "instance_property" | "layer_property" => {
                    initial.placement(row, scope, op == "instance_property")?
                }
                "room_exit" | "alternate_exit" => {
                    initial.exit(row, scope, op == "alternate_exit")?
                }
                "dungeon_grid" | "dungeon_template" | "scroll_course" | "scroll_section" => {
                    initial.generate(row, scope, op)?
                }
                _ => {
                    let allowed = if let Some(scope) = scope {
                        scope.commands().contains(&op)
                    } else {
                        SCOPES.iter().any(|scope| scope.commands().contains(&op))
                    };
                    if !allowed {
                        return Err(format!("Use {op} outside Init properties"));
                    }
                    if ENTITY_COMMANDS.contains(&op)
                        && row.get("entity").is_some()
                        && row["entity"]["actor"] != "id"
                    {
                        return Err("Use This entity in Init properties".into());
                    }
                    executable.push(row.clone());
                }
            }
        }
        executable.extend_from_slice(&rows[1..]);
        output.insert(event.into(), Value::Array(executable));
    }
    Ok((Cow::Owned(output), initial))
}

impl Initial {
    fn property(&mut self, row: &Value, scope: Option<Scope>) -> Result<()> {
        let name = row["name"].as_str().ok_or("Choose an initial property")?;
        let definition = SCOPES
            .iter()
            .any(|scope| scope.definition().contains(&name));
        if definition {
            if scope.is_some_and(|scope| !scope.definition().contains(&name)) {
                return Err(format!("Unknown initial property {name}"));
            }
            if self.definition.contains_key(name) {
                return Err(format!("Set {name} only once"));
            }
            self.definition
                .insert(name.into(), literal(name, &row["value"])?);
        } else {
            if scope.is_some_and(|scope| !matches!(scope, Scope::Entity | Scope::Tile)) {
                return Err("Physics properties belong to an entity type or tile variant".into());
            }
            if !PHYSICS.contains(&name) {
                return Err(format!("Unknown initial physics property {name}"));
            }
            if self.physics.contains_key(name) {
                return Err(format!("Set {name} only once"));
            }
            let value = &row["value"];
            let value = match name {
                "fixed" if !value.is_boolean() => {
                    return Err("Fixed rotation requires true or false".into());
                }
                "fixed" => value.clone(),
                "mode" => choice(
                    name,
                    value,
                    &[
                        "none",
                        "static",
                        "dynamic",
                        "kinematic",
                        "sensor",
                        "ladder",
                        "one_way",
                        "breakable",
                        "fluid",
                    ],
                )?,
                "mass" if value.is_null() => Value::Null,
                _ => number(name, value)?,
            };
            self.physics.insert(name.into(), value);
        }
        Ok(())
    }

    fn placement(&mut self, row: &Value, scope: Option<Scope>, instance: bool) -> Result<()> {
        if scope.is_some_and(|scope| scope != Scope::Room) {
            return Err("Set placed entity and layer properties in the Room script".into());
        }
        let (name_key, group, allowed) = if instance {
            ("instance", &mut self.instances, INSTANCE)
        } else {
            ("layer", &mut self.layers, LAYER)
        };
        let name = row[name_key]
            .as_str()
            .filter(|name| !name.trim().is_empty() && name.encode_utf16().count() <= 96)
            .ok_or("Choose a name from the room")?;
        let property = row["name"]
            .as_str()
            .filter(|name| allowed.contains(name))
            .ok_or("Unknown initial property")?;
        let entry = group
            .entry(name)
            .or_insert_with(|| Value::Object(Map::new()))
            .as_object_mut()
            .unwrap();
        if entry.contains_key(property) {
            return Err(format!("Set {property} only once for {name}"));
        }
        let value = literal(property, &row["value"])?;
        if property == "player"
            && !value
                .as_i64()
                .is_some_and(|player| (0..=4).contains(&player))
        {
            return Err("Choose player 1 to 4 or 0 for none".into());
        }
        entry.insert(property.into(), value);
        Ok(())
    }

    fn exit(&mut self, row: &Value, scope: Option<Scope>, alternate: bool) -> Result<()> {
        if scope.is_some_and(|scope| scope != Scope::Room) {
            return Err("Define room exits in the Room script".into());
        }
        let edge = row["edge"]
            .as_str()
            .filter(|edge| EDGES.contains(edge))
            .ok_or("Choose an edge and a destination room")?;
        let target = row["room"]
            .as_str()
            .filter(|target| target.is_empty() || room_id(target))
            .ok_or("Choose an edge and a destination room")?;
        if alternate {
            let Some(exit) = self
                .exits
                .get_mut(edge)
                .filter(|exit| exit["mode"] != "fixed")
            else {
                return Err("Define a random exit before adding alternates".into());
            };
            let targets = exit["targets"]
                .as_array_mut()
                .expect("exit targets created as a list");
            if targets.is_empty() || target.is_empty() {
                return Err("Define a random exit before adding alternates".into());
            }
            if !targets.iter().any(|value| value == target) {
                targets.push(target.into());
            }
        } else {
            if self.exits.contains_key(edge) {
                return Err(format!("Set the {edge} exit only once"));
            }
            let mode = field(row, "routing", "fixed".into());
            let flag = field(row, "flag", "".into());
            let when = field(row, "when", true.into());
            let adjacent = field(row, "seamless", false.into());
            if !matches!(mode.as_str(), Some("fixed" | "save" | "crossing"))
                || !flag.is_string()
                || !when.is_boolean()
                || !adjacent.is_boolean()
            {
                return Err("Use literal exit routing, flag and seamless settings".into());
            }
            if adjacent == true && (mode != "fixed" || target.is_empty()) {
                return Err("Seamless exits need a fixed destination".into());
            }
            let targets = if target.is_empty() {
                json!([])
            } else {
                json!([target])
            };
            self.exits.insert(
                edge.into(),
                json!({"mode":mode,"targets":targets,"flag":flag,"when":when,"adjacent":adjacent}),
            );
        }
        Ok(())
    }

    fn generate(&mut self, row: &Value, scope: Option<Scope>, op: &str) -> Result<()> {
        if scope.is_some_and(|scope| scope != Scope::Room) {
            return Err("Declare generation in the Room script".into());
        }
        if matches!(op, "dungeon_grid" | "scroll_course") {
            if self.generation.is_some() {
                return Err("Declare one room generation style".into());
            }
            self.generation = Some(if op == "dungeon_grid" {
                let columns = range(row, "columns", 3, 1, 12, "column count")?;
                let rows = range(row, "rows", 3, 1, 12, "row count")?;
                let branches = field(row, "branches", true.into());
                if !branches.is_boolean() {
                    return Err("Use true or false for varied connections".into());
                }
                json!({"kind":"roguelike","columns":columns,"rows":rows,"branches":branches,"templates":[]})
            } else {
                let direction = field(row, "direction", "right".into());
                if !direction.as_str().is_some_and(|edge| EDGES.contains(&edge)) {
                    return Err("Choose a scroll direction".into());
                }
                let speed = range(row, "speed", 36, 1, 600, "scroll speed")?;
                json!({"kind":"scroll","direction":direction,"speed":speed,"templates":[]})
            });
            return Ok(());
        }
        let kind = if op == "dungeon_template" {
            "roguelike"
        } else {
            "scroll"
        };
        let generation = self.generation.as_mut().filter(|value| value["kind"] == kind)
            .ok_or("Declare the corresponding room generation style before adding templates or sections")?;
        let room = row["room"]
            .as_str()
            .filter(|name| room_id(name))
            .ok_or("Choose a room template")?;
        let entry = if kind == "roguelike" {
            let weight = range(row, "weight", 1, 1, 100, "room weight")?;
            let mask = range(row, "rotations", 1, 1, 15, "rotation mask")?;
            let rotations: Vec<_> = [0, 90, 180, 270]
                .into_iter()
                .enumerate()
                .filter_map(|(index, rotation)| (mask & (1 << index) != 0).then_some(rotation))
                .collect();
            json!({"room":room,"weight":weight,"rotations":rotations})
        } else {
            json!({"room":room})
        };
        generation["templates"].as_array_mut().unwrap().push(entry);
        Ok(())
    }
}

fn field(row: &Value, name: &str, default: Value) -> Value {
    row.get(name)
        .filter(|value| !value.is_null())
        .cloned()
        .unwrap_or(default)
}

fn range(row: &Value, key: &str, default: i64, min: i64, max: i64, label: &str) -> Result<i64> {
    field(row, key, default.into())
        .as_i64()
        .filter(|value| (min..=max).contains(value))
        .ok_or_else(|| format!("Use a literal {label} from {min} to {max}"))
}

fn room_id(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
}

fn number(name: &str, value: &Value) -> Result<Value> {
    let number = if value.as_object().is_some_and(|map| map.len() == 1) {
        &value["real"]
    } else {
        value
    };
    if !number.is_number() {
        return Err(format!("{name} requires a literal number"));
    }
    Ok(number.clone())
}

fn choice(name: &str, value: &Value, options: &[&str]) -> Result<Value> {
    if value.as_str().is_some_and(|value| options.contains(&value)) {
        Ok(value.clone())
    } else {
        Err(format!("{name} requires {}", options.join(", ")))
    }
}

fn literal(name: &str, value: &Value) -> Result<Value> {
    match name {
        "room_view" => choice(name, value, &["platformer", "top_down"]),
        "respawn_mode" => choice(name, value, &["default", "never", "on_entry", "delay"]),
        "gravity_mode" => choice(name, value, &["room", "script"]),
        "collider" => choice(name, value, &["silhouette", "box"]),
        "width" | "height" | "health" | "scale" => {
            let value = number(name, value)?;
            if name == "scale" && value.as_f64().unwrap_or_default() <= 0.0 {
                return Err("Sprite scale must be greater than 0".into());
            }
            Ok(value)
        }
        "player" | "layer" | "respawn_ticks" => {
            if !value
                .as_i64()
                .is_some_and(|value| value.unsigned_abs() <= 9_007_199_254_740_991)
            {
                return Err(format!("{name} requires a literal integer"));
            }
            Ok(value.clone())
        }
        "spawn_when"
        | "respawn_when"
        | "always_active"
        | "remember_state"
        | "remember_removal"
        | "flip_x"
        | "standard_movement"
        | "spawn_when_connected"
        | "collidable" => {
            if !value.is_boolean() {
                return Err(format!("{name} requires a literal boolean"));
            }
            Ok(value.clone())
        }
        _ => {
            if !value
                .as_str()
                .is_some_and(|value| value.encode_utf16().count() <= 96)
            {
                return Err(format!("{name} requires a literal string"));
            }
            Ok(value.clone())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{bytecode::compile_with_scope, script::parse_script};

    #[test]
    fn separates_static_room_properties_from_bytecode() {
        let script = parse_script("on init\n init_properties\n property room_view = \"top_down\"\n camera_zoom(2)\n end\nend").unwrap();
        let compiled = compile_with_scope(&script, &Map::new(), true, Some(Scope::Room)).unwrap();
        assert_eq!(compiled.initial.definition["room_view"], "top_down");
        assert_eq!(compiled.events["init"].code, [10, 0, 0, 0, 75, 0, 0]);
        assert!(compile_with_scope(&script, &Map::new(), true, Some(Scope::Entity)).is_err());
    }
}
