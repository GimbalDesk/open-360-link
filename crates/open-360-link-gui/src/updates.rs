//! Desktop release checks and opt-in installation for supported packages.
mod install;
#[cfg(any(test, target_os = "linux", windows))]
mod portable;
#[cfg(test)]
mod portable_tests;
#[cfg(not(target_os = "macos"))]
mod worker;
use install::Installer;
#[cfg(target_os = "macos")]
use mac::Backend;

#[cfg(target_os = "macos")]
pub(crate) use mac::run_worker;
#[cfg(any(target_os = "linux", windows))]
pub(crate) use worker::run_worker;
#[cfg(target_os = "macos")]
pub(crate) mod mac;
mod net;
#[cfg(test)]
pub(crate) mod tests;
mod ui;

use crate::{
    preference_file::LocalPreference, state::PersistedAppSettings, store_lock::StoreLock,
    Insta360App,
};
use egui::Context;
use serde::{Deserialize, Serialize};
use std::{
    io,
    path::{Path, PathBuf},
    sync::mpsc,
    time::{Duration, SystemTime},
};

const DAY: u64 = 86_400;
const CHECK_COOLDOWN: u64 = 60;
const PAGES: &str = "https://gimbaldesk.github.io/open-360-link/updates";
const INSTALLED: &str = env!("CARGO_PKG_VERSION");
const RELEASES: &str = "https://github.com/GimbalDesk/open-360-link/releases";

#[derive(Clone, Copy, PartialEq)]
enum Channel {
    Standalone(&'static str),
    Brew,
    ManualOnly,
}

impl Channel {
    fn platform() -> Option<&'static str> {
        Some(match (std::env::consts::OS, std::env::consts::ARCH) {
            ("macos", "aarch64") => "macos-arm64.dmg",
            ("macos", "x86_64") => "macos-x86_64.dmg",
            ("windows", "x86_64") => "windows-x86_64.zip",
            ("linux", "aarch64") => "linux-arm64.tar.gz",
            ("linux", "x86_64") => "linux-x86_64.tar.gz",
            _ => return None,
        })
    }

    fn detect(exe: &Path) -> Self {
        let (Some(dir), Some(suffix)) = (exe.parent(), Self::platform()) else {
            return Self::ManualOnly;
        };
        let resources = if cfg!(target_os = "macos") && dir.ends_with("Contents/MacOS") {
            dir.parent().unwrap().join("Resources")
        } else {
            dir.to_owned()
        };
        let marker = std::fs::read_to_string(resources.join("install-source")).unwrap_or_default();
        match marker.trim() {
            "standalone" => Self::Standalone(suffix),
            "homebrew" => Self::Brew,
            // Older tap bundles have only the FFmpeg marker. Require the exact unversioned
            // keg and a numeric version directory. HEAD and @version kegs stay manual.
            "" if cfg!(target_os = "macos") && resources.join("ffmpeg-path").is_file() => {
                let Some(keg) = resources.ancestors().nth(3) else {
                    return Self::ManualOnly;
                };
                let release = keg.file_name().and_then(|v| v.to_str()).unwrap_or_default();
                if keg
                    .parent()
                    .is_some_and(|p| p.ends_with("Cellar/open-360-link"))
                    && release.split('_').next() == Some(INSTALLED)
                {
                    Self::Brew
                } else {
                    Self::ManualOnly
                }
            }
            _ => Self::ManualOnly,
        }
    }

    fn file(self) -> String {
        match self {
            Self::Standalone(suffix) => format!("updates-{suffix}.json"),
            Self::Brew => "updates-homebrew.json".into(),
            Self::ManualOnly => Preferences::FILE_NAME.into(),
        }
    }
}

#[derive(Default, Deserialize, Serialize)]
#[serde(default)]
struct Preferences {
    auto: bool,
    install_on_quit: Option<PathBuf>,
    attempted: Option<String>,
    attempted_for: Option<PathBuf>,
    attempt_reported: bool,
    #[cfg(not(target_os = "macos"))]
    outcome: Option<String>,
    next_check: u64,
    check_after: u64,
    retry_at: u64,
    install_after: u64,
    skip: Option<String>,
    cached: Option<Cached>,
}

#[derive(Deserialize, Serialize, Clone)]
struct Cached {
    tag: String,
    etag: Option<String>,
    #[serde(default)]
    checked_at: u64,
}

impl LocalPreference for Preferences {
    const FILE_NAME: &'static str = "updates.json";
}
#[derive(Deserialize)]
struct Release {
    tag_name: String,
    draft: bool,
    prerelease: bool,
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    state: String,
    size: u64,
}

fn version(raw: &str) -> Option<[u32; 3]> {
    let mut parts = raw.split('.');
    let mut numbers = [0; 3];
    for number in &mut numbers {
        let part = parts.next()?;
        *number = part.parse().ok()?;
        if number.to_string() != part {
            return None;
        }
    }
    parts.next().is_none().then_some(numbers)
}

fn newer(tag: &str) -> Option<bool> {
    Some(version(tag.strip_prefix('v')?)? > version(INSTALLED)?)
}

