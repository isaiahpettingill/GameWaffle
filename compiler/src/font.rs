//! Compile PNG, Aseprite, and YAFF bitfonts for the native project compiler.

use crate::{
    art::{self, Art, Pixels},
    assets::{Assets, FrameArt},
    project::{Error, ProjectStore},
};
use indexmap::IndexMap;
use serde::Serialize;
use serde_json::Value;
use std::{
    collections::{BTreeMap, HashMap},
    path::Path,
};

type Result<T> = std::result::Result<T, Error>;

#[derive(Clone, Copy, Serialize)]
pub struct Layout {
    pub width: usize,
    pub height: usize,
    pub columns: usize,
}

#[derive(Clone)]
pub struct Font {
    pub art: FrameArt,
    pub glyphs: BTreeMap<char, usize>,
    pub layout: Option<Layout>,
}

pub fn builtin() -> Result<Font> {
    let image = art::read_art("png", include_bytes!("../data/builtin-font.png"), None)?;
    Ok(Font {
        art: FrameArt {
            width: image.width,
            height: image.height,
            pixels: image.frames[0].pixels.clone(),
        },
        glyphs: serde_json::from_str(include_str!("../data/builtin-glyphs.json"))?,
        layout: None,
    })
}

pub fn read_bitfont(config: &Value, store: &ProjectStore, assets: &mut Assets<'_>) -> Result<Font> {
    let source = config["source"]
        .as_str()
        .filter(|file| file.starts_with("assets/"))
        .ok_or("Choose a YAFF, Aseprite, or PNG font source")?;
    let ext = Path::new(source)
        .extension()
        .and_then(|ext| ext.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    match ext.as_str() {
        "yaff" => yaff(&store.read(source)?),
        "ase" | "aseprite" => aseprite(assets.art(source, false)?.as_ref()),
        "png" => sheet(assets.art(source, false)?.as_ref(), config),
        _ => Err("Choose a YAFF, Aseprite, or PNG font source".into()),
    }
}

pub fn inspect(config: &Value, extension: &str, bytes: &[u8]) -> Result<Value> {
    let font = match extension {
        "yaff" => yaff(bytes)?,
        "ase" | "aseprite" => aseprite(&art::read_art(extension, bytes, None)?)?,
        "png" => sheet(&art::read_art(extension, bytes, None)?, config)?,
        _ => return Err("Choose a YAFF, Aseprite, or PNG font source".into()),
    };
    let mut description = font
        .layout
        .map(serde_json::to_value)
        .transpose()?
        .unwrap_or_else(|| serde_json::json!({}));
    description["glyphCount"] = font.glyphs.len().into();
    Ok(description)
}

pub fn legacy(assets: &mut Assets<'_>, file: &str, characters: &str) -> Result<Font> {
    let image = assets.art(file, false)?;
    let characters: Vec<_> = characters.chars().collect();
    if characters.len() > 4096
        || characters
            .iter()
            .collect::<std::collections::HashSet<_>>()
            .len()
            != characters.len()
        || characters
            .iter()
            .any(|character| character.is_ascii() || character.is_whitespace())
    {
        return Err("List unique non-ASCII bitmap glyphs in sheet order".into());
    }
    let height = (96 + characters.len()).div_ceil(16) * 8;
    if image.width != 96 || image.height != height as u32 {
        return Err(format!("Use a 96 × {height} pixel bitmap font sheet").into());
    }
    let glyphs = characters
        .into_iter()
        .enumerate()
        .map(|(index, character)| (character, 96 + index))
        .collect();
    Ok(Font {
        art: FrameArt {
            width: 96,
            height: image.height,
            pixels: image.frames[0].pixels.clone(),
        },
        glyphs,
        layout: None,
    })
}

fn sheet(image: &Art, config: &Value) -> Result<Font> {
    let dimension = |key: &str| {
        config[key]
            .as_u64()
            .filter(|value| (1..=64).contains(value))
            .map(|value| value as usize)
            .ok_or("Glyph width and height must be 1–64 pixels")
    };
    let (w, h) = (dimension("glyphWidth")?, dimension("glyphHeight")?);
    let (width, height) = (image.width as usize, image.height as usize);
    if !width.is_multiple_of(w) || !height.is_multiple_of(h) {
        return Err("The glyph size must divide the sheet width and height evenly".into());
    }
    let columns = width / w;
    let cells = columns * (height / h);
    let assignments = &config["assignments"];
    let mut ordered: Vec<(usize, char)> = Vec::new();
    if assignments.is_null() {
        ordered.extend(
            config["characters"]
                .as_str()
                .unwrap_or_default()
                .chars()
                .enumerate(),
        );
    } else {
        let assignments = assignments
            .as_object()
            .ok_or("Provide glyph assignments for the sheet")?;
        if assignments.len() > 4096 {
            return Err("Assign up to 4096 glyphs".into());
        }
        for (index, value) in assignments {
            let index = index
                .parse::<usize>()
                .map_err(|_| "A glyph assignment is outside the sheet")?;
            let label = value
                .as_str()
                .and_then(single)
                .ok_or("Enter one character per glyph cell")?;
            ordered.push((index, label));
        }
        ordered.sort_by_key(|(index, _)| *index);
    }
    let mut labels = IndexMap::new();
    for (index, label) in ordered {
        if index >= cells {
            return Err("A glyph assignment is outside the sheet".into());
        }
        if label.is_control() {
            return Err("Enter one character per glyph cell".into());
        }
        labels.entry(label).or_insert(index);
    }
    if labels.is_empty() {
        return Err("Assign at least one character to a sheet cell".into());
    }
    let pixels = image.frames[0].pixels.rgba();
    atlas(labels, w, h, |cell, row| {
        let offset = ((cell / columns * h + row) * width + (cell % columns) * w) * 4;
        &pixels[offset..offset + w * 4]
    })
}

fn aseprite(image: &Art) -> Result<Font> {
    let (w, h) = (image.width as usize, image.height as usize);
    if w > 64 || h > 64 {
        return Err("Aseprite glyph frames must fit within 64 × 64 pixels".into());
    }
    let mut labels = IndexMap::new();
    for tag in &image.tags {
        let label = single(&tag.name).or_else(|| {
            if tag.name.eq_ignore_ascii_case("space") {
                Some(' ')
            } else {
                yaff_label(&tag.name)
            }
        });
        if let Some(label) = label.filter(|label| !label.is_control()) {
            labels.entry(label).or_insert(usize::from(tag.from));
        }
    }
    if labels.is_empty() || labels.len() > 4096 {
        return Err("Name Aseprite tags after their characters, such as A, a, or U+0020".into());
    }
    atlas(labels, w, h, |frame, row| {
        &image.frames[frame].pixels.rgba()[row * w * 4..(row + 1) * w * 4]
    })
}

fn atlas<'a>(
    labels: IndexMap<char, usize>,
    w: usize,
    h: usize,
    source: impl Fn(usize, usize) -> &'a [u8],
) -> Result<Font> {
    let mut buffer = FontBuffer::new(labels.len(), w, h)?;
    for (index, (label, cell)) in labels.into_iter().enumerate() {
        buffer.glyphs.insert(label, index);
        for row in 0..h {
            let offset = buffer.position(index, 0, row);
            buffer.rgba[offset..offset + w * 4].copy_from_slice(source(cell, row));
        }
    }
    Ok(buffer.finish())
}

