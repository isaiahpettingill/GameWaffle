use ledges

# The original Game Boy fixed-point integrator and ledge collision rules.
# Ground -1 means airborne. Positive vertical speed climbs the mountain.
proc check_stands(row)
  local.stand_row = row
  local.stand_left = ledges.left(local.stand_row, global.frame)
  local.stand_x = global.x16 / 16
  local_bool.stands = local.stand_x + 3 > local.stand_left and local.stand_x - 3 < local.stand_left + ledges.width(local.stand_row)
end

proc reset_at(mark)
  global.cracks_since = global.frame + 174
  global.ground = mark * 14
  global.nearby = global.ground
  global.height = ledges.altitude(global.ground)
  local.takeoff_height = global.height
  global.camera_height = math.max(0, global.height - 45)
  local.zone = mark
  local.ground_row = ledges.detail(global.ground)
  global.x16 = (ledges.base_x(local.ground_row) + ledges.width(local.ground_row) / 2) * 16
  if not flag.hard and mark == 0
    global.x16 = 384
  end
  global.vx = 0
  global.vy = 0
  global.wind = 0
  global.tumble = 0
  global.spin = 0
  local.impacts = 0
  local.spin_clock = 0
  local.fraction = 0
  local.coyote = 6
  local.buffer = 0
  local.immunity = 64
  local.flap_pose = 0
  local_bool.wing = true
  local_bool.queued = false
  local_bool.facing_left = false
end

proc track()
  while global.nearby < local.route_limit and global.height >= ledges.altitude(global.nearby + 1)
    change global.nearby by 1
  end
  while global.nearby > 0 and global.height < ledges.altitude(global.nearby)
    change global.nearby by -1
  end
end

proc wind_at_height()
  global.wind = 0
  local.gust = global.frame % 128
  if flag.hard
    local.wind_tier = math.min(7, global.hard_height / 450)
    if local.wind_tier == 0 or local.gust >= 12 + local.wind_tier * 10
      return
    end
  else
    if local.zone < 3 or (local.zone == 3 and global.nearby % 4 < 2) or (local.zone == 4 and global.nearby % 4 == 0)
      return
    end
    if local.gust >= 49 and (local.zone < 6 or local.gust >= 65)
      return
    end
  end
  global.wind = 1 - 2 * (global.frame / 128 % 2)
end

proc tumble(kick)
  global.tumble = 120
  local.impacts = 0
  local.spin_clock = 0
  global.spin = math.to_integer(local_bool.facing_left) * 4
  global.ground = -1
  global.vx = kick
  global.vy = math.min(0, global.vy)
  local.coyote = 0
  local_bool.queued = false
  local_bool.wing = false
  if not flag.muted
    sound("tumble")
  end
end

proc carry()
  if global.ground < 0
    return
  end
  local.ground_row = ledges.detail(global.ground)
  if ledges.kind(local.ground_row) == 3
    local.slide_phase = ledges.phase(local.ground_row) + global.frame
    change global.x16 by (ledges.slide(local.slide_phase) - ledges.slide(local.slide_phase - 1)) * 16
  end
  local.crumble = ledges.remaining(global.ground, global.frame)
  if local.crumble > 0 and local.crumble <= 125
    global.ground = -1
    local.coyote = 5
    local.takeoff_height = global.height
  end
end

proc animate_tumble()
  # Keep a value of 1 until the duck has support after the tumble.
  local_bool.tumble_done = global.tumble == 1
  global.tumble = math.max(1, global.tumble - 1)
  if global.ground < 0 or math.abs(global.vx) > 4
    change local.spin_clock by 1
    if local.spin_clock >= 4 + local.impacts * 2
      local.spin_clock = 0
      global.spin = math.mod(global.spin + 1 - 2 * math.to_integer(global.vx < 0), 8)
    end
  end
  if global.ground >= 0
    if global.frame % 2 == 0
      change global.vx by math.to_integer(global.vx < 0) - math.to_integer(global.vx > 0)
    end
    if local_bool.tumble_done
      global.tumble = 0
      local.immunity = 70
      global.vx = 0
      local.landing = global.ground
    end
  end
