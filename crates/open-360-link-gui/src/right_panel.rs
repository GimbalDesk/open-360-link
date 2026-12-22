use std::time::Duration;

use crate::locale::{tr, tr_format};
use egui::{
    Align, Align2, Color32, CornerRadius, FontId, Layout, Pos2, Rect, RichText, ScrollArea, Sense,
    Stroke, StrokeKind, TextEdit, Ui, Vec2,
};
use open_360_link_protocol::{
    AudioCaptureMode, CameraModel, ExposureCurve, FilterMode, Gesture, HostPtzInfo,
    Insta360CameraController, PowerLineFrequency, TrackSpeed, UvcControlTransport,
};

use crate::formats::CaptureFormat;
use crate::framing;
use crate::presets::{PresetAction, PresetAvailability, PtzPresets};
use crate::state::{
    CameraAppState, RightSidebarTab, ISO_LIST, SHUTTER_DENOM_LIST,
};
use crate::theme::{ins_section_header, InsTheme};
use crate::video_engine::VideoPreviewEngine;
use crate::workspace_controls::sidebar_heading;

fn section(ui: &mut Ui, theme: &InsTheme, body: impl FnOnce(&mut Ui)) {
    egui::Frame::NONE
        .inner_margin(egui::Margin::symmetric(
            2,
            ui.spacing().item_spacing.y.min(4.0).round() as i8,
        ))
        .show(ui, body);
    let (line, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
    ui.painter().hline(
        line.x_range(),
        line.center().y,
        Stroke::new(1.0_f32, theme.border01),
    );
}

fn reset_heading(ui: &mut Ui, title: &str, action: &str, hint: &str, theme: &InsTheme) -> bool {
    let title = RichText::new(title).size(15.0).strong().color(theme.text01);
    sidebar_heading(ui, title, |ui| {
        ui.add(egui::Button::new(action).min_size(Vec2::new(54.0, 30.0)))
            .on_hover_text(hint)
            .clicked()
    })
}

fn setting_toggle(
    ui: &mut Ui,
    label: &str,
    hint: Option<&str>,
    value: &mut bool,
    enabled: bool,
    theme: &InsTheme,
) -> bool {
    ui.add_enabled_ui(enabled, |ui| {
        let (rect, mut resp) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), 30.0), Sense::click());
        if resp.clicked() {
            *value = !*value;
            resp.mark_changed();
        }
        resp.widget_info(|| {
            egui::WidgetInfo::selected(egui::Role::CheckBox, resp.enabled(), *value, label)
        });
        let color = if enabled { theme.text01 } else { theme.text03 };
        ui.painter().text(
            rect.left_center(),
            Align2::LEFT_CENTER,
            label,
            FontId::proportional(13.0),
            color,
        );
        let track = Rect::from_center_size(
            rect.right_center() - Vec2::new(17.0, 0.0),
            Vec2::new(34.0, 18.0),
        );
        ui.painter().rect_filled(
            track,
            9.0,
            if *value { theme.brand_text } else { theme.bg05 },
        );
        let edge = if resp.has_focus() || resp.hovered() {
            theme.text02
        } else {
            theme.text03
        };
        ui.painter()
            .rect_stroke(track, 9.0, Stroke::new(1.0_f32, edge), StrokeKind::Middle);
        let knob = Pos2::new(
            if *value {
                track.right() - 9.0
            } else {
                track.left() + 9.0
            },
            track.center().y,
        );
        ui.painter().circle_filled(knob, 6.5, Color32::WHITE);
        if resp.has_focus() {
            ui.painter().rect_stroke(
                rect.expand(2.0),
                4.0,
                Stroke::new(1.0_f32, theme.brand_text),
                StrokeKind::Middle,
            );
        }
        let changed = resp.changed();
        if let Some(hint) = hint {
            resp.on_hover_text(hint);
        }
        changed
    })
    .inner
}

fn setting_slider<N: egui::emath::Numeric>(
    ui: &mut Ui,
    label: &str,
    value: &mut N,
    range: std::ops::RangeInclusive<N>,
    step: f64,
    display: impl Fn(N) -> String,
    enabled: bool,
    theme: &InsTheme,
) -> bool {
    ui.add_enabled_ui(enabled, |ui| {
        let title = ui
            .horizontal(|ui| {
                let title = ui.label(RichText::new(label).size(13.0).color(theme.text01));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(
                        RichText::new(display(*value))
                            .size(12.0)
                            .color(theme.text02),
                    );
                });
                title
            })
            .inner;
        ui.spacing_mut().slider_width = ui.available_width();
        ui.add(
            egui::Slider::new(value, range)
                .step_by(step)
                .show_value(false),
        )
        .labelled_by(title.id)
        .changed()
    })
    .inner
}

/// Evaluates a smooth Hermite spline through monotonic control points normalized to [0..1].
fn evaluate_spline(points: &[(f32, f32)], t: f32) -> f32 {
    if points.is_empty() {
        return t;
    }
    if points.len() == 1 {
        return points[0].1;
    }
    if t <= points[0].0 {
        return points[0].1;
    }
    if t >= points[points.len() - 1].0 {
        return points[points.len() - 1].1;
    }
    for i in 0..points.len() - 1 {
        let p0 = points[i];
        let p1 = points[i + 1];
        if t >= p0.0 && t <= p1.0 {
            let span = p1.0 - p0.0;
            if span.abs() < 1e-5 {
                return p0.1;
            }
            let alpha = (t - p0.0) / span;
            let s = alpha * alpha * (3.0_f32 - 2.0_f32 * alpha);
            return p0.1 + s * (p1.1 - p0.1);
        }
    }
    t
}

/// Constructs a 128-point hardware ExposureCurve payload from spline points.
fn build_exposure_curve(points: &[(f32, f32)], mode: u8, iso: u16) -> ExposureCurve {
    let mut curve_points = Vec::with_capacity(128);
    for i in 0..128 {
        let t = i as f32 / 127.0_f32;
        let val = evaluate_spline(points, t).clamp(0.0_f32, 1.0_f32);
        curve_points.push((val * 255.0_f32) as u16);
    }
    ExposureCurve {
        mode,
        iso,
        points: curve_points,
    }
}

fn segment_widths(ui: &Ui, labels: [&str; 3]) -> [f32; 3] {
    let padding = ui.spacing().button_padding.x * 2.0;
    let widths = labels.map(|label| {
        ui.fonts_mut(|fonts| {
            fonts
                .layout_no_wrap(label.to_owned(), FontId::proportional(13.0), Color32::WHITE)
                .size()
                .x
                .ceil()
        }) + padding
    });
    let spare = (ui.available_width()
        - widths.iter().sum::<f32>()
        - ui.spacing().item_spacing.x * (labels.len() - 1) as f32)
        .max(0.0);
    let extra = (spare / labels.len() as f32).floor();
    widths.map(|width| width + extra)
}

/// Framing, image and device controls for the selected camera.
pub fn render_right_settings_panel<T: UvcControlTransport>(
    ui: &mut Ui,
    state: &mut CameraAppState,
    ctrl: &mut Insta360CameraController<T>,
    video: &VideoPreviewEngine,
    preset_preview_available: bool,
    theme: &InsTheme,
) {
    if matches!(
        state.ptz_presets.availability,
        PresetAvailability::Disconnected
    ) {
        section(ui, theme, |ui| {
            ins_section_header(ui, tr("Camera controls"), theme);
            ui.label(tr(
                "Connect a camera to adjust framing, image and device settings.",
            ));
        });
        return;
    }

    egui::Frame::NONE
        .fill(theme.bg03)
        .corner_radius(8.0)
        .inner_margin(3.0)
        .show(ui, |ui| {
            let tabs = [
                (RightSidebarTab::View, tr("Framing")),
                (RightSidebarTab::Effects, tr("Image")),
                (RightSidebarTab::More, tr("Device")),
            ];
            ui.spacing_mut().item_spacing.x = 2.0;
            let widths = segment_widths(ui, tabs.map(|(_, label)| label));
            ui.horizontal(|ui| {
                for ((tab, label), width) in tabs.into_iter().zip(widths) {
                    let current = state.right_tab == tab;
                    let label = RichText::new(label).size(13.0).color(if current {
                        theme.text01
                    } else {
                        theme.text02
                    });
                    let button = egui::Button::new(if current { label.strong() } else { label })
                        .fill(if current {
                            theme.bg04
                        } else {
                            Color32::TRANSPARENT
                        })
                        .stroke(if current {
                            Stroke::new(1.0_f32, theme.border02)
                        } else {
                            Stroke::NONE
                        })
                        .truncate()
                        .corner_radius(6.0);
                    let width = width.min(ui.available_width());
                    let response = ui.add_sized([width, 32.0], button.selected(current));
                    if response.has_focus() {
                        ui.painter().rect_stroke(
                            response.rect,
                            6.0,
                            Stroke::new(1.5_f32, theme.brand_text),
                            StrokeKind::Middle,
                        );
                    }
                    if response.clicked() {
                        state.right_tab = tab;
                    }
                }
            });
        });

    ui.add_space(6.0);
    let compact = ui.available_height() < 470.0;
    ui.spacing_mut().scroll = egui::style::ScrollStyle {
        // Keep the content width stable when a camera needs a scrollbar.
        content_margin: egui::Margin {
            right: 8,
            ..egui::Margin::ZERO
        },
        bar_width: 4.0,
        floating_width: 4.0,
        dormant_handle_opacity: 0.6,
        ..egui::style::ScrollStyle::floating()
    };
    ScrollArea::vertical()
        .id_salt(("camera_controls", state.right_tab as u8))
        .auto_shrink([false, false])
        .show(ui, |ui| {
            if compact {
                ui.spacing_mut().item_spacing.y = if state.right_tab == RightSidebarTab::View {
                    2.0
                } else {
                    3.0
                };
            }
            match state.right_tab {
                RightSidebarTab::View => render_view_tab(
                    ui,
                    state,
                    ctrl,
                    video,
                    preset_preview_available,
                    compact,
                    theme,
                ),
                RightSidebarTab::Effects => {
                    render_effects_tab(ui, state, ctrl, theme)
                }
                RightSidebarTab::More => render_more_tab(ui, state, ctrl, theme),
            }
        });
}

