use crate::clock::Instant;
use crate::locale::{tr, tr_format};
use std::collections::BTreeMap;
#[cfg(not(target_arch = "wasm32"))]
use std::fs;
use std::io;
#[cfg(not(target_arch = "wasm32"))]
use std::io::Write;
use std::path::PathBuf;
use std::time::Duration;

use egui::{ColorImage, TextureHandle};
use open_360_link_protocol::{
    CameraModel, Insta360CameraController, PresetFlag, TransportError, UvcControlTransport,
};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::state::PersistedAppSettings;

const HARDWARE_SLOT_COUNT: usize = 6;
const LOCAL_SLOT_COUNT: usize = 10;
const CONFIRM_INTERVAL: Duration = Duration::from_millis(250);
const CONFIRM_TIMEOUT: Duration = Duration::from_secs(3);
pub const THUMBNAIL_SIZE: [usize; 2] = [96, 54];
type MetadataStore = BTreeMap<String, DevicePresets>;
type PresetSlots = [Option<PresetMetadata>; LOCAL_SLOT_COUNT];

#[derive(Default, Deserialize, PartialEq, Serialize)]
#[serde(transparent)]
struct DevicePresets {
    #[serde(
        deserialize_with = "deserialize_slots",
        serialize_with = "serialize_slots"
    )]
    slots: PresetSlots,
}

fn deserialize_slots<'de, D: Deserializer<'de>>(deserializer: D) -> Result<PresetSlots, D::Error> {
    let slots = Vec::<Option<PresetMetadata>>::deserialize(deserializer)?;
    if !matches!(slots.len(), HARDWARE_SLOT_COUNT | LOCAL_SLOT_COUNT) {
        return Err(serde::de::Error::invalid_length(
            slots.len(),
            &"6 or 10 preset slots",
        ));
    }
    let mut slots = slots.into_iter();
    Ok(std::array::from_fn(|_| slots.next().flatten()))
}

fn serialize_slots<S: Serializer>(slots: &PresetSlots, serializer: S) -> Result<S::Ok, S::Error> {
    // Keep hardware and unexpanded local entries in the original six-slot format.
    if slots[HARDWARE_SLOT_COUNT..].iter().all(Option::is_none) {
        slots[..HARDWARE_SLOT_COUNT].serialize(serializer)
    } else {
        slots.serialize(serializer)
    }
}

#[derive(Clone, Default, PartialEq, Deserialize, Serialize)]
struct PresetMetadata {
    name: Option<String>,
    thumbnail_rgb: Option<Vec<u8>>,
    zoom: Option<u16>,
    axes: Option<(i32, i32)>,
}

impl PresetMetadata {
    fn from_view(
        thumbnail: Option<ColorImage>,
        zoom: Option<u16>,
        axes: Option<(i32, i32)>,
    ) -> Self {
        Self {
            name: None,
            thumbnail_rgb: thumbnail.map(|image| {
                image
                    .pixels()
                    .iter()
                    .flat_map(|p| [p.r(), p.g(), p.b()])
                    .collect()
            }),
            zoom,
            axes,
        }
    }
}

enum MetadataEdit {
    Save(PresetMetadata),
    Rename(String),
    Delete(Option<PresetMetadata>),
}

impl MetadataEdit {
    fn apply_to(&self, slot: &mut Option<PresetMetadata>) {
        match self {
            Self::Save(details) => *slot = Some(details.clone()),
            Self::Rename(name) => {
                slot.get_or_insert_with(Default::default).name = Some(name.clone())
            }
            Self::Delete(previous) => {
                // A different GUI may have reused this slot while our write was pending.
                if slot == previous {
                    *slot = None;
                }
            }
        }
    }
}

struct PendingChange {
    slot: usize,
    edit: MetadataEdit,
    next_check: Instant,
    deadline: Instant,
}

pub enum PresetAction {
    Save(Option<ColorImage>),
    Recall,
    Rename(String),
    Delete,
}

struct PendingRecall {
    slot: usize,
    check_at: Instant,
    attempts: u8,
    sent_zoom: bool,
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
    recall: Option<PendingRecall>,
    device_key: Option<String>,
    local_positions: bool,
    textures: [Option<TextureHandle>; LOCAL_SLOT_COUNT],
    #[cfg(not(target_arch = "wasm32"))]
    path: PathBuf,
    devices: Option<MetadataStore>,
    queued_edits: Vec<(String, usize, MetadataEdit)>,
    connection_key: String,
    awaiting_confirmation: BTreeMap<String, PendingChange>,
}

