use crate::color_profile::{ColorProfile, luma};
use wasm_bindgen::prelude::wasm_bindgen;

pub const CELL_SIZE: usize = 8;
pub const DISPLAY_CELLS_ABI: u32 = 39;
const CP437: &[u8; 256 * CELL_SIZE] = include_bytes!("../../asset-codec/data/cp437-8x8.bin");

#[derive(Clone, Copy)]
pub enum DisplayCells {
    Ascii,
    Pixel,
}

impl DisplayCells {
    /// Draw one opaque 8×8 cell for each composited RGBA pixel.
    pub fn draw(
        self,
        profile: ColorProfile,
        source: &[u8],
        size: [usize; 2],
        source_pitch: usize,
        target: &mut [u8],
        target_pitch: usize,
    ) {
        const RAMP: [usize; 6] = [
            b'.' as usize,
            b':' as usize,
            0xb0,
            b'+' as usize,
            0xb1,
            0xb2,
        ];
        const PIXEL: [u8; CELL_SIZE] = [0xfc, 0xfc, 0xfc, 0xfc, 0xfc, 0xfc, 0, 0];
        let [width, height] = size;
        let pale = profile.background([255; 3]);
        let dark = profile.background([0; 3]);
        for y in 0..height {
            let row = &source[y * source_pitch..][..width * 4];
            for (x, pixel) in row.chunks_exact(4).enumerate() {
                let ink = [pixel[0], pixel[1], pixel[2], 255];
                let (rows, paper) = match self {
                    Self::Ascii => {
                        let luminance = luma([ink[0], ink[1], ink[2]]);
                        let paper = if luminance < 32 { pale } else { dark };
                        let contrast = luminance.abs_diff(luma(paper));
                        let code = RAMP[usize::from(contrast) * RAMP.len() / 256];
                        (&CP437[code * CELL_SIZE..][..CELL_SIZE], paper)
                    }
                    Self::Pixel => (&PIXEL[..], [176; 3]),
                };
                let paper = [paper[0], paper[1], paper[2], 255];
                let start = y * CELL_SIZE * target_pitch + x * CELL_SIZE * 4;
                for (row, &bits) in rows.iter().enumerate() {
                    let offset = start + row * target_pitch;
                    for (col, pixel) in target[offset..offset + CELL_SIZE * 4]
                        .chunks_exact_mut(4)
                        .enumerate()
                    {
                        pixel.copy_from_slice(if bits & (0x80 >> col) != 0 {
                            &ink
                        } else {
                            &paper
                        });
                    }
                }
            }
        }
    }
}

#[wasm_bindgen]
pub fn display_cells_frame(
    pixels: &[u8],
    width: usize,
    height: usize,
    ascii: bool,
    profile: &str,
) -> Result<Vec<u8>, String> {
    if width == 0
        || height == 0
        || width > 512
        || height > 512
        || pixels.len() != width * height * 4
    {
        return Err("Invalid display grid dimensions".into());
    }
    let profile = ColorProfile::parse(profile)?;
    let mode = if ascii {
        DisplayCells::Ascii
    } else {
        DisplayCells::Pixel
    };
    let pitch = width * CELL_SIZE * 4;
    let mut output = vec![0; pitch * height * CELL_SIZE];
    mode.draw(
        profile,
        pixels,
        [width, height],
        width * 4,
        &mut output,
        pitch,
    );
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_source_pixel_gets_its_own_cp437_cell() {
        let source = [
            255, 0, 0, 255, 0, 255, 0, 255, 0, 64, 255, 255, 255, 255, 255, 255,
        ];
        let output = display_cells_frame(&source, 2, 2, true, "original").unwrap();
        assert_eq!(output.len(), 16 * 16 * 4);
        for (index, ink) in source.chunks_exact(4).enumerate() {
            let mut glyph = [0_u8; 8];
            for (row, bits) in glyph.iter_mut().enumerate() {
                let start = ((index / 2 * 8 + row) * 16 + index % 2 * 8) * 4;
                for (col, pixel) in output[start..start + 32].chunks_exact(4).enumerate() {
                    if pixel == ink {
                        *bits |= 0x80 >> col;
                    } else {
                        assert_eq!(pixel, [0, 0, 0, 255]);
                    }
                }
            }
            assert_ne!(glyph, [0; 8]);
            assert!(CP437.chunks_exact(8).any(|entry| entry == glyph));
        }
    }

    #[test]
    fn pixel_cells_have_horizontal_and_vertical_gaps() {
        let black = [0, 0, 0, 255];
        let white = [255; 4];
        let gap = [176, 176, 176, 255];
        let output = display_cells_frame(
            &[black, white, white, black].concat(),
            2,
            2,
            false,
            "black-white",
        )
        .unwrap();
        for (index, pixel) in output.chunks_exact(4).enumerate() {
            assert_eq!(
                pixel,
                if index % 8 >= 6 || index / 16 % 8 >= 6 {
                    gap
                } else if (index % 16 < 8) == (index / 16 < 8) {
                    black
                } else {
                    white
                }
            );
        }
    }
}
