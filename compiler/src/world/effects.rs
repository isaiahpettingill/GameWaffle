use super::{Images, Result};
use crate::{
    art::Pixels,
    assets::{self, FrameArt},
};
use serde_json::{Value, json};
use std::{collections::BTreeMap, sync::OnceLock};

const ATMOSPHERE: &[&str] = &["fog", "volumetric", "lens_flare", "snow", "rain", "wind"];

pub struct Effects {
    pub ripple: Value,
    pub shader: Value,
    pub hd: i64,
}

pub fn legacy(settings: &Value, images: &mut Images) -> Result<Effects> {
    let mut result = Effects {
        ripple: Value::Null,
        shader: Value::Null,
        hd: 0,
    };
    if settings.is_null() || settings["kind"] == "none" {
        return Ok(result);
    }
    let kind = settings["kind"].as_str().ok_or("Unknown room shader")?;
    if !matches!(
        kind,
        "hd" | "ripple" | "tint" | "scanlines" | "grid" | "vignette"
    ) && !ATMOSPHERE.contains(&kind)
    {
        return Err("Unknown room shader".into());
    }
    let color = settings["color"].as_str().unwrap_or("#000000");
    let color = color
        .strip_prefix('#')
        .filter(|color| color.len() == 6)
        .and_then(|color| u32::from_str_radix(color, 16).ok())
        .ok_or("Choose a six-digit shader color")?;
    let strength = field(settings, "strength", 0, 100, 35)?;
    let spacing = field(settings, "spacing", 2, 12, 3)? as u32;
    let radius = field(settings, "radius", 0, 95, 55)? as f64 / 100.0;
    if ATMOSPHERE.contains(&kind) {
        result.shader = json!({"kind":kind,"strength":field(settings,"strength",0,100,55)?});
        preset(kind, images)?;
    } else if kind == "hd" {
        result.hd = strength;
    } else if strength > 0 && kind == "ripple" {
        let wavelength = field(settings, "wavelength", 8, 128, 32)?;
        let speed = field(settings, "speed", 0, 8, 1)?;
        result.ripple = json!([
            (strength * 12).div_euclid(100) + i64::from(strength * 12 % 100 != 0),
            wavelength,
            speed
        ]);
    } else if strength > 0 {
        masks(
            kind,
            color,
            strength as f64 / 100.0,
            spacing,
            radius,
            "post",
            images,
        );
    }
    Ok(result)
}

fn field(settings: &Value, key: &str, min: i64, max: i64, default: i64) -> Result<i64> {
    if settings[key].is_null() {
        return Ok(default);
    }
    assets::whole(&settings[key], min, max, &format!("room shader {key}"))
}

pub fn preset(kind: &str, images: &mut Images) -> Result<()> {
    static CACHE: OnceLock<BTreeMap<&'static str, Images>> = OnceLock::new();
    if matches!(kind, "none" | "hd" | "ripple" | "snow" | "rain" | "wind") {
        return Ok(());
    }
    let presets = CACHE.get_or_init(|| {
        let mut presets = BTreeMap::new();
        for kind in [
            "fog",
            "volumetric",
            "lens_flare",
            "tint",
            "scanlines",
            "grid",
            "vignette",
        ] {
            let prefix = format!("shader/{kind}");
            let mut images = Images::new();
            if ATMOSPHERE.contains(&kind) {
                images.insert(format!("{prefix}/screen"), atmosphere(kind));
            } else {
                masks(kind, 0, 1.0, 3, 0.55, &prefix, &mut images);
            }
            presets.insert(kind, images);
        }
        presets
    });
    let preset = presets.get(kind).ok_or("Unknown room shader")?;
    images.extend(
        preset
            .iter()
            .map(|(name, image)| (name.clone(), image.clone())),
    );
    Ok(())
}

fn color(rgba: u32) -> [u8; 3] {
    [(rgba >> 16) as u8, (rgba >> 8) as u8, rgba as u8]
}

fn mask(
    width: u32,
    height: u32,
    rgb: [u8; 3],
    mut opacity: impl FnMut(u32, u32) -> f64,
) -> FrameArt {
    let mut data = Vec::with_capacity((width * height * 4) as usize);
    for y in 0..height {
        for x in 0..width {
            data.extend(rgb);
            data.push((opacity(x, y) * 255.0).round().clamp(0.0, 255.0) as u8);
        }
    }
    FrameArt {
        width,
        height,
        pixels: Pixels::owned(data),
    }
}

fn masks(
    kind: &str,
    rgb: u32,
    strength: f64,
    spacing: u32,
    radius: f64,
    prefix: &str,
    images: &mut Images,
) {
    if kind == "tint" {
        images.insert(
            format!("{prefix}/screen"),
            mask(1, 1, color(rgb), |_, _| strength),
        );
    }
    if matches!(kind, "scanlines" | "grid") {
        images.insert(
            format!("{prefix}/rows"),
            mask(1, 512, color(rgb), |_, y| {
                if y % spacing == spacing - 1 {
                    strength
                } else {
                    0.0
                }
            }),
        );
    }
    if kind == "grid" {
        images.insert(
            format!("{prefix}/columns"),
            mask(512, 1, color(rgb), |x, _| {
                if x % spacing == spacing - 1 {
                    strength
                } else {
                    0.0
                }
            }),
        );
    }
    if kind == "vignette" {
        images.insert(
            format!("{prefix}/screen"),
            mask(128, 128, color(rgb), |x, y| {
                let distance = ((f64::from(x) - 63.5) / 63.5).hypot((f64::from(y) - 63.5) / 63.5);
                let t = ((distance - radius) / (1.42 - radius)).clamp(0.0, 1.0);
                strength * t * t * (3.0 - 2.0 * t)
            }),
        );
    }
}

fn atmosphere(kind: &str) -> FrameArt {
    let rgb = match kind {
        "fog" => [197, 212, 224],
        "volumetric" => [255, 224, 168],
        _ => [255, 215, 175],
    };
    mask(128, 128, rgb, |x, y| {
        let (u, v) = (f64::from(x) / 127.0, f64::from(y) / 127.0);
        let gaussian = |x: f64, y: f64, r: f64| (-(x * x + y * y) / (r * r)).exp();
        match kind {
            "fog" => {
                let bank =
                    (v - 0.34 - 0.045 * (u * 12.0).sin() - 0.025 * (u * 29.0).sin()).max(0.0);
                0.12 + 0.76 * bank
            }
            "volumetric" => {
                let ray = |origin, width| gaussian(u - origin - v * 0.47, 0.0, width * (1.0 + v));
                (0.42 * ray(0.13, 0.044) + 0.30 * ray(0.25, 0.025) + 0.32 * ray(0.39, 0.055))
                    * (1.0 - 0.69 * v)
            }
            _ => {
                let (x0, y0) = (u - 0.24, v - 0.29);
                let glare = 0.42 * gaussian(x0, y0, 0.06) + 0.61 * gaussian(x0, y0, 0.015);
                let streak = 0.24 * gaussian(x0 * 0.17, y0, 0.023);
                let ghosts = 0.23 * gaussian(u - 0.52, v - 0.46, 0.034)
                    + 0.15 * gaussian(u - 0.64, v - 0.53, 0.018)
                    + 0.16 * gaussian(u - 0.82, v - 0.64, 0.06);
                glare + streak + ghosts
            }
        }
    })
}