pub(crate) fn camera_storage_key<T: UvcControlTransport>(
    ctrl: &Insta360CameraController<T>,
    serial: &str,
) -> Option<String> {
    let camera = ctrl.camera_info();
    let serial = ctrl
        .transport()
        .usb_serial_number()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(serial.trim());
    if camera.unique_id.starts_with("mock-") {
        Some(camera.unique_id.clone())
    } else if !serial.is_empty() {
        Some(format!(
            "{:04x}:{:04x}:{serial}",
            camera.vendor_id,
            camera.product_id
        ))
    } else {
        None
    }
}

impl Default for PtzPresets {
    fn default() -> Self {
        Self::new(PersistedAppSettings::config_path().with_file_name("ptz-presets.json"))
    }
}

impl PtzPresets {
    pub(crate) fn new(path: PathBuf) -> Self {
        #[cfg(target_arch = "wasm32")]
        let _ = path;
        Self {
            availability: PresetAvailability::Disconnected,
            flags: None,
            camera_error: None,
            storage_error: None,
            rename: None,
            confirm_delete: None,
            recall: None,
            device_key: None,
            local_positions: false,
            textures: Default::default(),
            #[cfg(not(target_arch = "wasm32"))]
            path,
            devices: None,
            queued_edits: Vec::new(),
            connection_key: String::new(),
            awaiting_confirmation: BTreeMap::new(),
        }
    }

    pub fn connect<T: UvcControlTransport>(
        &mut self,
        ctrl: &Insta360CameraController<T>,
        connected: bool,
        serial: &str,
    ) {
        self.disconnect();
        if connected {
            self.resume_with_flags(ctrl, serial, || ctrl.get_preset_flags());
        }
    }

    pub(super) fn suspend(&mut self) {
        self.availability = PresetAvailability::Disconnected;
        self.flags = None;
        self.camera_error = None;
        self.rename = None;
        self.confirm_delete = None;
        self.cancel_recall();
        self.textures = Default::default();
    }

    pub(super) fn disconnect(&mut self) {
        // A USB address alone cannot identify the same camera after a disconnect.
        if self.device_key.is_none() {
            self.awaiting_confirmation.remove(&self.connection_key);
        }
        self.suspend();
        self.device_key = None;
        self.connection_key.clear();
        self.local_positions = false;
    }

    pub(super) fn resume_with_flags<T: UvcControlTransport>(
        &mut self,
        ctrl: &Insta360CameraController<T>,
        serial: &str,
        read_flags: impl FnOnce() -> Result<PresetFlag, TransportError>,
    ) {
        self.local_positions = cfg!(target_arch = "wasm32") || ctrl.model() == CameraModel::Link;
        if !ctrl.capabilities().has_physical_gimbal {
            self.availability = PresetAvailability::Unsupported;
            return;
        }
        self.availability = PresetAvailability::Ready;
        self.set_device_key(ctrl, serial);
        self.refresh_with_flags(read_flags);
    }

    fn set_device_key<T: UvcControlTransport>(
        &mut self,
        ctrl: &Insta360CameraController<T>,
        serial: &str,
    ) {
        let camera = ctrl.camera_info();
        let key = camera_storage_key(ctrl, serial);
        // Keep computer-local positions separate from camera-slot labels.
        self.device_key = key.map(|key| {
            if self.local_positions {
                format!("local:{key}")
            } else {
                key
            }
        });
        let next = self
            .device_key
            .clone()
            .unwrap_or_else(|| format!("usb:{}", camera.unique_id));
        if self.connection_key != next {
            if let Some(change) = self.awaiting_confirmation.remove(&self.connection_key) {
                self.awaiting_confirmation
                    .entry(next.clone())
                    .or_insert(change);
            }
            self.connection_key = next;
        }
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
        self.refresh_with_flags(|| ctrl.get_preset_flags());
    }