end

proc steer_and_jump(jump_pressed: boolean, flap_pressed: boolean)
  local_bool.on_ice = global.ground >= 0 and ledges.kind(local.ground_row) == 1
  local.direction = math.to_integer(action.right) - math.to_integer(action.left)
  if local.direction != 0
    change global.vx by local.direction * (4 - 2 * math.to_integer(local_bool.on_ice))
    local_bool.facing_left = local.direction < 0
  else
    local.drag = 5 - 4 * math.to_integer(local_bool.on_ice)
    change global.vx by -1 * math.clamp(global.vx, -1 * local.drag, local.drag)
  end
  local_bool.can_jump = global.ground >= 0 or local.coyote > 0
  if jump_pressed and local_bool.can_jump
    local.buffer = 7
  end
  if local.buffer > 0 and local_bool.can_jump
    local.takeoff_height = global.height
    global.vy = 65
    local.fraction = 0
    global.ground = -1
    local.coyote = 0
    local.buffer = 0
    local_bool.wing = true
    local_bool.queued = flap_pressed
    if not flag.muted
      sound("jump")
    end
  elif global.ground < 0 and (jump_pressed or flap_pressed) and local_bool.wing
    local_bool.queued = true
  elif jump_pressed and not local_bool.wing
    local.buffer = 6
  end
  if local_bool.queued and global.ground < 0 and local_bool.wing and global.vy <= 24
    local_bool.queued = false
    global.vy = 55
    local_bool.wing = false
    local.flap_pose = 13
    if not flag.muted
      sound("flap")
    end
  end
  local.buffer = math.max(0, local.buffer - 1)
  local.speed_limit = 28
  if global.ground < 0 and global.wind != 0
    change global.vx by global.wind * 2
    local.speed_limit = 30
  end
  global.vx = math.clamp(global.vx, -1 * local.speed_limit, local.speed_limit)
end

proc land(index)
  global.ground = index
  global.height = ledges.altitude(index)
  local.fraction = 0
  global.vy = 0
  local_bool.wing = true
  local_bool.queued = false
  local.coyote = 6
  local.takeoff_height = global.height
  ledges.crack(index)
  if flag.hard
    global.hard_height = math.max(global.hard_height, global.height)
  elif index == 112
    if flag.full_run and (global.best_ticks == 0 or global.run_ticks < global.best_ticks)
      global.best_ticks = global.run_ticks
    end
    global.mode = 4
    if not flag.muted
      sound("summit")
    end
  elif index % 14 == 0 and index / 14 > global.camp
    global.camp = index / 14
    if not flag.muted
      sound("camp")
    end
  end
end

proc hit_floor(index)
  if global.tumble == 0
    local.landing = index
  else
    global.height = ledges.altitude(index)
    local.fraction = 0
    if global.tumble > 15 and global.vy < -14 and local.impacts < 4
      global.vy = math.min(30, -1 * global.vy / 2 + 1)
      global.vx = global.vx * 3 / 4
      if global.vx == 0 and local.impacts == 0
        global.vx = 9 - 18 * math.to_integer(local_bool.facing_left)
      end
      change local.impacts by 1
      local.spin_clock = 0
    else
      global.ground = index
      global.vy = 0
      ledges.crack(index)
    end
  end
end

