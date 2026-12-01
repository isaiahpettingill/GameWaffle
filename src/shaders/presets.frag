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
    float spacing;
    float speed;
    vec3 tint;
    float radius; // Vignette radius or wind direction in degrees.
    vec2 room_origin;
    vec2 room_resolution;
} params;

float noise(vec2 p) {
    return fract(sin(dot(p,vec2(12.9898,78.233))) * 43758.5453);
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
    float angle = radians(mod(params.radius, 360.0));
    vec2 direction = vec2(cos(angle), sin(angle));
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
    if (params.preset == 4)
        at.x += sin(6.2831853 * (world.y / spacing + params.time * params.speed))
            * (12.0 * amount / max(1.0,params.resolution.x));
    vec4 color = texture(screen, at);
    vec2 pixel = floor(world);
    float coverage = 1.0;
    if (params.preset == 1) {
        coverage = step(spacing - 1.0, mod(pixel.y,spacing));
    } else if (params.preset == 2) {
        coverage = max(step(spacing - 1.0, mod(pixel.y,spacing)),step(spacing - 1.0,mod(pixel.x,spacing)));
    } else if (params.preset == 3) {
        coverage = smoothstep(clamp(params.radius / 100.0,0.0,0.95), 1.414, length(room_uv * 2.0 - 1.0));
    } else if (params.preset == 4) {
        coverage = 0.0;
    } else if (params.preset == 5) {
        coverage = 0.14 + 0.70 * smoothstep(0.34,1.0,room_uv.y + 0.04 * sin(room_uv.x * 12.0 + params.time * params.speed));
    } else if (params.preset == 6) {
        vec2 light = room_uv - vec2(0.22 + room_uv.y * 0.46,0.0);
        coverage = exp(-160.0 * light.x * light.x) * (1.0 - 0.72 * room_uv.y);
    } else if (params.preset == 7) {
        vec2 delta = room_uv - vec2(0.25,0.27);
        coverage = 0.7 * exp(-600.0 * dot(delta,delta)) + 0.3 * exp(-90.0 * dot(delta,delta));
    } else if (params.preset >= 8 && params.preset <= 9) {
        vec2 direction = params.preset == 9 ? vec2(-2.0,19.0) : vec2(3.0,6.0);
        vec2 p = pixel - direction * floor(params.time * params.speed * 12.0);
        vec2 cell = floor(p / 9.0), detail = mod(p,9.0);
        float seed = noise(cell), start = 2.0 + floor(seed * 4.0);
        coverage = step(0.87,seed) * step(abs(detail.x - start),0.5)
            * step(abs(detail.y - start),params.preset == 9 ? 2.0 : 0.5);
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