// ============================================================================
// Tab 1: `RightSidebarTab::View` (`PTZControl.qml`)
// ============================================================================
fn render_view_tab<T: UvcControlTransport>(
    ui: &mut Ui,
    state: &mut CameraAppState,
    ctrl: &mut Insta360CameraController<T>,
    video: &VideoPreviewEngine,
    preset_preview_available: bool,
    compact: bool,
    theme: &InsTheme,
) {
    let can_move = state.can_recall_position();
    section(ui, theme, |ui| {
        if let Some((slot, action)) =
            render_ptz_presets(ui, &mut state.ptz_presets, ctrl, can_move, compact, theme)
        {
            let action = match action {
                PresetAction::Save(_) if preset_preview_available => {
                    PresetAction::Save(video.latest_thumbnail())
                }
                action => action,
            };
            let finish_rename = matches!(action, PresetAction::Rename(_));
            let finish_delete = matches!(action, PresetAction::Delete);
            match state.ptz_presets.apply(ctrl, slot, action) {
                Ok(()) => {
                    if finish_rename {
                        state.ptz_presets.rename = None;
                    }
                    if finish_delete {
                        state.ptz_presets.confirm_delete = None;
                    }
                }
                Err(err) => state.show_toast(err, true),
            }
            // Schedule the first confirmation poll even when the sidebar is closed next frame.
            ui.ctx().request_repaint();
        }
    });
    if !compact {
        ui.add_space(6.0);
    }

    // ------------------------------------------------------------------------
    // Card 1: `View Adjustment`
    // ------------------------------------------------------------------------
    section(ui, theme, |ui| {
        let gimbal = ctrl.capabilities().support_ptz_drag;
        let title = if gimbal {
            tr("Pan, tilt & zoom")
        } else {
            tr("Crop & zoom")
        };
        let reset = if crate::locale::is_russian() {
            "Сброс"
        } else {
            "Reset view"
        };
        if reset_heading(
            ui,
            title,
            reset,
            tr("Center framing and return to 1x zoom"),
            theme,
        ) {
            framing::reset_view(state, ctrl);
        }

        if !compact {
            ui.add_space(6.0);
        }

        ui.horizontal(|ui| {
            let pad_size = if compact { 96.0 } else { 128.0 };
            let width = if gimbal { pad_size } else { 142.0 };
            ui.spacing_mut().item_spacing.x = 0.0;
            ui.add_space(((ui.available_width() - width - 18.0 - 50.0) / 2.0).max(0.0));
            if gimbal {
                render_joystick_pad(ui, state, ctrl, pad_size, theme);
            } else {
                render_viewport_crop_box(ui, state, ctrl, theme);
            }

            ui.add_space(18.0);

            // Right Side: Vertical Zoom Rocker (`DefAdjustment.qml`)
            render_zoom_rocker(ui, state, ctrl, compact, theme);
        });
    });

    if !compact {
        ui.add_space(6.0);
    }

    // ------------------------------------------------------------------------
    // Card 2: `Tracking Settings` / `Framing Settings`
    // ------------------------------------------------------------------------
    let capabilities = ctrl.capabilities();
    let supports_tap_tracking = ctrl.model() == CameraModel::Link;
    if !capabilities.support_track_speed && !capabilities.support_area_track && !supports_tap_tracking
    {
        return;
    }
    section(ui, theme, |ui| {
        let title = if capabilities.support_ptz_drag {
            tr("Tracking")
        } else {
            tr("Auto framing")
        };
        ins_section_header(ui, title, theme);
        ui.add_space(6.0);

        if capabilities.support_track_speed {
            ui.label(
                RichText::new(tr("Tracking speed"))
                    .size(13.0)
                    .color(theme.text02),
            );
            let choices = [
                (TrackSpeed::Slow, tr("Slow")),
                (TrackSpeed::Normal, tr("Normal")),
                (TrackSpeed::Fast, tr("Quick")),
            ];
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                let widths = segment_widths(ui, choices.map(|(_, label)| label));
                for ((speed, label), width) in choices.into_iter().zip(widths) {
                    let current = state.track_speed == speed;
                    let button =
                        egui::Button::new(RichText::new(label).size(13.0).color(if current {
                            theme.brand_text
                        } else {
                            theme.text02
                        }))
                        .truncate()
                        .corner_radius(6.0)
                        .selected(current)
                        .fill(if current {
                            theme.brand_light
                        } else {
                            theme.bg02
                        })
                        .stroke(Stroke::new(
                            1.0_f32,
                            if current {
                                theme.brand_text
                            } else {
                                theme.border02
                            },
                        ));
                    let width = width.min(ui.available_width());
                    if ui
                        .add_sized([width, 30.0], button)
                        .clicked()
                        && !current
                    {
                        match ctrl.set_track_speed(speed) {
                            Ok(()) => state.track_speed = speed,
                            Err(error) => state.show_toast(
                                tr_format!(
                                    "Couldn't change tracking speed: {error}",
                                    "Не удалось изменить скорость слежения: {error}"
                                ),
                                true,
                            ),
                        }
                    }
                }
            });
            ui.add_space(4.0);
        }

        if capabilities.support_area_track {
            ui.allocate_ui_with_layout(
                Vec2::new(ui.available_width(), 30.0),
                Layout::right_to_left(Align::Center),
                |ui| {
                    let (label, color) = if state.show_pause_track_overlay {
                        (tr("Done"), theme.brand_green)
                    } else {
                        (tr("Set"), theme.text01)
                    };
                    if ui
                        .add(
                            egui::Button::new(RichText::new(label).size(12.0).color(color))
                                .min_size(Vec2::new(0.0, 30.0)),
                        )
                        .clicked()
                    {
                        state.show_pause_track_overlay = !state.show_pause_track_overlay;
                        if state.show_pause_track_overlay {
                            let _ = ctrl.enter_track_forbidden_area_setting();
                        } else {
                            let _ = ctrl.exit_track_forbidden_area_setting();
                        }
                    }
                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                        ui.label(
                            RichText::new(tr("Tracking exclusion area"))
                                .size(13.0)
                                .color(theme.text01),
                        );
                    });
                },
            );
        }

        if supports_tap_tracking {
            if setting_toggle(
                ui,
                tr("Tap camera to track"),
                Some(tr("Tap the camera touch key to toggle tracking.")),
                &mut state.enable_single_tap_tracking,
                true,
                theme,
            ) {
                if let Err(error) =
                    ctrl.set_single_tap_tracking_enabled(state.enable_single_tap_tracking)
                {
                    state.enable_single_tap_tracking = !state.enable_single_tap_tracking;
                    state.show_toast(
                        tr_format!(
                            "Couldn't change tap tracking: {error}",
                            "Не удалось изменить слежение по касанию: {error}"
                        ),
                        true,
                    );
                }
            }
        }
    });
}

