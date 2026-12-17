//! Plan authored room generation and assemble its runtime topology and preview art.

use super::{Authored, Images, Object, Result, RoomBuilder, assets, list};
use crate::{
    assets::{Frame, FrameArt, Mode, Sprite},
    collider::Collider,
    expression::variable_name,
};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashSet, VecDeque};

pub struct Plan {
    pub roots: BTreeMap<String, Value>,
    pub rooms: BTreeMap<String, CopyRoom>,
}

pub struct CopyRoom {
    pub source: String,
    pub turns: u8,
}

fn view<'a>(room: &'a Value, script: &'a Authored) -> &'a str {
    script
        .script
        .as_ref()
        .and_then(|script| script.initial.definition.get("room_view"))
        .and_then(Value::as_str)
        .or_else(|| room["view"].as_str())
        .unwrap_or_else(|| {
            if room["gravity"].as_f64().unwrap_or(16.0).abs() < 0.01 {
                "top_down"
            } else {
                "platformer"
            }
        })
}

fn integer(value: &Value, min: i64, max: i64, default: i64, label: &str) -> Result<i64> {
    if value.is_null() {
        return Ok(default);
    }
    assets::whole(value, min, max, label)
}

pub fn plan(rooms: &Object, scripts: &BTreeMap<String, Authored>, size: u32) -> Result<Plan> {
    let mut configurations = BTreeMap::new();
    for (id, room) in rooms {
        let script = scripts[id]
            .script
            .as_ref()
            .and_then(|script| script.initial.generation.as_ref());
        let manifest = room.get("generation").filter(|value| !value.is_null());
        if script.is_some() && manifest.is_some() {
            return Err(format!("{id}: define room generation once").into());
        }
        if let Some(config) = script.or(manifest) {
            configurations.insert(id.as_str(), config);
        }
    }
    let mut plan = Plan {
        roots: BTreeMap::new(),
        rooms: BTreeMap::new(),
    };
    for (&id, style) in &configurations {
        let list = if style["templates"].is_null() {
            &[][..]
        } else {
            style["templates"]
                .as_array()
                .filter(|list| list.len() <= 16)
                .ok_or("Use up to 16 additional room templates")?
        };
        let mut used = HashSet::new();
        let mut templates = Vec::new();
        for entry in list {
            let room = entry["room"]
                .as_str()
                .filter(|room| rooms.contains_key(*room))
                .ok_or_else(|| format!("{id}: choose an existing room template"))?;
            if !used.insert(room) {
                return Err(format!("{id}: add each room template once").into());
            }
            if room != id && configurations.contains_key(room) {
                return Err(format!("{id}: use ordinary rooms as templates").into());
            }
            templates.push((room, entry));
        }
        let root = &rooms[id];
        let configured = match style["kind"].as_str() {
            Some("roguelike") => {
                let cols = integer(&style["columns"], 1, 12, 3, "dungeon columns")?;
                let rows = integer(&style["rows"], 1, 12, 3, "dungeon rows")?;
                if cols * rows > 96 {
                    return Err(format!("{id}: use up to 96 dungeon rooms").into());
                }
                if view(root, &scripts[id]) != "top_down" {
                    return Err(format!("{id}: a roguelike entrance must be top-down").into());
                }
                if templates.is_empty() {
                    templates.push((id, &Value::Null));
                }
                let mut candidates = Vec::new();
                for (room, entry) in templates {
                    if view(&rooms[room], &scripts[room]) != "top_down" {
                        return Err(
                            format!("{id}: roguelike templates must be top-down rooms").into()
                        );
                    }
                    let mut variants = Vec::new();
                    let mut angles = HashSet::new();
                    let defaults = [Value::from(0)];
                    let rotations = if entry["rotations"].is_null() {
                        &defaults[..]
                    } else {
                        entry["rotations"]
                            .as_array()
                            .filter(|values| !values.is_empty() && values.len() <= 4)
                            .ok_or("Choose at least one quarter-turn per template")?
                    };
                    for angle in rotations {
                        let angle = angle
                            .as_u64()
                            .filter(|angle| {
                                [0, 90, 180, 270].contains(angle) && angles.insert(*angle)
                            })
                            .ok_or("Choose unique quarter-turns per template")?;
                        if angle == 0 {
                            variants.push(room.into());
                        } else {
                            let label = format!("@rotate/{room}/{angle}");
                            plan.rooms.insert(
                                label.clone(),
                                CopyRoom {
                                    source: room.into(),
                                    turns: (angle / 90) as u8,
                                },
                            );
                            variants.push(label);
                        }
                    }
                    let weight = integer(&entry["weight"], 1, 100, 1, "room weight")?;
                    candidates.push(json!({"weight":weight,"rooms":variants}));
                }
                json!({"kind":"roguelike","columns":cols,"rows":rows,"branches":style["branches"]!=false,"candidates":candidates})
            }
            Some("scroll") => {
                let direction = style["direction"].as_str().unwrap_or("right");
                if !["left", "right", "up", "down"].contains(&direction) {
                    return Err("Choose a scroll direction".into());
                }
                let axis = if horizontal(direction) {
                    "cols"
                } else {
                    "rows"
                };
                if root[axis].as_u64().unwrap_or_default() * u64::from(size) < 256 {
                    return Err(
                        format!("{id}: scroll sections must be at least 256 pixels long").into(),
                    );
                }
                let mut sections = Vec::new();
                for (index, source) in std::iter::once(id)
                    .chain(
                        templates
                            .into_iter()
                            .map(|(room, _)| room)
                            .filter(|room| *room != id),
                    )
                    .enumerate()
                {
                    let room = &rooms[source];
                    if room["cols"] != root["cols"]
                        || room["rows"] != root["rows"]
                        || view(room, &scripts[source]) != view(root, &scripts[id])
                    {
                        return Err(format!(
                            "{id}: scroll sections must match the entrance size and view"
                        )
                        .into());
                    }
                    let label = format!("@scroll/{id}/{index}");
                    plan.rooms.insert(
                        label.clone(),
                        CopyRoom {
                            source: source.into(),
                            turns: 0,
                        },
                    );
                    sections.push(label);
                }
                let speed = integer(&style["speed"], 1, 600, 36, "scroll speed")?;
                json!({"kind":"scroll","direction":direction,"speed":speed,"sections":sections})
            }
            _ => return Err(format!("Unknown room style in {id}").into()),
        };
        plan.roots.insert(id.into(), configured);
    }
    Ok(plan)
}

