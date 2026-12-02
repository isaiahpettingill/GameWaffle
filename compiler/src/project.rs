//! Project source storage for unpacked folders and .waffleproj archives.

use std::{
    borrow::Cow,
    collections::{BTreeMap, HashSet},
    fs::{self, File},
    io::{self, Cursor, Read, Seek, Write},
    path::{Path, PathBuf},
};
use tempfile::NamedTempFile;
use zip::{CompressionMethod, ZipArchive, ZipWriter, write::SimpleFileOptions};

const MAX_BYTES: u64 = 128 * 1024 * 1024;
const MAX_FILES: usize = 8192;

pub type Error = Box<dyn std::error::Error + Send + Sync>;
type Result<T> = std::result::Result<T, Error>;
type Archive = BTreeMap<String, Vec<u8>>;
pub type Changes = BTreeMap<String, Option<Vec<u8>>>;

pub struct ProjectStore {
    root: PathBuf,
    archive: Option<Archive>,
    draft: Option<Changes>,
    changed: Option<HashSet<String>>,
}

impl ProjectStore {
    pub fn open(root: &Path) -> Result<Self> {
        let archive = root.extension().is_some_and(|ext| ext == "waffleproj");
        let root = fs::canonicalize(root)?;
        let archive = if archive {
            Some(read_archive(&root)?)
        } else {
            None
        };
        Ok(Self {
            root,
            archive,
            draft: None,
            changed: None,
        })
    }

    pub fn from_memory(files: BTreeMap<String, Vec<u8>>) -> Result<Self> {
        check_files(
            files
                .iter()
                .map(|(name, bytes)| (name.as_str(), bytes.as_slice())),
        )?;
        Ok(Self {
            root: PathBuf::new(),
            archive: Some(files),
            draft: None,
            changed: Some(HashSet::new()),
        })
    }

    pub fn from_archive_bytes(bytes: &[u8]) -> Result<Self> {
        if bytes.len() as u64 > MAX_BYTES {
            return Err("Project archive exceeds 128 MiB".into());
        }
        Self::from_memory(read_zip(ZipArchive::new(Cursor::new(bytes))?)?)
    }

    pub fn is_memory(&self) -> bool {
        self.changed.is_some()
    }

    pub fn take_changes(&mut self) -> Changes {
        let Some(changed) = &mut self.changed else {
            return Changes::new();
        };
        let files = self.archive.as_ref().expect("memory project files");
        changed
            .drain()
            .map(|name| {
                let data = files.get(&name).cloned();
                (name, data)
            })
            .collect()
    }

    pub fn is_archive(&self) -> bool {
        self.archive.is_some()
    }

