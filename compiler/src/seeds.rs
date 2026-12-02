use serde_json::{Map, Value, json};

fn init(body: Vec<Value>) -> Value {
    json!({"events":{"init":[{"op":"init_properties","body":body}]}})
}

pub fn game(project: &Value) -> Value {
    let camera = &project["camera"];
    let display = if let Some(resolution) = camera["resolution"].as_array() {
        json!({"op":"set_display_resolution","width":resolution.first(),"height":resolution.get(1)})
    } else {
        json!({"op":"set_adaptive_display","min_width":or(&camera["min_width"],128),
            "min_height":or(&camera["min_height"],128),"max_width":or(&camera["max_width"],512),
            "max_height":or(&camera["max_height"],512),"zoom":or(&camera["zoom"],2)})
    };
    let mut startup = vec![
        display,
        json!({"op":"set_default_camera","target":if camera["groupCamera"] == true { "group" } else { "player" }}),
        json!({"op":"set_minimap","mode":or(&project["minimap"],"off")}),
        json!({"op":"set_first_controller","player":2}),
    ];
    if project["physicsModel"] == "collider" {
        startup.push(json!({"op":"set_air_drag","drag":{"real":0.1}}));
    }
    let declarations: Map<_, _> = [
        ("globals", "variables"),
        ("flags", "flags"),
        ("events", "events"),
        ("controls", "controls"),
        ("menus", "menus"),
    ]
    .into_iter()
    .map(|(name, key)| (name.into(), or(&project[key], json!({}))))
    .collect();
    json!({"events":{"init":[],"game_startup":[{"op":"init_properties","body":startup}]},
        "declarations":declarations})
}

fn or(value: &Value, default: impl Into<Value>) -> Value {
    if value.is_null() {
        default.into()
    } else {
        value.clone()
    }
}

pub fn room(room: &Value, defaults: &Value) -> Value {
    let mut settings = defaults.as_object().cloned().unwrap_or_default();
    if let Some(room) = room.as_object() {
        settings.extend(room.clone());
    }
    let settings = Value::Object(settings);
    let top_down = room["view"].as_str().map_or_else(
        || room["gravity"].as_f64().unwrap_or(16.0).abs() < 0.01,
        |view| view == "top_down",
    );
    let mut body = vec![
        json!({"op":"init_property","name":"room_view","value":if top_down { "top_down" } else { "platformer" }}),
        json!({"op":"camera_zoom","zoom":or(&settings["cameraZoom"],1)}),
        json!({"op":"set_camera_bottom_inset","tiles":or(&settings["cameraBottomInset"],0)}),
        json!({"op":"set_room_background","color":or(&settings["background"],"#101a23")}),
        json!({"op":"set_room_background_image","image":or(&settings["backgroundImage"],""),"scroll":or(&settings["backgroundParallax"],1)}),
        json!({"op":"set_room_music","sound":or(&settings["music"],"")}),
        json!({"op":"set_room_ambience","sound":or(&settings["ambience"],"")}),
    ];
    let border = settings["border"].as_str().or_else(|| {
        settings["closedEdges"]
            .as_bool()
            .map(|closed| if closed { "closed" } else { "open" })
    });
    if let Some(border) = border {
        body.push(json!({"op":"set_room_border","border":border}));
    }
    let gravity = if room["gravity"].is_null() && !top_down {
        &defaults["gravity"]
    } else {
        &room["gravity"]
    };
    if !gravity.is_null() {
        body.push(json!({"op":"set_room_gravity","gravity":gravity}));
    }
    if let Some(enabled) = settings["ySort"].as_bool() {
        body.push(json!({"op":"set_room_depth_sort","enabled":enabled}));
    }
    let shader = &settings["shader"];
    if let Some(kind) = shader["kind"].as_str().filter(|kind| *kind != "none") {
        let id = format!("preset:{kind}");
        // Use the compiler's parameter catalog so defaults are subject to the same rules as scripts.
        if let Some(definition) = crate::shader::preset_definition(&id) {
            let mut parameters = Map::new();
            for descriptor in definition["parameters"].as_array().into_iter().flatten() {
                if let Some(name) = descriptor["name"].as_str() {
                    let value = if name == "spacing" {
                        or(&shader["spacing"], shader["wavelength"].clone())
                    } else {
                        shader[name].clone()
                    };
                    if matches!(
                        name,
                        "strength" | "spacing" | "speed" | "radius" | "direction"
                    ) && !value.is_null()
                    {
                        parameters.insert(name.into(), json!([value]));
                    } else if name == "tint"
                        && let Some(hex) = shader["color"]
                            .as_str()
                            .and_then(|color| color.strip_prefix('#'))
                            .filter(|hex| hex.len() == 6)
                        && let Ok(rgb) = u32::from_str_radix(hex, 16)
                    {
                        let channels = [16, 8, 0]
                            .map(|shift| json!({"real":f64::from((rgb >> shift) & 255) / 255.0}));
                        parameters.insert(name.into(), json!(channels));
                    }
                }
            }
            body.push(
                json!({"op":"apply_shaders","passes":[{"shader":id,"parameters":parameters}]}),
            );
        }
    }
    if let Some(group) = settings["groupCamera"].as_bool() {
        body.push(if group {
            json!({"op":"group_camera"})
        } else {
            json!({"op":"follow_player","player":1})
        });
    }
    init(body)
}

