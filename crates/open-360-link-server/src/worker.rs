//! One camera thread owns command order and relative-motion ownership. A
//! release can preempt tracking waits and snapshots, never an in-flight write.
use super::*;
use std::sync::{mpsc, Weak};
use std::time::{Duration, Instant};
use tokio::sync::{oneshot, OwnedSemaphorePermit, Semaphore};

pub(super) type Reply = (StatusCode, Json<CommandReply>);
pub(super) type Capture = (u64, Arc<CameraStateSnapshot>);
type ResponseTx = oneshot::Sender<(Outcome, Capture)>;
type Outcome = Result<(), CommandError>;

#[derive(Clone)]
pub(super) struct Camera {
    pub active: Arc<DiscoveredCamera>,
    pub simulated: bool,
    queue: mpsc::Sender<Event>,
    capacity: Arc<Semaphore>,
}

pub(super) struct Client {
    id: Arc<()>,
    queue: mpsc::Sender<Event>,
}

impl Drop for Client {
    fn drop(&mut self) {
        let _ = self.queue.send(Event::Disconnect(Arc::downgrade(&self.id)));
    }
}

enum Event {
    Command(Request),
    Disconnect(Weak<()>),
}

struct Request {
    command: WsClientMessage,
    client: Option<Weak<()>>,
    reply: ResponseTx,
    _permit: Option<OwnedSemaphorePermit>,
}

impl Request {
    fn disconnected(&self) -> bool {
        match &self.client {
            Some(id) => id.strong_count() == 0,
            // A dropped HTTP handler has no socket owner to stop its movement.
            // Still deliver releases, even when nobody will read their replies.
            None => {
                self.reply.is_closed()
                    && matches!(&self.command, WsClientMessage::Ptz(req) if req.moving() == Some(true))
            }
        }
    }
}

impl WsClientMessage {
    fn is_release(&self) -> bool {
        let Self::Ptz(req) = self else { return false };
        // A combined settings request must keep its validation and write order.
        let moving = req.moving();
        (req.stop || moving == Some(false))
            && moving != Some(true)
            && validate_directions(req.pan_dir.unwrap_or(0), req.tilt_dir.unwrap_or(0)).is_ok()
            && *req
                == PtzRequest {
                    stop: req.stop,
                    pan_dir: req.pan_dir,
                    pan_speed: req.pan_speed,
                    tilt_dir: req.tilt_dir,
                    tilt_speed: req.tilt_speed,
                    ..Default::default()
                }
    }
}

impl Camera {
    pub fn new<T: UvcControlTransport + 'static>(
        state: Arc<Mutex<Insta360CameraController<T>>>,
        simulated: bool,
    ) -> Self {
        let active = Arc::new(
            state
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .camera_info()
                .clone(),
        );
        let (queue, events) = mpsc::channel();
        std::thread::spawn(move || {
            let mut worker = Worker {
                events,
                pending: Vec::new(),
                responses: Vec::new(),
                revision: 0,
                owner: None,
            };
            while let Some(event) = worker.next() {
                let ctrl = state.lock().unwrap_or_else(|p| p.into_inner());
                worker.handle(&ctrl, event);
                worker.respond(&ctrl);
            }
        });
        Self {
            queue,
            capacity: Arc::new(Semaphore::new(128)),
            active,
            simulated,
        }
    }

    pub fn client(&self) -> Client {
        Client {
            id: Arc::new(()),
            queue: self.queue.clone(),
        }
    }

    pub fn submit(
        &self,
        command: WsClientMessage,
        client: Option<&Client>,
    ) -> Result<oneshot::Receiver<(Outcome, Capture)>, StatusCode> {
        // Reserve access for releases and disconnects even if the command
        // backlog has filled while the camera is unresponsive.
        let permit = if command.is_release() {
            None
        } else {
            Some(
                self.capacity
                    .clone()
                    .try_acquire_owned()
                    .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?,
            )
        };
        let (reply, result) = oneshot::channel();
        self.queue
            .send(Event::Command(Request {
                client: client.map(|c| Arc::downgrade(&c.id)),
                command,
                reply,
                _permit: permit,
            }))
            .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
        Ok(result)
    }

    pub async fn run(&self, command: WsClientMessage) -> Result<Reply, StatusCode> {
        let (result, (_, state)) = self
            .submit(command, None)?
            .await
            .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
        Ok(command_reply(result, Arc::unwrap_or_clone(state)))
    }
}

struct Worker {
    events: mpsc::Receiver<Event>,
    pending: Vec<Request>,
    responses: Vec<(ResponseTx, Outcome)>,
    revision: u64,
    owner: Option<Weak<()>>,
}

