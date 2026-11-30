use endless

# Menu modes: title, guide, play, pause, result, confirm.
proc start_timed(fresh: boolean)
  if fresh
    global.camp = 0
  end
  flag.hard = false
  global.ledge_cycle = 113
  global.ledge_offset = 1
  flag.full_run = global.camp == 0
  global.run_ticks = 0
  global.reset_mark = global.camp
  global.mode = 2
end

proc controls()
  local_bool.start_hard = false
  if global.mode == 0
    if pressed.menu
      start_timed(false)
    elif pressed.x
      local_bool.start_hard = true
    elif pressed.a
      global.guide_from = 0
      global.mode = 1
    elif pressed.b and global.camp > 0
      global.mode = 5
    end
  elif global.mode == 1
    if pressed.a or pressed.b or pressed.menu or pressed.x
      global.mode = global.guide_from
    end
  elif global.mode == 2
    if pressed.menu
      global.mode = 3
    end
  elif global.mode == 3
    if pressed.a or pressed.menu
      global.mode = 2
    elif pressed.x
      if flag.hard
        endless.finish()
      else
        global.reset_mark = global.camp
        global.mode = 2
      end
    elif pressed.b
      global.guide_from = 3
      global.mode = 1
    elif pressed.up
      flag.muted = not flag.muted
    end
  elif global.mode == 4
    if pressed.x and flag.hard
      local_bool.start_hard = true
    elif pressed.menu or pressed.a
      global.mode = 0
    end
  elif global.mode == 5
    if pressed.a
      start_timed(true)
    elif pressed.b or pressed.menu
      global.mode = 0
    end
  end
  if local_bool.start_hard
    endless.start()
    global.reset_mark = 0
    global.mode = 2
  end
end
