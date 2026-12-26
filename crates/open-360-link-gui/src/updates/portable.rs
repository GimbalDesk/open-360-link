//! Install only a complete, authenticated portable release. No path, URL or
//! command from the release index or feed is used as an installation destination.
use super::{newer, INSTALLED, RELEASES};
use base64::{engine::general_purpose::STANDARD, Engine};
use ed25519_dalek::{Signature, VerifyingKey};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::{self, Read},
    path::{Path, PathBuf},
};

const FALLBACK_FEED: &str =
    "https://raw.githubusercontent.com/GimbalDesk/open-360-link/update-feeds/portable.json";
const MANIFEST: &str = "install-manifest.json";
const MAX_ARCHIVE: u64 = 64 * 1024 * 1024;
const MAX_TREE: u64 = 128 * 1024 * 1024;
type Result<T> = std::result::Result<T, &'static str>;

#[derive(Deserialize)]
struct Feed {
    message: String,
    signature: String,
}

fn signed_hash(data: &[u8], key: &str, tag: &str, name: &str) -> Option<String> {
    let feed: Feed = serde_json::from_slice(data).ok()?;
    let key = VerifyingKey::from_bytes(&STANDARD.decode(key.trim()).ok()?.try_into().ok()?).ok()?;
    let signature = Signature::from_slice(&STANDARD.decode(feed.signature).ok()?).ok()?;
    key.verify_strict(feed.message.as_bytes(), &signature)
        .ok()?;
    let mut lines = feed.message.lines();
    if lines.next()? != "Open 360 Link portable update v1" || lines.next()? != tag {
        return None;
    }
    lines.find_map(|line| {
        let (hash, file) = line.split_once("  ")?;
        (file == name && hash.len() == 64).then(|| hash.to_owned())
    })
}

#[derive(Deserialize)]
struct Manifest {
    version: String,
    platform: String,
    files: BTreeMap<String, String>,
}

fn regular(path: &Path) -> bool {
    path.symlink_metadata()
        .is_ok_and(|m| m.is_file() && !linked(&m))
}

#[cfg(windows)]
fn linked(meta: &fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    meta.file_attributes() & 0x400 != 0 // FILE_ATTRIBUTE_REPARSE_POINT, including junctions
}
#[cfg(not(windows))]
fn linked(meta: &fs::Metadata) -> bool {
    meta.is_symlink()
}

fn extension(suffix: &str) -> &'static str {
    if suffix.ends_with(".zip") {
        ".exe"
    } else {
        ""
    }
}

fn manifest(root: &Path, version: &str, suffix: &str) -> Option<Manifest> {
    let path = root.join(MANIFEST);
    if !regular(&path) || path.metadata().ok()?.len() > 64 * 1024 {
        return None;
    }
    let manifest: Manifest = serde_json::from_slice(&fs::read(path).ok()?).ok()?;
    if manifest.version != version
        || manifest.platform != suffix
        || !manifest.files.contains_key("install-source")
        || !["gui", "ctl", "server"].iter().all(|tool| {
            let name = format!("open-360-link-{tool}{}", extension(suffix));
            manifest.files.contains_key(&name) && regular(&root.join(name))
        })
    {
        return None;
    }
    Some(manifest)
}

// Cheap startup check. Hash the entire installation only in the worker.
pub(super) fn eligible(root: &Path, suffix: &str) -> bool {
    let Some(parent) = root.parent() else {
        return false;
    };
    if parent.parent().is_none()
        || root.to_str().is_none()
        || root.canonicalize().ok().as_deref() != Some(root)
    {
        return false;
    }
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::fs::MetadataExt;
        let uid = rustix::process::geteuid().as_raw();
        if ![parent, root].iter().all(|dir| {
            dir.metadata()
                .is_ok_and(|m| m.uid() == uid && m.mode() & 0o022 == 0 && m.mode() & 0o200 != 0)
        }) {
            return false;
        }
    }
    regular(&root.join("install-source")) && manifest(root, INSTALLED, suffix).is_some()
}

pub(super) fn hash(path: &Path) -> io::Result<String> {
    let mut digest = Sha256::new();
    io::copy(&mut File::open(path)?, &mut digest)?;
    Ok(format!("{:x}", digest.finalize()))
}

