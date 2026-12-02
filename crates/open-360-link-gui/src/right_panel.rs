use egui::{
    Align, Align2, Color32, Context, FontId, Layout, Pos2, Rect, RichText, Rounding, ScrollArea,
    Sense, Stroke, TextEdit, Ui, Vec2,
};
use open_360_link_protocol::{
    AudioCaptureMode, CameraModel, ExposureCurve, FilterMode, Gesture, HostPtzInfo, ImageOperation,
    Insta360CameraController, PowerLineFrequency, TrackSpeed, UvcControlTransport,
};

use crate::presets::{PresetAction, PresetAvailability, PtzPresets};
use crate::state::{
    CameraAppState, ColorPresetSlot, RightSidebarTab, ISO_LIST, SHUTTER_DENOM_LIST,
};
use crate::theme::{ins_section_header, InsTheme};
use crate::video_engine::VideoPreviewEngine;

fn section(ui: &mut Ui, theme: &InsTheme, body: impl FnOnce(&mut Ui)) {
    egui::Frame::none()
        .inner_margin(egui::Margin::symmetric(
            2.0,
            ui.spacing().item_spacing.y.min(4.0),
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
    ui.horizontal(|ui| {
        ui.set_min_height(32.0);
        ui.label(RichText::new(title).size(14.0).strong().color(theme.text01));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.add(egui::Button::new(action).min_size(Vec2::new(54.0, 30.0)))
                .on_hover_text(hint)
                .clicked()
        })
        .inner
    })
    .inner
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
            egui::WidgetInfo::selected(egui::WidgetType::Checkbox, resp.enabled(), *value, label)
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
            .rect_stroke(track, 9.0, Stroke::new(1.0_f32, edge));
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

/// Framing, image and device controls for the selected camera.
pub fn render_right_settings_panel<T: UvcControlTransport>(
    ui: &mut Ui,
    ctx: &Context,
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
            ins_section_header(ui, "Camera controls", theme, None);
            ui.label("Connect a camera to adjust framing, image and device settings.");
        });
        return;
    }

    egui::Frame::none()
        .fill(theme.bg03)
        .rounding(8.0)
        .inner_margin(3.0)
        .show(ui, |ui| {
            let tabs = [
                (RightSidebarTab::View, "Framing"),
                (RightSidebarTab::Effects, "Image"),
                (RightSidebarTab::More, "Device"),
            ];
            ui.spacing_mut().item_spacing.x = 2.0;
            ui.columns(tabs.len(), |columns| {
                for (column, (tab, label)) in columns.iter_mut().zip(tabs) {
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
                        .rounding(6.0);
                    let response = column
                        .add_sized([column.available_width(), 32.0], button.selected(current));
                    if response.has_focus() {
                        column.painter().rect_stroke(
                            response.rect,
                            6.0,
                            Stroke::new(1.5_f32, theme.brand_text),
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
        foreground_color: true,
        bar_width: 4.0,
        ..egui::style::ScrollStyle::solid()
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
                    render_effects_tab(ui, ctx, state, ctrl, video, preset_preview_available, theme)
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
    let can_move = state.video_mode == open_360_link_protocol::VideoMode::Normal
        && !state.ready_auto_track
        && state.last_ptz_cmd == (0, 0, 0, 0)
        && state.pending_ptz_restore.is_none();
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
        ui.add_space(10.0);
    }

    // ------------------------------------------------------------------------
    // Card 1: `View Adjustment`
    // ------------------------------------------------------------------------
    section(ui, theme, |ui| {
        let gimbal = ctrl.capabilities().support_ptz_drag;
        let title = if gimbal {
            "Pan, tilt & zoom"
        } else {
            "Crop & zoom"
        };
        if reset_heading(
            ui,
            title,
            "Reset view",
            "Center framing and return to 1x zoom",
            theme,
        ) {
            state.pan_deg = 0.0_f32;
            state.tilt_deg = 0.0_f32;
            state.zoom_x = 1.0_f32;
            state.host_ptz_x = 0.5_f32;
            state.host_ptz_y = 0.5_f32;
            if gimbal {
                let _ = ctrl.reset_gimbal();
            }
            state.apply_manual_zoom(ctrl);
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
        ui.add_space(10.0);
    }

    // ------------------------------------------------------------------------
    // Card 2: `Tracking Settings` / `Framing Settings`
    // ------------------------------------------------------------------------
    if !ctrl.capabilities().support_track_speed
        && !ctrl.capabilities().support_area_track
        && ctrl.model() != CameraModel::Link
    {
        return;
    }
    section(ui, theme, |ui| {
        let title = if ctrl.capabilities().support_ptz_drag {
            "Tracking"
        } else {
            "Auto framing"
        };
        ins_section_header(ui, title, theme, None);

        ui.add_space(6.0_f32);

        // Pause-Track Area row
        if ctrl.capabilities().support_area_track {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Tracking exclusion area")
                        .size(13.0_f32)
                        .color(theme.text01),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let btn_text = if state.show_pause_track_overlay {
                        "Done"
                    } else {
                        "Set"
                    };
                    let btn_color = if state.show_pause_track_overlay {
                        theme.brand_green
                    } else {
                        theme.text01
                    };
                    if ui
                        .button(RichText::new(btn_text).size(12.0_f32).color(btn_color))
                        .clicked()
                    {
                        state.show_pause_track_overlay = !state.show_pause_track_overlay;
                        if state.show_pause_track_overlay {
                            let _ = ctrl.enter_track_forbidden_area_setting();
                        } else {
                            let _ = ctrl.exit_track_forbidden_area_setting();
                        }
                    }
                });
            });
            ui.add_space(6.0_f32);
        }

        // Tracking Speed row
        if ctrl.capabilities().support_track_speed {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Tracking speed")
                        .size(13.0_f32)
                        .color(theme.text01),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let cur_label = match state.track_speed {
                        TrackSpeed::Fast => "Quick",
                        TrackSpeed::Normal => "Normal",
                        TrackSpeed::Slow => "Slow",
                    };
                    egui::ComboBox::from_id_salt("tracking_speed_combo")
                        .selected_text(cur_label)
                        .show_ui(ui, |ui| {
                            if ui
                                .selectable_value(&mut state.track_speed, TrackSpeed::Fast, "Quick")
                                .clicked()
                            {
                                let _ = ctrl.set_track_speed(TrackSpeed::Fast);
                            }
                            if ui
                                .selectable_value(
                                    &mut state.track_speed,
                                    TrackSpeed::Normal,
                                    "Normal",
                                )
                                .clicked()
                            {
                                let _ = ctrl.set_track_speed(TrackSpeed::Normal);
                            }
                            if ui
                                .selectable_value(&mut state.track_speed, TrackSpeed::Slow, "Slow")
                                .clicked()
                            {
                                let _ = ctrl.set_track_speed(TrackSpeed::Slow);
                            }
                        });
                });
            });
            ui.add_space(6.0_f32);
        }

        // Touch Key AI Tracking switch row (Link 1 only)
        if ctrl.model() == CameraModel::Link {
            if setting_toggle(
                ui,
                "Tap camera to track",
                Some("Tap the camera touch key to toggle tracking."),
                &mut state.enable_single_tap_tracking,
                true,
                theme,
            ) {
                let _ = ctrl.set_single_tap_tracking_enabled(state.enable_single_tap_tracking);
            }
        }
    });
}