struct FontBuffer {
    rgba: Vec<u8>,
    width: usize,
    height: usize,
    layout: Layout,
    glyphs: BTreeMap<char, usize>,
}

impl FontBuffer {
    fn new(count: usize, w: usize, h: usize) -> Result<Self> {
        if count == 0 || w == 0 || h == 0 || w > 64 || h > 64 {
            return Err("Glyph cells must fit within 64 × 64 pixels".into());
        }
        let columns = count.min(64);
        let width = columns * w;
        let height = count.div_ceil(columns) * h;
        if height > 4096 {
            return Err("Bitfont atlas exceeds 4096 pixels per side".into());
        }
        Ok(Self {
            rgba: vec![0; width * height * 4],
            width,
            height,
            layout: Layout {
                width: w,
                height: h,
                columns,
            },
            glyphs: BTreeMap::new(),
        })
    }

    fn position(&self, index: usize, x: usize, y: usize) -> usize {
        ((index / self.layout.columns * self.layout.height + y) * self.width
            + index % self.layout.columns * self.layout.width
            + x)
            * 4
    }

    fn finish(self) -> Font {
        Font {
            art: FrameArt {
                width: self.width as u32,
                height: self.height as u32,
                pixels: Pixels::owned(self.rgba),
            },
            glyphs: self.glyphs,
            layout: Some(self.layout),
        }
    }
}

#[derive(Default)]
struct Glyph<'a> {
    labels: Vec<&'a str>,
    rows: Vec<Vec<u8>>,
    properties: HashMap<&'a str, &'a str>,
}

