// Drive real frames and local preference files, replacing only the clock and external I/O.
use super::*;
use crate::state::{CameraAppState, PreferenceTab, UiMode};
use egui::{FullOutput, Rect};

const MAC: Channel = Channel::Standalone("macos-arm64.dmg");
const AUTO: &str = "Check for updates automatically";
const CHECK: &str = "Check for updates";
const BREW: &str = "brew upgrade gimbaldesk/tap/open-360-link";

// Keep the response newer than the running app across real release bumps.
pub(super) fn future(minor: u16) -> String {
    let major = env!("CARGO_PKG_VERSION_MAJOR").parse::<u32>().unwrap() + 1;
    format!("v{major}.{minor}.0")
}

fn available(minor: u16) -> String {
    format!("Version {} available", &future(minor)[1..])
}

pub(super) struct Fixture {
    pub(super) now: u64,
    pub(super) requests: mpsc::Sender<Request>,
    pub(super) opened: Option<String>,
}

pub(crate) struct Request(
    pub(super) mpsc::Sender<Reply>,
    pub(super) Context,
    pub(super) Option<String>,
);
impl Request {
    fn finish(self, body: String) -> bool {
        self.raw(&format!(
            "HTTP/2 200 OK\r\nETag: \"test-tag\"\r\n\r\n{body}"
        ))
    }
    fn raw(self, raw: &str) -> bool {
        let sent = self.0.send(Ok(raw.as_bytes().to_vec())).is_ok();
        self.1.request_repaint();
        sent
    }
}
fn fixture(dir: &Path, channel: Channel) -> (Updates, mpsc::Receiver<Request>) {
    let (requests, rx) = mpsc::channel();
    let mut updates = Updates::new(dir.join(channel.file()), channel);
    updates.fixture = Some(Fixture {
        now: 1_000_000,
        requests,
        opened: None,
    });
    (updates, rx)
}
fn response(tag: &str) -> String {
    r#"{"tag_name":"TAG","draft":false,"prerelease":false,
       "html_url":"https://example.invalid/ignore",
       "assets":[{"name":"open-360-link-TAG-macos-arm64.dmg","state":"uploaded","size":4600000}]}"#
        .replace("TAG", tag)
}

pub(crate) fn enabled(app: &mut Insta360App, dir: &Path) -> mpsc::Receiver<Request> {
    let (mut updates, rx) = fixture(dir, MAC);
    assert!(updates.persist(|p| p.auto = true));
    app.state.updates = Some(updates);
    rx
}

#[cfg(target_os = "macos")]
pub(crate) fn enable_install(app: &mut Insta360App, dir: &Path) {
    let updates = app.state.updates.as_mut().unwrap();
    let backend = mac::Backend::Sparkle(dir.join("Example.app"));
    assert!(updates.persist(|p| p.install_on_quit = Some(backend.location())));
    updates.installer = Some(Installer::acquire(backend, &updates.path).unwrap());
}

#[cfg(target_os = "macos")]
pub(crate) fn assert_no_install_during_save(app: &mut Insta360App) {
    app.handoff_update();
    let updates = app.state.updates.as_ref().unwrap();
    assert!(updates.install_on_quit());
    assert!(matches!(updates.status, Status::Available(_)));
    assert!(Preferences::load_from(&updates.path).attempted.is_none());
}

pub(crate) fn deliver(rx: &mpsc::Receiver<Request>) {
    assert!(rx
        .try_recv()
        .expect("expected one check")
        .finish(response(&future(4))));
}

struct Window {
    app: Insta360App,
    ctx: Context,
    requests: mpsc::Receiver<Request>,
}

fn label(out: &FullOutput, text: &str) -> Option<Rect> {
    out.shapes.iter().find_map(|s| match &s.shape {
        egui::Shape::Text(t) if t.galley.text() == text => {
            let rect = t.visual_bounding_rect();
            assert!(
                s.clip_rect.expand(1.).contains_rect(rect),
                "clipped {text}: {rect:?} in {:?}",
                s.clip_rect
            );
            Some(rect)
        }
        _ => None,
    })
}

