use ledges
use scenery
use platform_art

# A fixed pool of actors. Each updates at most one ledge per tick; the sprite
# stays rendered when a tick is late instead of disappearing with the draw list.
on start
  local.slot = entity.x - 4
  set_entity_visible(entity.id, false)
end

on tick
  local.index = global.nearby + local.slot
  local.limit = 112
  local.first = 1
  if flag.hard
    local.limit = global.hard_last
    local.first = math.max(1, local.limit - 39)
  end
  if not scenery.show_terrain() or local.index < local.first or local.index > local.limit
    set_entity_visible(entity.id, false)
    return
  end
  local.y = 120 + global.camera_height - ledges.altitude(local.index)
  if local.y < -16 or local.y >= 144
    set_entity_visible(entity.id, false)
    return
  end
  local.row = ledges.detail(local.index)
  local.x = ledges.left(local.row, global.frame)
  local.width = ledges.width(local.row)
  local.crack = ledges.remaining(local.index, global.frame)
  local_bool.broken = local.crack > 0 and (local.crack <= 125 or (local.crack < 150 and global.frame / 4 % 2 == 1))
  platform_art.pose(ledges.kind(local.row), local_bool.broken, local.width / 8, local.index % 2)
  set_position(local.x + local.width / 2, local.y + 2)
  set_entity_visible(entity.id, true)
  scenery.draw_shard(local.row, local.x, local.y, local.width)
end
