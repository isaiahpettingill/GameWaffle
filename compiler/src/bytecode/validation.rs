use super::{Object, Result, ScriptRegistry, Type, text};
use crate::{expression::script_name_error, initial::Scope, script::valid_event};
use serde_json::Value;
use std::collections::BTreeSet;

#[derive(Default)]
pub struct References {
    pub rooms: BTreeSet<String>,
    pub sprites: BTreeSet<String>,
    pub tiles: BTreeSet<String>,
    pub fonts: BTreeSet<String>,
    pub sounds: BTreeSet<String>,
    pub items: BTreeSet<String>,
    pub events: BTreeSet<String>,
    pub controls: BTreeSet<String>,
    pub menus: BTreeSet<String>,
    pub flags: BTreeSet<String>,
    pub resources: BTreeSet<String>,
}

pub fn routine(name: &str, routine: &Value) -> Result<Vec<Value>> {
    let invalid =
        || format!("Routine {name:?}: give each parameter a unique name and an optional type");
    if script_name_error(name).is_some() || name == "item_key" {
        return Err(format!("Invalid routine name: {name}"));
    }
    let parameters = routine["params"].as_array().ok_or_else(invalid)?;
    let types = routine["paramTypes"].as_array();
    if parameters.len() > 8 || types.is_some_and(|types| types.len() != parameters.len()) {
        return Err(invalid());
    }
    let mut used = std::collections::HashSet::new();
    parameters
        .iter()
        .enumerate()
        .map(|(index, name)| {
            name.as_str()
                .filter(|name| script_name_error(name).is_none() && used.insert(*name))
                .ok_or_else(invalid)?;
            let type_name = types
                .and_then(|types| types[index].as_str())
                .unwrap_or("integer");
            Ok(Type::parse(type_name)?.default_value())
        })
        .collect()
}

pub fn definition(script: &Value, modules: &Object, registry: ScriptRegistry<'_>) -> Result<()> {
    if let Some(constants) = script["constants"].as_object() {
        if constants.len() > 128 {
            return Err("Use up to 128 constants per script".into());
        }
        for (name, value) in constants {
            if script_name_error(name).is_some()
                || crate::collections::literal_type(value).is_none()
            {
                return Err(format!(
                    "Constant {name:?} requires a valid name and a literal value"
                ));
            }
        }
    }
    if let Some(scope) = registry.scope
        && scope != Scope::Game
        && (!script["collections"].is_null()
            || script["declarations"].as_object().is_some_and(|groups| {
                groups
                    .values()
                    .any(|group| group.as_object().is_some_and(|entries| !entries.is_empty()))
            }))
    {
        return Err("Use the Game script for global declarations, including resources".into());
    }
    for name in script["imports"].as_array().into_iter().flatten() {
        if !name.as_str().is_some_and(|name| modules.contains_key(name)) {
            return Err(format!("Unknown module {name}"));
        }
    }
    Ok(())
}

pub fn event(event: &str, registry: ScriptRegistry<'_>) -> Result<()> {
    if !valid_event(event) {
        return Err(format!("Unknown script event: {event}"));
    }
    if let Some(scope) = registry.scope {
        if (event == "game_startup"
            || event.starts_with("controller_connected.")
            || event.starts_with("controller_disconnected."))
            && scope != Scope::Game
        {
            return Err(format!("Use {event} in the Game script"));
        }
        if matches!(event, "fall" | "clone_start") && scope != Scope::Entity {
            return Err(format!("Use {event} in an entity script"));
        }
    }
    if let Some(catalog) = registry.references {
        if let Some(action) = event
            .strip_prefix("pressed.")
            .or_else(|| event.strip_prefix("released."))
            && !catalog.controls.contains(action)
        {
            return Err(format!("Map action in the Game script: {action}"));
        }
        if let Some(event) = event.strip_prefix("received.")
            && !catalog.events.contains(event)
        {
            return Err(format!("Declare the event in the Game script: {event}"));
        }
    }
    Ok(())
}

