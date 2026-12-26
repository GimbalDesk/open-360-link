//! The quitting GUI queues one exact version. The worker starts before eframe,
//! waits for the parent to exit and holds the installation lock until restart.
use super::{
    install::Installer, newer, Channel, LocalPreference, PersistedAppSettings, Preferences,
    StoreLock, INSTALLED,
};
#[cfg(any(windows, target_os = "linux"))]
use super::{net, portable};
#[cfg(any(windows, target_os = "linux"))]
use std::{
    fs::File,
    process::{Command, Stdio},
};
use std::{
    io,
    path::{Path, PathBuf},
};

pub(super) struct Backend(PathBuf);

impl Backend {
    pub(super) fn location(&self) -> PathBuf {
        self.0.clone()
    }

    pub(super) fn detect(exe: &Path, channel: Channel) -> Option<Self> {
        #[cfg(any(windows, target_os = "linux"))]
        if let Channel::Standalone(suffix) = channel {
            let root = exe.parent()?;
            if suffix == Channel::platform()?
                && exe == root.join(gui())
                && portable::eligible(root, suffix)
            {
                return Some(Self(root.to_owned()));
            }
        }
        let _ = (exe, channel);
        None
    }
}

pub(super) fn feedback(prefs: &Preferences, tag: &str) -> Option<(String, bool)> {
    if tag.strip_prefix('v') == Some(INSTALLED) && prefs.outcome.as_deref() == Some("installed") {
        return Some((format!("Open 360 Link updated to {INSTALLED}."), false));
    }
    if newer(tag) != Some(true) {
        return None;
    }
    let text = match prefs.outcome.as_deref() {
        Some("probe") => "The updated app couldn’t start. The previous version was restored.",
        Some("network") => super::install::DOWNLOAD_ERROR,
        Some("limited") => super::install::LIMITED,
        Some("feed") => super::install::FEED_ERROR,
        Some("signature" | "archive") => {
            "Couldn’t verify this release. Check for a signed update later."
        }
        Some("layout") => {
            "This folder has changed. Extract a fresh download into a separate folder."
        }
        Some("busy") => "Close other copies, the CLI and server before trying again.",
        Some("backup") => "A backup already exists. Move it before retrying the update.",
        Some("restore") => "Restore the previous folder from the backup beside the app.",
        Some("access") => "Check that the folder is writable and there’s enough free space.",
        _ => "Installation was interrupted. Check for updates to retry.",
    };
    Some((text.into(), true))
}

#[cfg(any(windows, target_os = "linux"))]
const WORKER: &str = "--finish-portable-update";

#[cfg(any(windows, target_os = "linux"))]
fn gui() -> &'static str {
    if cfg!(windows) {
        "open-360-link-gui.exe"
    } else {
        "open-360-link-gui"
    }
}

impl Installer {
    pub(super) fn launch(
        &mut self,
        tag: String,
        restart: bool,
        path: &Path,
        _fixture: bool,
    ) -> io::Result<()> {
        #[cfg(test)]
        if _fixture {
            self.handed_off = Some((tag, restart));
            return Ok(());
        }
        #[cfg(any(windows, target_os = "linux"))]
        {
            if !path.is_absolute() || path.starts_with(self.backend.location()) {
                return Err(io::Error::other("Update state must be outside the package"));
            }
            let exe = std::env::current_exe()?.canonicalize()?;
            // Windows locks running images. Run a private copy outside the
            // installation, and clean it up on the next launch.
            #[cfg(windows)]
            let exe = {
                let mut copy = tempfile::NamedTempFile::new_in(path.parent().unwrap())?;
                io::copy(&mut File::open(exe)?, &mut copy)?;
                let dest = path.with_extension("worker.exe");
                // A just-restarted GUI may have been unable to remove its still
                // running predecessor. Replace our reserved file atomically.
                drop(copy.persist(&dest).map_err(|e| e.error)?);
                dest
            };
            Command::new(exe)
                .arg(WORKER)
                .arg(std::process::id().to_string())
                .arg(tag)
                .arg(if restart { "restart" } else { "quit" })
                .current_dir(path.parent().unwrap())
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()?;
            Ok(())
        }
        #[cfg(not(any(windows, target_os = "linux")))]
        Err(io::Error::other("Unsupported installation"))
    }
}

