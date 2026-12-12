use crate::locale::{tr, tr_format};
use std::collections::BTreeMap;
#[cfg(not(target_arch = "wasm32"))]
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use egui::{RichText, Ui};
use open_360_link_protocol::{
    ExtendFunction, Insta360CameraController, TransportError, UvcControlTransport,
};
use serde::{Deserialize, Serialize};

use crate::presets::camera_storage_key;
use crate::workspace_controls::{focus_name, sidebar_heading};
use crate::state::{CameraAppState, PersistedAppSettings, ISO_LIST, SHUTTER_DENOM_LIST};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
enum Exposure {
    Auto { ev: f32 },
    Manual { iso: u16, shutter: u32 },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct ImageSettings {
    exposure: Exposure,
    manual_focus: Option<u16>,
    manual_kelvin: Option<u16>,
    brightness: i16,
    contrast: u16,
    saturation: u16,
    sharpness: u16,
}

impl ImageSettings {
    fn read<T: UvcControlTransport>(
        camera: &Insta360CameraController<T>,
    ) -> Result<Self, TransportError> {
        let exposure = if camera.get_auto_exposure()? {
            Exposure::Auto {
                ev: camera.get_exposure_compensation()?,
            }
        } else {
            Exposure::Manual {
                iso: camera.get_iso()?,
                shutter: camera.get_shutter_speed()?,
            }
        };
        Ok(Self {
            exposure,
            manual_focus: if camera.get_auto_focus()? {
                None
            } else {
                Some(camera.get_focus()?)
            },
            manual_kelvin: if camera.get_auto_white_balance()? {
                None
            } else {
                Some(camera.get_white_balance_temperature()?)
            },
            brightness: camera.get_brightness()?,
            contrast: camera.get_contrast()?,
            saturation: camera.get_saturation()?,
            sharpness: camera.get_sharpness()?,
        })
    }