impl Window {
    fn new(dir: &Path, channel: Channel) -> Self {
        let ctx = Context::default();
        crate::theme::configure(&ctx);
        let (updates, requests) = fixture(dir, channel);
        let state = CameraAppState {
            updates: Some(updates),
            // Keep microphones and encoder discovery in General out of this test.
            preference_tab: PreferenceTab::GetLog,
            ..Default::default()
        };
        let app = Insta360App::disconnected(state);
        Self { app, ctx, requests }
    }

    fn frame(&mut self, events: Vec<egui::Event>) -> FullOutput {
        let mut frame = eframe::Frame::_new_kittest();
        let size = if self.app.state.ui_mode == UiMode::MainWindow {
            egui::vec2(760., 500.)
        } else {
            egui::vec2(580., 100.)
        };
        let mut out = self.ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, size)),
                events,
                ..Default::default()
            },
            |ui| {
                eframe::App::logic(&mut self.app, ui.ctx(), &mut frame);
                eframe::App::ui(&mut self.app, ui, &mut frame);
            },
        );
        out.textures_delta.clear();
        out
    }

    fn see(&mut self, text: &str) -> Rect {
        let out = self.frame(vec![]);
        label(&out, text).unwrap_or_else(|| {
            let labels: Vec<_> = out
                .shapes
                .iter()
                .filter_map(|s| match &s.shape {
                    egui::Shape::Text(t) => Some(t.galley.text()),
                    _ => None,
                })
                .collect();
            panic!("missing {text:?} in {labels:?}")
        })
    }

    fn absent(&mut self, text: &str) {
        assert!(
            label(&self.frame(vec![]), text).is_none(),
            "unexpected {text}"
        );
    }

    fn click(&mut self, text: &str) {
        self.frame(vec![]);
        let pos = self.see(text).center();
        for pressed in [true, false] {
            self.frame(vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    pressed,
                    button: egui::PointerButton::Primary,
                    modifiers: egui::Modifiers::NONE,
                },
            ]);
        }
        self.frame(vec![]);
    }

    fn about(&mut self) {
        self.click("App settings");
        self.see("Camera logs");
        self.click("About");
        self.see(&format!("Version {INSTALLED}"));
    }

    fn quiet(&mut self) {
        self.frame(vec![]);
        assert!(matches!(
            self.requests.try_recv(),
            Err(mpsc::TryRecvError::Empty)
        ));
    }

    fn advance(&mut self, seconds: u64) {
        self.app
            .state
            .updates
            .as_mut()
            .unwrap()
            .fixture
            .as_mut()
            .unwrap()
            .now += seconds;
        self.frame(vec![]);
    }
}

#[test]
fn disconnected_window_checks_once_and_opens_only_the_validated_tag() {
    let dir = tempfile::tempdir().unwrap();
    let mut window = Window::new(dir.path(), MAC);
    window.about();
    window.see("No camera connected");
    window.quiet();
    window.click(AUTO);
    window.see("Checking…");
    let request = window.requests.try_recv().unwrap();
    window.click("Done");
    window.quiet();
    window.absent("Update available");
    assert!(request.finish(response(&future(4))));
    let left = window.see("App settings");
    let right = window.see("Update available");
    assert!(left.right() < right.left());
    window.app.state.ui_mode = UiMode::Toolbar;
    window.absent("Update available");
    window.app.state.ui_mode = UiMode::MainWindow;
    window.app.state.preference_tab = PreferenceTab::GetLog;
    window.click("App settings");
    window.see("Camera logs");
    window.click("Done");
    window.click("Update available");
    window.see(&available(4));
    window.see("macOS · Apple silicon · DMG");
    assert!(window
        .app
        .state
        .updates
        .as_ref()
        .unwrap()
        .fixture
        .as_ref()
        .unwrap()
        .opened
        .is_none());
    window.click("Download directly");
    let tag = future(4);
    assert_eq!(
        window
            .app
            .state
            .updates
            .as_ref()
            .unwrap()
            .fixture
            .as_ref()
            .unwrap()
            .opened,
        Some(format!(
            "{RELEASES}/download/{tag}/open-360-link-{tag}-macos-arm64.dmg"
        ))
    );
    window.click("View release");
    assert_eq!(
        window
            .app
            .state
            .updates
            .as_ref()
            .unwrap()
            .fixture
            .as_ref()
            .unwrap()
            .opened
            .as_deref(),
        Some(
            format!(
                "https://github.com/GimbalDesk/open-360-link/releases/tag/{}",
                future(4)
            )
            .as_str()
        )
    );
    window.click("Skip this version");
    window.absent("Update available");
    drop(window);

    let mut window = Window::new(dir.path(), MAC);
    window.advance(DAY - 1);
    window.quiet();
    window.advance(1);
    deliver(&window.requests);
    window.absent("Update available");
    window.about();
    window.click(CHECK);
    window.quiet();
    window.see(&available(4));
    window.click("Skip this version");
    window.click("Done");
    window.advance(DAY);
    assert!(window
        .requests
        .try_recv()
        .unwrap()
        .finish(response(&future(10))));
    window.click("Update available");
    window.see(&available(10));
    window.quiet();
}