#[cfg(windows)]
fn parent_exited(pid: u32) -> bool {
    use windows::Win32::{
        Foundation::{CloseHandle, ERROR_INVALID_PARAMETER, WAIT_OBJECT_0},
        System::Threading::{OpenProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE},
    };
    // SAFETY: the handle is used for synchronization only and closed once.
    unsafe {
        match OpenProcess(PROCESS_SYNCHRONIZE, false, pid) {
            Ok(handle) => {
                let exited = WaitForSingleObject(handle, 60_000) == WAIT_OBJECT_0;
                let _ = CloseHandle(handle);
                exited
            }
            Err(error) => error.code() == ERROR_INVALID_PARAMETER.to_hresult(),
        }
    }
}

#[cfg(target_os = "linux")]
fn parent_exited(pid: u32) -> bool {
    for _ in 0..600 {
        if rustix::process::getppid().map(|p| p.as_raw_nonzero().get() as u32) != Some(pid) {
            return true;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    false
}

#[cfg(any(windows, target_os = "linux"))]
const PROBE: &str = "--verify-portable-update";

#[cfg(any(windows, target_os = "linux"))]
fn probe(exe: &Path, tag: &str) -> bool {
    let Ok(mut child) = Command::new(exe)
        .arg(PROBE)
        .arg(tag)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    else {
        return false;
    };
    for _ in 0..150 {
        if let Ok(Some(status)) = child.try_wait() {
            return status.success();
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    let _ = child.kill();
    let _ = child.wait();
    false
}

#[cfg(any(windows, target_os = "linux"))]
pub(crate) fn run_worker() -> bool {
    let mut args = std::env::args_os().skip(1);
    let action = args.next();
    if action.as_deref() == Some(std::ffi::OsStr::new(PROBE)) {
        let version = concat!("v", env!("CARGO_PKG_VERSION"));
        if args.next().as_deref() != Some(std::ffi::OsStr::new(version)) || args.next().is_some() {
            std::process::exit(1);
        }
        return true;
    }
    if action.as_deref() != Some(std::ffi::OsStr::new(WORKER)) {
        return false;
    }
    let mut run = || -> Option<()> {
        let pid: u32 = args.next()?.to_str()?.parse().ok()?;
        let tag = args.next()?.into_string().ok()?;
        let restart = match args.next()?.to_str()? {
            "restart" => true,
            "quit" => false,
            _ => return None,
        };
        if pid < 2 || args.next().is_some() || newer(&tag) != Some(true) || !parent_exited(pid) {
            return None;
        }
        let suffix = Channel::platform()?;
        let channel = Channel::Standalone(suffix);
        let path = PersistedAppSettings::config_path().with_file_name(channel.file());
        let guard = File::options()
            .read(true)
            .write(true)
            .open(path.with_extension("install-lock"))
            .ok()?;
        guard.try_lock().ok()?;
        let prefs = Preferences::load_from(&path);
        let root = prefs.attempted_for?;
        if prefs.attempted.as_ref() != Some(&tag)
            || prefs.attempt_reported
            || prefs.outcome.is_some()
            || !path.is_absolute()
            || path.starts_with(&root)
        {
            return None;
        }
        let exe = root.join(gui());
        let worker = std::env::current_exe().ok()?.canonicalize().ok()?;
        #[cfg(windows)]
        if worker != path.with_extension("worker.exe").canonicalize().ok()? {
            return None;
        }
        #[cfg(target_os = "linux")]
        if worker != exe {
            return None;
        }
        if Channel::detect(&exe) != channel || Backend::detect(&exe, channel)?.location() != root {
            return None;
        }
        let before = portable::hash(&worker).ok()?;
        if portable::hash(&exe).ok()? != before {
            return None;
        }
        let result = portable::install(
            &root,
            suffix,
            &tag,
            include_str!("../../../../scripts/ci/sparkle-public-key.txt"),
            net::download,
            |exe| probe(exe, &tag),
        );
        if let Ok(_lock) = StoreLock::acquire(&path) {
            let mut prefs = Preferences::load_from(&path);
            if prefs.attempted.as_ref() == Some(&tag) && prefs.attempted_for.as_ref() == Some(&root)
            {
                prefs.outcome = Some(result.as_ref().err().copied().unwrap_or("installed").into());
                let _ = prefs.save_to(&path);
            }
        }
        drop(guard);
        if restart && (result.is_ok() || portable::hash(&exe).ok()? == before) {
            let _ = Command::new(exe).current_dir(root).spawn();
        }
        Some(())
    };
    let _ = run();
    true
}
