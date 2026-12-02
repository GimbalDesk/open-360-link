use std::{fs, io, path::Path};

use serde::{Deserialize, Serialize};

use crate::state::PersistedAppSettings;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AppIcon {
    #[default]
    OrbitLens,
    GreenWebcam,
}

impl AppIcon {
    pub fn load() -> Self {
        Self::load_from(&PersistedAppSettings::config_path().with_file_name("app-icon.json"))
    }

    pub fn save(self) -> io::Result<()> {
        self.save_to(&PersistedAppSettings::config_path().with_file_name("app-icon.json"))
    }

    fn load_from(path: &Path) -> Self {
        let result = fs::read(path).and_then(|bytes| Ok(serde_json::from_slice(&bytes)?));
        match result {
            Ok(icon) => icon,
            Err(error) => {
                if error.kind() != io::ErrorKind::NotFound {
                    tracing::warn!(%error, "Could not load the app icon preference");
                }
                Self::default()
            }
        }
    }

    fn save_to(self, path: &Path) -> io::Result<()> {
        let directory = path
            .parent()
            .expect("app icon preference has a config directory");
        fs::create_dir_all(directory)?;
        let mut file = tempfile::NamedTempFile::new_in(directory)?;
        serde_json::to_writer(&mut file, &self)?;
        file.persist(path).map_err(|error| error.error)?;
        Ok(())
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

        fs::write(&path, "\"unknown_icon\"").unwrap();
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