#[test]
fn disabling_checks_drops_a_late_result_and_persists_without_a_camera() {
    let dir = tempfile::tempdir().unwrap();
    let mut window = Window::new(dir.path(), MAC);
    window.about();
    window.click(AUTO);
    let late = window.requests.try_recv().unwrap();
    window.click(AUTO);
    assert!(!late.finish(response(&future(4))));
    window.absent(&available(4));
    window.absent("Update available");
    window.click(CHECK);
    window.quiet();
    window.advance(CHECK_COOLDOWN);
    window.click(CHECK);
    deliver(&window.requests);
    window.see(&available(4));
    window.click("Done");
    window.absent("Update available");
    drop(window);

    let mut window = Window::new(dir.path(), MAC);
    window.advance(DAY * 2);
    window.quiet();
}

#[test]
fn manual_check_rejects_bad_releases_and_can_retry_after_worker_failure() {
    let dir = tempfile::tempdir().unwrap();
    let mut window = Window::new(dir.path(), MAC);
    window.about();
    window.click(AUTO);
    drop(window.requests.try_recv().unwrap());
    window.absent("Could not check for updates");
    window.quiet();
    drop(window);
    let mut window = Window::new(dir.path(), MAC);
    window.advance(DAY - 1);
    window.quiet();
    window.about();
    window.click(AUTO);
    let good = response(&future(4));
    for raw in [
        None,
        Some("bad json".into()),
        Some(response("v1.4.0-beta.1")),
        Some(response("v1.04.0")),
        Some(response("v1.4.0/../../elsewhere")),
        Some(good.replace("draft\":false", "draft\":true")),
        Some(good.replace("prerelease\":false", "prerelease\":true")),
        Some(good.replace("arm64", "x86_64")),
        Some(good.replace("uploaded", "new")),
        Some(good.replace("4600000", "0")),
    ] {
        window.advance(CHECK_COOLDOWN);
        window.click(CHECK);
        let request = window.requests.try_recv().unwrap();
        if let Some(raw) = raw {
            assert!(request.finish(raw));
        } else {
            drop(request);
        }
        window.see("Could not check for updates");
        window.absent("View release");
    }
    for tag in ["v0.0.0", concat!("v", env!("CARGO_PKG_VERSION"))] {
        window.advance(CHECK_COOLDOWN);
        window.click(CHECK);
        assert!(window.requests.try_recv().unwrap().finish(response(tag)));
        window.see("You’re up to date");
        window.absent("View release");
    }
    window.advance(CHECK_COOLDOWN);
    window.click(CHECK);
    deliver(&window.requests);
    window.see("View release");
    window.absent("Could not check for updates");
    let mut reopened = Window::new(dir.path(), MAC);
    let elapsed = window.app.state.updates.as_ref().unwrap().now()
        - reopened.app.state.updates.as_ref().unwrap().now();
    reopened.advance(elapsed);
    reopened.about();
    reopened.click(CHECK);
    reopened.quiet();
    reopened.see(&available(4));
}

