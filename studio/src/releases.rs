//! Download verified release assets and package cartridges with a matching player.

use gamewaffle_compiler::project::Error;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{self, Cursor, Read, Write},
    path::{Path, PathBuf},
    process::Command,
    time::Duration,
};
use tempfile::NamedTempFile;
use zip::{CompressionMethod, ZipWriter, write::SimpleFileOptions};

type Result<T> = std::result::Result<T, Error>;
const REPOSITORY: &str = "https://github.com/isaiahpettingill/GameWaffle";
const RELEASE_API: &str =
    "https://api.github.com/repos/isaiahpettingill/GameWaffle/releases/latest";
const MAX_RELEASE_BYTES: u64 = 256 * 1024 * 1024;

pub fn native_target() -> Option<&'static str> {
    if cfg!(all(target_arch = "x86_64", target_os = "linux")) {
        Some("linux-x64")
    } else if cfg!(all(target_arch = "x86_64", target_os = "windows")) {
        Some("windows-x64")
    } else {
        None
    }
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub enum Target {
    Linux,
    Windows,
}

impl Target {
    pub fn parse(name: Option<&str>) -> Result<Self> {
        match name.or(native_target()) {
            Some("linux-x64") => Ok(Self::Linux),
            Some("windows-x64") => Ok(Self::Windows),
            _ => Err("Desktop updates and exports support Linux x64 and Windows x64".into()),
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Linux => "linux-x64",
            Self::Windows => "windows-x64",
        }
    }

    fn binary(self) -> &'static str {
        match self {
            Self::Linux => "gamewaffle-player",
            Self::Windows => "gamewaffle-player.exe",
        }
    }

    fn filename(self, component: Component) -> &'static str {
        match (component, self) {
            (Component::Runtime, Self::Linux) => "GameWaffle-Player-linux-x64",
            (Component::Runtime, Self::Windows) => "GameWaffle-Player-windows-x64.exe",
            (Component::Studio, Self::Linux) => "GameWaffle-x86_64.AppImage",
            (Component::Studio, Self::Windows) => "GameWaffle-Setup.exe",
        }
    }

    fn local(self) -> bool {
        Some(self.label()) == native_target()
    }
}

#[derive(Deserialize, Clone, Copy, Eq, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Component {
    Studio,
    Runtime,
}

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    assets: Vec<ReleaseAsset>,
}

#[derive(Deserialize)]
struct ReleaseAsset {
    name: String,
    digest: Option<String>,
    browser_download_url: String,
}

#[derive(Serialize)]
pub struct Update {
    tag: String,
    installed: String,
    name: String,
    available: bool,
    url: String,
    digest: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    path: Option<PathBuf>,
}

pub struct Releases {
    root: PathBuf,
    cache: PathBuf,
}

