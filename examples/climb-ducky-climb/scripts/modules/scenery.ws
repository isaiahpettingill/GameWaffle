use ledges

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

proc draw_ledge(index)
  local.y = 120 + global.camera_height - ledges.altitude(index)
  if local.y < -12 or local.y > 144
    return
  end
  local.row = ledges.detail(index)
  local.kind = ledges.kind(local.row)
  local.x = ledges.base_x(local.row)
  if local.kind == 3
    change local.x by ledges.slide(global.frame + ledges.phase(local.row))
  end
  local.width = ledges.width(local.row)
  local.crack = ledges.remaining(index, global.frame)
  if local.crack > 0 and local.crack <= 125
    fill("#aa815b55")
    rect(local.x + global.frame % 5, local.y + 4, 4, 2)
  else
    # Stepped silhouette, contrasting seam, and a varied pixel texture.
    local_string.body = "#364757"
    local_string.crest = "#d5dce5"
    local_string.flecks = "#63758a"
    if local.kind == 1
      local_string.body = "#436984"
      local_string.crest = "#d8fbff"
      local_string.flecks = "#91d4e2"
    elif local.kind == 2
      local_string.body = "#745043"
      local_string.crest = "#ebba86"
      local_string.flecks = "#b68061"
      if local.crack > 0 and local.crack < 150 and global.frame / 4 % 2 == 1
        local_string.crest = "#a06b52"
        local_string.flecks = "#382d36"
      end
    elif local.kind == 3
      local_string.body = "#2b6159"
      local_string.crest = "#b5e1ac"
      local_string.flecks = "#75ae90"
    elif local.kind == 4
      local_string.body = "#614538"
      local_string.crest = "#ffcd76"
      local_string.flecks = "#ab8056"
    end
    fill("#202939")
    rect(local.x + 3, local.y + 2, local.width - 6, 7)
    fill(local_string.body)
    rect(local.x + 1, local.y + 1, local.width - 2, 5)
    fill(local_string.crest)
    rect(local.x, local.y, local.width, 1)
    rect(local.x + 2, local.y + 1, local.width / 3, 1)
    fill(local_string.flecks)
    rect(local.x + 4 + index % 5, local.y + 3, local.width / 4, 1)
    rect(local.x + local.width * 2 / 3, local.y + 5, 3 + index % 3, 1)
  end
  if local.kind == 4 and index > 0
    fill("#eee0b0")
    rect(local.x + 3, local.y - 12, 1, 12)
    fill("#ff6b48")
    triangle(local.x + 4, local.y - 12, local.x + 13, local.y - 9, local.x + 4, local.y - 6)
  end
  if local.row >= 16777216
    local.phase = (global.frame + ledges.phase(local.row)) % 128
    local.shard_x = local.x + local.width - 5
    if ledges.phase(local.row) % 2 == 1
      local.shard_x = local.x + 4
    end
    if local.phase < 30 and local.phase / 4 % 2 == 1
      fill("#ffe7a6")
      rect(local.shard_x - 2, local.y - 57, 4, 4)
    elif local.phase >= 30 and local.phase < 65
      local.shard_y = local.y - 58 + (local.phase - 30) * 2
      fill("#dcfbff")
      triangle(local.shard_x - 3, local.shard_y - 5, local.shard_x + 3, local.shard_y - 5, local.shard_x, local.shard_y + 3)
    end
  end
end

def show_terrain()
  return global.mode == 2 or global.mode == 3 or (global.mode == 1 and global.guide_from == 3) or (global.mode == 4 and flag.hard)
end

proc draw_band(from, to)
  draw_space("world")
  no_stroke()
  local.first = math.max(0, global.nearby + from)
  local.last = math.min(112, global.nearby + to)
  if flag.hard
    local.last = math.min(global.hard_last, global.nearby + to)
    local.first = math.max(local.first, global.hard_last - 39)
  end
  while local.first <= local.last
    draw_ledge(local.first)
    change local.first by 1
  end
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
