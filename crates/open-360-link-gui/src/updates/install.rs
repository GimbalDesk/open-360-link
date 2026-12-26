//! Shared consent, last-window guard and shutdown checks.
#[cfg(not(target_os = "macos"))]
use super::worker::{feedback, Backend};
#[cfg(target_os = "macos")]
use super::{mac, Backend};
use super::{newer, Channel, LocalPreference, Preferences, Status, Updates};
use crate::Insta360App;
#[cfg(unix)]
use std::os::unix::fs::MetadataExt;
use std::{
    fs::{File, OpenOptions},
    io,
    path::Path,
};

pub(super) struct Installer {
    pub backend: Backend,
    // All running copies hold a shared lock. Only the last clean exit can
    // start a worker. It must own the exclusive lock during replacement.
    pub(super) guard: File,
    pub(super) worker_started: bool,
    pub confirming: Option<String>,
    pub blocked: bool,
    pub pinned: bool,
    pub feedback: Option<(String, bool)>,
    restart: Option<String>,
    #[cfg(test)]
    pub(super) handed_off: Option<(String, bool)>,
    #[cfg(all(test, target_os = "macos"))]
    pub(super) brew_app: Option<std::path::PathBuf>,
}

impl Drop for Installer {
    fn drop(&mut self) {
        // An unrelated child may still hold a duplicate between fork and exec.
        // Only a successfully spawned update worker should keep the lock.
        if !self.worker_started {
            let _ = self.guard.unlock();
        }
    }
}

impl Installer {
    pub(super) fn acquire(backend: Backend, path: &Path) -> io::Result<Self> {
        std::fs::create_dir_all(path.parent().unwrap())?;
        let guard = OpenOptions::new()
            .create(true)
            .read(true)
            .write(true)
            .truncate(false)
            .open(path.with_extension("install-lock"))?;
        guard.try_lock_shared()?;
        let meta = guard.metadata()?;
        #[cfg(unix)]
        if meta.nlink() != 1 {
            return Err(io::Error::other("Invalid update lock"));
        }
        if !meta.is_file() || path.with_extension("install-lock").is_symlink() {
            return Err(io::Error::other("Invalid update lock"));
        }
        let prefs = Preferences::load_from(path);
        #[cfg(windows)]
        if prefs.attempted_for.as_ref() == Some(&backend.location()) {
            let _ = std::fs::remove_file(path.with_extension("worker.exe"));
        }
        let feedback = prefs
            .attempted
            .as_deref()
            .filter(|_| prefs.attempted_for.as_ref() == Some(&backend.location()))
            .and_then(|tag| {
                #[cfg(target_os = "macos")]
                return mac::feedback(&guard, tag);
                #[cfg(not(target_os = "macos"))]
                return feedback(&prefs, tag);
            });
        #[cfg(target_os = "macos")]
        let pinned = matches!(&backend, Backend::Brew(root) if mac::pinned(root));
        #[cfg(not(target_os = "macos"))]
        let pinned = false;
        Ok(Self {
            feedback,
            pinned,
            backend,
            guard,
            worker_started: false,
            confirming: None,
            blocked: false,
            restart: None,
            #[cfg(test)]
            handed_off: None,
            #[cfg(all(test, target_os = "macos"))]
            brew_app: None,
        })
    }

    fn exclusive(&self) -> io::Result<()> {
        // Windows locks are not upgradeable in place.
        #[cfg(windows)]
        self.guard.unlock()?;
        Ok(self.guard.try_lock()?)
    }

    pub(super) fn detect(channel: Channel, path: &Path) -> io::Result<Option<Self>> {
        let exe = std::env::current_exe()?.canonicalize()?;
        Self::detect_at(channel, path, &exe)
    }

    pub(super) fn detect_at(channel: Channel, path: &Path, exe: &Path) -> io::Result<Option<Self>> {
        #[cfg(any(windows, target_os = "linux"))]
        if !path.is_absolute() || exe.parent().is_some_and(|root| path.starts_with(root)) {
            return Ok(None);
        }
        Backend::detect(exe, channel)
            .map(|backend| Self::acquire(backend, path))
            .transpose()
    }
}

pub(super) const FEED_ERROR: &str =
    "Couldn’t load the signed update details. Try later or download the update directly.";
pub(super) const LIMITED: &str =
    "The update service is limiting requests. Try later or download the update directly.";
pub(super) const DOWNLOAD_ERROR: &str =
    "The update download failed. Try later or download the update directly.";

