//! Native artwork decoding, sprite-sheet slicing, and packing.

use crate::generated_cache::GeneratedCache;
use gamewaffle_asset_codec::{decode_aseprite, decode_png, encode_png};
use jpeg_decoder::{Decoder, PixelFormat};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{io::Cursor, ops::Range, sync::Arc};

type Result<T> = std::result::Result<T, String>;
const MAX_SIDE: u32 = 4096;
const COVER_SIZE: u32 = 512;

#[derive(Clone)]
pub struct Pixels {
    bytes: Arc<Vec<u8>>,
    range: Range<usize>,
}

impl Pixels {
    pub(crate) fn owned(bytes: Vec<u8>) -> Self {
        let range = 0..bytes.len();
        Self {
            bytes: Arc::new(bytes),
            range,
        }
    }

    pub fn rgba(&self) -> &[u8] {
        &self.bytes[self.range.clone()]
    }
}

pub struct AnimationFrame {
    pub duration: u16,
    pub pixels: Pixels,
}

pub struct Tag {
    pub name: String,
    pub from: u16,
    pub to: u16,
    pub direction: u8,
    pub repeat: u16,
}

impl Tag {
    pub fn indices(&self) -> Vec<usize> {
        let mut frames: Vec<_> = (usize::from(self.from)..=usize::from(self.to)).collect();
        if matches!(self.direction, 1 | 3) {
            frames.reverse();
        }
        if self.direction >= 2 && frames.len() > 2 {
            let start = frames.len();
            frames.extend_from_within(1..start - 1);
            frames[start..].reverse();
        }
        frames
    }
}