    fn apply<T: UvcControlTransport>(
        &self,
        camera: &Insta360CameraController<T>,
        state: &mut CameraAppState,
    ) -> Result<(), String> {
        let setting = |name: &str, result: Result<(), TransportError>| {
            result.map_err(|e| {
                tr_format!(
                    "Profile incomplete. Couldn’t set {name}: {e}",
                    "Профиль применён частично. Не удалось настроить «{name}»: {e}"
                )
            })
        };
        let hdr = camera
            .get_extend_function_status()
            .map_err(|e| {
                tr_format!(
                    "Couldn’t read HDR state: {e}",
                    "Не удалось прочитать состояние HDR: {e}"
                )
            })?
            .contains(&(ExtendFunction::Hdr, true));
        if hdr {
            // The camera owns exposure while HDR is active. Apply compatible profiles only.
            let Exposure::Auto { ev } = self.exposure else {
                return Err(tr("Turn off HDR to recall this exposure profile.").into());
            };
            let auto = camera.get_auto_exposure().map_err(|e| {
                tr_format!(
                    "Couldn’t read exposure mode: {e}",
                    "Не удалось прочитать режим экспозиции: {e}"
                )
            })?;
            let current_ev = camera.get_exposure_compensation().map_err(|e| {
                tr_format!(
                    "Couldn’t read exposure compensation: {e}",
                    "Не удалось прочитать компенсацию экспозиции: {e}"
                )
            })?;
            if !auto || (current_ev - ev).abs() >= 0.01 {
                return Err(tr("Turn off HDR to recall this exposure profile.").into());
            }
            state.auto_exposure = auto;
            state.ev_compensation = current_ev;
        } else {
            let auto = matches!(self.exposure, Exposure::Auto { .. });
            setting(tr("exposure mode"), camera.set_auto_exposure(auto))?;
            state.auto_exposure = auto;
            match self.exposure {
                Exposure::Auto { ev } => {
                    setting(
                        tr("exposure compensation"),
                        camera.set_exposure_compensation(ev),
                    )?;
                    state.ev_compensation = ev;
                }
                Exposure::Manual { iso, shutter } => {
                    setting("ISO", camera.set_iso(iso))?;
                    if let Some(i) = ISO_LIST.iter().position(|v| *v == iso) {
                        state.iso_index = i;
                    }
                    setting(tr("shutter"), camera.set_shutter_speed(shutter))?;
                    if let Some(i) = SHUTTER_DENOM_LIST.iter().position(|v| *v == shutter) {
                        state.shutter_index = i;
                    }
                }
            }
        }
        setting(
            tr("white balance mode"),
            camera.set_auto_white_balance(self.manual_kelvin.is_none()),
        )?;
        state.auto_white_balance = self.manual_kelvin.is_none();
        if let Some(k) = self.manual_kelvin {
            setting(tr("white balance"), camera.set_white_balance_temperature(k))?;
            state.wb_kelvin = k;
        }
        setting(
            tr("focus mode"),
            camera.set_auto_focus(self.manual_focus.is_none()),
        )?;
        state.auto_focus = self.manual_focus.is_none();
        if let Some(focus) = self.manual_focus {
            setting(tr("focus"), camera.set_focus(focus))?;
            state.manual_focus = focus;
        }
        setting(tr("brightness"), camera.set_brightness(self.brightness))?;
        state.brightness = self.brightness;
        setting(tr("contrast"), camera.set_contrast(self.contrast))?;
        state.contrast = self.contrast;
        setting(tr("saturation"), camera.set_saturation(self.saturation))?;
        state.saturation = self.saturation;
        setting(tr("sharpness"), camera.set_sharpness(self.sharpness))?;
        state.sharpness = self.sharpness;
        Ok(())
    }
}

type CameraProfiles = BTreeMap<String, ImageSettings>;
type Store = BTreeMap<String, CameraProfiles>;

#[cfg(not(target_arch = "wasm32"))]
fn read_store(path: &Path) -> io::Result<Store> {
    match fs::File::open(path) {
        Ok(f) => Ok(serde_json::from_reader(f)?),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(BTreeMap::new()),
        Err(e) => Err(e),
    }
}

#[cfg(target_arch = "wasm32")]
fn read_store(_: &Path) -> io::Result<Store> {
    Ok(crate::browser::load("image-profiles").unwrap_or_default())
}

enum Editor {
    Name { old: Option<String>, draft: String },
    Delete(String),
}

fn name_id() -> egui::Id {
    egui::Id::unique("image-profile-name")
}

pub(crate) struct ImageProfiles {
    path: PathBuf,
    key: Option<String>,
    entries: CameraProfiles,
    editor: Option<Editor>,
    error: Option<String>,
}

impl Default for ImageProfiles {
    fn default() -> Self {
        Self::new(PersistedAppSettings::config_path().with_file_name("image-profiles.json"))
    }
}

impl ImageProfiles {
    pub(crate) fn is_editing(&self) -> bool {
        self.editor.is_some()
    }

    pub(crate) fn new(path: PathBuf) -> Self {
        Self {
            path,
            key: None,
            entries: Default::default(),
            editor: None,
            error: None,
        }
    }

    fn reload(&mut self) {
        self.entries.clear();
        self.error = None;
        if let Some(key) = &self.key {
            match read_store(&self.path) {
                Ok(mut store) => self.entries = store.remove(key).unwrap_or_default(),
                Err(e) => {
                    self.error = Some(tr_format!(
                        "Couldn’t load profiles: {e}",
                        "Не удалось загрузить профили: {e}"
                    ))
                }
            }
        }
    }

