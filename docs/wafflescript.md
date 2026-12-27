# Edit a script

Open **Code** and choose a script from the **Script file** menu. **Play room…** opens a playtest with a room picker above the game. Select **Stop** or press Esc to return to the script. Use **Room** to lay out the level. Select **Text** in Code to open CodeMirror. Studio saves valid edits automatically and keeps incomplete scripts as drafts.

To trim or expand a room, drag the handle on any edge of the Room canvas. The boundary snaps to tiles and highlights the affected area before you release. You can also focus a handle and use the arrow keys to move it one tile at a time. Press Escape to cancel a drag, or use Undo after releasing to restore the previous room.

Both views use one compiler. Text mode shows braces and names like `set_velocity`,
`play_animation`, and `entity_real`. You can search the function list and drag an
entry into the editor, or click to insert it at the cursor. The **Text resource…**
button creates a localized resource and inserts its `text.key` reference at the cursor.
The editor previews the insertion point, highlights bracket pairs and indentation,
and shows types or signatures on hover. Lines starting with `#` are comments;
consecutive comment lines immediately above a `def` or `proc` appear as its documentation.

Double-click a backticked identifier to select it as one name. Use **Copy identifier**
to copy the code spelling, or **Rename…** (F2) to update references in the current
script. **Script actions → Use underscores in identifiers** normalizes script-local
names, and **Format code** tidies indentation and blank lines without removing comments.
Parenthesized expressions, argument lists, and bracketed values can span multiple
lines. The formatter wraps them at 100 columns by default; change that under
**Formatter settings…**. A long string, identifier, or comment may still exceed the limit.
Clean scripts reload when changed on disk; a conflicting local draft isn't overwritten.

```text
on tick {
  if pressed.right {
    entity_real.speed += 1.0
    set_velocity(entity_real.speed, entity.vy_real)
    play_animation("walk")
  }
}
```

On disk, Studio still writes the `.ws` syntax shown in most examples below. You can
also paste that syntax directly into Text mode. Studio keeps comments until you
change the program in Blocks.

In Blocks, choose **Script actions → Auto-format blocks** or right-click the canvas and choose **Clean up Blocks**. Both arrange stacks in two compact columns, starting with **On init** and the routines it directly calls. Blocks within a stack stay in order, and you can undo the layout in one step.

Use the **+** on an **if** block to add **else if** or **else**. Use **−** on a branch to remove it and detach any blocks inside. In Text, write `if condition {` and `} elif condition {`. The chain runs the first matching branch. Put independent checks in separate `if` blocks to let both run on the same tick.

Long loops yield automatically and resume from the same instruction. Use `wait_seconds(1.5)` or the **Wait seconds** block for timed sequences, and `wait(1)` to resume on the next tick. Fractional durations round up to the next simulation tick. Keep movement in `on tick` and use a separate event such as `on pressed.a` for a sequence that waits between actions.

## Couch and LAN players

In the Room script's initial properties, assign each playable instance a different slot with `instance_property("Goose", "player", 1)`. Slots run from 1 to 4. Use 0 to clear an existing assignment. Input checks and button events use the assigned slot for both couch and LAN players. Use `controller_connected(1)` through `controller_connected(4)` to check the current roster. In the Game script, use `on controller connected 2` or `on controller disconnected 2` to react to changes. These events work for all four slots.

In the Room editor, select an entity, choose **Place as → Player 1–4**, and click the map. Studio writes the slot assignment and `instance_property("Goose", "spawn_when_connected", true)` into that Room script. The placement activates when the slot connects.

Players share one screen by default. To enable split-screen in the native player, add **Game settings → Split screen** to **On game startup** in the Game script, or use text.

```ruby
on game startup
  set_split_screen(true, 96)
end
```

Choose a merge distance in room pixels. The cameras combine into a shared view when every pair of players is within that distance and all players fit on screen. They split again as the players move apart. Use `set_split_screen(true, 0)` to keep separate views whenever there are two or more players, and `set_split_screen(false, 0)` to use the room's shared camera. You can change this setting in any Game script event.

Two players get equal panes. With three players, Player 1 gets a larger pane. Four players get equal quadrants. Every pane shows the same logical camera area at the game's aspect ratio. The layout uses connected slots with visible player entities in the current room. The browser player uses one shared view. Use `set_default_camera("group")` in the Game script to center that view on the connected players.

For couch play, use `set_first_controller(1)` to start assigning gamepads at Player 1. Use `set_first_controller(2)` to let Player 1 use the keyboard while gamepads control Players 2 through 4.

## Room scripts

Pick a room from **Room scripts** in the script file menu or from the Code sidebar. In Blocks, use **Room** for settings and **Camera** for camera controls. A room script starts on each entry, runs its own tick, and reads controller 1. When you load a save, the current room state is restored before `on restored`.

```ruby
on start
  camera_follow_entity(entity.original_named("Elevator"))
  camera_zoom(1.5)
  set_room_gravity(288)
  set_room_background("#342850")
  set_room_depth_sort(true)
end

on tick
  if action.x
    camera(360, 160)
  else
    camera_follow_entity(entity.original_named("Elevator"))
  end
end
```

Choose a placed entity from the searchable **Placed original named** block or connect an entity query. Set the starting zoom with `camera_zoom` in the initial properties. Zoom is a multiplier from 0.25× to 4×, and 1× uses the game’s default zoom. **Reset room camera** restores the room’s default target and zoom. Use **Set room music** and **Set room ambience** to select a sound or choose **None**. Use **Background image** in the room inspector to choose or import a PNG or Aseprite background.

