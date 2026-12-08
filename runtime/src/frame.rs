use crate::{ActorView, Runtime, vm};
use serde::{Serialize, Serializer};
use std::collections::BTreeMap;

const ACTOR_STRIDE: usize = 44;

pub(crate) fn inspect(runtime: &Runtime, id: u32) -> Result<Vec<u8>, String> {
    #[derive(Serialize)]
    struct Entity<'a> {
        id: u32,
        name: Option<&'a str>,
    }

    #[derive(Serialize)]
    struct Inspection<'a> {
        room: &'a str,
        tick: u64,
        actor: u32,
        sprite: Option<&'a str>,
        entities: Vec<Entity<'a>>,
        globals: BTreeMap<&'a str, String>,
        locals: BTreeMap<&'a str, String>,
        flags: BTreeMap<&'a str, String>,
    }

    fn values(table: &vm::Variables) -> BTreeMap<&str, String> {
        table
            .iter()
            .map(|(key, value)| (key.as_ref(), value.to_string()))
            .collect()
    }

    let actor = runtime.actors.get(&id);
    let state = Inspection {
        room: &runtime.room,
        tick: runtime.tick,
        actor: id,
        sprite: actor.and_then(|actor| actor.sprite.as_deref()),
        entities: runtime
            .entity_ids
            .iter()
            .filter_map(|id| runtime.actors.get(id))
            .map(|actor| Entity {
                id: actor.id,
                name: actor.name.as_deref().or(actor.sprite.as_deref()),
            })
            .collect(),
        globals: values(&runtime.game_properties.globals),
        locals: actor.map_or_else(BTreeMap::new, |actor| values(&actor.variables)),
        flags: values(&runtime.game_properties.flags),
    };
    let mut bytes = Vec::new();
    ciborium::into_writer(&state, &mut bytes).map_err(|error| error.to_string())?;
    Ok(bytes)
}

pub(crate) fn hud_text<S: Serializer>(
    labels: &&BTreeMap<String, crate::HudText>,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    #[derive(Serialize)]
    struct Label<'a> {
        value: &'a str,
        font: &'a str,
        anchor: crate::HudAnchor,
        offset: [i32; 2],
        #[serde(skip_serializing_if = "Option::is_none")]
        color: Option<[u8; 3]>,
    }
    serializer.collect_map(labels.iter().map(|(name, text)| {
        (name, Label {
            value: &text.value,
            font: &text.font,
            anchor: text.anchor,
            offset: text.offset,
            color: text.color,
        })
    }))
}

pub(crate) fn actors<S: Serializer>(
    actors: &[ActorView<'_>],
    serializer: S,
) -> Result<S::Ok, S::Error> {
    #[derive(Serialize)]
    struct Packed<'a, 'view> {
        #[serde(with = "serde_bytes")]
        data: Vec<u8>,
        details: Details<'a, 'view>,
    }

    let mut data = Vec::with_capacity(actors.len() * ACTOR_STRIDE);
    for actor in actors {
        data.extend(actor.id.to_le_bytes());
        data.extend(actor.clone_source.unwrap_or(0).to_le_bytes());
        for value in [
            actor.x,
            actor.y,
            actor.width,
            actor.height,
            actor.angle,
            actor.facing,
            actor.health,
        ] {
            data.extend(value.to_le_bytes());
        }
        data.extend(actor.layer.to_le_bytes());
        let player = actor.player.map_or(0, |slot| slot as u32 + 1);
        data.extend((player << 1 | u32::from(actor.flip_y)).to_le_bytes());
    }
    Packed {
        data,
        details: Details(actors),
    }
    .serialize(serializer)
}

struct Details<'a, 'view>(&'a [ActorView<'view>]);

pub(crate) fn particles<S: Serializer>(
    batches: &[crate::particles::Batch],
    serializer: S,
) -> Result<S::Ok, S::Error> {
    #[derive(Serialize)]
    struct Batch<'a> {
        color: u32,
        size: u8,
        points: &'a serde_bytes::Bytes,
    }

    use serde::ser::SerializeSeq;
    let mut sequence = serializer.serialize_seq(Some(batches.len()))?;
    let mut points = Vec::new();
    for batch in batches {
        points.clear();
        points.reserve(batch.points.len() * 4);
        for &[x, y] in &batch.points {
            points.extend_from_slice(&x.to_le_bytes());
            points.extend_from_slice(&y.to_le_bytes());
        }
        sequence.serialize_element(&Batch {
            color: batch.color,
            size: batch.size,
            points: serde_bytes::Bytes::new(&points),
        })?;
    }
    sequence.end()
}

impl Serialize for Details<'_, '_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_seq(self.0.iter().map(|actor| {
            (
                actor.image,
                actor.name,
                actor.shadow.as_ref(),
                actor.health_bar.as_ref(),
            )
        }))
    }
}