    pub fn read(&self, name: &str) -> Result<Cow<'_, [u8]>> {
        validate_name(name)?;
        if let Some(entry) = self.draft.as_ref().and_then(|draft| draft.get(name)) {
            return entry.as_deref().map(Cow::Borrowed).ok_or_else(|| {
                io::Error::new(
                    io::ErrorKind::NotFound,
                    format!("Missing project file: {name}"),
                )
                .into()
            });
        }
        match &self.archive {
            Some(files) => files
                .get(name)
                .map(|bytes| Cow::Borrowed(bytes.as_slice()))
                .ok_or_else(|| {
                    io::Error::new(
                        io::ErrorKind::NotFound,
                        format!("Missing project file: {name}"),
                    )
                    .into()
                }),
            None => Ok(Cow::Owned(fs::read(within(&self.root, name)?)?)),
        }
    }

    pub fn list(&self, folder: &str) -> Result<Vec<String>> {
        if !folder.is_empty() {
            validate_name(folder)?;
        }
        let prefix = format!("{folder}/");
        let mut files = if let Some(files) = &self.archive {
            files
                .keys()
                .filter(|name| folder.is_empty() || name.starts_with(&prefix))
                .cloned()
                .collect()
        } else {
            let start = if folder.is_empty() {
                self.root.clone()
            } else {
                within(&self.root, folder)?
            };
            let mut files = Vec::new();
            if let Err(error) = list_folder(&start, folder, &mut files)
                && !(self.draft.is_some()
                    && error
                        .downcast_ref::<io::Error>()
                        .is_some_and(|error| error.kind() == io::ErrorKind::NotFound))
            {
                return Err(error);
            }
            files
        };
        if let Some(draft) = &self.draft {
            files.retain(|name| !draft.contains_key(name));
            files.extend(draft.iter().filter_map(|(name, value)| {
                (value.is_some() && (folder.is_empty() || name.starts_with(&prefix)))
                    .then_some(name.clone())
            }));
        }
        files.sort_unstable();
        Ok(files)
    }

    /// Review a coherent draft against the compiler before committing any files.
    pub fn save_validated<T>(
        &mut self,
        changes: Changes,
        validate: impl FnOnce(&ProjectStore) -> Result<T>,
    ) -> Result<T> {
        for name in changes.keys() {
            validate_name(name)?;
        }
        self.draft = Some(changes);
        let result = validate(self);
        let changes = self.draft.take().expect("draft set before validation");
        let result = result?;
        self.save(changes)?;
        Ok(result)
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn save(&mut self, changes: Changes) -> Result<()> {
        for name in changes.keys() {
            validate_name(name)?;
        }
        if changes.is_empty() {
            return Ok(());
        }
        if let Some(files) = &mut self.archive {
            let mut next: BTreeMap<&str, &[u8]> = files
                .iter()
                .filter(|(name, _)| !changes.contains_key(*name))
                .map(|(name, bytes)| (name.as_str(), bytes.as_slice()))
                .collect();
            next.extend(
                changes
                    .iter()
                    .filter_map(|(name, data)| Some((name.as_str(), data.as_deref()?))),
            );
            if let Some(changed) = &mut self.changed {
                check_files(next.into_iter())?;
                changed.extend(changes.keys().cloned());
            } else {
                let mut temporary = sibling_temp(&self.root)?;
                write_archive(temporary.as_file_mut(), next)?;
                temporary.persist(&self.root).map_err(|error| error.error)?;
            }
            for (name, value) in changes {
                if let Some(bytes) = value {
                    files.insert(name, bytes);
                } else {
                    files.remove(&name);
                }
            }
            return Ok(());
        }

        let mut staged = Vec::with_capacity(changes.len());
        for (name, value) in changes {
            let path = within(&self.root, &name)?;
            let file = if let Some(bytes) = value {
                if path.is_dir() {
                    return Err(
                        io::Error::other(format!("Project file is a directory: {name}")).into(),
                    );
                }
                let mut temp = sibling_temp(&path)?;
                temp.write_all(&bytes)?;
                Some(temp)
            } else {
                if !path.is_file() {
                    return Err(io::Error::new(
                        io::ErrorKind::NotFound,
                        format!("Missing project file: {name}"),
                    )
                    .into());
                }
                None
            };
            staged.push((path, file));
        }
        for (path, file) in staged {
            if let Some(file) = file {
                file.persist(path).map_err(|error| error.error)?;
            } else {
                fs::remove_file(path)?;
            }
        }
        Ok(())
    }

    pub fn export(&self) -> Result<Vec<u8>> {
        if let Some(files) = &self.archive {
            if !self.is_memory() {
                return Ok(fs::read(&self.root)?);
            }
            let mut output = Cursor::new(Vec::new());
            write_archive(
                &mut output,
                files
                    .iter()
                    .map(|(name, data)| (name.as_str(), data.as_slice())),
            )?;
            return Ok(output.into_inner());
        }
        let names = self.list("")?;
        if names.len() > MAX_FILES {
            return Err("Project has too many files".into());
        }
        let mut remaining = MAX_BYTES;
        let mut files = BTreeMap::new();
        for name in names {
            let mut bytes = Vec::new();
            File::open(within(&self.root, &name)?)?
                .take(remaining + 1)
                .read_to_end(&mut bytes)?;
            remaining = remaining
                .checked_sub(bytes.len() as u64)
                .ok_or("Project exceeds 128 MiB")?;
            files.insert(name, bytes);
        }
        let mut output = Cursor::new(Vec::new());
        write_archive(
            &mut output,
            files
                .iter()
                .map(|(name, data)| (name.as_str(), data.as_slice())),
        )?;
        Ok(output.into_inner())
    }
}

/// Write a new archive without replacing a project which already exists.
pub fn create_archive<'a>(
    path: &Path,
    files: impl IntoIterator<Item = (&'a str, &'a [u8])>,
) -> Result<()> {
    let mut temporary = sibling_temp(path)?;
    write_archive(temporary.as_file_mut(), files)?;
    temporary
        .persist_noclobber(path)
        .map_err(|error| error.error)?;
    Ok(())
}

