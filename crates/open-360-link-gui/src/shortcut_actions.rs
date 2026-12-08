use crate::locale::{tr, tr_format};
use egui::Context;
use open_360_link_protocol::{VideoMode, VideoModeAuxData};
use serde::{Deserialize, Serialize};

use crate::{framing, presets::PresetAction, state::UiMode, workspace::framing_modes, Insta360App};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum ShortcutAction {
    Tracking,
    Whiteboard,
    Overhead,
    DeskView,
    GimbalUp,
    GimbalDown,
    GimbalRight,
    GimbalLeft,
    GimbalReset,
    ZoomIn,
    ZoomOut,
    SwitchUiMode,
    PresetPosition1,
    PresetPosition2,
    PresetPosition3,
    PresetPosition4,
    PresetPosition5,
    PresetPosition6,
    PresetPosition7,
    PresetPosition8,
    PresetPosition9,
    PresetPosition10,
    Device1,
    Device2,
    Device3,
    Device4,
}

impl ShortcutAction {
    pub(crate) const ALL: [Self; 26] = {
        use ShortcutAction::*;
        [
            Tracking,
            Whiteboard,
            Overhead,
            DeskView,
            GimbalUp,
            GimbalDown,
            GimbalRight,
            GimbalLeft,
            GimbalReset,
            ZoomIn,
            ZoomOut,
            SwitchUiMode,
            PresetPosition1,
            PresetPosition2,
            PresetPosition3,
            PresetPosition4,
            PresetPosition5,
            PresetPosition6,
            PresetPosition7,
            PresetPosition8,
            PresetPosition9,
            PresetPosition10,
            Device1,
            Device2,
            Device3,
            Device4,
        ]
    };

    pub(crate) fn label(self) -> &'static str {
        self.details().0
    }

    pub(crate) fn allows_repeat(self) -> bool {
        matches!(self.details().1, Operation::Nudge(..) | Operation::Zoom(_))
    }

    fn details(self) -> (&'static str, Operation) {
        use Operation::*;
        use ShortcutAction::*;
        match self {
            Tracking => (tr("AI Tracking / Auto Framing"), Track),
            Whiteboard => (tr("Whiteboard"), Mode(VideoMode::WhiteBoard)),
            Overhead => (tr("Overhead"), Mode(VideoMode::OverheadShot)),
            DeskView => (tr("DeskView"), Mode(VideoMode::DeskView)),
            GimbalUp => (tr("Tilt up"), Nudge(0, -1)),
            GimbalDown => (tr("Tilt down"), Nudge(0, 1)),
            GimbalRight => (tr("Pan right"), Nudge(1, 0)),
            GimbalLeft => (tr("Pan left"), Nudge(-1, 0)),
            GimbalReset => (tr("Reset view"), ResetView),
            ZoomIn => (tr("Zoom in"), Zoom(0.1)),
            ZoomOut => (tr("Zoom out"), Zoom(-0.1)),
            SwitchUiMode => (tr("Switch window mode"), SwitchWindow),
            PresetPosition1 => (tr("Recall position 1"), Preset(0)),
            PresetPosition2 => (tr("Recall position 2"), Preset(1)),
            PresetPosition3 => (tr("Recall position 3"), Preset(2)),
            PresetPosition4 => (tr("Recall position 4"), Preset(3)),
            PresetPosition5 => (tr("Recall position 5"), Preset(4)),
            PresetPosition6 => (tr("Recall position 6"), Preset(5)),
            PresetPosition7 => (tr("Recall position 7"), Preset(6)),
            PresetPosition8 => (tr("Recall position 8"), Preset(7)),
            PresetPosition9 => (tr("Recall position 9"), Preset(8)),
            PresetPosition10 => (tr("Recall position 10"), Preset(9)),
            Device1 => (tr("Select camera 1"), SelectCamera(0)),
            Device2 => (tr("Select camera 2"), SelectCamera(1)),
            Device3 => (tr("Select camera 3"), SelectCamera(2)),
            Device4 => (tr("Select camera 4"), SelectCamera(3)),
        }
    }
}

#[derive(Clone, Copy)]
enum Operation {
    Track,
    Mode(VideoMode),
    Nudge(i8, i8),
    ResetView,
    Zoom(f32),
    SwitchWindow,
    Preset(usize),
    SelectCamera(usize),
}