Set behavior in the Room script's **On init → Init room properties** block. Use **Initial property of entity** for a named placement and **Initial property of layer** for collision and activation flags. New rooms call `room_defaults.configure()` after their generated initial properties when you define that zero-argument procedure in a module named `room_defaults`.

```ruby
on init
  init_properties
    property room_view = "top_down"
    instance_property("Goose", "player", 1)
    instance_property("Goose", "health", 5)
    instance_property("Goose", "remember_state", true)
    instance_property("Berry", "respawn_mode", "never")
    layer_property("Hidden path", "spawn_flag", "path_open")
    layer_property("Floor", "collidable", false)
    room_exit("right", "yard", "save")
    alternate_exit("right", "vault")
  end
end
```

Room view sets the defaults for gravity, borders, and depth sorting. Explicit settings for those behaviors in the Room script take precedence. Use `room_exit("right", "yard")` for a fixed destination or `room_exit("right", "")` to remove an existing route. Use `"save"` to pick a destination per save or `"crossing"` to pick on each crossing.
An exit targeting its own room wraps the crossing player to the opposite edge without restarting the room, its scripts, or any HUD text.
For a treadmill, set both opposite exits to the same room with **Repeat room seamlessly** on and no required flag. The camera and scenery repeat across the seam. Use a matching floor at both edges for a continuous path.

In **World**, drag the room previews to line up their terrain. Rooms snap to the tile grid and nearby edges. Use the wheel to zoom, drag empty space to pan, and use the arrow keys on a focused room to move it one tile.

Select the source room and choose an edge below the map. Set its destination and enable **Align to shared edge**. Saving writes a `room_exit` statement to the Room script. The usable opening is the overlap between the facing edges, including when the rooms have different sizes. An exit with a gap needs alignment before it can be crossed.

The room switches as soon as 75% of the player's collision bounds cross the edge. Left and right exits measure width, while top and bottom exits measure height. For aligned exits, the player arrives at the matching position along the destination edge with their current movement and, for the same sprite, animation. The destination runs its startup scripts before the first frame is drawn. Only the active room's background, fluids, and entities are simulated.

Every exit is directional. To add a locked return, declare `flag return_open = false` in the Game script, then choose that flag on the destination room's return edge. World writes the equivalent of `room_exit("left", "meadow", "fixed", "return_open", true, true)`. In the event that unlocks it, write `flag.return_open = true`.

To redirect a border during play, use **Room → Set room exit** in Blocks or call `set_room_exit("right", "first_stage")` in a room or Game event. This opens that edge and bypasses its authored flag. **Seamless** is on by default, so the player crosses at the edge and keeps their momentum. Turn it off or write `set_room_exit("right", "first_stage", false)` for a normal room entry at the destination's player placement, if it has one. Use `set_room_exit("right", "")` (**Authored route** in Blocks) to restore the original border and transition style. Overrides survive saving and loading within the room, but reset on a new visit.

To use an imported bitfont by default, set `property default_font = "my_font"` in the Game script's **On game startup → Init properties** block. Use the font's asset ID or `"builtin"`.

### Across room changes

Connected players carry their entities, health, and local variables into rooms with no placement for their slot. An authored placement supplies an explicit destination entity for that slot. Aligned exits preserve position along the opening and carry the player's velocity. Use `remember_state` for named room entities that should recover their state when the room is revisited. HUD sprites also cross rooms.

## Entity sounds and contact

Each entity uses the convex hull of its current animation frame's visible pixels by default. A blank frame keeps the entity's base collider. Use `property collider = "box"` in the entity script's initial properties for a fixed bounding box. Draw overrides for individual frames with **Edit frame colliders…** in Entities.

In **Sound**, use **Stop playing sounds for** to cut the sound effects started by the selected entity. Use **This entity** to stop its own sounds, or **Placed original named** to choose an instance by its room placement name. Room music and ambience keep playing.

**Set room music** and **Set room ambience** keep the current track playing if the selected audio is already playing on that channel. Select **Restart** on the block or write `set_room_music("theme", "restart")` to start it again from the beginning.

In **Entities**, **Am I touching…?** checks contact with a known entity. **Is … touching my … side?** checks a specific side in room coordinates. Both use physics colliders, including sensor overlaps.

```ruby
on tick
  if entity.touching_me(entity.original_named("Switch")) then
    stop_sound(entity.id)
  end
end
```

**For each entity touching me** runs the enclosed blocks once per contacting entity. **Current contact entity** is that entity's ID inside the loop. Pass it as an argument to use it in another procedure. `entity.is_type` checks the entity's type ID. `entity.is_player` checks whether a player controls it.

```ruby
proc handle_damage()
  for each contact
    if entity.is_type(contact.entity, "goose") and entity.touching_my_side(contact.entity, "left") then
      damage_entity(contact.entity, 1)
    end
  end
end
```

## Entity selection and clones

Use **Placed original named** (`entity.original_named("goose")`) for a specific instance placed in the room. **Nearest tagged** takes a tag, a radius in pixels, and a scope of `"all"`, `"non_clones"`, or `"clones"`. It searches for other entities around the caller and breaks distance ties by entity ID. Both selectors return one entity ID, or `0` when there is no match. `entity.find`, `entity.named`, and the two-argument `entity.nearest` remain valid in existing scripts.

