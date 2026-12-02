use serde::{Deserialize, Serialize};

use crate::preference_file::LocalPreference;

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
        let key = egui::Id::new(("settings-icon", self as u8));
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
        use objc2::ClassType;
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
    fn missing_or_invalid_preference_uses_orbit_lens() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("app-icon.json");
        assert_eq!(AppIcon::load_from(&path), AppIcon::OrbitLens);

        std::fs::write(&path, "\"unknown_icon\"").unwrap();
        assert_eq!(AppIcon::load_from(&path), AppIcon::OrbitLens);
    }

    #[test]
    fn both_icon_choices_round_trip_without_camera_settings() {
        let directory = tempfile::tempdir().unwrap();
        let camera_settings = directory.path().join("open-360-link/settings.json");
        let path = camera_settings.with_file_name("app-icon.json");

        for icon in [AppIcon::GreenWebcam, AppIcon::OrbitLens] {
            icon.save_to(&path).unwrap();
            assert_eq!(AppIcon::load_from(&path), icon);
            assert!(!camera_settings.exists());
        }
    }

    #[test]
    fn bundled_icons_decode_to_distinct_square_images() {
        let orbit = AppIcon::OrbitLens.viewport_icon();
        let webcam = AppIcon::GreenWebcam.viewport_icon();
        assert_eq!(orbit.width, orbit.height);
        assert_eq!(webcam.width, webcam.height);
        assert_ne!(orbit.rgba, webcam.rgba);
    }
}
