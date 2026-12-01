# Climb, Ducky, Climb!

Climb Everest as a duck with one wingbeat. This GameWaffle remake uses the original 112-jump Timed route and fixed-point movement from [the Game Boy Color game](https://github.com/isaiahpettingill/retro_games/tree/main/everest-little-wings). Land on the summit flag to finish, or try Hard mode for a new, endless route with a rising camera.

## Play or edit

[Download the cartridge](download/Climb-Ducky-Climb.waffle) and open it in the GameWaffle player (including the v0.3.0 Android app).

From the GameWaffle repository root, after `npm run build`:

```sh
npm start -- --project examples/climb-ducky-climb
npm run cart -- examples/climb-ducky-climb web-built/climb-ducky-climb.waffle
npm run export:web -- examples/climb-ducky-climb web-built/climb-ducky-climb.html
```

In Studio, choose **Play game**. In **Code**, switch between **Text** and **Blocks**. `scripts/game.ws` has the game state and presentation; `scripts/sprites/duck.ws` runs the controls and physics. `scripts/rooms/everest.json5` shows the alternative structured script format. The shared rules live in `scripts/modules/`.

| GameWaffle action | Default keyboard | Use |
| --- | --- | --- |
| Left / Right | Left / Right | Walk or steer |
| A | Z | Jump, or flap on a second press while airborne |
| B | X | One wingbeat in the air; tap early to queue it |
| START | Enter | Start or continue Timed mode, pause, or resume |
| X | C | Start Hard mode; hold to recall the Timed camp |
| Up | Up | Toggle sound while paused |

The title screen has a field guide on A. If you landed at a higher camp, START continues from it, and B offers to start a new climb. Use **Save game** and **Load game** in the player to keep camps and scores across sessions. The remake uses GameWaffle save slots rather than Game Boy battery RAM.

Ice has less traction. Green ledges move, brown shale crumbles and reforms, and flashes warn of falling icicles. Long falls cause a tumble without fall damage. The sky changes with time in Timed mode and with altitude in Hard mode. Hard mode keeps 40 reusable ledge slots and generates new ledges ahead of the camera. It does not need an ever-growing room or tilemap.

## Assets and verification

The original route, editable duck sprite, platform tiles and palettes, background art, and traditional tune arrangements are from commit [`0aa7722`](https://github.com/isaiahpettingill/retro_games/tree/0aa77220b030594aca584f0aff5e7a773d100583/everest-little-wings) under the [0BSD license](LICENSE). The platforms use the original Game Boy Color tiles and RGB555 palettes. A fixed pool of sprites displays them without rebuilding the platform art each frame. Hazards are drawn by script, and the tunes use rendered pulse-wave tracks. Regenerate the imported assets and route with `node examples/climb-ducky-climb/import-original.mjs path/to/everest-little-wings`.

Run `node packaging/check-climb-ducky.mjs` after building GameWaffle. It drives all 112 jumps through the WebAssembly player, checks the summit result and save/restore, and climbs 50 generated Hard ledges to verify that the 40-slot buffer wraps.