Use **For each** in Entities when a type or tag can match several instances. Read the current ID with **Current selected entity** (`each.entity`). **For each direct clone of** uses the entity that was copied, so a clone of a clone belongs to its immediate source. Use `entity.is_clone(id)` to check how an instance was created and `entity.clone_source(id)` to get its immediate source ID.

```ruby
on tick
  for each entity of_type("goose", "clones")
    if entity.touching_my_side(each.entity, "left") then
      damage_entity(each.entity, 1)
    end
  end
end
```

`for each entity with_tag("enemy", "all")` includes tagged originals and clones. Entity loops visit IDs in creation order, testing each entity when they reach it and skipping removed IDs. Entities created after a loop starts are picked up by the next loop. A group ends on room change, and `each.entity` gives `0` if a waiting Game script resumes in another room.

**For each player** visits the entities controlled by connected players in the current room, including local and network players. Use **Current selected entity** (`each.entity`) in the loop body. `entity.player(each.entity)` returns that player's slot from `1` to `4`. A connected player without an entity is skipped.

```ruby
on start
  for each player
    set_health(each.entity, 5)
  end
end
```

## Sprite size

In an entity script, connect **Initial Sprite scale** under **On init → Init entity properties**. Use `1` for the base size, `2` to double the sprite and its colliders, or `0.5` to halve them. The multiplier applies to both dimensions, including any starting body width or height you set.

```ruby
on init
  init_properties
    property scale = 1.5
  end
end
```

## Sprite shadows

In an entity script, open **Appearance → Set sprite shadow**. **Behind** draws an offset silhouette that follows the current animation, rotation, and flips. **Ground** draws a shadow at the sprite’s feet in top-down rooms and on the nearest surface below it in platformer rooms. Set opacity from 0 to 100. Choose **None** to clear the shadow.

```ruby
on start
  set_sprite_shadow("ground", 45)
end
```

## Health and physics objects

In **Combat**, use **Set health** for an exact amount, **Damage** to subtract health, and **Heal** to add it. Health stays between zero and **Set max health**. Reaching zero runs the entity’s destroy handler. By default, a player stays where they are at zero health and can be healed by a script. **Show health bar** draws the entity’s health above its sprite.

```ruby
on start
  set_entity_max_health(entity.id, 5)
  set_health(entity.id, 5)
  set_health_bar(true, "#a6e3a1", "#313244")
end

on take damage
  global_real.last_hit = entity.damage_amount
end
```

**When I take damage** runs for a hit, with its exact amount in **Damage amount**. Use `set_health(entity.id, 0)` to go directly to the destroy handler. A **Breakable** body stays in place until its health reaches zero. Use **Motion → Push** to apply an impulse to a dynamic body.

In **Room**, **Set checkpoint** saves the game state. **Go to last checkpoint** restores that state when your script calls it. For example, this damage handler restores the checkpoint only when the hit leaves the player at zero health.

```ruby
on take damage
  if entity.health(entity.id) <= 0 then
    go_to_last_checkpoint()
  end
end
```

## Script constants

Choose **Add constant** in **Variables** or **Script actions** to place an editable declaration in Blocks. Give it a name and attach a literal value. In Text view, the same action inserts a `const` declaration. Drag a constant reference from **Variables** into any compatible input.

```ruby
const crate_push = 41472

on a
  push_entity(entity.original_named("Crate"), const.crate_push, 0)
end
```

## Room shaders

Fog, Volumetric lighting, and Lens flare cover the room. Snow, Rain, and Wind animate in room coordinates. The camera shows the portion of each effect that is visible from its current position. HUD text and the minimap stay clear.

A room script can switch presets with **Room shaders → Set room shader**. Strength takes a number from 0 to 100. Choose **None** to turn the effect off. Use **Reset room shader** to restore the inspector preset and its settings.

```ruby
on tick
  if pressed.a
    set_room_shader("rain", 65)
  end
  if pressed.b
    reset_room_shader()
  end
end
```

In **Room shaders**, use **Set rain/snow/wind toward … at … strength** to steer weather during play. `set_room_weather("rain", 120, 55)` sends rain down and left at 55% strength. Direction and strength accept numeric expressions. Angles wrap every 360°. Zero degrees points right and 90° points down. Set strength to `0` to hide the weather. This block works in players that lack GPU shader pipelines.

Shader passes for Rain, Snow, Wind, Fog, Volumetric lighting, Water ripple, Scanlines, and LCD grid expose **Direction (°)**. It steers weather, rotates the fog gradient and light beams, sets the direction of ripple distortion, or rotates the line pattern. For example, in **Apply background shaders in order**, write `shader("preset:rain", direction: global_real.rain_angle)`. Run the pipeline block again when the angle changes.

Shader passes start with the selected preset's defaults. Strength is a percentage, speed `1` runs at the preset's normal rate, and tint channels run from `0` to `1`. Type a number or connect an expression to override a default.

## Named events

Open the picker on **Emit event** or **When I receive** and choose **New event…** to create and select an event in one step. You can also create events in the script actions menu or under **Game → Events**. The message reaches matching listeners in the current room on the next tick. Repeated messages queue behind a listener that is waiting.

The **Event sender** block returns the sending entity. Plug it into an entity query to read that entity's position, health, or fields. Check **Entity exists?** before using it if the sender might have been removed. Events from a room script have no sender entity.

```ruby
on start
  emit_event("switch_activated")
end

on received.switch_activated
  if entity.exists(entity.event_sender)
    global_real.switch_x = entity.x(entity.event_sender)
  end
end
```

## HUD text

