def two_digits(value)
  return string.from_integer(value / 10 % 10) + string.from_integer(value % 10)
end

def timer(ticks)
  return two_digits(ticks / 3600) + ":" + two_digits(ticks / 60 % 60)
end

proc draw()
  local.panel_top = 112
  local_string.one = ""
  local_string.two = ""
  local_string.three = ""
  local_string.four = ""
  local_string.five = ""
  if not flag.route_ready
    local.panel_top = 132
    local_string.one = "LOADING THE ROUTE"
  elif global.mode == 0
    if global.camp > 0
      local_string.one = "MENU  CONTINUE   B  NEW"
    else
      local_string.one = "MENU  TIMED CLIMB"
    end
    local_string.two = "X     HARD MODE"
    local_string.three = "A     FIELD GUIDE"
  elif global.mode == 1
    local.panel_top = 88
    local_string.one = "LEFT / RIGHT   STEER"
    local_string.two = "A   JUMP (OR FLAP)"
    local_string.three = "B   ONE AIR FLAP"
    if flag.hard
      local_string.four = "STAY ABOVE THE SCROLL"
    else
      local_string.four = "HOLD X TO RECALL CAMP"
    end
    local_string.five = "A / B / MENU   BACK"
  elif global.mode == 2
    local.panel_top = 132
    if flag.hard
      local_string.one = "HEIGHT " + string.from_integer(global.hard_height) + "M"
    else
      local_string.one = "TIME " + timer(global.run_ticks) + "   CAMP " + string.from_integer(global.camp) + "/7"
    end
  elif global.mode == 3
    local.panel_top = 99
    local_string.one = "PAUSED   A / MENU RESUME"
    local_string.two = "B   FIELD GUIDE"
    if flag.hard
      local_string.three = "X   END RUN"
    else
      local_string.three = "X   RETURN TO CAMP"
    end
    if flag.muted
      local_string.four = "UP  SOUND OFF"
    else
      local_string.four = "UP  SOUND ON"
    end
  elif global.mode == 4
    local.panel_top = 109
    if flag.hard
      local_string.one = "HEIGHT " + string.from_integer(global.hard_height) + "M"
      local_string.two = "BEST   " + string.from_integer(global.best_height) + "M"
      local_string.three = "MENU  TITLE    X  RETRY"
    else
      local_string.one = "SUMMIT!  TIME " + timer(global.run_ticks)
      if global.best_ticks > 0
        local_string.two = "BEST     " + timer(global.best_ticks)
      else
        local_string.two = "BEST     --:--"
      end
      local_string.three = "MENU  TITLE"
    end
  else
    local.panel_top = 120
    local_string.one = "REPLACE THE SAVED CAMP?"
    local_string.two = "A  YES          B  KEEP"
  end
  draw_space("hud")
  no_stroke()
  fill("#0e1b29ec")
  rect(0, local.panel_top, 160, 144 - local.panel_top)
  fill("#ecc785")
  rect(0, local.panel_top, 160, 1)
  # Use the built-in HUD color for compatibility with the v0.3.0 player.
  draw_text("one", local_string.one, "", "top_left", 5, local.panel_top + 4)
  draw_text("two", local_string.two, "", "top_left", 5, local.panel_top + 13)
  draw_text("three", local_string.three, "", "top_left", 5, local.panel_top + 22)
  draw_text("four", local_string.four, "", "top_left", 5, local.panel_top + 31)
  draw_text("five", local_string.five, "", "top_left", 5, local.panel_top + 43)
end