    fn select_camera(&mut self, key: Option<String>) {
        if self.key != key {
            self.key = key;
            self.editor = None;
            self.reload();
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn edit(
        &mut self,
        change: impl FnOnce(&mut CameraProfiles) -> Result<(), String>,
    ) -> Result<(), String> {
        let key = self.key.as_ref().ok_or(tr("Camera serial unavailable"))?;
        let directory = self.path.parent().unwrap();
        let storage_error = |e: io::Error| {
            tr_format!(
                "Couldn’t save profiles: {e}",
                "Не удалось сохранить профили: {e}"
            )
        };
        fs::create_dir_all(directory).map_err(storage_error)?;
        let _lock = crate::store_lock::StoreLock::acquire(&self.path).map_err(|e| {
            tr_format!(
                "Couldn’t lock profiles: {e}",
                "Не удалось заблокировать файл профилей: {e}"
            )
        })?;
        let mut store = read_store(&self.path).map_err(storage_error)?;
        change(store.entry(key.clone()).or_default())?;
        let mut tmp = tempfile::NamedTempFile::new_in(directory).map_err(storage_error)?;
        serde_json::to_writer(&mut tmp, &store).map_err(|e| e.to_string())?;
        tmp.as_file().sync_all().map_err(storage_error)?;
        tmp.persist(&self.path)
            .map_err(|e| storage_error(e.error))?;
        self.entries = store.remove(key).unwrap_or_default();
        Ok(())
    }

    #[cfg(target_arch = "wasm32")]
    fn edit(
        &mut self,
        change: impl FnOnce(&mut CameraProfiles) -> Result<(), String>,
    ) -> Result<(), String> {
        let key = self.key.as_ref().ok_or(tr("Camera serial unavailable"))?;
        let mut store = read_store(&self.path).map_err(|error| error.to_string())?;
        change(store.entry(key.clone()).or_default())?;
        crate::browser::save("image-profiles", &store).map_err(|error| error.to_string())?;
        self.entries = store.remove(key).unwrap_or_default();
        Ok(())
    }

    fn save<T: UvcControlTransport>(
        &mut self,
        name: &str,
        camera: &Insta360CameraController<T>,
    ) -> Result<(), String> {
        let name = name.trim();
        if name.is_empty() {
            return Err(tr("Enter a profile name.").into());
        }
        let settings = ImageSettings::read(camera).map_err(|e| {
            tr_format!(
                "Couldn’t read camera settings: {e}",
                "Не удалось прочитать настройки камеры: {e}"
            )
        })?;
        self.edit(|entries| {
            if entries.contains_key(name) {
                return Err(tr("A profile already has this name.").into());
            }
            entries.insert(name.into(), settings);
            Ok(())
        })
    }

    fn rename(&mut self, old: &str, new: &str) -> Result<(), String> {
        let new = new.trim();
        if new.is_empty() {
            return Err(tr("Enter a profile name.").into());
        }
        self.edit(|entries| {
            if old != new && entries.contains_key(new) {
                return Err(tr("A profile already has this name.").into());
            }
            let settings = entries
                .remove(old)
                .ok_or(tr("This profile is no longer available."))?;
            entries.insert(new.into(), settings);
            Ok(())
        })
    }

    fn delete(&mut self, name: &str) -> Result<(), String> {
        self.edit(|entries| {
            entries.remove(name);
            Ok(())
        })
    }

    fn editor<T: UvcControlTransport>(
        &mut self,
        ui: &mut Ui,
        camera: &Insta360CameraController<T>,
    ) {
        let Some(mut editor) = self.editor.take() else {
            return;
        };
        if ui.is_enabled()
            && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
        {
            self.error = None;
            return;
        }
        let mut submit = false;
        let mut cancel = false;
        match &mut editor {
            Editor::Name { old, draft } => {
                let edit = ui.add(
                    egui::TextEdit::singleline(draft)
                        .id(name_id())
                        .hint_text(tr("Profile name"))
                        .char_limit(64)
                        .desired_width(f32::INFINITY),
                );
                submit = !draft.trim().is_empty()
                    && edit.lost_focus()
                    && ui.input(|i| i.key_pressed(egui::Key::Enter));
                ui.horizontal(|ui| {
                    let label = if old.is_some() {
                        tr("Rename")
                    } else {
                        tr("Save")
                    };
                    submit |= ui
                        .add_enabled(!draft.trim().is_empty(), egui::Button::new(label))
                        .clicked();
                    cancel = ui.button(tr("Cancel")).clicked();
                });
            }
            Editor::Delete(name) => {
                ui.label(tr_format!("Delete “{name}”?", "Удалить «{name}»?"));
                ui.horizontal(|ui| {
                    submit = ui.button(tr("Delete")).clicked();
                    cancel = ui.button(tr("Cancel")).clicked();
                });
            }
        }
        if cancel {
            self.error = None;
            return;
        }
        if submit {
            let result = match &editor {
                Editor::Name { old: None, draft } => self.save(draft, camera),
                Editor::Name {
                    old: Some(old),
                    draft,
                } => self.rename(old, draft),
                Editor::Delete(name) => self.delete(name),
            };
            self.error = result.err();
            if self.error.is_none() {
                return;
            }
            if let Editor::Name { draft, .. } = &editor {
                focus_name(ui, name_id(), draft);
            }
        }
        self.editor = Some(editor);
    }

    fn show<T: UvcControlTransport>(
        &mut self,
        ui: &mut Ui,
        camera: &Insta360CameraController<T>,
        serial: &str,
    ) -> Option<(String, ImageSettings)> {
        self.select_camera(camera_storage_key(camera, serial));
        // Draw a newly requested editor next frame so the opening click doesn't blur it.
        let editing = self.is_editing();
        let title = RichText::new(tr("Image profiles")).strong().size(14.0);
        sidebar_heading(ui, title, |ui| {
            if ui.add_enabled(self.key.is_some() && !editing, egui::Button::new(tr("Save profile")))
                .on_hover_text(tr("Save this camera’s exposure, focus, white balance and color settings on this computer."))
                .clicked()
            {
                self.editor = Some(Editor::Name { old: None, draft: String::new() });
                focus_name(ui, name_id(), "");
            }
        });
        if self.key.is_none() {
            ui.weak(tr(
                "Camera serial unavailable. Refresh the camera to use profiles.",
            ));
        }
        let recall = if editing {
            self.editor(ui, camera);
            None
        } else {
            self.list(ui)
        };
        if let Some(error) = &self.error {
            ui.colored_label(ui.visuals().error_fg_color, error);
            if ui.button(tr("Reload profiles")).clicked() {
                self.reload();
            }
        }
        let name = recall?;
        self.reload();
        let Some(settings) = self.entries.get(&name) else {
            if self.error.is_none() {
                self.error = Some(tr("This profile is no longer available.").into());
            }
            return None;
        };
        Some((name, settings.clone()))
    }

    fn list(&mut self, ui: &mut Ui) -> Option<String> {
        let mut recall = None;
        let more = egui::WidgetText::from(tr("More")).into_galley(
            ui,
            Some(egui::TextWrapMode::Extend),
            f32::INFINITY,
            egui::TextStyle::Button,
        );
        let more_width = more.size().x.ceil() + 2.0 * ui.spacing().button_padding.x;
        for name in self.entries.keys() {
            ui.horizontal(|ui| {
                let width = (ui.available_width() - more_width - ui.spacing().item_spacing.x)
                    .max(0.0)
                    .floor();
                if ui
                    .add_sized([width, 28.], egui::Button::new(name).truncate())
                    .on_hover_text(tr_format!("Apply {name}", "Применить «{name}»"))
                    .clicked()
                {
                    recall = Some(name.clone());
                }
                let more_button =
                    egui::Button::new(more.clone()).min_size(egui::vec2(more_width, 28.0));
                egui::containers::menu::MenuButton::from_button(more_button)
                    .ui(ui, |ui| {
                        if ui.button(tr("Rename")).clicked() {
                            self.editor = Some(Editor::Name {
                                old: Some(name.clone()),
                                draft: name.clone(),
                            });
                            ui.close();
                            focus_name(ui, name_id(), name);
                        }
                        if ui.button(tr("Delete")).clicked() {
                            self.editor = Some(Editor::Delete(name.clone()));
                            ui.close();
                        }
                    })
                    .0
                    .on_hover_text(tr_format!("Manage {name}", "Действия с «{name}»"));
            });
        }
        recall
    }
}

pub(crate) fn render<T: UvcControlTransport>(
    ui: &mut Ui,
    state: &mut CameraAppState,
    camera: &Insta360CameraController<T>,
) {
    if let Some((name, profile)) =
        state
            .image_profiles
            .show(ui, camera, &state.device_info.serial_number)
    {
        match profile.apply(camera, state) {
            Ok(()) => state.show_toast(
                tr_format!("Applied {name}", "Применён профиль «{name}»"),
                false,
            ),
            Err(error) => state.show_toast(error, true),
        }
    }
}

#[cfg(test)]
mod tests;