// A package marker alone never authorizes replacing a directory. Reject added,
// changed or removed files (including recordings) and links at any depth.
fn verify_tree(root: &Path, version: &str, suffix: &str) -> Result<()> {
    let mut files = manifest(root, version, suffix).ok_or("layout")?.files;
    let mut dirs = vec![root.to_owned()];
    let mut left = MAX_TREE;
    while let Some(dir) = dirs.pop() {
        for entry in fs::read_dir(dir).map_err(|_| "layout")? {
            let path = entry.map_err(|_| "layout")?.path();
            let meta = path.symlink_metadata().map_err(|_| "layout")?;
            if linked(&meta) {
                return Err("layout");
            }
            let name = path
                .strip_prefix(root)
                .unwrap()
                .to_str()
                .ok_or("layout")?
                .replace('\\', "/");
            if meta.is_dir() {
                if !files.keys().any(|key| key.starts_with(&format!("{name}/"))) {
                    return Err("layout");
                }
                dirs.push(path);
            } else if name != MANIFEST {
                left = left.checked_sub(meta.len()).ok_or("layout")?;
                if !meta.is_file()
                    || files.remove(&name).ok_or("layout")? != hash(&path).map_err(|_| "layout")?
                {
                    return Err("layout");
                }
            }
        }
    }
    if !files.is_empty()
        || fs::read(root.join("install-source")).map_err(|_| "layout")? != b"standalone\n"
    {
        return Err("layout");
    }
    Ok(())
}

struct Extraction<'a> {
    tree: &'a Path,
    prefix: String,
    left: u64,
}

impl Extraction<'_> {
    fn file(&mut self, raw: &[u8], reader: impl Read) -> Result<()> {
        let name = std::str::from_utf8(raw)
            .map_err(|_| "archive")?
            .strip_prefix(&self.prefix)
            .ok_or("archive")?;
        if name.len() > 240
            || !name.split('/').all(|part| {
                !part.is_empty()
                    && !part.starts_with('.')
                    && !part.ends_with('.')
                    && part
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
            })
        {
            return Err("archive");
        }
        let path = self.tree.join(name);
        fs::create_dir_all(path.parent().unwrap()).map_err(|_| "access")?;
        let mut file = File::create_new(&path).map_err(|_| "archive")?;
        let size = io::copy(&mut reader.take(self.left + 1), &mut file).map_err(|_| "archive")?;
        self.left = self.left.checked_sub(size).ok_or("archive")?;
        #[cfg(unix)]
        if matches!(
            name,
            "open-360-link-gui" | "open-360-link-ctl" | "open-360-link-server"
        ) {
            use std::os::unix::fs::PermissionsExt;
            file.set_permissions(fs::Permissions::from_mode(0o755))
                .map_err(|_| "access")?;
        }
        file.sync_all().map_err(|_| "access")
    }

    fn unpack(&mut self, suffix: &str, data: &[u8]) -> Result<()> {
        #[cfg(any(windows, test))]
        if suffix.ends_with(".zip") {
            let mut zip = zip::ZipArchive::new(io::Cursor::new(data)).map_err(|_| "archive")?;
            if zip.len() > 256 {
                return Err("archive");
            }
            for i in 0..zip.len() {
                let entry = zip.by_index(i).map_err(|_| "archive")?;
                if !entry.is_file() || entry.is_symlink() {
                    return Err("archive");
                }
                let name = entry.name_raw().to_vec();
                self.file(&name, entry)?;
            }
            return Ok(());
        }
        #[cfg(any(target_os = "linux", test))]
        if suffix.ends_with(".tar.gz") {
            let mut tar = tar::Archive::new(flate2::read::GzDecoder::new(data));
            for (i, entry) in tar.entries().map_err(|_| "archive")?.enumerate() {
                let entry = entry.map_err(|_| "archive")?;
                if i >= 256 {
                    return Err("archive");
                }
                let kind = entry.header().entry_type();
                // Never extract directory metadata or links.
                if kind.is_dir() {
                    continue;
                }
                if !kind.is_file() {
                    return Err("archive");
                }
                let name = entry.path_bytes().into_owned();
                self.file(&name, entry)?;
            }
            return Ok(());
        }
        Err("archive")
    }
}

