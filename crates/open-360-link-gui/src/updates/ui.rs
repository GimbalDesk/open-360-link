use super::{net, Channel, Status, Updates, RELEASES};
use crate::theme::InsTheme;
use egui::{vec2, Align, Button, Context, Frame, Layout, Rect, RichText, Ui};
use std::sync::mpsc;

const BREW: &str = "brew upgrade gimbaldesk/tap/open-360-link";
const CHECK: &str = "Check for updates";
const AUTO: &str = "Check for updates automatically";

impl Channel {
    fn guidance(self) -> &'static str {
        match self {
            Self::Brew => "Installed with Homebrew.",
            Self::ManualOnly => "Use your original installation method to update.",
            Self::Standalone(s) => match s {
                "macos-arm64.dmg" => "macOS · Apple silicon · DMG",
                "macos-x86_64.dmg" => "macOS · Intel · DMG",
                "windows-x86_64.zip" => "Windows · x64 · ZIP",
                "linux-arm64.tar.gz" => "Linux · ARM64 · tar.gz",
                _ => "Linux · x64 · tar.gz",
            },
        }
    }
}

impl Updates {
    pub(crate) fn footer(
        &self,
        ui: &mut Ui,
        theme: &InsTheme,
        rect: &mut Rect,
        id: egui::Id,
    ) -> bool {
        let Status::Available(tag) = &self.status else {
            return false;
        };
        if !self.automatic() || self.paused || self.prefs.skip.as_ref() == Some(tag) {
            return false;
        }
        let title = if crate::locale::is_russian() {
            "Доступно обновление"
        } else {
            "Update available"
        };
        let measure = |s: &str, size| {
            ui.painter()
                .layout_no_wrap(s.into(), egui::FontId::proportional(size), theme.text02)
                .size()
                .x
        };
        let free = rect.width() - 32. - measure(crate::locale::tr("App settings"), 13.) - 4.;
        let (text, space) = [title, tag.as_str()]
            .into_iter()
            .map(|s| (s, measure(s, 12.) + 14.))
            .find(|(_, w)| *w <= free)
            .unwrap_or(("↑", 32.));
        let mut badge = *rect;
        badge.set_left(rect.right() - space);
        rect.set_right(badge.left() - 4.);
        let response = ui.interact(badge, id, egui::Sense::click());
        response.widget_info(|| {
            egui::WidgetInfo::labeled(
                egui::Role::Button,
                ui.is_enabled(),
                format!("{title} {tag}"),
            )
        });
        let pill = badge.shrink2(vec2(0., 4.));
        ui.painter().rect_filled(pill, 7., theme.brand_light);
        if response.hovered() || response.has_focus() {
            ui.painter().rect_stroke(
                pill,
                7.,
                ui.visuals().selection.stroke,
                egui::StrokeKind::Inside,
            );
        }
        ui.painter().text(
            badge.center(),
            egui::Align2::CENTER_CENTER,
            text,
            egui::FontId::proportional(12.),
            theme.brand_text,
        );
        response.on_hover_text(format!("{title} {tag}")).clicked()
    }

    fn open(&mut self, ctx: &Context, url: String) {
        #[cfg(test)]
        if let Some(f) = &mut self.fixture {
            f.opened = Some(url);
            return;
        }
        let (tx, rx) = mpsc::channel();
        self.opener = Some(rx);
        let ctx = ctx.clone();
        self.open_failed = std::thread::Builder::new()
            .name("release-page".into())
            .spawn(move || {
                let _ = tx.send(net::open(&url));
                ctx.request_repaint();
            })
            .is_err();
    }

