use super::*;
use serde::{Deserialize, Serialize};

const MAX_SAVE_BYTES: usize = 4 * 1024 * 1024;
const SAVE_HEADER: &[u8; 6] = b"GWSV\x00\x01";
fn keyboard_player() -> u8 { 1 }
fn is_zero(value: &u32) -> bool { *value == 0 }

pub(super) type WorldMemory = BTreeMap<String, BTreeMap<String, Record>>;
#[derive(Clone, Deserialize, Serialize)]
pub(super) struct Record {
    pub xy: [f32; 2],
    pub motion: [f32; 2],
    pub health: f32,
    pub locals: BTreeMap<String, String>,
    pub animation: String,
    pub facing: f32,
}
pub(super) fn variables(source: &BTreeMap<String, String>) -> Result<vm::Variables, String> {
    let mut globals = vm::Variables::default();
    for (name, value) in source {
        let value = if name.starts_with("text.") {
            if value.len() > 4096 {
                return Err("Saved string exceeds 4096 bytes".into());
            }
            vm::Value::Text(Rc::from(value.as_str()))
        } else if name.starts_with("bool.") {
            match value.as_str() {
                "0" => vm::Value::Small(0),
                "1" => vm::Value::Small(1),
                _ => return Err("Invalid saved boolean".into()),
            }
        } else if name.starts_with("real.") {
            let real = value
                .parse::<f64>()
                .ok()
                .filter(|value| value.is_finite())
                .ok_or("Invalid saved real")?;
            vm::Value::Real(real)
        } else if let Ok(v) = value.parse::<i64>() {
            vm::Value::Small(v)
        } else {
            if value.len() > 2468 {
                return Err("Invalid saved integer".into());
            }
            let big = value
                .parse::<num_bigint::BigInt>()
                .map_err(|_| "Invalid saved integer")?;
            if big.bits() > 8192 {
                return Err("Invalid saved integer".into());
            }
            vm::Value::Large(Rc::new(big))
        };
        globals.insert(name.as_str().into(), value);
    }
    Ok(globals)
}
impl Runtime {
    pub(super) fn room_memory(&self) -> BTreeMap<String, Record> {
        let mut records = self.memory.get(&self.room_key()).cloned().unwrap_or_default();
        for a in self.actors.values() {
            if let Some(key) = &a.persistence {
                records.insert(
                    key.clone(),
                    Record {
                        xy: [a.p.x, a.p.y],
                        motion: [a.v.x, a.v.y],
                        health: a.health,
                        locals: a
                            .variables
                            .iter()
                            .map(|(k, v)| (k.to_string(), v.to_string()))
                            .collect(),
                        animation: a.animation.clone(),
                        facing: a.facing,
                    },
                );
            }
        }
        records
    }
}
#[derive(Deserialize, Serialize)]
struct Scene {
    room: String,
    #[serde(default)]
    room_entry: u32,
    tick: u64,
    next: u32,
    inputs: [u8; 4],
    #[serde(default = "keyboard_player")]
    reported_players: u8,
    actors: Vec<SavedActor>,
    gates: Vec<Option<u32>>,
    starts: Vec<u32>,
    #[serde(default, skip_serializing_if = "std::collections::VecDeque::is_empty")]
    broadcasts: std::collections::VecDeque<Broadcast>,
    #[serde(default, skip_serializing_if = "std::collections::VecDeque::is_empty")]
    event_deliveries: std::collections::VecDeque<EventDelivery>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    resume_cursor: Option<(u32, String)>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    tick_cursor: Option<u32>,
    #[serde(default)]
    entry_removed: std::collections::BTreeSet<String>,
    pending: VecDeque<(u32, Spawn)>,
    #[serde(default)]
    particles: particles::Particles,
    menu: Option<Menu>,
    dialog: std::collections::VecDeque<(String, Option<u32>)>,
    camera_actor: Option<u32>,
    group_camera: bool,
    camera_slot: usize,
    camera_point: Option<[f32; 2]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    camera_follow_y: Option<(u32, f32)>,
    #[serde(default, skip_serializing_if = "RoomSettings::is_default")]
    room_settings: RoomSettings,
    #[serde(default, skip_serializing_if = "GameSettings::is_default")]
    game_settings: GameSettings,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    shapes: Vec<drawing::Shape>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    hud_font: String,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    hud_text: BTreeMap<String, HudText>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    game_hud_text: BTreeMap<String, HudText>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    background_sprites: BTreeMap<String, LayerSprite>,
    icons: BTreeMap<String, [i32; 2]>,
    bars: BTreeMap<String, [i32; 2]>,
    solids: usize,
    layout: String,
}

#[derive(Deserialize, Serialize)]
struct SavedActor {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    tile_mark: Option<model::TileMark>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    hidden: bool,
    #[serde(default)]
    created_at: u64,
    #[serde(default)]
    origin: Option<Spawn>,
    id: u32,
    name: Option<String>,
    sprite: Option<String>,
    tile: Option<Clip>,
    physics: Physics,
    spawn: [f32; 2],
    xy: [f32; 2],
    velocity: [f32; 2],
    angles: [f32; 2],
    dimensions: [f32; 2],
    facing: f32,
    #[serde(default)]
    visual_flip_x: bool,
    #[serde(default)]
    visual_flip_y: bool,
    #[serde(default)]
    visual_rotation: f32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    shadow: Option<SpriteShadow>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    health_bar: Option<HealthBarStyle>,
    aim: [f32; 2],
    player: Option<usize>,
    team: i32,
    layer: i32,
    health: f32,
    animation: String,
    animation_start: u64,
    animation_once: bool,
    animation_finished: bool,
    components: Vec<String>,
    standard_movement: bool,
    tick_gravity: Option<f32>,
    persistence: Option<String>,
    last_spawn: u32,
    #[serde(default, skip_serializing_if = "is_zero")]
    last_clone: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    clone_source: Option<u32>,
    answer: i64,
    item_count: u32,
    menu_choice: usize,
    menu_item: String,
    menu_id: String,
    dormant: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    always_active: Option<bool>,
    emitter: Option<particles::Emitter>,
    bullet: Option<Bullet>,
    locals: BTreeMap<String, String>,
    scripts: BTreeMap<String, vm::SavedMachine>,
    tick_script: Option<vm::SavedMachine>,
}

