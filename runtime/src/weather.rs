use crate::ShaderKind;

const TILE: [i32; 2] = [320, 180];

fn sample(seed: u32) -> f32 {
    let mixed = (seed ^ (seed >> 16)).wrapping_mul(0x7feb_352d);
    let mixed = (mixed ^ (mixed >> 15)).wrapping_mul(0x846c_a68b);
    ((mixed ^ (mixed >> 16)) >> 8) as f32 / 16_777_216.0
}

fn wind_tile(seed: u32, tick: u32, angle: f32, strength: u8, mut emit: impl FnMut([f32; 4], f32)) {
    if strength == 0 {
        return;
    }
    let amount = f32::from(strength.min(100)) / 100.0;
    let (dy, dx) = angle.to_radians().sin_cos();
    let count = ((TILE[0] * TILE[1]) as f32 / 2100.0 * amount).ceil() as u32;
    for i in 0..count {
        let gust = seed.wrapping_add(i * 11);
        let lifetime = 82 + (sample(gust) * 55.0) as u32;
        let age = tick.wrapping_add((sample(gust.wrapping_add(1)) * 1024.0) as u32);
        let phase = (age % lifetime) as f32 / lifetime as f32;
        let wind = gust.wrapping_add((age / lifetime).wrapping_mul(12973));
        let random = |offset| sample(wind.wrapping_add(offset));
        let travel = phase * (45.0 + 70.0 * amount);
        let x = random(2) * TILE[0] as f32 + dx * (travel - 24.0);
        let y = random(3) * TILE[1] as f32 + dy * (travel - 24.0);
        let length = (14.0 + 23.0 * random(4)) * (0.7 + 0.55 * amount);
        let bend = (random(5) - 0.5) * 7.0;
        let opacity = 0.55 * amount * (phase * 5.0).min(1.0) * ((1.0 - phase) * 4.0).min(1.0);
        let point = |t: f32| {
            let curve = bend * 4.0 * t * (1.0 - t);
            [
                x - dx * t * length - dy * curve,
                y - dy * t * length + dx * curve,
            ]
        };
        let mut from = point(0.0);
        for (segment, taper) in [0.35, 1.0, 0.84, 0.56, 0.26, 0.10].into_iter().enumerate() {
            let to = point((segment + 1) as f32 / 6.0);
            emit([from[0], from[1], to[0], to[1]], opacity * taper);
            from = to;
        }
    }
}

fn precipitation_tile(
    seed: u32,
    [dx, dy]: [f64; 2],
    strength: u8,
    snow: bool,
    mut emit: impl FnMut([f32; 4], f32),
) {
    let strength = strength.min(100);
    let limit = if snow { 80_u32 } else { 120 };
    let count = (limit * u32::from(strength)).div_ceil(100);
    let opacity = f32::from(65 + u16::from(strength) * 110 / 100) / 255.0;
    for i in 0..count {
        let particle = seed.wrapping_add(i * 7 + 3);
        let x = sample(particle) * TILE[0] as f32;
        let y = sample(particle.wrapping_add(1)) * TILE[1] as f32;
        let length = if snow { 1 + i % 2 } else { 5 + i % 4 } as f32;
        emit(
            [x, y, x - dx as f32 * length, y - dy as f32 * length],
            opacity,
        );
    }
}

/// Generate deterministic room-space weather near the viewport and emit it in view pixels.
pub fn weather_strokes(
    kind: ShaderKind,
    [x, y, width, height]: [i32; 4],
    tick: u32,
    direction: Option<f32>,
    strength: u8,
    mut emit: impl FnMut([f32; 4], f32),
) {
    if strength == 0 || width <= 0 || height <= 0 {
        return;
    }
    let (margin, default_direction, speed) = match kind {
        ShaderKind::Wind => (96, 0.0, 0.0),
        ShaderKind::Rain => (9, 84.0, 4.5),
        ShaderKind::Snow => (3, 63.0, 1.0),
        _ => return,
    };
    let angle = direction.unwrap_or(default_direction);
    let (dy, dx) = f64::from(angle).to_radians().sin_cos();
    // Move the precipitation field as a whole. Keep each tile's seed as it
    // moves across the room so the camera never sees drops jump between cells.
    let drift = |axis, period: i32| {
        let distance: f64 = axis * f64::from(tick) * speed;
        let period = f64::from(period);
        (
            distance.div_euclid(period) as i32,
            distance.rem_euclid(period) as f32,
        )
    };
    let (column_offset, phase_x) = drift(dx, TILE[0]);
    let (row_offset, phase_y) = drift(dy, TILE[1]);
    let tiles = |origin: i32, size: i32, period: i32| {
        (origin - margin).div_euclid(period)..=(origin + size + margin).div_euclid(period)
    };
    for row in tiles(y - phase_y.ceil() as i32, height + 1, TILE[1]) {
        for column in tiles(x - phase_x.ceil() as i32, width + 1, TILE[0]) {
            let seed = ((column - column_offset) as u32).wrapping_mul(0x9e37_79b9)
                ^ ((row - row_offset) as u32).wrapping_mul(0x85eb_ca6b);
            let screen_x = (column * TILE[0] - x) as f32 + phase_x;
            let screen_y = (row * TILE[1] - y) as f32 + phase_y;
            let visible = |[x0, y0, x1, y1]: [f32; 4], alpha| {
                let [x0, y0, x1, y1] = [x0 + screen_x, y0 + screen_y, x1 + screen_x, y1 + screen_y];
                if x0.max(x1) >= -1.
                    && y0.max(y1) >= -1.
                    && x0.min(x1) <= width as f32 + 1.
                    && y0.min(y1) <= height as f32 + 1.
                {
                    emit([x0, y0, x1, y1], alpha);
                }
            };
            if kind == ShaderKind::Wind {
                wind_tile(seed, tick, angle, strength, visible);
            } else {
                precipitation_tile(seed, [dx, dy], strength, kind == ShaderKind::Snow, visible);
            }
        }
    }
}

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen]
pub fn weather_segments(
    kind: &str,
    view: &[i32],
    tick: u32,
    direction: Option<f32>,
    strength: u8,
) -> Vec<f32> {
    let mut segments = Vec::new();
    if let (Some(kind), Ok(view)) = (ShaderKind::from_name(kind), view.try_into()) {
        weather_strokes(kind, view, tick, direction, strength, |line, alpha| {
            segments.extend([line[0], line[1], line[2], line[3], alpha]);
        });
    }
    segments
}