fn validate_name(name: &str) -> Result<()> {
    if name.contains(['\\', ':', '\0'])
        || name.split('/').any(|part| matches!(part, "" | "." | ".."))
    {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "Invalid project path").into());
    }
    Ok(())
}

fn within(root: &Path, name: &str) -> Result<PathBuf> {
    let path = root.join(name);
    // Existing ancestors must resolve within the project before reading or writing.
    for ancestor in path.ancestors() {
        match fs::canonicalize(ancestor) {
            Ok(resolved) if resolved.starts_with(root) => return Ok(path),
            Ok(_) => {
                return Err(io::Error::new(
                    io::ErrorKind::PermissionDenied,
                    "File must be within the project folder",
                )
                .into());
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => (),
            Err(error) => return Err(error.into()),
        }
    }
    Err(io::Error::new(io::ErrorKind::NotFound, "Project folder is missing").into())
}

fn sibling_temp(path: &Path) -> Result<NamedTempFile> {
    let parent = path.parent().ok_or("Project file needs a parent folder")?;
    fs::create_dir_all(parent)?;
    Ok(NamedTempFile::new_in(parent)?)
}

fn list_folder(path: &Path, prefix: &str, files: &mut Vec<String>) -> Result<()> {
    for entry in fs::read_dir(path)? {
        let entry = entry?;
        let name = entry.file_name();
        let Some(name) = name.to_str() else { continue };
        let kind = entry.file_type()?;
        let relative = if prefix.is_empty() {
            name.to_owned()
        } else {
            format!("{prefix}/{name}")
        };
        if kind.is_dir() && !name.starts_with('.') {
            list_folder(&entry.path(), &relative, files)?;
        } else if kind.is_file() {
            files.push(relative);
        }
    }
    Ok(())
}

/// Read just the manifest when listing or opening a project in the launcher.
pub fn read_manifest(path: &Path) -> Result<Vec<u8>> {
    if path.extension().is_some_and(|ext| ext == "waffleproj") {
        let mut zip = archive_source(path)?;
        let mut file = zip.by_name("project.json")?;
        if file.size() > MAX_BYTES {
            return Err("Project manifest exceeds 128 MiB".into());
        }
        let mut bytes = Vec::new();
        file.by_ref().take(MAX_BYTES + 1).read_to_end(&mut bytes)?;
        if bytes.len() as u64 != file.size() {
            return Err("Invalid project manifest length".into());
        }
        Ok(bytes)
    } else {
        let root = fs::canonicalize(path)?;
        Ok(fs::read(within(&root, "project.json")?)?)
    }
}

fn archive_source(path: &Path) -> Result<ZipArchive<File>> {
    let input = File::open(path)?;
    if input.metadata()?.len() > MAX_BYTES {
        return Err("Project archive exceeds 128 MiB".into());
    }
    Ok(ZipArchive::new(input)?)
}

fn read_archive(path: &Path) -> Result<Archive> {
    read_zip(archive_source(path)?)
}

fn read_zip(mut zip: ZipArchive<impl Read + Seek>) -> Result<Archive> {
    let mut files = BTreeMap::new();
    let mut remaining = MAX_BYTES;
    for index in 0..zip.len() {
        let mut file = zip.by_index(index)?;
        if file.is_dir() {
            continue;
        }
        let name = file.name().to_owned();
        validate_name(&name)?;
        if files.len() >= MAX_FILES || file.size() > remaining {
            return Err("Project archive exceeds its limits".into());
        }
        let mut data = Vec::new();
        file.by_ref().take(remaining + 1).read_to_end(&mut data)?;
        if data.len() as u64 != file.size() || files.insert(name, data).is_some() {
            return Err("Invalid project archive file".into());
        }
        remaining -= file.size();
    }
    if !files.contains_key("project.json") {
        return Err("Project archive needs project.json".into());
    }
    Ok(files)
}

fn check_files<'a>(files: impl Iterator<Item = (&'a str, &'a [u8])>) -> Result<()> {
    let mut manifest = false;
    let mut remaining = MAX_BYTES;
    for (index, (name, bytes)) in files.enumerate() {
        if index >= MAX_FILES {
            return Err("Project has too many files".into());
        }
        validate_name(name)?;
        manifest |= name == "project.json";
        remaining = remaining
            .checked_sub(bytes.len() as u64)
            .ok_or("Project exceeds 128 MiB")?;
    }
    if !manifest {
        return Err("Project archive needs project.json".into());
    }
    Ok(())
}

