use motion

on start
  set_entity_visible(entity.id, false)
end

on tick
  if not flag.route_ready
    return
  end
  local_bool.playing = global.mode == 2 and not pressed.menu
  local_bool.recalling = false
  if local_bool.playing and not flag.hard
    change global.run_ticks by 1
    if global.reset_mark < 0 and action.x
      local.recall = math.min(49, local.recall + 1)
    else
      local.recall = 0
    end
    if local.recall == 48
      global.reset_mark = global.camp
      local_bool.recalling = true
      if not flag.muted
        sound("camp")
      end
    end
  end
  if global.reset_mark >= 0
    motion.reset_at(global.reset_mark)
    global.reset_mark = -1
    local.recall = 49 * math.to_integer(action.x)
  end
  if local_bool.playing and not local_bool.recalling
    motion.step(pressed.a, pressed.b)
  end
  set_entity_visible(entity.id, global.mode == 2 or global.mode == 3 or (global.mode == 1 and global.guide_from == 3))
  motion.pose()
end