pub struct Art {
    pub width: u32,
    pub height: u32,
    pub frames: Vec<AnimationFrame>,
    pub tags: Vec<Tag>,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Sheet {
    pub frame_width: u32,
    pub frame_height: u32,
    pub rows: Vec<String>,
}

/// Share decoded frames between preview generation, the asset catalog and playtest builds.
pub fn read_cached_art(extension: &str, bytes: &[u8], sheet: Option<&Sheet>) -> Result<Arc<Art>> {
    static CACHE: GeneratedCache<Arc<Art>> = GeneratedCache::new(48 * 1024 * 1024);
    let extension = extension.to_ascii_lowercase();
    let mut hash = Sha256::new();
    hash.update(extension.as_bytes());
    hash.update([0]);
    if let Some(sheet) = sheet.filter(|_| extension == "png") {
        hash.update(serde_json::to_vec(sheet).map_err(|error| error.to_string())?);
    }
    hash.update([0]);
    hash.update(bytes);
    CACHE.get_or_build(hash.finalize().into(), || {
        let art = read_art(&extension, bytes, sheet)?;
        let bytes = art.frames.iter().map(|frame| frame.pixels.rgba().len()).sum();
        Ok((Arc::new(art), bytes))
    })
}

pub fn read_art(extension: &str, bytes: &[u8], sheet: Option<&Sheet>) -> Result<Art> {
    match extension.to_ascii_lowercase().as_str() {
        "ase" | "aseprite" => aseprite(bytes),
        "png" => {
            let decoded = decode_png(bytes)?;
            let (width, height) = (word32(&decoded, 0), word32(&decoded, 4));
            let range = 8..decoded.len();
            let pixels = Pixels {
                bytes: Arc::new(decoded),
                range,
            };
            if let Some(sheet) = sheet {
                return slice_sheet(width, height, pixels.rgba(), sheet);
            }
            Ok(still(width, height, pixels))
        }
        "jpeg" | "jpg" => jpeg(bytes),
        _ => Err("Choose a project image".into()),
    }
}

fn still(width: u32, height: u32, pixels: Pixels) -> Art {
    Art {
        width,
        height,
        frames: vec![AnimationFrame {
            duration: 100,
            pixels,
        }],
        tags: Vec::new(),
    }
}

fn word16(data: &[u8], offset: usize) -> u16 {
    u16::from_le_bytes(data[offset..offset + 2].try_into().unwrap())
}

fn word32(data: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes(data[offset..offset + 4].try_into().unwrap())
}

fn aseprite(bytes: &[u8]) -> Result<Art> {
    let decoded = Arc::new(decode_aseprite(bytes)?);
    let (width, height) = (word32(&decoded, 0), word32(&decoded, 4));
    let count = word32(&decoded, 8) as usize;
    let tag_count = word32(&decoded, 12);
    let mut offset = 16;
    let mut tags = Vec::new();
    for _ in 0..tag_count {
        let length = usize::from(word16(&decoded, offset + 7));
        tags.push(Tag {
            name: String::from_utf8_lossy(&decoded[offset + 9..offset + 9 + length]).into_owned(),
            from: word16(&decoded, offset),
            to: word16(&decoded, offset + 2),
            direction: decoded[offset + 4],
            repeat: word16(&decoded, offset + 5),
        });
        offset += 9 + length;
    }
    let frame_size = (width * height * 4) as usize;
    let mut frames = Vec::with_capacity(count);
    for _ in 0..count {
        let duration = word16(&decoded, offset);
        offset += 2;
        let pixels = Pixels {
            bytes: Arc::clone(&decoded),
            range: offset..offset + frame_size,
        };
        offset += frame_size;
        frames.push(AnimationFrame { duration, pixels });
    }
    Ok(Art {
        width,
        height,
        frames,
        tags,
    })
}

fn jpeg(bytes: &[u8]) -> Result<Art> {
    let mut decoder = Decoder::new(Cursor::new(bytes));
    decoder.set_max_decoding_buffer_size(128 * 1024 * 1024);
    decoder.read_info().map_err(|error| error.to_string())?;
    let info = decoder.info().ok_or("Invalid JPEG dimensions")?;
    let (width, height) = (u32::from(info.width), u32::from(info.height));
    let area = width * height;
    if area == 0 || area > 17_000_000 {
        return Err("JPEG exceeds 17 megapixels".into());
    }
    let raw = decoder.decode().map_err(|error| error.to_string())?;
    let mut rgba = Vec::with_capacity(area as usize * 4);
    for pixel in raw.chunks_exact(info.pixel_format.pixel_bytes()) {
        let color = match info.pixel_format {
            PixelFormat::RGB24 => [pixel[0], pixel[1], pixel[2], 255],
            PixelFormat::L8 => [pixel[0], pixel[0], pixel[0], 255],
            PixelFormat::L16 => {
                let value = (u16::from_ne_bytes([pixel[0], pixel[1]]) >> 8) as u8;
                [value, value, value, 255]
            }
            PixelFormat::CMYK32 => {
                let black = 255 - u16::from(pixel[3]);
                let channel = |value| ((255 - u16::from(value)) * black).div_ceil(255) as u8;
                [channel(pixel[0]), channel(pixel[1]), channel(pixel[2]), 255]
            }
        };
        rgba.extend(color);
    }
    Ok(still(width, height, Pixels::owned(rgba)))
}

fn slice_sheet(width: u32, height: u32, rgba: &[u8], sheet: &Sheet) -> Result<Art> {
    let (w, h) = (sheet.frame_width, sheet.frame_height);
    if w == 0
        || h == 0
        || !width.is_multiple_of(w)
        || !height.is_multiple_of(h)
        || (width / w) * (height / h) > 1024
    {
        return Err(
            "Use a grid that divides the PNG exactly and contains at most 1024 frames".into(),
        );
    }
    let (columns, rows) = (width / w, height / h);
    let unique: std::collections::HashSet<_> = sheet.rows.iter().collect();
    if sheet.rows.len() != rows as usize
        || unique.len() != rows as usize
        || sheet.rows.iter().any(|name| {
            name.trim().is_empty()
                || name.encode_utf16().count() > 96
                || name.bytes().any(|byte| byte <= 31 || byte == 127)
        })
    {
        return Err("Enter one unique name per row".into());
    }
    let mut frames = Vec::new();
    for row in 0..rows {
        for column in 0..columns {
            let mut bytes = Vec::with_capacity((w * h * 4) as usize);
            for y in row * h..(row + 1) * h {
                let start = ((y * width + column * w) * 4) as usize;
                bytes.extend_from_slice(&rgba[start..start + (w * 4) as usize]);
            }
            frames.push(AnimationFrame {
                duration: 100,
                pixels: Pixels::owned(bytes),
            });
        }
    }
    let tags = sheet
        .rows
        .iter()
        .enumerate()
        .map(|(row, name)| Tag {
            from: (row as u32 * columns) as u16,
            to: ((row as u32 + 1) * columns - 1) as u16,
            name: name.clone(),
            direction: 0,
            repeat: 0,
        })
        .collect();
    Ok(Art {
        width: w,
        height: h,
        frames,
        tags,
    })
}

impl Art {
    pub fn transformed_frame_png(&self, frame: usize, flags: u8) -> Result<Vec<u8>> {
        if flags == 0 {
            return self.frame_png(frame);
        }
        let index = self
            .frames
            .get(frame)
            .ok_or("Choose an available image frame")?;
        let (width, height, pixels) = transform(
            Image {
                width: self.width,
                height: self.height,
                rgba: index.pixels.rgba(),
            },
            flags,
        );
        encode_png(width, height, pixels.rgba())
    }

