use crate::names;
use gamewaffle_compiler::{
    art::{self, Art, Sheet},
    assets::validate_id,
    font,
    format::format_script,
    project::{Changes, Error, ProjectStore},
    seeds, shader,
};
use serde::Deserialize;
use serde_bytes::ByteBuf;
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    path::Path,
    sync::Arc,
};

type Result<T> = std::result::Result<T, Error>;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Upload {
    kind: String,
    filename: String,
    name: String,
    data: ByteBuf,
    #[serde(default)]
    tags: Vec<String>,
    folder: Option<String>,
    sheet: Option<Value>,
    font: Option<Value>,
    tile_collision: Option<bool>,
    sound_font: Option<String>,
    compress: Option<bool>,
    cover_crop: Option<Value>,
}

pub fn extension(path: &str) -> String {
    Path::new(path)
        .extension()
        .and_then(|ext| ext.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase()
}

pub fn filename(path: &str) -> Result<(&str, String)> {
    let (stem, suffix) = path
        .rsplit_once('.')
        .ok_or("Choose a file with an extension")?;
    if stem.is_empty()
        || path
            .chars()
            .any(|c| matches!(c, '/' | '\\') || c.is_control())
        || suffix.is_empty()
        || !suffix.bytes().all(|c| c.is_ascii_alphanumeric())
    {
        return Err("Choose a valid asset file name".into());
    }
    Ok((stem, suffix.to_ascii_lowercase()))
}

pub fn title(value: &str) -> Result<&str> {
    let value = value.trim();
    if value.is_empty() || value.encode_utf16().count() > 100 {
        return Err("Enter a name of up to 100 characters".into());
    }
    Ok(value)
}

fn tags(values: &[String]) -> Vec<String> {
    let mut seen = HashSet::new();
    values
        .iter()
        .map(|value| value.trim().chars().take(35).collect::<String>())
        .filter(|value| !value.is_empty() && seen.insert(value.clone()))
        .take(16)
        .collect()
}

pub fn image(ext: &str) -> bool {
    matches!(ext, "png" | "ase" | "aseprite" | "jpg" | "jpeg")
}

#[cfg(not(target_arch = "wasm32"))]
pub fn listed(ext: &str) -> bool {
    image(ext) || audio(ext) || font_source(ext) || matches!(ext, "spv" | "spirv")
}

pub fn audio(ext: &str) -> bool {
    matches!(
        ext,
        "wav" | "ogg" | "oga" | "opus" | "mp3" | "qoa" | "mid" | "midi" | "sf2"
    )
}

// Browser Studio cannot launch FFmpeg; it keeps the original MP3.
#[cfg(target_arch = "wasm32")]
pub(crate) fn mp3_to_opus(_: &[u8]) -> Result<Option<Vec<u8>>> {
    Ok(None)
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn mp3_to_opus(data: &[u8]) -> Result<Option<Vec<u8>>> {
    use std::{
        fs,
        io::ErrorKind,
        process::{Command, Stdio},
    };
    const LIMIT: u64 = 32 * 1024 * 1024;
    let dir = tempfile::tempdir()?;
    let input = dir.path().join("input.mp3");
    let output = dir.path().join("output.opus");
    fs::write(&input, data)?;
    let status = Command::new("ffmpeg")
        .args(["-nostdin", "-loglevel", "error", "-f", "mp3", "-i"])
        .arg(&input)
        .args(["-map", "0:a:0", "-map_metadata", "-1", "-c:a", "libopus", "-fs"])
        .arg((LIMIT + 1).to_string())
        .arg(&output)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    match status {
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(format!("Could not run FFmpeg: {error}").into()),
        Ok(status) if !status.success() => {
            return Err("FFmpeg couldn't convert the MP3 to Opus".into());
        }
        Ok(_) => {}
    }
    if fs::metadata(&output)?.len() > LIMIT {
        return Err("The converted Opus file exceeds 32 MiB".into());
    }
    Ok(Some(fs::read(output)?))
}

pub fn font_source(ext: &str) -> bool {
    matches!(ext, "yaff" | "png" | "ase" | "aseprite")
}

pub fn project_art(file: &str, store: &ProjectStore, sheet: &Value) -> Result<Arc<Art>> {
    if !file.starts_with("assets/") || !image(&extension(file)) {
        return Err("Choose a project image".into());
    }
    decode_art(&extension(file), &store.read(file)?, sheet)
}

fn decode_art(ext: &str, data: &[u8], sheet: &Value) -> Result<Arc<Art>> {
    let sheet: Option<Sheet> = if sheet.is_null() {
        None
    } else {
        Some(serde_json::from_value(sheet.clone())?)
    };
    Ok(art::read_cached_art(ext, data, sheet.as_ref())?)
}

fn assign(project: &mut Value, group: &str, title: &str, fallback: &str, value: Value) {
    let reserved = if group == "bitfonts" {
        json!({"builtin":true,"legacy":true})
    } else {
        Value::Null
    };
    let id = names::resource(title, fallback, &[&project[group], &reserved]);
    project[group][id] = value;
}

fn group(ext: &str, kind: &str) -> Result<&'static str> {
    let folder = match kind {
        "sprite" if matches!(ext, "ase" | "aseprite" | "png") => "sprites",
        "tile" if matches!(ext, "ase" | "aseprite" | "png") => "tiles",
        "font" if font_source(ext) => "fonts",
        "background" if image(ext) => "backgrounds",
        "cover" if image(ext) => "covers",
        "source" if image(ext) => "images",
        "sound" | "music" if matches!(ext, "wav" | "ogg" | "oga" | "opus" | "mp3" | "qoa") => "audio",
        "music" if matches!(ext, "mid" | "midi") => "audio",
        "soundfont" if ext == "sf2" => "audio",
        "shader" if matches!(ext, "spv" | "spirv") => "shaders",
        _ => return Err("Choose an asset type that matches the file".into()),
    };
    Ok(folder)
}

pub fn prepare(project: &mut Value, files: &[String], upload: Upload) -> Result<(String, Changes)> {
    let Upload {
        kind,
        filename: file,
        name,
        data,
        tags: values,
        folder,
        sheet,
        font: font_options,
        tile_collision,
        sound_font,
        compress,
        cover_crop,
    } = upload;
    let (_, ext) = filename(&file)?;
    let kind = kind.as_str();
    let group = group(&ext, kind)?;
    let limit = match kind {
        "soundfont" => 64 * 1024 * 1024,
        "shader" => 512 * 1024,
        _ => 32 * 1024 * 1024,
    };
    if data.is_empty() {
        return Err("Choose a file to upload".into());
    }
    if data.len() > limit {
        return Err(format!(
            "The selected file exceeds {} MiB",
            limit as f64 / (1024.0 * 1024.0)
        )
        .into());
    }
    let title = title(&name)?;
    let mut data = data;
    let ext = if ext == "mp3" && let Some(opus) = mp3_to_opus(&data)? {
        data = ByteBuf::from(opus);
        "opus"
    } else {
        ext.as_str()
    };
    let files: HashSet<_> = files.iter().map(|file| file.to_lowercase()).collect();
    let prefix = format!("assets/{group}/{}", names::basename(title));
    let path = names::unique(&prefix, '-', &format!(".{ext}"), |file| {
        files.contains(file)
    });
    let mut metadata = json!({"kind":kind,"name":title,"tags":tags(&values)});
    if let Some(folder) = folder.filter(|folder| !folder.is_empty())
        && project["assetFolders"]
            .as_array()
            .is_some_and(|values| values.iter().any(|value| value == &folder))
    {
        metadata["folder"] = folder.into();
    }
    if ext == "png"
        && matches!(kind, "sprite" | "tile")
        && let Some(mut sheet) = sheet
    {
        let rows = sheet["rows"]
            .as_array_mut()
            .ok_or("Enter one name per row")?;
        for row in rows {
            if let Some(text) = row.as_str() {
                *row = text.trim().into();
            }
        }
        metadata["sheet"] = sheet;
    }
    let mut changes = Changes::new();
    match kind {
        "sprite" => {
            let parsed = decode_art(&ext, &data, &metadata["sheet"])?;
            let mut config = json!({"title":title,"source":path,"physics":{},"gravityMode":"room"});
            if !metadata["sheet"].is_null() {
                config["animation"] = parsed.tags[0].name.clone().into();
            }
            assign(project, "sprites", title, "sprite", config);
        }
        "tile" => {
            let parsed = decode_art(&ext, &data, &metadata["sheet"])?;
            let prefix = names::resource(title, "tiles", &[&project["tiles"]]);
            let prefix = &prefix[..prefix.len().min(34)];
            let names = parsed.tags.iter().map(|tag| tag.name.as_str());
            let names: Vec<_> = if parsed.tags.is_empty() {
                vec![""]
            } else {
                names.collect()
            };
            for (index, tag) in names.into_iter().enumerate() {
                let label = tag.split(':').next().unwrap_or_default().trim();
                let key = if tag.is_empty() {
                    prefix.to_owned()
                } else {
                    let tag_id = names::resource(label, &format!("tile_{}", index + 1), &[]);
                    format!("{prefix}_{}", &tag_id[..tag_id.len().min(23)])
                };
                let id = names::unique(&key, '_', "", |id| project["tiles"].get(id).is_some());
                let displayed = if label.is_empty() {
                    title.to_owned()
                } else {
                    format!("{title} · {label}")
                };
                let enabled = tile_collision.unwrap_or(true);
                let physics = if !enabled || seeds::has_flag(tag, "inert") {
                    json!({"mode":"none"})
                } else if seeds::has_flag(tag, "fluid") {
                    json!({})
                } else {
                    json!({"mode":"static"})
                };
                let config = json!({"source":path,"title":displayed,"setPrefix":prefix,"tag":tag,"physics":physics});
                if seeds::animated(&config) {
                    changes.insert(
                        format!("scripts/tiles/{id}.ws"),
                        Some(format_script(&seeds::tile(&config))?.into_bytes()),
                    );
                }
                project["tiles"][&id] = config;
            }
        }
        "font" => {
            let mut config = font_options
                .filter(Value::is_object)
                .unwrap_or_else(|| json!({}));
            config["name"] = title.into();
            config["source"] = path.clone().into();
            font::inspect(&config, &ext, &data)?;
            assign(project, "bitfonts", title, "bitfont", config);
        }
        "sound" | "music" => {
            let mut config = json!({"source":path,"title":title});
            if matches!(ext, "midi" | "mid") {
                let file = sound_font
                    .filter(|file| {
                        file.starts_with("assets/")
                            && extension(file) == "sf2"
                            && files.contains(&file.to_lowercase())
                    })
                    .ok_or("Choose an imported SoundFont for this MIDI track")?;
                config["soundFont"] = file.into();
            } else if ext == "wav" {
                config["compress"] = compress.unwrap_or(true).into();
            }
            assign(project, "audio", title, "sound", config);
        }
        "shader" => {
            shader::inspect(&data)?;
            assign(
                project,
                "shaders",
                title,
                "shader",
                json!({"source":path,"title":title}),
            );
        }
        "source" | "cover" | "background" => {
            decode_art(&ext, &data, &Value::Null)?;
            if kind == "cover" {
                project["coverImage"] = path.clone().into();
                let crop = cover_crop.unwrap_or(Value::Null);
                let axis = |key: &str| crop[key].as_f64().unwrap_or(0.5).clamp(0.0, 1.0);
                let zoom = crop["zoom"]
                    .as_f64()
                    .filter(|value| *value > 0.0)
                    .unwrap_or(1.0)
                    .min(8.0);
                project["coverCrop"] = json!({"x":axis("x"),"y":axis("y"),"zoom":zoom});
            }
        }
        _ => {}
    }
    project["assetInfo"][&path] = metadata;
    changes.insert(path.clone(), Some(data.into_vec()));
    Ok((path, changes))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FontImport {
    pub data: ByteBuf,
    pub font_config: Value,
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TilePreview {
    mode: String,
    authored_variants: usize,
    variants: Vec<ByteBuf>,
}

pub fn tile_previews(
    config: &Value,
    store: &ProjectStore,
) -> Result<BTreeMap<String, TilePreview>> {
    let size = config["size"]
        .as_u64()
        .filter(|size| (1..=4096).contains(size))
        .ok_or("Choose the tile size")? as u32;
    let tiles = config["tiles"]
        .as_object()
        .ok_or("Choose tiles from the project")?;
    let mut sources = HashMap::new();
    let mut previews = BTreeMap::new();
    for (id, tile) in tiles {
        validate_id(id, "tile")?;
        let path = tile["source"].as_str().ok_or("Choose a project image")?;
        let art = match sources.entry(path) {
            std::collections::hash_map::Entry::Occupied(entry) => entry.into_mut(),
            std::collections::hash_map::Entry::Vacant(entry) => entry.insert(project_art(
                path,
                store,
                &config["assetInfo"][path]["sheet"],
            )?),
        };
        let clips = art.tile_clips(id, path, tile["tag"].as_str().unwrap_or_default(), size)?;
        let mode = if clips.inert {
            clips.mode
        } else {
            tile["physics"]["mode"].as_str().unwrap_or(clips.mode)
        };
        let mut variants = Vec::new();
        for group in clips.groups {
            for frames in &clips.clips {
                variants.push(ByteBuf::from(art.transformed_frame_png(frames[0], group)?));
            }
        }
        previews.insert(
            id.clone(),
            TilePreview {
                mode: mode.into(),
                authored_variants: clips.clips.len(),
                variants,
            },
        );
    }
    Ok(previews)
}
