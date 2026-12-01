use super::*;
use std::collections::HashMap;

const OPPOSITE: [usize; 4] = [1, 0, 3, 2];

#[derive(Clone, Copy, Debug)]
pub(super) struct Portal {
    pub target: usize,
    pub opening: [f32; 2],
    pub offset: f32,
}

#[derive(Debug)]
pub(super) struct DungeonMap {
    pub rooms: Vec<Option<String>>,
    pub links: Vec<[Option<Portal>; 4]>,
}

fn adjacent(index: usize, cols: usize, rows: usize, side: usize) -> Option<usize> {
    let (x, y) = (index % cols, index / cols);
    match side {
        0 if x > 0 => Some(index - 1),
        1 if x + 1 < cols => Some(index + 1),
        2 if y > 0 => Some(index - cols),
        3 if y + 1 < rows => Some(index + cols),
        _ => None,
    }
}

fn player_clearance(game: &Game, root: &Room) -> [f32; 2] {
    let mut clearance = [0.0_f32; 2];
    for spawn in &root.entities {
        if spawn.player.is_none() {
            continue;
        }
        let Some(sprite) = spawn.sprite.as_ref().and_then(|id| game.sprites.get(id)) else {
            continue;
        };
        let shapes = std::iter::once(&sprite.collider).chain(sprite.frame_colliders.values());
        for shape in shapes {
            let [l, t, r, b] = physics::bounds(shape, sprite.width, sprite.height);
            clearance[0] = clearance[0].max(r - l);
            clearance[1] = clearance[1].max(b - t);
        }
    }
    clearance
}

fn match_air(a: &Room, b: &Room, side: usize, clearance: [f32; 2]) -> Option<([f32; 2], f32)> {
    let length = |room: &Room| {
        if side < 2 {
            room.height
        } else {
            room.cols as f32 * room.size
        }
    };
    let offset = (length(a) - length(b)) / 2.;
    let mut best = None;
    let mut width = a.size.min(b.size).max(clearance[usize::from(side < 2)]);
    let mut right = 0;
    for edge in &a.portals[side] {
        let [start, end] = edge.map(|value| value as f32);
        let other = &b.portals[OPPOSITE[side]];
        while right < other.len() && other[right][1] as f32 + offset < start {
            right += 1;
        }
        for edge in &other[right..] {
            let [b_start, b_end] = edge.map(|value| value as f32);
            if b_start + offset > end {
                break;
            }
            let intersection = [start.max(b_start + offset), end.min(b_end + offset)];
            let span = intersection[1] - intersection[0];
            if span >= width && (best.is_none() || span > width) {
                width = span;
                best = Some((intersection, offset));
            }
        }
    }
    best
}

impl DungeonMap {
    pub(super) fn build(
        game: &Game,
        root: &str,
        seed: u32,
        cols: usize,
        rows: usize,
        candidates: &[Candidate],
        branches: bool,
    ) -> Self {
        let mut map = Self {
            rooms: vec![None; cols * rows],
            links: vec![[None; 4]; cols * rows],
        };
        map.rooms[0] = Some(root.into());
        let clearance = player_clearance(game, &game.rooms[root]);
        let mut connections = HashMap::new();
        let room_ids: BTreeMap<_, _> = std::iter::once(root)
            .chain(candidates.iter().flat_map(|candidate| candidate.rooms.iter().map(String::as_str)))
            .enumerate().map(|(number, name)| (name, number)).collect();
        let mut portal = |from: &str, to: &str, side| {
            *connections.entry((room_ids[from], room_ids[to], side)).or_insert_with(|| {
                match_air(&game.rooms[from], &game.rooms[to], side, clearance)
            })
        };
        let mut frontier = vec![(0, 0), (0, 1), (0, 2), (0, 3)];
        let mut random = roll(seed, root, 0, b"dungeon").max(1);
        while !frontier.is_empty() {
            let step = Runtime::next_random_u32(&mut random) as usize % frontier.len();
            let (index, side) = frontier.swap_remove(step);
            let Some(target) = adjacent(index, cols, rows, side) else {
                continue;
            };
            let source = map.rooms[index].as_deref().unwrap();
            if let Some(room) = &map.rooms[target] {
                if !branches && map.links[index][side].is_none() {
                    if let Some((opening, offset)) =
                        portal(source, room, side)
                    {
                        map.connect(index, side, target, opening, offset);
                    }
                }
                continue;
            }
            let eligible: Vec<_> = candidates
                .iter()
                .filter_map(|candidate| {
                    let variants: Vec<_> = candidate
                        .rooms
                        .iter()
                        .filter_map(|id| {
                            portal(source, id, side).map(|portal| (id, portal))
                        })
                        .collect();
                    (!variants.is_empty()).then_some((candidate.weight, variants))
                })
                .collect();
            let Some((_, variants)) =
                choose(&eligible, Runtime::next_random_u32(&mut random), |item| {
                    item.0
                })
            else {
                continue;
            };
            let (room, (opening, offset)) =
                variants[Runtime::next_random_u32(&mut random) as usize % variants.len()];
            map.rooms[target] = Some(room.clone());
            map.connect(index, side, target, opening, offset);
            frontier.extend((0..4).map(|direction| (target, direction)));
        }
        map
    }

    fn connect(
        &mut self,
        index: usize,
        side: usize,
        target: usize,
        opening: [f32; 2],
        offset: f32,
    ) {
        self.links[index][side] = Some(Portal {
            target,
            opening,
            offset: -offset,
        });
        self.links[target][OPPOSITE[side]] = Some(Portal {
            target: index,
            opening: opening.map(|value| value - offset),
            offset,
        });
    }
}