impl SavedActor {
    fn capture(actor: &Actor, world: &World) -> Self {
        Self {
            id: actor.id,
            tile_mark: actor.tile_mark.clone(),
            hidden: actor.hidden,
            created_at: actor.created_at,
            origin: actor.origin.clone(),
            name: actor.name.clone(),
            sprite: actor.sprite.clone(),
            tile: actor.tile.clone(),
            physics: actor.physics.clone(),
            spawn: [actor.spawn.x, actor.spawn.y],
            xy: [actor.p.x, actor.p.y],
            velocity: [actor.v.x, actor.v.y],
            dimensions: [actor.width, actor.height],
            angles: actor.body.map_or([0.0; 2], |body| {
                let body = world.body(body);
                [body.rotation().angle(), body.angvel()]
            }),
            facing: actor.facing,
            visual_flip_x: actor.visual_flip_x,
            visual_flip_y: actor.visual_flip_y,
            visual_rotation: actor.visual_rotation,
            shadow: actor.shadow,
            health_bar: actor.health_bar,
            aim: [actor.aim.x, actor.aim.y],
            player: actor.player,
            team: actor.team,
            layer: actor.layer,
            health: actor.health,
            animation: actor.animation.clone(),
            animation_start: actor.animation_start,
            animation_once: actor.animation_once,
            animation_finished: actor.animation_finished,
            components: actor.components.clone(),
            standard_movement: actor.standard_movement,
            tick_gravity: actor.tick_gravity,
            persistence: actor.persistence.clone(),
            last_spawn: actor.last_spawn,
            last_clone: actor.last_clone,
            clone_source: actor.clone_source,
            answer: actor.answer,
            item_count: actor.item_count,
            menu_choice: actor.menu_choice,
            menu_item: actor.menu_item.clone(),
            menu_id: actor.menu_id.clone(),
            dormant: actor.dormant,
            always_active: actor.always_active,
            emitter: actor.emitter,
            bullet: actor.bullet.clone(),
            locals: actor
                .variables
                .iter()
                .map(|(key, value)| (key.to_string(), value.to_string()))
                .collect(),
            scripts: actor
                .scripts
                .iter()
                .map(|(event, machine)| (event.clone(), machine.save()))
                .collect(),
            tick_script: actor.tick_script.as_ref().map(vm::Machine::save),
        }
    }

    fn restore(self, runtime: &mut Runtime) -> Result<(), String> {
        runtime.next = self.id;
        let p = Vec2::new(self.xy[0], self.xy[1]);
        let id = runtime.add(
            self.sprite,
            self.tile,
            self.physics,
            p,
            (self.dimensions[0], self.dimensions[1]),
            (self.layer, self.player),
        );
        let actor = runtime.actors.get_mut(&id).unwrap();
        actor.tile_mark = self.tile_mark;
        if actor.tile_mark.is_some() {
            runtime.tile_entities.insert(id);
        }
        actor.hidden = self.hidden;
        actor.created_at = self.created_at;
        if let Some(name) = &self.name {
            runtime.named_entities.insert(name.clone(), id);
        }
        if self.bullet.is_some() {
            runtime.entity_ids.remove(&id);
        }
        actor.name = self.name;
        actor.origin = self.origin;
        actor.spawn = Vec2::new(self.spawn[0], self.spawn[1]);
        actor.velocity(
            &mut runtime.world,
            Vec2::new(self.velocity[0], self.velocity[1]),
        );
        if let Some(body) = actor.body {
            runtime.world.transform(body, p, self.angles[0]);
            let body = runtime.world.body_mut(body);
            body.set_angvel(self.angles[1], true);
            body.set_enabled(!self.dormant);
        }
        actor.facing = self.facing;
        actor.visual_flip_x = self.visual_flip_x;
        actor.visual_flip_y = self.visual_flip_y;
        actor.visual_rotation = self.visual_rotation;
        actor.shadow = self.shadow;
        actor.health_bar = self.health_bar;
        actor.aim = Vec2::new(self.aim[0], self.aim[1]);
        actor.team = self.team;
        actor.health = self.health;
        actor.animation = self.animation;
        actor.animation_start = self.animation_start;
        actor.animation_once = self.animation_once;
        actor.animation_finished = self.animation_finished;
        actor.components = self.components;
        actor.standard_movement = self.standard_movement;
        actor.tick_gravity = self.tick_gravity;
        actor.persistence = self.persistence;
        actor.last_spawn = self.last_spawn;
        actor.last_clone = self.last_clone;
        actor.clone_source = self.clone_source;
        actor.answer = self.answer;
        actor.item_count = self.item_count;
        actor.menu_choice = self.menu_choice;
        actor.menu_item = self.menu_item;
        actor.menu_id = self.menu_id;
        actor.dormant = self.dormant;
        actor.always_active = self.always_active;
        actor.emitter = self.emitter;
        actor.bullet = self.bullet;
        actor.variables.replace_from(variables(&self.locals)?);
        if let Some(programs) = actor
            .sprite
            .as_ref()
            .and_then(|name| runtime.programs.get(name))
        {
            actor.scripts = self
                .scripts
                .into_iter()
                .filter_map(|(event, saved)| {
                    vm::Machine::restore(programs.get(&event)?.clone(), saved)
                        .map(|machine| (event, machine))
                })
                .collect();
            actor.tick_script = self
                .tick_script
                .and_then(|saved| vm::Machine::restore(programs.get("tick")?.clone(), saved));
        }
        Ok(())
    }
}

