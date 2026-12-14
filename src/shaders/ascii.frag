#version 450
layout(location = 1) in vec2 uv;
layout(location = 0) out vec4 outputColor;
layout(set = 2, binding = 0) uniform sampler2D screen;
layout(std140, set = 3, binding = 0) uniform Parameters {
    vec2 cells;
    vec3 pale;
    vec3 dark;
} params;

// Generated from the CP437 font by packaging/build-ascii-shader.mjs.
const uint rows[12] = uint[12](
    0x00000000u, 0x00303000u, 0x00303000u, 0x00303000u, 0x88228822u, 0x88228822u, 0xfc303000u, 0x00003030u, 0xaa55aa55u, 0xaa55aa55u, 0xeedb77dbu, 0xeedb77dbu
);

uint luma(vec3 color) {
    uvec3 rgb = uvec3(round(color * 255.0));
    return (rgb.r * 299u + rgb.g * 587u + rgb.b * 114u + 500u) / 1000u;
}

void main() {
    vec2 position = min(uv * params.cells, params.cells - vec2(0.0001));
    vec2 within = floor(fract(position) * 8.0);
    vec3 ink = texture(screen, (floor(position) + 0.5) / params.cells).rgb;
    uint luminance = luma(ink);
    bool usePale = luminance < 32u;
    vec3 paper = usePale ? params.pale : params.dark;
    uint paperLuma = luma(paper);
    uint contrast = max(luminance, paperLuma) - min(luminance, paperLuma);
    uint glyph = contrast * 6u / 256u;
    uint row = uint(within.y);
    uint bit = (row % 4u) * 8u + (7u - uint(within.x));
    bool filled = ((rows[glyph * 2u + row / 4u] >> bit) & 1u) != 0u;
    outputColor = vec4(filled ? ink : paper, 1.0);
}
