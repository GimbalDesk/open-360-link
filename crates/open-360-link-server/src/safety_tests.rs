use super::*;
use axum::{
    body::{to_bytes, Body},
    http::{header, Request},
};
use futures_util::{SinkExt, StreamExt};
use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, AtomicU16, AtomicUsize, Ordering};
use std::time::Duration;
use tokio::sync::mpsc;
use tokio_tungstenite::{connect_async, tungstenite::Message};
use tower::ServiceExt;

#[derive(Debug, PartialEq)]
enum Transfer {
    Move(Vec<u8>),
    Poll,
    Blocked,
    Read,
}

struct Link {
    info: DiscoveredCamera,
    events: mpsc::UnboundedSender<Transfer>,
    fail_move: bool,
    stop_errors: AtomicUsize,
    zoom: AtomicU16,
    polled: AtomicBool,
    hold_status: Mutex<Option<std::sync::mpsc::Receiver<()>>>,
}

impl UvcControlTransport for Link {
    fn camera_info(&self) -> &DiscoveredCamera {
        &self.info
    }

    fn set_cur(&self, unit: u8, selector: u8, data: &[u8]) -> Result<(), TransportError> {
        if unit == self.info.unit_ids.input_terminal_id && selector == 0x0b {
            self.zoom.store(
                u16::from_le_bytes(data.try_into().unwrap()),
                Ordering::Relaxed,
            );
        }
        if unit == self.info.unit_ids.extension_unit_id && selector == 0x16 {
            let _ = self.events.send(Transfer::Move(data.to_vec()));
            let stop = data == [0, 1, 0, 1];
            if (self.fail_move && !stop)
                || (stop
                    && self
                        .stop_errors
                        .try_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_sub(1))
                        .is_ok())
            {
                return Err(TransportError::Usb("transfer timed out".into()));
            }
        }
        Ok(())
    }

    fn get_req(
        &self,
        _: UvcRequest,
        unit: u8,
        selector: u8,
        len: usize,
    ) -> Result<Vec<u8>, TransportError> {
        if unit == self.info.unit_ids.input_terminal_id && selector == 0x0b {
            return Ok(self.zoom.load(Ordering::Relaxed).to_le_bytes().to_vec());
        }
        if unit == self.info.unit_ids.extension_unit2_id && selector == 0x18 {
            let _ = self.events.send(Transfer::Poll);
            // Supply a tracking target on the next poll so we can also
            // verify that the mode change and ordered replies finish.
            if self.polled.swap(true, Ordering::Relaxed) {
                let mut target = vec![0; len];
                target[..9].copy_from_slice(&[1, 0, 0, 0, 0, 100, 0, 100, 0]);
                return Ok(target);
            }
        } else if unit == self.info.unit_ids.extension_unit_id && selector == 0x0b {
            if let Some(resume) = self.hold_status.lock().unwrap().take() {
                let _ = self.events.send(Transfer::Blocked);
                resume.recv_timeout(Duration::from_secs(2)).unwrap();
                // This was the state before release. It must not be used for
                // either reply once the pending read finishes.
                return Ok(vec![1; len]);
            }
        } else {
            let _ = self.events.send(Transfer::Read);
        }
        Ok(vec![0; len])
    }
}

fn remote(
    fail_move: bool,
    hold_status: Option<std::sync::mpsc::Receiver<()>>,
) -> (Router, mpsc::UnboundedReceiver<Transfer>) {
    remote_with_errors(fail_move, hold_status, 0)
}

fn remote_with_errors(
    fail_move: bool,
    hold_status: Option<std::sync::mpsc::Receiver<()>>,
    stop_errors: usize,
) -> (Router, mpsc::UnboundedReceiver<Transfer>) {
    let (events, rx) = mpsc::unbounded_channel();
    let mut info = MockCameraTransport::new(CameraModel::Link2)
        .camera_info()
        .clone();
    info.unique_id = "fixture-link-2".into();
    let camera = Link {
        info,
        events,
        fail_move,
        stop_errors: AtomicUsize::new(stop_errors),
        zoom: AtomicU16::new(100),
        polled: AtomicBool::new(false),
        hold_status: Mutex::new(hold_status),
    };
    let ctrl = Insta360CameraController::new(camera);
    (router(Camera::new(Arc::new(Mutex::new(ctrl)), true)), rx)
}

