use crate::color_profile::{ColorProfile, luma};
use wasm_bindgen::prelude::wasm_bindgen;

pub const CELL_SIZE: usize = 8;
pub const DISPLAY_CELLS_ABI: u32 = 39;
const CP437: &[u8; 256 * CELL_SIZE] = include_bytes!("../../asset-codec/data/cp437-8x8.bin");

const GLYPHS: [[[u32; CELL_SIZE]; CELL_SIZE]; 6] = {
    let codes = [b'.', b':', 0xb0, b'+', 0xb1, 0xb2];
    let mut patterns = [[[0; CELL_SIZE]; CELL_SIZE]; 6];
    let mut glyph = 0;
    while glyph < codes.len() {
        let mut row = 0;
        while row < CELL_SIZE {
            let bits = CP437[codes[glyph] as usize * CELL_SIZE + row];
            let mut col = 0;
            while col < CELL_SIZE {
                if bits & (0x80 >> col) != 0 {
                    patterns[glyph][row][col] = u32::MAX;
                }
                col += 1;
            }
            row += 1;
        }
        glyph += 1;
    }
    patterns
};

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
        let [width, height] = size;
        if matches!(self, Self::Pixel) {
            let background = profile.background(background);
            let paper = [background[0], background[1], background[2], 255];
            let gaps = cell_size >= 3;
            let ink_size = cell_size - usize::from(gaps);
            let line_width = width * cell_size * 4;
            for y in 0..height {
                let start = y * cell_size * target_pitch;
                let row = &source[y * source_pitch..][..width * 4];
                for (pixel, cell) in row.chunks_exact(4)
                    .zip(target[start..start + line_width].chunks_exact_mut(cell_size * 4))
                {
                    let ink = [pixel[0], pixel[1], pixel[2], 255];
                    for col in cell[..ink_size * 4].chunks_exact_mut(4) {
                        col.copy_from_slice(&ink);
                    }
                    if gaps { cell[ink_size * 4..].copy_from_slice(&paper); }
                }
                for row in 1..ink_size {
                    target.copy_within(start..start + line_width, start + row * target_pitch);
                }
                if gaps {
                    let last = start + ink_size * target_pitch;
                    for pixel in target[last..last + line_width].chunks_exact_mut(4) {
                        pixel.copy_from_slice(&paper);
                    }
                }
            }
            return;
        }

        let to_word = |[r, g, b]: [u8; 3]| u32::from_ne_bytes([r, g, b, 255]);
        let pale = profile.background([255; 3]);
        let dark = profile.background([0; 3]);
        let papers = [(luma(dark), to_word(dark)), (luma(pale), to_word(pale))];
        for y in 0..height {
            let row = &source[y * source_pitch..][..width * 4];
            for (x, pixel) in row.chunks_exact(4).enumerate() {
                let rgb = [pixel[0], pixel[1], pixel[2]];
                let ink = to_word(rgb);
                let luminance = luma(rgb);
                let (paper_luma, paper) = papers[usize::from(luminance < 32)];
                let glyph = &GLYPHS[usize::from(luminance.abs_diff(paper_luma)) * GLYPHS.len() / 256];
                let start = y * CELL_SIZE * target_pitch + x * CELL_SIZE * 4;
                for (row, mask) in glyph.iter().enumerate() {
                    let offset = start + row * target_pitch;
                    for (pixel, mask) in target[offset..offset + CELL_SIZE * 4].chunks_exact_mut(4).zip(mask) {
                        pixel.copy_from_slice(&((ink & mask) | (paper & !mask)).to_ne_bytes());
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