fn horizontal(direction: &str) -> bool {
    matches!(direction, "left" | "right")
}

pub fn rotate(room: &Value, size: u32, turns: u8) -> Result<Value> {
    if turns == 0 {
        return Ok(room.clone());
    }
    let mut room = room.clone();
    let (cols, rows) = (
        room["cols"].as_i64().unwrap(),
        room["rows"].as_i64().unwrap(),
    );
    if turns % 2 == 1 {
        room["cols"] = rows.into();
        room["rows"] = cols.into();
    }
    let rotate = |x: f64, y: f64, width: f64, height: f64| match turns {
        1 => [height - y, x],
        2 => [width - x, height - y],
        _ => [y, width - x],
    };
    if let Some(entities) = room["entities"].as_array_mut() {
        for entity in entities {
            let x = entity["x"]
                .as_f64()
                .ok_or("Choose an entity x coordinate")?;
            let y = entity["y"]
                .as_f64()
                .ok_or("Choose an entity y coordinate")?;
            let [x, y] = rotate(
                x,
                y,
                (cols * i64::from(size)) as f64,
                (rows * i64::from(size)) as f64,
            );
            entity["x"] = x.into();
            entity["y"] = y.into();
        }
    }
    if let Some(layers) = room["layers"].as_array_mut() {
        for layer in layers {
            for tile in layer["cells"].as_array_mut().into_iter().flatten() {
                let x = assets::whole(&tile[0], 0, cols - 1, "tile x")?;
                let y = assets::whole(&tile[1], 0, rows - 1, "tile y")?;
                let [next_x, next_y] =
                    rotate(x as f64, y as f64, (cols - 1) as f64, (rows - 1) as f64);
                *tile = json!([next_x as i64, next_y as i64, tile[2], tile[3], x, y]);
            }
        }
    }
    Ok(room)
}