Under **Text & HUD**, use **Draw HUD text** to give a label a font, a screen anchor, and pixel offsets. Use the same name to update the label or remove it with **Hide HUD element**. Text, sprites, counters, bars, icons, and the HUD font and text color carry across room changes. Right and bottom offsets move text inward from those edges. Use **Set HUD font** to choose the font for counters, dialogue, and menus.

```ruby
on start
  set_hud_font("builtin")
  draw_text("level_title", text.level_title, "", "top_center", 0, 8)
end
```

### Native menu screens

Declare a `menu_screen` in the Game script to display a full-screen menu without creating a room. Set `startup_menu` in **Game startup → Init Game properties** to open the screen before gameplay. Use `show_menu("title")` to reopen it. The room does not advance while the screen is open. Up and Down move the selection; A or START selects. Unlike an overlay menu, B does not dismiss a full-screen menu; add a Back option when needed.

```wafflescript
menu_screen title = "MOUNTAIN", "Play", "How to play"
menu_screen guide = "Use A to jump", "Back"

on game startup
  init_properties
    property startup_menu = "title"
  end
end

on menu_selected
  if entity.menu_id == "title" and entity.menu_choice == 2
    show_menu("guide")
  elif entity.menu_id == "guide"
    show_menu("title")
  end
end
```

Use the **Full screen** layout on a Blockly Menu declaration. Room playtests bypass the startup screen. Native menu screens require runtime ABI 29. The existing `menu` input identifier still maps to the button labeled **START**.

### HUD sprites and backgrounds

Use `set_room_background_image(path, scroll)` to choose a room backdrop and
`set_background_image_transform(x, y, scale)` to move and scale it. X and Y are
pixel offsets from its default top-left position. Scale is relative to the
backdrop's normal size with its current parallax setting; `1` keeps that size.
Scale is clamped to `0.01`–`16`. Set the transform on `init` for an initial
placement, or update it during play:

```wafflescript
on init
  set_room_background_image("assets/backgrounds/hills.jpg", 0.5)
  set_background_image_transform(-24, 8, 1.25)
end

on tick
  if pressed.x
    set_background_image_transform(0, 0, 1)
  end
end
```

Set the cartridge’s default font color under **Game → Text & HUD**. To override it in a script, use **Text & HUD → Set text color** in Blocks or `set_text_color("#f9e2af")` to tint text. A named **Draw HUD text** entry keeps the color that was set when it was drawn. Counters, dialogue, and menus use the current text color.
**Draw HUD text** and **Type HUD text** stay in the current room when called by a room or entity script. Text called by the Game script survives room changes until you clear it. Wrapping within one room leaves both kinds of text alone. In Blocks, click a text value to edit it in a multiline dialog. Press Enter or type `\n` to add a line break.

Use **Text & HUD → Type HUD text** to reveal a label at a rate from 1 to 600 characters per second. The script continues while the label types. Turn on **typing indicator** to show a `|` cursor until the last character appears. The finished text stays visible until you clear it with **Hide HUD element** or replace the label.

```wafflescript
on start
  type_text("greeting", "Welcome!", "", "top_left", 4, 4, 30, true)
end

on a
  hide("greeting")
end
```

The line, rectangle, and other shape commands draw only on the current simulation tick. A long drawing loop can yield to the next tick in the VM and produce incomplete frames. Use room tiles, positioned sprites, or persistent HUD sprites for art that must remain visible every frame.

Use **Text & HUD → Draw HUD sprite** to put an animated sprite on the HUD by name. Draw it once to keep it across rooms and save loads. Reuse its name to update its position or image, or call `hide("portrait")` to remove it. The anchor sets the origin for the offsets, and scale is a whole-number pixel multiplier from 1 to 8.

```ruby
on game startup
  draw_hud_sprite("portrait", "goose", "top_right", 8, 8, 2)
end
```

In a Room script, **Draw background sprite** puts art behind the tilemap and actors. Its X and Y start from the background's top left. Scroll defaults to `1` so the art moves with the room. Use `0` to fix it to the viewport or a value between them for parallax. Background names last until `hide` or the next room load.

In **Drawing**, use **Set drawing z-index** or `draw_z(-1)` to place shapes on a world layer. Negative z-indexes draw behind entities on layer 0. At the same index, shapes draw after the tiles and entities on that layer. World shapes with no explicit z-index draw in front as usual.

Use **Draw in background coordinates** or `draw_space("background")` to draw room-relative shapes behind the tilemap and include them in the background shader. Within the background and HUD, z-index controls the order of the shapes. Shapes with equal z-indexes draw in script order.

Background gradients are anchored to the room. Coordinates from `0` to `1` span its full width and height, and a radial radius of `1` equals the room's shorter side. The camera crops the gradient as it moves.

```ruby
on init
  draw_background_sprite("moon", "moon_art", 48, 24, 0.15, 2)
  apply_background_shaders
    shader("sky_shader")
  end
end
```

The background shader pipeline receives the color, gradient, background image, and background sprites. The renderer draws tiles and actors afterward. An empty background pipeline clears the effect. Custom pipelines use WebGPU in the browser and a supported GPU renderer in the standalone player.

Room and background shader passes provide the automatic `vec2 room_origin` and `vec2 room_resolution` uniforms for the camera offset and room size in pixels. Use `(uv * resolution + room_origin) / room_resolution` to place an effect in the room and `uv` to sample the visible scene texture. Display passes use viewport coordinates.

## Events and data

