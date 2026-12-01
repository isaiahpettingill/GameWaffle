fn sample(seed: u32) -> f32 {
    let mixed = (seed ^ (seed >> 16)).wrapping_mul(0x7feb_352d);
    let mixed = (mixed ^ (mixed >> 15)).wrapping_mul(0x846c_a68b);
    ((mixed ^ (mixed >> 16)) >> 8) as f32 / 16_777_216.0
}

/// Emit short, tapered strokes in view pixels for the stock wind effect.
pub fn wind_strokes(
    width: u32,
    height: u32,
    tick: u32,
    angle: f32,
    strength: u8,
    mut emit: impl FnMut([f32; 4], f32),
) {
    if strength == 0 {
        return;
    }
    let amount = f32::from(strength.min(100)) / 100.0;
    let (dy, dx) = angle.to_radians().sin_cos();
    let count = ((width as f32 * height as f32 / 2100.0).clamp(6.0, 64.0) * amount).ceil() as u32;
    for i in 0..count {
        let seed = i * 11;
        let lifetime = 82 + (sample(seed) * 55.0) as u32;
        let age = tick.wrapping_add((sample(seed + 1) * 1024.0) as u32);
        let phase = (age % lifetime) as f32 / lifetime as f32;
        let wind = seed.wrapping_add((age / lifetime).wrapping_mul(12973));
        let random = |offset| sample(wind.wrapping_add(offset));
        let travel = phase * (45.0 + 70.0 * amount);
        let x = random(2) * width as f32 + dx * (travel - 24.0);
        let y = random(3) * height as f32 + dy * (travel - 24.0);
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

/// Emit short screen-space trails for rain, or one-pixel flakes for snow.
pub fn precipitation_strokes(
    size: [u32; 2],
    tick: u32,
    angle: f32,
    strength: u8,
    snow: bool,
    mut emit: impl FnMut([f32; 4], f32),
) {
    let strength = strength.min(100);
    let limit = if snow { 80_u32 } else { 120 };
    let count = (limit * u32::from(strength)).div_ceil(100);
    let opacity = f32::from(65 + u16::from(strength) * 110 / 100) / 255.0;
    let (dy, dx) = f64::from(angle).to_radians().sin_cos();
    let extent = size.map(|axis| f64::from(axis) + 16.0);
    for i in 0..count {
        let seed = i * 7 + 3;
        let travel = f64::from(tick) * f64::from(sample(seed + 2) + if snow { 0.6 } else { 4.0 });
        let wrap = |axis: usize, offset: f64, seed| {
            (f64::from(sample(seed)) * extent[axis] + offset).rem_euclid(extent[axis]) as f32 - 8.0
        };
        let x = wrap(0, dx * travel, seed);
        let y = wrap(1, dy * travel, seed + 1);
        let length = if snow { 1 + i % 2 } else { 5 + i % 4 } as f32;
        emit(
            [x, y, x - dx as f32 * length, y - dy as f32 * length],
            opacity,
        );
    }
}

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen]
pub fn wind_segments(width: u32, height: u32, tick: u32, angle: f32, strength: u8) -> Vec<f32> {
    let mut segments = Vec::new();
    wind_strokes(width, height, tick, angle, strength, |line, alpha| {
        segments.extend([line[0], line[1], line[2], line[3], alpha]);
    });
    segments
}

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen]
pub fn precipitation_segments(
    width: u32,
    height: u32,
    tick: u32,
    angle: f32,
    strength: u8,
    snow: bool,
) -> Vec<f32> {
    let mut segments = Vec::new();
    precipitation_strokes(
        [width, height],
        tick,
        angle,
        strength,
        snow,
        |line, alpha| {
            segments.extend([line[0], line[1], line[2], line[3], alpha]);
        },
    );
    segments
}
