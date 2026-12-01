mod dungeon;
mod dungeon_map;

use super::*;
pub(super) use dungeon::side_index;
use serde::{Deserialize, Serialize};

#[derive(Clone, Deserialize, Serialize)]
pub struct Encounter {
    pub sprite: Option<String>,
    pub weight: u16,
}

#[derive(Clone, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Generation {
    Roguelike {
        columns: u32,
        rows: u32,
        candidates: Vec<Candidate>,
        #[serde(default)]
        branches: bool,
    },
    Scroll {
        direction: Direction,
        speed: u16,
        sections: Vec<String>,
    },
}

#[derive(Clone, Deserialize)]
pub struct Candidate {
    weight: u16,
    rooms: Vec<String>,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Direction {
    Right,
    Down,
    Left,
    Up,
}

impl Direction {
    pub(super) fn axis(self) -> usize {
        usize::from(matches!(self, Self::Down | Self::Up))
    }
    pub(super) fn sign(self) -> f32 {
        if matches!(self, Self::Left | Self::Up) {
            -1.
        } else {
            1.
        }
    }
    pub(super) fn extent(self, room: &Room) -> f32 {
        if self.axis() == 0 {
            room.cols as f32 * room.size
        } else {
            room.height
        }
    }
    fn position(self, from_start: f32, extent: f32) -> f32 {
        if self.sign() > 0. {
            from_start
        } else {
            extent - from_start
        }
    }
}

#[derive(Clone, Deserialize, Serialize)]
pub(super) struct RunRoom {
    pub root: String,
    pub index: u64,
    pub(super) seed: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    scripted_seed: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    speed: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    auto_doors: Option<bool>,
    #[serde(skip)]
    dungeon: Option<std::sync::Arc<dungeon_map::DungeonMap>>,
    #[serde(default)]
    pub cursor: f32,
    #[serde(default)]
    pub finished: bool,
}

impl RunRoom {
    fn new(root: &str, seed: u32, game: &Game) -> Self {
        let mut run = Self {
            root: root.into(),
            index: 0,
            seed,
            scripted_seed: None,
            speed: None,
            auto_doors: None,
            dungeon: None,
            cursor: 0.,
            finished: false,
        };
        run.prepare(game);
        run
    }

    pub(super) fn prepare(&mut self, game: &Game) {
        self.dungeon = match self.generation(game) {
            Some(Generation::Roguelike {
                columns,
                rows,
                candidates,
                branches,
            }) => Some(std::sync::Arc::new(dungeon_map::DungeonMap::build(
                game,
                &self.root,
                self.seed,
                *columns as usize,
                *rows as usize,
                candidates,
                *branches,
            ))),
            _ => None,
        };
    }

    fn generation<'a>(&self, game: &'a Game) -> Option<&'a Generation> {
        game.rooms.get(&self.root)?.generation.as_ref()
    }

    pub(super) fn is_scroll(&self, game: &Game) -> bool {
        matches!(self.generation(game), Some(Generation::Scroll { .. }))
    }

    pub(super) fn target<'a>(&'a self, game: &'a Game) -> Option<&'a str> {
        match self.generation(game)? {
            Generation::Scroll {
                direction,
                sections,
                ..
            } => {
                let extent = direction.extent(&game.rooms[&self.root]);
                (self.cursor.is_finite()
                    && (0. ..=extent).contains(&self.cursor)
                    && self.index < (1u64 << 48)
                    && self.speed.is_none_or(|speed| (0. ..=600.).contains(&speed))
                    && self.auto_doors.is_none())
                .then(|| sections[(self.index % sections.len() as u64) as usize].as_str())
            }
            Generation::Roguelike { .. } => {
                if self.finished || self.cursor != 0. || self.speed.is_some() {
                    return None;
                }
                self.dungeon
                    .as_ref()?
                    .rooms
                    .get(usize::try_from(self.index).ok()?)?
                    .as_deref()
            }
        }
    }
}