pub fn encounters(
    input: &Value,
    sprites: &BTreeMap<String, Sprite>,
) -> Result<BTreeMap<String, Value>> {
    let mut tables = BTreeMap::new();
    if let Some(entries) = input.as_object() {
        for (id, table) in entries {
            let name = table["name"]
                .as_str()
                .filter(|name| !name.trim().is_empty() && variable_name(id))
                .ok_or("Choose a valid encounter table name")?;
            tables.insert(id.clone(), encounter(&table["choices"], sprites, name)?);
        }
    }
    Ok(tables)
}

pub fn encounter(input: &Value, sprites: &BTreeMap<String, Sprite>, label: &str) -> Result<Value> {
    let choices = input
        .as_array()
        .filter(|values| (1..=16).contains(&values.len()))
        .ok_or_else(|| format!("{label}: choose 1–16 encounter outcomes"))?;
    let mut used = HashSet::new();
    let mut result = Vec::new();
    for entry in choices {
        if !entry.is_object() {
            return Err(format!("{label}: choose an encounter outcome").into());
        }
        let target = entry["sprite"].as_str();
        if !entry["sprite"].is_null() && !target.is_some_and(|id| sprites.contains_key(id)) {
            return Err(format!("{label}: unknown encounter entity {}", entry["sprite"]).into());
        }
        if !used.insert(target) {
            return Err(format!("{label}: add each outcome once").into());
        }
        let weight = integer(&entry["weight"], 1, 100, 1, "encounter weight")?;
        result.push(json!({"sprite":target,"weight":weight}));
    }
    Ok(result.into())
}

pub fn portals(room: &Value, sprites: &BTreeMap<String, Sprite>) -> Value {
    let [cols, rows, size] =
        ["cols", "rows", "size"].map(|key| room[key].as_u64().unwrap() as usize);
    portal_grid(room, sprites, cols, rows, size)
}

