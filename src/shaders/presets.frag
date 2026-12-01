#version 450
layout(location = 1) in vec2 uv;
layout(location = 0) out vec4 outputColor;
layout(set = 2, binding = 0) uniform sampler2D screen;
layout(std140, set = 3, binding = 0) uniform Parameters {
    vec2 resolution;
    float time;
    float delta_time;
    int preset;
    float strength;
    float spacing; // Also marks a saved explicit heading for profiles that have no spacing control.
    float speed;
    vec3 tint;
    float radius; // Vignette radius or the directional presets' angle in degrees.
    vec2 room_origin;
    vec2 room_resolution;
} params;

float noise(vec2 p) {
    return fract(sin(dot(p,vec2(12.9898,78.233))) * 43758.5453);
}

vec2 heading(float degrees) {
    float angle = radians(mod(degrees, 360.0));
    return vec2(cos(angle), sin(angle));
}

vec2 headingWithDefault(float legacy) {
    return heading(params.spacing == 0.0 ? legacy : params.radius);
}

vec2 litCoordinates(vec2 world, vec2 extent, vec2 direction) {
    vec2 across = vec2(direction.y, -direction.x);
    vec2 centered = world - 0.5 * extent;
    return 0.5 + vec2(dot(centered, across), dot(centered, direction))
        / vec2(dot(extent, abs(across)), dot(extent, abs(direction)));
}

float precipitationCoverage(vec2 world, bool rain) {
    vec2 direction = headingWithDefault(rain ? 96.0 : 63.0);
    vec2 across = vec2(direction.y, -direction.x);
    vec2 size = rain ? vec2(9.0, 12.0) : vec2(9.0);
    vec2 p = vec2(dot(world, across), dot(world, direction) - params.time * params.speed * (rain ? 228.0 : 80.0));
    vec2 cell = floor(p / size);
    float seed = noise(cell);
    vec2 jitter = (vec2(noise(cell + vec2(1.0, 5.0)), noise(cell + vec2(6.0, 2.0))) - 0.5) * 3.0;
    vec2 delta = mod(p, size) - 0.5 * size - jitter;
    if (rain) {
        float halfLength = 2.0 + 1.7 * seed;
        return step(0.83, seed) * (1.0 - smoothstep(0.25, 0.9, abs(delta.x)))
            * (1.0 - smoothstep(halfLength - 0.8, halfLength, abs(delta.y)));
    }
    return step(0.87, seed) * (1.0 - smoothstep(0.3, 1.15, length(delta)));
}

float windCoverage(vec2 position, float amount) {
    vec2 size = vec2(80.0, 72.0);
    vec2 cell = floor(position / size);
    float seed = noise(cell);
    float time = params.time * params.speed * (0.5 + 0.2 * seed) + seed * 19.0;
    float phase = fract(time);
    vec2 gust = cell + vec2(floor(time) * 13.0, 0.0);
    float variation = noise(gust + vec2(9.0, 41.0));
    vec2 center = vec2(noise(gust + vec2(4.0, 21.0)), noise(gust + vec2(32.0, 6.0)));
    vec2 direction = heading(params.radius);
    vec2 local = mod(position, size) - size * 0.5 - (center - 0.5) * 8.0;
    local -= direction * (phase - 0.5) * (15.0 + 15.0 * amount);
    float halfLength = (8.0 + 7.0 * variation) * (0.65 + 0.35 * amount);
    float along = dot(local, direction) / halfLength;
    float taper = max(0.0, 1.0 - abs(along));
    float bend = taper * (variation - 0.5) * 5.0;
    float across = dot(local, vec2(-direction.y, direction.x)) - bend;
    float edge = 1.0 - smoothstep(0.0, 0.35 + 0.75 * taper, abs(across));
    float fade = smoothstep(0.0, 0.22, phase) * (1.0 - smoothstep(0.57, 1.0, phase));
    float density = smoothstep(0.0, 0.28, amount * 0.8 + 0.2 - seed);
    return 0.64 * taper * edge * fade * density;
}

void main() {
    vec2 at = uv;
    vec2 world = uv * params.resolution + params.room_origin;
    vec2 extent = params.room_resolution.x > 0.0 ? params.room_resolution : params.resolution;
    vec2 room_uv = world / extent;
    float amount = clamp(params.strength / 100.0, 0.0, 1.0);
    float spacing = max(2.0, params.spacing);
    if (params.preset == 4) {
        vec2 direction = heading(params.radius);
        float phase = dot(world, vec2(-direction.y, direction.x)) / spacing + params.time * params.speed;
        at += direction * sin(6.2831853 * phase) * 12.0 * amount / max(vec2(1.0), params.resolution);
    }
    vec4 color = texture(screen, at);
    vec2 pixel = floor(world);
    float coverage = 1.0;
    if (params.preset == 1 || params.preset == 2) {
        vec2 direction = heading(params.radius);
        float row = dot(pixel, vec2(-direction.y, direction.x));
        coverage = step(spacing - 1.0, mod(row, spacing));
        if (params.preset == 2) {
            coverage = max(coverage, step(spacing - 1.0, mod(dot(pixel, direction), spacing)));
        }
    } else if (params.preset == 3) {
        coverage = smoothstep(clamp(params.radius / 100.0,0.0,0.95), 1.414, length(room_uv * 2.0 - 1.0));
    } else if (params.preset == 4) {
        coverage = 0.0;
    } else if (params.preset == 5) {
        vec2 fog = litCoordinates(world, extent, headingWithDefault(90.0));
        coverage = 0.14 + 0.70 * smoothstep(0.34, 1.0, fog.y + 0.04 * sin(fog.x * 12.0 + params.time * params.speed));
    } else if (params.preset == 6) {
        vec2 light = litCoordinates(world, extent, headingWithDefault(65.0));
        float offset = light.x - 0.45;
        coverage = exp(-160.0 * offset * offset) * (1.0 - 0.72 * light.y);
    } else if (params.preset == 7) {
        vec2 delta = room_uv - vec2(0.25,0.27);
        coverage = 0.7 * exp(-600.0 * dot(delta,delta)) + 0.3 * exp(-90.0 * dot(delta,delta));
    } else if (params.preset >= 8 && params.preset <= 9) {
        coverage = precipitationCoverage(world, params.preset == 9);
    } else if (params.preset == 10) {
        coverage = windCoverage(world, amount);
    } else if (params.preset == 11) {
        vec2 offset = 0.33 / max(vec2(1.0), params.resolution);
        vec3 smoothed = 0.25*(texture(screen,uv-offset).rgb+texture(screen,uv+offset).rgb
            +texture(screen,uv+vec2(offset.x,-offset.y)).rgb+texture(screen,uv+vec2(-offset.x,offset.y)).rgb);
        outputColor = vec4(mix(color.rgb,smoothed,amount),color.a);
        return;
    }
    outputColor = vec4(mix(color.rgb, params.tint, amount * coverage), color.a);
}