pub fn scope(op: &str, scope: Option<Scope>) -> Result<()> {
    let Some(scope) = scope else {
        return Ok(());
    };
    let game = matches!(
        op,
        "set_display_resolution"
            | "set_adaptive_display"
            | "set_default_camera"
            | "set_minimap"
            | "set_first_controller"
            | "set_split_screen"
    );
    let tile = matches!(
        op,
        "set_tile_playback"
            | "set_tile_frame"
            | "advance_tile_frame"
            | "set_tile_friction"
            | "set_tile_body"
    );
    let background = matches!(
        op,
        "draw_background_sprite"
            | "set_background_gradient"
            | "set_gradient_axis"
            | "set_gradient_stop"
            | "set_gradient_focus"
            | "set_gradient_palette_color"
            | "clear_gradient_slot"
    );
    let shader = matches!(
        op,
        "set_room_shader" | "set_room_wind" | "set_room_weather" | "reset_room_shader"
    );
    let room = matches!(
        op,
        "camera_follow_entity"
            | "camera_zoom"
            | "reset_room_camera"
            | "set_room_gravity"
            | "set_air_drag"
            | "set_room_background"
            | "set_room_background_image"
            | "set_background_image_transform"
            | "set_camera_bottom_inset"
            | "set_room_border"
            | "set_room_exit"
            | "set_room_depth_sort"
            | "set_room_music"
            | "set_room_ambience"
    );
    let instance = matches!(
        op,
        "walk"
            | "jump"
            | "jump_force"
            | "chase"
            | "move_by"
            | "set_position"
            | "velocity"
            | "force"
            | "impulse"
            | "apply_gravity"
            | "animate"
            | "animate_once"
            | "flip_sprite_x"
            | "flip_sprite_y"
            | "set_sprite_rotation"
            | "rotate_sprite"
            | "damage"
            | "fire"
            | "fire_projectile"
            | "follow"
            | "remove_self"
            | "set_sprite_shadow"
            | "set_health_bar"
    );
    let generation = matches!(
        op,
        "start_room_run" | "use_dungeon_door" | "set_room_scroll_speed" | "set_dungeon_auto_doors"
    );
    let message = if game && scope != Scope::Game {
        "in the Game script"
    } else if tile && scope != Scope::Tile {
        "in a tile script"
    } else if (room && matches!(scope, Scope::Tile | Scope::Entity))
        || ((background || shader) && scope != Scope::Room)
    {
        "in a Room script"
    } else if instance && matches!(scope, Scope::Room | Scope::Game) {
        "in an entity or tile script"
    } else if (generation || op == "clone_entity") && scope == Scope::Tile {
        "in a Game, Room, or entity script"
    } else if op == "delete_clone" && scope != Scope::Entity {
        "in an entity script"
    } else {
        return Ok(());
    };
    Err(format!("Use {op} {message}"))
}

pub fn command(op: &str, row: &Value, references: Option<&References>) -> Result<()> {
    let color = |key: &str| {
        text(row, key).is_none_or(|value| {
            value.strip_prefix('#').is_some_and(|hex| {
                hex.len() == 6 && hex.bytes().all(|byte| byte.is_ascii_hexdigit())
            })
        })
    };
    if op == "type_text" && row["rate"].as_i64().is_some_and(|rate| !(1..=600).contains(&rate)) {
        return Err("Choose a typing rate from 1 to 600 characters per second".into());
    }
    if op == "set_text_color" && !color("color") {
        return Err("Choose a text color such as #a6e3a1".into());
    }
    if op == "set_health_bar" && !(color("fill") && color("track")) {
        return Err("Choose a health bar color such as #a6e3a1".into());
    }
    let Some(catalog) = references else {
        return Ok(());
    };
    let lookup = |key: &str, default: &str, set: &BTreeSet<String>, optional: bool, label: &str| {
        let value = text(row, key).unwrap_or(default);
        if (value.is_empty() && optional) || set.contains(value) {
            Ok(())
        } else {
            Err(format!("{label}: {value}"))
        }
    };
    match op {
        "set_room_exit" => lookup("room", "", &catalog.rooms, true, "Choose a destination room"),
        "give" | "take" | "place_item" => {
            lookup("item", "coin", &catalog.items, false, "Register the item")
        }
        "draw_hud_sprite" | "draw_background_sprite" => lookup(
            "sprite",
            "",
            &catalog.sprites,
            false,
            "Choose a sprite asset to draw",
        ),
        "fire_projectile" => lookup(
            "projectile",
            "spark",
            &catalog.sprites,
            false,
            "Choose a projectile entity type",
        ),
        "draw_text" | "type_text" | "set_hud_font" => lookup(
            "font",
            "",
            &catalog.fonts,
            true,
            "Choose an imported bitfont",
        ),
        "emit_event" | "emit_event_with_entity" => lookup(
            "event",
            "",
            &catalog.events,
            false,
            "Declare the event in the Game script",
        ),
        "set_room_music" | "set_room_ambience" => lookup(
            "sound",
            "",
            &catalog.sounds,
            true,
            "Choose audio from Assets",
        ),
        "respawn_when" => lookup("flag", "", &catalog.flags, true, "Unknown respawn flag"),
        "show_menu" => lookup(
            "menu",
            "pause",
            &catalog.menus,
            false,
            "Declare the menu in the Game script",
        ),
        _ => Ok(()),
    }
}