#[test]
fn packaging_hints_keep_channel_preferences_and_actions_separate() {
    let dir = tempfile::tempdir().unwrap();
    let mut window = Window::new(dir.path(), Channel::Brew);
    window.about();
    window.click(AUTO);
    deliver(&window.requests);
    window.see(&available(4));
    window.see("Installed with Homebrew.");
    window.see(BREW);
    window.absent("macOS · Apple silicon · DMG");
    drop(window);

    let mut window = Window::new(dir.path(), Channel::ManualOnly);
    window.advance(DAY);
    window.about();
    window.absent(AUTO);
    window.quiet();
    window.click(CHECK);
    deliver(&window.requests);
    window.see("Use your original installation method to update.");
    window.absent(BREW);
    window.absent("macOS · Apple silicon · DMG");
    window.absent("Update available");
    drop(window);

    for (suffix, message) in [
        ("macos-arm64.dmg", "macOS · Apple silicon · DMG"),
        ("macos-x86_64.dmg", "macOS · Intel · DMG"),
        ("windows-x86_64.zip", "Windows · x64 · ZIP"),
        ("linux-x86_64.tar.gz", "Linux · x64 · tar.gz"),
        ("linux-arm64.tar.gz", "Linux · ARM64 · tar.gz"),
    ] {
        let mut window = Window::new(dir.path(), Channel::Standalone(suffix));
        window.advance(DAY);
        window.about();
        window.quiet();
        window.click(CHECK);
        assert!(window
            .requests
            .try_recv()
            .unwrap()
            .finish(response(&future(4)).replace("macos-arm64.dmg", suffix)));
        window.see(message);
        window.see("View release");
        window.absent(BREW);
    }
}

#[test]
fn minimum_window_keeps_localized_footer_and_long_versions_apart() {
    let short = future(1);
    for (tag, badge) in [
        (short.as_str(), short.as_str()),
        ("v123456789.12345.6789", "↑"),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let mut window = Window::new(dir.path(), MAC);
        window.about();
        window.click(AUTO);
        window.click("Done");
        let before = window.see("App settings");
        assert!(window.requests.try_recv().unwrap().finish(response(tag)));
        let after = window.see("App settings");
        assert_eq!(before, after);
        for appearance in [
            crate::settings::Appearance::Dark,
            crate::settings::Appearance::Light,
        ] {
            window.app.state.appearance = appearance;
            for (locale, full) in [("en", "Update available"), ("ru", "Доступно обновление")]
            {
                crate::locale::set_language(locale);
                let left = window.see(crate::locale::tr("App settings"));
                let right = window.see(if locale == "en" { full } else { badge });
                assert!(
                    left.right() + 4. < right.left(),
                    "overlap {left:?} {right:?}"
                );
            }
        }
        crate::locale::set_language("en");
        window.click("Update available");
        window.see(&format!("Version {} available", &tag[1..]));
    }
}

#[test]
fn keyboard_focus_announces_the_version_and_enter_opens_about() {
    let dir = tempfile::tempdir().unwrap();
    let mut window = Window::new(dir.path(), MAC);
    let requests = enabled(&mut window.app, dir.path());
    window.frame(vec![]);
    deliver(&requests);
    window.see("Update available");
    let key = |k| {
        vec![egui::Event::Key {
            key: k,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }]
    };
    let expected = format!("Update available {}", future(4));
    for _ in 0..18 {
        let out = window.frame(key(egui::Key::Tab));
        if out.platform_output.events.iter().any(|e| matches!(e,
            egui::output::OutputEvent::FocusGained(info) if info.label.as_deref()==Some(expected.as_str())
        )) {
            window.frame(key(egui::Key::Enter));
            window.frame(vec![]);
            window.see(&available(4));
            return;
        }
    }
    panic!("update button was unreachable");
}

