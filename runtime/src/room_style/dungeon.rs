use super::*;
use dungeon_map::Portal;
use std::borrow::Cow;

pub(crate) fn side_index(side: &str) -> Option<usize> {
    ["left", "right", "up", "down"]
        .iter()
        .position(|name| *name == side)
}

impl Runtime {
    pub(crate) fn has_dungeon_door(&self, side: usize) -> bool {
        self.dungeon_doors()
            .and_then(|doors| doors.get(side).copied().flatten())
            .is_some()
    }

    pub(super) fn scripted_door(&mut self, side: usize, inputs: &[Input; 4]) -> Result<(), String> {
        let Some(door) = self
            .dungeon_doors()
            .and_then(|doors| doors.get(side).copied().flatten())
        else {
            return Ok(());
        };
        let axis = usize::from(side < 2);
        let mut cross = [-f32::INFINITY, f32::INFINITY];
        for actor in self
            .scene_actors()
            .filter(|actor| actor.active() && actor.player.is_some())
        {
            cross[0] = cross[0].max(door.opening[0] - actor.collider_bounds[axis]);
            cross[1] = cross[1].min(door.opening[1] - actor.collider_bounds[axis + 2]);
        }
        if cross[0] > cross[1] {
            return Ok(());
        }
        let along =
            ((door.opening[0] + door.opening[1]) / 2.).clamp(cross[0], cross[1]) + door.offset;
        let mut run = self.run_room.as_ref().unwrap().clone();
        run.index = door.target as u64;
        self.enter_generated(run, Entry::Dungeon { side, along }, inputs)
    }

    fn dungeon_doors(&self) -> Option<[Option<Portal>; 4]> {
        let run = self.run_room.as_ref()?;
        run.dungeon.as_ref()?.links.get(run.index as usize).copied()
    }

    pub(crate) fn scene_shapes(&self) -> Cow<'_, [drawing::Shape]> {
        let Some(doors) = self.dungeon_doors() else {
            return Cow::Borrowed(&self.shapes);
        };
        let room = &self.game.rooms[&self.room];
        let (width, height) = (room.cols as f32 * room.size, room.height);
        let mut shapes = self.shapes.clone();
        for (side, portal) in doors.into_iter().enumerate() {
            let Some(Portal {
                opening: [start, end],
                ..
            }) = portal
            else {
                continue;
            };
            let length = end - start;
            let coords = match side {
                0 => [0., start, 3., length, 0., 0.],
                1 => [width - 3., start, 3., length, 0., 0.],
                2 => [start, 0., length, 3., 0., 0.],
                _ => [start, height - 3., length, 3., 0., 0.],
            };
            shapes.push(drawing::Shape {
                kind: drawing::Kind::Rect,
                coords,
                style: drawing::Style {
                    fill: 0x9bd8b9ff,
                    stroke: 0,
                    width: 0.,
                    ..drawing::Style::default()
                },
            });
        }
        Cow::Owned(shapes)
    }

    pub(crate) fn dungeon_exit(&mut self, inputs: &[Input; 4]) -> Option<Result<(), String>> {
        let doors = self.dungeon_doors()?;
        let room = &self.game.rooms[&self.room];
        let (width, height) = (room.cols as f32 * room.size, room.height);
        let automatic = self.run_room.as_ref()?.auto_doors.unwrap_or(true);
        let movement = self
            .scene_actors()
            .filter(|_| automatic)
            .filter(|actor| actor.active() && actor.player.is_some())
            .find_map(|actor| {
                let input = inputs[actor.player.unwrap()];
                let [left, top, right, bottom] = actor.collider_bounds;
                let x = actor.p.x;
                let y = actor.p.y;
                let conditions = [
                    (input.left && x + left <= 1., y, top, bottom),
                    (input.right && x + right >= width - 1., y, top, bottom),
                    (input.up && y + top <= 1., x, left, right),
                    (input.down && y + bottom >= height - 1., x, left, right),
                ];
                doors.into_iter().zip(conditions).enumerate().find_map(
                    |(side, (door, (hit, along, min, max)))| {
                        let door = door?;
                        let [start, end] = door.opening;
                        (hit && along + min >= start - 0.25 && along + max <= end + 0.25)
                            .then_some((door.target, side, along + door.offset))
                    },
                )
            });
        if let Some((target, side, along)) = movement {
            let mut next = self.run_room.as_ref().unwrap().clone();
            next.index = target as u64;
            return Some(self.enter_generated(next, Entry::Dungeon { side, along }, inputs));
        }
        // A template can have open borders in an ordinary room. A generated
        // dungeon still confines players to its connected doorways.
        let clamp = |p: f32, extent: f32, min: f32, max: f32| {
            if -min > extent - max {
                extent / 2.
            } else {
                p.clamp(-min, extent - max)
            }
        };
        for actor in self
            .actors
            .values_mut()
            .filter(|actor| actor.active() && actor.player.is_some())
        {
            let [left, top, right, bottom] = actor.collider_bounds;
            let p = Vec2::new(
                clamp(actor.p.x, width, left, right),
                clamp(actor.p.y, height, top, bottom),
            );
            if p != actor.p {
                actor.teleport(&mut self.world, p);
            }
        }
        Some(Ok(()))
    }
}