// ============================================================================
// Tab 2: `RightSidebarTab::Effects` (`ImageAdjust.qml`)
// ============================================================================
fn render_effects_tab<T: UvcControlTransport>(
    ui: &mut Ui,
    state: &mut CameraAppState,
    ctrl: &mut Insta360CameraController<T>,
    theme: &InsTheme,
) {
    section(ui, theme, |ui| crate::image_profiles::render(ui, state, ctrl));
    ui.add_space(6.);
    // ------------------------------------------------------------------------
    // Card 1: `Color` (`ImageScreen.qml`)
    // ------------------------------------------------------------------------
    section(ui, theme, |ui| {
        if reset_heading(
            ui,
            tr("Image adjustments"),
            tr("All auto"),
            tr("Use automatic exposure, white balance and focus with neutral exposure compensation"),
            theme,
        ) {
            crate::image_adjustments::all_auto(ctrl, state);
        }

        ui.add_space(6.0_f32);

        // Exposure switch row
        if setting_toggle(
            ui,
            tr("Auto exposure"),
            Some(tr("Disable HDR to change exposure.")),
            &mut state.auto_exposure,
            !state.hdr_enabled,
            theme,
        ) {
            let _ = ctrl.set_auto_exposure(state.auto_exposure);
        }

        if state.auto_exposure {
            if setting_slider(
                ui,
                tr("Exposure compensation"),
                &mut state.ev_compensation,
                -3.0..=3.0,
                0.3,
                |ev| format!("{ev:+.1} EV"),
                !state.hdr_enabled,
                theme,
            ) {
                let _ = ctrl.set_exposure_compensation(state.ev_compensation);
            }
        } else {
            if setting_slider(
                ui,
                "ISO",
                &mut state.iso_index,
                0..=ISO_LIST.len() - 1,
                1.0,
                |i| ISO_LIST[i].to_string(),
                !state.hdr_enabled,
                theme,
            ) {
                let _ = ctrl.set_iso(ISO_LIST[state.iso_index]);
            }
            if setting_slider(
                ui,
                tr("Shutter"),
                &mut state.shutter_index,
                0..=SHUTTER_DENOM_LIST.len() - 1,
                1.0,
                |i| format!("1/{} s", SHUTTER_DENOM_LIST[i]),
                !state.hdr_enabled,
                theme,
            ) {
                let _ = ctrl.set_shutter_speed(SHUTTER_DENOM_LIST[state.shutter_index]);
            }

            ui.add_space(6.0_f32);

            // Exposure Curve (`DefSplineCanvas.qml`)
            render_exposure_curve_canvas(ui, state, ctrl, theme);
        }

        ui.add_space(6.0_f32);

        // Auto Focus switch row
        if setting_toggle(
            ui,
            tr("Autofocus"),
            None,
            &mut state.auto_focus,
            true,
            theme,
        ) {
            let _ = ctrl.set_auto_focus(state.auto_focus);
        }
        if !state.auto_focus {
            if setting_slider(
                ui,
                tr("Focus"),
                &mut state.manual_focus,
                0..=100,
                1.0,
                |v| format!("{v}%"),
                true,
                theme,
            ) {
                let _ = ctrl.set_focus(state.manual_focus);
            }
        }

        ui.add_space(6.0_f32);

        // White Balance switch row
        if setting_toggle(
            ui,
            tr("Auto white balance"),
            None,
            &mut state.auto_white_balance,
            true,
            theme,
        ) {
            let _ = ctrl.set_auto_white_balance(state.auto_white_balance);
        }
        if !state.auto_white_balance {
            if setting_slider(
                ui,
                tr("Temperature"),
                &mut state.wb_kelvin,
                2000..=10000,
                1.0,
                |v| format!("{v}K"),
                true,
                theme,
            ) {
                let _ = ctrl.set_white_balance_temperature(state.wb_kelvin);
            }
        }

        ui.add_space(6.0_f32);

        // More Color Section (Link 1 always shows; Link 2/2C collapsible)
        let show_more = ctrl.model() == CameraModel::Link || state.open_more_color;
        if show_more {
            ui.separator();
            if reset_heading(
                ui,
                tr("Color"),
                tr("Reset sliders"),
                tr("Restore the camera defaults for brightness, contrast, saturation and sharpness."),
                theme,
            ) {
                crate::image_adjustments::reset_color_sliders(ctrl, state);
            }

            if setting_slider(
                ui,
                tr("Brightness"),
                &mut state.brightness,
                0..=100,
                1.0,
                |v| format!("{v}%"),
                true,
                theme,
            ) {
                let _ = ctrl.set_brightness(state.brightness);
            }

            if setting_slider(
                ui,
                tr("Contrast"),
                &mut state.contrast,
                0..=100,
                1.0,
                |v| format!("{v}%"),
                true,
                theme,
            ) {
                let _ = ctrl.set_contrast(state.contrast);
            }

            if setting_slider(
                ui,
                tr("Saturation"),
                &mut state.saturation,
                0..=100,
                1.0,
                |v| format!("{v}%"),
                true,
                theme,
            ) {
                let _ = ctrl.set_saturation(state.saturation);
            }

            if setting_slider(
                ui,
                tr("Sharpness"),
                &mut state.sharpness,
                0..=100,
                1.0,
                |v| format!("{v}%"),
                true,
                theme,
            ) {
                let _ = ctrl.set_sharpness(state.sharpness);
            }

            let original_link = ctrl.model() == CameraModel::Link;
            let hdr_available = state.hdr_enabled
                || !original_link
                || state.format_preset.supports_original_link_hdr();
            if setting_toggle(
                ui,
                "HDR",
                original_link.then_some(tr("Choose 1080p or 720p at 30 fps or lower for HDR.")),
                &mut state.hdr_enabled,
                hdr_available,
                theme,
            ) {
                if let Err(error) = ctrl.set_hdr(state.hdr_enabled) {
                    state.hdr_enabled = !state.hdr_enabled;
                    state.show_toast(
                        tr_format!(
                            "Couldn't change HDR: {error}",
                            "Не удалось переключить HDR: {error}"
                        ),
                        true,
                    );
                }
                if let Ok(ae) = ctrl.get_auto_exposure() {
                    state.auto_exposure = ae;
                }
                if state.auto_exposure {
                    if let Ok(ev) = ctrl.get_exposure_compensation() {
                        state.ev_compensation = ev;
                    }
                } else {
                    if let Ok(iso) = ctrl.get_iso() {
                        if let Some(idx) = ISO_LIST.iter().position(|&v| v == iso) {
                            state.iso_index = idx;
                        }
                    }
                    if let Ok(shutter) = ctrl.get_shutter_speed() {
                        if let Some(idx) = SHUTTER_DENOM_LIST.iter().position(|&v| v == shutter) {
                            state.shutter_index = idx;
                        }
                    }
                }
            }

            // Anti-Flicker combo
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(tr("Anti-flicker"))
                        .size(13.0_f32)
                        .color(theme.text01),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let cur_label = match state.anti_flicker {
                        PowerLineFrequency::Auto => tr("Auto"),
                        PowerLineFrequency::Hz50 => tr("50 Hz"),
                        PowerLineFrequency::Hz60 => tr("60 Hz"),
                        PowerLineFrequency::Disabled => tr("Off"),
                    };
                    egui::ComboBox::from_id_salt("anti_flicker_combo")
                        .selected_text(cur_label)
                        .show_ui(ui, |ui| {
                            for (frequency, label) in [
                                (PowerLineFrequency::Auto, tr("Auto")),
                                (PowerLineFrequency::Hz50, tr("50 Hz")),
                                (PowerLineFrequency::Hz60, tr("60 Hz")),
                                (PowerLineFrequency::Disabled, tr("Off")),
                            ] {
                                if ui.selectable_label(state.anti_flicker == frequency, label).clicked()
                                    && state.anti_flicker != frequency
                                {
                                    match ctrl.set_power_line_frequency(frequency) {
                                        Ok(()) => state.anti_flicker = frequency,
                                        Err(error) => state.show_toast(
                                            tr_format!("Couldn't change anti-flicker to {label}: {error}", "Не удалось переключить подавление мерцания на «{label}»: {error}"),
                                            true,
                                        ),
                                    }
                                }
                            }
                        });
                });
            });

            if ctrl.model() == CameraModel::Link {
                if setting_toggle(
                    ui,
                    tr("Remember startup settings"),
                    None,
                    &mut state.startup_params_enabled,
                    true,
                    theme,
                ) {
                    let _ = ctrl.set_startup_params_enabled(state.startup_params_enabled);
                }
            }
        }

        if ctrl.model() != CameraModel::Link {
            ui.add_space(4.0_f32);
            ui.vertical_centered(|ui| {
                let label = if state.open_more_color {
                    tr("Fewer adjustments")
                } else {
                    tr("More adjustments")
                };
                if ui
                    .button(RichText::new(label).size(12.0_f32).color(theme.text02))
                    .clicked()
                {
                    state.open_more_color = !state.open_more_color;
                }
            });
        }
    });

    if ctrl.model().supports_hardware_filter() {
        ui.add_space(10.);
        section(ui, theme, |ui| {
            ins_section_header(ui, tr("Camera filter"), theme);
            render_filter_picker(ui, state, ctrl);
        });
    }

    ui.add_space(10.);
    section(ui, theme, |ui| {
        ins_section_header(ui, tr("Preview effects"), theme);
        ui.weak(tr("Applies to this preview and its screenshots."));
        setting_toggle(
            ui,
            tr("Skin retouching"),
            None,
            &mut state.makeup_enabled,
            true,
            theme,
        );
        if state.makeup_enabled {
            ui.add_space(6.0_f32);
            setting_slider(
                ui,
                tr("Intensity"),
                &mut state.makeup_intensity,
                0..=100,
                1.0,
                |v| format!("{v}%"),
                true,
                theme,
            );
        }
        if ctrl.model() == CameraModel::Link {
            ui.add_space(6.);
            ui.label(tr("Color filter"));
            render_filter_picker(ui, state, ctrl);
        }
    });
}