    pub fn frame_png(&self, frame: usize) -> Result<Vec<u8>> {
        let frame = self
            .frames
            .get(frame)
            .ok_or("Choose an available image frame")?;
        encode_png(self.width, self.height, frame.pixels.rgba())
    }

    pub fn cover_png(&self, crop: CoverCrop) -> Result<Vec<u8>> {
        let width = f64::from(self.width);
        let height = f64::from(self.height);
        let fit = width.min(height) / width.max(height);
        let axis = |position: f64| {
            if position.is_finite() {
                position.clamp(0.0, 1.0)
            } else {
                0.5
            }
        };
        let zoom = if crop.zoom.is_finite() && crop.zoom > 0.0 {
            crop.zoom.min(8.0)
        } else {
            1.0
        };
        let side = width.min(height) / zoom.max(fit);
        let left = (width - side) * axis(crop.x);
        let top = (height - side) * axis(crop.y);
        let step = side / f64::from(COVER_SIZE);
        let source = self
            .frames
            .first()
            .ok_or("Choose a project image")?
            .pixels
            .rgba();
        let mut output = vec![0; (COVER_SIZE * COVER_SIZE * 4) as usize];
        let columns: Vec<_> = (0..COVER_SIZE)
            .map(|x| (left + (f64::from(x) + 0.5) * step).floor())
            .collect();
        for (y, row) in output
            .chunks_exact_mut((COVER_SIZE * 4) as usize)
            .enumerate()
        {
            let sy = (top + (y as f64 + 0.5) * step).floor();
            if sy < 0.0 || sy >= height {
                continue;
            }
            for (&sx, pixel) in columns.iter().zip(row.chunks_exact_mut(4)) {
                if sx >= 0.0 && sx < width {
                    let index = (sy as usize * self.width as usize + sx as usize) * 4;
                    pixel.copy_from_slice(&source[index..index + 4]);
                }
            }
        }
        encode_png(COVER_SIZE, COVER_SIZE, &output)
    }
}

pub struct CoverCrop {
    pub x: f64,
    pub y: f64,
    pub zoom: f64,
}

pub struct Image<'a> {
    pub width: u32,
    pub height: u32,
    pub rgba: &'a [u8],
}

pub struct Placement<'a> {
    pub id: &'a str,
    pub rect: [u32; 4],
}

pub struct Atlas<'a> {
    pub entries: Vec<Placement<'a>>,
    pub png: Vec<u8>,
}