fn validate(raw: &str, channel: Channel) -> Result<String, Status> {
    let release: Release = serde_json::from_str(raw).map_err(|_| Status::Failed)?;
    let tag = release.tag_name;
    let update = newer(&tag).ok_or(Status::Failed)?;
    if release.draft || release.prerelease {
        return Err(Status::Failed);
    }
    if let Channel::Standalone(suffix) = channel {
        let file = format!("open-360-link-{tag}-{suffix}");
        if update
            && !release
                .assets
                .iter()
                .any(|a| a.name == file && a.state == "uploaded" && a.size > 0)
        {
            return Err(Status::Missing);
        }
    }
    Ok(tag)
}

#[derive(Default)]
enum Status {
    #[default]
    Idle,
    Available(String),
    Skipped(String),
    Current,
    Failed,
    Missing,
    Limited,
    Recent,
}

type Reply = io::Result<Vec<u8>>;
struct Pending {
    manual: bool,
    reply: mpsc::Receiver<Reply>,
}

pub(crate) struct Updates {
    channel: Channel,
    path: PathBuf,
    prefs: Preferences,
    pending: Option<Pending>,
    status: Status,
    paused: bool,
    saving_error: bool,
    opener: Option<mpsc::Receiver<bool>>,
    open_failed: bool,
    installer: Option<Installer>,
    #[cfg(test)]
    fixture: Option<tests::Fixture>,
}

impl Insta360App {
    pub(crate) fn poll_updates(&mut self, ctx: &Context) {
        let paused = self.state.recording_busy()
            || self.video_engine.is_recording()
            || self.video_engine.is_saving_recording()
            || self.video_engine.is_saving_screenshot()
            || (self.startup.is_pending() && !self.startup.timed_out());
        if let Some(updates) = &mut self.state.updates {
            updates.paused = paused;
            if !paused {
                updates.poll(ctx);
                if let Some((message, error)) = updates.take_install_notice() {
                    self.state.show_toast(message, error);
                }
            }
        }
    }
}