fn render_filter_picker<T: UvcControlTransport>(
    ui: &mut Ui,
    state: &mut CameraAppState,
    ctrl: &Insta360CameraController<T>,
) {
    const FILTERS: [(FilterMode, &str); 9] = [
        (FilterMode::None, "None"),
        (FilterMode::Style1, "Neon"),
        (FilterMode::Style2, "Vintage 1"),
        (FilterMode::Amber, "Vintage 2"),
        (FilterMode::Film1, "Daylight"),
        (FilterMode::Fresh, "Clear"),
        (FilterMode::Film2, "Portrait"),
        (FilterMode::Cool, "Cool"),
        (FilterMode::Warm, "Warm"),
    ];

    let hardware = ctrl.model().supports_hardware_filter();
    let current = if hardware {
        state.camera_filter
    } else {
        Some(state.filter_mode)
    };
    let label = FILTERS
        .iter()
        .find(|(mode, _)| Some(*mode) == current)
        .map_or(tr("Choose filter"), |(_, label)| tr(label));
    egui::ComboBox::from_id_salt("image_filter")
        .width(ui.available_width())
        .height(320.)
        .selected_text(label)
        .show_ui(ui, |ui| {
            for (mode, label) in FILTERS {
                let active = current == Some(mode);
                if ui.selectable_label(active, tr(label)).clicked() && !active {
                    if hardware {
                        match ctrl.set_filter(mode) {
                            Ok(()) => state.camera_filter = Some(mode),
                            Err(err) => state.show_toast(
                                tr_format!(
                                    "Couldn’t apply camera filter: {err}",
                                    "Не удалось применить фильтр камеры: {err}"
                                ),
                                true,
                            ),
                        }
                    } else {
                        state.filter_mode = mode;
                    }
                }
            }
        });
}

// ============================================================================
// Tab 3: `RightSidebarTab::More` (`MoreSettings.qml`)
// ============================================================================
fn render_more_tab<T: UvcControlTransport>(
    ui: &mut Ui,
    state: &mut CameraAppState,
    ctrl: &mut Insta360CameraController<T>,
    theme: &InsTheme,
) {
    // ------------------------------------------------------------------------
    // Card 1: `Gesture`
    // ------------------------------------------------------------------------
    section(ui, theme, |ui| {
        if setting_toggle(
            ui,
            tr("Gesture controls"),
            None,
            &mut state.enable_all_gestures,
            true,
            theme,
        ) {
            let _ = ctrl.set_all_gestures_enabled(state.enable_all_gestures);
        }

        ui.add_space(4.0_f32);

        ui.indent("gesture_actions", |ui| {
            let tracking_label = if ctrl.capabilities().support_ptz_drag {
                tr("Toggle tracking with palm")
            } else {
                tr("Toggle framing with palm")
            };
            if setting_toggle(
                ui,
                tracking_label,
                Some(tr("Show an open palm to toggle tracking.")),
                &mut state.use_gesture_palm,
                state.enable_all_gestures,
                theme,
            ) {
                let _ = ctrl.set_gesture_enabled(Gesture::Palm, state.use_gesture_palm);
            }

            if setting_toggle(
                ui,
                tr("Open whiteboard with V"),
                Some(tr("Show a V sign to toggle Whiteboard mode.")),
                &mut state.use_gesture_v,
                state.enable_all_gestures,
                theme,
            ) {
                let _ = ctrl.set_gesture_enabled(Gesture::VShape, state.use_gesture_v);
            }

            if setting_toggle(
                ui,
                tr("Zoom with L shape"),
                Some(tr("Make an L shape to control zoom.")),
                &mut state.use_gesture_l,
                state.enable_all_gestures,
                theme,
            ) {
                let _ = ctrl.set_gesture_enabled(Gesture::LShape, state.use_gesture_l);
            }
        });
    });

    ui.add_space(10.0_f32);

    // ------------------------------------------------------------------------
    // Card 2: `Audio Mode`
    // ------------------------------------------------------------------------
    section(ui, theme, |ui| {
        ins_section_header(ui, tr("Audio"), theme);
        ui.add_space(6.0_f32);

        if ctrl.capabilities().support_audio_capture_mode {
            let mut modes = vec![
                (AudioCaptureMode::VoiceFocus, tr("Voice focus")),
                (AudioCaptureMode::VoiceSuppression, tr("Voice suppression")),
                (AudioCaptureMode::MusicBalance, tr("Music balance")),
            ];
            if ctrl.capabilities().support_sound_wall {
                modes.push((AudioCaptureMode::SoundWall, tr("Sound wall")));
            }

            ui.visuals_mut().widgets.inactive.bg_stroke = Stroke::new(1.25_f32, theme.text03);
            ui.spacing_mut().interact_size.y = 30.0;
            for (mode, label) in modes {
                if ui
                    .radio_value(&mut state.audio_capture_mode, mode, label)
                    .changed()
                {
                    let _ = ctrl.set_audio_capture_mode(mode);
                }
            }
        } else if setting_toggle(
            ui,
            tr("Noise reduction"),
            None,
            &mut state.audio_denoise,
            true,
            theme,
        ) {
            let _ = ctrl.set_audio_noise_reduction(state.audio_denoise);
        }
    });

    ui.add_space(10.0_f32);

    // ------------------------------------------------------------------------
    // Card 3: `Other Settings`
    // ------------------------------------------------------------------------
    section(ui, theme, |ui| {
        ins_section_header(ui, tr("Orientation"), theme);
        ui.add_space(6.0_f32);

        if setting_toggle(
            ui,
            tr("Mirror horizontally"),
            None,
            &mut state.horizontal_mirror,
            true,
            theme,
        ) {
            let _ = ctrl.set_horizontal_mirror(state.horizontal_mirror);
        }

        if ctrl.capabilities().support_mirror_vertically {
            if setting_toggle(
                ui,
                tr("Mirror vertically"),
                None,
                &mut state.vertical_mirror,
                true,
                theme,
            ) {
                let _ = ctrl.set_vertical_mirror(state.vertical_mirror);
            }
        }

        if ctrl.capabilities().support_smart_adjustment {
            if setting_toggle(ui, tr("Smart adjustment"),
                Some(tr("Automatically search for your head within a small range and adjust to the optimal angle.")),
                &mut state.smart_adjustment,
                true,
                theme,
            ) {
                let _ = ctrl.set_smart_adjustment(state.smart_adjustment);
            }
        }

        if ctrl.capabilities().support_horizontal_correction {
            let enabled = !state.format_preset.is_4k();
            if setting_toggle(
                ui,
                tr("Level horizon"),
                Some(tr("Keep the horizon level automatically.")),
                &mut state.horizontal_correction,
                enabled,
                theme,
            ) {
                let _ = ctrl.set_horizontal_correction(state.horizontal_correction);
            }
        }

        if ctrl.capabilities().support_roll_adjustment {
            let previous_roll = state.roll_deg;
            if setting_slider(
                ui,
                tr("Horizon angle"),
                &mut state.roll_deg,
                -1.0..=1.0,
                0.1,
                |v| format!("{v:.1}°"),
                true,
                theme,
            ) {
                if let Err(error) = ctrl.set_roll((state.roll_deg * 10.0_f32) as i16) {
                    state.roll_deg = previous_roll;
                    state.show_toast(
                        tr_format!(
                            "Couldn't change the horizon angle: {error}",
                            "Не удалось изменить наклон горизонта: {error}"
                        ),
                        true,
                    );
                }
            }
        }
    });

    ui.add_space(10.0_f32);

    // ------------------------------------------------------------------------
    // Card 4: `Compatibility Settings`
    // ------------------------------------------------------------------------
    section(ui, theme, |ui| {
        ins_section_header(ui, tr("Video formats"), theme);
        ui.add_space(6.0_f32);
        let can_change_format = !state.recording_busy();

        if setting_toggle(
            ui,
            tr("Portrait & 60 fps"),
            Some(tr(
                "Unlock 60fps high frame rate and 9:16 portrait resolution in UVC.",
            )),
            &mut state.vertical_resolution_mode,
            can_change_format,
            theme,
        ) {
            if let Err(error) = ctrl.set_vertical_screen(state.vertical_resolution_mode) {
                state.vertical_resolution_mode = !state.vertical_resolution_mode;
                state.show_toast(
                    tr_format!(
                        "Couldn't change portrait and 60 fps support: {error}",
                        "Не удалось изменить поддержку вертикального формата и 60 кадр/с: {error}"
                    ),
                    true,
                );
            } else if !state.vertical_resolution_mode
                && (state.format_preset.is_vertical() || state.format_preset.fps() > 30)
            {
                state.format_preset = CaptureFormat::default();
            }
        }

        if state.vertical_resolution_mode && ctrl.model() == CameraModel::Link {
            if setting_toggle(
                ui,
                tr("Lock vertical shot"),
                Some(tr("Lock gimbal at 90° in vertical shooting mode.")),
                &mut state.forced_vertical_lock,
                true,
                theme,
            ) {
                let _ = ctrl.set_forced_vertical(state.forced_vertical_lock);
            }
        }

        if ctrl.model() != CameraModel::Link {
            if setting_toggle(
                ui,
                tr("Allow 360p"),
                Some(tr("Allow 360p resolution selection.")),
                &mut state.low_resolution_mode,
                can_change_format,
                theme,
            ) {
                if let Err(error) = ctrl.set_low_resolution(state.low_resolution_mode) {
                    state.low_resolution_mode = !state.low_resolution_mode;
                    state.show_toast(
                        tr_format!(
                            "Couldn't change 360p support: {error}",
                            "Не удалось изменить поддержку 360p: {error}"
                        ),
                        true,
                    );
                } else {
                    state.format_preset = if state.low_resolution_mode {
                        CaptureFormat::new(640, 360, 30)
                    } else {
                        CaptureFormat::default()
                    };
                }
            }
        }
    });

    ui.add_space(10.0_f32);

    // ------------------------------------------------------------------------
    // Card 5: `Device Info & Factory Reset`
    // ------------------------------------------------------------------------
    section(ui, theme, |ui| {
        ins_section_header(ui, tr("Device information"), theme);
        ui.add_space(6.0_f32);

        ui.horizontal(|ui| {
            ui.label(
                RichText::new(tr("Firmware version"))
                    .size(12.0_f32)
                    .color(theme.text02),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(
                    RichText::new(&state.device_info.firmware_version)
                        .size(12.0_f32)
                        .color(theme.text01),
                );
            });
        });
        ui.add_space(3.0_f32);
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(tr("Serial number"))
                    .size(12.0_f32)
                    .color(theme.text02),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(
                    RichText::new(&state.device_info.serial_number)
                        .size(12.0_f32)
                        .color(theme.text01),
                );
            });
        });

        ui.add_space(10.0_f32);
        ui.vertical_centered_justified(|ui| {
            if ui
                .add_enabled(
                    !state.recording_busy(),
                    egui::Button::new(RichText::new(tr("Factory reset"))
                        .size(13.0_f32)
                        .color(theme.text02)),
                )
                .on_disabled_hover_text(tr("Stop recording before resetting the camera."))
                .clicked()
            {
                state.show_factory_reset_pop = true;
            }
        });
    });
}