impl Scene {
    fn capture(runtime: &Runtime) -> Self {
        Self {
            room: runtime.room.clone(),
            room_entry: runtime.room_entry,
            tick: runtime.tick,
            next: runtime.next,
            inputs: runtime.inputs.map(Input::bits),
            reported_players: runtime.reported_players,
            actors: runtime
                .actors
                .values()
                .filter(|actor| !runtime.static_ids.contains(&actor.id))
                .map(|actor| SavedActor::capture(actor, &runtime.world))
                .collect(),
            gates: runtime.gates.iter().map(|(_, id)| *id).collect(),
            starts: runtime.pending_start.iter().copied().filter(|id| runtime.actors.contains_key(id)).collect(),
            broadcasts: runtime.broadcasts.clone(),
            event_deliveries: runtime.event_deliveries.clone(),
            resume_cursor: runtime.resume_cursor.clone(),
            tick_cursor: runtime.tick_cursor,
            entry_removed: runtime.entry_removed.iter().cloned().collect(),
            pending: runtime.pending_instances.clone(),
            particles: runtime.particles.clone(),
            menu: runtime.menu.clone(),
            dialog: runtime.dialog.clone(),
            camera_actor: runtime.camera_actor,
            group_camera: runtime.group_camera,
            camera_slot: runtime.camera_slot,
            camera_point: runtime.camera_point,
            camera_follow_y: runtime.camera_follow_y,
            room_settings: runtime.room_settings.clone(),
            game_settings: runtime.game_settings.clone(),
            shapes: runtime.shapes.clone(),
            hud_font: runtime.hud_font.clone(),
            hud_text: runtime.hud_text.clone(),
            game_hud_text: runtime.game_hud_text.clone(),
            background_sprites: runtime.background_sprites.clone(),
            icons: runtime.icons.clone(),
            bars: runtime.bars.clone(),
            solids: runtime.static_ids.len(),
            layout: runtime.game.rooms[&runtime.room].layout_key.clone(),
        }
    }

    fn compatible(&self, runtime: &Runtime, room: &Room, run: Option<&room_style::RunRoom>, seed: u32) -> bool {
        self.solids == room.solids.len() + room.loop_solids(&self.room).count()
            && self.layout == room.layout_key
            && self.gates.len()
                == room
                    .entities
                    .iter()
                    .filter(|spawn| spawn.is_gated() && !(spawn.player.is_some() && run.is_some_and(|run| run.index != 0)))
                    .filter(|spawn| spawn.encounter.is_empty() || room_style::resolve_encounter((*spawn).clone(), &self.room, run, seed).is_some())
                    .count()
            && self.actors.iter().all(|actor| {
                actor
                    .sprite
                    .as_ref()
                    .is_none_or(|id| runtime.game.sprites.contains_key(id))
            })
    }

    fn validate(&self) -> Result<(), String> {
        let ids: HashSet<_> = self.actors.iter().map(|actor| actor.id).collect();
        if ids.len() != self.actors.len()
            || self.next == u32::MAX
            || self.tick > u64::MAX / 2000
            || self.solid_id_in_scene()
            || !self.particles.valid_save()
            || self.camera_slot > 3
            || self.camera_follow_y.is_some_and(|(_, y)| !y.is_finite())
            || !self.room_settings.valid()
            || !self.game_settings.valid()
            || self.shapes.len() > drawing::LIMIT || self.shapes.iter().any(|shape| !shape.valid())
            || self.pending.len() > MAX_QUEUED_SPAWNS
            || self.broadcasts.len() > MAX_BROADCASTS
            || self.event_deliveries.len() > MAX_EVENT_DELIVERIES
            || self
                .broadcasts
                .iter()
                .chain(
                    self.event_deliveries
                        .iter()
                        .map(|delivery| &delivery.signal),
                )
                .any(|signal| signal.name.len() > 64)
            || self.dialog.len() > 32
            || self.hud_font.len() > 64
            || self.hud_text.len() > 64
            || self.game_hud_text.len() > 64
            || !valid_layer_sprites(&self.background_sprites)
            || self.hud_text.iter().chain(&self.game_hud_text).any(|(label, text)| {
                label.len() > 96
                    || text.value.len() > 4096
                    || text.typing.as_ref().is_some_and(|typing| {
                        typing.text.len() > 4096 || typing.started > self.tick || !(1..=600).contains(&typing.rate)
                    })
                    || text.font.len() > 64
                    || text.offset.iter().any(|n| !(-4096..=4096).contains(n))
            })
            || self
                .camera_point
                .is_some_and(|xy| xy.iter().any(|n| !n.is_finite() || n.abs() > 100_000.))
            || self.menu.as_ref().is_some_and(|menu| {
                !ids.contains(&menu.owner)
                    || menu.options.is_empty()
                    || menu.options.len() > 256
                    || menu.selected >= menu.options.len()
            })
        {
            return Err("Invalid saved room state".into());
        }
        for actor in &self.actors {
            if actor.animation_start > self.tick || actor.created_at > self.tick
                || actor.clone_source.is_some_and(|source| source == 0 || source >= actor.id
                    || actor.origin.is_some() || actor.name.is_some() || actor.persistence.is_some()
                    || actor.bullet.is_some() || actor.sprite.as_deref().is_none_or(|sprite| sprite.starts_with('@')))
                || actor.player.is_some_and(|p| p > 3)
                || actor
                    .xy
                    .iter()
                    .chain(&actor.spawn)
                    .chain(&actor.velocity)
                    .chain(&actor.angles)
                    .chain(&actor.aim)
                    .any(|n| !n.is_finite() || n.abs() > 100_000.)
                || actor.dimensions.iter().any(|n| !(1.0..=8192.0).contains(n))
                || !actor.health.is_finite()
                || !actor.facing.is_finite()
                || !actor.visual_rotation.is_finite()
                || actor
                    .shadow
                    .is_some_and(|shadow| !(1..=100).contains(&shadow.opacity))
                || actor
                    .health_bar
                    .is_some_and(|bar| bar.fill > 0xffffff || bar.track > 0xffffff)
                || actor
                    .emitter
                    .is_some_and(|emitter| emitter.phase >= 60 || emitter.rate > 240)
                || actor.physics.mass.is_some_and(|mass| mass <= 0.0)
                || actor.physics.density <= 0.0
                || actor.physics.density > 100_000.0
            {
                return Err("Invalid saved actor state".into());
            }
            variables(&actor.locals)?;
        }
        Ok(())
    }