impl Insta360App {
    pub(super) fn dispatch_shortcut(&mut self, ctx: &Context, action: ShortcutAction) {
        let operation = action.details().1;
        match operation {
            Operation::SelectCamera(index) => {
                if let Some(camera) = self.connected_cameras.get(index).cloned() {
                    self.select_camera(ctx, camera);
                }
                return;
            }
            Operation::SwitchWindow => {
                match self.state.ui_mode {
                    UiMode::MainWindow => self.enter_compact_mode(ctx),
                    UiMode::Toolbar => self.leave_compact_mode(ctx),
                }
                ctx.request_repaint();
                return;
            }
            _ => {}
        }
        if !self.has_camera_controls()
            || self.state.joystick_dragging
            || self.state.preview_drag.is_some()
            || self.state.pending_ptz_restore.is_some()
        {
            return;
        }
        let caps = self.controller.capabilities();
        let moving = self.state.nudge_stop_at.is_some() || self.state.last_ptz_cmd != (0, 0, 0, 0);
        let current = self.state.video_mode;
        match operation {
            Operation::Track
                if !moving
                    && !matches!(current, VideoMode::WhiteBoard | VideoMode::OverheadShot) =>
            {
                let mode = if caps.support_auto_framing
                    && (!caps.support_auto_track || self.state.default_track_mode != 0)
                {
                    VideoMode::AutoFraming
                } else {
                    VideoMode::AutoTracking
                };
                self.shortcut_mode(mode);
            }
            Operation::Mode(mode) if !moving => {
                if mode == VideoMode::DeskView
                    && current != mode
                    && (matches!(current, VideoMode::WhiteBoard | VideoMode::OverheadShot)
                        || self.state.format_preset.is_vertical())
                {
                    return;
                }
                self.shortcut_mode(mode);
            }
            Operation::Nudge(x, y) if caps.support_ptz_drag && current == VideoMode::Normal => {
                if !self.privacy_active() {
                    framing::nudge_gimbal(ctx, &mut self.state, &self.controller, x, y);
                }
            }
            Operation::ResetView
                if caps.support_ptz_drag && !moving && !self.state.ready_auto_track =>
            {
                if !self.privacy_active() {
                    self.reset_shortcut_view();
                }
            }
            Operation::Zoom(delta) if current != VideoMode::SmartWhiteBoard => {
                if !self.privacy_active() {
                    match self.controller.get_zoom() {
                        Ok(zoom) => {
                            let zoom = f32::from(zoom) / 100.0;
                            let target = (zoom + delta).clamp(1.0, 4.0);
                            self.state.zoom_x = zoom.clamp(1.0, 4.0);
                            if target != zoom {
                                self.state.set_manual_zoom(&self.controller, target);
                            }
                        }
                        Err(error) => self.state.show_toast(
                            tr_format!(
                                "Could not read zoom: {error}",
                                "Не удалось прочитать значение зума: {error}"
                            ),
                            true,
                        ),
                    }
                }
            }
            Operation::Preset(position) if self.state.can_recall_position() => {
                let slot = self.state.ptz_presets.occupied_slots().nth(position);
                if let Some(slot) = slot.filter(|_| !self.privacy_active()) {
                    if let Err(message) =
                        self.state
                            .ptz_presets
                            .apply(&self.controller, slot, PresetAction::Recall)
                    {
                        self.state.show_toast(message, true);
                    }
                }
            }
            _ => return,
        }
        ctx.request_repaint();
    }

    fn shortcut_mode(&mut self, mode: VideoMode) {
        if framing_modes(self.controller.model()).any(|supported| supported == mode)
            && !self.privacy_active()
        {
            self.set_video_mode(mode);
        }
    }

    fn privacy_active(&self) -> bool {
        self.controller.capabilities().support_privacy_mode
            && self
                .controller
                .get_privacy_mode()
                .is_ok_and(|(_, active)| active)
    }