impl Releases {
    pub fn new(root: &Path, home: &Path) -> Self {
        let base = if cfg!(windows) {
            std::env::var_os("LOCALAPPDATA")
        } else {
            std::env::var_os("XDG_DATA_HOME")
        };
        let base = base
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join(".local/share"));
        Self {
            root: root.into(),
            cache: base.join("GameWaffle/updates"),
        }
    }

    fn bundled(&self) -> Result<String> {
        if let Some(data) = optional(&self.root.join("release-version"))? {
            let value = std::str::from_utf8(&data)?.trim();
            if version(value).is_some() {
                return Ok(value.into());
            }
        }
        let value: serde_json::Value =
            serde_json::from_slice(include_bytes!("../../package.json"))?;
        Ok(format!(
            "v{}",
            value["version"].as_str().ok_or("Missing Studio version")?
        ))
    }

    fn installed(&self, target: Target) -> Result<Option<(String, PathBuf)>> {
        let directory = self.cache.join(target.label());
        let Some(current) = optional(&directory.join("current"))? else {
            return Ok(None);
        };
        let tag = std::str::from_utf8(&current)?.trim();
        let Some(current) = version(tag) else {
            return Ok(None);
        };
        if target.local() && version(&self.bundled()?).is_some_and(|bundled| bundled > current) {
            return Ok(None);
        }
        let path = directory.join(tag).join(target.binary());
        Ok(path.is_file().then(|| (tag.into(), path)))
    }

    pub fn check(&self, component: Component, target: Target) -> Result<Update> {
        if component == Component::Studio && !target.local() {
            return Err("Select the installed Studio platform".into());
        }
        let agent = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(15)))
            .build()
            .new_agent();
        let mut response = agent
            .get(RELEASE_API)
            .header("Accept", "application/vnd.github+json")
            .header("User-Agent", "GameWaffle-Studio")
            .call()
            .map_err(|error| match error {
                ureq::Error::StatusCode(404) => "No published release is available".to_owned(),
                _ => format!("GitHub release check failed: {error}"),
            })?;
        let release: Release = response.body_mut().read_json()?;
        let tag = release.tag_name;
        let latest = version(&tag).ok_or("Expected a stable release tag such as v2.0.0")?;
        let name = target.filename(component);
        let Some(asset) = release.assets.into_iter().find(|asset| asset.name == name) else {
            return Err(format!("The release has no verified {name}").into());
        };
        let digest = asset
            .digest
            .filter(|digest| {
                digest.strip_prefix("sha256:").is_some_and(|hex| {
                    hex.len() == 64
                        && hex
                            .bytes()
                            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
                })
            })
            .ok_or_else(|| format!("The release has no verified {name}"))?;
        let url = format!("{REPOSITORY}/releases/download/{tag}/{name}");
        if url != asset.browser_download_url {
            return Err("Unexpected release asset URL".into());
        }
        let installed = match (component, target.local(), self.installed(target)?) {
            (Component::Runtime, _, Some((tag, _))) => tag,
            (Component::Studio, _, _) | (_, true, _) => self.bundled()?,
            _ => "none".into(),
        };
        Ok(Update {
            tag,
            available: version(&installed).is_none_or(|installed| latest > installed),
            installed,
            name: name.into(),
            url,
            digest,
            path: None,
        })
    }

    pub fn update(&self, component: Component, target: Target) -> Result<Update> {
        let mut info = self.check(component, target)?;
        if !info.available {
            return Err("This version is current".into());
        }
        let agent = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(180)))
            .build()
            .new_agent();
        let mut response = agent
            .get(&info.url)
            .header("User-Agent", "GameWaffle-Studio")
            .call()?;
        let mut bytes = Vec::new();
        response
            .body_mut()
            .as_reader()
            .take(MAX_RELEASE_BYTES + 1)
            .read_to_end(&mut bytes)?;
        if bytes.len() as u64 > MAX_RELEASE_BYTES {
            return Err("Release exceeds 256 MiB".into());
        }
        if format!("sha256:{:x}", Sha256::digest(&bytes)) != info.digest {
            return Err("Release checksum mismatch".into());
        }
        let root = self.cache.join(target.label());
        let binary = if component == Component::Runtime {
            target.binary()
        } else {
            &info.name
        };
        let path = root.join(&info.tag).join(binary);
        atomic(&path, &bytes, true)?;
        if component == Component::Runtime {
            atomic(&root.join("current"), info.tag.as_bytes(), false)?;
        } else if cfg!(target_os = "linux")
            && let Some(appimage) = std::env::var_os("APPIMAGE")
        {
            atomic(Path::new(&appimage), &bytes, true)?;
        } else {
            Command::new(&path).spawn()?;
        }
        info.path = Some(path);
        Ok(info)
    }

    pub fn playtest_player(&self, cartridge: &[u8]) -> Result<PathBuf> {
        use gamewaffle_runtime::cartridge::{RUNTIME_ABI, SIGNATURE_SIZE, Sections};
        let binary = if cfg!(windows) { "gamewaffle-player.exe" } else { "gamewaffle-player" };
        let end = cartridge.len().checked_sub(SIGNATURE_SIZE).ok_or("Invalid cartridge")?;
        let payload = &cartridge[..end];
        let needed = Sections::read(payload)?.runtime_abi()?.unwrap_or(RUNTIME_ABI);
        let abi = format!("GAMEWAFFLE_RUNTIME_ABI_{needed}\0");
        let markers = [abi.as_bytes(), b"GAMEWAFFLE_NATIVE_PLAYTEST_1\0".as_slice()];
        for path in [
            self.root.join(binary),
            self.root.join("web-built/native").join(binary),
            self.root.join("player/target/release").join(binary),
        ] {
            if has_markers(&path, markers)? { return Ok(path); }
        }
        if let Some(target) = native_target()
            && let Some((_, path)) = self.installed(Target::parse(Some(target))?)?
            && has_markers(&path, markers)?
        {
            return Ok(path);
        }
        let debug = self.root.join("player/target/debug").join(binary);
        if has_markers(&debug, markers)? { return Ok(debug); }
        Err(format!("The native GameWaffle player for runtime ABI {needed} is missing. Reinstall Studio or rebuild its bundled player.").into())
    }

    pub fn desktop(&self, bytes: &[u8], target: Target) -> Result<Vec<u8>> {
        let mut candidates = Vec::new();
        if let Some((_, path)) = self.installed(target)? {
            candidates.push(path);
        }
        if target.local() {
            candidates.extend([
                self.root.join("web-built/native").join(target.binary()),
                self.root.join(target.binary()),
            ]);
        }
        let compatible = |player: &[u8]| {
            let abi = format!(
                "GAMEWAFFLE_RUNTIME_ABI_{}\0",
                gamewaffle_compiler::build::RUNTIME_ABI
            );
            let format = format!("GAMEWAFFLE_CARTRIDGE_{}\0", bytes[5]);
            [abi, format].iter().all(|marker| {
                player
                    .windows(marker.len())
                    .any(|part| part == marker.as_bytes())
            })
        };
        let mut player = None;
        for path in candidates {
            if let Some(candidate) = optional(&path)?.filter(|candidate| compatible(candidate)) {
                player = Some(candidate);
                break;
            }
        }
        if player.is_none() && !target.local() {
            let downloaded = self.update(Component::Runtime, target)?;
            let candidate = fs::read(downloaded.path.ok_or("Missing installed player")?)?;
            if compatible(&candidate) {
                player = Some(candidate);
            }
        }
        let player = player.ok_or(
            "Install or build a desktop player compatible with this cartridge before exporting",
        )?;
        let mut bundle = ZipWriter::new(Cursor::new(Vec::new()));
        let deflate = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        bundle.start_file(target.binary(), deflate.unix_permissions(0o755))?;
        bundle.write_all(&player)?;
        bundle.start_file(
            "game.waffle",
            SimpleFileOptions::default().compression_method(CompressionMethod::Stored),
        )?;
        bundle.write_all(bytes)?;
        bundle.start_file("LICENSE", deflate)?;
        bundle.write_all(include_bytes!("../../LICENSE"))?;
        Ok(bundle.finish()?.into_inner())
    }
}