    fn refresh_with_flags(&mut self, read_flags: impl FnOnce() -> Result<PresetFlag, TransportError>) {
        self.sync_storage();
        if self.local_positions {
            self.camera_error = if self.device_key.is_none() {
                Some(tr("A camera serial number is required to save positions on this computer. Refresh to try again.").into())
            } else {
                self.storage_error.clone()
            };
            return;
        }
        self.read_flags(read_flags());
        self.confirm_change();
        // An empty slot may have been deleted through the CLI or another controller.
        if self.storage_error.is_none() {
            for slot in 0..self.slot_count() {
                if !self.occupied(slot) {
                    if let Some(previous) = self.metadata(slot).cloned() {
                        self.queue_edit(slot, MetadataEdit::Delete(Some(previous)));
                    }
                }
            }
        }
        if !self.queued_edits.is_empty() {
            self.sync_storage();
        }
    }

    pub fn poll_confirmation<T: UvcControlTransport>(
        &mut self,
        ctrl: &Insta360CameraController<T>,
        ctx: &egui::Context,
    ) {
        let Some(change) = self.awaiting_confirmation.get(&self.connection_key) else {
            return;
        };
        if Instant::now() >= change.next_check {
            self.refresh(ctrl);
        }
        if let Some(change) = self.awaiting_confirmation.get(&self.connection_key) {
            ctx.request_repaint_after(change.next_check.saturating_duration_since(Instant::now()));
        }
    }

    fn read_flags(&mut self, result: Result<PresetFlag, TransportError>) {
        match result {
            Ok(flags) => {
                self.flags = Some(flags);
                self.camera_error = None;
            }
            Err(err) => {
                self.flags = None;
                self.camera_error = Some(tr_format!(
                    "Could not read camera presets: {err}",
                    "Не удалось прочитать позиции камеры: {err}"
                ));
            }
        }
    }

    fn confirm_change(&mut self) {
        let Some(mut change) = self.awaiting_confirmation.remove(&self.connection_key) else {
            return;
        };
        let slot = change.slot;
        let saved = matches!(change.edit, MetadataEdit::Save(_));
        if slot < self.slot_count() && self.occupied(slot) == saved {
            self.queue_edit(slot, change.edit);
            if !saved && self.confirm_delete == Some(slot) {
                self.confirm_delete = None;
            }
            return;
        }
        let now = Instant::now();
        self.camera_error = if now >= change.deadline {
            Some(tr_format!("Timed out waiting for the camera to confirm preset {}. Refresh to check its current state.", "Камера не подтвердила позицию {} вовремя. Обновите список, чтобы проверить её состояние.", slot + 1))
        } else {
            change.next_check = (now + CONFIRM_INTERVAL).min(change.deadline);
            self.awaiting_confirmation
                .insert(self.connection_key.clone(), change);
            Some(tr_format!(
                "Waiting for the camera to confirm preset {}…",
                "Ожидание подтверждения позиции {} от камеры…",
                slot + 1
            ))
        };
    }

    pub fn slot_count(&self) -> usize {
        if self.local_positions {
            return LOCAL_SLOT_COUNT;
        }
        // Use the reported capacity before the protocol codec's six-slot minimum.
        self.flags.map_or(0, |flags| {
            usize::from(flags.raw[2]).min(HARDWARE_SLOT_COUNT)
        })
    }

    pub fn occupied(&self, slot: usize) -> bool {
        if self.local_positions {
            return self.metadata(slot).is_some();
        }
        slot < self.slot_count()
            && self
                .flags
                .is_some_and(|flags| flags.slot_mask & (1 << slot) != 0)
    }

