use std::collections::BTreeMap;
use std::fs;
use std::io::{self, Write};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use egui::{ColorImage, TextureHandle};
use open_360_link_protocol::{Insta360CameraController, PresetFlag, UvcControlTransport};
use serde::{Deserialize, Serialize};

use crate::state::PersistedAppSettings;

const SLOT_COUNT: usize = 6;
pub const THUMBNAIL_SIZE: [usize; 2] = [96, 54];
type DevicePresets = [Option<PresetMetadata>; SLOT_COUNT];

#[derive(Default, Deserialize, Serialize)]
struct PresetMetadata {
    name: Option<String>,
    thumbnail_rgb: Option<Vec<u8>>,
}

pub enum PresetAction {
    Save(Option<ColorImage>),
    Recall,
    Rename(String),
    Delete,
}

#[derive(Default)]
pub enum PresetAvailability {
    #[default]
    Disconnected,
    Unsupported,
    Ready,
}

pub struct PtzPresets {
    pub availability: PresetAvailability,
    flags: Option<PresetFlag>,
    pub camera_error: Option<String>,
    pub storage_error: Option<String>,
    pub rename: Option<(usize, String)>,
    pub confirm_delete: Option<usize>,
    pub readback_at: Option<Instant>,
    device_key: Option<String>,
    textures: [Option<TextureHandle>; SLOT_COUNT],
    path: PathBuf,
    devices: Option<BTreeMap<String, DevicePresets>>,
    dirty: bool,
    awaiting_confirmation: Option<(usize, PresetAction)>,
}

impl Default for PtzPresets {
    fn default() -> Self {
        Self::new(PersistedAppSettings::config_path().with_file_name("ptz-presets.json"))
    }
}

impl PtzPresets {
    fn new(path: PathBuf) -> Self {
        Self {
            availability: PresetAvailability::Disconnected,
            flags: None,
            camera_error: None,
            storage_error: None,
            rename: None,
            confirm_delete: None,
            readback_at: None,
            device_key: None,
            textures: Default::default(),
            path,
            devices: None,
            dirty: false,
            awaiting_confirmation: None,
        }
    }

    pub fn connect<T: UvcControlTransport>(
        &mut self,
        ctrl: &Insta360CameraController<T>,
        connected: bool,
        serial: &str,
    ) {
        self.flags = None;
        self.awaiting_confirmation = None;
        self.camera_error = None;
        self.rename = None;
        self.confirm_delete = None;
        self.readback_at = None;
        self.textures = Default::default();
        self.device_key = None;
        self.availability = if !connected {
            PresetAvailability::Disconnected
        } else if !ctrl.capabilities().has_physical_gimbal {
            PresetAvailability::Unsupported
        } else {
            PresetAvailability::Ready
        };
        if matches!(self.availability, PresetAvailability::Ready) {
            self.set_device_key(ctrl, serial);
            self.refresh(ctrl);
        }
    }

    fn set_device_key<T: UvcControlTransport>(
        &mut self,
        ctrl: &Insta360CameraController<T>,
        serial: &str,
    ) {
        let camera = ctrl.camera_info();
        self.device_key = if camera.unique_id.starts_with("mock-") {
            Some(camera.unique_id.clone())
        } else if !serial.trim().is_empty() {
            Some(format!(
                "{:04x}:{:04x}:{}",
                camera.vendor_id,
                camera.product_id,
                serial.trim()
            ))
        } else {
            None
        };
    }

    pub fn retry<T: UvcControlTransport>(&mut self, ctrl: &Insta360CameraController<T>) {
        if !matches!(self.availability, PresetAvailability::Ready) {
            return;
        }
        if self.device_key.is_none() {
            if let Ok(info) = ctrl.get_device_info() {
                self.set_device_key(ctrl, &info.serial_number);
            }
        }
        self.refresh(ctrl);
    }

