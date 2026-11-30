# The manifest holds art and room geometry. The rules live in WaffleScript.
use course
use ledges
use hud
use menus
use endless

# Menu and session records are included in the player's Save game files.
global mode = 0
global guide_from = 0
global camp = 0
global run_ticks = 0
global best_ticks = 0
global best_height = 0
global hard_height = 0
global hard_last = 0
global ledge_cycle = 113
global ledge_offset = 1
global reset_mark = -1
flag hard = false
flag muted = false
flag full_run = false
flag route_ready = false

# Positions are in pixels, except horizontal position and velocity in 1/16 px.
global x16 = 384
global vx = 0
global vy = 0
global height = 0
global camera_height = 0
global cracks_since = 0
global frame = 0
global ground = 0
global nearby = 0
global wind = 0
global tumble = 0
global spin = 0

# Timed mode uses slots 1–113. Hard mode reuses the final 40 slots.
array ledge_height: integer
array ledge_detail: integer
array crumble_until: integer

on game startup
  set_display_resolution(160, 144)
  set_first_controller(1)
end

on tick
  if not flag.route_ready
    draw_text("loading", "LOADING THE ROUTE", "", "bottom_left", 5, -4)
    ledges.load_timed(course.timed_route())
    repeat 40
      array_append("ledge_height", 0)
      array_append("ledge_detail", 0)
      array_append("crumble_until", 0)
    end
    flag.route_ready = true
    hide("loading")
  else
    menus.controls()
    if flag.hard and global.mode == 2 and global.reset_mark < 0
      endless.step()
    end
    hud.draw()
  end
end