A dynamic body uses the room gravity and its own gravity scale by default. Put physics in the entity or tile script under **On init → Init properties**. An entity's **Gravity control** dropdown switches between **Room gravity** and **Script-controlled**. In Text, `property gravity_mode = "script"` selects script control. Call `apply_gravity(none)` from **On tick** whenever gravity should apply. A modifier of `none` uses a multiplier of 1. Skipping the call leaves gravity off for that tick.

### Physics units

New projects use pixels and seconds for physics. Position is in pixels,
velocity in px/s, gravity in px/s², force in mass units × px/s², and impulse
in mass units × px/s. `physics.gravity()` reads the room’s current gravity.
Use `entity.mass` for the current body or `entity.mass(id)` for a target.

Set room gravity as acceleration: a positive value pulls down, zero disables gravity, and a negative value pulls up. A dynamic body's **Gravity multiplier** scales the room's acceleration; `1` leaves it unchanged. In **Script-controlled** mode the body starts each tick with gravity off. `apply_gravity(none)` uses the normal multiplier for that tick. Static, kinematic, and sensor bodies do not fall under gravity.

For a Dynamic body, choose **Density (mass by area)** or **Fixed mass (instead of density)**. Density multiplies collider area; fixed mass stays constant even if an animation changes the collider. If you set neither, density defaults to `1`. New projects report a build error if you set both. Buoyancy uses the same effective density as collisions: with fluid density and buoyancy both `1`, a fully submerged body with effective density below `1` rises. Use **Fluid drag** to damp motion.

**Friction** is a nonnegative coefficient. `0` gives no surface friction, and values above `1` are allowed. Friction acts during solid contact.

New Studio projects start with an air drag of `0.1` per second. Use **Room → Set air drag** or `set_air_drag(0.1)` in **Game startup** to set the default for every room. Use the same command in a Room script to override it for that room. A value of `0` turns off air drag. Air drag affects the part of a dynamic body above the water.

In new projects, `apply_gravity` is an error if the entity explicitly selects **Room gravity**. Choose **Script-controlled** if your code should decide when gravity applies.

Existing projects keep their original behavior. To adopt these rules in an existing or hand-authored project, set `"physicsModel": "collider"` in the project file and resolve any conflicting properties. This does not change the project's units.

### Match

Use `match` to choose one stack of commands based on a value. The value is evaluated once. Arms run in order, and only the first matching arm runs. Patterns can be integer, real, boolean, or string literals, or `const.name`. A pattern must have the same type as the value. Separate alternatives with `|`. An optional `_` arm must come last and runs if nothing else matches.

```wafflescript
on tick
  match global.mode {
    0 => {
      show_menu("title")
    },
    1 | 2 => {
      change global.elapsed by 1
    },
    _ => {
      return
    },
  }
end
```

In Blockly, open **Control → Match**. Connect the value, use **+** to add an arm, edit its pattern, and attach its command stack. Match is a statement, not an expression. It does not add a runtime ABI requirement.

### Bitwise operations and integer division

Use `&`, `|`, `^`, and `~` for bitwise AND, OR, XOR, and NOT. `<<` shifts left; `>>` is a signed right shift. Shift counts must be from 0 to 8191. Integers can be written in decimal, hexadecimal (`0xff`), or binary (`0b0110`). `//` explicitly divides integers and rounds toward zero: `-17 // 3` is `-5`. Division by zero with `//` reports a script error. The existing `/` operator keeps its behavior.

`bitflags` declares named integer masks. The first member is 1, the second is 2, the third is 4, and so on. Combine them with `|`, test them with `&`, and clear bits with `& ~mask`.

```wafflescript
bitflags Ability { Jump, Dash, Swim }

on init
  global.abilities = Ability::Jump | Ability::Dash
end
```

### Stack enums

Declare an enum at the top level of a script. Variants can hold up to eight integer, real, or boolean fields. Use a `let` binding or a direct `match` subject for a variant. The compiler reserves VM registers for the tag and payload, so constructing and matching a variant does not allocate an object. These locals are immutable and stay in their lexical block. They are not global properties or collection elements. Pending script locals survive save and load.

```wafflescript
enum Move { Idle, Dash(integer, boolean) }

on tick
  let next_move = Move::Dash(120, true)
  match next_move {
    Move::Idle => { return },
    Move::Dash(speed, active) => {
      if active then
        walk(speed)
      end
    },
  }
end
```

Use `_` to ignore a payload field. To combine enum patterns with `|`, omit bindings in every alternative (use `_` for each payload field). In Blockly, **Collections → Type** declares an enum or bitflags group. **Type member**, **let**, and **Match** work with those declarations. Bitwise operations, `//`, and stack locals require ABI 32 when used. Unused declarations and named masks alone do not require it.

### Early exits and loops

Use **Return** in **Control** to exit the current event or procedure. When a procedure returns, its caller continues at the next statement. **Break** exits the nearest loop and **Continue** skips to its next iteration.

The **For** block counts through integers, including the end value when the step reaches it. Use the named value block with the same name as the counter inside the loop. The start, end, and step are evaluated once. The step defaults to `1`, a negative step counts down, and a zero step skips the loop.

```ruby
for i from 5 to 1 step -2
  change global.total by i
end
```

```ruby
on tick
  if not action.right
    return
  end
  repeat 4
    move_by(1, 0)
    if camera.touching_room_edge(entity.id, "right")
      break
    end
  end
end
```