    fn refresh<T: UvcControlTransport>(&mut self, ctrl: &Insta360CameraController<T>) {
        self.sync_storage();
        self.read_flags(ctrl);
        self.confirm_change(false);
    }

    fn read_flags<T: UvcControlTransport>(&mut self, ctrl: &Insta360CameraController<T>) {
        match ctrl.get_preset_flags() {
            Ok(flags) => {
                self.flags = Some(flags);
                self.camera_error = None;
            }
            Err(err) => {
                self.flags = None;
                self.camera_error = Some(format!("Could not read camera presets: {err}"));
            }
        }
    }

    fn confirm_change(&mut self, allow_firmware_delay: bool) {
        if self.flags.is_none() {
            return;
        }
        let Some((slot, action)) = self.awaiting_confirmation.take() else {
            return;
        };
        let expected_occupied = matches!(action, PresetAction::Save(_));
        if slot < self.slot_count() && self.occupied(slot) == expected_occupied {
            self.update_metadata(slot, action);
        } else if allow_firmware_delay {
            self.awaiting_confirmation = Some((slot, action));
            self.camera_error = Some(format!(
                "Camera has not confirmed the change to preset {}. Refresh to check again.",
                slot + 1
            ));
        }
    }

    pub fn slot_count(&self) -> usize {
        // Use the reported capacity before the protocol codec's six-slot minimum.
        self.flags
            .map_or(0, |flags| usize::from(flags.raw[2]).min(SLOT_COUNT))
    }

    pub fn occupied(&self, slot: usize) -> bool {
        slot < self.slot_count()
            && self
                .flags
                .is_some_and(|flags| flags.slot_mask & (1 << slot) != 0)
    }

    pub fn active(&self, slot: usize) -> bool {
        self.occupied(slot)
            && self
                .flags
                .is_some_and(|flags| usize::from(flags.current_slot) == slot)
    }

    pub fn can_edit_slots(&self) -> bool {
        self.device_key.is_none() || self.devices.is_some()
    }

    pub fn can_rename(&self) -> bool {
        self.device_key.is_some() && self.devices.is_some()
    }

    fn metadata(&self, slot: usize) -> Option<&PresetMetadata> {
        self.devices.as_ref()?.get(self.device_key.as_ref()?)?[slot].as_ref()
    }

    pub fn name(&self, slot: usize) -> String {
        self.metadata(slot)
            .and_then(|entry| entry.name.clone())
            .unwrap_or_else(|| format!("Preset {}", slot + 1))
    }

    pub fn thumbnail(&mut self, slot: usize, ctx: &egui::Context) -> Option<&TextureHandle> {
        if self.textures[slot].is_none() {
            let rgb = self.metadata(slot)?.thumbnail_rgb.as_ref()?;
            if rgb.len() != THUMBNAIL_SIZE[0] * THUMBNAIL_SIZE[1] * 3 {
                return None;
            }
            let image = ColorImage::from_rgb(THUMBNAIL_SIZE, rgb);
            self.textures[slot] = Some(ctx.load_texture(
                format!("ptz_preset_{slot}"),
                image,
                egui::TextureOptions::LINEAR,
            ));
        }
        self.textures[slot].as_ref()
    }

