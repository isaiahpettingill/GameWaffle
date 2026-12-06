#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ColorProfile {
    #[default]
    Original,
    Grayscale,
    BlackWhite,
    TwoBit,
    Palette(&'static [[u8; 3]]),
}

impl ColorProfile {
    pub fn parse(name: &str) -> Result<Self, String> {
        Ok(match name {
            "original" => Self::Original,
            "grayscale" => Self::Grayscale,
            "black-white" => Self::BlackWhite,
            "two-bit" => Self::TwoBit,
            "pocket" => {
                Self::Palette(&[[15, 56, 15], [48, 98, 48], [139, 172, 15], [155, 188, 15]])
            }
            "cga" => Self::Palette(&[[0, 0, 0], [85, 255, 255], [255, 85, 255], [255, 255, 255]]),
            "amber" => Self::Palette(&[[24, 12, 4], [98, 48, 10], [196, 105, 23], [255, 217, 128]]),
            _ => return Err(format!("Unknown color profile: {name}")),
        })
    }

    pub fn rgb(self, rgb: [u8; 3]) -> [u8; 3] {
        match self {
            Self::Original => rgb,
            Self::Grayscale => [luma(rgb); 3],
            Self::BlackWhite => [if luma(rgb) >= 128 { 255 } else { 0 }; 3],
            Self::TwoBit => [0; 3],
            Self::Palette(palette) => *palette
                .iter()
                .min_by_key(|color| {
                    rgb.iter()
                        .zip(*color)
                        .map(|(&a, &b)| (i32::from(a) - i32::from(b)).pow(2))
                        .sum::<i32>()
                })
                .unwrap(),
        }
    }

    pub fn background(self, rgb: [u8; 3]) -> [u8; 3] {
        if self == Self::TwoBit {
            [255; 3]
        } else {
            self.rgb(rgb)
        }
    }

    pub fn convert(self, rgba: &mut [u8]) {
        for pixel in rgba.chunks_exact_mut(4) {
            let rgb = self.rgb(pixel[..3].try_into().unwrap());
            if self == Self::TwoBit {
                pixel[3] = if pixel[3] == 0 { 0 } else { 255 };
                let shade = 255 - pixel[3];
                pixel[..3].fill(shade);
            } else {
                pixel[..3].copy_from_slice(&rgb);
            }
        }
    }
}

pub(crate) fn luma([r, g, b]: [u8; 3]) -> u8 {
    ((299 * u32::from(r) + 587 * u32::from(g) + 114 * u32::from(b) + 500) / 1000) as u8
}
