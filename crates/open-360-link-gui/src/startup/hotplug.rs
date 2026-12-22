//! Reopen the same physical Link even if the OS gave it a different USB address.
use super::*;
use futures_core::Stream;
use nusb::hotplug::{HotplugEvent, HotplugWatch};
use open_360_link_protocol::{is_insta360_link_device, transport::list_camera_connections};
use std::pin::Pin;
use std::task::{Poll, Wake, Waker};

struct Notify(Context);

impl Wake for Notify {
    fn wake(self: Arc<Self>) {
        self.0.request_repaint();
    }
}

#[derive(Clone)]
pub(super) enum Target {
    First,
    Serial { product: u16, key: String },
    Ask,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum ConnectionId {
    Usb(nusb::DeviceId),
    #[cfg(test)]
    Fixture,
}

#[derive(Default)]
pub(super) struct Usb {
    watch: Option<(HotplugWatch, Waker)>,
    selected: Option<ConnectionId>,
    key: Option<String>,
    pub(super) waiting: Option<Target>,
    scan_at: Option<Instant>,
}

impl Usb {
    pub(super) fn cancel(&mut self) {
        self.selected = None;
        self.key = None;
        self.waiting = None;
        self.scan_at = None;
    }

    pub(super) fn connected(&mut self, id: ConnectionId, key: Option<String>) -> bool {
        // Some Links expose a serial only through a fallible firmware read.
        // Keep the last verified identity until disconnect or an explicit switch
        // clears it, or a fresh read positively identifies a different device.
        if self.selected == Some(id) && key.is_none() {
            return false;
        }
        let changed = self.selected != Some(id) || self.key != key;
        self.cancel();
        self.selected = Some(id);
        self.key = key;
        changed
    }

    pub(super) fn wait_for_first(&mut self) {
        if !crate::simulators_visible() {
            self.waiting = Some(Target::First);
        }
    }

    fn next(&mut self) -> Option<HotplugEvent> {
        let (watch, waker) = self.watch.as_mut()?;
        let mut cx = std::task::Context::from_waker(waker);
        match Pin::new(watch).poll_next(&mut cx) {
            Poll::Ready(event) => event,
            Poll::Pending => None,
        }
    }
}

impl Discovery {
    pub(crate) fn watch_usb(&mut self, ctx: &Context) {
        // Register before the initial inventory so a plug event cannot be lost.
        match nusb::watch_devices() {
            Ok(watch) => self.usb.watch = Some((watch, Arc::new(Notify(ctx.clone())).into())),
            Err(error) => {
                tracing::warn!(%error, "USB notifications unavailable, use Refresh cameras")
            }
        }
    }
}

fn serial_key(device: &nusb::DeviceInfo) -> Option<String> {
    let serial = device.serial_number()?.trim();
    (!serial.is_empty()).then(|| {
        format!(
            "{:04x}:{:04x}:{serial}",
            device.vendor_id(),
            device.product_id()
        )
    })
}

impl Insta360App {
    pub(super) fn usb_disconnected(&mut self) {
        let key = self.startup.usb.key.take();
        let DeviceSelection::Usb(selected) = &self.selected_device else {
            return;
        };
        let product = selected.product_id;
        self.connected_cameras
            .retain(|c| c.unique_id != selected.unique_id);
        // Cancel commands and drop both handles. Never send a stale motion or
        // framing request to a replacement camera at the same USB address.
        self.startup.cancel();
        self.clear_camera_interaction();
        self.video_engine.stop_physical_capture();
        self.state.ptz_presets.disconnect();
        self.state.device_info = DeviceInfo::default();
        self.state.select_preview_camera(None);
        self.selected_device = DeviceSelection::Simulate(CameraModel::Link2);
        self.controller = Insta360CameraController::new(GuiTransport::Mock(
            MockCameraTransport::new(CameraModel::Link2),
        ));
        self.startup.usb.waiting =
            Some(key.map_or(Target::Ask, |key| Target::Serial { product, key }));
    }