impl Updates {
    pub(super) fn take_install_notice(&mut self) -> Option<(String, bool)> {
        if self.prefs.attempt_reported {
            return None;
        }
        let feedback = self.installer.as_ref()?.feedback.clone()?;
        let tag = self.prefs.attempted.clone();
        let location = self.prefs.attempted_for.clone();
        // With automatic checks off we normally start idle. Keep a direct
        // download available for the approved version after a failed handoff.
        if feedback.1 && !self.automatic() && matches!(self.channel, Channel::Standalone(_)) {
            if let Some(tag) = tag.as_ref().filter(|tag| newer(tag) == Some(true)) {
                self.status = Status::Available(tag.clone());
            }
        }
        self.prefs.attempt_reported = true;
        self.persist(|p| {
            if p.attempted == tag && p.attempted_for == location {
                p.attempt_reported = true;
                if !feedback.1 {
                    p.attempted = None;
                    p.attempted_for = None;
                }
            }
        });
        Some(feedback)
    }

    pub(super) fn install_on_quit(&self) -> bool {
        self.automatic()
            && self.installer.as_ref().is_some_and(|i| {
                !i.pinned && self.prefs.install_on_quit.as_ref() == Some(&i.backend.location())
            })
    }

    pub(super) fn install_wait(&self, tag: &str) -> u64 {
        if self.prefs.attempted.as_deref() == Some(tag) {
            self.prefs.install_after.saturating_sub(self.now())
        } else {
            0
        }
    }

    pub(super) fn request_restart(&mut self, tag: String, ctx: &egui::Context) {
        if self.paused || self.pending.is_some() || self.install_wait(&tag) > 0 {
            return;
        }
        if let Some(installer) = &mut self.installer {
            if !installer.pinned && installer.confirming.as_ref() == Some(&tag) {
                if installer.exclusive().is_err() {
                    // A failed conversion can drop the shared lock on BSD.
                    let _ = installer.guard.try_lock_shared();
                    installer.blocked = true;
                    return;
                }
                installer.confirming = None;
                installer.restart = Some(tag);
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
    }

    fn handoff(&mut self) -> io::Result<()> {
        let Some(installer) = &mut self.installer else {
            return Ok(());
        };
        let Status::Available(tag) = &self.status else {
            return Ok(());
        };
        if self.paused || self.pending.is_some() || newer(tag) != Some(true) {
            return Ok(());
        }
        let tag = tag.clone();
        let restart = installer.restart.take().as_ref() == Some(&tag);
        let location = installer.backend.location();
        if !restart && !self.install_on_quit() {
            return Ok(());
        }
        let installer = self.installer.as_mut().unwrap();
        if !restart {
            installer.exclusive()?;
        }
        #[cfg(not(test))]
        {
            let exe = std::env::current_exe()?.canonicalize()?;
            if Backend::detect(&exe, self.channel).map(|b| b.location()) != Some(location.clone()) {
                return Err(io::Error::other("Installation changed before shutdown"));
            }
        }
        let mut allowed = false;
        let now = self.now();
        let standalone = matches!(self.channel, Channel::Standalone(_));
        if !self.persist(|p| {
            if p.attempted.as_ref() == Some(&tag) && p.install_after > now {
                return;
            }
            allowed = restart
                || (p.auto
                    && p.install_on_quit.as_ref() == Some(&location)
                    && p.cached.as_ref().is_some_and(|c| {
                        c.tag == tag && c.checked_at <= now && now - c.checked_at < super::DAY
                    })
                    && p.skip.as_ref() != Some(&tag)
                    && p.attempted.as_ref() != Some(&tag));
            if allowed {
                #[cfg(not(target_os = "macos"))]
                {
                    p.outcome = None;
                }
                p.install_after = if standalone {
                    now + super::CHECK_COOLDOWN
                } else {
                    0
                };
                p.attempted = Some(tag.clone());
                p.attempted_for = Some(location);
                p.attempt_reported = false;
            }
        }) || !allowed
        {
            return Ok(());
        }
        let installer = self.installer.as_mut().unwrap();
        #[cfg(test)]
        let fixture = self.fixture.is_some();
        #[cfg(not(test))]
        let fixture = false;
        installer.launch(tag, restart, &self.path, fixture)
    }
}

impl Insta360App {
    pub(crate) fn handoff_update(&mut self) {
        if self.state.recording_busy()
            || self.video_engine.is_recording()
            || self.video_engine.is_saving_recording()
            || self.video_engine.is_saving_screenshot()
        {
            return;
        }
        if let Some(updates) = &mut self.state.updates {
            if let Err(error) = updates.handoff() {
                tracing::warn!(%error,"Skipped update on quit");
            }
        }
    }
}