fn has_markers(path: &Path, markers: [&[u8]; 2]) -> io::Result<bool> {
    let mut file = match fs::File::open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(false),
        Err(error) => return Err(error),
    };
    let mut buffer = vec![0; 64 * 1024];
    let keep = markers.iter().map(|marker| marker.len()).max().unwrap() - 1;
    let finders = markers.map(memchr::memmem::Finder::new);
    let mut tail = 0;
    let mut found = [false; 2];
    loop {
        let read = file.read(&mut buffer[tail..])?;
        if read == 0 {
            return Ok(false);
        }
        let end = tail + read;
        for (finder, found) in finders.iter().zip(&mut found) {
            if !*found { *found = finder.find(&buffer[..end]).is_some(); }
        }
        if found == [true; 2] {
            return Ok(true);
        }
        tail = keep.min(end);
        buffer.copy_within(end - tail..end, 0);
    }
}

fn version(tag: &str) -> Option<(u32, u32, u32)> {
    let mut parts = tag.strip_prefix('v')?.split('.');
    let mut next = || parts.next()?.parse().ok();
    let version = (next()?, next()?, next()?);
    parts.next().is_none().then_some(version)
}

fn optional(file: &Path) -> Result<Option<Vec<u8>>> {
    match fs::read(file) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error.into()),
    }
}

fn atomic(path: &Path, bytes: &[u8], executable: bool) -> Result<()> {
    let parent = path.parent().ok_or("Missing output location")?;
    fs::create_dir_all(parent)?;
    let mut temporary = NamedTempFile::new_in(parent)?;
    temporary.write_all(bytes)?;
    #[cfg(unix)]
    if executable {
        use std::os::unix::fs::PermissionsExt;
        temporary
            .as_file()
            .set_permissions(fs::Permissions::from_mode(0o755))?;
    }
    #[cfg(not(unix))]
    let _ = executable;
    temporary.persist(path).map_err(|error| error.error)?;
    Ok(())
}