impl Updates {
    pub(crate) fn load() -> io::Result<Self> {
        let channel = std::env::current_exe()
            .and_then(|p| p.canonicalize())
            .map(|p| Channel::detect(&p))
            .unwrap_or(Channel::ManualOnly);
        let path = PersistedAppSettings::config_path().with_file_name(channel.file());
        let mut updates = Self::new(path, channel);
        match Installer::detect(channel, &updates.path) {
            Ok(installer) => updates.installer = installer,
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                return Err(io::Error::other(
                    "An update is in progress. Try again shortly.",
                ));
            }
            Err(error) => tracing::warn!(%error, "Cannot enable installation"),
        }
        Ok(updates)
    }

    fn new(path: PathBuf, channel: Channel) -> Self {
        let prefs = Preferences::load_from(&path);
        let mut updates = Self {
            channel,
            path,
            prefs,
            pending: None,
            status: Status::Idle,
            paused: false,
            saving_error: false,
            opener: None,
            open_failed: false,
            installer: None,
            #[cfg(test)]
            fixture: None,
        };
        if updates.automatic() {
            updates.display_cached(false);
        }
        updates
    }

    fn automatic(&self) -> bool {
        self.channel != Channel::ManualOnly && self.prefs.auto
    }

    fn now(&self) -> u64 {
        #[cfg(test)]
        if let Some(f) = &self.fixture {
            return f.now;
        }
        SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs()
    }

    // Share reservations across windows. Never hold a lock while waiting for GitHub.
    fn persist(&mut self, change: impl FnOnce(&mut Preferences)) -> bool {
        let save = || -> io::Result<Preferences> {
            std::fs::create_dir_all(self.path.parent().unwrap())?;
            let _lock = StoreLock::acquire(&self.path)?;
            let mut prefs = Preferences::load_from(&self.path);
            change(&mut prefs);
            prefs.save_to(&self.path)?;
            Ok(prefs)
        };
        match save() {
            Ok(prefs) => {
                self.prefs = prefs;
                self.saving_error = false;
                true
            }
            Err(error) => {
                tracing::warn!(%error, "Cannot save update preferences");
                self.saving_error = true;
                false
            }
        }
    }

    fn display_cached(&mut self, manual: bool) {
        self.status = match &self.prefs.cached {
            Some(cache) if newer(&cache.tag) == Some(true) => {
                if !manual && self.prefs.skip.as_ref() == Some(&cache.tag) {
                    Status::Skipped(cache.tag.clone())
                } else {
                    Status::Available(cache.tag.clone())
                }
            }
            Some(cache) if newer(&cache.tag) == Some(false) => Status::Current,
            _ => Status::Idle,
        };
    }

    fn set_automatic(&mut self, ctx: &Context, on: bool) {
        if self.persist(|p| {
            p.auto = on;
            if !on {
                p.cached = None;
                p.install_on_quit = None;
            }
        }) {
            if on {
                self.display_cached(false);
            } else {
                self.pending = None;
                self.status = Status::Idle;
                self.open_failed = false;
            }
            ctx.request_repaint();
        }
    }

    fn start(&mut self, ctx: &Context, manual: bool) {
        if self.paused || self.pending.is_some() {
            return;
        }
        let now = self.now();
        // A crash, a second window or a discarded in-flight response must
        // not create a burst. Reserve before spawning, even for manual checks.
        let mut reserved = false;
        if !self.persist(|p| {
            if (manual || (p.auto && p.next_check <= now)) && p.check_after.max(p.retry_at) <= now {
                p.check_after = now + CHECK_COOLDOWN;
                if p.auto {
                    p.next_check = now + DAY;
                }
                reserved = true;
            }
        }) {
            self.prefs.next_check = now + CHECK_COOLDOWN;
            ctx.request_repaint_after(Duration::from_secs(CHECK_COOLDOWN));
            return;
        }
        if !reserved {
            if manual && self.prefs.retry_at > now {
                self.status = Status::Limited;
            } else if manual {
                if self
                    .prefs
                    .cached
                    .as_ref()
                    .is_some_and(|c| c.checked_at <= now && now - c.checked_at < CHECK_COOLDOWN)
                {
                    self.display_cached(true);
                } else if !matches!(self.status, Status::Failed | Status::Missing) {
                    self.status = Status::Recent;
                }
            } else if self.automatic() {
                self.display_cached(false);
            } else {
                self.status = Status::Idle;
            }
            ctx.request_repaint();
            return;
        }
        let (send, reply) = mpsc::channel();
        if let Some(installer) = &mut self.installer {
            installer.confirming = None;
        }
        self.pending = Some(Pending { manual, reply });
        self.open_failed = false;
        let ctx = ctx.clone();
        let etag = self
            .prefs
            .cached
            .as_ref()
            .filter(|c| newer(&c.tag).is_some())
            .and_then(|c| c.etag.clone());
        #[cfg(test)]
        if let Some(f) = &self.fixture {
            f.requests.send(tests::Request(send, ctx, etag)).unwrap();
            return;
        }
        if std::thread::Builder::new()
            .name("release-check".into())
            .spawn(move || {
                tracing::info!(manual, "Requesting the desktop release index");
                let _ = send.send(net::fetch(etag.as_deref()));
                ctx.request_repaint();
            })
            .is_err()
        {
            self.pending = None;
            if manual {
                self.status = Status::Failed;
            }
        }
    }

    fn finish(&mut self, raw: Reply, manual: bool) -> Result<(), Status> {
        let now = self.now();
        let data = raw.map_err(|_| Status::Failed)?;
        let response = net::parse(&data, now).ok_or(Status::Failed)?;
        let cached = match response.code {
            200 => Cached {
                tag: validate(response.body, self.channel)?,
                etag: response.etag,
                checked_at: now,
            },
            304 => {
                let cached = self
                    .prefs
                    .cached
                    .clone()
                    .filter(|c| c.etag.is_some() && newer(&c.tag).is_some())
                    .ok_or(Status::Failed)?;
                Cached {
                    checked_at: now,
                    ..cached
                }
            }
            403 | 429 => {
                let until = response.retry_at.clamp(now + CHECK_COOLDOWN, now + DAY);
                if !self.persist(|p| p.retry_at = p.retry_at.max(until)) {
                    self.prefs.retry_at = until;
                }
                return Err(Status::Limited);
            }
            _ => return Err(Status::Failed),
        };
        // A manual check also shares its validated result with another
        // window. Reusing the result never renews its installation eligibility.
        if !self.persist(|p| {
            if p.auto || manual {
                p.cached = Some(cached.clone());
                p.next_check = now + DAY;
            }
        }) && !manual
        {
            return Ok(());
        }
        if !self.automatic() && !manual {
            self.status = Status::Idle;
            return Ok(());
        }
        self.prefs.cached = Some(cached);
        self.display_cached(manual);
        Ok(())
    }

    fn poll(&mut self, ctx: &Context) {
        if let Some(rx) = &self.opener {
            match rx.try_recv() {
                Err(mpsc::TryRecvError::Empty) => (),
                result => {
                    self.open_failed = !matches!(result, Ok(true));
                    self.opener = None;
                }
            }
        }
        if let Some(pending) = &self.pending {
            let manual = pending.manual;
            let raw = match pending.reply.try_recv() {
                Err(mpsc::TryRecvError::Empty) => return,
                Err(_) => Err(io::Error::other("Check ended")),
                Ok(raw) => raw,
            };
            self.pending = None;
            if let Err(status) = self.finish(raw, manual) {
                if manual {
                    self.status = status;
                }
            }
        }
        if self.automatic() {
            let wait = self
                .prefs
                .next_check
                .max(self.prefs.retry_at)
                .max(self.prefs.check_after)
                .saturating_sub(self.now());
            if wait == 0 {
                self.start(ctx, false);
            } else {
                ctx.request_repaint_after(Duration::from_secs(wait.min(DAY)));
            }
        }
    }
}