    fn reset_shortcut_view(&mut self) {
        self.state.ptz_presets.cancel_recall();
        let result = match self.state.video_mode {
            VideoMode::AutoTracking | VideoMode::AutoFraming => {
                self.controller.reset_composition_bias()
            }
            mode @ (VideoMode::DeskView | VideoMode::OverheadShot) => {
                // Default pitch values used by the vendor's Reset PTZ in these modes.
                let pitch = if mode == VideoMode::DeskView {
                    -450
                } else {
                    -802
                };
                let aux = VideoModeAuxData {
                    pitch,
                    ..Default::default()
                };
                self.controller.set_video_mode_raw(mode, &aux).map(|()| {
                    if mode == VideoMode::DeskView {
                        self.state.deskview_pitch = pitch;
                    }
                })
            }
            VideoMode::Normal | VideoMode::WhiteBoard => {
                framing::reset_view(&mut self.state, &self.controller);
                return;
            }
            VideoMode::SmartWhiteBoard => return,
        };
        if let Err(error) = result {
            self.state.show_toast(
                tr_format!(
                    "Could not reset view: {error}",
                    "Не удалось сбросить кадр: {error}"
                ),
                true,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        formats::CaptureFormat, presets::PtzPresets, state::CameraAppState, transport::GuiTransport,
    };
    use egui::{Event, Key, Modifiers, RawInput};
    use open_360_link_protocol::{CameraModel, Insta360CameraController, MockCameraTransport};

    fn camera(model: CameraModel, path: &std::path::Path) -> Insta360App {
        let mut app = Insta360App::disconnected(CameraAppState::default());
        app.controller =
            Insta360CameraController::new(GuiTransport::Mock(MockCameraTransport::new(model)));
        app.state.ptz_presets = PtzPresets::new(path.join("positions.json"));
        app.state.ptz_presets.connect(&app.controller, true, "");
        app.state.preview_open = false;
        app
    }

    fn press_option(app: &mut Insta360App, ctx: &Context, key: Key) {
        let modifiers = Modifiers::ALT;
        let input = RawInput {
            events: vec![Event::ModifiersChanged(modifiers), Event::Key {
                key,
                physical_key: Some(key),
                pressed: true,
                repeat: false,
                modifiers,
            }],
            ..Default::default()
        };
        ctx.run_pass(input, |ctx| {
            app.dispatch_shortcuts(ctx, app.shortcuts_blocked(ctx))
        })
        .drop_without_applying_deltas();
    }

    #[test]
    fn shortcut_actions_reuse_framing_modes_and_guard_model_and_format() {
        let dir = tempfile::tempdir().unwrap();
        let ctx = Context::default();
        for (model, action, expected) in [
            (
                CameraModel::Link,
                ShortcutAction::Overhead,
                VideoMode::OverheadShot,
            ),
            (
                CameraModel::Link2,
                ShortcutAction::Overhead,
                VideoMode::Normal,
            ),
            (
                CameraModel::Link2,
                ShortcutAction::DeskView,
                VideoMode::DeskView,
            ),
            (
                CameraModel::Link2,
                ShortcutAction::Whiteboard,
                VideoMode::WhiteBoard,
            ),
            (
                CameraModel::Link2C,
                ShortcutAction::Tracking,
                VideoMode::AutoFraming,
            ),
        ] {
            let mut app = camera(model, dir.path());
            app.dispatch_shortcut(&ctx, action);
            assert_eq!(app.state.video_mode, expected, "{model:?}, {action:?}");
            assert_eq!(app.controller.get_video_mode().unwrap().0, expected);
            app.dispatch_shortcut(&ctx, action);
            assert_eq!(
                app.controller.get_video_mode().unwrap().0,
                VideoMode::Normal
            );
        }
        let mut app = camera(CameraModel::Link2, dir.path());
        app.dispatch_shortcut(&ctx, ShortcutAction::Tracking);
        assert!(app.state.ready_auto_track);
        app.dispatch_shortcut(&ctx, ShortcutAction::Tracking);
        assert!(!app.state.ready_auto_track);
        app.controller.set_default_track_mode(1).unwrap();
        app.sync_device_info();
        app.dispatch_shortcut(&ctx, ShortcutAction::Tracking);
        assert_eq!(
            app.controller.get_video_mode().unwrap().0,
            VideoMode::AutoFraming
        );
        app.state.format_preset = CaptureFormat::new(1080, 1920, 30);
        app.dispatch_shortcut(&ctx, ShortcutAction::DeskView);
        assert_eq!(
            app.controller.get_video_mode().unwrap().0,
            VideoMode::AutoFraming
        );
    }

    #[test]
    fn shortcut_actions_manage_gimbal_and_preserve_privacy_and_fixed_lens_limits() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = camera(CameraModel::Link2, dir.path());
        // Both native callbacks and focused keys use this dispatch, even with no live preview.
        let ctx = Context::default();
        ctx.run_pass(
            RawInput {
                focused: false,
                ..Default::default()
            },
            |ctx| {
                app.dispatch_shortcut(ctx, ShortcutAction::GimbalRight);
            },
        )
        .drop_without_applying_deltas();
        assert_eq!(
            app.controller.get_pantilt_absolute().unwrap(),
            (4 * 3600, 0)
        );
        assert_ne!(app.state.last_ptz_cmd, (0, 0, 0, 0));
        assert!(app.state.nudge_stop_at.is_some());
        app.dispatch_shortcut(&ctx, ShortcutAction::DeskView);
        assert_eq!(
            app.controller.get_video_mode().unwrap().0,
            VideoMode::Normal
        );
        app.clear_camera_interaction().finish(&app.controller);
        app.dispatch_shortcut(&ctx, ShortcutAction::ZoomIn);
        assert_eq!(app.controller.get_zoom().unwrap(), 110);
        app.dispatch_shortcut(&ctx, ShortcutAction::GimbalReset);
        assert_eq!(app.controller.get_pantilt_absolute().unwrap(), (0, 0));
        assert_eq!(app.controller.get_zoom().unwrap(), 100);
        app.controller.set_privacy_mode(true).unwrap();
        app.dispatch_shortcut(&ctx, ShortcutAction::ZoomIn);
        assert_eq!(app.controller.get_zoom().unwrap(), 100);
        assert!(app.controller.get_privacy_mode().unwrap().1);

        let mut fixed = camera(CameraModel::Link2C, dir.path());
        fixed.dispatch_shortcut(&ctx, ShortcutAction::ZoomIn);
        fixed.dispatch_shortcut(&ctx, ShortcutAction::GimbalReset);
        fixed.dispatch_shortcut(&ctx, ShortcutAction::GimbalUp);
        assert_eq!(fixed.controller.get_zoom().unwrap(), 110);
        assert!(fixed.state.nudge_stop_at.is_none());
    }

    #[test]
    fn shortcut_actions_recall_by_displayed_position_and_ignore_modal_keys() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = camera(CameraModel::Link2, dir.path());
        app.controller.delete_preset_position(0).unwrap();
        for (slot, zoom) in [(1, 150), (4, 275)] {
            app.controller.set_zoom(zoom).unwrap();
            app.controller.add_preset_position(slot).unwrap();
        }
        app.state.ptz_presets.retry(&app.controller);
        app.controller.set_zoom(100).unwrap();
        let ctx = Context::default();
        app.state.show_factory_reset_pop = true;
        press_option(&mut app, &ctx, Key::Num2);
        assert_eq!(app.controller.get_zoom().unwrap(), 100);
        app.state.show_factory_reset_pop = false;
        // Fresh context represents a fresh press after closing the dialog.
        let ctx = Context::default();
        press_option(&mut app, &ctx, Key::Num2);
        assert_eq!(app.controller.get_zoom().unwrap(), 275);
        app.dispatch_shortcut(&ctx, ShortcutAction::PresetPosition3);
        assert_eq!(app.controller.get_zoom().unwrap(), 275);
    }

    #[test]
    fn shortcut_actions_option_zero_recalls_tenth_saved_original_link_position() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = camera(CameraModel::Link, dir.path());
        for slot in 0..10 {
            let zoom = 100 + 10 * slot as u16;
            app.controller.set_zoom(zoom).unwrap();
            app.state
                .ptz_presets
                .apply(&app.controller, slot, PresetAction::Save(None))
                .unwrap();
        }
        app.controller.set_zoom(100).unwrap();
        press_option(&mut app, &Context::default(), Key::Num0);
        assert_eq!(app.controller.get_zoom().unwrap(), 190);
    }

    #[test]
    fn shortcut_actions_switch_both_window_layouts_without_a_camera() {
        let mut app = Insta360App::disconnected(CameraAppState::default());
        let ctx = Context::default();
        ctx.run_pass(RawInput::default(), |ctx| {
            app.dispatch_shortcut(ctx, ShortcutAction::SwitchUiMode);
            assert_eq!(app.state.ui_mode, UiMode::Toolbar);
            app.dispatch_shortcut(ctx, ShortcutAction::SwitchUiMode);
            assert_eq!(app.state.ui_mode, UiMode::MainWindow);
        })
        .drop_without_applying_deltas();
    }
}
