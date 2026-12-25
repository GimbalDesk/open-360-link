//! Desktop release checks. Only supported Mac installations can opt into a handoff on quit.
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
const INSTALLED: &str = env!("CARGO_PKG_VERSION");
const RELEASES: &str = "https://github.com/GimbalDesk/open-360-link/releases";

#[derive(Clone, Copy, PartialEq)]
enum Channel {
    Standalone(&'static str),
    Brew,
    ManualOnly,
}

impl Channel {
    fn detect(exe: &Path) -> Self {
        let Some(dir) = exe.parent() else {
            return Self::ManualOnly;
        };
        let suffix = match (std::env::consts::OS, std::env::consts::ARCH) {
            ("macos", "aarch64") => "macos-arm64.dmg",
            ("macos", "x86_64") => "macos-x86_64.dmg",
            ("windows", "x86_64") => "windows-x86_64.zip",
            ("linux", "aarch64") => "linux-arm64.tar.gz",
            ("linux", "x86_64") => "linux-x86_64.tar.gz",
            _ => return Self::ManualOnly,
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
    #[cfg(target_os = "macos")]
    install_on_quit: Option<PathBuf>,
    #[cfg(target_os = "macos")]
    attempted: Option<String>,
    #[cfg(target_os = "macos")]
    attempted_for: Option<PathBuf>,
    #[cfg(target_os = "macos")]
    attempt_reported: bool,
    next_check: u64,
    retry_at: u64,
    skip: Option<String>,
    cached: Option<Cached>,
}

#[derive(Deserialize, Serialize, Clone)]
struct Cached {
    tag: String,
    etag: Option<String>,
    #[cfg(target_os = "macos")]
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
    #[cfg(target_os = "macos")]
    installer: Option<mac::Installer>,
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
                #[cfg(target_os = "macos")]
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
        let updates = Self::new(path, channel);
        #[cfg(target_os = "macos")]
        let updates = {
            let mut updates = updates;
            match mac::Installer::detect(channel, &updates.path) {
                Ok(installer) => updates.installer = installer,
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                    return Err(io::Error::other(
                        "An update is in progress. Try again shortly.",
                    ));
                }
                Err(error) => tracing::warn!(%error, "Cannot enable installation"),
            }
            updates
        };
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
            #[cfg(target_os = "macos")]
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
                #[cfg(target_os = "macos")]
                {
                    p.install_on_quit = None;
                }
            }
        }) {
            if !on {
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
        if self.prefs.retry_at > now {
            self.status = Status::Limited;
            return;
        }
        if !manual {
            let mut reserved = false;
            if !self.persist(|p| {
                if p.auto && p.next_check.max(p.retry_at) <= now {
                    p.next_check = now + DAY;
                    reserved = true;
                }
            }) {
                self.prefs.next_check = now + 60;
                ctx.request_repaint_after(Duration::from_secs(60));
                return;
            }
            if !reserved {
                if !self.automatic() {
                    self.status = Status::Idle;
                }
                ctx.request_repaint();
                return;
            }
        }
        let (send, reply) = mpsc::channel();
        #[cfg(target_os = "macos")]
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
                #[cfg(target_os = "macos")]
                checked_at: now,
            },
            304 => {
                let cached = self
                    .prefs
                    .cached
                    .clone()
                    .filter(|c| c.etag.is_some() && newer(&c.tag).is_some())
                    .ok_or(Status::Failed)?;
                #[cfg(target_os = "macos")]
                let cached = Cached {
                    checked_at: now,
                    ..cached
                };
                cached
            }
            403 | 429 => {
                let until = response.retry_at.clamp(now + 60, now + DAY);
                self.persist(|p| p.retry_at = until);
                self.prefs.retry_at = until;
                return Err(Status::Limited);
            }
            _ => return Err(Status::Failed),
        };
        if self.automatic() {
            if !self.persist(|p| {
                if p.auto {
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
                .saturating_sub(self.now());
            if wait == 0 {
                self.start(ctx, false);
            } else {
                ctx.request_repaint_after(Duration::from_secs(wait.min(DAY)));
            }
        }
    }
}
