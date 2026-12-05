use super::CaptureDevice;
use crate::formats::FormatCatalog;
use egui::Context;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::{Duration, Instant};

struct Query {
    reply: Receiver<FormatCatalog>,
    fallback_at: Instant,
}

/// Read capabilities only when the picker is used. Each query owns its reply
/// channel so a slow driver cannot publish a previous camera's formats.
#[derive(Default)]
pub(super) struct FormatLookup {
    device: Option<CaptureDevice>,
    compatibility: (bool, bool),
    query: Option<Query>,
    pub(super) catalog: Option<FormatCatalog>,
    pub(super) generation: u64,
}

impl FormatLookup {
    pub(super) fn invalidate(&mut self) {
        *self = Self {
            generation: self.generation.wrapping_add(1),
            ..Self::default()
        };
    }

    pub(super) fn pending(&self) -> bool {
        self.query
            .as_ref()
            .is_some_and(|q| Instant::now() < q.fallback_at)
    }

    pub(super) fn prepare(
        &mut self,
        device: Option<&CaptureDevice>,
        compatibility: (bool, bool),
        opening: bool,
        ctx: &Context,
    ) {
        let changed = self.device.as_ref() != device || self.compatibility != compatibility;
        if changed {
            self.invalidate();
            self.device = device.cloned();
            self.compatibility = compatibility;
        }

        if let Some(query) = &self.query {
            match query.reply.try_recv() {
                Ok(catalog) => {
                    self.catalog = (!catalog.is_empty()).then_some(catalog);
                    if self.catalog.is_some() && Instant::now() >= query.fallback_at {
                        // The user may already be editing a fallback choice.
                        self.generation = self.generation.wrapping_add(1);
                    }
                    self.query = None;
                }
                Err(TryRecvError::Disconnected) => self.query = None,
                Err(TryRecvError::Empty) => {
                    if let Some(wait) = query.fallback_at.checked_duration_since(Instant::now()) {
                        ctx.request_repaint_after(wait);
                    }
                }
            }
        }
        if self.catalog.is_some() || self.query.is_some() || !(changed || opening) {
            return;
        }
        let Some(device) = device.cloned() else {
            return;
        };
        let (send, receive) = mpsc::channel();
        // A slow driver must not lock the picker. Keep one query in flight and
        // let the popup offer standard choices while it finishes.
        let fallback_delay = Duration::from_secs(3);
        self.query = Some(Query {
            reply: receive,
            fallback_at: Instant::now() + fallback_delay,
        });
        ctx.request_repaint_after(fallback_delay);
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            #[cfg(target_os = "macos")]
            let formats = super::macos::formats(&device);
            #[cfg(any(target_os = "linux", target_os = "windows"))]
            let formats = super::ffmpeg_capture::formats(&device);
            if send.send(FormatCatalog::new(formats)).is_ok() {
                ctx.request_repaint();
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{formats::CaptureFormat, video_engine::VideoPreviewEngine};
    use open_360_link_protocol::{CameraModel, MockCameraTransport, UvcControlTransport};

    #[test]
    fn late_formats_refresh_the_picker_and_reconnect_clears_the_catalog_not_the_preview() {
        let camera = MockCameraTransport::new(CameraModel::Link);
        let selected = camera.camera_info();
        let (mut preview, devices) = VideoPreviewEngine::live_fixture(selected);
        let ctx = Context::default();
        let (send, reply) = mpsc::channel();
        preview.formats.device = Some(devices[0].clone());
        preview.formats.query = Some(Query {
            reply,
            fallback_at: Instant::now(),
        });
        let prepare = |preview: &mut VideoPreviewEngine| {
            preview.prepare_format_catalog(
                selected,
                std::slice::from_ref(selected),
                (false, false),
                false,
                &ctx,
            );
        };
        prepare(&mut preview);
        assert!(!preview.format_catalog_pending());
        assert!(preview.format_catalog().is_none());
        let fallback = preview.format_catalog_generation();

        let mode = CaptureFormat::new(1920, 1080, 60);
        send.send(FormatCatalog::new(vec![mode])).unwrap();
        prepare(&mut preview);
        assert_eq!(preview.format_catalog().unwrap().rates((1920, 1080)), [60]);
        assert_ne!(preview.format_catalog_generation(), fallback);

        let (send, reply) = mpsc::channel();
        preview.formats.query = Some(Query {
            reply,
            fallback_at: Instant::now() + Duration::from_secs(3),
        });
        send.send(FormatCatalog::new(vec![mode])).unwrap();
        preview.set_capture_devices(Ok(devices));
        assert!(!preview.format_catalog_pending());
        assert!(preview.format_catalog().is_none());
        assert!(preview.has_live_physical_frame());
    }
}