    fn solid_id_in_scene(&self) -> bool {
        self.actors
            .iter()
            .any(|actor| {
                if actor.id == 0 { return actor.sprite.as_deref() != Some(GAME_SCRIPT) || actor.player.is_some(); }
                actor.id <= self.solids as u32 || actor.id >= self.next || actor.sprite.as_deref() == Some(GAME_SCRIPT)
            })
    }

    fn restore(self, runtime: &mut Runtime) -> Result<(), String> {
        let discard: Vec<_> = runtime
            .actors
            .keys()
            .filter(|id| !runtime.static_ids.contains(id) && (**id != 0 || self.actors.iter().any(|actor| actor.id == 0)))
            .copied()
            .collect();
        for id in discard {
            if let Some(body) = runtime
                .remove_entity_record(id)
                .and_then(|actor| actor.body)
            {
                runtime.world.remove(body);
            }
        }
        runtime.tick = self.tick;
        runtime.room_entry = self.room_entry;
        for actor in self.actors {
            actor.restore(runtime)?;
        }
        runtime.next = self.next;
        runtime.inputs = self.inputs.map(Input::from_bits);
        runtime.reported_players = self.reported_players & 15;
        runtime.pending_start = self.starts;
        for id in &runtime.pending_start {
            if let Some(actor) = runtime.actors.get_mut(id) && actor.clone_source.is_some() {
                actor.clone_pending = true;
                if let Some(body) = actor.body {
                    runtime.world.set_body_enabled(body, false);
                }
            }
        }
        runtime.broadcasts = self.broadcasts;
        runtime.event_deliveries = self.event_deliveries;
        runtime.resume_cursor = self.resume_cursor;
        runtime.tick_cursor = self.tick_cursor;
        runtime.entry_removed = self.entry_removed.into_iter().collect();
        runtime.pending_instances = self.pending;
        for ((_, current), saved) in runtime.gates.iter_mut().zip(self.gates) {
            *current = saved;
        }
        runtime.camera_actor = self.camera_actor;
        runtime.group_camera = self.group_camera;
        runtime.camera_slot = self.camera_slot;
        runtime.camera_point = self.camera_point;
        runtime.camera_follow_y = self.camera_follow_y;
        runtime.room_settings = self.room_settings;
        for exit in &mut runtime.room_settings.exit_overrides {
            if exit.as_ref().is_some_and(|id| !runtime.game.rooms.contains_key(id)) {
                *exit = None;
            }
        }
        runtime.apply_room_border();
        runtime.shapes = self.shapes;
        runtime.game_settings = self.game_settings;
        if runtime.room_settings.gravity.is_some() {
            runtime.apply_room_gravity();
        }
        runtime.particles = self.particles;
        runtime.menu = self.menu;
        runtime.dialog = self.dialog;
        runtime.hud_font = self.hud_font;
        runtime.hud_text = self.hud_text;
        runtime.game_hud_text = self.game_hud_text;
        runtime.background_sprites = self.background_sprites;
        runtime.icons = self.icons;
        runtime.bars = self.bars;
        runtime.contacts.events.clear();
        Ok(())
    }
}

#[derive(Deserialize, Serialize)]
struct Save {
    #[serde(default)]
    respawns: BTreeMap<String, Vec<PendingRespawn>>,
    #[serde(default)]
    visited: std::collections::BTreeSet<String>,
    #[serde(default)]
    scene: Option<Scene>,
    #[serde(default)]
    memory: WorldMemory,
    version: u8,
    game: String,
    room: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    run_room: Option<room_style::RunRoom>,
    seed: u32,
    rng: u32,
    players: BTreeMap<usize, [f32; 2]>,
    globals: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "collections::Collections::is_empty")]
    collections: collections::Collections,
    flags: Vec<String>,
    #[serde(default)]
    personal: [BTreeMap<String, u32>; 4],
    inventory: BTreeMap<String, u32>,
    #[serde(default)]
    removed: BTreeMap<String, std::collections::BTreeSet<String>>,
    #[serde(default)]
    counters: BTreeMap<String, i32>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    hud_sprites: BTreeMap<String, LayerSprite>,
}