// ============================================================================
// Specialized Widgets
// ============================================================================

fn arrow_step(ui: &Ui, response: &egui::Response) -> Vec2 {
    if !response.has_focus() {
        return Vec2::ZERO;
    }
    ui.memory_mut(|m| {
        m.set_focus_lock_filter(
            response.id,
            egui::EventFilter {
                horizontal_arrows: true,
                vertical_arrows: true,
                ..Default::default()
            },
        )
    });
    ui.input_mut(|input| {
        let mut step = Vec2::ZERO;
        for (key, direction) in [
            (egui::Key::ArrowLeft, Vec2::new(-1.0, 0.0)),
            (egui::Key::ArrowRight, Vec2::new(1.0, 0.0)),
            (egui::Key::ArrowUp, Vec2::new(0.0, -1.0)),
            (egui::Key::ArrowDown, Vec2::new(0.0, 1.0)),
        ] {
            if input.consume_key(egui::Modifiers::NONE, key) {
                step += direction;
            }
        }
        step
    })
}

fn sync_joystick_position<T: UvcControlTransport>(
    state: &mut CameraAppState,
    ctrl: &Insta360CameraController<T>,
) {
    if let Ok((pan, tilt)) = ctrl.get_pantilt_absolute() {
        state.pan_deg = pan as f32 / 3600.0;
        state.tilt_deg = tilt as f32 / 3600.0;
    }
}

pub(crate) fn release_joystick<T: UvcControlTransport>(
    ctx: &egui::Context,
    state: &mut CameraAppState,
    ctrl: &Insta360CameraController<T>,
) {
    state.joystick_dragging = false;
    if state.last_ptz_cmd == (0, 0, 0, 0) {
        return;
    }
    if ctrl.stop_pantilt_relative().is_err() {
        // Retry on the next logic pass, even if the pad is no longer visible.
        state.nudge_stop_at = Some(crate::clock::Instant::now());
        ctx.request_repaint();
        return;
    }
    state.nudge_stop_at = None;
    state.last_ptz_cmd = (0, 0, 0, 0);
    sync_joystick_position(state, ctrl);
}

fn joystick_command(offset: Vec2) -> (u8, i8, u8, i8) {
    let velocity = |axis: f32| -> (u8, i8) {
        if axis.abs() < 8.0 {
            return (0, 0);
        }
        let speed = (1.0 + 6.0 * ((axis.abs() - 8.0) / 30.0).min(1.0)).round() as u8;
        (speed, axis.signum() as i8)
    };
    let (ps, pd) = velocity(offset.x);
    let (ts, td) = velocity(offset.y);
    (ps, pd, ts, td)
}

fn quick_joystick_release(ui: &Ui, response: &egui::Response, held: bool) -> Option<Pos2> {
    let (press, release) = ui.input(|input| {
        let mut buttons = input.events.iter().rev().filter_map(|event| match event {
            egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                ..
            } => Some((*pos, *pressed)),
            _ => None,
        });
        let (release, false) = buttons.next()? else {
            return None;
        };
        let press = buttons
            .next()
            .and_then(|(pos, pressed)| pressed.then_some(pos));
        Some((press, release))
    })?;
    (held
        || press.is_some_and(|press| {
            response.interact_rect.contains(press)
                && ui.ctx().layer_id_at(press) == Some(response.layer_id)
                && press.distance(release) >= 8.0
        }))
    .then_some(release)
}

fn render_joystick_pad<T: UvcControlTransport>(
    ui: &mut Ui,
    state: &mut CameraAppState,
    ctrl: &mut Insta360CameraController<T>,
    size: f32,
    theme: &InsTheme,
) {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(size), Sense::click_and_drag());
    let response = response.on_hover_text(tr(
        "Drag to pan and tilt, or focus the pad and use the arrow keys.",
    ));
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::Role::Button, true, tr("Pan and tilt with arrow keys"))
    });
    let scale = size / 128.0;
    let center = rect.center();
    let painter = ui.painter();
    painter.circle_filled(center, 62.0 * scale, theme.bg03);
    let edge = if response.has_focus() {
        theme.brand_text
    } else {
        theme.border02
    };
    painter.circle_stroke(center, 62.0 * scale, Stroke::new(1.0_f32, edge));
    for outward in [Vec2::UP, Vec2::DOWN, Vec2::LEFT, Vec2::RIGHT] {
        let tip = center + outward * 49.0 * scale;
        let base = tip - outward * 4.0;
        let side = Vec2::new(outward.y, -outward.x) * 4.0;
        let stroke = Stroke::new(1.7_f32, theme.text02);
        painter.line_segment([base + side, tip], stroke);
        painter.line_segment([tip, base - side], stroke);
    }

    let mut knob = center;
    let key_step = arrow_step(ui, &response);
    let drag = response.dragged() || response.is_pointer_button_down_on();
    let simulated = ctrl.camera_info().unique_id.starts_with("mock-");
    let moved_id = response.id.with("simulated-joystick-moved");
    let quick_release = if simulated && !drag && response.enabled() {
        let moved = ui
            .data_mut(|data| data.remove_temp::<bool>(moved_id))
            .unwrap_or(false);
        // Web input may coalesce motion with release before a drag frame runs.
        if moved {
            None
        } else {
            quick_joystick_release(ui, &response, state.joystick_dragging)
        }
    } else {
        None
    };
    if drag {
        if let Some(pos) = response.interact_pointer_pos() {
            response.request_focus();
            let offset = pos - center;
            knob += offset.normalized() * offset.length().min(35.0 * scale);
            let cmd @ (ps, pd, ts, td) = joystick_command(offset);
            state.joystick_dragging = true;
            let interval = Duration::from_millis(70);
            let stopped = cmd == (0, 0, 0, 0);
            // The simulator advances one step per relative write. A real camera
            // keeps moving until the controller changes or stops its velocity.
            let repeat = simulated && !stopped;
            let can_send = state
                .last_ptz_send_time
                .is_none_or(|t| t.elapsed() >= interval);
            if (cmd != state.last_ptz_cmd || repeat) && (can_send || stopped) {
                state.cancel_framing_restore();
                state.nudge_stop_at = None;
                let sent = ctrl.set_pantilt_relative_ext(ps, pd, ts, td).is_ok();
                state.last_ptz_cmd = cmd;
                state.last_ptz_send_time = Some(crate::clock::Instant::now());
                if repeat && sent {
                    ui.data_mut(|data| data.insert_temp(moved_id, true));
                    sync_joystick_position(state, ctrl);
                }
            }
            if repeat {
                let elapsed = state.last_ptz_send_time.map_or(Duration::ZERO, |t| t.elapsed());
                ui.ctx().request_repaint_after(interval.saturating_sub(elapsed));
            }
        }
    } else if state.joystick_dragging || quick_release.is_some() {
        if let Some(pos) = quick_release {
            let cmd @ (ps, pd, ts, td) = joystick_command(pos - center);
            if cmd != (0, 0, 0, 0) && ctrl.set_pantilt_relative_ext(ps, pd, ts, td).is_ok() {
                state.cancel_framing_restore();
                state.last_ptz_send_time = Some(crate::clock::Instant::now());
                sync_joystick_position(state, ctrl);
            }
        }
        release_joystick(ui.ctx(), state, ctrl);
    } else {
        // A quick click may arrive with press and release in the same frame.
        let step = if response.clicked() {
            response.interact_pointer_pos().map_or(key_step, |p| {
                let v = p - center;
                if v.length() < 10.0 {
                    Vec2::ZERO
                } else if v.x.abs() > v.y.abs() {
                    Vec2::new(v.x.signum(), 0.0)
                } else {
                    Vec2::new(0.0, v.y.signum())
                }
            })
        } else {
            key_step
        };
        if step != Vec2::ZERO {
            framing::nudge_gimbal(
                ui.ctx(),
                state,
                ctrl,
                step.x.clamp(-1.0, 1.0) as i8,
                step.y.clamp(-1.0, 1.0) as i8,
            );
        }
    }
    let grip = if drag || response.has_focus() {
        theme.brand_text
    } else {
        theme.text02
    };
    painter.circle_filled(knob + Vec2::new(0.0, 2.0), 22.0 * scale, theme.border01);
    painter.circle_filled(knob, 22.0 * scale, theme.bg04);
    painter.circle_stroke(knob, 22.0 * scale, Stroke::new(1.0_f32, theme.border02));
    for x in [-1.0, 0.0, 1.0] {
        for y in [-1.0, 0.0, 1.0] {
            painter.circle_filled(knob + Vec2::new(x, y) * 4.0, 1.15, grip);
        }
    }
}