fn swap(root: &Path, staged: &Path, backup: &Path) -> Result<()> {
    if backup.try_exists().map_err(|_| "access")? || backup.is_symlink() {
        return Err("backup");
    }
    #[cfg(target_os = "linux")]
    {
        use rustix::fs::{renameat_with, RenameFlags, CWD};
        renameat_with(CWD, staged, CWD, backup, RenameFlags::NOREPLACE).map_err(|_| "access")?;
        if renameat_with(CWD, root, CWD, backup, RenameFlags::EXCHANGE).is_err() {
            let _ = fs::rename(backup, staged);
            return Err("access");
        }
    }
    #[cfg(not(target_os = "linux"))]
    {
        fs::rename(root, backup).map_err(|_| "busy")?;
        if fs::rename(staged, root).is_err() {
            fs::rename(backup, root).map_err(|_| "restore")?;
            return Err("access");
        }
    }
    Ok(())
}

pub(super) fn install(
    root: &Path,
    suffix: &str,
    tag: &str,
    public_key: &str,
    mut download: impl FnMut(&str, u64) -> Result<Vec<u8>>,
    probe: impl FnOnce(&Path) -> bool,
) -> Result<PathBuf> {
    if newer(tag) != Some(true) || !eligible(root, suffix) {
        return Err("layout");
    }
    verify_tree(root, INSTALLED, suffix)?;
    let parent = root.parent().unwrap();
    let mut name = root.file_name().unwrap().to_owned();
    name.push(format!(".previous-v{INSTALLED}"));
    let backup = parent.join(name);
    if backup.try_exists().map_err(|_| "access")? {
        return Err("backup");
    }
    let stage = tempfile::Builder::new()
        .prefix(".open360-")
        .tempdir_in(parent)
        .map_err(|_| "access")?;
    let tree = stage.path().join("package");
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        fs::DirBuilder::new()
            .mode(0o700)
            .create(&tree)
            .map_err(|_| "access")?;
    }
    let asset = format!("open-360-link-{tag}-{suffix}");
    let primary = format!("{}/{tag}/portable.json", super::PAGES);
    let feed = download(&primary, 16 * 1024).or_else(|first| {
        // One delayed request to the mirror. Invalid signed data and package
        // downloads are never retried or accepted from a different source.
        std::thread::sleep(std::time::Duration::from_secs(1));
        download(FALLBACK_FEED, 16 * 1024).map_err(|second| {
            if first == "limited" || second == "limited" {
                "limited"
            } else {
                "feed"
            }
        })
    })?;
    let expected = signed_hash(&feed, public_key, tag, &asset).ok_or("signature")?;
    let data = download(&format!("{RELEASES}/download/{tag}/{asset}"), MAX_ARCHIVE)?;
    if format!("{:x}", Sha256::digest(&data)) != expected {
        return Err("signature");
    }
    let stem = asset
        .strip_suffix(".tar.gz")
        .or_else(|| asset.strip_suffix(".zip"))
        .ok_or("archive")?;
    Extraction {
        tree: &tree,
        prefix: format!("{stem}/"),
        left: MAX_TREE,
    }
    .unpack(suffix, &data)?;
    verify_tree(&tree, &tag[1..], suffix).map_err(|_| "archive")?;
    // The download can take minutes. Repeat ownership and contents checks.
    if !eligible(root, suffix) {
        return Err("layout");
    }
    verify_tree(root, INSTALLED, suffix)?;
    for tool in ["ctl", "server"] {
        // A non-truncating write open fails for executing images on Linux and Windows.
        File::options()
            .write(true)
            .open(root.join(format!("open-360-link-{tool}{}", extension(suffix))))
            .map_err(|_| "busy")?;
    }
    swap(root, &tree, &backup)?;
    // Run only the signed GUI, without starting the camera or a window. An
    // unusable executable (e.g. missing shared libraries) rolls back the swap.
    let gui = root.join(format!("open-360-link-gui{}", extension(suffix)));
    if !probe(&gui) {
        #[cfg(target_os = "linux")]
        {
            use rustix::fs::{renameat_with, RenameFlags, CWD};
            renameat_with(CWD, root, CWD, &backup, RenameFlags::EXCHANGE).map_err(|_| "restore")?;
            fs::rename(&backup, &tree).map_err(|_| "backup")?;
        }
        #[cfg(not(target_os = "linux"))]
        {
            fs::rename(root, &tree).map_err(|_| "restore")?;
            fs::rename(&backup, root).map_err(|_| "restore")?;
        }
        return Err("probe");
    }
    Ok(backup)
}