fn write_archive<'a>(
    writer: impl Write + Seek,
    files: impl IntoIterator<Item = (&'a str, &'a [u8])>,
) -> Result<()> {
    let mut zip = ZipWriter::new(writer);
    let options = SimpleFileOptions::default()
        .compression_method(CompressionMethod::Deflated)
        .compression_level(Some(4));
    let mut names = HashSet::new();
    let mut remaining = MAX_BYTES;
    for (name, data) in files {
        validate_name(name)?;
        if !names.insert(name) {
            return Err("Duplicate file in project archive".into());
        }
        if names.len() > MAX_FILES {
            return Err("Project has too many files".into());
        }
        remaining = remaining
            .checked_sub(data.len() as u64)
            .ok_or("Project exceeds 128 MiB")?;
        zip.start_file(name, options)?;
        zip.write_all(data)?;
    }
    if !names.contains("project.json") {
        return Err("Project archive needs project.json".into());
    }
    if zip.finish()?.stream_position()? > MAX_BYTES {
        return Err("Project archive exceeds 128 MiB".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn memory_projects_export_standard_archives_and_report_changed_files() {
        let mut project =
            ProjectStore::from_memory(BTreeMap::from([("project.json".into(), b"{}".to_vec())]))
                .unwrap();
        project
            .save(Changes::from([(
                "scripts/game.ws".into(),
                Some(b"on tick\nend\n".to_vec()),
            )]))
            .unwrap();
        assert_eq!(project.take_changes().len(), 1);
        assert!(project.take_changes().is_empty());
        let mut restored = ProjectStore::from_archive_bytes(&project.export().unwrap()).unwrap();
        assert_eq!(
            restored.read("scripts/game.ws").unwrap().as_ref(),
            b"on tick\nend\n"
        );
        restored
            .save(Changes::from([("scripts/game.ws".into(), None)]))
            .unwrap();
        assert_eq!(restored.take_changes().get("scripts/game.ws"), Some(&None));
    }

    #[test]
    fn folders_and_archives_support_the_same_project_operations() {
        let directory = tempfile::tempdir().unwrap();
        let folder = directory.path().join("folder");
        fs::create_dir(&folder).unwrap();
        fs::write(folder.join("project.json"), b"{}").unwrap();
        let archive = directory.path().join("project.waffleproj");
        create_archive(&archive, [("project.json", b"{}".as_slice())]).unwrap();

        for path in [&folder, &archive] {
            let mut project = ProjectStore::open(path).unwrap();
            project
                .save(Changes::from([
                    ("assets/tile.png".into(), Some(vec![5; 1000])),
                    ("scripts/game.ws".into(), Some(b"on init\nend\n".to_vec())),
                ]))
                .unwrap();
            assert_eq!(project.list("assets").unwrap(), ["assets/tile.png"]);
            assert_eq!(project.read("assets/tile.png").unwrap(), &[5; 1000][..]);
            assert_eq!(
                project.read("scripts/game.ws").unwrap(),
                b"on init\nend\n".as_slice()
            );
            let mut project = ProjectStore::open(path).unwrap();
            assert_eq!(project.read("assets/tile.png").unwrap().len(), 1000);
            project
                .save(Changes::from([("assets/tile.png".into(), None)]))
                .unwrap();
            assert!(project.read("assets/tile.png").is_err());
            let exported = directory.path().join("export.waffleproj");
            fs::write(&exported, project.export().unwrap()).unwrap();
            let exported = ProjectStore::open(&exported).unwrap();
            assert_eq!(
                exported.list("").unwrap(),
                ["project.json", "scripts/game.ws"]
            );
        }
    }

    #[test]
    fn rejects_unsafe_archive_names_and_does_not_replace_failed_saves() {
        let directory = tempfile::tempdir().unwrap();
        let archive = directory.path().join("project.waffleproj");
        create_archive(&archive, [("project.json", b"{}".as_slice())]).unwrap();
        let original = fs::read(&archive).unwrap();
        let mut project = ProjectStore::open(&archive).unwrap();
        assert!(
            project
                .save(Changes::from([("project.json".into(), None)]))
                .is_err()
        );
        assert!(
            project
                .save(Changes::from([("../bad".into(), Some(vec![0]))]))
                .is_err()
        );
        assert_eq!(fs::read(&archive).unwrap(), original);
        assert_eq!(&*project.read("project.json").unwrap(), b"{}");
    }
}