/// 168×128 Viewport Crop Box (`bottomPic` / `selectPic`) for Link 2C fixed lens.
fn render_viewport_crop_box<T: UvcControlTransport>(
    ui: &mut Ui,
    state: &mut CameraAppState,
    ctrl: &mut Insta360CameraController<T>,
    theme: &InsTheme,
) {
    let (rect, response) = ui.allocate_exact_size(Vec2::new(142.0, 104.0), Sense::click_and_drag());
    let response = response.on_hover_text(tr(
        "Zoom in, then drag or use the arrow keys to move the crop.",
    ));
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::Role::Button, true, tr("Move crop with arrow keys"))
    });
    let key_step = arrow_step(ui, &response);
    if response.is_pointer_button_down_on() {
        response.request_focus();
    }
    let painter = ui.painter();

    painter.rect_filled(rect, 8.0, theme.bg03);
    let edge = if response.has_focus() {
        theme.brand_text
    } else {
        theme.border02
    };
    painter.rect_stroke(rect, 8.0, Stroke::new(1.0_f32, edge), StrokeKind::Middle);

    if state.zoom_x <= 1.01 {
        painter.text(
            rect.center(),
            Align2::CENTER_CENTER,
            tr("Full frame"),
            FontId::proportional(13.0),
            theme.text02,
        );
    } else {
        let crop_w = rect.width() / state.zoom_x;
        let crop_h = rect.height() / state.zoom_x;
        let min_cx = rect.left() + crop_w * 0.5_f32;
        let max_cx = rect.right() - crop_w * 0.5_f32;
        let min_cy = rect.top() + crop_h * 0.5_f32;
        let max_cy = rect.bottom() - crop_h * 0.5_f32;

        if response.dragged() || key_step != Vec2::ZERO {
            let delta = response.drag_delta() + key_step * 5.0;
            let span_x = (max_cx - min_cx).max(1.0_f32);
            let span_y = (max_cy - min_cy).max(1.0_f32);
            state.host_ptz_x = (state.host_ptz_x + delta.x / span_x).clamp(0.0_f32, 1.0_f32);
            state.host_ptz_y = (state.host_ptz_y + delta.y / span_y).clamp(0.0_f32, 1.0_f32);

            let _ = ctrl.set_host_ptz(&HostPtzInfo {
                x: (state.host_ptz_x * 5140.0_f32) as u16,
                y: (state.host_ptz_y * 5140.0_f32) as u16,
                width: (5140.0_f32 / state.zoom_x) as u16,
                height: (5140.0_f32 / state.zoom_x) as u16,
            });
        }

        let cx = min_cx + state.host_ptz_x * (max_cx - min_cx);
        let cy = min_cy + state.host_ptz_y * (max_cy - min_cy);
        let crop_rect = Rect::from_center_size(Pos2::new(cx, cy), Vec2::new(crop_w, crop_h));

        painter.rect_filled(
            crop_rect,
            CornerRadius::same(4),
            Color32::from_rgba_premultiplied(0, 208, 120, 25),
        );
        painter.rect_stroke(
            crop_rect,
            CornerRadius::same(4),
            Stroke::new(1.5_f32, theme.brand_green),
            StrokeKind::Middle,
        );
    }
}

/// Vertical Zoom Rocker (`DefAdjustment.qml`).
fn render_zoom_rocker<T: UvcControlTransport>(
    ui: &mut Ui,
    state: &mut CameraAppState,
    ctrl: &mut Insta360CameraController<T>,
    compact: bool,
    theme: &InsTheme,
) {
    let (rect, _) = ui.allocate_exact_size(
        Vec2::new(50.0, if compact { 96.0 } else { 128.0 }),
        Sense::hover(),
    );
    ui.painter().rect_filled(rect, 25.0, theme.bg03);
    ui.painter().rect_stroke(
        rect,
        25.0,
        Stroke::new(1.0_f32, theme.border02),
        StrokeKind::Middle,
    );
    let mut controls = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(rect.shrink(4.0))
            .layout(Layout::top_down(Align::Center)),
    );
    controls.spacing_mut().item_spacing.y = 0.0;
    let button_height = if compact { 32.0 } else { 40.0 };
    let value_height = controls.available_height() - 2.0 * button_height;
    for (delta, symbol, hint) in [(0.1, "+", tr("Zoom in")), (-0.1, "-", tr("Zoom out"))] {
        if delta < 0.0 {
            let (value, _) =
                controls.allocate_exact_size(Vec2::new(42.0, value_height), Sense::hover());
            for y in [value.top(), value.bottom()] {
                controls.painter().hline(
                    value.shrink(6.0).x_range(),
                    y,
                    Stroke::new(1.0_f32, theme.border02),
                );
            }
            controls.painter().text(
                value.center(),
                Align2::CENTER_CENTER,
                format!("{:.1}x", state.zoom_x),
                FontId::proportional(14.0),
                theme.text01,
            );
        }
        let next = (state.zoom_x + delta).clamp(1.0, 4.0);
        let enabled = next != state.zoom_x;
        let button = egui::Button::new(RichText::new(symbol).size(20.0))
            .sense(if enabled { Sense::click() } else { Sense::hover() })
            .frame(false)
            .min_size(Vec2::new(42.0, button_height));
        let response = controls
            .add_enabled(enabled, button)
            .on_hover_text(hint);
        response.widget_info(|| {
            egui::WidgetInfo::labeled(egui::Role::Button, response.enabled(), hint)
        });
        if response.clicked() {
            state.set_manual_zoom(ctrl, next);
        }
    }
}

/// A single focusable target covers the preview and caption. The separate menu
/// in the caption stays available when recall is temporarily disabled.
fn preset_card(
    ui: &mut Ui,
    width: f32,
    name: &str,
    texture: Option<egui::TextureId>,
    selected: bool,
    compact: bool,
    theme: &InsTheme,
) -> egui::Response {
    let image_height = (width * 9.0 / 16.0).round();
    // Dense grids leave the entire thumbnail visible; the menu hit area also
    // covers the bottom corner of the image above its caption.
    let caption_height = if compact && width < 100.0 { 18.0 } else { 28.0 };
    let (rect, response) = ui.allocate_exact_size(
        Vec2::new(width, image_height + caption_height),
        Sense::click(),
    );
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::Button, ui.is_enabled(), selected, name)
    });
    let image_rect = Rect::from_min_size(rect.min, Vec2::new(width, image_height));
    let painter = ui.painter();
    painter.rect_filled(rect, 7.0, theme.bg03);
    if let Some(texture) = texture {
        let rounding = CornerRadius {
            nw: 7,
            ne: 7,
            sw: 0,
            se: 0,
        };
        egui::Image::new((texture, image_rect.size()))
            .corner_radius(rounding)
            .paint_at(ui, image_rect);
    } else {
        let mut center = image_rect.center();
        if !compact {
            let mark = Rect::from_center_size(center - Vec2::new(0.0, 9.0), Vec2::new(26.0, 17.0));
            let stroke = Stroke::new(1.3_f32, theme.text03);
            painter.rect_stroke(mark, 3.0, stroke, StrokeKind::Middle);
            let tip = mark.center() + Vec2::new(-1.0, 2.5);
            painter.line_segment([tip - Vec2::new(3.0, 3.0), tip], stroke);
            painter.line_segment([tip, tip + Vec2::new(6.0, -6.0)], stroke);
            center.y += 12.0;
        }
        painter.text(
            center,
            Align2::CENTER_CENTER,
            tr("Saved"),
            FontId::proportional(12.0),
            theme.text02,
        );
    }
    let color = if selected {
        theme.brand_text
    } else {
        theme.text01
    };
    let galley = egui::WidgetText::from(RichText::new(name).size(12.0).color(color)).into_galley(
        ui,
        Some(egui::TextWrapMode::Truncate),
        (width - if compact { 30.0 } else { 37.0 }).max(12.0),
        egui::TextStyle::Button,
    );
    painter.galley(
        Pos2::new(
            rect.left() + if compact { 5.0 } else { 7.0 },
            image_rect.bottom() + (caption_height - galley.size().y) / 2.0,
        ),
        galley,
        color,
    );
    let edge = if response.has_focus() || selected {
        Stroke::new(2.0_f32, theme.brand_text)
    } else if response.hovered() {
        Stroke::new(1.5_f32, theme.text02)
    } else {
        Stroke::new(1.0_f32, theme.border02)
    };
    painter.rect_stroke(rect, 7.0, edge, StrokeKind::Middle);
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn preset_card_menu(
    ui: &mut Ui,
    card: Rect,
    name: &str,
    compact: bool,
    contents: impl FnOnce(&mut Ui),
) {
    let side = if compact { 24.0 } else { 28.0 };
    let rect = Rect::from_min_max(card.right_bottom() - Vec2::splat(side), card.max);
    let mut menu = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(rect)
            .layout(Layout::left_to_right(Align::Center)),
    );
    menu.spacing_mut().button_padding = Vec2::ZERO;
    let button = egui::Button::new("...").frame(false).min_size(rect.size());
    let response = egui::containers::menu::MenuButton::from_button(button)
        .ui(&mut menu, contents)
        .0;
    let hint = tr_format!("Options for {name}", "Действия с «{name}»");
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &hint));
    response.on_hover_text(hint);
}