fn roll(seed: u32, room: &str, ordinal: u64, salt: &[u8]) -> u32 {
    let hash = room
        .bytes()
        .chain([0])
        .chain(ordinal.to_le_bytes())
        .chain(salt.iter().copied())
        .fold(seed ^ 2166136261, |hash, byte| {
            (hash ^ u32::from(byte)).wrapping_mul(16777619)
        });
    Runtime::next_random_u32(&mut hash.max(1))
}

fn choose<T>(values: &[T], key: u32, weight: impl Fn(&T) -> u16) -> Option<&T> {
    let sum = values
        .iter()
        .map(|value| u32::from(weight(value)))
        .sum::<u32>();
    let mut pick = key.checked_rem(sum)?;
    values.iter().find(|value| {
        let size = u32::from(weight(value));
        if pick < size {
            true
        } else {
            pick -= size;
            false
        }
    })
}

pub(super) fn validate(game: &Game) -> Result<(), String> {
    let weight = |n| (1..=100).contains(&n);
    for (id, room) in &game.rooms {
        let target = |name: &String| game.rooms.contains_key(name);
        match &room.generation {
            Some(Generation::Roguelike {
                columns,
                rows,
                candidates,
                ..
            }) => {
                if !(1..=12).contains(columns)
                    || !(1..=12).contains(rows)
                    || columns * rows > 96
                    || candidates.is_empty()
                    || candidates.len() > 16
                    || !room.is_top_down()
                    || candidates.iter().any(|item| {
                        !weight(item.weight)
                            || !(1..=4).contains(&item.rooms.len())
                            || !item
                                .rooms
                                .iter()
                                .all(|name| target(name) && game.rooms[name].is_top_down())
                    })
                {
                    return Err(format!("Invalid roguelike settings in {id}"));
                }
            }
            Some(Generation::Scroll {
                direction,
                speed,
                sections,
            }) => {
                if !(1..=600).contains(speed)
                    || sections.is_empty()
                    || sections.len() > 17
                    || direction.extent(room) < 256.
                    || !sections.iter().all(|name| {
                        target(name)
                            && game.rooms[name].cols == room.cols
                            && game.rooms[name].rows == room.rows
                            && game.rooms[name].size == room.size
                            && game.rooms[name].generation.is_none()
                    })
                {
                    return Err(format!("Invalid scroll settings in {id}"));
                }
            }
            None => {}
        }
        for spawn in &room.entities {
            if !spawn.encounter.is_empty()
                && (spawn.player.is_some()
                    || spawn.name.is_none()
                    || spawn.encounter.len() > 16
                    || spawn.encounter.iter().any(|item| {
                        !weight(item.weight)
                            || item
                                .sprite
                                .as_ref()
                                .is_some_and(|name| !game.sprites.contains_key(name))
                    }))
            {
                return Err(format!("Invalid encounter in {id}"));
            }
        }
    }
    Ok(())
}