**Code → Movement preset…** inserts editable movement into **On tick**. The platformer preset reads held directions and checks for a grounded jump on the first tick of an X press. The top-down preset reads held directions on both axes. Assigning a controller connects input to an instance. Set its body to Dynamic when it needs physics movement.

```ruby
on tick
  apply_gravity(none)
  if pressed.x and entity.grounded
    animate("jump")
    jump(192)
  end
end
```

In Blocks, start with **Events → On tick**, add **Control → If**, and plug an
**Input** block into its condition. Combine checks with **and**, **or**,
and **not** from **Math & logic**. A down check runs its branch on every tick the input is held.
A just-pressed or just-released check runs its branch once per transition.

For example, this applies horizontal force while a direction is held and jumps
once per press when grounded:

```ruby
on tick
  apply_gravity(none)
  if action.left
    force(-550000, 0)
  end
  if action.right
    force(550000, 0)
  end
  if pressed.a and entity.grounded
    jump(192)
  end
end
```

Use `button.left` for the raw controller button or `action.left` for the
input action. Named actions from the game's control map work with `action`,
`pressed`, and `released`. To move an existing `on pressed.jump` stack into
`on tick`, place its commands inside `if pressed.jump`.

Select a tag from the entity's animation menu. This example uses a tag named `jump`. `jump(192)` sets the launch speed to 192 px/s. For direct control, use `force(x, y)` or `impulse(x, y)`. A negative Y value pushes the entity up. `pressed.x` is true on the first tick of a press. Use `action.x` for held input. Optional inputs accept `none` or an omitted trailing argument. Zero is a numeric value.

Start an event with `on`. End it with `end`. Use `if`, `elif`, `else`, and `while`
for control flow. Use `wait(1)` to resume on the next tick. Use a number,
a true or false value, or an expression for a numeric block input. Put text
and engine options in double quotes. Start a comment with `#`.

A local procedure can share a name with a built-in command. If you define `proc walk()`, `walk()` calls your procedure and `builtin.walk(4)` invokes the built-in D-pad movement.

```ruby
on tick
  if pressed.a
    if item.key < 1
      say("Find the key.")
    else
      flag.open = true
    end
  end
end
```

## Types and math

| Type | Literals | Actor variables | Game variables |
| --- | --- | --- | --- |
| Integer | `2`, `-8` | `local.count` | `global.score` |
| Real | `2.0`, `0.5` | `local_real.angle` | `global_real.speed` |
| Boolean | `true`, `false` | `local_bool.ready` | `global_bool.ready`, `flag.ready` |
| String | `"Hello"` | `local_string.title` | `global_string.title` |

Unset variables read as zero, false, or an empty string according to their type.
Use the name picker on a variable block to create a field, flag, or variable for its selected scope.
To rename a local field, open its picker on a Get, Set, or Change block and choose **Rename field…**.
Studio updates matching blocks of the same scope and type in that script.
The picker shows fields from the current script and selected type. Game declarations are available to every script for their declared type.
Blockly preserves variable, constant, routine, and parameter names as entered. WaffleScript uses backticks for names with spaces, punctuation, or non-ASCII letters, for example ``local_real.`Swim speed?```. Escape a literal backtick or backslash with a backslash. Periods are reserved for scope and module separators.
Conditions, logical operators, and boolean assignments or arguments accept
numbers. Zero is false and every other number is true. Read a button with
`button.a` or a mapped action with `action.jump`. `entity.grounded`,
`entity.moving`, and `entity.is_player` are entity conditions. Compare numbers
with `==`, `!=`, `<`, `<=`, `>`, or `>=`. Use `+` to join two strings.

Integer division truncates toward zero. Real division keeps the fraction.
Unary minus negates an integer or real without changing its type. Write
`-global.speed` or `-(a + b)`, or use the **−** block in **Math & logic**.
Dividing by zero returns `0` for integers and `0.0` for reals.
Arithmetic, comparisons, and functions such as `math.clamp` accept mixed
numeric operands. An operation with a real operand uses real precision, so
`5 / 2.0` gives `2.5`. Real variables and inputs accept integers automatically.
For integer variables and inputs, convert reals explicitly with `math.to_integer`,
`math.floor`, `math.ceil`, `math.round`, or `math.trunc`. `math.to_real` explicitly
promotes a value for arithmetic. `math.to_integer` also accepts booleans.
Use an integer count for `repeat` and `wait`.
`math.random_integer(a, b)` and `math.random_real(a, b)` accept bounds in either order. Integer rolls include both bounds. Equal bounds return that value without advancing the random generator.
Use `math.random_chance(25)` for a 25% chance, or `math.random_sign()` to choose `-1` or `1`. Both use the game's seeded random generator.
`math.sign(value)` (the **Sign of** block) accepts an integer or real and returns the integer `-1` for a negative value, `0` for zero, or `1` for a positive value.

`math.random_normal(mean, standard_deviation)` draws a real from a normal distribution. `math.random_normal_integer(mean, standard_deviation)` rounds a draw to the nearest integer, with halves away from zero. A standard deviation of `0` returns the mean before rounding. Draws have no fixed minimum or maximum, so use `math.clamp` when a game mechanic needs limits.

`math.lerp(a, b, fraction)` uses linear interpolation. A fraction of `0` gives `a`, `0.5` gives the midpoint, and `1` gives `b`. Fractions outside that range extrapolate along the same line.

