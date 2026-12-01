# Procedural room styles

Choose **Roguelike** or **Infinite scroll** as the first room when creating a project, or as a template when adding a room. For an existing room, open **Room → Settings → Room generation**. These styles reuse authored room layouts and do not require a generator script. Add a player and movement normally.

## Roguelike

1. Create a top-down entrance and one or more top-down room templates. Use **Duplicate room…** to copy an existing layout, placements, and script without sharing a source file.
2. In the entrance's **Room generation**, set the dungeon columns and rows. Add room templates, set their relative weights, and select their allowed quarter-turns. If the list is empty, the dungeon reuses the entrance.
3. Leave a clear opening at any edge you want to connect. The generator matches overlapping openings in the collision map after applying each candidate room's rotation. Openings can be off center. Their clear area must connect to the room interior, and the overlapping span must fit the entrance's player colliders. The game marks linked openings in green. Walk through a marked opening to travel. By default the seed chooses a connected layout with branches; turn off **Vary the connections between rooms** to connect additional adjacent rooms where their openings fit. The grid is a maximum, not a guarantee: cells stay empty if no template fits.

The entrance is always room 1. The other rooms are independent instances, even when they reuse the same template. A seed fixes each instance's layout, orientation, and encounter rolls. The return doorway uses the same opening and leads to the previous instance, not another roll. The player keeps their state across the dungeon. Generated copies use the template's tiles, collision, and entity positions; entity sprites stay upright. Room scripts still use local coordinates. Do not rely on a fixed scripted door or a hard-coded spawn position for a template that can rotate. The entrance's player placement starts the run; other instances carry that player in through the doorway.

## Encounter tables

In **Game → Encounter tables**, create a table whose outcomes are entity types or **Empty**. Weights are relative: bat 3 and Empty 1 gives a bat in three quarters of the rolls. In **Room → Placed entities**, select a placement and assign the table. Its name and position become the encounter slot. Reuse the same tables across any number of rooms. Do not assign a table to a player start.

A slot's choice is stable for a room instance and saved game. Removing an encounter leaves it cleared for that instance; removing it in one copy does not clear other copies. The player must use the game's normal combat or loot logic to remove an entity.

## Infinite scroll

1. Select **Infinite scroll** and choose a direction and speed in pixels per second. Place the player near the starting edge and give them a way to keep up with the moving camera.
2. Create more sections with **Duplicate room…**. Edit their terrain and encounters, then add them to **Course sections** in the original room. Sections must have the same dimensions and view. The scroll axis must be at least 256 pixels long.
3. Use the section order controls to arrange your route. The engine advances through that order and loops, rerolling encounter slots for each new section. It keeps the player and their motion, previews neighboring terrain and solid collision at the seam, and discards old section state. Scripted entities run in the current section. If the player falls behind or out of view, press A or Start to retry.

Use **Room → Play room** to test the course from its entrance. For a climbing game, choose **Up**, place the start near the bottom, and draw one-way ledges that lead into the next section. The camera and streaming do not replace the player movement or jump script.

## Source and script reference

### Define a room style in WaffleScript or Blockly

Use **Room → Open room script** and put the declarations in **Init room properties**. Define these settings in the Room script or in Settings, not both. When the script owns the settings, Studio shows the compiled values and links back to the script.

```wafflescript
on init
  init_properties
    property room_view = "top_down"
    dungeon_grid(4, 3, true)
    dungeon_template("crypt", 2, 15)
    dungeon_template("hall", 1, 5)
  end
end
```

`dungeon_grid(columns, rows, vary_connections)` sets the grid and whether to vary the links. For `dungeon_template(room_id, weight, rotations)`, the rotation flags are `1` for 0°, `2` for 90°, `4` for 180°, and `8` for 270°. Add the flags to allow multiple angles (`15` allows all four). For an infinite-scroll room, declare `scroll_course("up", 36)` and add each `scroll_section("section_id")` in course order. The entrance is always the first section.

### Control a run at runtime

Use these commands in Game, Room, or entity events:

- `start_room_run(room_id, seed)` starts a fresh run at that generated room's entrance. The room ID can be a string expression. The seed is an integer from `0` to `4294967295`. Starting a run clears that dungeon's saved encounters, not the game's globals or inventory.
- `set_dungeon_auto_doors(false)` disables automatic transitions for the current dungeon. Use `room.has_door("right")` to check for a linked opening and `use_dungeon_door("right")` to travel through it. The generator still chooses the connected layout and handles player arrival and backtracking.
- `set_room_scroll_speed(120)` changes the active course's speed in px/s. Set it to `0` to pause scrolling without pausing gameplay. The speed and automatic-door settings survive room transitions and save/load within the run.
- `room.run_seed()` reports the current run's seed, or `0` outside a run. Use `room.generated()` to check whether a run is active.

### Project file

If you use Settings instead of Room script declarations, the configuration lives in `project.json`, alongside `view`, `layers`, and `entities`:

```json
{
  "generation": {
    "kind": "roguelike",
    "columns": 4,
    "rows": 3,
    "templates": [{"room": "crypt", "weight": 2, "rotations": [0, 90, 180, 270]}]
  }
}
```

An infinite-scroll configuration uses `"kind": "scroll"`, `"direction": "up"` (or `down`, `left`, `right`), `"speed": 36`, and an ordered `"templates"` list of `{"room": "section_id"}` records. A placed entity can reference a project-level table with `"encounter": "den"`, where `"encounters": {"den": {"name": "Bat den", "choices": [{"sprite": "bat", "weight": 3}, {"sprite": null, "weight": 1}]}}`. An inline array of outcomes also works.

In WaffleScript and the Blockly **Room** palette, `room.generated()` reports whether this is a generated room, `room.instance_index()` reports its one-based number, and `room.scroll_distance()` reports distance in pixels. Outside a generated room those reporters return false or zero.

These styles and encounter tables require runtime ABI 28. Cartridges that do not use them still declare only the ABI required by their own features.