pub fn pack_atlas<'a>(images: impl IntoIterator<Item = (&'a str, Image<'a>)>) -> Result<Atlas<'a>> {
    let mut list: Vec<_> = images.into_iter().collect();
    list.sort_by_key(|(_, image)| {
        (
            std::cmp::Reverse(image.height),
            std::cmp::Reverse(image.width),
        )
    });
    let mut pixels = 0u64;
    let mut widest = 0;
    for (_, image) in &list {
        let (w, h) = (image.width, image.height);
        if w == 0
            || h == 0
            || w > MAX_SIDE
            || h > MAX_SIDE
            || image.rgba.len() != (w * h * 4) as usize
        {
            return Err("Room atlas exceeds 4096 pixels per side or contains invalid art".into());
        }
        pixels += u64::from((w + 1) * (h + 1));
        widest = widest.max(w);
    }
    let estimate = ((pixels.max(1) as f64).sqrt().ceil() as u32)
        .min(MAX_SIDE)
        .next_power_of_two();
    let width = estimate.max(512).max(widest);
    let (mut x, mut y, mut height) = (0, 0, 0);
    let mut entries = Vec::with_capacity(list.len());
    for (id, image) in &list {
        if x + image.width > width {
            x = 0;
            y += height + 1;
            height = 0;
        }
        entries.push(Placement {
            id,
            rect: [x, y, image.width, image.height],
        });
        x += image.width + 1;
        height = height.max(image.height);
        if y + height > MAX_SIDE {
            return Err("Room atlas exceeds 4096 pixels per side".into());
        }
    }
    let height = (y + height).max(1);
    let mut rgba = vec![0; (width * height * 4) as usize];
    for ((_, image), entry) in list.iter().zip(&entries) {
        let [x, y, w, _] = entry.rect;
        let stride = (w * 4) as usize;
        for (row, data) in image.rgba.chunks_exact(stride).enumerate() {
            let destination = ((y as usize + row) * width as usize + x as usize) * 4;
            rgba[destination..destination + stride].copy_from_slice(data);
        }
    }
    Ok(Atlas {
        entries,
        png: encode_png(width, height, &rgba)?,
    })
}

pub const MIRROR_X: u8 = 1;
pub const MIRROR_Y: u8 = 2;
pub const ROTATE_90: u8 = 4;

pub fn transform(image: Image<'_>, flags: u8) -> (u32, u32, Pixels) {
    let rotated = flags & ROTATE_90 != 0;
    let (width, height) = if rotated {
        (image.height, image.width)
    } else {
        (image.width, image.height)
    };
    let mut rgba = vec![0; image.rgba.len()];
    for (index, color) in image.rgba.chunks_exact(4).enumerate() {
        let column = (index % image.width as usize) as u32;
        let row = (index / image.width as usize) as u32;
        let x = if flags & MIRROR_X != 0 {
            image.width - column - 1
        } else {
            column
        };
        let y = if flags & MIRROR_Y != 0 {
            image.height - row - 1
        } else {
            row
        };
        let (x, y) = if rotated {
            (image.height - y - 1, x)
        } else {
            (x, y)
        };
        let at = ((y * width + x) * 4) as usize;
        rgba[at..at + 4].copy_from_slice(color);
    }
    (width, height, Pixels::owned(rgba))
}

pub struct TileClips {
    pub groups: Vec<u8>,
    pub clips: Vec<Vec<usize>>,
    pub inert: bool,
    pub mode: &'static str,
}