fn property_rows(asset: &Value, tile: bool) -> Vec<Value> {
    let mut body = vec![];
    let groups: &[(&str, &str)] = if tile {
        &[
            ("spawn_flag", "flag"),
            ("spawn_when", "when"),
            ("remember_removal", "persistRemoval"),
        ]
    } else {
        &[
            ("spawn_flag", "flag"),
            ("spawn_when", "when"),
            ("scale", "scale"),
            ("width", "width"),
            ("height", "height"),
            ("gravity_mode", "gravityMode"),
            ("collider", "collider"),
            ("always_active", "alwaysActive"),
            ("remember_state", "rememberState"),
        ]
    };
    for name in [
        "mode",
        "density",
        "mass",
        "friction",
        "elasticity",
        "gravity",
        "health",
        "fixed",
        "buoyancy",
        "drag",
        "damage",
        "category",
        "mask",
        "group",
    ] {
        if let Some(value) = asset["physics"].get(name) {
            body.push(json!({"op":"init_property","name":name,"value":value}));
        }
    }
    for (name, key) in groups {
        if !asset[key].is_null() {
            body.push(json!({"op":"init_property","name":name,"value":asset[key]}));
        }
    }
    if !tile {
        for key in ["mode", "ticks", "flag", "when"] {
            if !asset["respawn"][key].is_null() {
                body.push(json!({"op":"init_property","name":format!("respawn_{key}"),"value":asset["respawn"][key]}));
            }
        }
    }
    body
}

pub fn has_flag(tag: &str, flag: &str) -> bool {
    tag.split(':').skip(1).any(|value| value == flag)
}

pub fn animated(tile: &Value) -> bool {
    let tag = tile["tag"].as_str().unwrap_or_default();
    has_flag(tag, "animated") || has_flag(tag, "fluid") && !has_flag(tag, "inert")
}

pub fn tile(tile: &Value) -> Value {
    let mut settings = tile.clone();
    if settings["tag"]
        .as_str()
        .is_some_and(|tag| has_flag(tag, "inert"))
    {
        settings["physics"] = json!({"mode":"none"});
    }
    let mut body = property_rows(&settings, true);
    if animated(tile) {
        body.push(json!({"op":"set_tile_playback","mode":"loop"}));
    }
    init(body)
}

pub fn entity(entity: &Value) -> Value {
    let mut body = property_rows(entity, false);
    if let Some(tag) = entity["animation"].as_str().filter(|tag| !tag.is_empty()) {
        body.push(json!({"op":"animate","tag":tag}));
    }
    if !entity["team"].is_null() {
        body.push(json!({"op":"set_entity_team","entity":{"actor":"id"},"team":entity["team"]}));
    }
    let emitter = &entity["emitter"];
    if emitter.is_object() {
        body.push(
            json!({"op":"set_emitter","effect":emitter["effect"],"rate":emitter["rate"],
            "x":or(&emitter["offset"][0],0),"y":or(&emitter["offset"][1],0)}),
        );
    }
    let mut unit = init(body);
    if entity["scriptGravity"] == true && entity["gravityMode"] != "room" {
        unit["events"]["tick"] = json!([{"op":"apply_gravity","modifier":null}]);
    }
    unit
}
