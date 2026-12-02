use serde_json::Value;
use std::{
    collections::{BTreeMap, HashSet},
    fs::{self, File},
    io::{self, Write},
    path::{Path, PathBuf},
};
use tempfile::NamedTempFile;
use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};
use zip::{ZipArchive, ZipWriter, write::SimpleFileOptions};

pub type Error = Box<dyn std::error::Error + Send + Sync>;
type Result<T> = std::result::Result<T, Error>;
type Files = BTreeMap<String, String>;

const ARCHIVE_LIMIT: u64 = 128 * 1024 * 1024;

pub fn title(path: &Path) -> Result<Option<String>> {
    let manifest: Value = if path.extension().is_some_and(|ext| ext == "waffleproj") {
        let file = File::open(path)?;
        if file.metadata()?.len() > ARCHIVE_LIMIT {
            return Err("Project archive exceeds 128 MiB".into());
        }
        let mut archive = ZipArchive::new(file)?;
        let manifest = archive.by_name("project.json")?;
        if manifest.size() > ARCHIVE_LIMIT {
            return Err("Project manifest exceeds 128 MiB".into());
        }
        serde_json::from_reader(manifest)?
    } else {
        serde_json::from_reader(File::open(path.join("project.json"))?)?
    };
    Ok(manifest["name"]
        .as_str()
        .filter(|name| !name.is_empty())
        .map(str::to_owned))
}

fn basename(name: &str) -> String {
    let mut stem = String::new();
    let mut separator = false;
    for c in name
        .nfkd()
        .flat_map(char::to_lowercase)
        .filter(|c| !is_combining_mark(*c))
    {
        if c.is_ascii_alphanumeric() {
            if separator && !stem.is_empty() {
                stem.push('-');
            }
            stem.push(c);
            if stem.len() >= 56 {
                stem.truncate(56);
                break;
            }
            separator = false;
        } else {
            separator = true;
        }
    }
    if stem.ends_with('-') {
        stem.pop();
    }
    if stem.is_empty() {
        return "game".into();
    }
    let reserved = matches!(stem.as_str(), "con" | "prn" | "aux" | "nul")
        || (stem.len() == 4
            && (stem.starts_with("com") || stem.starts_with("lpt"))
            && stem.as_bytes()[3].is_ascii_digit());
    if reserved {
        stem.push_str("-game");
    }
    stem
}

pub fn create(
    site: &Path,
    folder: &Path,
    name: &str,
    style: &str,
    archive: bool,
) -> Result<PathBuf> {
    let templates: BTreeMap<String, Files> =
        serde_json::from_reader(File::open(site.join("starter-projects.json"))?)?;
    let mut files = templates
        .get(style)
        .or_else(|| templates.get("platformer"))
        .ok_or("Missing starter project")?
        .clone();
    let manifest = files
        .get_mut("project.json")
        .ok_or("Missing starter project manifest")?;
    let mut data: Value = serde_json::from_str(manifest)?;
    data["name"] = name.into();
    *manifest = serde_json::to_string_pretty(&data)?;
    let occupied: HashSet<_> = fs::read_dir(folder)?
        .map(|entry| entry.map(|entry| entry.file_name().to_string_lossy().to_lowercase()))
        .collect::<io::Result<_>>()?;
    let base = basename(name);
    for suffix in 1.. {
        let mut filename = base.clone();
        if suffix > 1 {
            filename.push_str(&format!("-{suffix}"));
        }
        if archive {
            filename.push_str(".waffleproj");
        }
        if occupied.contains(&filename) {
            continue;
        }
        let path = folder.join(filename);
        let result = if archive {
            write_archive(&path, &files)
        } else {
            write_folder(&path, &files)
        };
        match result {
            Ok(()) => return Ok(path),
            Err(error)
                if error
                    .downcast_ref::<io::Error>()
                    .is_some_and(|error| error.kind() == io::ErrorKind::AlreadyExists) =>
            {
                continue;
            }
            Err(error) => return Err(error),
        }
    }
    unreachable!()
}

fn write_folder(path: &Path, files: &Files) -> Result<()> {
    fs::create_dir(path)?;
    let result = (|| -> io::Result<()> {
        fs::create_dir(path.join("assets"))?;
        for (name, data) in files {
            let file = path.join(name);
            fs::create_dir_all(file.parent().expect("starter file has parent"))?;
            File::options()
                .write(true)
                .create_new(true)
                .open(file)?
                .write_all(data.as_bytes())?;
        }
        Ok(())
    })();
    if let Err(error) = result {
        let _ = fs::remove_dir_all(path);
        return Err(error.into());
    }
    Ok(())
}

fn write_archive(path: &Path, files: &Files) -> Result<()> {
    let mut temp = NamedTempFile::new_in(path.parent().expect("project has parent"))?;
    let mut zip = ZipWriter::new(temp.as_file_mut());
    for (name, text) in files {
        zip.start_file(name, SimpleFileOptions::default())?;
        zip.write_all(text.as_bytes())?;
    }
    zip.finish()?;
    temp.persist_noclobber(path).map_err(|error| error.error)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn creates_folder_and_archive_without_overwriting() {
        let workspace = tempfile::tempdir().unwrap();
        let site = workspace.path().join("site");
        fs::create_dir(&site).unwrap();
        let template = serde_json::json!({
            "platformer": {
                "project.json": "{\"name\":\"\"}",
                "scripts/game.ws": "on init\nend\n",
                "scripts/rooms/room.ws": "on init\nend\n"
            }
        });
        fs::write(site.join("starter-projects.json"), template.to_string()).unwrap();
        fs::create_dir(workspace.path().join("CAFE-GAME")).unwrap();

        let name = "Café, Game!";
        let first = create(&site, workspace.path(), name, "platformer", false).unwrap();
        assert_eq!(first.file_name().unwrap(), "cafe-game-2");
        assert_eq!(title(&first).unwrap().as_deref(), Some(name));
        assert!(first.join("assets").is_dir());
        assert!(first.join("scripts/rooms/room.ws").is_file());

        let archive = create(&site, workspace.path(), name, "platformer", true).unwrap();
        assert_eq!(archive.file_name().unwrap(), "cafe-game.waffleproj");
        assert_eq!(title(&archive).unwrap().as_deref(), Some(name));
        let duplicate = create(&site, workspace.path(), name, "platformer", true).unwrap();
        assert_eq!(duplicate.file_name().unwrap(), "cafe-game-2.waffleproj");
    }

    #[test]
    fn uses_portable_project_names() {
        assert_eq!(basename("..."), "game");
        assert_eq!(basename("LPT5"), "lpt5-game");
        assert_eq!(basename(&format!("{} ! X", "a".repeat(55))), "a".repeat(55));
    }
}