    pub(crate) fn poll_usb(&mut self, ctx: &Context) {
        // Discovery owns the old interface while it runs. The watch queues
        // events until we know which connection the worker actually selected.
        if self.startup.is_pending() && !self.startup.timed_out() {
            return;
        }
        while let Some(event) = self.startup.usb.next() {
            match event {
                HotplugEvent::Disconnected(id)
                    if self.startup.usb.selected == Some(ConnectionId::Usb(id)) =>
                {
                    self.usb_disconnected();
                }
                HotplugEvent::Connected(info)
                    if self.startup.usb.waiting.is_some()
                        && is_insta360_link_device(info.vendor_id(), info.product_id()) =>
                {
                    // UVC interfaces and video nodes can appear after the USB device.
                    self.startup.usb.scan_at = Some(Instant::now() + Duration::from_millis(500));
                }
                _ => {}
            }
        }
        let Some(at) = self.startup.usb.scan_at else {
            return;
        };
        if let Some(delay) = at.checked_duration_since(Instant::now()) {
            ctx.request_repaint_after(delay);
        } else if self.startup.can_start() && !self.state.recording_busy() {
            self.startup.usb.scan_at = None;
            self.discover_camera(ctx, None);
        } else {
            ctx.request_repaint_after(Duration::from_millis(250));
        }
    }