pub(super) fn resolve_encounter(
    mut spawn: Spawn,
    room: &str,
    run: Option<&RunRoom>,
    seed: u32,
) -> Option<Spawn> {
    if spawn.encounter.is_empty() {
        return Some(spawn);
    }
    let hash = roll(
        run.map_or(seed, |state| state.seed),
        run.map_or(room, |state| state.root.as_str()),
        run.map_or(0, |state| state.index),
        spawn.name.as_deref()?.as_bytes(),
    );
    let sprite = choose(&spawn.encounter, hash, |choice| choice.weight)?
        .sprite
        .clone()?;
    if spawn.sprite.as_deref() != Some(&sprite) {
        spawn.physics = None;
        spawn.animation = None;
    }
    spawn.sprite = Some(sprite);
    spawn.encounter.clear();
    spawn.persistence = spawn.name.as_ref().map(|name| format!("encounter/{name}"));
    spawn.remember_removal = Some(true);
    spawn.standard_respawn = true;
    spawn.respawn = None;
    Some(spawn)
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum RunTransition {
    Start { root: String, seed: u32 },
    Door(usize),
}

impl Runtime {
    fn start_new_run(
        &mut self,
        root: &str,
        seed: u32,
        inputs: Option<&[Input; 4]>,
    ) -> Result<(), String> {
        let mut run = RunRoom::new(root, seed, &self.game);
        run.scripted_seed = Some(seed);
        let id = run
            .target(&self.game)
            .ok_or("Unknown generated room")?
            .to_owned();
        let prefix = format!("@run/{root}/");
        self.memory.retain(|key, _| !key.starts_with(&prefix));
        self.removed.retain(|key, _| !key.starts_with(&prefix));
        self.respawns.retain(|key, _| !key.starts_with(&prefix));
        self.load_fresh_instance(&id, run)?;
        if let Some(inputs) = inputs {
            self.start_room(inputs);
        }
        Ok(())
    }

    pub(super) fn apply_transition(
        &mut self,
        inputs: Option<&[Input; 4]>,
    ) -> Option<Result<(), String>> {
        if let Some(action) = self.run_transition.take() {
            return Some(match action {
                RunTransition::Start { root, seed } => self.start_new_run(&root, seed, inputs),
                RunTransition::Door(side) => {
                    inputs.map_or(Ok(()), |inputs| self.scripted_door(side, inputs))
                }
            });
        }
        self.transition.take().map(|room| match inputs {
            Some(inputs) => self.change_room(&room, inputs),
            None => self.load(&room),
        })
    }

    pub(super) fn set_dungeon_auto_doors(&mut self, enabled: bool) -> Result<(), &'static str> {
        let run = self
            .run_room
            .as_mut()
            .filter(|run| run.dungeon.is_some())
            .ok_or("Automatic doors require an active dungeon")?;
        run.auto_doors = Some(enabled);
        Ok(())
    }

    pub(super) fn set_room_scroll_speed(&mut self, speed: f32) -> Result<(), &'static str> {
        if !(0. ..=600.).contains(&speed) {
            return Err("Scroll speed must be 0 to 600 pixels per second");
        }
        if self.scroll_geometry().is_none() {
            return Err("Scroll speed requires an active scroll course");
        }
        self.run_room.as_mut().unwrap().speed = Some(speed);
        Ok(())
    }

    pub(super) fn room_key(&self) -> String {
        match &self.run_room {
            Some(state) if !state.is_scroll(&self.game) => {
                format!("@run/{}/{}", state.root, state.index)
            }
            _ => self.room.clone(),
        }
    }

    pub(super) fn load(&mut self, id: &str) -> Result<(), String> {
        if self
            .game
            .rooms
            .get(id)
            .is_some_and(|room| room.generation.is_some())
        {
            let state = RunRoom::new(id, self.seed, &self.game);
            let template = state
                .target(&self.game)
                .ok_or("Invalid room template")?
                .to_owned();
            self.load_instance(&template, Some(state))
        } else {
            self.load_instance(id, None)
        }
    }

    pub(super) fn scroll_geometry(&self) -> Option<(Direction, f32)> {
        let state = self.run_room.as_ref()?;
        let Generation::Scroll { direction, .. } = state.generation(&self.game)? else {
            return None;
        };
        let extent = direction.extent(&self.game.rooms[&self.room]);
        Some((*direction, extent))
    }

    pub(super) fn scroll_focus(&self) -> Option<[f32; 2]> {
        let (direction, extent) = self.scroll_geometry()?;
        let room = &self.game.rooms[&self.room];
        let mut focus = [room.cols as f32 * room.size / 2., room.height / 2.];
        focus[direction.axis()] = direction.position(self.run_room.as_ref()?.cursor, extent);
        Some(focus)
    }

    pub(super) fn scroll_controls(&mut self, inputs: &[Input; 4]) -> Option<Result<(), String>> {
        let run = self.run_room.as_ref().filter(|run| run.finished)?;
        let root = run.root.clone();
        let scripted_seed = run.scripted_seed;
        let retry = inputs
            .iter()
            .zip(self.inputs)
            .any(|(now, before)| (now.a && !before.a) || (now.menu && !before.menu));
        self.inputs = *inputs;
        Some(if !retry {
            Ok(())
        } else if let Some(seed) = scripted_seed {
            self.start_new_run(&root, seed, Some(inputs))
        } else {
            self.reset_to(&root)
        })
    }

    pub(super) fn step_scroll(&mut self, inputs: &[Input; 4]) -> Option<Result<(), String>> {
        let (direction, extent) = self.scroll_geometry()?;
        let state = self.run_room.as_ref()?;
        let Generation::Scroll { speed, .. } = state.generation(&self.game)? else {
            return None;
        };
        let speed = state.speed.unwrap_or(f32::from(*speed));
        if speed == 0. {
            return Some(Ok(()));
        }
        let axis = direction.axis();
        let leader = self
            .scene_actors()
            .filter(|actor| actor.active() && actor.player.is_some())
            .map(|actor| direction.position(actor.p[axis], extent))
            .max_by(f32::total_cmp);
        let viewport = self.camera_viewport();
        let mut next = state.clone();
        next.cursor = (next.cursor + speed / 60.)
            .max(leader.unwrap_or(0.))
            .min(extent + 64.);
        self.room_settings.scroll_distance =
            Some(next.index as f64 * f64::from(extent) + f64::from(next.cursor));
        let side = 1 - axis;
        let [left, top, width, height] = viewport;
        let transverse_from = [left, top][side] as f32;
        let transverse_to = transverse_from + [width, height][side] as f32;
        let out = self.scene_actors().any(|actor| {
            actor.active()
                && actor.player.is_some()
                && (actor.p[side] < transverse_from - 32. || actor.p[side] > transverse_to + 32.)
        });
        let fallen = self.scene_actors().any(|actor| {
            actor.active()
                && actor.player.is_some()
                && direction.position(actor.p[axis], extent) + viewport[axis + 2] as f32 / 2. + 16.
                    < next.cursor
        });
        if fallen || out {
            next.finished = true;
            next.cursor = next.cursor.min(extent);
            self.room_settings.scroll_distance =
                Some(next.index as f64 * f64::from(extent) + f64::from(next.cursor));
            self.dialog.clear();
            self.dialog.push_back((
                format!(
                    "Run ended at {} px. Press A to retry.",
                    self.room_settings.scroll_distance.unwrap_or(0.).round()
                ),
                None,
            ));
            self.run_room = Some(next);
            return Some(Ok(()));
        }
        if next.cursor < extent {
            self.run_room = Some(next);
            return Some(Ok(()));
        }
        next.index += 1;
        next.cursor -= extent;
        let offset = -direction.sign() * extent;
        let delta = if axis == 0 {
            [offset, 0.]
        } else {
            [0., offset]
        };
        Some(self.enter_generated(next, Entry::Scroll(delta), inputs))
    }
}

#[derive(Clone, Copy)]
pub(super) enum Entry {
    Dungeon { side: usize, along: f32 },
    Scroll([f32; 2]),
}

impl Entry {
    pub(super) fn arrival(
        self,
        player: [f32; 2],
        bounds: [f32; 4],
        width: f32,
        height: f32,
    ) -> Vec2 {
        match self {
            Self::Scroll([x, y]) => Vec2::new(player[0] + x, player[1] + y),
            Self::Dungeon { side, along } => match side {
                0 => Vec2::new(width - bounds[2] - 2., along),
                1 => Vec2::new(2. - bounds[0], along),
                2 => Vec2::new(along, height - bounds[3] - 2.),
                _ => Vec2::new(along, 2. - bounds[1]),
            },
        }
    }
}