The **Math & logic** palette includes absolute value, min/max, square root, power,
natural log, exponential, sine, cosine, tangent, and inverse trig.
Trig takes degrees and inverse trig returns degrees. Use `math.atan2(y, x)`
for a direction angle. `entity.x_real`, `entity.y_real`, `entity.vx_real`,
`entity.vy_real`, and `entity.health_real` retain fractional values.

```ruby
on tick
  change local_real.angle by 3
  if entity.is_player and button.right
    move_by(1.5, math.sin(local_real.angle))
  end
end
```

## Entity tags

Use the searchable pickers in the **Entities** palette. Entity lookups take
the selected instance name. Tag lookups take the selected tag name.
Target sockets start with a searchable entity lookup and can also
accept a computed result. Use **Game → Variables → Add entity field** to name
a new field and make it available in the pickers. Older scripts can still use
the actor prefix for entity readings.

Add tags such as `enemy`, `patrol`, or `pickup` in **Entities** to use them
for every placement of that type. Add a tag in **Room → Placed entities**
to use it on one placement. Scripts can also query built-in tags such as
`transform`, `sprite`, and `health`. Actors with physics, player input, or
scripts expose `body`, `player`, or `script` respectively.

Open **Entities** in the block palette to find an entity by its instance name
or find the nearest other entity with a tag. Entity IDs are valid within
the current room. A query returns 0 if it finds no match. Check an ID with
`entity.exists` before using it later. Entity writes affect the selected
entity’s typed local variables, so another entity can set a value your own script
reads with `local`, `local_real`, `local_bool`, or `local_string`.

```ruby
on tick
  local.target = entity.nearest_tagged("enemy", 96, "all")
  if pressed.x and entity.exists(local.target)
    add_component(local.target, "alerted")
    set_entity_real(local.target, "speed", 2.5)
    damage_entity(local.target, 1)
    animate_once("attack")
  end
end

on animation_finished
  animate("idle")
end
```

Use **Play animation once** for a clip that should stop on its last frame.
The completion event also fires when a finite clip reaches the end of its
configured repeats.

## Pacing at ledges

Use **Motion → Edge ahead?** to turn a platformer mob before it walks off a ledge.
`physics.edge_ahead(entity.id, "facing", 4)` checks for support four room pixels
past the leading edge of its collider. Choose `"left"` or `"right"` instead if
its script tracks direction separately from `entity.facing`. The check is false
while airborne and uses actual collision shapes, including pixel-shaped tiles.
A drop greater than three pixels counts as an edge.

```ruby
on init
  local.direction = 1
end

on tick
  if local.direction > 0 and physics.edge_ahead(entity.id, "right", 4)
    local.direction = -1
  elif local.direction < 0 and physics.edge_ahead(entity.id, "left", 4)
    local.direction = 1
  end
  velocity(local.direction * 30, entity.vy_real)
end
```

## Falling off the map

Use **On fall of map** in a sprite script. It runs when the sprite passes below the room and no downward room transition covers its position. For a player, a downward room exit takes priority and the event does not run. After the event, players without a custom respawn rule return to their spawn and other sprites are removed, which also runs **When I am destroyed**. Use the event for effects, score changes, or cleanup before the default behavior.

```ruby
on fall
  sound("hit")
  burst("dust", 8)
end
```

## Respawn rules

Scripted spawns are created in batches across ticks. When the spawn queue is full, the requesting script yields and retries. A room transition clears spawns queued for the room you left. Under load, cloning can also yield. The clone handle is available when the next statement runs.

Set `respawn_mode` under **Init properties** for an entity type or with `instance_property` for a single placement. Use `"never"` to keep a defeated instance absent, `"on_entry"` to reset it when the player returns, or `"delay"` with `respawn_ticks` for a timed respawn. A delayed respawn can also wait for `respawn_flag` to match `respawn_when`.

The Entities palette has **Set entity respawn** and **Entity respawns when**
blocks for changing these rules from a script. Set the rule while the entity
is present. Pending respawns are carried in saved games.

Persistent particle emitters preserve their emission phase when a script
sets the same effect each tick. The **Appearance** palette also supports
timed emitters and bursts at an offset. Emission is shared between active
entities when the room hits its particle budget.

## Game menus

Declare named menus in the Game script. Open a menu with `show_menu("pause")`
or open the starting menu from a starting room entity’s `on start` event.
Use Up and Down to highlight an option, A to select it, or B to cancel.
The room is paused while a menu is open.

Handle `on menu_selected` and read `entity.menu_id` and `entity.menu_choice`.
Choices start at 1. Cancel returns 0. Menu labels can use a `text.key` from
**Game → Text**. Use **Collections** to author inventories and item properties.

## Text and languages

In **Game → Text**, add the default language, add a text key, then fill translations
in the other language tables. Use a **Text key** reporter in Blocks or
`text.greeting` in WaffleScript. Dialogue and HUD labels accept strings built
from literals, variables, and keys.

```ruby
on start
  say(text.greeting)
end
```

Open **File → Export…**, choose a format and language, then export once per
language. Each playable export contains the selected text table with missing
entries filled from the default language. The editable project keeps all
translation tables.

The built-in bitmap font includes common accented Latin letters. For other
glyphs, import a custom 96-pixel-wide font sheet. Place extra glyphs after the
96 ASCII cells and list those characters in sheet order in **Game → Display**.
Each row contains 16 cells of 6 × 8 pixels.

## Modules and routines

In the Project sidebar, find **Modules** below **Tilesets** and select **+**.
Enter a name such as `score`. Define a function in
the module. A function returns one expression and takes up to two parameters. Parameters
default to integers. Annotate other types with `: real`, `: boolean`,
or `: string`, as in `def wave(angle: real)`.