fn portal_grid(
    room: &Value,
    sprites: &BTreeMap<String, Sprite>,
    cols: usize,
    rows: usize,
    size: usize,
) -> Value {
    let mut grid = vec![0u8; cols * rows];
    for index in list(room, "blockers").iter().filter_map(Value::as_u64) {
        grid[index as usize] = 1;
    }
    let width = (cols * size) as f64;
    let height = (rows * size) as f64;
    let mut mark = |x: f64, y: f64, w: f64, h: f64| {
        let size = size as f64;
        let left = (((x - w / 2.0) / size).floor() as usize).min(cols);
        let right = (((x + w / 2.0) / size).ceil() as usize).min(cols);
        let top = (((y - h / 2.0) / size).floor() as usize).min(rows);
        let bottom = (((y + h / 2.0) / size).ceil() as usize).min(rows);
        if left < right {
            for row in top..bottom {
                grid[row * cols + left..row * cols + right].fill(1);
            }
        }
    };
    let position = |value: &Value| (value["x"].as_f64().unwrap(), value["y"].as_f64().unwrap());
    for solid in list(room, "solids") {
        let (x, y) = position(solid);
        if x > 0.0 && x < width && y > 0.0 && y < height {
            mark(
                x,
                y,
                solid["width"].as_f64().unwrap(),
                solid["height"].as_f64().unwrap(),
            );
        }
    }
    for spawn in list(room, "entities") {
        let sprite = spawn["sprite"].as_str().and_then(|id| sprites.get(id));
        let solid = if let Some(mode) = spawn["physics"]["mode"].as_str() {
            matches!(mode, "static" | "breakable" | "one_way" | "kinematic")
        } else {
            sprite.is_some_and(|sprite| {
                matches!(
                    sprite.physics.mode,
                    Mode::Static | Mode::Breakable | Mode::OneWay | Mode::Kinematic
                )
            })
        };
        if !solid {
            continue;
        }
        let (x, y) = position(spawn);
        let shapes = sprite.map_or(&[][..], |sprite| sprite.colliders.collider.as_slice());
        if shapes.is_empty() {
            mark(
                x,
                y,
                sprite.map_or(size as f64, |sprite| sprite.width),
                sprite.map_or(size as f64, |sprite| sprite.height),
            );
        }
        for shape in shapes {
            match shape {
                Collider::Empty | Collider::PixelMask { .. } => (),
                Collider::Circle {
                    center: [cx, cy],
                    radius,
                } => mark(x + cx, y + cy, radius * 2.0, radius * 2.0),
                Collider::Polygon { points } => {
                    let (mut left, mut right, mut top, mut bottom) = (
                        f64::INFINITY,
                        f64::NEG_INFINITY,
                        f64::INFINITY,
                        f64::NEG_INFINITY,
                    );
                    for &[x, y] in points {
                        left = left.min(x);
                        right = right.max(x);
                        top = top.min(y);
                        bottom = bottom.max(y);
                    }
                    mark(
                        x + (left + right) / 2.0,
                        y + (top + bottom) / 2.0,
                        right - left,
                        bottom - top,
                    );
                }
            }
        }
    }
    let (x, y) = list(room, "entities")
        .iter()
        .find(|entity| entity["player"] == 0)
        .map_or((width / 2.0, height / 2.0), position);
    let (cx, cy) = (
        ((x / size as f64) as usize).min(cols - 1),
        ((y / size as f64) as usize).min(rows - 1),
    );
    let nearest = (0..grid.len())
        .filter(|&i| grid[i] == 0)
        .min_by_key(|&i| (i % cols).abs_diff(cx) + (i / cols).abs_diff(cy));
    let Some(nearest) = nearest else {
        return json!([[], [], [], []]);
    };
    let mut queue = VecDeque::from([nearest]);
    grid[nearest] = 2;
    while let Some(i) = queue.pop_front() {
        let x = i % cols;
        for next in [
            (x > 0).then(|| i - 1),
            (x + 1 < cols).then_some(i + 1),
            i.checked_sub(cols),
            (i + cols < grid.len()).then_some(i + cols),
        ]
        .into_iter()
        .flatten()
        {
            if grid[next] == 0 {
                grid[next] = 2;
                queue.push_back(next);
            }
        }
    }
    let spans = |length: usize, cells: &dyn Fn(usize) -> [usize; 2]| {
        let mut result: Vec<[usize; 2]> = Vec::new();
        for i in 0..length {
            let [edge, inside] = cells(i);
            if grid[edge] != 2 || grid[inside] != 2 {
                continue;
            }
            if let Some(last) = result.last_mut().filter(|last| last[1] == i * size) {
                last[1] += size;
            } else {
                result.push([i * size, (i + 1) * size]);
            }
        }
        result
    };
    let inset_x = (cols - 1).min(1);
    let inset_y = (rows - 1).min(1) * cols;
    json!([
        spans(rows, &|i| [i * cols, i * cols + inset_x]),
        spans(rows, &|i| [
            (i + 1) * cols - 1,
            (i + 1) * cols - 1 - inset_x
        ]),
        spans(cols, &|i| [i, i + inset_y]),
        spans(cols, &|i| [
            i + (rows - 1) * cols,
            i + (rows - 1) * cols - inset_y
        ]),
    ])
}

