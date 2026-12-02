use super::{DIRECTIONS, Object, Result, assets, list};
use serde_json::Value;
use std::collections::{HashMap, HashSet, VecDeque};

#[derive(Clone, Copy)]
pub struct Span {
    pub offset: i64,
    pub start: i64,
    pub end: i64,
}

pub struct Map<'a> {
    rooms: &'a Object,
    positions: HashMap<&'a str, [i64; 2]>,
    size: i64,
}

fn direction(edge: &str) -> [i64; 2] {
    match edge {
        "left" => [-1, 0],
        "right" => [1, 0],
        "up" => [0, -1],
        "down" => [0, 1],
        _ => unreachable!(),
    }
}

fn size(room: &Value) -> [i64; 2] {
    [
        room["cols"].as_i64().unwrap(),
        room["rows"].as_i64().unwrap(),
    ]
}

pub fn neighbor(exit: &Value) -> Option<&str> {
    if exit["adjacent"] == true && exit["mode"] == "fixed" {
        return list(exit, "targets").first()?.as_str();
    }
    None
}

impl<'a> Map<'a> {
    pub fn new(
        rooms: &'a Object,
        scripts: &'a std::collections::BTreeMap<String, super::Authored>,
        start: &str,
        tile_size: u32,
    ) -> Result<Self> {
        let mut positions = HashMap::new();
        let mut roots = Vec::new();
        let mut right = 0;
        let mut links: HashMap<&str, Vec<(&str, [i64; 2])>> =
            rooms.keys().map(|id| (id.as_str(), vec![])).collect();
        let limit = i64::from(4096 / tile_size);
        for (id, room) in rooms {
            let width = assets::whole(&room["cols"], 1, limit, "room columns")?;
            assets::whole(&room["rows"], 1, limit, "room rows")?;
            if let Some([x, y]) = room["mapPosition"].as_array().map(Vec::as_slice)
                && let (Some(x), Some(y)) = (x.as_i64(), y.as_i64())
                && (-32768..=32768).contains(&x)
                && (-32768..=32768).contains(&y)
            {
                positions.insert(id.as_str(), [x, y]);
                roots.push(id.as_str());
                right = right.max(x + width + 3);
            }
            for edge in DIRECTIONS {
                if let Some(target) = scripts[id].exits.get(edge).and_then(neighbor)
                    && target != id
                    && rooms.contains_key(target)
                {
                    let [dx, dy] = direction(edge);
                    links.get_mut(id.as_str()).unwrap().push((target, [dx, dy]));
                    links
                        .get_mut(target)
                        .unwrap()
                        .push((id.as_str(), [-dx, -dy]));
                }
            }
        }
        if let Some((id, _)) = rooms.get_key_value(start) {
            roots.push(id);
        }
        roots.extend(rooms.keys().map(String::as_str));
        let mut visited = HashSet::new();
        for root in roots {
            if !visited.insert(root) {
                continue;
            }
            positions.entry(root).or_insert([right, 0]);
            let mut queue = VecDeque::from([root]);
            while let Some(id) = queue.pop_front() {
                let [x, y] = positions[id];
                let [cols, rows] = size(&rooms[id]);
                right = right.max(x + cols + 3);
                for &(target, [dx, dy]) in &links[id] {
                    if visited.insert(target) {
                        let [target_cols, target_rows] = size(&rooms[target]);
                        positions.entry(target).or_insert([
                            x + dx * if dx > 0 { cols } else { target_cols },
                            y + dy * if dy > 0 { rows } else { target_rows },
                        ]);
                        queue.push_back(target);
                    }
                }
            }
        }
        Ok(Self {
            rooms,
            positions,
            size: i64::from(tile_size),
        })
    }

    pub fn span(&self, id: &str, edge: &str, target: &str) -> Option<Span> {
        if target == id {
            return None;
        }
        let &[x, y] = self.positions.get(id)?;
        let &[tx, ty] = self.positions.get(target)?;
        let [cols, rows] = size(&self.rooms[id]);
        let [target_cols, target_rows] = size(&self.rooms[target]);
        let touches = match edge {
            "left" => tx + target_cols == x,
            "right" => x + cols == tx,
            "up" => ty + target_rows == y,
            "down" => y + rows == ty,
            _ => false,
        };
        if !touches {
            return None;
        }
        let (offset, length, target_length) = if matches!(edge, "left" | "right") {
            (ty - y, rows, target_rows)
        } else {
            (tx - x, cols, target_cols)
        };
        let start = offset.max(0);
        let end = length.min(offset + target_length);
        (start < end).then_some(Span {
            offset: offset * self.size,
            start: start * self.size,
            end: end * self.size,
        })
    }
}
