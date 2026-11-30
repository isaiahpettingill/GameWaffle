# Text pixel art

Write a palette and a grid of characters in a `.pixel.json5` file. Compile it to a normal, editable `.aseprite` file:

```sh
npm run pixel-art -- examples/climb-ducky-climb/ledge.pixel.json5 ice.aseprite
```

Import the result as a sprite or tile in Studio. To use it as a tile, match the project's tile width and height. Use `.` for transparency and one printable character for each other color. Every row must have exactly `width` characters. Palette entries accept `#RRGGBB` or `#RRGGBBAA`.

For a sprite with more than one layer, list the layer names from back to front, then use `art` instead of `pixels` on each frame. Missing layers are transparent in that frame. The frame's `ms` value sets the duration. Tags use one-based frame numbers and accept `forward`, `reverse`, `ping_pong`, or `ping_pong_reverse`.

```json5
{
  width: 3, height: 3,
  palette: {w: '#ece3c5', r: '#e76143'},
  layers: ['Body', 'Scarf'],
  frames: [
    {ms: 120, art: {Body: ['.w.', 'ww.', 'ww.'], Scarf: ['...', '..r', '...']}},
    {ms: 120, art: {Body: ['.w.', 'ww.', 'ww.'], Scarf: ['...', '...', '..r']}},
  ],
  tags: [{name: 'Idle', from: 1, to: 2, direction: 'ping_pong'}],
}
```

Keep the text file as the source when you want small diffs and repeatable builds. The command writes Aseprite files; it does not import edits back from Aseprite into JSON5.