fn ptz(json: &'static str) -> Request<Body> {
    Request::post("/api/ptz")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(json))
        .unwrap()
}

#[tokio::test]
async fn release_interrupts_an_in_flight_snapshot_and_refreshes_both_replies() {
    let (release, resume) = std::sync::mpsc::channel();
    let (app, mut events) = remote(false, Some(resume));
    let movement = app.clone().oneshot(ptz(r#"{"pan_speed":7,"pan_dir":1}"#));
    tokio::pin!(movement);
    assert!(futures_util::poll!(&mut movement).is_pending());
    assert_eq!(
        events.recv().await.unwrap(),
        Transfer::Move(vec![1, 7, 0, 1])
    );
    tokio::time::timeout(Duration::from_secs(2), async {
        while events.recv().await.unwrap() != Transfer::Blocked {}
    })
    .await
    .expect("snapshot did not reach device status");
    let stop = app.oneshot(ptz(r#"{"stop":true}"#));
    tokio::pin!(stop);
    assert!(futures_util::poll!(&mut stop).is_pending());
    release.send(()).unwrap();
    assert_eq!(
        events.recv().await.unwrap(),
        Transfer::Move(vec![0, 1, 0, 1])
    );
    for response in [movement.await.unwrap(), stop.await.unwrap()] {
        assert_eq!(response.status(), StatusCode::OK);
        let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        let reply: Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(reply["device_status"], 0);
    }
}

#[tokio::test]
async fn uncertain_move_stops_before_reading_error_state() {
    let (app, mut events) = remote(true, None);
    let response = app
        .oneshot(ptz(r#"{"pan_speed":7,"pan_dir":1}"#))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::BAD_GATEWAY);
    let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let reply: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(reply["state"]["model"], "Link2");
    assert_eq!(events.try_recv().unwrap(), Transfer::Move(vec![1, 7, 0, 1]));
    assert_eq!(events.try_recv().unwrap(), Transfer::Move(vec![0, 1, 0, 1]));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn release_interrupts_tracking_without_waiting_for_its_reply() {
    let (app, mut events) = remote(false, None);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("ws://{}/ws", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let (mut client, _) = connect_async(&url).await.unwrap();
    client.next().await.unwrap().unwrap();
    let cmd = |v: Value| Message::Text(v.to_string().into());
    client
        .send(cmd(json!({"type":"ptz","pan_speed":7,"pan_dir":1})))
        .await
        .unwrap();
    client.next().await.unwrap().unwrap();
    client
        .send(cmd(json!({"type":"mode","mode":"AutoTracking"})))
        .await
        .unwrap();
    tokio::time::timeout(Duration::from_secs(2), async {
        while events.recv().await.unwrap() != Transfer::Poll {}
    })
    .await
    .expect("tracking never started");
    // The operator changes direction and releases before tracking finishes.
    // The old movement must stop and the queued one must never start.
    client
        .send(cmd(json!({"type":"ptz","pan_speed":5,"pan_dir":-1})))
        .await
        .unwrap();
    client
        .send(cmd(json!({"type":"ptz","stop":true})))
        .await
        .unwrap();
    assert_eq!(
        tokio::time::timeout(Duration::from_secs(1), events.recv())
            .await
            .unwrap()
            .unwrap(),
        Transfer::Move(vec![0, 1, 0, 1])
    );
    tokio::time::timeout(Duration::from_secs(2), async {
        for status in [None, Some(409), None] {
            let msg = client.next().await.unwrap().unwrap();
            let reply: Value = serde_json::from_slice(&msg.into_data()).unwrap();
            assert_eq!(reply["status"].as_u64(), status);
            let state = reply.get("state").unwrap_or(&reply);
            assert_eq!(state["model"], "Link2");
        }
    })
    .await
    .expect("missing or out-of-order replies");
    while let Ok(event) = events.try_recv() {
        assert!(
            !matches!(event, Transfer::Move(_)),
            "stale movement: {event:?}"
        );
    }
    server.abort();
}

#[tokio::test]
async fn remote_retries_a_failed_release_before_reading_camera_state() {
    for (errors, status, attempts) in [(1, StatusCode::OK, 2), (10, StatusCode::BAD_GATEWAY, 3)] {
        let (app, mut events) = remote_with_errors(false, None, errors);
        let response = app
            .clone()
            .oneshot(ptz(r#"{"pan_speed":7,"pan_dir":1}"#))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        while events.try_recv().is_ok() {}
        let response = app.oneshot(ptz(r#"{"stop":true}"#)).await.unwrap();
        assert_eq!(response.status(), status);
        for _ in 0..attempts {
            assert_eq!(events.try_recv().unwrap(), Transfer::Move(vec![0, 1, 0, 1]));
        }
        assert_eq!(events.try_recv().unwrap(), Transfer::Read);
    }
}

#[tokio::test]
async fn cancelled_http_handlers_discard_queued_moves_but_keep_releases() {
    for (command, expected) in [
        (r#"{"pan_speed":7,"pan_dir":1}"#, vec![]),
        (r#"{"stop":true}"#, vec![vec![0, 1, 0, 1]]),
    ] {
        let (release, resume) = std::sync::mpsc::channel();
        let (app, mut events) = remote(false, Some(resume));
        let state = || {
            app.clone()
                .oneshot(Request::get("/api/state").body(Body::empty()).unwrap())
        };
        let first = state();
        tokio::pin!(first);
        assert!(futures_util::poll!(&mut first).is_pending());
        while events.recv().await.unwrap() != Transfer::Blocked {}
        let mut queued = Box::pin(app.clone().oneshot(ptz(command)));
        assert!(futures_util::poll!(&mut queued).is_pending());
        drop(queued);
        release.send(()).unwrap();
        assert_eq!(first.await.unwrap().status(), StatusCode::OK);
        assert_eq!(state().await.unwrap().status(), StatusCode::OK);
        let mut writes = Vec::new();
        while let Ok(event) = events.try_recv() {
            if let Transfer::Move(data) = event {
                writes.push(data);
            }
        }
        assert_eq!(writes, expected);
    }
}

#[tokio::test]
async fn websocket_release_does_not_roll_back_an_earlier_zoom_reply() {
    let (release, resume) = std::sync::mpsc::channel();
    let (app, mut events) = remote(false, Some(resume));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("ws://{}/ws", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let (mut client, _) = connect_async(&url).await.unwrap();
    while events.recv().await.unwrap() != Transfer::Blocked {}
    for command in [
        json!({"type":"ptz","zoom":250}),
        json!({"type":"ptz","pan_speed":7,"pan_dir":1}),
        json!({"type":"ptz","stop":true}),
    ] {
        client
            .send(Message::Text(command.to_string().into()))
            .await
            .unwrap();
    }
    // Pong proves the server has queued all commands before we unblock the getter.
    client
        .send(Message::Ping(Default::default()))
        .await
        .unwrap();
    assert!(matches!(
        tokio::time::timeout(Duration::from_secs(1), client.next())
            .await
            .unwrap()
            .unwrap()
            .unwrap(),
        Message::Pong(_)
    ));
    release.send(()).unwrap();
    assert_eq!(
        events.recv().await.unwrap(),
        Transfer::Move(vec![0, 1, 0, 1])
    );
    for (status, zoom) in [(None, 100), (None, 250), (Some(409), 250), (None, 250)] {
        let msg = client.next().await.unwrap().unwrap();
        let reply: Value = serde_json::from_slice(&msg.into_data()).unwrap();
        assert_eq!(reply["status"].as_u64(), status);
        assert_eq!(reply.get("state").unwrap_or(&reply)["zoom"], zoom);
    }
    server.abort();
}