```ruby
def bonus(points, multiplier)
  return points * multiplier
end
```

Select the sprite again. Import the module with `use`. Call a module routine
with its qualified name. A procedure contains a stack of commands and takes
up to two parameters.

```ruby
use score

proc award()
  global.points = global.points + score.bonus(5, 2)
  burst("sparks", 8)
end

on tick
  if pressed.b
    award()
  end
end
```

In Blocks, open **Routines**, add **Use module**, and choose the module.
Its functions and procedures then appear in **Routines**. The compiler
expands each call at build time. Use a loop for repeated work. Recursive calls
and circular module imports cause a build error.

Drag a parameter from its routine's header into the body to read it. Number parameters are rounded, booleans are hexagonal, and text parameters are rectangular.

Use `static.count` when a variable should belong to the script that defines it, rather than to the entity running it. In a module, all callers share that module's static state. In an entity script, instances of the same entity type share that script's state. Other scripts and modules can use the same variable name without sharing its value.

`static`, `static_real`, `static_bool`, and `static_string` start at zero, zero, false, and empty text, respectively. They survive calls and room changes and are included in saves. In Blocks, use the **module** or **script** scope in **Variables**.

## Project files

| Path | Contents |
| --- | --- |
| `project.json` | Game settings, rooms, connections, and asset references |
| `assets/sprites/` | Sprite sources in PNG or Aseprite format |
| `assets/tiles/` | Tile sources |
| `assets/audio/` | Sound and music sources |
| `scripts/game.ws` | Game rules, declarations, and startup |
| `scripts/rooms/<id>.ws` | Room settings, instance properties, and room logic |
| `scripts/sprites/<id>.ws` | Entity logic; set `sprites.<id>.script` in the manifest |
| `scripts/tiles/<id>.ws` | Logic shared by all variants of a tile |
| `scripts/modules/<name>.ws` | Shared procedures, functions, and constants |

Studio creates WaffleScript (`.ws`) and opens the **Text** view by default.
Switch to **Blocks** to edit the same script in Blockly. Saving a Blockly edit
that changes the program regenerates its WaffleScript; a layout-only edit keeps
handwritten text and comments. Leave `#@layout` and `#@detached` metadata in place
if you want to preserve block positions and unconnected blocks.

Game, room, entity, and tile scripts can also use the JSON5 form of the Blockly
script tree. Set `gameScript`, `rooms.<id>.script`, `sprites.<id>.script`, or
`tiles.<id>.script` in `project.json` to the source path. For example, a
`scripts/rooms/yard.json5` file can contain:

```json5
{
  // The same values and op names as the Blockly tree.
  events: {
    init: [{op: 'set_room_background', color: '#243851'}],
  },
}
```

Studio opens JSON5 and legacy CBOR scripts in both views and saves them back in
the original format. JSON5 saves rewrite the tree and do not preserve JSON5
comments or formatting. Use WaffleScript for readable code and comments.
Without an explicit Game, Room, or Tile path, Studio tries the default `.ws`
path first, then the legacy `.cbor` path. Modules always use `.ws`. The selected
source format does not change the compiled `.waffle` format. Folder projects and
`.waffleproj` archives use the same internal paths.

### Start from an empty folder

Create `project.json` with one room. No art or script is required to create the
project. This example adds a Game script:

```json
{
  "name": "First Game",
  "start": "yard",
  "tileSize": 16,
  "physicsUnits": "pixels",
  "gameScript": "scripts/game.ws",
  "rooms": {"yard": {"cols": 16, "rows": 12, "view": "top_down", "layers": [], "entities": []}}
}
```

Put this in `scripts/game.ws`:

```wafflescript
on game startup
  set_display_resolution(256, 192)
end

on tick
  draw_text("hello", "Hello, world!", "", "top_left", 8, 8)
end
```

Run `npm run cart -- path/to/project path/to/game.waffle` or open the folder
with `npm start -- --project path/to/project`. After editing files outside
Studio, reopen the script to load the new text. Reopen the project if you also
changed its manifest. See the [block reference](blocks.md) for command names
and arguments and [Climb, Ducky, Climb!](../examples/climb-ducky-climb) for a
complete mixed-source project.

## Desktop export and updates

Open **File → Export…** and select **Linux game** or **Windows game**.
Extract the ZIP. Keep the player and game.waffle together. Start the player.
The game uses the runtime in its folder.

The desktop edition of Studio includes the runtime for its platform. To get
the runtime for another platform, select **Tools → Updates**. Select
the platform, check the release, and install the runtime. Export the game again
to include a newer runtime. Select **Studio** to update the application. Close
the current Studio session before you use the new version.

## Input actions

Register `jump` in **Game → Controls**. Use an event for each change of state. Read `action.jump` in an expression to test whether the action is held. When two controls map to the same action, the release event starts after both controls are released.

```ruby
proc launch(speed)
  jump(speed)
end

on pressed.jump
  launch(8)
end

on released.jump
  local.jump_finished = true
end
```

Use `follow_player(2)` to follow player 2. Use `set_position(x, y)` to move the current instance to a room position in pixels and clear its velocity.


### Item effects

Read `entity.used_item` in an `on use_item` handler to apply an item’s effect. **Item reference** provides a searchable item picker in Blocks. In WaffleScript, compare with `item_key("potion")`.

```ruby
on use_item
  if entity.used_item == item_key("potion")
    flag.potion_used = true
  end
end
```
