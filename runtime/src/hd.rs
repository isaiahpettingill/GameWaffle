// Scale2x corner reconstruction. Blend only the subpixels that change.
use wasm_bindgen::prelude::*;

pub fn scale(
    src: &[u8],
    w: usize,
    h: usize,
    pitch: usize,
    strength: u8,
    dst: &mut [u8],
    stride: usize,
) {
    if w == 0 || h == 0 {
        return;
    }
    let strength = u16::from(strength.min(100));
    let mix = |center: [u8; 4], corner: [u8; 4]| {
        if strength == 100 {
            return corner;
        }
        std::array::from_fn(|channel| {
            let base = u16::from(center[channel]);
            let edge = u16::from(corner[channel]);
            ((base * (100 - strength) + edge * strength + 50) / 100) as u8
        })
    };
    let pixel = |row: &[u8], x: usize| <[u8; 4]>::try_from(&row[4 * x..][..4]).unwrap();
    for y in 0..h {
        let row = |y: usize| &src[y * pitch..][..w * 4];
        let north = row(y.saturating_sub(1));
        let main = row(y);
        let south = row((y + 1).min(h - 1));
        let (top_out, bottom_out) = dst[2 * y * stride..].split_at_mut(stride);
        for x in 0..w {
            let center = pixel(main, x);
            let mut quad = [center; 4];
            let north = pixel(north, x);
            let south = pixel(south, x);
            if strength > 0 && north != south {
                let west = pixel(main, x.saturating_sub(1));
                let east = pixel(main, (x + 1).min(w - 1));
                if west != east {
                    for (index, (a, b)) in
                        [(north, west), (north, east), (south, west), (south, east)]
                            .into_iter()
                            .enumerate()
                    {
                        if a == b && a != center {
                            quad[index] = mix(center, a);
                        }
                    }
                }
            }
            let offset = 8 * x;
            top_out[offset..offset + 4].copy_from_slice(&quad[0]);
            top_out[offset + 4..offset + 8].copy_from_slice(&quad[1]);
            bottom_out[offset..offset + 4].copy_from_slice(&quad[2]);
            bottom_out[offset + 4..offset + 8].copy_from_slice(&quad[3]);
        }
    }
}

#[wasm_bindgen]
pub fn hd_frame(src: &[u8], w: usize, h: usize, strength: u8) -> Result<Vec<u8>, String> {
    if !(1..=512).contains(&w) || !(1..=512).contains(&h) || src.len() != w * h * 4 {
        return Err("Invalid HD frame size".into());
    }
    let mut dst = vec![0; w * h * 16];
    scale(src, w, h, w * 4, strength, &mut dst, w * 8);
    Ok(dst)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preserves_straight_edges_and_cuts_corners() {
        let source = [255, 255, 0, 255, 0, 0, 0, 0, 0]
            .into_iter()
            .flat_map(|v| [v, v, v, 255])
            .collect::<Vec<_>>();
        let out = hd_frame(&source, 3, 3, 100).unwrap();
        assert_eq!(out[(2 * 6 + 2) * 4], 255);
        assert_eq!(out[(3 * 6 + 3) * 4], 0);
        assert_eq!(out[0], 255);
        let soft = hd_frame(&source, 3, 3, 55).unwrap();
        assert_eq!(soft[(2 * 6 + 2) * 4], 140);
        let raw = hd_frame(&source, 3, 3, 0).unwrap();
        assert_eq!(raw[(2 * 6 + 2) * 4], 0);

        let straight = [51, 58, 51, 58, 51, 58]
            .into_iter()
            .flat_map(|v| [v, v, v, 255])
            .collect::<Vec<_>>();
        let frame = hd_frame(&straight, 2, 3, 55).unwrap();
        assert!(
            frame
                .chunks_exact(16)
                .all(|row| row[0] == 51 && row[4] == 51 && row[8] == 58 && row[12] == 58)
        );
    }
}