proc fall()
  local.previous_height = global.height
  if global.vy > -76
    change global.vy by -3
  end
  local.delta = local.fraction + global.vy
  change global.height by math.floor(local.delta / 16.0)
  local.fraction = math.mod(local.delta, 16)
  local.coyote = math.max(0, local.coyote - 1)
  if not flag.hard and global.tumble == 0 and global.vy < 0 and global.height < local.takeoff_height - 10
    local.kick = global.vx
    if math.abs(local.kick) <= 6
      local.kick = 14 - 28 * math.to_integer(local_bool.facing_left)
    end
    tumble(local.kick)
  end
  track()
  local.floor = -1
  if global.vy <= 0
    local.test = math.min(local.route_limit, global.nearby + 1)
    local.bottom = math.max(0, global.nearby - 1)
    while local.test >= local.bottom
      local.alt = ledges.altitude(local.test)
      if local.alt <= local.previous_height and local.alt >= global.height
        local.crumble = ledges.remaining(local.test, global.frame)
        if local.crumble == 0 or local.crumble > 125
          check_stands(ledges.detail(local.test))
          if local_bool.stands
            local.floor = local.test
            break
          end
        end
      end
      change local.test by -1
    end
  end
  if not flag.hard and global.height < 0 and local.floor < 0
    local.floor = 0
  end
  if local.floor >= 0
    hit_floor(local.floor)
    global.nearby = math.max(global.nearby, local.floor)
  end
end

proc check_icicles()
  if global.tumble > 0 or local.immunity > 0
    return
  end
  local.hazard = math.max(0, global.nearby - 2)
  local.hazard_limit = math.min(112, global.nearby + 2)
  while local.hazard <= local.hazard_limit
    local.hazard_row = ledges.detail(local.hazard)
    if local.hazard_row >= 16777216
      local.phase = (global.frame + ledges.phase(local.hazard_row)) % 128
      if local.phase >= 30 and local.phase < 65
        local.shard_x = ledges.left(local.hazard_row, global.frame) + ledges.width(local.hazard_row) - 5
        if ledges.phase(local.hazard_row) % 2 == 1
          local.shard_x = ledges.left(local.hazard_row, global.frame) + 4
        end
        local.dx = global.x16 / 16 - local.shard_x
        local.shard_h = ledges.altitude(local.hazard) + 58 - (local.phase - 30) * 2
        if math.abs(local.dx) < 7 and local.shard_h > global.height and local.shard_h < global.height + 17
          tumble(54 * math.to_integer(local.dx >= 0) - 27)
          global.vy = 12
          return
        end
      end
    end
    change local.hazard by 1
  end
end

proc step(jump_pressed: boolean, flap_pressed: boolean)
  change global.frame by 1
  local.immunity = math.max(0, local.immunity - 1)
  local.flap_pose = math.max(0, local.flap_pose - 1)
  local.landing = -1
  local.route_limit = 112
  if flag.hard
    local.route_limit = global.hard_last
  end
  wind_at_height()
  carry()
  if global.tumble > 0
    animate_tumble()
  else
    steer_and_jump(jump_pressed, flap_pressed)
  end
  change global.x16 by global.vx
  if global.x16 < 96 or global.x16 > 2464
    global.x16 = math.clamp(global.x16, 96, 2464)
    global.vx = -1 * global.vx / 2 * math.to_integer(global.tumble > 0)
  end
  if global.ground >= 0
    check_stands(local.ground_row)
    if not local_bool.stands
      global.ground = -1
      local.takeoff_height = global.height
      local.coyote = 6 * math.to_integer(global.tumble == 0)
    end
  end
  if global.ground < 0
    fall()
  end
  if local.landing >= 0
    land(local.landing)
  end
  if not flag.hard and global.mode == 2
    check_icicles()
    if local.zone < 7 and global.height >= ledges.altitude((local.zone + 1) * 14) + 5
      change local.zone by 1
    elif local.zone > 0 and global.height < ledges.altitude(local.zone * 14) - 10
      change local.zone by -1
    end
    global.camera_height = math.max(0, math.clamp(global.camera_height, global.height - 48, global.height - 34))
  end
end

proc pose()
  set_position(global.x16 / 16, 112 + global.camera_height - global.height)
  flip_sprite_x(local_bool.facing_left)
  if global.tumble > 0
    animate("Idle")
    set_sprite_rotation(global.spin * 45)
  else
    set_sprite_rotation(0)
    if local.flap_pose > 0
      animate("Flap")
    elif global.ground < 0
      animate("Jump")
    elif math.abs(global.vx) > 4
      animate("Walk")
    else
      animate("Idle")
    end
  end
end
