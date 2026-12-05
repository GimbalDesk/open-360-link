use serde::{Deserialize, Serialize};

use crate::preference_file::LocalPreference;

#[cfg(target_os = "linux")]
#[derive(Clone, Copy)]
enum WindowBackend {
    X11(u32),
    Wayland,
}

#[cfg(target_os = "linux")]
fn backend_id() -> egui::Id {
    egui::Id::unique("linux-window-backend")
}

pub(crate) fn init_window_chrome(cc: &eframe::CreationContext<'_>) {
    #[cfg(target_os = "linux")]
    {
        use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};

        let backend = cc
            .window_handle()
            .ok()
            .and_then(|handle| match handle.as_raw() {
                RawWindowHandle::Wayland(_) => Some(WindowBackend::Wayland),
                RawWindowHandle::Xcb(handle) => Some(WindowBackend::X11(handle.window.get())),
                RawWindowHandle::Xlib(handle) => {
                    u32::try_from(handle.window).ok().map(WindowBackend::X11)
                }
                _ => None,
            });
        if let Some(backend) = backend {
            cc.egui_ctx
                .data_mut(|data| data.insert_temp(backend_id(), backend));
        }
    }
    #[cfg(not(target_os = "linux"))]
    let _ = cc;
}

#[cfg(all(test, target_os = "linux"))]
pub(crate) fn use_wayland_window_fixture(ctx: &egui::Context) {
    ctx.data_mut(|data| data.insert_temp(backend_id(), WindowBackend::Wayland));
}

#[cfg(target_os = "linux")]
pub(crate) fn x11_window(ctx: &egui::Context) -> Option<u32> {
    match ctx.data(|data| data.get_temp(backend_id())) {
        Some(WindowBackend::X11(window)) => Some(window),
        _ => None,
    }
}

pub(crate) fn supports_window_chrome(ctx: &egui::Context) -> bool {
    #[cfg(target_os = "linux")]
    return !matches!(
        ctx.data(|data| data.get_temp(backend_id())),
        Some(WindowBackend::Wayland)
    );
    #[cfg(not(target_os = "linux"))]
    {
        let _ = ctx;
        true
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AppIcon {
    #[default]
    OrbitLens,
    GreenWebcam,
}

impl LocalPreference for AppIcon {
    const FILE_NAME: &'static str = "app-icon.json";
}

impl AppIcon {
    pub fn thumbnail(self, ctx: &egui::Context) -> egui::TextureHandle {
        let key = egui::Id::unique(("settings-icon", self as u8));
        if let Some(texture) = ctx.data(|data| data.get_temp(key)) {
            return texture;
        }
        let image = image::load_from_memory_with_format(self.png(), image::ImageFormat::Png)
            .expect("bundled app icon must be a valid PNG")
            .thumbnail(96, 96)
            .into_rgba8();
        let size = [image.width() as usize, image.height() as usize];
        let pixels = egui::ColorImage::from_rgba_unmultiplied(size, image.as_raw());
        let texture = ctx.load_texture(format!("{self:?}"), pixels, egui::TextureOptions::LINEAR);
        ctx.data_mut(|data| data.insert_temp(key, texture.clone()));
        texture
    }

    fn png(self) -> &'static [u8] {
        match self {
            Self::OrbitLens => include_bytes!("../../../assets/orbit-lens.png"),
            Self::GreenWebcam => include_bytes!("../../../assets/green-webcam.png"),
        }
    }

    pub fn viewport_icon(self) -> egui::IconData {
        let image = image::load_from_memory_with_format(self.png(), image::ImageFormat::Png)
            .expect("bundled app icon must be a valid PNG");
        #[cfg(not(target_os = "macos"))]
        let image = image.thumbnail(128, 128);
        let rgba = image.into_rgba8();
        egui::IconData {
            width: rgba.width(),
            height: rgba.height(),
            rgba: rgba.into_raw(),
        }
    }

    #[cfg(target_os = "macos")]
    pub fn apply(self, _ctx: &egui::Context) {
        use objc2::AnyThread;
        use objc2_app_kit::{NSApplication, NSImage};
        use objc2_foundation::{MainThreadMarker, NSData};

        let main_thread = MainThreadMarker::new().expect("app icon must change on the main thread");
        let image = NSImage::initWithData(NSImage::alloc(), &NSData::with_bytes(self.png()))
            .expect("bundled app icon must be a valid PNG");
        // The marker guarantees AppKit is accessed on the main thread.
        unsafe {
            NSApplication::sharedApplication(main_thread).setApplicationIconImage(Some(&image))
        };
    }

    #[cfg(not(target_os = "macos"))]
    pub fn apply(self, ctx: &egui::Context) {
        ctx.send_viewport_cmd(egui::ViewportCommand::Icon(Some(
            self.viewport_icon().into(),
        )));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn app_icon_persists_independently_of_camera_settings() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join(AppIcon::FILE_NAME);
        assert_eq!(AppIcon::load_from(&path), AppIcon::OrbitLens);
        AppIcon::GreenWebcam.save_to(&path).unwrap();
        assert_eq!(AppIcon::load_from(&path), AppIcon::GreenWebcam);
        assert!(!directory.path().join("settings.json").exists());

        std::fs::write(&path, "\"unknown_icon\"").unwrap();
        assert_eq!(AppIcon::load_from(&path), AppIcon::OrbitLens);
    }
}