impl Worker {
    fn next(&mut self) -> Option<Event> {
        if self.pending.is_empty() {
            self.events.recv().ok()
        } else {
            Some(Event::Command(self.pending.remove(0)))
        }
    }

    fn stop<T: UvcControlTransport>(&mut self, ctrl: &Insta360CameraController<T>) {
        if let Err(error) = stop_motion(ctrl) {
            tracing::warn!("Failed to stop remote gimbal movement: {error}");
        } else {
            self.owner = None;
        }
    }

    fn handle<T: UvcControlTransport>(
        &mut self,
        ctrl: &Insta360CameraController<T>,
        event: Event,
    ) -> bool {
        let request = match event {
            Event::Disconnect(client) => {
                if self.owner.as_ref().is_some_and(|id| id.ptr_eq(&client)) {
                    self.stop(ctrl);
                    return true;
                }
                return false;
            }
            Event::Command(request) if request.disconnected() => return false,
            Event::Command(request) => request,
        };
        let result = match request.command {
            WsClientMessage::GetState => Ok(()),
            WsClientMessage::Ptz(req) => {
                let moving = req.moving();
                let result = apply_ptz(ctrl, &req).map_err(CommandError::from);
                if result.is_ok() && (req.stop || moving.is_some()) {
                    self.owner = if moving == Some(true) {
                        request.client
                    } else {
                        None
                    };
                } else if moving == Some(true)
                    && result
                        .as_ref()
                        .is_err_and(|e| e.status() != StatusCode::BAD_REQUEST)
                {
                    // A timed-out move may already be driving the motor.
                    // Send the stop before even the first snapshot getter.
                    self.stop(ctrl);
                }
                result
            }
            WsClientMessage::Mode(req) => {
                apply_mode_with_wait(ctrl, &req, |delay| self.wait(ctrl, delay))
                    .map_err(CommandError::from)
            }
            WsClientMessage::Preset(req) => apply_preset(ctrl, &req),
            WsClientMessage::Image(req) => apply_image(ctrl, &req).map_err(CommandError::from),
            WsClientMessage::Tracking(req) => {
                apply_tracking(ctrl, &req).map_err(CommandError::from)
            }
            WsClientMessage::Audio(req) => apply_audio(ctrl, &req).map_err(CommandError::from),
            WsClientMessage::System(req) => apply_system(ctrl, &req).map_err(CommandError::from),
        };
        self.responses.push((request.reply, result));
        true
    }

    // Ordinary requests stay FIFO. A release must never allow a press that
    // was still queued (for example during tracking) to start the motor later.
    fn interrupt<T: UvcControlTransport>(
        &mut self,
        ctrl: &Insta360CameraController<T>,
        event: Event,
    ) -> bool {
        if let Event::Command(request) = event {
            if request.disconnected() {
                return false;
            }
            if !request.command.is_release() {
                self.pending.push(request);
                return false;
            }
            for stale in self.pending.extract_if(
                ..,
                |r| matches!(&r.command, WsClientMessage::Ptz(req) if req.moving() == Some(true)),
            ) {
                self.responses
                    .push((stale.reply, Err(CommandError::Released)));
            }
            self.handle(ctrl, Event::Command(request))
        } else {
            self.handle(ctrl, event)
        }
    }

    fn wait<T: UvcControlTransport>(
        &mut self,
        ctrl: &Insta360CameraController<T>,
        delay: Duration,
    ) {
        let until = Instant::now() + delay;
        while let Some(remaining) = until.checked_duration_since(Instant::now()) {
            let Ok(event) = self.events.recv_timeout(remaining) else {
                break;
            };
            if self.interrupt(ctrl, event) {
                self.respond(ctrl);
            }
        }
    }

    fn respond<T: UvcControlTransport>(&mut self, ctrl: &Insta360CameraController<T>) {
        let Some((first, outcome)) = self.responses.pop() else {
            return;
        };
        let snapshot = loop {
            let mut interrupted = || {
                while let Ok(event) = self.events.try_recv() {
                    if self.interrupt(ctrl, event) {
                        return true;
                    }
                }
                false
            };
            if let Some(snapshot) = snapshot_until_stop(ctrl, &mut interrupted) {
                // A release may also have arrived during the final getter.
                if !interrupted() {
                    break snapshot;
                }
            }
        };
        self.revision += 1;
        let capture = (self.revision, Arc::new(snapshot));
        for (reply, result) in self.responses.drain(..) {
            let _ = reply.send((result, capture.clone()));
        }
        let _ = first.send((outcome, capture));
    }
}
