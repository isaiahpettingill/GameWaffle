#[cfg(feature = "wasm")]
use wasm_bindgen::prelude::*;

pub use crate::color_profile::ColorProfile;
#[cfg(feature = "wasm")]
#[wasm_bindgen]
pub fn convert_art(
    name: &str,
    terminal: bool,
    width: usize,
    height: usize,
    rgba: &[u8],
) -> Result<Vec<u8>, String> {
    if width == 0
        || height == 0
        || width > 4096
        || height > 4096
        || width * height * 4 != rgba.len()
    {
        return Err("Invalid RGBA image dimensions or length".into());
    }
    let profile = ColorProfile::parse(name)?;
    let mut rgba = rgba.to_vec();
    convert_layer(profile, terminal, &mut rgba);
    Ok(rgba)
}

/// An occupied terminal cell replaces everything underneath it.
pub fn convert_layer(profile: ColorProfile, terminal: bool, rgba: &mut [u8]) {
    if profile != ColorProfile::Original {
        profile.convert(rgba);
    }
    if terminal {
        for pixel in rgba.chunks_exact_mut(4) {
            if pixel[3] != 0 {
                pixel[3] = 255;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn profiles_use_luminance_nearest_rgb_and_alpha() {
        assert_eq!(ColorProfile::Grayscale.rgb([255, 0, 0]), [76; 3]);
        assert_eq!(ColorProfile::BlackWhite.rgb([0, 255, 0]), [255; 3]);
        assert_eq!(
            ColorProfile::parse("cga").unwrap().rgb([225, 72, 240]),
            [255, 85, 255]
        );
        let mut pixels = [0, 0, 0, 0, 255, 255, 255, 1];
        ColorProfile::TwoBit.convert(&mut pixels);
        assert_eq!(pixels, [255, 255, 255, 0, 0, 0, 0, 255]);
    }

    #[test]
    fn terminal_artwork_replaces_occupied_cells_and_preserves_empty_cells() {
        let mut pixels = [120, 15, 4, 0, 20, 40, 60, 1];
        convert_layer(ColorProfile::Original, true, &mut pixels);
        assert_eq!(pixels, [120, 15, 4, 0, 20, 40, 60, 255]);
    }
}
