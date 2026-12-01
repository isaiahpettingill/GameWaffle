proc backdrop()
  if global.mode == 4 and not flag.hard
    draw_background_sprite("mountain", "summit", 0, 0, 0)
  elif global.mode == 0 or global.mode == 5 or (global.mode == 1 and global.guide_from == 0)
    draw_background_sprite("mountain", "title", 0, 0, 0)
  else
    local.clock = global.run_ticks
    if flag.hard
      local.clock = global.camera_height
    end
    local.sky = local.clock / 2048 % 8
    local.sky_y = math.clamp(global.camera_height - 32, -32, 0)
    if local.sky == 0
      draw_background_sprite("mountain", "sky_0", 0, local.sky_y, 0)
    elif local.sky == 1
      draw_background_sprite("mountain", "sky_1", 0, local.sky_y, 0)
    elif local.sky == 2
      draw_background_sprite("mountain", "sky_2", 0, local.sky_y, 0)
    elif local.sky == 3
      draw_background_sprite("mountain", "sky_3", 0, local.sky_y, 0)
    elif local.sky == 4
      draw_background_sprite("mountain", "sky_4", 0, local.sky_y, 0)
    elif local.sky == 5
      draw_background_sprite("mountain", "sky_5", 0, local.sky_y, 0)
    elif local.sky == 6
      draw_background_sprite("mountain", "sky_6", 0, local.sky_y, 0)
    else
      draw_background_sprite("mountain", "sky_7", 0, local.sky_y, 0)
    end
    local.orbit = local.clock / 4 % 4096
    local.sun_x = local.orbit * 11 / 192 - 16
    if local.orbit >= 3072
      local.sun_x = (local.orbit - 3072) * 11 / 64 - 16
      fill("#d6e8fb")
    else
      fill("#ffe2a1")
    end
    circle(local.sun_x + 8, 9 + math.abs(local.sun_x - 72) / 4, 12)
  end
end

proc draw_shard(row, x, y, width)
  if row >= 16777216
    draw_space("world")
    no_stroke()
    local.phase = (global.frame + (row / 65536) % 256) % 128
    local.shard_x = x + width - 5
    if (row / 65536) % 2 == 1
      local.shard_x = x + 4
    end
    if local.phase < 30 and local.phase / 4 % 2 == 1
      fill("#ffe7a6")
      rect(local.shard_x - 2, y - 57, 4, 4)
    elif local.phase >= 30 and local.phase < 65
      local.shard_y = y - 58 + (local.phase - 30) * 2
      fill("#dcfbff")
      triangle(local.shard_x - 3, local.shard_y - 5, local.shard_x + 3, local.shard_y - 5, local.shard_x, local.shard_y + 3)
    end
  end
end

def show_terrain()
  return global.mode == 2 or global.mode == 3 or (global.mode == 1 and global.guide_from == 3) or (global.mode == 4 and flag.hard)
end

proc gusts()
  if global.wind != 0
    fill("#d9f3f780")
    local.streak = 0
    repeat 3
      local.wind_x = (global.frame * (2 + local.streak) + local.streak * 59) % 160
      if global.wind < 0
        local.wind_x = 160 - local.wind_x
      end
      rect(local.wind_x, 13 + local.streak * 37, 8, 1)
      change local.streak by 1
    end
  end
end

proc soundtrack()
  if flag.muted or global.mode == 1 or global.mode == 3 or global.mode == 5
    set_room_music("")
  elif flag.hard and global.mode == 2
    if global.hard_height >= 2250
      set_room_music("music_high")
    else
      set_room_music("music_hard")
    end
  else
    set_room_music("music")
  end
end

proc draw_scene()
  draw_space("world")
  no_stroke()
  backdrop()
  if show_terrain()
    gusts()
  end
  soundtrack()
end