    pub fn apply<T: UvcControlTransport>(
        &mut self,
        ctrl: &Insta360CameraController<T>,
        slot: usize,
        action: PresetAction,
    ) -> Result<(), String> {
        if !matches!(self.availability, PresetAvailability::Ready) {
            return Err("Camera presets are unavailable".into());
        }
        // Check occupancy again before a write so a slot saved elsewhere is never silently replaced.
        self.refresh(ctrl);
        if let Some(err) = &self.camera_error {
            return Err(err.clone());
        }
        if slot >= self.slot_count() {
            return Err("Preset slot is unavailable".into());
        }
        let occupied = self.occupied(slot);
        if matches!(action, PresetAction::Save(_)) == occupied {
            return Err(format!(
                "Preset {} is {}",
                slot + 1,
                if occupied { "already saved" } else { "empty" }
            ));
        }
        if !matches!(action, PresetAction::Recall) && !self.can_edit_slots() {
            return Err("Preset details could not be opened".into());
        }
        let hardware_result = match &action {
            PresetAction::Save(_) => ctrl.add_preset_position(slot as u8),
            PresetAction::Recall => ctrl.recall_preset_position(slot as u8),
            PresetAction::Delete => ctrl.delete_preset_position(slot as u8),
            PresetAction::Rename(name) => {
                if !self.can_rename() || name.trim().is_empty() {
                    return Err("Enter a preset name".into());
                }
                Ok(())
            }
        };
        if let Err(err) = hardware_result {
            self.flags = None;
            let message = format!("Could not change preset {}: {err}", slot + 1);
            self.camera_error = Some(message.clone());
            return Err(message);
        }

        match action {
            PresetAction::Recall => {
                // Let the camera complete the move before reading its position and zoom.
                self.readback_at = Some(Instant::now() + Duration::from_millis(650));
                self.refresh(ctrl);
            }
            PresetAction::Rename(_) => self.update_metadata(slot, action),
            PresetAction::Save(_) | PresetAction::Delete => {
                self.awaiting_confirmation = Some((slot, action));
                self.read_flags(ctrl);
                self.confirm_change(true);
            }
        }
        if let Some(err) = &self.camera_error {
            return Err(err.clone());
        }
        Ok(())
    }

    fn update_metadata(&mut self, slot: usize, action: PresetAction) {
        if let (Some(key), Some(devices)) = (&self.device_key, &mut self.devices) {
            let entry = &mut devices.entry(key.clone()).or_default()[slot];
            match action {
                PresetAction::Save(thumbnail) => {
                    *entry = Some(PresetMetadata {
                        name: None,
                        thumbnail_rgb: thumbnail.map(|image| {
                            image
                                .pixels
                                .iter()
                                .flat_map(|p| [p.r(), p.g(), p.b()])
                                .collect()
                        }),
                    });
                    self.textures[slot] = None;
                    self.dirty = true;
                }
                PresetAction::Rename(name) => {
                    entry.get_or_insert_with(Default::default).name = Some(name.trim().to_owned());
                    self.dirty = true;
                }
                PresetAction::Delete => {
                    *entry = None;
                    self.textures[slot] = None;
                    self.dirty = true;
                }
                PresetAction::Recall => {}
            }
        }
        self.sync_storage();
    }

    fn sync_storage(&mut self) {
        if self.devices.is_none() && self.device_key.is_some() {
            match fs::read(&self.path) {
                Ok(data) => match serde_json::from_slice(&data) {
                    Ok(devices) => self.devices = Some(devices),
                    Err(err) => {
                        self.storage_error = Some(format!("Could not read preset details: {err}"))
                    }
                },
                Err(err) if err.kind() == io::ErrorKind::NotFound => {
                    self.devices = Some(BTreeMap::new());
                }
                Err(err) => {
                    self.storage_error = Some(format!("Could not read preset details: {err}"))
                }
            }
            if self.devices.is_some() {
                self.storage_error = None;
            }
        }

        if self.dirty {
            match self.save_storage() {
                Ok(()) => {
                    self.dirty = false;
                    self.storage_error = None;
                }
                Err(err) => {
                    self.storage_error = Some(format!("Could not save preset details: {err}"))
                }
            }
        }
    }

    fn save_storage(&self) -> io::Result<()> {
        let json = serde_json::to_vec(&self.devices)?;
        let tmp = self
            .path
            .with_extension(format!("{}.tmp", std::process::id()));
        if let Some(directory) = self.path.parent() {
            fs::create_dir_all(directory)?;
        }
        let mut options = fs::OpenOptions::new();
        options.write(true).create(true).truncate(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = options.open(&tmp)?;
        file.write_all(&json)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&tmp, &self.path)
    }
}

#[cfg(test)]
mod tests;
