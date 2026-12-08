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
    /// Draw one opaque cell for each composited RGBA pixel.
    pub fn draw(
        self,
        profile: ColorProfile,
        background: [u8; 3],
        cell_size: usize,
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

        let [width, height] = size;
        let pale = profile.background([255; 3]);
        let dark = profile.background([0; 3]);
        let background = profile.background(background);
        let backdrop = [background[0], background[1], background[2], 255];
        // At low magnification a full-device-pixel gap would overwhelm the ink.
        let ink_size = cell_size - usize::from(cell_size >= 3);
        for y in 0..height {
            let row = &source[y * source_pitch..][..width * 4];
            for (x, pixel) in row.chunks_exact(4).enumerate() {
                let ink = [pixel[0], pixel[1], pixel[2], 255];
                let start = y * cell_size * target_pitch + x * cell_size * 4;
                if matches!(self, Self::Pixel) {
                    for row in 0..cell_size {
                        let offset = start + row * target_pitch;
                        for (col, pixel) in target[offset..offset + cell_size * 4]
                            .chunks_exact_mut(4)
                            .enumerate()
                        {
                            pixel.copy_from_slice(if row < ink_size && col < ink_size {
                                &ink
                            } else {
                                &backdrop
                            });
                        }
                    }
                    continue;
                }
                let (rows, paper) = {
                    let luminance = luma([ink[0], ink[1], ink[2]]);
                    let paper = if luminance < 32 { pale } else { dark };
                    let contrast = luminance.abs_diff(luma(paper));
                    let code = RAMP[usize::from(contrast) * RAMP.len() / 256];
                    (&CP437[code * CELL_SIZE..][..CELL_SIZE], paper)
                };
                let paper = [paper[0], paper[1], paper[2], 255];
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
    background: &str,
    cell_size: usize,
) -> Result<Vec<u8>, String> {
    if width == 0
        || height == 0
        || width > 512
        || height > 512
        || cell_size == 0
        || (ascii && cell_size != CELL_SIZE)
        || width.saturating_mul(cell_size) > 4096
        || height.saturating_mul(cell_size) > 4096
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
    let pitch = width * cell_size * 4;
    let mut output = vec![0; pitch * height * cell_size];
    mode.draw(
        profile,
        crate::gradient::rgb(background).unwrap_or([23, 24, 41]),
        cell_size,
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
        let output =
            display_cells_frame(&source, 2, 2, true, "original", "#000000", CELL_SIZE).unwrap();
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
        let gap = [217, 203, 179, 255];
        let output = display_cells_frame(
            &[black, white, white, black].concat(),
            2,
            2,
            false,
            "original",
            "#d9cbb3",
            CELL_SIZE,
        )
        .unwrap();
        for (index, pixel) in output.chunks_exact(4).enumerate() {
            assert_eq!(
                pixel,
                if index % 8 == 7 || index / 16 % 8 == 7 {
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