fn preset_name_id(slot: usize) -> egui::Id {
    egui::Id::unique(("preset.name", slot))
}

fn rename_position(
    ui: &mut Ui,
    presets: &mut PtzPresets,
    slot: usize,
    theme: &InsTheme,
) -> Option<(usize, PresetAction)> {
    ui.horizontal(|ui| {
        if let Some(texture) = presets.thumbnail(slot, ui.ctx()) {
            ui.add(egui::Image::new((texture.id(), Vec2::new(48.0, 27.0))).corner_radius(4.0));
        }
        ui.heading(
            RichText::new(tr_format!(
                "Rename preset {}",
                "Переименовать позицию {}",
                slot + 1
            ))
            .size(15.0)
            .color(theme.text01),
        );
    });
    let (_, name) = presets.rename.as_mut()?;
    let field = ui.add(
        TextEdit::singleline(name)
            .id(preset_name_id(slot))
            .desired_width(f32::INFINITY)
            .margin(egui::Margin::symmetric(8, 6))
            .hint_text(tr("Preset name"))
            .char_limit(64),
    );
    let enter = field.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
    let escape = ui.is_enabled()
        && ui.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
    let can_save = !name.trim().is_empty();
    ui.add_space(4.0);
    let (save, cancel) = ui
        .allocate_ui_with_layout(
            Vec2::new(ui.available_width(), 30.0),
            Layout::right_to_left(Align::Center),
            |ui| {
                let save = ui
                    .add_enabled(
                        can_save,
                        egui::Button::new(RichText::new(tr("Save")).color(theme.brand_text))
                            .fill(theme.brand_light)
                            .stroke(Stroke::new(1.0_f32, theme.brand_text))
                            .min_size(Vec2::new(64.0, 30.0)),
                    )
                    .clicked();
                let cancel = ui
                    .add(egui::Button::new(tr("Cancel")).min_size(Vec2::new(64.0, 30.0)))
                    .clicked();
                (save, cancel)
            },
        )
        .inner;
    if escape || cancel {
        presets.rename = None;
    } else if can_save && (save || enter) {
        return Some((slot, PresetAction::Rename(name.trim().to_owned())));
    }
    None
}

/// The primary action uses the first free slot. The Slots menu also exposes
/// every free hardware slot, including gaps left by another controller.
fn position_menu(ui: &mut Ui, presets: &mut PtzPresets, slot: usize, name: &str) {
    if ui
        .add_enabled(presets.can_rename(), egui::Button::new(tr("Rename")))
        .clicked()
    {
        presets.rename = Some((slot, name.to_owned()));
        presets.confirm_delete = None;
        ui.close();
        crate::workspace_controls::focus_name(ui, preset_name_id(slot), name);
    }
    if ui
        .add_enabled(presets.can_edit_slots(), egui::Button::new(tr("Delete")))
        .clicked()
    {
        presets.confirm_delete = Some(slot);
        presets.rename = None;
        ui.close();
    }
}

fn render_ptz_presets<T: UvcControlTransport>(
    ui: &mut Ui,
    presets: &mut PtzPresets,
    ctrl: &Insta360CameraController<T>,
    can_move: bool,
    compact: bool,
    theme: &InsTheme,
) -> Option<(usize, PresetAction)> {
    if !matches!(presets.availability, PresetAvailability::Ready) {
        ins_section_header(ui, tr("Presets"), theme);
        ui.label(tr("This camera has no hardware gimbal."));
        return None;
    }
    if let Some((slot, _)) = presets.rename {
        if presets.occupied(slot) && presets.can_rename() && presets.camera_error.is_none() {
            return rename_position(ui, presets, slot, theme);
        }
        presets.rename = None;
    }
    let first_free = (0..presets.slot_count()).find(|&slot| !presets.occupied(slot));
    let can_save = can_move && presets.can_edit_slots() && presets.camera_error.is_none();
    let mut action = None;
    let title = RichText::new(tr("Presets")).strong().size(15.0).color(theme.text01);
    sidebar_heading(ui, title, |ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        ui.spacing_mut().button_padding.x = 5.0;
        let (manage, _) = egui::containers::menu::MenuButton::from_button(
            egui::Button::new("...")
                .frame(false)
                .min_size(Vec2::new(26.0, 30.0)),
        )
        .ui(ui, |ui| {
            if ui.button(tr("Refresh slots")).clicked() {
                presets.retry(ctrl);
                ui.close();
            }
            if first_free.is_some() {
                ui.separator();
            }
            for slot in 0..presets.slot_count() {
                if presets.occupied(slot) {
                    let name = presets.name(slot);
                    ui.menu_button(format!("{}. {name}", slot + 1), |ui| {
                        position_menu(ui, presets, slot, &name)
                    });
                    continue;
                }
                if ui
                    .add_enabled(
                        can_save,
                        egui::Button::new(tr_format!(
                            "Save to slot {}",
                            "Сохранить в ячейку {}",
                            slot + 1
                        )),
                    )
                    .clicked()
                {
                    action = Some((slot, PresetAction::Save(None)));
                    ui.close();
                }
            }
        });
        manage.widget_info(|| {
            egui::WidgetInfo::labeled(egui::Role::Button, true, tr("Manage presets"))
        });
        manage.on_hover_text(tr("Manage presets"));
        if let Some(slot) = first_free {
            if ui
                .add_enabled(
                    can_save,
                    egui::Button::new(tr("Add preset")).min_size(Vec2::new(75.0, 30.0)),
                )
                .on_hover_text(tr_format!(
                    "Save the current position in slot {}",
                    "Сохранить текущую позицию в ячейку {}",
                    slot + 1
                ))
                .on_disabled_hover_text(tr(
                    "Finish tracking or moving the gimbal before saving.",
                ))
                .clicked()
            {
                action = Some((slot, PresetAction::Save(None)));
            }
        } else if presets.slot_count() > 0 {
            ui.label(
                RichText::new(tr_format!(
                    "{} of {} saved",
                    "Сохранено {} из {}",
                    presets.slot_count(),
                    presets.slot_count()
                ))
                .size(12.0)
                .color(theme.text02),
            );
        }
    });
    if let Some(err) = &presets.camera_error {
        ui.colored_label(theme.error, err);
        return None;
    }
    if presets.slot_count() == 0 {
        ui.label(tr("This camera did not report any preset slots."));
        return None;
    }
    if let Some(err) = &presets.storage_error {
        ui.colored_label(theme.error, err);
    } else if !presets.can_rename() {
        ui.label(tr(
            "Camera serial unavailable. Names and thumbnails cannot be saved.",
        ));
    }

    let occupied: Vec<_> = presets.occupied_slots().collect();
    let columns = if compact && occupied.len() > 2 {
        if ui.available_width() >= 272.0 {
            4
        } else {
            3
        }
    } else {
        2
    };
    let gap = if compact { 5.0 } else { 8.0 };
    let width = ((ui.available_width() - gap * (columns - 1) as f32) / columns as f32).floor();
    if occupied.is_empty() && !presets.uses_local_positions() {
        ui.label(RichText::new(tr("No saved positions yet.")).color(theme.text02));
    }
    if columns <= 2 {
        ui.add_space(3.0);
    }
    for row in occupied.chunks(columns) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for &slot in row {
                ui.push_id(slot, |ui| {
                    let name = presets.name(slot);
                    let texture = presets.thumbnail(slot, ui.ctx()).map(|tex| tex.id());
                    let card = ui
                        .add_enabled_ui(can_move, |ui| {
                            preset_card(
                                ui,
                                width,
                                &name,
                                texture,
                                presets.active(slot),
                                compact,
                                theme,
                            )
                        })
                        .inner
                        .on_hover_text(tr_format!("Recall {name}", "Вернуться к позиции «{name}»"))
                        .on_disabled_hover_text(tr(
                            "Switch to Normal mode and stop moving the gimbal.",
                        ));
                    if card.clicked() {
                        action = Some((slot, PresetAction::Recall));
                    }
                    preset_card_menu(ui, card.rect, &name, compact, |ui| {
                        position_menu(ui, presets, slot, &name)
                    });
                });
            }
        });
    }
    if presets.uses_local_positions() && (!compact || occupied.is_empty()) {
        ui.label(
            RichText::new(tr("Saved locally for this camera."))
                .size(12.0)
                .color(theme.text02),
        );
    }
    if presets
        .confirm_delete
        .is_some_and(|slot| !presets.occupied(slot))
    {
        presets.confirm_delete = None;
    }
    if let Some(slot) = presets.confirm_delete {
        ui.add_space(6.0);
        ui.label(tr_format!(
            "Delete {}?",
            "Удалить «{}»?",
            presets.name(slot)
        ));
        ui.horizontal(|ui| {
            if ui.button(tr("Delete preset")).clicked() {
                action = Some((slot, PresetAction::Delete));
            }
            if ui.button(tr("Cancel")).clicked()
                || (ui.is_enabled()
                    && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)))
            {
                presets.confirm_delete = None;
            }
        });
    }
    action
}

