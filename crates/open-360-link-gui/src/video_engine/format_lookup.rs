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
    use crate::formats::CaptureFormat;

    #[test]
    fn reconnect_discards_an_in_flight_inventory_without_touching_capture() {
        let device = CaptureDevice {
            input: "test input".to_owned(),
            vid: 1,
            pid: 2,
            address: None,
        };
        let mut engine = super::super::VideoPreviewEngine::idle();
        let stream = std::sync::Arc::clone(&engine.stream);
        let (old_sender, old_receiver) = mpsc::channel();
        engine.formats.query = Some(Query {
            reply: old_receiver,
            fallback_at: Instant::now() + Duration::from_secs(3),
        });
        engine.formats.device = Some(device.clone());
        let generation = engine.format_catalog_generation();

        engine.set_capture_devices(vec![device]);
        assert_ne!(generation, engine.format_catalog_generation());
        assert!(old_sender
            .send(FormatCatalog::new(vec![CaptureFormat::new(1920, 1080, 60)]))
            .is_err());
        assert!(!engine.format_catalog_pending());
        assert!(engine.format_catalog().is_none());
        assert!(std::sync::Arc::ptr_eq(&stream, &engine.stream));
    }

    #[test]
    fn slow_driver_allows_fallback_then_invalidates_the_draft_when_formats_arrive() {
        let device = CaptureDevice {
            input: "test input".into(),
            vid: 1,
            pid: 2,
            address: None,
        };
        let (send, receive) = mpsc::channel();
        let mut lookup = FormatLookup {
            device: Some(device.clone()),
            query: Some(Query {
                reply: receive,
                fallback_at: Instant::now(),
            }),
            ..Default::default()
        };
        let ctx = Context::default();
        lookup.prepare(Some(&device), (false, false), true, &ctx);
        assert!(!lookup.pending());
        assert!(lookup.catalog.is_none());
        send.send(FormatCatalog::new(vec![CaptureFormat::default()]))
            .unwrap();
        lookup.prepare(Some(&device), (false, false), false, &ctx);
        assert!(lookup.catalog.is_some());
        assert_eq!(lookup.generation, 1);
    }
}
