//! Mac installation. The release index can supply a numeric version,
//! never a command, binary, update feed or installation path.
use super::install::Installer;
use super::{newer, Channel, LocalPreference, PersistedAppSettings, Preferences, INSTALLED};
use std::ffi::CStr;
use std::fs::File;
use std::os::unix::fs::{FileExt, MetadataExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::{io, thread, time::Duration};

const FORMULA: &str = "gimbaldesk/tap/open-360-link";
const BUNDLE: &str = "Open 360 Link.app";
const WORKER: &str = "--finish-homebrew-update";

#[derive(Clone, Debug)]
pub(super) enum Backend {
    Sparkle(PathBuf),
    Brew(PathBuf),
}

impl Backend {
    pub(super) fn detect(exe: &Path, channel: Channel) -> Option<Self> {
        let app = exe.ancestors().nth(3)?;
        if !exe.ends_with("Contents/MacOS/open-360-link-gui")
            || app.extension()? != "app"
            || app.starts_with("/Volumes")
        {
            return None;
        }
        match channel {
            Channel::Standalone(_) => {
                let helper = app.join("Contents/Helpers/Open360Update");
                if !objc2::available!(macos = 12.0)
                    || !helper.is_file()
                    || helper.is_symlink()
                    || !app
                        .join("Contents/Frameworks/Sparkle.framework/Sparkle")
                        .is_file()
                    || app.join("Contents/Resources/ffmpeg-path").exists()
                    || app
                        .components()
                        .any(|c| c.as_os_str() == "Cellar" || c.as_os_str() == "AppTranslocation")
                {
                    return None;
                }
                Some(Self::Sparkle(app.to_owned()))
            }
            Channel::Brew => ["/opt/homebrew", "/usr/local"]
                .iter()
                .map(PathBuf::from)
                .find(|root| owns(root, app, INSTALLED))
                .map(Self::Brew),
            Channel::ManualOnly => None,
        }
    }

    pub(super) fn location(&self) -> PathBuf {
        match self {
            Self::Sparkle(path) => path.clone(),
            Self::Brew(root) => root.join("opt/open-360-link").join(BUNDLE),
        }
    }

    fn command(&self) -> io::Result<Command> {
        match self {
            Self::Sparkle(app) => Ok(Command::new(app.join("Contents/Helpers/Open360Update"))),
            Self::Brew(_) => {
                let mut cmd = Command::new(std::env::current_exe()?);
                cmd.arg(WORKER);
                Ok(cmd)
            }
        }
    }
}

pub(super) fn pinned(root: &Path) -> bool {
    root.join("var/homebrew/pinned/open-360-link")
        .symlink_metadata()
        .is_ok()
}

fn owns(root: &Path, app: &Path, version: &str) -> bool {
    let Some(keg) = app.parent() else {
        return false;
    };
    let Some(release) = keg.file_name().and_then(|v| v.to_str()) else {
        return false;
    };
    let revision = release.strip_prefix(version);
    if !matches!(revision, Some(""))
        && !revision.is_some_and(|s| {
            s.strip_prefix('_')
                .is_some_and(|n| n.parse::<u32>().is_ok())
        })
    {
        return false;
    }
    if app.file_name() != Some(BUNDLE.as_ref())
        || !root.join("bin/brew").is_file()
        || keg.parent() != Some(&root.join("Cellar/open-360-link"))
        || root
            .join("opt/open-360-link")
            .join(BUNDLE)
            .canonicalize()
            .as_deref()
            .ok()
            != Some(app)
    {
        return false;
    }
    let receipt = std::fs::read(keg.join("INSTALL_RECEIPT.json"))
        .ok()
        .and_then(|data| serde_json::from_slice::<serde_json::Value>(&data).ok());
    receipt
        .is_some_and(|r| r["source"]["tap"] == "gimbaldesk/tap" && r["source"]["spec"] == "stable")
}

fn brew(root: &Path, args: &[&str]) -> Command {
    let mut command = Command::new(root.join("bin/brew"));
    command
        .args(args)
        .current_dir("/")
        .env("HOMEBREW_NO_AUTO_UPDATE", "1")
        .env("HOMEBREW_NO_INSTALL_CLEANUP", "1")
        .env("HOMEBREW_NO_INSTALLED_DEPENDENTS_CHECK", "1")
        .env("GIT_TERMINAL_PROMPT", "0")
        .stdin(Stdio::null());
    command
}

// The lock file is shared with the Sparkle helper via stdin. It carries a short
// result code, never external error text, arguments, or paths.
fn record(guard: &File, result: &str) {
    if let Err(error) = guard.write_all_at(result.as_bytes(), 0) {
        tracing::warn!(%error, "Cannot record update outcome");
    }
}

pub(super) fn feedback(guard: &File, tag: &str) -> Option<(String, bool)> {
    let mut bytes = [0; 48];
    let len = guard.read_at(&mut bytes, 0).ok()?;
    let code = std::str::from_utf8(&bytes[..len]).ok()?;
    if tag.strip_prefix('v') == Some(INSTALLED) && code == "installed" {
        return Some((format!("Open 360 Link updated to {INSTALLED}."), false));
    }
    if newer(tag) != Some(true) {
        return None;
    }
    let message = match code {
        "brew-pin" => "Homebrew has pinned this version. Manage the pin in Homebrew.",
        "brew-trust" => "Homebrew doesn’t trust this formula. Review its source in Terminal.",
        "brew-moved" => "The Homebrew installation changed. Reopen the current Homebrew copy.",
        "brew-refresh" => {
            "Homebrew couldn’t refresh its packages. Check your connection and retry."
        }
        "brew-version" => "Homebrew offers a different version. Check again before installing.",
        "brew-checksum" => {
            "Homebrew rejected the download because its checksum didn’t match. Try again later."
        }
        "brew-upgrade" => {
            "Homebrew couldn’t install the update. Run brew upgrade gimbaldesk/tap/open-360-link in Terminal for details."
        }
        "brew-verify" => "The updated app failed verification. Reinstall it through Homebrew.",
        "network" => super::install::DOWNLOAD_ERROR,
        "limited" => super::install::LIMITED,
        "feed" => super::install::FEED_ERROR,
        "signature" => "Update verification failed. Check for a new signed release.",
        "release" => "The signed release doesn’t match this update. Check again before installing.",
        "access" => "Move the app to a writable Applications folder and try again.",
        "install" => "Couldn’t install the update. Check available disk space and try again.",
        "installed" => "This copy is still on the previous version. Open the updated app.",
        _ => "Installation was interrupted. Check for updates to retry.",
    };
    Some((message.to_owned(), true))
}

type Upgrade = Result<PathBuf, &'static str>;

// Refresh metadata only after consent. Do not let a moving tap change the
// approved version between the check and an implicit brew auto-update.
fn upgrade(root: &Path, old: &Path, version: &str, stage: impl Fn(&'static CStr)) -> Upgrade {
    let check_owner = || {
        if pinned(root) {
            Err("brew-pin")
        } else if !owns(root, old, INSTALLED) {
            Err("brew-moved")
        } else {
            Ok(())
        }
    };
    check_owner()?;
    stage(c"Refreshing Homebrew packages…");
    if !brew(root, &["update", "--quiet"])
        .status()
        .is_ok_and(|s| s.success())
    {
        return Err("brew-refresh");
    }
    stage(c"Checking the available version…");
    let info = brew(root, &["info", "--json=v2", "--formula", FORMULA])
        .output()
        .map_err(|_| "brew-refresh")?;
    if !info.status.success() {
        if String::from_utf8_lossy(&info.stderr).contains("untrusted tap") {
            return Err("brew-trust");
        }
        return Err("brew-refresh");
    }
    let data: serde_json::Value =
        serde_json::from_slice(&info.stdout).map_err(|_| "brew-refresh")?;
    let formula = &data["formulae"][0];
    if formula["pinned"] == true {
        return Err("brew-pin");
    }
    if formula["full_name"] != FORMULA
        || formula["tap"] != "gimbaldesk/tap"
        || formula["pinned"] != false
        || formula["linked_keg"].as_str()
            != old
                .parent()
                .and_then(Path::file_name)
                .and_then(|s| s.to_str())
    {
        return Err("brew-moved");
    }
    if formula["outdated"] != true || formula["versions"]["stable"] != version {
        return Err("brew-version");
    }
    check_owner()?;
    stage(c"Installing the app and its dependencies…");
    let result = brew(root, &["upgrade", "--formula", FORMULA])
        .stdout(Stdio::null())
        .output()
        .map_err(|_| "brew-upgrade")?;
    if !result.status.success() {
        let error = String::from_utf8_lossy(&result.stderr);
        if error.contains("reports different checksum") || error.contains("SHA256 mismatch") {
            return Err("brew-checksum");
        }
        return Err("brew-upgrade");
    }
    stage(c"Verifying the updated app…");
    let updated = root
        .join("opt/open-360-link")
        .join(BUNDLE)
        .canonicalize()
        .map_err(|_| "brew-verify")?;
    if !owns(root, &updated, version)
        || !updated.join("Contents/MacOS/open-360-link-gui").is_file()
        || !Command::new("/usr/bin/codesign")
            .args(["--verify", "--strict"])
            .arg(&updated)
            .status()
            .is_ok_and(|s| s.success())
    {
        return Err("brew-verify");
    }
    Ok(updated)
}

fn run_upgrade(root: &Path, old: &Path, version: &str, restart: bool) -> Upgrade {
    if !restart {
        return upgrade(root, old, version, |_| {});
    }
    unsafe extern "C" {
        fn open360_progress_begin(version: *const std::ffi::c_char);
        fn open360_progress_set(stage: *const std::ffi::c_char, fraction: f64);
        fn open360_progress_pump();
        fn open360_progress_end();
    }
    let label = std::ffi::CString::new(version).map_err(|_| "brew-version")?;
    // SAFETY: this is the worker's main thread. The panel copies each label,
    // and Ruby/CLI work runs on a separate thread without touching AppKit.
    unsafe { open360_progress_begin(label.as_ptr()) };
    let result = thread::scope(|scope| {
        use std::sync::mpsc::{channel, RecvTimeoutError};
        let (send, receive) = channel();
        let task = scope.spawn(move || {
            upgrade(root, old, version, |stage| {
                let _ = send.send(stage);
            })
        });
        loop {
            match receive.recv_timeout(Duration::from_millis(40)) {
                Ok(stage) => unsafe { open360_progress_set(stage.as_ptr(), -1.) },
                Err(RecvTimeoutError::Disconnected) => break,
                Err(RecvTimeoutError::Timeout) => {}
            }
            unsafe { open360_progress_pump() };
        }
        task.join().unwrap_or(Err("brew-upgrade"))
    });
    unsafe { open360_progress_end() };
    result
}

// Enter before creating a window, USB watcher, hotkeys or capture workers.
// The only possible operation is an upgrade of this exact unversioned keg.
pub(crate) fn run_worker() -> bool {
    let mut args = std::env::args_os().skip(1);
    if args.next().as_deref() != Some(std::ffi::OsStr::new(WORKER)) {
        return false;
    }
    let mut worker = || -> Option<()> {
        let parent: u32 = args.next()?.to_str()?.parse().ok()?;
        let version = args.next()?.into_string().ok()?;
        let restart = match args.next()?.to_str()? {
            "restart" => true,
            "quit" => false,
            _ => return None,
        };
        let tag = format!("v{version}");
        if parent < 2 || args.next().is_some() || newer(&tag) != Some(true) {
            return None;
        }
        let exe = std::env::current_exe().ok()?.canonicalize().ok()?;
        let Backend::Brew(root) = Backend::detect(&exe, Channel::detect(&exe))? else {
            return None;
        };
        let old = exe.ancestors().nth(3)?;
        // stdin is the exclusive guard inherited from the quitting GUI.
        use std::os::fd::AsFd;
        let lock = File::from(std::io::stdin().as_fd().try_clone_to_owned().ok()?);
        let prefs = PersistedAppSettings::config_path().with_file_name(Channel::Brew.file());
        let expected = prefs
            .with_extension("install-lock")
            .symlink_metadata()
            .ok()?;
        let inherited = lock.metadata().ok()?;
        if !expected.is_file()
            || (inherited.dev(), inherited.ino()) != (expected.dev(), expected.ino())
            || lock.try_lock().is_err()
            || Preferences::load_from(&prefs).attempted.as_ref() != Some(&tag)
        {
            return None;
        }
        unsafe extern "C" {
            fn getppid() -> i32;
        }
        for _ in 0..600 {
            // SAFETY: getppid takes no arguments and cannot fail on macOS.
            let current_parent = unsafe { getppid() } as u32;
            if current_parent == 1 {
                let result = run_upgrade(&root, old, &version, restart);
                record(&lock, result.as_ref().err().copied().unwrap_or("installed"));
                let target = result.as_deref().unwrap_or(old);
                let _ = lock.unlock();
                if restart && target.is_dir() {
                    let _ = Command::new("/usr/bin/open").arg("-n").arg(target).status();
                }
                return Some(());
            }
            if current_parent != parent {
                return None;
            }
            thread::sleep(Duration::from_millis(100));
        }
        None
    };
    let _ = worker();
    true
}

impl Installer {
    pub(super) fn launch(
        &mut self,
        tag: String,
        restart: bool,
        _path: &Path,
        _fixture: bool,
    ) -> io::Result<()> {
        self.guard.set_len(0)?;
        #[cfg(test)]
        if _fixture {
            if let (Backend::Brew(root), Some(old)) = (&self.backend, &self.brew_app) {
                let result = upgrade(root, old, &tag[1..], |_| {});
                record(
                    &self.guard,
                    result.as_ref().err().copied().unwrap_or("installed"),
                );
                result.map_err(io::Error::other)?;
            }
            self.handed_off = Some((tag, restart));
            return Ok(());
        }
        self.backend
            .command()?
            .arg(std::process::id().to_string())
            .arg(&tag[1..])
            .arg(if restart { "restart" } else { "quit" })
            .current_dir("/")
            .stdin(self.guard.try_clone()?)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?;
        self.worker_started = true;
        Ok(())
    }
}