fn valid_layer_sprites(entries: &BTreeMap<String, LayerSprite>) -> bool {
    entries.len() <= 64 && entries.iter().all(|(label, sprite)| {
        label.len() <= 384 && sprite.sprite.len() <= 64 && (1..=8).contains(&sprite.scale)
            && (0.0..=1.0).contains(&sprite.parallax)
            && sprite.offset.iter().all(|value| (-4096..=4096).contains(value))
    })
}

impl Save {
    fn decode(data: &[u8]) -> Result<Self, String> {
        if data.len() > MAX_SAVE_BYTES {
            return Err("Save is too large".into());
        }
        let mut payload = data.strip_prefix(SAVE_HEADER).ok_or("Unsupported GameWaffle save version")?;
        let state = ciborium::from_reader(&mut payload).map_err(|error| error.to_string())?;
        if !payload.is_empty() {
            return Err("Unexpected data after save".into());
        }
        Ok(state)
    }
}

#[wasm_bindgen]
impl Runtime {
    pub fn set_seed(&mut self, seed: u32) {
        self.seed = seed.max(1);
        self.rng = self.seed;
    }
    pub fn save_game(&self) -> Result<Vec<u8>, String> {
        let mut memory = self.memory.clone();
        memory.insert(self.room_key(), self.room_memory());
        let mut flags: Vec<_> = self.game_properties.flags.keys().map(ToString::to_string).collect();
        flags.sort_unstable();
        let state = Save {
            respawns: self.respawns.clone(),
            visited: self.visited.clone(),
            scene: Some(Scene::capture(self)),
            memory,
            version: 1,
            game: self.game.id.clone(),
            room: self.room.clone(),
            run_room: self.run_room.clone(),
            seed: self.seed,
            rng: self.rng,
            players: self
                .actors
                .values()
                .filter_map(|a| Some((a.player?, [a.p.x, a.p.y])))
                .collect(),
            globals: self
                .game_properties.globals
                .iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect(),
            collections: self.game_properties.collections.clone(),
            flags,
            personal: self.game_properties.player_items.clone(),
            inventory: self.inventory.clone(),
            removed: self.removed.clone(),
            counters: self.counters.clone(),
            hud_sprites: self.hud_sprites.clone(),
        };
        let mut save = SAVE_HEADER.to_vec();
        ciborium::into_writer(&state, &mut save).map_err(|error| error.to_string())?;
        if save.len() > MAX_SAVE_BYTES {
            return Err("Save is too large".into());
        }
        Ok(save)
    }
    pub fn load_game(&mut self, data: &[u8]) -> Result<(), String> {
        self.load_state(Save::decode(data)?)
    }
}

impl Runtime {
    fn load_state(&mut self, mut state: Save) -> Result<(), String> {
        if state.version != 1
            || state.game != self.game.id
            || !self.game.rooms.contains_key(&state.room)
            || state.globals.len() > 4096
            || state.flags.len() > 4096
            || state.inventory.len() > 1024
            || !valid_layer_sprites(&state.hud_sprites)
            || state
                .players
                .iter()
                .any(|(p, xy)| *p > 3 || xy.iter().any(|x| !x.is_finite() || x.abs() > 65536.))
        {
            return Err("Invalid save for this game".into());
        }
        let globals = variables(&state.globals)?;
        let collections = if state.collections.is_empty() {
            collections::Collections::new(&self.game.collections)?
        } else {
            if !state.collections.valid(&self.game.collections) {
                return Err("Invalid saved collections".into());
            }
            state.collections.measure();
            state.collections
        };
        for room in state.memory.values() {
            for record in room.values() {
                if record
                    .xy
                    .iter()
                    .chain(record.motion.iter())
                    .any(|n| !n.is_finite() || n.abs() > 100000.)
                    || !record.health.is_finite()
                {
                    return Err("Invalid saved actor".into());
                }
                variables(&record.locals)?;
            }
        }
        if let Some(run) = state.run_room.as_mut() { run.prepare(&self.game); }
        if state.run_room.as_ref().is_some_and(|run| run.target(&self.game) != Some(state.room.as_str())) {
            return Err("The saved generated room does not match this project".into());
        }
        let scene = state.scene.take().filter(|scene| {
            scene.room == state.room
                && scene.compatible(self, &self.game.rooms[&state.room], state.run_room.as_ref(), state.seed.max(1))
                && state.players.iter().all(|(slot, xy)| {
                    scene
                        .actors
                        .iter()
                        .any(|actor| actor.player == Some(*slot) && actor.xy == *xy)
                })
        });
        if let Some(scene) = &scene {
            scene.validate()?;
        }
        if state.respawns.values().any(|queue| {
            queue.iter().any(|entry| {
                    entry
                        .spawn
                        .sprite
                        .as_ref()
                        .is_none_or(|sprite| !self.game.sprites.contains_key(sprite))
                })
        }) {
            return Err("Invalid saved respawn queue".into());
        }
        self.respawns = state.respawns;
        self.actors.clear();
        self.visited = state
            .visited
            .into_iter()
            .filter(|room| self.game.rooms.contains_key(room))
            .collect();
        self.memory = state.memory;
        self.game_properties.collections = collections;
        self.game_properties.globals.replace_from(globals);
        self.game_properties.flags.replace_from(state.flags.into_iter().map(|n| (n.into(), 1.into())).collect());
        self.game_properties.player_items = state.personal;
        self.inventory = state.inventory;
        self.removed = state.removed;
        self.seed = state.seed.max(1);
        self.rng = state.rng.max(1);
        self.inputs = Default::default();
        self.transition = None;
        self.run_transition = None;
        self.tick = 0;
        self.sounds.clear();
        self.clear_hud();
        self.shapes.clear();
        self.run_room = None;
        self.load_instance(&state.room, state.run_room)?;
        self.counters = state.counters;
        self.restored = true;
        if let Some(scene) = scene {
            scene.restore(self)?;
        } else {
            self.pending_start.clear();
            for actor in self.actors.values_mut() {
                if let Some(pos) = actor.player.and_then(|p| state.players.get(&p)) {
                    actor.teleport(&mut self.world, Vec2::new(pos[0], pos[1]));
                }
            }
        }
        self.hud_sprites = state.hud_sprites;
        for sprite in self.hud_sprites.values_mut() {
            sprite.started = sprite.started.min(self.tick);
        }
        Ok(())
    }
}