impl Art {
    pub fn tile_clips(
        &self,
        id: &str,
        source: &str,
        saved_tag: &str,
        size: u32,
    ) -> Result<TileClips> {
        if self.width != size || self.height != size {
            return Err(format!("{id}: tile art must be {size}×{size}"));
        }
        let tag = if saved_tag.is_empty() {
            self.tags.first()
        } else {
            self.tags
                .iter()
                .find(|tag| tag.name == saved_tag)
                .or_else(|| {
                    let expected = saved_tag.split(':').next();
                    let mut matches = self
                        .tags
                        .iter()
                        .filter(|tag| tag.name.split(':').next() == expected);
                    let candidate = matches.next();
                    if matches.next().is_some() {
                        None
                    } else {
                        candidate
                    }
                })
        };
        if !saved_tag.is_empty() && tag.is_none() {
            return Err(format!(
                "Missing or ambiguous tile tag \"{saved_tag}\" for {id} in {source}"
            ));
        }
        let flags = tag.map_or("", |tag| tag.name.as_str());
        let flags: Vec<_> = flags.split(':').skip(1).collect();
        let indices = tag.map_or_else(|| (0..self.frames.len()).collect(), Tag::indices);
        let inert = flags.contains(&"inert");
        let fluid = !inert && flags.contains(&"fluid");
        let clips = if flags.contains(&"animated") || fluid {
            vec![indices]
        } else {
            indices.into_iter().map(|frame| vec![frame]).collect()
        };
        let transforms = [
            ("mirror-x", MIRROR_X),
            ("mirror-y", MIRROR_Y),
            ("rot-90", ROTATE_90),
        ];
        let base = transforms
            .iter()
            .filter(|(name, _)| flags.contains(name))
            .fold(0, |mask, (_, flag)| mask | flag);
        let mut groups = vec![base];
        let mut enabled = base;
        if flags.contains(&"mirror-all") {
            groups.extend([
                base ^ MIRROR_X,
                base ^ MIRROR_Y,
                base ^ (MIRROR_X | MIRROR_Y),
            ]);
            enabled |= MIRROR_X | MIRROR_Y;
        }
        for flags in 0..=enabled {
            if flags & enabled == flags && !groups.contains(&flags) {
                groups.push(flags);
            }
        }
        let mode = if inert {
            "none"
        } else if fluid {
            "fluid"
        } else {
            "static"
        };
        Ok(TileClips {
            groups,
            clips,
            inert,
            mode,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_native_codecs_and_packs_an_atlas() {
        let sprites = read_art(
            "aseprite",
            include_bytes!("../../demo/assets/sprites/runner.aseprite"),
            None,
        )
        .unwrap();
        let key = read_art(
            "png",
            include_bytes!("../../demo/assets/sprites/key.png"),
            None,
        )
        .unwrap();
        assert!(!sprites.frames.is_empty());
        let source = Image {
            width: key.width,
            height: key.height,
            rgba: key.frames[0].pixels.rgba(),
        };
        let atlas = pack_atlas([("key", source)]).unwrap();
        assert_eq!(atlas.entries[0].rect, [0, 0, key.width, key.height]);
        let decoded = read_art("png", &atlas.png, None).unwrap();
        assert_eq!(decoded.width, 512);
        for (row, color) in key.frames[0]
            .pixels
            .rgba()
            .chunks_exact((key.width * 4) as usize)
            .enumerate()
        {
            let start = row * 512 * 4;
            assert_eq!(
                &decoded.frames[0].pixels.rgba()[start..start + color.len()],
                color
            );
        }
    }

    #[test]
    fn preserves_transforms_and_animation_order() {
        let animation = Tag {
            name: "walk".into(),
            from: 3,
            to: 6,
            direction: 3,
            repeat: 0,
        };
        assert_eq!(animation.indices(), [6, 5, 4, 3, 4, 5]);
        let rgba = [1, 0, 0, 255, 2, 0, 0, 255];
        let image = Image {
            width: 2,
            height: 1,
            rgba: &rgba,
        };
        let (width, height, pixels) = transform(image, MIRROR_X | ROTATE_90);
        assert_eq!([width, height], [1, 2]);
        assert_eq!(pixels.rgba(), &[2, 0, 0, 255, 1, 0, 0, 255]);
    }

    #[test]
    fn crops_and_slices_using_the_existing_sampling_rules() {
        let rgba = [255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 0, 0, 0, 255];
        let bytes = encode_png(2, 2, &rgba).unwrap();
        let sheet = Sheet {
            frame_width: 1,
            frame_height: 1,
            rows: vec!["top".into(), "bottom".into()],
        };
        let art = read_art("PNG", &bytes, Some(&sheet)).unwrap();
        assert_eq!(art.tags[1].indices(), [2, 3]);
        assert_eq!(art.frames[2].pixels.rgba(), &rgba[8..12]);

        let art = read_art("png", &bytes, None).unwrap();
        let cover = art
            .cover_png(CoverCrop {
                x: 1.0,
                y: 0.0,
                zoom: 2.0,
            })
            .unwrap();
        let decoded = read_art("png", &cover, None).unwrap();
        assert_eq!([decoded.width, decoded.height], [512, 512]);
        assert_eq!(&decoded.frames[0].pixels.rgba()[..4], &rgba[4..8]);
    }
}
