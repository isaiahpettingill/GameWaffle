use ledges

# Generate ahead of the duck. World drawing uses altitude relative to the
# camera, so an endless run does not need a larger room.
proc start()
  flag.hard = true
  global.ledge_cycle = 40
  global.ledge_offset = 114
  global.hard_height = 0
  global.hard_last = 0
  local.scroll = 0
  local.scroll_grace = 70
  array_set("ledge_height", ledges.slot(0), 0)
  array_set("ledge_detail", ledges.slot(0), ledges.pack(0, 20, 4, 0, 0))
  array_set("crumble_until", ledges.slot(0), 0)
end

proc generate()
  local.below = ledges.altitude(global.hard_last)
  local.row = ledges.detail(global.hard_last)
  local.tier = math.min(7, local.below / 450)
  local.rise = math.random_integer(24, 31) + local.tier
  if local.tier >= 3 and math.random_integer(0, 31) < local.tier * 2
    local.rise = math.random_integer(43, 46)
  end
  local.offset = math.random_integer(15, 30) + local.tier
  local.center = ledges.base_x(local.row) + ledges.width(local.row) / 2
  local.turn = 54 + 52 * math.random_integer(0, 1)
  local.center = math.clamp(local.center + local.offset * (2 * math.to_integer(local.center < local.turn) - 1), 36, 124)
  local.width = 5 + math.to_integer(local.tier < 3)
  local.kind = 0
  local.roll = math.random_integer(0, 31)
  if local.roll < local.tier * 3 + 3
    local.kind = 1
    if local.tier >= 3 and local.roll % 3 == 0
      local.kind = 2
    elif local.tier >= 2 and ledges.kind(local.row) == 0 and local.offset <= 29 and local.roll % 2 == 1
      local.kind = 3
    end
  end
  change global.hard_last by 1
  local.slot = ledges.slot(global.hard_last)
  array_set("ledge_height", local.slot, local.below + local.rise)
  array_set("ledge_detail", local.slot, ledges.pack(local.center - local.width * 4, local.width, local.kind, math.random_integer(0, 255), 0))
  array_set("crumble_until", local.slot, 0)
end

proc finish()
  global.best_height = math.max(global.best_height, global.hard_height)
  global.mode = 4
end

proc step()
  if global.hard_last < global.nearby + 12
    generate()
  end
  if local.scroll_grace > 0
    change local.scroll_grace by -1
  else
    change local.scroll by 24 + 12 * math.min(7, global.hard_height / 450)
    change global.camera_height by local.scroll / 256
    local.scroll = local.scroll % 256
  end
  global.camera_height = math.max(global.camera_height, global.height - 57)
  if global.height <= global.camera_height - 16
    finish()
  end
end