struct RoomEdge {
    side: &'static str,
    offset: f32,
    adjacent: bool,
    normal_override: bool,
    preview: Option<[f32; 2]>,
}

impl RoomEdge {
    fn arrival(&self, position: [f32; 2], width: f32, height: f32, bounds: [f32; 4]) -> Vec2 {
        let [x, y] = position;
        if let Some([old_width, old_height]) = self.preview {
            return Vec2::new(
                (x + match self.side {
                    "left" => width, "right" => -old_width, _ => -self.offset,
                }).clamp(0., width - 0.01),
                (y + match self.side {
                    "up" => height, "down" => -old_height, _ => -self.offset,
                }).clamp(0., height - 0.01),
            );
        }
        let horizontal = matches!(self.side, "left" | "right");
        Vec2::new(
            entry_axis(x - if horizontal { 0. } else { self.offset }, width, bounds[0], bounds[2],
                horizontal.then_some(self.side == "left")),
            entry_axis(y - if horizontal { self.offset } else { 0. }, height, bounds[1], bounds[3],
                (!horizontal).then_some(self.side == "up")),
        )
    }
}

fn entry_axis(position: f32, extent: f32, min: f32, max: f32, far: Option<bool>) -> f32 {
    let first = -min;
    let last = extent - max;
    if first > last {
        return extent / 2.;
    }
    match far {
        Some(false) => (first + 2.).min(last),
        Some(true) => (last - 2.).max(first),
        None => position.clamp(first, last),
    }
}

impl Runtime {
    pub(super) fn change_room(&mut self, id: &str, inputs: &[Input; 4]) -> Result<(), String> {
        self.enter_room(id, None, inputs)
    }

    fn enter_room(&mut self, id: &str, edge: Option<RoomEdge>, inputs: &[Input; 4]) -> Result<(), String> {
        self.enter_instance(id, edge, None, inputs)
    }

    pub(super) fn enter_generated(&mut self, run: room_style::RunRoom, entry: room_style::Entry, inputs: &[Input; 4]) -> Result<(), String> {
        let id = run.target(&self.game).ok_or("Unknown generated room")?.to_owned();
        self.enter_instance(&id, None, Some((run, entry)), inputs)
    }

    fn enter_instance(&mut self, id: &str, edge: Option<RoomEdge>, generated: Option<(room_style::RunRoom,room_style::Entry)>, inputs: &[Input; 4]) -> Result<(), String> {
        let adjacent = edge.as_ref().is_some_and(|edge| edge.adjacent);
        let entry = generated.as_ref().map(|(_, entry)| *entry);
        let normal_override = edge.as_ref().is_some_and(|edge| edge.normal_override);
        let carry = entry.is_some() || (self.game.carry_players && (id != self.room || normal_override));
        let incoming: BTreeMap<_, _> = self.actors.values().filter_map(|actor| {
            let slot = actor.player?;
            let connected = self.connected_players & (1 << slot) != 0;
            (adjacent || (carry && connected && actor.active()))
                .then(|| (slot, SavedActor::capture(actor, &self.world)))
        }).collect();

        if let Some((run, _)) = generated { self.load_instance(id, Some(run))?; }
        else { self.load(id)?; }
        let destination = &self.game.rooms[&self.room];
        if let Some(edge) = &edge {
            let [horizontal, vertical] = destination.loop_axes(&self.room);
            self.room_settings.loop_camera_entry = match edge.side {
                "right" if horizontal => Some([-1, 0]),
                "left" if horizontal => Some([1, 0]),
                "down" if vertical => Some([0, -1]),
                "up" if vertical => Some([0, 1]),
                _ => None,
            };
        }
        let width = destination.size * destination.cols as f32;
        let height = destination.height;
        for (slot, mut player) in incoming {
            if entry.is_some() {
                if let Some(id) = self.actors.values().find(|actor| actor.player == Some(slot)).map(|actor| actor.id)
                    && let Some(body) = self.remove_entity_record(id).and_then(|actor| actor.body)
                { self.world.remove(body); }
            }
            if let Some(actor) = self.actors.values_mut().find(|actor| actor.player == Some(slot)) {
                if adjacent {
                    let arrival = edge.as_ref().unwrap().arrival(player.xy, width, height, actor.collider_bounds);
                    actor.p = arrival;
                    actor.velocity(&mut self.world, Vec2::from_array(player.velocity));
                    if let Some(body) = actor.body {
                        self.world.transform(body, arrival, player.angles[0]);
                        self.world.body_mut(body).set_angvel(player.angles[1], true);
                    }
                    if actor.sprite == player.sprite {
                        // A second placement of the same player is an entry marker,
                        // not a fresh character whose init should overwrite motion.
                        self.pending_start.retain(|&id| id != actor.id);
                        actor.variables.replace_from(variables(&player.locals)?);
                        actor.standard_movement = player.standard_movement;
                        actor.tick_gravity = player.tick_gravity;
                        actor.physics.friction = player.physics.friction;
                        if let Some(body) = actor.body {
                            self.world.set_friction(body, player.physics.friction);
                        }
                        actor.animation = player.animation;
                        actor.animation_start = player.animation_start;
                        actor.animation_once = player.animation_once;
                        actor.animation_finished = player.animation_finished;
                        actor.facing = player.facing;
                        actor.aim = Vec2::from_array(player.aim);
                        actor.visual_flip_x = player.visual_flip_x;
                        actor.visual_flip_y = player.visual_flip_y;
                        actor.visual_rotation = player.visual_rotation;
                    }
                }
            } else if carry && self.connected_players & (1 << slot) != 0
                && player.sprite.is_some() && !player.dormant
            {
                let colliders = player.sprite.as_ref()
                    .and_then(|sprite| self.game.sprites.get(sprite))
                    .map_or(&[][..], |sprite| sprite.collider.as_slice());
                let [w, h] = player.dimensions;
                let bounds = physics::bounds(colliders, w, h);
                let arrival = if let Some(entry) = entry { entry.arrival(player.xy, bounds, width, height) }
                else { edge.as_ref().map_or_else(|| Vec2::new(
                    entry_axis(player.xy[0], width, bounds[0], bounds[2], None),
                    entry_axis(player.xy[1], height, bounds[1], bounds[3], None),
                ), |edge| edge.arrival(player.xy, width, height, bounds)) };
                if normal_override {
                    player.velocity = [0.; 2];
                    player.angles[1] = 0.;
                } else if matches!(entry, Some(room_style::Entry::Dungeon { .. })) {
                    player.velocity = [0.; 2];
                }

                player.id = self.next;
                player.spawn = arrival.to_array();
                player.xy = player.spawn;
                if let Some(origin) = &mut player.origin {
                    origin.x = arrival.x;
                    origin.y = arrival.y;
                    origin.player = Some(slot);
                    origin.conditions.clear();
                    origin.blocker = None;
                    origin.spawn_when_connected = false;
                }
                // Pending jobs may hold actor IDs from the previous room.
                player.scripts.clear();
                player.tick_script = None;
                player.last_spawn = 0;
                player.last_clone = 0;
                player.clone_source = None;
                let actor_id = player.id;
                player.restore(self)?;
                self.pending_start.retain(|&id| id != actor_id);
            }
        }
        self.start_room(inputs);
        Ok(())
    }