#[test]
fn two_windows_share_a_daily_check_and_handle_revalidation_and_rate_limits() {
    let dir = tempfile::tempdir().unwrap();
    let mut window = Window::new(dir.path(), MAC);
    window.about();
    window.click(AUTO);
    deliver(&window.requests);
    window.see(&available(4));
    window.click("Done");
    let mut other = Window::new(dir.path(), MAC);
    other.see("Update available");
    window.advance(DAY);
    other.advance(DAY);
    other.quiet();
    let request = window.requests.try_recv().unwrap();
    assert_eq!(request.2.as_deref(), Some("\"test-tag\""));
    assert!(request.raw("HTTP/2 304\r\n\r\n"));
    window.click("Update available");
    window.see(&available(4));
    // The successful conditional request must also cover manual clicks
    // and new processes sharing this preferences directory.
    window.click(CHECK);
    window.quiet();
    let mut reopened = Window::new(dir.path(), MAC);
    reopened.advance(DAY);
    reopened.about();
    reopened.click(CHECK);
    reopened.quiet();
    reopened.see(&available(4));
    window.advance(CHECK_COOLDOWN);
    other.about();
    for status in [403, 429] {
        window.click(CHECK);
        assert!(window
            .requests
            .try_recv()
            .unwrap()
            .raw(&format!("HTTP/2 {status}\r\nRetry-After: 120\r\n\r\n")));
        window.see("GitHub has limited requests. Please try again later.");
        other.advance(CHECK_COOLDOWN);
        other.click(CHECK);
        other.quiet();
        other.see("GitHub has limited requests. Please try again later.");
        other.advance(CHECK_COOLDOWN);
        window.advance(119);
        window.click(CHECK);
        window.quiet();
        window.advance(1);
    }
    window.click(CHECK);
    deliver(&window.requests);
    window.see("View release");
}

#[cfg(any(windows, target_os = "linux"))]
#[test]
fn portable_folder_offers_separate_install_consent_and_manual_restart() {
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path().canonicalize().unwrap();
    let suffix = Channel::platform().unwrap();
    let channel = Channel::Standalone(suffix);
    let root = base.join("Open 360 Link");
    super::portable_tests::write_package(&root, suffix);
    let exe = root.join(if cfg!(windows) {
        "open-360-link-gui.exe"
    } else {
        "open-360-link-gui"
    });
    let launch = || {
        let mut window = Window::new(&base, channel);
        let updates = window.app.state.updates.as_mut().unwrap();
        updates.installer = Installer::detect_at(channel, &updates.path, &exe).unwrap();
        window
    };
    let quit = |window: &mut Window| {
        eframe::App::on_exit(&mut window.app, None);
        window
            .app
            .state
            .updates
            .as_mut()
            .unwrap()
            .installer
            .as_mut()
            .unwrap()
            .handed_off
            .take()
    };
    let auto_install = "Automatically install updates on quit";
    let mut window = launch();
    window.about();
    window.click(AUTO);
    assert!(window
        .requests
        .try_recv()
        .unwrap()
        .finish(response(&future(4)).replace("macos-arm64.dmg", suffix)));
    window.see("Install and restart");
    assert_eq!(quit(&mut window), None);
    drop(window);
    let mut window = launch();
    window.about();
    window.click(auto_install);
    drop(window);
    let mut window = launch();
    window.about();
    window.click("Skip this version");
    assert_eq!(quit(&mut window), None);
    drop(window);
    let mut window = launch();
    window.about();
    window.click("Show this version");
    assert_eq!(quit(&mut window), Some((future(4), false)));
    drop(window);
    let mut window = launch();
    window.about();
    assert_eq!(quit(&mut window), None);
    drop(window);
    let mut window = launch();
    window.about();
    window.click("Install and restart");
    window.absent("Install now");
    window.advance(CHECK_COOLDOWN);
    window.click("Install and restart");
    window.click("Cancel");
    let other = launch();
    window.click("Install and restart");
    window.click("Install now");
    window.see("Close other copies of Open 360 Link, then try again.");
    drop(other);
    window.click("Install now");
    assert_eq!(quit(&mut window), Some((future(4), true)));
    drop(window);
    std::fs::remove_file(root.join("install-manifest.json")).unwrap();
    let mut plain = launch();
    plain.about();
    plain.see("View release");
    plain.absent("Install and restart");
    plain.absent(auto_install);
}

#[cfg(target_os = "macos")]
mod installs {
    use super::super::mac::Backend;
    use super::*;

    const AUTO_INSTALL: &str = "Automatically install updates on quit";

    fn app(dir: &Path, channel: Channel) -> Window {
        let mut window = Window::new(dir, channel);
        let updates = window.app.state.updates.as_mut().unwrap();
        let backend = match channel {
            Channel::Brew => Backend::Brew(dir.to_owned()),
            Channel::Standalone(_) => Backend::Sparkle(dir.join("Example.app")),
            Channel::ManualOnly => unreachable!(),
        };
        updates.installer = Some(Installer::acquire(backend, &updates.path).unwrap());
        window
    }