    fn install_confirmation(&mut self, ui: &mut Ui, tag: &str) -> bool {
        let Some(installer) = &mut self.installer else {
            return false;
        };
        if installer.confirming.as_deref() != Some(tag) {
            return false;
        }
        let message = if self.channel == Channel::Brew {
            "Quit and update with Homebrew? This refreshes Homebrew and may upgrade dependencies. The app will reopen afterward."
        } else if cfg!(any(windows, target_os = "linux")) {
            "Quit and update the app, CLI and server? The previous folder will be kept as a backup. The app will reopen afterward."
        } else {
            "Quit and install this signed update? Open 360 Link will reopen afterward."
        };
        ui.label(message);
        if installer.blocked {
            ui.label("Close other copies of Open 360 Link, then try again.");
        }
        ui.horizontal(|ui| {
            if ui.button("Install now").clicked() {
                self.request_restart(tag.into(), ui.ctx());
            }
            if ui.button("Cancel").clicked() {
                self.installer.as_mut().unwrap().confirming = None;
            }
        });
        true
    }

    fn release_actions(&mut self, ui: &mut Ui, theme: &InsTheme, tag: Option<&str>) {
        if tag.is_some_and(|t| self.install_confirmation(ui, t)) {
            return;
        }
        let url = tag.map_or_else(
            || RELEASES.to_owned(),
            |tag| format!("{RELEASES}/tag/{tag}"),
        );
        let wait = tag.map_or(0, |tag| self.install_wait(tag));
        if wait > 0 {
            ui.small(format!("Installation can be retried in {wait} s."));
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_secs(1));
        }
        ui.horizontal_wrapped(|ui| {
            if let (Some(installer), Some(tag)) =
                (self.installer.as_mut().filter(|i| !i.pinned), tag)
            {
                let action = if self.channel == Channel::Brew {
                    "Update via Homebrew"
                } else {
                    "Install and restart"
                };
                if ui
                    .add_enabled(
                        wait == 0,
                        Button::new(RichText::new(action).color(theme.bg02))
                            .fill(theme.brand_text)
                            .min_size(vec2(130., 30.)),
                    )
                    .clicked()
                {
                    installer.confirming = Some(tag.to_owned());
                    installer.blocked = false;
                    ui.ctx().request_repaint();
                }
            }
            let text = if tag.is_some() {
                "View release"
            } else {
                "All releases"
            };
            let view = Button::new(text).min_size(vec2(108., 30.));
            if ui.add_enabled(self.opener.is_none(), view).clicked() {
                self.open(ui.ctx(), url.clone());
            }
            if let (Some(tag), Channel::Standalone(suffix)) = (tag, self.channel) {
                if ui
                    .add_enabled(self.opener.is_none(), Button::new("Download directly"))
                    .clicked()
                {
                    self.open(
                        ui.ctx(),
                        format!("{RELEASES}/download/{tag}/open-360-link-{tag}-{suffix}"),
                    );
                }
            }
            if let Some(tag) = tag.filter(|_| self.automatic()) {
                if ui.button("Skip this version").clicked()
                    && self.persist(|p| p.skip = Some(tag.into()))
                {
                    self.status = Status::Skipped(tag.into());
                    ui.ctx().request_repaint();
                }
            }
        });
        if self.open_failed {
            ui.label("Couldn’t open your browser.");
            ui.horizontal_wrapped(|ui| {
                if ui.button("Copy link").clicked() {
                    ui.ctx().copy_text(url.clone());
                }
                ui.small(url);
            });
        }
    }

    pub(crate) fn about(&mut self, ui: &mut Ui, theme: &InsTheme, installed: impl FnOnce(&mut Ui)) {
        let checking = self.pending.is_some() && !self.paused;
        let check = |ui: &mut Ui| {
            let label = if checking { "Checking…" } else { CHECK };
            ui.add_enabled(
                !self.paused && !checking,
                Button::new(label).min_size(vec2(146., 32.)),
            )
            .clicked()
        };
        let clicked = if ui.available_width() > 320. {
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.set_width(158.);
                    installed(ui);
                });
                ui.with_layout(Layout::right_to_left(Align::Center), check)
                    .inner
            })
            .inner
        } else {
            installed(ui);
            check(ui)
        };
        if clicked {
            self.start(ui.ctx(), true);
        }
        if let Some((message, error)) = self
            .installer
            .as_ref()
            .filter(|i| !i.pinned)
            .and_then(|i| i.feedback.as_ref())
        {
            ui.add_space(6.);
            ui.colored_label(
                if *error {
                    theme.error
                } else {
                    theme.brand_text
                },
                message,
            );
        }
        ui.add_space(6.);
        let available = !self.paused && !checking && matches!(self.status, Status::Available(_));
        Frame::NONE.fill(if available {theme.brand_light} else {theme.bg03})
            .inner_margin(14.).corner_radius(10.).show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                let title = |ui: &mut Ui, text: &str| {
                    ui.label(RichText::new(text).size(16.).strong().color(if available {theme.brand_text} else {theme.text01}));
                };
                let help = |ui: &mut Ui, text: &str| {ui.label(RichText::new(text).size(13.).color(theme.text02));};
                if self.paused {
                    help(ui, "Checks resume when camera setup and recording have finished.");
                } else if checking {
                    ui.horizontal(|ui| {ui.spinner(); help(ui,"Looking for the latest stable release…");});
                } else {
                    match &self.status {
                        Status::Available(tag) => {
                            let tag = tag.clone();
                            title(ui, &format!("Version {} available", &tag[1..]));
                            help(ui,self.channel.guidance());
                            if self.channel == Channel::Brew && !self.brew_pinned() {ui.code(BREW);}
                            ui.add_space(3.);
                            self.release_actions(ui, theme, Some(&tag));
                        }
                        Status::Skipped(tag) => {
                            title(ui,&format!("Version {} skipped", &tag[1..]));
                            if ui.button("Show this version").clicked() && self.persist(|p| p.skip = None) {
                                self.display_cached(false);
                            }
                        }
                        Status::Current => {
                            title(ui,"You’re up to date");
                            help(ui,"This app is current with the latest published update.");
                        }
                        Status::Idle => help(ui,"Check for a newer version of Open 360 Link. You choose when to download and install it."),
                        Status::Recent => help(ui,"A check ran recently. Try again in a minute."),
                        Status::Failed | Status::Limited | Status::Missing => {
                            title(ui,"Could not check for updates");
                            help(ui,match self.status {
                                Status::Missing => "A matching download is not available yet. Try again later.",
                                Status::Limited => "GitHub has limited requests. Please try again later.",
                                _ => "Check your connection or browse the releases on GitHub.",
                            });
                            self.release_actions(ui,theme,None);
                        }
                    }
                }
            });
        if self.channel != Channel::ManualOnly {
            ui.add_space(6.);
            let mut on = self.automatic();
            if ui.checkbox(&mut on, AUTO).changed() {
                self.set_automatic(ui.ctx(), on);
            }
            ui.label(RichText::new("Automatic checks run once a day. Manual checks and installs are separate. GitHub sees your IP address. No camera data is sent.").size(12.).color(theme.text03));
        }
        if self.brew_pinned() {
            ui.label("Homebrew has pinned this version. Manage the pin in Homebrew.");
        }
        if let Some(installer) = self.installer.as_ref().filter(|i| !i.pinned) {
            let mut on = self.install_on_quit();
            let location = installer.backend.location();
            if ui
                .add_enabled(
                    self.automatic(),
                    egui::Checkbox::new(&mut on, "Automatically install updates on quit"),
                )
                .changed()
            {
                self.persist(|p| p.install_on_quit = on.then_some(location));
            }
            let note = if self.channel == Channel::Brew {
                "Homebrew refreshes its package list and may upgrade dependencies. Pinned versions stay unchanged."
            } else if cfg!(any(windows, target_os = "linux")) {
                "Updates the app, CLI and server. Keeps a backup and leaves the app closed."
            } else {
                "Only signed updates are installed. The app stays closed."
            };
            ui.label(RichText::new(note).size(12.).color(theme.text03));
        }
        if self.saving_error {
            ui.colored_label(
                theme.error,
                "Couldn’t save update settings. Please try again.",
            );
        }
    }

    fn brew_pinned(&self) -> bool {
        self.installer.as_ref().is_some_and(|i| i.pinned)
    }
}