fn yaff(data: &[u8]) -> Result<Font> {
    let source = std::str::from_utf8(data)?;
    let mut properties = HashMap::new();
    let mut definitions: Vec<Glyph<'_>> = Vec::new();
    let mut labels = Vec::new();
    let mut active = false;
    for line in source.split(['\r', '\n']) {
        let trimmed = line.trim();
        if trimmed.is_empty() || line.starts_with('#') {
            continue;
        }
        if !line.starts_with(char::is_whitespace) {
            if let Some(label) = trimmed.strip_suffix(':') {
                labels.push(label);
                active = false;
            } else if let Some((name, value)) = property(trimmed) {
                properties.insert(name, value);
            }
            continue;
        }
        if !labels.is_empty() {
            definitions.push(Glyph {
                labels: std::mem::take(&mut labels),
                ..Glyph::default()
            });
            active = true;
        }
        if !active {
            continue;
        }
        let glyph = definitions.last_mut().unwrap();
        if let Some((name, value)) = property(trimmed) {
            glyph.properties.insert(name, value);
            continue;
        }
        let pixels: Vec<_> = trimmed
            .bytes()
            .filter(|byte| !byte.is_ascii_whitespace())
            .collect();
        if pixels == b"-" {
            continue;
        }
        if pixels.is_empty() || pixels.iter().any(|&byte| !matches!(byte, b'.' | b'@')) {
            return Err("Use a monochrome YAFF font with . and @ pixels".into());
        }
        if glyph
            .rows
            .first()
            .is_some_and(|row| row.len() != pixels.len())
        {
            return Err("YAFF glyph rows must have equal widths".into());
        }
        glyph.rows.push(pixels);
    }
    let mut entries = IndexMap::new();
    let (mut left, mut right, mut bottom, mut top) = (0_i64, 1_i64, 0_i64, 1_i64);
    for (index, glyph) in definitions.iter().enumerate() {
        let metric = |name| {
            glyph
                .properties
                .get(name)
                .or_else(|| properties.get(name))
                .map_or(Ok(0), |value| value.parse::<i64>())
                .ok()
                .filter(|value| value.unsigned_abs() <= 9_007_199_254_740_991)
                .ok_or("YAFF glyph metrics must be integers")
        };
        let (bearing, shift, advance) = (
            metric("left-bearing")?,
            metric("shift-up")?,
            metric("right-bearing")?,
        );
        let labels: Vec<_> = glyph
            .labels
            .iter()
            .filter_map(|label| {
                yaff_label(label).or_else(|| single(label).filter(|label| !label.is_ascii_digit()))
            })
            .filter(|label| !label.is_control())
            .collect();
        if labels.is_empty() {
            continue;
        }
        for label in labels {
            entries.entry(label).or_insert((index, bearing, shift));
        }
        left = left.min(bearing);
        right = right
            .max(bearing + glyph.rows.first().map_or(0, |row| row.len() as i64) + advance.max(0));
        bottom = bottom.min(shift);
        top = top.max(shift + glyph.rows.len() as i64);
    }
    if entries.is_empty() || entries.len() > 4096 {
        return Err("YAFF fonts need 1–4096 single-character glyphs".into());
    }
    let cell = properties
        .get("cell-size")
        .and_then(|value| {
            let parts: Vec<_> = value.split_whitespace().collect();
            if let [w, h] = parts.as_slice() {
                Some((w.parse::<i64>().ok()?, h.parse::<i64>().ok()?))
            } else {
                None
            }
        })
        .unwrap_or((0, 0));
    let line_height = properties
        .get("line-height")
        .map_or(Ok(0), |value| value.parse::<i64>())
        .map_err(|_| "YAFF glyph cells must fit within 64 × 64 pixels")?;
    let width = (right - left).max(cell.0);
    let height = (top - bottom).max(cell.1).max(line_height);
    if width > 64 || height > 64 {
        return Err("YAFF glyph cells must fit within 64 × 64 pixels".into());
    }
    let mut buffer = FontBuffer::new(entries.len(), width as usize, height as usize)?;
    for (index, (label, (source, bearing, shift))) in entries.into_iter().enumerate() {
        let rows = &definitions[source].rows;
        buffer.glyphs.insert(label, index);
        let x = (bearing - left) as usize;
        let y = (top - shift - rows.len() as i64) as usize;
        for (dy, row) in rows.iter().enumerate() {
            for (dx, &pixel) in row.iter().enumerate() {
                if pixel == b'@' {
                    let offset = buffer.position(index, x + dx, y + dy);
                    buffer.rgba[offset..offset + 4].fill(255);
                }
            }
        }
    }
    Ok(buffer.finish())
}

fn property(line: &str) -> Option<(&str, &str)> {
    let (name, value) = line.split_once(':')?;
    let value = value.trim_start();
    (!name.is_empty()
        && !value.is_empty()
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-')))
    .then_some((name, value))
}

fn single(label: &str) -> Option<char> {
    let mut chars = label.chars();
    let first = chars.next()?;
    chars.next().is_none().then_some(first)
}

fn yaff_label(label: &str) -> Option<char> {
    if let Some(text) = label
        .strip_prefix('\'')
        .and_then(|text| text.strip_suffix('\''))
    {
        return single(text);
    }
    let code = if label.as_bytes().get(..2).is_some_and(|prefix| {
        prefix.eq_ignore_ascii_case(b"u+") || prefix.eq_ignore_ascii_case(b"0x")
    }) {
        u32::from_str_radix(&label[2..], 16).ok()?
    } else {
        label.parse::<u32>().ok()?
    };
    char::from_u32(code)
}