// ============================================================================
// Tab 2: `RightSidebarTab::Effects` (`ImageAdjust.qml`)
// ============================================================================
fn render_effects_tab<T: UvcControlTransport>(
    ui: &mut Ui,
    ctx: &Context,
    state: &mut CameraAppState,
    ctrl: &mut Insta360CameraController<T>,
    video: &VideoPreviewEngine,
    preview_available: bool,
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
            "Image adjustments",
            "Reset image",
            "Reset color settings",
            theme,
        ) {
            state.auto_exposure = true;
            state.ev_compensation = 0.0_f32;
            state.auto_focus = true;
            state.auto_white_balance = true;
            state.wb_kelvin = 5000;
            state.brightness = 50;
            state.contrast = 50;
            state.saturation = 50;
            state.sharpness = 50;
            state.hdr_enabled = false;
            state.spline_points = vec![
                (0.0_f32, 0.0_f32),
                (0.33_f32, 0.33_f32),
                (0.67_f32, 0.67_f32),
                (1.0_f32, 1.0_f32),
            ];

            let _ = ctrl.set_auto_exposure(true);
            let _ = ctrl.set_exposure_compensation(0.0_f32);
            let _ = ctrl.set_auto_focus(true);
            let _ = ctrl.set_auto_white_balance(true);
            let _ = ctrl.set_white_balance_temperature(5000);
            let _ = ctrl.set_brightness(50);
            let _ = ctrl.set_contrast(50);
            let _ = ctrl.set_saturation(50);
            let _ = ctrl.set_sharpness(50);
            let _ = ctrl.set_hdr(false);
            let curve = build_exposure_curve(&state.spline_points, 1, 100);
            let _ = ctrl.set_exposure_curve(&curve);
        }

        ui.add_space(6.0_f32);

        // Exposure switch row
        if setting_toggle(
            ui,
            "Auto exposure",
            Some("Disable HDR to change exposure."),
            &mut state.auto_exposure,
            !state.hdr_enabled,
            theme,
        ) {
            let _ = ctrl.set_auto_exposure(state.auto_exposure);
        }

        if state.auto_exposure {
            if setting_slider(
                ui,
                "Exposure compensation",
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
                "Shutter",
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
        if setting_toggle(ui, "Autofocus", None, &mut state.auto_focus, true, theme) {
            let _ = ctrl.set_auto_focus(state.auto_focus);
        }
        if !state.auto_focus {
            if setting_slider(
                ui,
                "Focus",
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
            "Auto white balance",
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
                "Temperature",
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
            if setting_slider(
                ui,
                "Brightness",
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
                "Contrast",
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
                "Saturation",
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
                "Sharpness",
                &mut state.sharpness,
                0..=100,
                1.0,
                |v| format!("{v}%"),
                true,
                theme,
            ) {
                let _ = ctrl.set_sharpness(state.sharpness);
            }

            if setting_toggle(
                ui,
                "HDR",
                Some("Currently not supported at 4K 50/60fps"),
                &mut state.hdr_enabled,
                true,
                theme,
            ) {
                let _ = ctrl.set_hdr(state.hdr_enabled);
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
                    RichText::new("Anti-flicker")
                        .size(13.0_f32)
                        .color(theme.text01),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let cur_label = match state.anti_flicker {
                        PowerLineFrequency::Auto => "Auto",
                        PowerLineFrequency::Hz50 => "50Hz",
                        PowerLineFrequency::Hz60 => "60Hz",
                        PowerLineFrequency::Disabled => "Off",
                    };
                    egui::ComboBox::from_id_salt("anti_flicker_combo")
                        .selected_text(cur_label)
                        .show_ui(ui, |ui| {
                            if ui
                                .selectable_value(
                                    &mut state.anti_flicker,
                                    PowerLineFrequency::Auto,
                                    "Auto",
                                )
                                .clicked()
                            {
                                let _ = ctrl.set_power_line_frequency(PowerLineFrequency::Auto);
                            }
                            if ui
                                .selectable_value(
                                    &mut state.anti_flicker,
                                    PowerLineFrequency::Hz50,
                                    "50Hz",
                                )
                                .clicked()
                            {
                                let _ = ctrl.set_power_line_frequency(PowerLineFrequency::Hz50);
                            }
                            if ui
                                .selectable_value(
                                    &mut state.anti_flicker,
                                    PowerLineFrequency::Hz60,
                                    "60Hz",
                                )
                                .clicked()
                            {
                                let _ = ctrl.set_power_line_frequency(PowerLineFrequency::Hz60);
                            }
                        });
                });
            });

            if ctrl.model() == CameraModel::Link {
                if setting_toggle(
                    ui,
                    "Remember startup settings",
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
                    "Fewer adjustments"
                } else {
                    "More adjustments"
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

    if ctrl.capabilities().support_image_template {
        ui.add_space(10.0);
        section(ui, theme, |ui| {
            render_color_presets(ui, ctx, state, ctrl, video, preview_available, theme);
        });
    }

    // Card 3: `Makeup` (`ImageBeauty.qml`)
    // ------------------------------------------------------------------------
    ui.add_space(10.0_f32);
    section(ui, theme, |ui| {
        setting_toggle(
            ui,
            "Skin retouching",
            None,
            &mut state.makeup_enabled,
            true,
            theme,
        );
        if state.makeup_enabled {
            ui.add_space(6.0_f32);
            setting_slider(
                ui,
                "Intensity",
                &mut state.makeup_intensity,
                0..=100,
                1.0,
                |v| format!("{v}%"),
                true,
                theme,
            );
        }
    });

    // ------------------------------------------------------------------------
    // Card 4: `Filter` (`ImageFilter.qml`)
    // ------------------------------------------------------------------------
    ui.add_space(10.0_f32);
    section(ui, theme, |ui| {
        ins_section_header(ui, "Filter", theme, None);
        ui.add_space(6.0_f32);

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

        let current = FILTERS.iter().find(|(mode, _)| state.filter_mode == *mode);
        egui::ComboBox::from_id_salt("image_filter")
            .width(ui.available_width())
            .selected_text(current.map_or("None", |(_, label)| *label))
            .show_ui(ui, |ui| {
                for (mode, label) in FILTERS {
                    if ui
                        .selectable_value(&mut state.filter_mode, mode, label)
                        .changed()
                    {
                        let _ = ctrl.set_filter(mode);
                    }
                }
            });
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
            "Gesture controls",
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
                "Toggle tracking with palm"
            } else {
                "Toggle framing with palm"
            };
            if setting_toggle(
                ui,
                tracking_label,
                Some("Show an open palm to toggle tracking."),
                &mut state.use_gesture_palm,
                state.enable_all_gestures,
                theme,
            ) {
                let _ = ctrl.set_gesture_enabled(Gesture::Palm, state.use_gesture_palm);
            }

            if setting_toggle(
                ui,
                "Open whiteboard with V",
                Some("Show a V sign to toggle Whiteboard mode."),
                &mut state.use_gesture_v,
                state.enable_all_gestures,
                theme,
            ) {
                let _ = ctrl.set_gesture_enabled(Gesture::VShape, state.use_gesture_v);
            }

            if setting_toggle(
                ui,
                "Zoom with L shape",
                Some("Make an L shape to control zoom."),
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
        ins_section_header(ui, "Audio", theme, None);
        ui.add_space(6.0_f32);

        if ctrl.capabilities().support_audio_capture_mode {
            let mut modes = vec![
                (AudioCaptureMode::VoiceFocus, "Voice focus"),
                (AudioCaptureMode::VoiceSuppression, "Voice suppression"),
                (AudioCaptureMode::MusicBalance, "Music balance"),
            ];
            if ctrl.capabilities().support_sound_wall {
                modes.push((AudioCaptureMode::SoundWall, "Sound wall"));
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
            "Noise reduction",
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
        ins_section_header(ui, "Orientation", theme, None);
        ui.add_space(6.0_f32);

        if setting_toggle(
            ui,
            "Mirror horizontally",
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
                "Mirror vertically",
                None,
                &mut state.vertical_mirror,
                true,
                theme,
            ) {
                let _ = ctrl.set_vertical_mirror(state.vertical_mirror);
            }
        }

        if ctrl.capabilities().support_smart_adjustment {
            if setting_toggle(ui, "Smart adjustment",
                Some("Automatically search for your head within a small range and adjust to the optimal angle."),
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
                "Level horizon",
                Some("Keep the horizon level automatically."),
                &mut state.horizontal_correction,
                enabled,
                theme,
            ) {
                let _ = ctrl.set_horizontal_correction(state.horizontal_correction);
            }
        }

        if ctrl.capabilities().support_roll_adjustment {
            if setting_slider(
                ui,
                "Horizon angle",
                &mut state.roll_deg,
                -1.0..=1.0,
                0.1,
                |v| format!("{v:.1}°"),
                true,
                theme,
            ) {
                let _ = ctrl.set_roll((state.roll_deg * 10.0_f32) as i16);
            }
        }
    });

    ui.add_space(10.0_f32);

    // ------------------------------------------------------------------------
    // Card 4: `Compatibility Settings`
    // ------------------------------------------------------------------------
    section(ui, theme, |ui| {
        ins_section_header(ui, "Video formats", theme, None);
        ui.add_space(6.0_f32);

        if setting_toggle(
            ui,
            "Portrait & 60 fps",
            Some("Unlock 60fps high frame rate and 9:16 portrait resolution in UVC."),
            &mut state.vertical_resolution_mode,
            !state.is_recording,
            theme,
        ) {
            let _ = ctrl.set_vertical_screen(state.vertical_resolution_mode);
            if !state.vertical_resolution_mode
                && (state.format_preset.is_vertical() || state.format_preset.fps() > 30)
            {
                state.format_preset = crate::state::VideoFormatPreset::Fhd1080p30;
            }
        }

        if state.vertical_resolution_mode && ctrl.model() == CameraModel::Link {
            if setting_toggle(
                ui,
                "Lock vertical shot",
                Some("Lock gimbal at 90° in vertical shooting mode."),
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
                "Allow 360p",
                Some("Allow 360p resolution selection."),
                &mut state.low_resolution_mode,
                !state.is_recording,
                theme,
            ) {
                let _ = ctrl.set_low_resolution(state.low_resolution_mode);
                if state.low_resolution_mode {
                    state.format_preset = crate::state::VideoFormatPreset::Sd360p30;
                } else {
                    state.format_preset = crate::state::VideoFormatPreset::Fhd1080p30;
                }
            }
        }
    });

    ui.add_space(10.0_f32);

    // ------------------------------------------------------------------------
    // Card 5: `Device Info & Factory Reset`
    // ------------------------------------------------------------------------
    section(ui, theme, |ui| {
        ins_section_header(ui, "Device information", theme, None);
        ui.add_space(6.0_f32);

        ui.horizontal(|ui| {
            ui.label(
                RichText::new("Firmware version")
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
                RichText::new("Serial number")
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
                .button(
                    RichText::new("Factory reset")
                        .size(13.0_f32)
                        .color(theme.text02),
                )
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

fn render_joystick_pad<T: UvcControlTransport>(
    ui: &mut Ui,
    state: &mut CameraAppState,
    ctrl: &mut Insta360CameraController<T>,
    size: f32,
    theme: &InsTheme,
) {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(size), Sense::click_and_drag());
    let response =
        response.on_hover_text("Drag to pan and tilt, or focus the pad and use the arrow keys.");
    response.widget_info(|| {
        egui::WidgetInfo::labeled(
            egui::WidgetType::Button,
            true,
            "Pan and tilt with arrow keys",
        )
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
    if drag {
        if let Some(pos) = response.interact_pointer_pos() {
            response.request_focus();
            let offset = pos - center;
            knob += offset.normalized() * offset.length().min(35.0 * scale);
            let velocity = |axis: f32| -> (u8, i8) {
                if axis.abs() < 8.0 {
                    return (0, 0);
                }
                let speed = (1.0 + 6.0 * ((axis.abs() - 8.0) / 30.0).min(1.0)).round() as u8;
                (speed, axis.signum() as i8)
            };
            let (ps, pd) = velocity(offset.x);
            let (ts, td) = velocity(offset.y);
            let cmd = (ps, pd, ts, td);
            state.joystick_dragging = true;
            let can_send = state
                .last_ptz_send_time
                .is_none_or(|t| t.elapsed().as_millis() >= 70);
            if cmd != state.last_ptz_cmd && (can_send || cmd == (0, 0, 0, 0)) {
                state.ptz_presets.cancel_recall();
                state.nudge_stop_at = None;
                let _ = ctrl.set_pantilt_relative_ext(ps, pd, ts, td);
                state.last_ptz_cmd = cmd;
                state.last_ptz_send_time = Some(std::time::Instant::now());
            }
        }
    } else if state.joystick_dragging {
        state.joystick_dragging = false;
        if state.last_ptz_cmd != (0, 0, 0, 0) {
            let _ = ctrl.stop_pantilt_relative();
            state.last_ptz_cmd = (0, 0, 0, 0);
            if let Ok((pan, tilt)) = ctrl.get_pantilt_absolute() {
                state.pan_deg = pan as f32 / 3600.0;
                state.tilt_deg = tilt as f32 / 3600.0;
            }
        }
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
            let cmd = (
                if step.x == 0.0 { 0 } else { 4 },
                step.x as i8,
                if step.y == 0.0 { 0 } else { 4 },
                step.y as i8,
            );
            state.ptz_presets.cancel_recall();
            let _ = ctrl.set_pantilt_relative_ext(cmd.0, cmd.1, cmd.2, cmd.3);
            state.last_ptz_cmd = cmd;
            let duration = std::time::Duration::from_millis(120);
            state.nudge_stop_at = Some(std::time::Instant::now() + duration);
            ui.ctx().request_repaint_after(duration);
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
    let response =
        response.on_hover_text("Zoom in, then drag or use the arrow keys to move the crop.");
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, true, "Move crop with arrow keys")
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
    painter.rect_stroke(rect, 8.0, Stroke::new(1.0_f32, edge));

    if state.zoom_x <= 1.01 {
        painter.text(
            rect.center(),
            Align2::CENTER_CENTER,
            "Full frame",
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
            Rounding::same(4.0_f32),
            Color32::from_rgba_premultiplied(0, 208, 120, 25),
        );
        painter.rect_stroke(
            crop_rect,
            Rounding::same(4.0_f32),
            Stroke::new(1.5_f32, theme.brand_green),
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
        Vec2::new(50.0, if compact { 96.0 } else { 114.0 }),
        Sense::hover(),
    );
    ui.painter().rect_filled(rect, 25.0, theme.bg03);
    ui.painter()
        .rect_stroke(rect, 25.0, Stroke::new(1.0_f32, theme.border02));
    let mut controls = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(rect.shrink(4.0))
            .layout(Layout::top_down(Align::Center)),
    );
    controls.spacing_mut().item_spacing.y = 0.0;
    for (delta, symbol, hint) in [(0.1, "+", "Zoom in"), (-0.1, "-", "Zoom out")] {
        if delta < 0.0 {
            let (value, _) = controls.allocate_exact_size(
                Vec2::new(42.0, if compact { 24.0 } else { 38.0 }),
                Sense::hover(),
            );
            controls.painter().text(
                value.center(),
                Align2::CENTER_CENTER,
                format!("{:.1}x", state.zoom_x),
                FontId::proportional(14.0),
                theme.text01,
            );
        }
        let next = (state.zoom_x + delta).clamp(1.0, 4.0);
        let button = egui::Button::new(RichText::new(symbol).size(20.0))
            .frame(false)
            .min_size(Vec2::new(40.0, if compact { 32.0 } else { 34.0 }));
        let response = controls
            .add_enabled(next != state.zoom_x, button)
            .on_hover_text(hint);
        response.widget_info(|| {
            egui::WidgetInfo::labeled(egui::WidgetType::Button, response.enabled(), hint)
        });
        if response.clicked() {
            state.zoom_x = next;
            state.apply_manual_zoom(ctrl);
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
    let caption_height = if compact { 18.0 } else { 28.0 };
    let (rect, response) = ui.allocate_exact_size(
        Vec2::new(width, image_height + caption_height),
        Sense::click(),
    );
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::Button, ui.is_enabled(), selected, name)
    });
    let image_rect = Rect::from_min_size(rect.min, Vec2::new(width, image_height));
    let painter = ui.painter();
    painter.rect_filled(rect, 7.0, theme.bg03);
    if let Some(texture) = texture {
        let rounding = Rounding {
            nw: 7.0,
            ne: 7.0,
            sw: 0.0,
            se: 0.0,
        };
        egui::Image::new((texture, image_rect.size()))
            .rounding(rounding)
            .paint_at(ui, image_rect);
    } else {
        let mut center = image_rect.center();
        if !compact {
            let mark = Rect::from_center_size(center - Vec2::new(0.0, 9.0), Vec2::new(26.0, 17.0));
            let stroke = Stroke::new(1.3_f32, theme.text03);
            painter.rect_stroke(mark, 3.0, stroke);
            let tip = mark.center() + Vec2::new(-1.0, 2.5);
            painter.line_segment([tip - Vec2::new(3.0, 3.0), tip], stroke);
            painter.line_segment([tip, tip + Vec2::new(6.0, -6.0)], stroke);
            center.y += 12.0;
        }
        painter.text(
            center,
            Align2::CENTER_CENTER,
            "Saved",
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
        (width - if compact { 10.0 } else { 37.0 }).max(12.0),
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
    painter.rect_stroke(rect, 7.0, edge);
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn preset_card_menu(ui: &mut Ui, card: Rect, name: &str, contents: impl FnOnce(&mut Ui)) {
    let rect = Rect::from_min_max(card.right_bottom() - Vec2::new(28.0, 28.0), card.max);
    let mut menu = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(rect)
            .layout(Layout::left_to_right(Align::Center)),
    );
    menu.spacing_mut().button_padding = Vec2::ZERO;
    let button = egui::Button::new("...").frame(false).min_size(rect.size());
    let response = egui::menu::menu_custom_button(&mut menu, button, contents).response;
    let hint = format!("Options for {name}");
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, &hint));
    response.on_hover_text(hint);
}

/// The primary action uses the first free slot. The Slots menu also exposes
/// every free hardware slot, including gaps left by another controller.
fn position_menu(ui: &mut Ui, presets: &mut PtzPresets, slot: usize, name: &str) {
    if ui
        .add_enabled(presets.can_rename(), egui::Button::new("Rename"))
        .clicked()
    {
        presets.rename = Some((slot, name.to_owned()));
        presets.confirm_delete = None;
        ui.close_menu();
    }
    if ui
        .add_enabled(presets.can_edit_slots(), egui::Button::new("Delete"))
        .clicked()
    {
        presets.confirm_delete = Some(slot);
        presets.rename = None;
        ui.close_menu();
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
        ins_section_header(ui, "Position presets", theme, None);
        ui.label("This camera has no hardware gimbal.");
        return None;
    }
    let first_free = (0..presets.slot_count()).find(|&slot| !presets.occupied(slot));
    let can_save = can_move && presets.can_edit_slots() && presets.camera_error.is_none();
    let mut action = None;
    // Leave room for both actions on narrow camera sidebars.
    let title = if ui.available_width() < 260.0 {
        "Presets"
    } else {
        "Position presets"
    };
    ui.horizontal(|ui| {
        ui.set_min_height(32.0);
        ui.label(RichText::new(title).strong().size(14.0).color(theme.text01));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            ui.spacing_mut().button_padding.x = 5.0;
            let manage = egui::menu::menu_custom_button(
                ui,
                egui::Button::new("...")
                    .frame(false)
                    .min_size(Vec2::new(26.0, 30.0)),
                |ui| {
                    if ui.button("Refresh slots").clicked() {
                        presets.retry(ctrl);
                        ui.close_menu();
                    }
                    if first_free.is_some() {
                        ui.separator();
                    }
                    for slot in 0..presets.slot_count() {
                        if presets.occupied(slot) {
                            let name = presets.name(slot);
                            ui.menu_button(&name, |ui| position_menu(ui, presets, slot, &name));
                            continue;
                        }
                        if ui
                            .add_enabled(
                                can_save,
                                egui::Button::new(format!("Save to slot {}", slot + 1)),
                            )
                            .clicked()
                        {
                            action = Some((slot, PresetAction::Save(None)));
                            ui.close_menu();
                        }
                    }
                },
            );
            manage.response.widget_info(|| {
                egui::WidgetInfo::labeled(egui::WidgetType::Button, true, "Manage positions")
            });
            manage.response.on_hover_text("Manage positions");
            if let Some(slot) = first_free {
                if ui
                    .add_enabled(
                        can_save,
                        egui::Button::new("Add position").min_size(Vec2::new(75.0, 30.0)),
                    )
                    .on_hover_text(format!("Save the current position in slot {}", slot + 1))
                    .on_disabled_hover_text("Finish tracking or moving the gimbal before saving.")
                    .clicked()
                {
                    action = Some((slot, PresetAction::Save(None)));
                }
            } else if presets.slot_count() > 0 {
                ui.label(
                    RichText::new(format!(
                        "{} of {} saved",
                        presets.slot_count(),
                        presets.slot_count()
                    ))
                    .size(12.0)
                    .color(theme.text02),
                );
            }
        });
    });
    if let Some(err) = &presets.camera_error {
        ui.colored_label(theme.error, err);
        return None;
    }
    if presets.slot_count() == 0 {
        ui.label("This camera did not report any preset slots.");
        return None;
    }
    if let Some(err) = &presets.storage_error {
        ui.colored_label(theme.error, err);
    } else if !presets.can_rename() {
        ui.label("Camera serial unavailable. Names and thumbnails cannot be saved.");
    }

    let occupied: Vec<_> = (0..presets.slot_count())
        .filter(|&slot| presets.occupied(slot))
        .collect();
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
        ui.label(RichText::new("No saved positions yet.").color(theme.text02));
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
                        .on_hover_text(format!("Recall {name}"))
                        .on_disabled_hover_text(
                            "Switch to Normal mode and stop moving the gimbal.",
                        );
                    if card.clicked() {
                        action = Some((slot, PresetAction::Recall));
                    }
                    if !compact {
                        preset_card_menu(ui, card.rect, &name, |ui| {
                            position_menu(ui, presets, slot, &name)
                        });
                    }
                });
            }
        });
    }
    if presets.uses_local_positions() && (!compact || occupied.is_empty()) {
        ui.label(
            RichText::new("Saved on this computer for this camera.")
                .size(12.0)
                .color(theme.text02),
        );
    }
    if presets
        .rename
        .as_ref()
        .is_some_and(|(slot, _)| !presets.occupied(*slot))
    {
        presets.rename = None;
    }
    if presets
        .confirm_delete
        .is_some_and(|slot| !presets.occupied(slot))
    {
        presets.confirm_delete = None;
    }
    if let Some((slot, name)) = &mut presets.rename {
        ui.add_space(6.0);
        let cancel = ui
            .horizontal(|ui| {
                let input = ui.add(
                    TextEdit::singleline(name)
                        .desired_width((ui.available_width() - 122.0).max(60.0))
                        .char_limit(64),
                );
                let enter =
                    input.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
                if (ui.button("Rename").clicked() || enter) && !name.trim().is_empty() {
                    action = Some((*slot, PresetAction::Rename(name.clone())));
                }
                ui.button("Cancel").clicked()
            })
            .inner;
        if cancel {
            presets.rename = None;
        }
    }
    if let Some(slot) = presets.confirm_delete {
        ui.add_space(6.0);
        ui.label(format!("Delete {}?", presets.name(slot)));
        ui.horizontal(|ui| {
            if ui.button("Delete preset").clicked() {
                action = Some((slot, PresetAction::Delete));
            }
            if ui.button("Cancel").clicked() {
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
            RichText::new("Exposure curve")
                .size(13.0_f32)
                .color(theme.text01),
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if ui
                .button(RichText::new("Remove").size(14.0_f32).color(theme.text02))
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
                .button(RichText::new("Reset").size(14.0_f32).color(theme.text02))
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
    let response = response.on_hover_text("Left/right selects a point. Up/down adjusts exposure. Shift+left/right moves the point. Enter adds a midpoint.");
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Other, true, "Exposure curve editor")
    });
    let point_id = response.id.with("selected");
    let mut selected = ui
        .data(|d| d.get_temp::<usize>(point_id))
        .unwrap_or(0)
        .min(state.spline_points.len() - 1);
    let painter = ui.painter();

    painter.rect_filled(canvas_rect, Rounding::same(8.0_f32), theme.bg03);
    painter.rect_stroke(
        canvas_rect,
        Rounding::same(8.0_f32),
        Stroke::new(1.0_f32, theme.border02),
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

fn read_color_preset(
    id: i8,
    name: String,
    state: &CameraAppState,
    video: &VideoPreviewEngine,
    preview_available: bool,
) -> ColorPresetSlot {
    ColorPresetSlot {
        id,
        name,
        saved: true,
        brightness: state.brightness,
        contrast: state.contrast,
        saturation: state.saturation,
        sharpness: state.sharpness,
        wb_auto: state.auto_white_balance,
        wb_kelvin: state.wb_kelvin,
        auto_exposure: state.auto_exposure,
        ev_comp: state.ev_compensation,
        iso: ISO_LIST[state.iso_index],
        shutter: SHUTTER_DENOM_LIST[state.shutter_index],
        hdr: state.hdr_enabled,
        thumbnail: None,
        raw_thumb: if preview_available {
            video.latest_thumbnail()
        } else {
            None
        },
        renaming: false,
    }
}

fn render_color_presets<T: UvcControlTransport>(
    ui: &mut Ui,
    ctx: &Context,
    state: &mut CameraAppState,
    ctrl: &mut Insta360CameraController<T>,
    video: &VideoPreviewEngine,
    preview_available: bool,
    theme: &InsTheme,
) {
    // Names, image settings and thumbnails captured in this session belong to one camera.
    // The device mask below remains authoritative when choosing a new slot.
    let camera = ctrl.camera_info();
    let source = egui::Id::new((
        "color_presets_for",
        &camera.unique_id,
        camera.product_id,
        &state.device_info.serial_number,
    ));
    let active_source = egui::Id::new("active_color_preset_camera");
    ctx.data_mut(|data| {
        let previous = data.get_temp::<egui::Id>(active_source);
        if previous == Some(source) {
            return;
        }
        if let Some(previous) = previous {
            data.insert_temp(
                previous,
                (
                    std::mem::take(&mut state.color_presets),
                    state.active_color_preset_id.take(),
                ),
            );
        }
        (state.color_presets, state.active_color_preset_id) = data
            .remove_temp::<(Vec<ColorPresetSlot>, Option<i8>)>(source)
            .unwrap_or_default();
        data.insert_temp(active_source, source);
    });

    ui.horizontal(|ui| {
        ui.set_min_height(32.0);
        ui.label(
            RichText::new("Camera color templates")
                .size(14.0)
                .strong()
                .color(theme.text01),
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if ui
                .button("Save")
                .on_hover_text("Save the current image settings")
                .clicked()
            {
                let info = match ctrl.get_image_template_info() {
                    Ok(info) => info,
                    Err(err) => {
                        state.show_toast(err.to_string(), true);
                        return;
                    }
                };
                let limit = info.max_templates.min(64);
                let free = (0..limit).find(|id| info.bitmask & (1u64 << id) == 0);
                if let Some(id) = free {
                    let id = id as i8;
                    match ctrl.set_image_template(id, ImageOperation::SaveOrUpdate) {
                        Ok(()) => {
                            let saved = read_color_preset(
                                id,
                                format!("Color {}", id + 1),
                                state,
                                video,
                                preview_available,
                            );
                            state.color_presets.retain(|p| p.id != id);
                            state.color_presets.push(saved);
                            state.active_color_preset_id = Some(id);
                        }
                        Err(err) => state.show_toast(err.to_string(), true),
                    }
                } else {
                    state.show_toast("The camera has no free color preset slots.", true);
                }
            }
        });
    });

    let mut apply = None;
    let mut update = None;
    let mut delete = None;
    let width = ((ui.available_width() - 8.0) / 2.0).floor();
    let mut saved: Vec<_> = state
        .color_presets
        .iter_mut()
        .filter(|slot| slot.saved)
        .collect();
    if saved.is_empty() {
        ui.label(
            RichText::new("Save your current image settings as a preset.").color(theme.text02),
        );
    }
    for row in saved.chunks_mut(2) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            for slot in row {
                ui.push_id(slot.id, |ui| {
                    if slot.thumbnail.is_none() {
                        slot.thumbnail = slot.raw_thumb.as_ref().map(|img| {
                            ctx.load_texture(
                                format!("color_preset_{}", slot.id),
                                img.clone(),
                                egui::TextureOptions::LINEAR,
                            )
                        });
                    }
                    let card = preset_card(
                        ui,
                        width,
                        &slot.name,
                        slot.thumbnail.as_ref().map(|t| t.id()),
                        Some(slot.id) == state.active_color_preset_id,
                        false,
                        theme,
                    );
                    if card.clicked() {
                        apply = Some(slot.id);
                    }
                    let name = slot.name.clone();
                    preset_card_menu(ui, card.rect, &name, |ui| {
                        if ui.button("Update").clicked() {
                            update = Some(slot.id);
                            ui.close_menu();
                        }
                        if ui.button("Rename").clicked() {
                            slot.renaming = true;
                            ui.close_menu();
                        }
                        if ui.button("Delete").clicked() {
                            delete = Some(slot.id);
                            ui.close_menu();
                        }
                    });
                });
            }
        });
    }
    for slot in state.color_presets.iter_mut().filter(|s| s.renaming) {
        ui.horizontal(|ui| {
            ui.add(
                TextEdit::singleline(&mut slot.name)
                    .desired_width((ui.available_width() - 75.0).max(50.0))
                    .char_limit(64),
            );
            if ui.button("Done").clicked() || ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                if slot.name.trim().is_empty() {
                    slot.name = format!("Color {}", slot.id + 1);
                }
                slot.renaming = false;
            }
        });
    }

    if let Some(id) = apply {
        match ctrl.set_image_template(id, ImageOperation::Apply) {
            Ok(()) => {
                let slot = state.color_presets.iter().find(|p| p.id == id).unwrap();
                state.active_color_preset_id = Some(id);
                state.brightness = slot.brightness;
                state.contrast = slot.contrast;
                state.saturation = slot.saturation;
                state.sharpness = slot.sharpness;
                state.auto_white_balance = slot.wb_auto;
                state.wb_kelvin = slot.wb_kelvin;
                state.auto_exposure = slot.auto_exposure;
                state.ev_compensation = slot.ev_comp;
                state.iso_index = ISO_LIST
                    .iter()
                    .position(|v| *v == slot.iso)
                    .unwrap_or(state.iso_index);
                state.shutter_index = SHUTTER_DENOM_LIST
                    .iter()
                    .position(|v| *v == slot.shutter)
                    .unwrap_or(state.shutter_index);
                state.hdr_enabled = slot.hdr;
            }
            Err(err) => state.show_toast(err.to_string(), true),
        }
    }
    if let Some(id) = update {
        match ctrl.set_image_template(id, ImageOperation::SaveOrUpdate) {
            Ok(()) => {
                let index = state.color_presets.iter().position(|p| p.id == id).unwrap();
                let name = state.color_presets[index].name.clone();
                state.color_presets[index] =
                    read_color_preset(id, name, state, video, preview_available);
            }
            Err(err) => state.show_toast(err.to_string(), true),
        }
    }
    if let Some(id) = delete {
        match ctrl.delete_image_template(id) {
            Ok(()) => {
                state.color_presets.retain(|p| p.id != id);
                if state.active_color_preset_id == Some(id) {
                    state.active_color_preset_id = None;
                }
            }
            Err(err) => state.show_toast(err.to_string(), true),
        }
    }
}