    pub(super) fn active_exit<'a>(room: &'a model::Room, settings: &RoomSettings, edge: &str) -> Option<std::borrow::Cow<'a, model::Exit>> {
        use std::borrow::Cow;
        let authored = room.exits.get(edge);
        let side = room_style::side_index(edge)?;
        match &settings.exit_overrides[side] {
            None => authored.map(Cow::Borrowed),
            Some(target) => Some(Cow::Owned(model::Exit {
                targets: vec![target.clone()],
                mode: "fixed".into(),
                flag: None,
                when: true,
                adjacent: !settings.normal_exits[side],
                cross_through: true,
                seam_span: authored.filter(|exit| !settings.normal_exits[side] && exit.targets.first() == Some(target))
                    .and_then(|exit| exit.seam_span),
            })),
        }
    }

    pub(super) fn cross_exit(&mut self, inputs: &[Input; 4]) -> Result<(), String> {
        let room = &self.game.rooms[&self.room];
        if room.exits.is_empty() && self.room_settings.exit_overrides.iter().all(Option::is_none) {
            return Ok(());
        }
        let old_width = room.size * room.cols as f32;
        let old_height = room.height;
        let axes = room.loop_axes(&self.room);
        for actor in self.actors.values().filter(|a| a.player.is_some() && a.active()) {
            let input = inputs[actor.player.unwrap()];
            let [left, top, right, bottom] = actor.collider_bounds;
            let (x, y) = (actor.p.x, actor.p.y);
            let (width, height) = (right - left, bottom - top);
            let edges = [
                ("left", y, -x - left, width, input.left),
                ("right", y, x + right - old_width, width, input.right),
                ("up", x, -y - top, height, input.up),
                ("down", x, y + bottom - old_height, height, input.down),
            ];
            for (edge, along, penetration, extent, pressed) in edges {
                let Some(exit) = Self::active_exit(room, &self.room_settings, edge) else { continue };
                let preview = exit.adjacent && room.seams.contains_key(edge)
                    && matches!(exit, std::borrow::Cow::Borrowed(_));
                let horizontal = matches!(edge, "left" | "right");
                let seamless_loop = axes[usize::from(!horizontal)];
                let hit = if seamless_loop {
                    match edge { "left" => x < 0., "right" => x >= old_width,
                        "up" => y < 0., _ => y >= old_height }
                } else if preview || exit.cross_through || exit.seam_span.is_some() {
                    penetration >= 0.75 * extent
                } else {
                    // Older cartridges can have a solid border across an exit.
                    pressed && penetration >= -1.
                };
                if !hit || !exit.includes(along) || exit.targets.is_empty()
                    || exit.flag.as_ref().is_some_and(|flag| self.flag(flag) != exit.when)
                {
                    continue;
                }
                let key = match exit.mode.as_str() {
                    "save" => self.room.bytes().chain(edge.bytes())
                        .fold(self.seed, |h, b| (h ^ b as u32).wrapping_mul(16777619)),
                    "crossing" => Self::next_random_u32(&mut self.rng),
                    _ => 0,
                };
                let target = exit.targets[key as usize % exit.targets.len()].clone();
                let arrival = RoomEdge {
                    side: edge,
                    offset: exit.seam_span.map_or(0., |span| span[0] as f32),
                    adjacent: exit.adjacent,
                    normal_override: !exit.adjacent && matches!(exit, std::borrow::Cow::Owned(_)),
                    preview: preview.then_some([old_width, old_height]),
                };
                if target == self.room && !arrival.normal_override {
                    // A loop is a wrap, not a new room visit. Keep scripts and HUD state running.
                    let id = actor.id;
                    let position = if seamless_loop {
                        if horizontal { Vec2::new(x.rem_euclid(old_width), y) }
                        else { Vec2::new(x, y.rem_euclid(old_height)) }
                    } else { arrival.arrival([x, y], old_width, old_height, actor.collider_bounds) };
                    let actor = self.actors.get_mut(&id).expect("Crossing player is present");
                    actor.wrap_position(&mut self.world, position);
                    if seamless_loop && self.room_settings.loop_camera_entry.is_some_and(|entry| entry[usize::from(!horizontal)] != 0) {
                        self.room_settings.loop_camera_entry = None;
                    }
                    return Ok(());
                }
                return self.enter_room(&target, Some(arrival), inputs);
            }
        }
        Ok(())
    }
}