fn move_curve_point(points: &mut [(f32, f32)], index: usize, x: f32, y: f32) {
    let x = if index == 0 {
        0.0
    } else if index == points.len() - 1 {
        1.0
    } else {
        let left = points[index - 1].0 + 0.02;
        let right = points[index + 1].0 - 0.02;
        if left <= right {
            x.clamp(left, right)
        } else {
            points[index].0
        }
    };
    points[index] = (x, y.clamp(0.0, 1.0));
}

/// Manual exposure curve with draggable points and keyboard editing.
fn render_exposure_curve_canvas<T: UvcControlTransport>(
    ui: &mut Ui,
    state: &mut CameraAppState,
    ctrl: &mut Insta360CameraController<T>,
    theme: &InsTheme,
) {
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(tr("Exposure curve"))
                .size(13.0_f32)
                .color(theme.text01),
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if ui
                .button(
                    RichText::new(tr("Remove"))
                        .size(14.0_f32)
                        .color(theme.text02),
                )
                .clicked()
            {
                if state.spline_points.len() > 2 {
                    state.spline_points.remove(state.spline_points.len() - 2);
                    let curve =
                        build_exposure_curve(&state.spline_points, 0, ISO_LIST[state.iso_index]);
                    let _ = ctrl.set_exposure_curve(&curve);
                }
            }
            if ui
                .button(
                    RichText::new(tr("Reset"))
                        .size(14.0_f32)
                        .color(theme.text02),
                )
                .clicked()
            {
                state.spline_points = vec![
                    (0.0_f32, 0.0_f32),
                    (0.33_f32, 0.33_f32),
                    (0.67_f32, 0.67_f32),
                    (1.0_f32, 1.0_f32),
                ];
                let curve =
                    build_exposure_curve(&state.spline_points, 0, ISO_LIST[state.iso_index]);
                let _ = ctrl.set_exposure_curve(&curve);
            }
        });
    });

    ui.add_space(4.0_f32);

    let (canvas_rect, response) = ui.allocate_exact_size(
        Vec2::new(ui.available_width(), 140.0),
        Sense::click_and_drag(),
    );
    let response = response.on_hover_text(tr("Left/right selects a point. Up/down adjusts exposure. Shift+left/right moves the point. Enter adds a midpoint."));
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::Role::Unknown, true, tr("Exposure curve editor"))
    });
    let point_id = response.id.with("selected");
    let mut selected = ui
        .data(|d| d.get_temp::<usize>(point_id))
        .unwrap_or(0)
        .min(state.spline_points.len() - 1);
    let painter = ui.painter();

    painter.rect_filled(canvas_rect, CornerRadius::same(8), theme.bg03);
    painter.rect_stroke(
        canvas_rect,
        CornerRadius::same(8),
        Stroke::new(1.0_f32, theme.border02),
        StrokeKind::Middle,
    );

    // 4×4 Grid lines
    for i in 1..4 {
        let frac = i as f32 / 4.0_f32;
        let gx = canvas_rect.left() + frac * canvas_rect.width();
        painter.line_segment(
            [
                Pos2::new(gx, canvas_rect.top()),
                Pos2::new(gx, canvas_rect.bottom()),
            ],
            Stroke::new(1.0_f32, theme.border02),
        );
        let gy = canvas_rect.top() + frac * canvas_rect.height();
        painter.line_segment(
            [
                Pos2::new(canvas_rect.left(), gy),
                Pos2::new(canvas_rect.right(), gy),
            ],
            Stroke::new(1.0_f32, theme.border02),
        );
    }

    // Diagonal reference line
    painter.line_segment(
        [
            Pos2::new(canvas_rect.left(), canvas_rect.bottom()),
            Pos2::new(canvas_rect.right(), canvas_rect.top()),
        ],
        Stroke::new(1.0_f32, theme.border02),
    );

    let mut curve_changed = false;
    let step = arrow_step(ui, &response);
    if step != Vec2::ZERO {
        let horizontal_move = ui.input(|i| i.modifiers.shift);
        if step.x != 0.0 && !horizontal_move {
            selected = selected
                .saturating_add_signed(step.x as isize)
                .min(state.spline_points.len() - 1);
        } else {
            let (x, y) = state.spline_points[selected];
            move_curve_point(
                &mut state.spline_points,
                selected,
                x + step.x * 0.02,
                y - step.y * 0.02,
            );
            curve_changed = state.spline_points[selected] != (x, y);
        }
    }
    if response.has_focus()
        && state.spline_points.len() < 8
        && ui.input(|i| i.key_pressed(egui::Key::Enter))
    {
        let left = selected.min(state.spline_points.len() - 2);
        let (x1, y1) = state.spline_points[left];
        let (x2, y2) = state.spline_points[left + 1];
        if x2 - x1 >= 0.04 {
            selected = left + 1;
            state
                .spline_points
                .insert(selected, ((x1 + x2) / 2.0, (y1 + y2) / 2.0));
            curve_changed = true;
        }
    }

    // Drag point or click to add point
    if response.dragged() {
        if let Some(ptr) = response.interact_pointer_pos() {
            let norm_x =
                ((ptr.x - canvas_rect.left()) / canvas_rect.width()).clamp(0.0_f32, 1.0_f32);
            let norm_y =
                ((canvas_rect.bottom() - ptr.y) / canvas_rect.height()).clamp(0.0_f32, 1.0_f32);

            // Find closest control point
            let mut best_idx = 0;
            let mut best_dist = f32::MAX;
            for (idx, &(px, py)) in state.spline_points.iter().enumerate() {
                let dx = px - norm_x;
                let dy = py - norm_y;
                let d = dx * dx + dy * dy;
                if d < best_dist {
                    best_dist = d;
                    best_idx = idx;
                }
            }

            if best_dist < 0.05_f32 {
                selected = best_idx;
                move_curve_point(&mut state.spline_points, selected, norm_x, norm_y);
                curve_changed = true;
            }
        }
    } else if response.clicked() {
        if let Some(ptr) = response.interact_pointer_pos() {
            let norm_x =
                ((ptr.x - canvas_rect.left()) / canvas_rect.width()).clamp(0.0_f32, 1.0_f32);
            let norm_y =
                ((canvas_rect.bottom() - ptr.y) / canvas_rect.height()).clamp(0.0_f32, 1.0_f32);

            if let Some(i) = state
                .spline_points
                .iter()
                .position(|&(px, py)| (px - norm_x).hypot(py - norm_y) < 0.08)
            {
                selected = i;
            } else if state.spline_points.len() < 8
                && state
                    .spline_points
                    .iter()
                    .all(|&(px, _)| (px - norm_x).abs() >= 0.02)
            {
                selected = state.spline_points.partition_point(|p| p.0 < norm_x);
                state.spline_points.insert(selected, (norm_x, norm_y));
                curve_changed = true;
            }
        }
    }

    ui.data_mut(|d| d.insert_temp(point_id, selected));
    if curve_changed {
        let curve = build_exposure_curve(&state.spline_points, 0, ISO_LIST[state.iso_index]);
        let _ = ctrl.set_exposure_curve(&curve);
    }

    // Draw spline curve
    let mut prev_pt = None;
    for step in 0..=80 {
        let t = step as f32 / 80.0_f32;
        let val = evaluate_spline(&state.spline_points, t).clamp(0.0_f32, 1.0_f32);
        let pt = Pos2::new(
            canvas_rect.left() + t * canvas_rect.width(),
            canvas_rect.bottom() - val * canvas_rect.height(),
        );
        if let Some(prev) = prev_pt {
            painter.line_segment([prev, pt], Stroke::new(2.0_f32, theme.brand_green));
        }
        prev_pt = Some(pt);
    }

    // Draw control point circles
    for (i, &(px, py)) in state.spline_points.iter().enumerate() {
        let pt = Pos2::new(
            canvas_rect.left() + px * canvas_rect.width(),
            canvas_rect.bottom() - py * canvas_rect.height(),
        );
        painter.circle_filled(
            pt,
            5.0,
            if response.has_focus() && i == selected {
                theme.brand_green
            } else {
                theme.bg04
            },
        );
        painter.circle_stroke(pt, 5.0_f32, Stroke::new(1.5_f32, theme.brand_green));
    }
}