    pub(crate) fn discover_camera(&mut self, ctx: &Context, preferred: Option<DiscoveredCamera>) {
        self.discover_with(ctx, preferred, move |job, target, preferred, reusable| {
            let reconnect = target.is_some();
            let connections = job
                .probe(reconnect, list_camera_connections, |devices| {
                    devices.as_ref().is_ok_and(|list| !list.is_empty())
                })?
                .map_err(|error| error.to_string())?;
            let (cameras, devices): (Vec<_>, Vec<_>) = connections.into_iter().unzip();
            let keys = devices.iter().map(serial_key).collect();
            let inventory = Inventory { cameras, keys };
            let Some(selected) = inventory.select(job, target, preferred, reusable, |camera| {
                NusbTransport::open_by_info(camera.clone())
                    .ok()
                    .map(|usb| GuiTransport::Usb(Arc::new(usb)))
            })?
            else {
                return Ok(None);
            };
            job.send(Event::Connection(
                ConnectionId::Usb(devices[selected.index].id()),
                selected.key,
            ));
            let camera = selected.cameras[selected.index].clone();
            discover(
                job,
                selected.cameras,
                camera,
                selected.transport,
                reconnect,
                VideoPreviewEngine::discover_capture_devices,
            )
        });
    }
}

struct Selection {
    cameras: Vec<DiscoveredCamera>,
    index: usize,
    key: Option<String>,
    transport: Option<GuiTransport>,
}

struct Inventory {
    cameras: Vec<DiscoveredCamera>,
    keys: Vec<Option<String>>,
}

impl Inventory {
    // The original Link can omit its USB descriptor serial and report it only
    // through the firmware. Verify identity before opening any preview or
    // applying a saved format, even when a replacement reuses the old address.
    fn select(
        mut self,
        job: &Reporter,
        target: Option<Target>,
        preferred: Option<DiscoveredCamera>,
        mut reusable: Option<GuiTransport>,
        open: impl Fn(&DiscoveredCamera) -> Option<GuiTransport>,
    ) -> Result<Option<Selection>, String> {
        let manual = match preferred {
            Some(camera) => self
                .cameras
                .iter()
                .position(|c| c.unique_id == camera.unique_id),
            None => (!self.cameras.is_empty()).then_some(0),
        };
        let mut selected = None;
        for (i, camera) in self.cameras.iter().enumerate() {
            let candidate = match &target {
                Some(Target::Serial { product, .. }) => camera.product_id == *product,
                Some(Target::First) => self.cameras.len() == 1,
                Some(Target::Ask) => false,
                None => manual == Some(i),
            };
            if !candidate {
                continue;
            }
            job.check()?;
            let mut transport = if reusable
                .as_ref()
                .is_some_and(|t| t.camera_info().unique_id == camera.unique_id)
            {
                reusable.take()
            } else {
                None
            };
            if self.keys[i].is_none() {
                self.keys[i] = job.probe(
                    target.is_some(),
                    || {
                        if transport.is_none() {
                            transport = open(camera);
                        }
                        let ctrl = Insta360CameraController::new(InitialRead {
                            device: transport.as_ref()?,
                            job,
                            received: AtomicBool::new(false),
                        });
                        let info = ctrl.get_device_info().ok()?;
                        crate::presets::camera_storage_key(&ctrl, &info.serial_number)
                    },
                    Option::is_some,
                )?;
            }
            if let Some(Target::Serial { key, .. }) = &target {
                if self.keys[i].as_ref() != Some(key) {
                    continue;
                }
            }
            if selected.is_some() {
                // Even a reported serial can be duplicated. Ask the user.
                selected = None;
                break;
            }
            selected = Some((i, transport));
        }
        job.check()?;
        if let Some((index, transport)) = selected {
            let key = self.keys[index]
                .clone()
                .filter(|key| self.keys.iter().flatten().filter(|s| *s == key).count() == 1);
            return Ok(Some(Selection {
                cameras: self.cameras,
                index,
                key,
                transport,
            }));
        }
        if target.is_some() {
            job.send(Event::Choose(self.cameras));
        } else if !self.cameras.is_empty() {
            job.send(Event::SelectionLost(self.cameras));
            return Err("The selected camera was disconnected.".into());
        }
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{connected_fixture, has_text, paint, wait_until};
    use super::*;
    #[test]
    fn refresh_lists_the_replacement_camera_without_binding_it_to_the_old_selection() {
        let ctx = Context::default();
        crate::theme::configure(&ctx);
        let mut app = Insta360App::disconnected(CameraAppState::default());
        let old = MockCameraTransport::new(CameraModel::Link)
            .camera_info()
            .clone();
        let new = MockCameraTransport::new(CameraModel::Link2C)
            .camera_info()
            .clone();
        app.connected_cameras = vec![old.clone()];
        app.selected_device = DeviceSelection::Usb(old.clone());
        let inventory = Inventory {
            cameras: vec![new.clone()],
            keys: vec![None],
        };
        app.startup.spawn(&ctx, DISCOVERY_TIMEOUT, move |job| {
            inventory.select(job, None, Some(old), None, |_| panic!("unexpected probe"))?;
            panic!("must reject a missing camera")
        });
        wait_until(|| app.startup.workers.load(Ordering::Acquire) == 0);
        app.poll_discovery(&ctx);
        let frame = paint(&mut app, &ctx, None);
        assert!(has_text(&frame, "Choose a connected camera"));
        assert!(has_text(&frame, &format!("Use {}", new.name)));
        assert!(!has_text(&frame, "Connect your Insta360 Link"));
        assert_eq!(app.connected_cameras, vec![new]);
        assert!(matches!(app.selected_device, DeviceSelection::Simulate(_)));
        assert!(app.video_engine.active_capture_device().is_none());
    }

    #[test]
    fn refresh_while_disconnected_never_selects_a_replacement() {
        let ctx = Context::default();
        crate::theme::configure(&ctx);
        let (mut app, camera, _) = connected_fixture();
        app.startup.usb.key = Some("original".into());
        app.usb_disconnected();
        let other = camera.camera_info().clone();
        // Refresh with no device, then refresh with a replacement on the same port.
        for cameras in [vec![], vec![other.clone()]] {
            let inventory = Inventory {
                keys: vec![Some("replacement".into()); cameras.len()],
                cameras,
            };
            let replacement = camera.clone();
            app.discover_with(&ctx, None, move |job, target, preferred, old| {
                if let Some(selected) = inventory.select(job, target, preferred, old, |_| None)? {
                    let info = selected.cameras[selected.index].clone();
                    job.send(Event::Devices(selected.cameras, info, Ok(vec![])));
                    return read_session(GuiTransport::Mock(replacement), job).map(Some);
                }
                Ok(None)
            });
            wait_until(|| app.startup.workers.load(Ordering::Acquire) == 0);
            app.poll_discovery(&ctx);
            assert!(!app.has_camera_controls());
        }
        let frame = paint(&mut app, &ctx, None);
        assert!(has_text(&frame, &format!("Use {}", other.name)));
    }

    #[test]
    fn reconnect_waits_for_firmware_identity_and_the_video_interface() {
        let ctx = Context::default();
        let (mut app, camera, devices) = connected_fixture();
        let info = camera.camera_info().clone();
        app.state.preview_open = false;
        app.startup.usb.key = Some(info.unique_id.clone());
        app.usb_disconnected();
        let inventory = Inventory {
            cameras: vec![info.clone()],
            keys: vec![None],
        };
        app.discover_with(&ctx, None, move |job, target, preferred, old| {
            let ready = std::cell::Cell::new(false);
            let Some(selected) = inventory.select(job, target, preferred, old, |_| {
                ready
                    .replace(true)
                    .then(|| GuiTransport::Mock(camera.clone()))
            })?
            else {
                return Ok(None);
            };
            let selected_camera = selected.cameras[selected.index].clone();
            let mut scans = [vec![], devices].into_iter();
            discover(
                job,
                selected.cameras,
                selected_camera,
                selected.transport,
                true,
                || Ok(scans.next().expect("stop once the device is ready")),
            )
        });
        wait_until(|| app.startup.workers.load(Ordering::Acquire) == 0);
        app.poll_discovery(&ctx);
        assert!(app.has_camera_controls());
        assert!(app
            .video_engine
            .capture_device_for(&info, &app.connected_cameras)
            .is_some());
        assert!(app.video_engine.active_capture_device().is_none());
    }

    #[test]
    fn usb_reconnect_requires_a_unique_match_and_preserves_a_paused_preview() {
        let ctx = Context::default();
        crate::theme::configure(&ctx);
        let (mut app, camera, _) = connected_fixture();
        let info = camera.camera_info().clone();
        app.state.preview_open = false;
        app.startup.usb.key = Some(info.unique_id.clone());
        app.usb_disconnected();
        assert!(!app.has_camera_controls());
        assert!(app.video_engine.active_capture_device().is_none());

        // The replacement occupies the old USB address. Only the original
        // reports the expected identity via the read-only firmware probe.
        let mut returned = info.clone();
        returned.device_address += 1;
        returned.unique_id.push('b');
        for duplicate in [true, false] {
            let at_old_port = if duplicate {
                info.unique_id.clone()
            } else {
                "another".into()
            };
            let inventory = Inventory {
                cameras: vec![info.clone(), returned.clone()],
                keys: vec![Some(at_old_port), None],
            };
            let probe = camera.clone();
            app.discover_with(&ctx, None, move |job, target, preferred, old| {
                let found = inventory.select(job, target, preferred, old, |_| {
                    Some(GuiTransport::Mock(probe.clone()))
                })?;
                let Some(selected) = found else {
                    return Ok(None);
                };
                let camera = selected.cameras[selected.index].clone();
                job.send(Event::Devices(selected.cameras, camera, Ok(vec![])));
                read_session(selected.transport.unwrap(), job).map(Some)
            });
            wait_until(|| app.startup.workers.load(Ordering::Acquire) == 0);
            app.poll_discovery(&ctx);
            if duplicate {
                assert!(has_text(
                    &paint(&mut app, &ctx, None),
                    "Choose a connected camera"
                ));
                assert!(!app.has_camera_controls());
            }
        }
        assert_eq!(app.selected_device, DeviceSelection::Usb(returned));
        assert!(app.has_camera_controls());
        assert!(has_text(&paint(&mut app, &ctx, None), "Preview paused"));
        assert!(app.video_engine.active_capture_device().is_none());
        assert!(camera.command_log().is_empty());
    }
}