#[cfg(feature = "rollback")]
#[derive(Deserialize, Serialize)]
struct RollbackActor {
    id: u32,
    body: Option<Body>,
    collider_frame: Option<String>,
    bounds: [f32; 4],
}

#[cfg(feature = "rollback")]
#[derive(Deserialize, Serialize)]
struct Rollback<W, C> {
    version: u8,
    room: String,
    layout: String,
    tick: u64,
    world: W,
    actors: Vec<RollbackActor>,
    touching: physics::ContactPairs,
    prior_buttons: [u8; 4],
    view_size: [u32; 2],
    restored: bool,
    gates_dirty: bool,
    checkpoint: Option<C>,
    checkpoint_requested: bool,
    transition: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    run_transition: Option<room_style::RunTransition>,
    retry: bool,
}

#[cfg(feature = "rollback")]
impl Runtime {
    /// Write the Rapier state used by rollback alongside the portable game save.
    pub fn save_rollback(&self) -> Result<Vec<u8>, String> {
        let state = Rollback {
            version: 1,
            room: self.room.clone(),
            layout: self.game.rooms[&self.room].layout_key.clone(),
            tick: self.tick,
            world: &self.world,
            actors: self
                .actors
                .values()
                .map(|actor| RollbackActor {
                    id: actor.id,
                    body: actor.body,
                    collider_frame: actor.collider_frame.clone(),
                    bounds: actor.collider_bounds,
                })
                .collect(),
            touching: self.contacts.pairs.clone(),
            prior_buttons: self.prior_buttons,
            view_size: self.view_size,
            restored: self.restored,
            gates_dirty: self.gates_dirty,
            checkpoint: self.checkpoint.as_deref().map(serde_bytes::Bytes::new),
            checkpoint_requested: self.checkpoint_requested,
            transition: self.transition.clone(),
            run_transition: self.run_transition.clone(),
            retry: self.retry,
        };
        let mut bytes = Vec::new();
        ciborium::into_writer(&state, &mut bytes).map_err(|error| error.to_string())?;
        Ok(miniz_oxide::deflate::compress_to_vec_zlib(&bytes, 1))
    }

    /// Restore solver contacts, rigid bodies and script scheduler state for an exact replay.
    pub fn load_rollback(&mut self, save: &[u8], physics: &[u8]) -> Result<(), String> {
        let bytes =
            miniz_oxide::inflate::decompress_to_vec_zlib_with_limit(physics, 64 * 1024 * 1024)
                .map_err(|_| "Invalid rollback data")?;
        let state: Rollback<World, serde_bytes::ByteBuf> =
            ciborium::from_reader(bytes.as_slice()).map_err(|error| error.to_string())?;
        let portable = Save::decode(save)?;
        let valid = state.version == 1
            && portable.room == state.room
            && self
                .game
                .rooms
                .get(&state.room)
                .is_some_and(|room| room.layout_key == state.layout)
            && portable
                .scene
                .as_ref()
                .is_some_and(|scene| scene.tick == state.tick)
            && state.view_size.iter().all(|n| (64..=512).contains(n))
            && state.actors.iter().all(|actor| {
                actor
                    .body
                    .is_none_or(|body| state.world.contains(body, actor.id))
                    && actor
                        .bounds
                        .iter()
                        .all(|n| n.is_finite() && n.abs() <= 16_384.)
            });
        if !valid {
            return Err("Rollback state does not match this cartridge".into());
        }
        self.load_state(portable)?;
        if self.actors.len() != state.actors.len()
            || self
                .actors
                .keys()
                .copied()
                .ne(state.actors.iter().map(|actor| actor.id))
        {
            return Err("Rollback entity list does not match the saved scene".into());
        }
        for record in state.actors {
            let actor = self.actors.get_mut(&record.id).unwrap();
            actor.body = record.body;
            actor.collider_bounds = record.bounds;
            actor.collider_frame = record.collider_frame;
        }
        self.world = state.world;
        self.contacts.pairs = state.touching;
        self.contacts.pairs.sort_and_deduplicate();
        self.prior_buttons = state.prior_buttons;
        self.view_size = state.view_size;
        self.restored = state.restored;
        self.gates_dirty = state.gates_dirty;
        self.checkpoint = state.checkpoint.map(serde_bytes::ByteBuf::into_vec);
        self.checkpoint_requested = state.checkpoint_requested;
        self.transition = state.transition;
        self.run_transition = state.run_transition;
        self.retry = state.retry;
        Ok(())
    }
}
