use super::microphone::{
    microphone_devices, microphone_permission, resolve_microphone, MicrophoneCapture,
    MicrophoneDevice, MicrophoneStatus,
};
use crate::state::MicrophoneSource;
use egui::Context;
use std::{
    sync::mpsc,
    time::{Duration, Instant},
};

enum Background<T> {
    Running(mpsc::Receiver<Result<T, String>>),
    Done(Result<T, String>),
}

impl<T: Send + 'static> Background<T> {
    fn start(ctx: &Context, work: impl FnOnce() -> Result<T, String> + Send + 'static) -> Self {
        let (send, receive) = mpsc::channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            if send.send(work()).is_ok() {
                ctx.request_repaint();
            }
        });
        Self::Running(receive)
    }

    fn poll(&mut self) {
        if let Self::Running(receive) = self {
            *self = Self::Done(match receive.try_recv() {
                Ok(result) => result,
                Err(mpsc::TryRecvError::Empty) => return,
                Err(mpsc::TryRecvError::Disconnected) => {
                    Err("The microphone check stopped unexpectedly.".into())
                }
            });
        }
    }

    fn result(&self) -> Option<&Result<T, String>> {
        match self {
            Self::Running(_) => None,
            Self::Done(result) => Some(result),
        }
    }
}

struct Selection {
    camera: String,
    source: MicrophoneSource,
    device: Option<Background<MicrophoneDevice>>,
}

#[derive(Default)]
pub(super) struct MicrophoneSetup {
    permission: Option<Background<()>>,
    selection: Option<Selection>,
    devices: Option<Vec<MicrophoneDevice>>,
    device_query: Option<Background<Vec<MicrophoneDevice>>>,
    device_refresh: Option<Instant>,
    capture: Option<(Instant, MicrophoneCapture)>,
}

impl MicrophoneSetup {
    pub(super) fn update_preview(
        &mut self,
        camera: Option<&str>,
        source: &MicrophoneSource,
        ctx: &Context,
    ) {
        let Some(camera) = camera else {
            self.clear_preview();
            return;
        };
        if self
            .selection
            .as_ref()
            .is_none_or(|selected| selected.camera != camera || selected.source != *source)
        {
            self.selection = Some(Selection {
                camera: camera.to_owned(),
                source: source.clone(),
                device: None,
            });
        }
        let permission = self
            .permission
            .get_or_insert_with(|| Background::start(ctx, || microphone_permission(true)));
        permission.poll();
        if matches!(permission.result(), Some(Ok(()))) {
            let selected = self.selection.as_mut().unwrap();
            let device = selected.device.get_or_insert_with(|| {
                let camera = selected.camera.clone();
                let source = selected.source.clone();
                Background::start(ctx, move || resolve_microphone(&source, Some(&camera)))
            });
            device.poll();
        }
    }

    pub(super) fn clear_preview(&mut self) {
        self.selection = None;
        // A permission prompt can survive a paused preview. Reuse the pending request.
        if !matches!(self.permission, Some(Background::Running(_))) {
            self.permission = None;
        }
    }

    fn resolved_device(&self) -> Option<Result<&MicrophoneDevice, &str>> {
        let selection = self.selection.as_ref()?;
        if let Err(reason) = self.permission.as_ref()?.result()? {
            return Some(Err(reason));
        }
        Some(
            selection
                .device
                .as_ref()?
                .result()?
                .as_ref()
                .map_err(String::as_str),
        )
    }

    pub(super) fn status(&self) -> MicrophoneStatus {
        if let Some((_, capture)) = &self.capture {
            return capture.status();
        }
        match self.resolved_device() {
            Some(Ok(device)) => MicrophoneStatus::Ready(device.name.clone()),
            Some(Err(reason)) => MicrophoneStatus::Unavailable(reason.into()),
            None if self.selection.is_some() => MicrophoneStatus::Starting,
            None => MicrophoneStatus::Off,
        }
    }

    pub(super) fn prepare_recording(&mut self, ctx: &Context) -> bool {
        if self.capture.is_none() {
            let Some(device) = self.resolved_device() else {
                return false;
            };
            let capture = match device {
                Ok(device) => MicrophoneCapture::start(device.clone()),
                Err(reason) => MicrophoneCapture::unavailable(reason.into()),
            };
            self.capture = Some((Instant::now() + Duration::from_secs(3), capture));
        }

        let (deadline, capture) = self.capture.as_ref().unwrap();
        if matches!(capture.status(), MicrophoneStatus::Starting) {
            if Instant::now() < *deadline {
                ctx.request_repaint_after(Duration::from_millis(25));
                return false;
            }
            self.capture = Some((
                *deadline,
                MicrophoneCapture::unavailable("The microphone did not start in time.".into()),
            ));
        }
        true
    }

    pub(super) fn take_capture(&mut self) -> Option<MicrophoneCapture> {
        self.capture.take().map(|(_, capture)| capture)
    }

    pub(super) fn refresh_selected_input(&mut self) {
        if let Some(permission) = &mut self.permission {
            permission.poll();
        }
        if self
            .permission
            .as_ref()
            .and_then(Background::result)
            .is_some_and(Result::is_err)
        {
            self.permission = None;
        }
        if let Some(selected) = &mut self.selection {
            if selected
                .device
                .as_ref()
                .and_then(Background::result)
                .is_some_and(|result| {
                    selected.source == MicrophoneSource::SystemDefault || result.is_err()
                })
            {
                // macOS can change its default without changing the list of connected inputs.
                selected.device = None;
            }
        }
    }

    #[cfg(test)]
    pub(super) fn set_permission_failure_fixture(&mut self, camera: String) {
        self.selection = Some(Selection {
            camera,
            source: MicrophoneSource::Camera,
            device: None,
        });
        self.permission = Some(Background::Done(Err("Microphone permission denied.".into())));
    }

    #[cfg(test)]
    pub(super) fn set_capture_fixture(&mut self, capture: MicrophoneCapture) {
        self.capture = Some((Instant::now(), capture));
    }

    pub(super) fn list_devices(&mut self, ctx: &Context) -> Option<Vec<MicrophoneDevice>> {
        if let Some(query) = &mut self.device_query {
            query.poll();
            if let Some(result) = query.result() {
                let devices = result.as_ref().cloned().unwrap_or_default();
                if self
                    .devices
                    .as_ref()
                    .is_some_and(|previous| *previous != devices)
                {
                    if let Some(selection) = &mut self.selection {
                        selection.device = None;
                    }
                }
                self.devices = Some(devices);
                self.device_query = None;
                self.device_refresh = Some(Instant::now() + Duration::from_secs(3));
            }
        }
        if self.device_query.is_none() {
            match self
                .device_refresh
                .and_then(|at| at.checked_duration_since(Instant::now()))
            {
                Some(remaining) => ctx.request_repaint_after(remaining),
                None => {
                    self.device_query = Some(Background::start(ctx, || Ok(microphone_devices())))
                }
            }
        }
        self.devices.clone()
    }
}