    pub fn occupied_slots(&self) -> impl Iterator<Item = usize> + '_ {
        (0..self.slot_count()).filter(|&slot| self.occupied(slot))
    }

    pub fn active(&self, slot: usize) -> bool {
        self.occupied(slot)
            && self
                .flags
                .is_some_and(|flags| usize::from(flags.current_slot) == slot)
    }

    pub fn readback_at(&self) -> Option<Instant> {
        self.recall.as_ref().map(|recall| recall.check_at)
    }

    pub fn cancel_recall(&mut self) {
        self.recall = None;
    }

    /// Poll after the gimbal has had time to move. Only correct zoom on a confirmed slot.
    pub fn poll_recall<T: UvcControlTransport>(
        &mut self,
        ctrl: &Insta360CameraController<T>,
        now: Instant,
    ) -> Result<Option<(i32, i32, u16)>, String> {
        let Some(mut recall) = self.recall.take() else {
            return Ok(None);
        };
        if now < recall.check_at {
            self.recall = Some(recall);
            return Ok(None);
        }
        recall.attempts += 1;
        let result = (|| {
            if !self.uses_local_positions() {
                self.flags = Some(ctrl.get_preset_flags().map_err(|e| e.to_string())?);
                if !self.active(recall.slot) {
                    return Err(tr("camera did not report this slot as active").to_string());
                }
            }
            let (pan, tilt) = ctrl.get_pantilt_absolute().map_err(|e| e.to_string())?;
            if let Some((saved_pan, saved_tilt)) = self.saved_axes(recall.slot) {
                // Allow for the gimbal's positioning tolerance (0.2 degrees).
                if pan.abs_diff(saved_pan) > 720 || tilt.abs_diff(saved_tilt) > 720 {
                    return Err(tr("gimbal has not reached the saved position").into());
                }
            }
            let zoom = ctrl.get_zoom().map_err(|e| e.to_string())?;
            if let Some(expected) = self.saved_zoom(recall.slot).filter(|&z| z != zoom) {
                // Allow another read for firmware that applies zoom after marking the slot active.
                if !self.uses_local_positions()
                    && (2..5).contains(&recall.attempts)
                    && !recall.sent_zoom
                {
                    recall.sent_zoom = true;
                    ctrl.set_zoom(expected).map_err(|e| e.to_string())?;
                }
                return Err(tr_format!(
                    "zoom is {zoom}%, expected {expected}%",
                    "зум {zoom}%, ожидалось {expected}%"
                ));
            }
            Ok((pan, tilt, zoom))
        })();
        match result {
            Ok(ptz) => Ok(Some(ptz)),
            Err(_) if recall.attempts < 5 => {
                recall.check_at = now + Duration::from_millis(250);
                self.recall = Some(recall);
                Ok(None)
            }
            Err(reason) => Err(tr_format!(
                "Could not confirm recall of preset {}: {reason}",
                "Не удалось подтвердить возврат к позиции {}: {reason}",
                recall.slot + 1
            )),
        }
    }

    pub fn can_edit_slots(&self) -> bool {
        self.device_key.is_none() || (self.devices.is_some() && self.storage_error.is_none())
    }

    pub fn can_rename(&self) -> bool {
        self.device_key.is_some() && self.can_edit_slots()
    }

    fn metadata(&self, slot: usize) -> Option<&PresetMetadata> {
        self.devices
            .as_ref()?
            .get(self.device_key.as_ref()?)?
            .slots
            .get(slot)?
            .as_ref()
    }

    pub fn saved_zoom(&self, slot: usize) -> Option<u16> {
        self.metadata(slot)?.zoom
    }

    pub fn saved_axes(&self, slot: usize) -> Option<(i32, i32)> {
        self.metadata(slot)?.axes
    }

    pub fn uses_local_positions(&self) -> bool {
        self.local_positions
    }

    pub fn name(&self, slot: usize) -> String {
        self.metadata(slot)
            .and_then(|entry| entry.name.clone())
            .unwrap_or_else(|| tr_format!("Preset {}", "Позиция {}", slot + 1))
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
            return Err(tr("Camera presets are unavailable").into());
        }
        // Check occupancy again before a write so a slot saved elsewhere is never silently replaced.
        self.refresh(ctrl);
        if let Some(err) = &self.camera_error {
            return Err(err.clone());
        }
        if slot >= self.slot_count() {
            return Err(tr("Preset slot is unavailable").into());
        }
        let occupied = self.occupied(slot);
        if matches!(action, PresetAction::Save(_)) == occupied {
            return Err(tr_format!(
                "Preset {} is {}",
                "Позиция {}: {}",
                slot + 1,
                if occupied {
                    tr("already saved")
                } else {
                    tr("empty")
                }
            ));
        }
        let edits_metadata = !matches!(action, PresetAction::Recall);
        if edits_metadata && !self.can_edit_slots() {
            return Err(self
                .storage_error
                .clone()
                .unwrap_or_else(|| tr("Preset details could not be opened").into()));
        }
        if !matches!(action, PresetAction::Rename(_)) {
            self.cancel_recall();
        }
        if self.local_positions {
            return self.apply_local(ctrl, slot, action);
        }
        let zoom = if matches!(action, PresetAction::Save(_)) {
            ctrl.get_zoom().ok()
        } else {
            None
        };
        let hardware_result = match &action {
            PresetAction::Save(_) => ctrl.add_preset_position(slot as u8),
            PresetAction::Recall => ctrl.recall_preset_position(slot as u8),
            PresetAction::Delete => ctrl.delete_preset_position(slot as u8),
            PresetAction::Rename(name) => {
                if !self.can_rename() || name.trim().is_empty() {
                    return Err(tr("Enter a preset name").into());
                }
                Ok(())
            }
        };
        if let Err(err) = hardware_result {
            self.flags = None;
            let message = tr_format!(
                "Could not change preset {}: {err}",
                "Не удалось изменить позицию {}: {err}",
                slot + 1
            );
            self.camera_error = Some(message.clone());
            return Err(message);
        }

        match action {
            PresetAction::Recall => {
                self.schedule_recall_check(slot);
            }
            PresetAction::Rename(name) => {
                self.queue_edit(slot, MetadataEdit::Rename(name.trim().to_owned()));
                self.sync_storage();
            }
            PresetAction::Save(_) | PresetAction::Delete => {
                let edit = match action {
                    PresetAction::Save(thumbnail) => {
                        MetadataEdit::Save(PresetMetadata::from_view(thumbnail, zoom, None))
                    }
                    _ => MetadataEdit::Delete(self.metadata(slot).cloned()),
                };
                let now = Instant::now();
                self.awaiting_confirmation.insert(
                    self.connection_key.clone(),
                    PendingChange {
                        slot,
                        edit,
                        next_check: now,
                        deadline: now + CONFIRM_TIMEOUT,
                    },
                );
                self.refresh(ctrl);
            }
        }
        if let Some(err) = &self.camera_error {
            return Err(err.clone());
        }
        if edits_metadata {
            if let Some(err) = &self.storage_error {
                return Err(err.clone());
            }
        }
        Ok(())
    }

    fn schedule_recall_check(&mut self, slot: usize) {
        self.recall = Some(PendingRecall {
            slot,
            check_at: Instant::now() + Duration::from_millis(650),
            attempts: 0,
            sent_zoom: false,
        });
    }

    fn apply_local<T: UvcControlTransport>(
        &mut self,
        ctrl: &Insta360CameraController<T>,
        slot: usize,
        action: PresetAction,
    ) -> Result<(), String> {
        let key = self
            .device_key
            .as_ref()
            .ok_or(tr("Camera serial unavailable"))?;
        let edit = match action {
            PresetAction::Recall => {
                let (pan, tilt) = self
                    .saved_axes(slot)
                    .ok_or(tr("This preset has no saved position"))?;
                let zoom = self
                    .saved_zoom(slot)
                    .ok_or(tr("This preset has no saved zoom"))?;
                ctrl.set_pantilt_absolute(pan, tilt).map_err(|err| {
                    tr_format!(
                        "Could not restore pan and tilt: {err}",
                        "Не удалось восстановить поворот и наклон: {err}"
                    )
                })?;
                ctrl.set_zoom(zoom).map_err(|err| {
                    tr_format!(
                        "Pan and tilt were sent, but zoom could not be restored: {err}",
                        "Поворот и наклон заданы, но не удалось восстановить зум: {err}"
                    )
                })?;
                self.schedule_recall_check(slot);
                return Ok(());
            }
            PresetAction::Save(thumbnail) => {
                let axes = ctrl.get_pantilt_absolute().map_err(|err| {
                    tr_format!(
                        "Could not read the camera position: {err}",
                        "Не удалось прочитать положение камеры: {err}"
                    )
                })?;
                let zoom = ctrl.get_zoom().map_err(|err| {
                    tr_format!(
                        "Could not read the camera zoom: {err}",
                        "Не удалось прочитать зум камеры: {err}"
                    )
                })?;
                MetadataEdit::Save(PresetMetadata::from_view(thumbnail, Some(zoom), Some(axes)))
            }
            PresetAction::Rename(name) => {
                if name.trim().is_empty() {
                    return Err(tr("Enter a preset name").into());
                }
                MetadataEdit::Rename(name.trim().to_owned())
            }
            PresetAction::Delete => MetadataEdit::Delete(self.metadata(slot).cloned()),
        };
        let result = self.edit_storage(|devices| {
            let entry = &mut devices.entry(key.clone()).or_default().slots[slot];
            if entry.as_ref() != self.metadata(slot) {
                return Err(io::Error::other(tr(
                    "This position changed in another window. Refresh and try again.",
                )));
            }
            edit.apply_to(entry);
            Ok(())
        });
        match result {
            Ok(devices) => {
                self.devices = Some(devices);
                self.textures = Default::default();
                Ok(())
            }
            Err(error) => {
                let message = tr_format!(
                    "Could not save preset details: {error}",
                    "Не удалось сохранить сведения о позиции: {error}"
                );
                self.storage_error = Some(message.clone());
                Err(message)
            }
        }
    }

    fn queue_edit(&mut self, slot: usize, edit: MetadataEdit) {
        if let Some(key) = &self.device_key {
            if let Some(devices) = &mut self.devices {
                edit.apply_to(&mut devices.entry(key.clone()).or_default().slots[slot]);
            }
            self.textures[slot] = None;
            self.queued_edits.push((key.clone(), slot, edit));
        }
    }

    fn sync_storage(&mut self) {
        let result = if !self.queued_edits.is_empty() {
            self.edit_storage(|devices| {
                for (key, slot, edit) in &self.queued_edits {
                    edit.apply_to(&mut devices.entry(key.clone()).or_default().slots[*slot]);
                }
                Ok(())
            })
            .map_err(|err| {
                tr_format!(
                    "Could not save preset details: {err}",
                    "Не удалось сохранить сведения о позиции: {err}"
                )
            })
        } else if self.device_key.is_some() {
            self.read_storage().map_err(|err| {
                tr_format!(
                    "Could not read preset details: {err}",
                    "Не удалось прочитать сведения о позиции: {err}"
                )
            })
        } else {
            self.storage_error = None;
            return;
        };
        match result {
            Ok(devices) => {
                if self.devices.as_ref() != Some(&devices) {
                    self.textures = Default::default();
                }
                self.devices = Some(devices);
                self.queued_edits.clear();
                self.storage_error = None;
            }
            Err(message) => self.storage_error = Some(message),
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn read_storage(&self) -> io::Result<MetadataStore> {
        match fs::read(&self.path) {
            Ok(data) => Ok(serde_json::from_slice(&data)?),
            Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(BTreeMap::new()),
            Err(err) => Err(err),
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn edit_storage(
        &self,
        edit: impl FnOnce(&mut MetadataStore) -> io::Result<()>,
    ) -> io::Result<MetadataStore> {
        if let Some(directory) = self.path.parent() {
            fs::create_dir_all(directory)?;
        }
        let _lock = crate::store_lock::StoreLock::acquire(&self.path)?;
        let mut devices = self.read_storage()?;
        edit(&mut devices)?;
        let json = serde_json::to_vec(&devices)?;
        let tmp = self.path.with_extension("tmp");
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
        fs::rename(&tmp, &self.path)?;
        Ok(devices)
    }
    #[cfg(target_arch = "wasm32")]
    fn read_storage(&self) -> io::Result<MetadataStore> {
        Ok(crate::browser::load("position-presets").unwrap_or_default())
    }

    #[cfg(target_arch = "wasm32")]
    fn edit_storage(
        &self,
        edit: impl FnOnce(&mut MetadataStore) -> io::Result<()>,
    ) -> io::Result<MetadataStore> {
        let mut devices = self.read_storage()?;
        edit(&mut devices)?;
        crate::browser::save("position-presets", &devices)?;
        Ok(devices)
    }
}

impl crate::state::CameraAppState {
    pub(crate) fn can_recall_position(&self) -> bool {
        self.video_mode == open_360_link_protocol::VideoMode::Normal
            && !self.ready_auto_track
            && !self.joystick_dragging
            && self.preview_drag.is_none()
            && self.last_ptz_cmd == (0, 0, 0, 0)
            && self.nudge_stop_at.is_none()
            && self.pending_ptz_restore.is_none()
    }
}

#[cfg(test)]
mod tests;