pub fn stitch(
    room: &mut RoomBuilder,
    previous: (&Value, &Images),
    next: (&Value, &Images),
    direction: &str,
    frames: &BTreeMap<String, FrameArt>,
) -> Result<()> {
    let horizontal = horizontal(direction);
    let sign = if matches!(direction, "left" | "up") {
        -1.0
    } else {
        1.0
    };
    let (axis, edge) = if horizontal {
        ("x", "width")
    } else {
        ("y", "height")
    };
    let extent = room.room[edge].as_f64().unwrap();
    let interior = |solid: &Value| {
        solid[axis]
            .as_f64()
            .is_some_and(|position| (0.0..=extent).contains(&position))
    };
    let mut solids: Vec<_> = list(&room.room, "solids")
        .iter()
        .filter(|solid| interior(solid))
        .cloned()
        .collect();
    let baked = room.view["baked"].as_array_mut().unwrap();
    for (side, (source, art)) in [(-1, previous), (1, next)] {
        let shift = extent * sign * f64::from(side);
        let offset = |value: &mut Value| {
            value[axis] = (value[axis].as_f64().unwrap() + shift).into();
        };
        for layer in list(source, "baked") {
            let image = layer["image"].as_str().unwrap();
            if image == "room/background" {
                continue;
            }
            let key = format!("scroll/{side}/{image}");
            room.images.insert(
                key.clone(),
                art.get(image).ok_or("Missing scroll artwork")?.clone(),
            );
            let mut layer = layer.clone();
            layer["image"] = key.into();
            offset(&mut layer);
            baked.push(layer);
        }
        for spawn in list(source, "entities") {
            if spawn["tile"].is_null() || !list(spawn, "conditions").is_empty() {
                continue;
            }
            let Some(image) = list(spawn, "clip")
                .first()
                .and_then(|frame| frame["image"].as_str())
            else {
                continue;
            };
            let key = format!("scroll/{side}/tile/{image}");
            room.images.insert(
                key.clone(),
                frames
                    .get(image)
                    .ok_or("Missing scroll tile frame")?
                    .clone(),
            );
            let size = source["size"].as_f64().unwrap();
            let mut layer = json!({"image":key,"layer":spawn["layer"],"x":spawn["x"].as_f64().unwrap()-size/2.0,"y":spawn["y"].as_f64().unwrap()-size/2.0});
            offset(&mut layer);
            baked.push(layer);
            let collider = &spawn["clip"][0]["collider"];
            if matches!(spawn["physics"]["mode"].as_str(), Some("static" | "one_way"))
                && collider[0]["kind"] != "empty"
            {
                let mut solid = json!({"x":spawn["x"],"y":spawn["y"],"width":size,"height":size,"physics":spawn["physics"]});
                if !collider.is_null() { solid["collider"] = collider.clone(); }
                offset(&mut solid);
                solids.push(solid);
            }
        }
        for solid in list(source, "solids").iter().filter(|solid| {
            interior(solid) && solid["physics"]["mode"] == "static" && solid["seamGate"].is_null()
        }) {
            let mut solid = solid.clone();
            offset(&mut solid);
            solids.push(solid);
        }
    }
    solids.sort_by_key(|solid| solid["physics"]["mode"] != "static");
    room.room["baked"] = Value::Array(baked.clone());
    room.room["solids"] = solids.into();
    Ok(())
}

pub fn rotated_frame(
    frames: &mut BTreeMap<String, FrameArt>,
    frame: &Frame,
    turns: u8,
) -> Result<Frame> {
    if turns == 0 {
        return Ok(frame.clone());
    }
    use crate::art::{MIRROR_X, MIRROR_Y, ROTATE_90};
    let flags = match turns {
        1 => ROTATE_90,
        2 => MIRROR_X | MIRROR_Y,
        _ => ROTATE_90 | MIRROR_X | MIRROR_Y,
    };
    let key = format!("{}/rotate{turns}", frame.image);
    if !frames.contains_key(&key) {
        let original = frames.get(&frame.image).ok_or("Missing tile frame")?;
        let (width, height, pixels) = crate::art::transform(original.image(), flags);
        frames.insert(
            key.clone(),
            FrameArt {
                width,
                height,
                pixels,
            },
        );
    }
    Ok(Frame {
        image: key,
        ms: frame.ms,
        collider: frame.collider.iter().map(|shape| shape.transformed(flags)).collect(),
    })
}