    // A concurrent fork can keep the same file description open until exec.
    fn inherited_guard(window: &Window) -> std::fs::File {
        let updates = window.app.state.updates.as_ref().unwrap();
        let installer = updates.installer.as_ref().unwrap();
        installer.guard.try_clone().unwrap()
    }

    fn quit(window: &mut Window) -> Option<(String, bool)> {
        eframe::App::on_exit(&mut window.app, None);
        window
            .app
            .state
            .updates
            .as_mut()
            .unwrap()
            .installer
            .as_mut()
            .unwrap()
            .handed_off
            .take()
    }

    #[test]
    fn install_confirmation_can_cancel_and_restart_only_for_the_chosen_release() {
        for (channel, action) in [
            (Channel::Brew, "Update via Homebrew"),
            (MAC, "Install and restart"),
        ] {
            let dir = tempfile::tempdir().unwrap();
            let mut window = app(dir.path(), channel);
            window.about();
            window.click(CHECK);
            deliver(&window.requests);
            window.click(action);
            window.click("Cancel");
            window.see(action);
            let other = app(dir.path(), channel);
            window.click(action);
            window.click("Install now");
            window.see("Close other copies of Open 360 Link, then try again.");
            let _inherited = inherited_guard(&other);
            drop(other);
            window.click("Install now");
            assert_eq!(quit(&mut window), Some((future(4), true)));
        }
        let dir = tempfile::tempdir().unwrap();
        let mut plain = Window::new(dir.path(), MAC);
        plain.about();
        plain.click(AUTO);
        deliver(&plain.requests);
        plain.see("View release");
        plain.absent("Install and restart");
        plain.absent(AUTO_INSTALL);
    }

    #[test]
    fn homebrew_quit_upgrades_only_the_owned_unpinned_formula_at_the_announced_version() {
        use std::{
            fs,
            os::unix::fs::{symlink, PermissionsExt},
            process::Command,
        };

        for case in [
            "available",
            "pin added",
            "tap behind",
            "tap ahead",
            "other tap",
            "pinned in brew",
            "untrusted",
            "corrupt",
        ] {
            let dir = tempfile::tempdir().unwrap();
            let root = dir.path().canonicalize().unwrap();
            let tag = future(4);
            let target = &tag[1..];
            let rack = root.join("Cellar/open-360-link");
            let old = rack.join(INSTALLED);
            let new = rack.join(target);
            let opt = root.join("opt/open-360-link");
            for subdir in ["bin", "opt", "var/homebrew/pinned"] {
                fs::create_dir_all(root.join(subdir)).unwrap();
            }
            for keg in [&old, &new] {
                let contents = keg.join("Open 360 Link.app/Contents");
                fs::create_dir_all(contents.join("MacOS")).unwrap();
                fs::create_dir_all(contents.join("Resources")).unwrap();
                fs::write(
                    contents.join("Resources/ffmpeg-path"),
                    "/example/bin/ffmpeg",
                )
                .unwrap();
                fs::write(
                    keg.join("INSTALL_RECEIPT.json"),
                    r#"{"source":{"tap":"gimbaldesk/tap","spec":"stable"}}"#,
                )
                .unwrap();
            }
            symlink(&old, &opt).unwrap();
            let old_app = old.join("Open 360 Link.app");
            let old_exe = old_app.join("Contents/MacOS/open-360-link-gui");
            let new_app = new.join("Open 360 Link.app");
            fs::copy(
                "/usr/bin/true",
                new_app.join("Contents/MacOS/open-360-link-gui"),
            )
            .unwrap();
            fs::write(
                new_app.join("Contents/Info.plist"),
                r#"<?xml version="1.0"?>
                <plist version="1.0"><dict>
                <key>CFBundleExecutable</key><string>open-360-link-gui</string>
                <key>CFBundleIdentifier</key><string>org.example.update-fixture</string>
                <key>CFBundlePackageType</key><string>APPL</string>
                </dict></plist>"#,
            )
            .unwrap();
            assert!(Command::new("/usr/bin/codesign")
                .args(["--force", "--sign", "-"])
                .arg(&new_app)
                .status()
                .unwrap()
                .success());
            let reported = match case {
                "tap behind" => INSTALLED,
                "tap ahead" => "999.0.0",
                _ => target,
            };
            fs::write(
                root.join("info.json"),
                serde_json::json!({"formulae":[{
                    "full_name":"gimbaldesk/tap/open-360-link","tap":"gimbaldesk/tap",
                    "linked_keg":INSTALLED,"pinned":case=="pinned in brew","outdated":true,
                    "versions":{"stable":reported}
                }]})
                .to_string(),
            )
            .unwrap();
            let brew = root.join("bin/brew");
            fs::write(&brew, format!(r#"#!/bin/sh
set -eu
cd "$(dirname "$0")/.."
echo "$*" >> calls
test "$HOMEBREW_NO_AUTO_UPDATE" = 1
case "$*" in
    'update --quiet') ;;
    'info --json=v2 --formula gimbaldesk/tap/open-360-link')
        if [ -f untrusted ]; then
            echo 'Error: Refusing to load formula gimbaldesk/tap/open-360-link from untrusted tap gimbaldesk/tap.' >&2
            exit 1
        fi
        cat info.json ;;
    'upgrade --formula gimbaldesk/tap/open-360-link')
        if [ -f corrupt ]; then
            echo 'Error: Formula open-360-link ({target}) reports different checksum: 000000' >&2
            exit 1
        fi
        ln -sfh "../Cellar/open-360-link/{target}" opt/open-360-link ;;
    *) exit 99 ;;
esac
"#)).unwrap();
            fs::set_permissions(&brew, fs::Permissions::from_mode(0o700)).unwrap();
            let channel = Channel::detect(&old_exe);
            assert!(channel == Channel::Brew);
            let mut window = app(&root, channel);
            window
                .app
                .state
                .updates
                .as_mut()
                .unwrap()
                .installer
                .as_mut()
                .unwrap()
                .brew_app = Some(old_app);
            window.about();
            window.click(AUTO);
            deliver(&window.requests);
            window.see("Update via Homebrew");
            window.click(AUTO_INSTALL);
            match case {
                "untrusted" => fs::write(root.join("untrusted"), "").unwrap(),
                "corrupt" => fs::write(root.join("corrupt"), "").unwrap(),
                "pin added" => {
                    symlink(&old, root.join("var/homebrew/pinned/open-360-link")).unwrap()
                }
                "other tap" => fs::write(
                    old.join("INSTALL_RECEIPT.json"),
                    r#"{"source":{"tap":"different/tap","spec":"stable"}}"#,
                )
                .unwrap(),
                _ => {}
            }
            assert_eq!(
                quit(&mut window),
                (case == "available").then_some((tag, false)),
                "{case}"
            );
            let calls = fs::read_to_string(root.join("calls")).unwrap_or_default();
            let expected = match case {
                "pin added" | "other tap" => "",
                "available" | "corrupt" => "update --quiet\ninfo --json=v2 --formula gimbaldesk/tap/open-360-link\nupgrade --formula gimbaldesk/tap/open-360-link\n",
                _ => "update --quiet\ninfo --json=v2 --formula gimbaldesk/tap/open-360-link\n",
            };
            assert_eq!(calls, expected, "{case}");
            assert_eq!(
                opt.canonicalize().unwrap(),
                if case == "available" { new } else { old }
            );
            drop(window);
            if matches!(
                case,
                "tap ahead" | "tap behind" | "untrusted" | "pin added" | "corrupt"
            ) {
                let mut reopened = app(&root, Channel::Brew);
                reopened.about();
                match case {
                    "corrupt" => {
                        reopened.see("Homebrew rejected the download because its checksum didn’t match. Try again later.");
                    }
                    "untrusted" => {
                        reopened.see(
                            "Homebrew doesn’t trust this formula. Review its source in Terminal.",
                        );
                    }
                    "pin added" => {
                        reopened
                            .see("Homebrew has pinned this version. Manage the pin in Homebrew.");
                        reopened.absent("Update via Homebrew");
                        reopened.absent(AUTO_INSTALL);
                    }
                    _ => {
                        reopened.see(
                            "Homebrew offers a different version. Check again before installing.",
                        );
                    }
                }
                assert_eq!(quit(&mut reopened), None);
            }
        }
    }

    #[test]
    fn limited_install_reopens_with_a_direct_download_and_a_persistent_cooldown() {
        let dir = tempfile::tempdir().unwrap();
        let mut window = app(dir.path(), MAC);
        window.about();
        window.click(CHECK);
        deliver(&window.requests);
        window.click("Install and restart");
        window.click("Install now");
        assert_eq!(quit(&mut window), Some((future(4), true)));
        drop(window);
        std::fs::write(
            dir.path().join(MAC.file()).with_extension("install-lock"),
            b"limited",
        )
        .unwrap();

        let mut reopened = app(dir.path(), MAC);
        reopened.about();
        reopened.see(install::LIMITED);
        reopened.click("Install and restart");
        reopened.absent("Install now");
        reopened.click("Download directly");
        reopened.quiet();
        reopened.advance(CHECK_COOLDOWN);
        reopened.click("Install and restart");
        reopened.see("Install now");
    }

    #[test]
    fn verified_update_confirms_the_running_version_once_and_only_in_the_right_copy() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(MAC.file());
        let tag = format!("v{INSTALLED}");
        let notice = format!("Open 360 Link updated to {INSTALLED}.");
        std::fs::write(path.with_extension("install-lock"), b"installed").unwrap();
        let prefs = Preferences {
            attempted: Some(tag),
            attempted_for: Some(dir.path().join("Other.app")),
            ..Default::default()
        };
        prefs.save_to(&path).unwrap();
        let mut other = app(dir.path(), MAC);
        other.about();
        other.absent(&notice);
        drop(other);
        Preferences {
            attempted_for: Some(dir.path().join("Example.app")),
            ..prefs
        }
        .save_to(&path)
        .unwrap();
        let mut updated = app(dir.path(), MAC);
        updated.frame(vec![]);
        updated.see(&notice);
        updated.about();
        updated.see(&notice);
        drop(updated);
        let mut next = app(dir.path(), MAC);
        next.about();
        next.absent(&notice);
    }

    #[test]
    fn clean_quit_requires_separate_consent_and_never_loops_or_installs_a_skipped_release() {
        for case in [
            "checks only",
            "off",
            "skipped",
            "pending",
            "consented",
            "another window",
            "disabled elsewhere",
            "preparing recording",
            "recording",
            "stale after network failure",
        ] {
            let dir = tempfile::tempdir().unwrap();
            let mut window = app(dir.path(), MAC);
            window.about();
            window.click(AUTO);
            deliver(&window.requests);
            window.see("Install and restart");
            if case != "checks only" {
                window.click(AUTO_INSTALL);
            }
            let mut other = None;
            match case {
                "off" => window.click(AUTO),
                "skipped" => window.click("Skip this version"),
                "pending" => {
                    window.advance(CHECK_COOLDOWN);
                    window.click(CHECK);
                }
                "stale after network failure" => {
                    window.advance(DAY);
                    window
                        .requests
                        .try_recv()
                        .unwrap()
                        .raw("HTTP/2 500 Error\r\n\r\n");
                    window.see("Install and restart");
                }
                "preparing recording" => window.app.state.preparing_recording = true,
                "recording" => window.app.state.is_recording = true,
                "another window" => other = Some(app(dir.path(), MAC)),
                "disabled elsewhere" => {
                    let mut another = app(dir.path(), MAC);
                    another.about();
                    another.click(AUTO_INSTALL);
                }
                _ => {}
            }
            if case == "consented" {
                assert_eq!(quit(&mut window), Some((future(4), false)));
                let _inherited = inherited_guard(&window);
                drop(window);
                let mut reopened = app(dir.path(), MAC);
                reopened.about();
                reopened.see("Installation was interrupted. Check for updates to retry.");
                assert_eq!(quit(&mut reopened), None);
            } else {
                assert_eq!(quit(&mut window), None, "{case}");
            }
            drop(other);
        }
    }
}
