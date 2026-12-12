use axum::{
    body::{to_bytes, Body},
    http::{header, Method, Request, StatusCode},
    response::Response,
    Router,
};
use futures_util::{SinkExt, StreamExt};
use open_360_link_protocol::CameraModel;
use open_360_link_server::{build_router, new_mock_state, ServerTransport};
use serde_json::{json, Value};
use tokio_tungstenite::{connect_async, tungstenite::Message};
use tower::ServiceExt;

fn remote() -> Router {
    build_router(new_mock_state(CameraModel::Link2))
}

async fn request(app: &Router, method: Method, path: &str, body: Option<Value>) -> Response {
    let mut request = Request::builder().method(method.clone()).uri(path);
    let body = if let Some(json) = body {
        request = request.header(header::CONTENT_TYPE, "application/json");
        Body::from(json.to_string())
    } else {
        Body::empty()
    };
    let response = app
        .clone()
        .oneshot(request.body(body).unwrap())
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK, "{method} {path}");
    response
}

async fn post(app: &Router, path: &str, body: Value) {
    request(app, Method::POST, path, Some(body)).await;
}

async fn state(app: &Router) -> Value {
    let response = request(app, Method::GET, "/api/state", None).await;
    assert_eq!(response.headers()[header::CONTENT_TYPE], "application/json");
    let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    serde_json::from_slice(&body).unwrap()
}

#[tokio::test]
async fn remote_opens_with_the_connected_camera_state() {
    let app = remote();
    let response = request(&app, Method::GET, "/", None).await;

    assert!(response.headers()[header::CONTENT_TYPE]
        .to_str()
        .unwrap()
        .starts_with("text/html"));
    let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    assert!(std::str::from_utf8(&body)
        .unwrap()
        .contains("Insta360 Link Remote"));

    let cameras = request(&app, Method::GET, "/api/cameras", None).await;
    let body = to_bytes(cameras.into_body(), usize::MAX).await.unwrap();
    let cameras: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(cameras["connected"], json!([cameras["active"]]));
    assert_eq!(cameras["active"]["model"], "Link2");

    let snapshot = state(&app).await;
    assert_eq!(snapshot["model"], "Link2");
    assert_eq!(snapshot["zoom"], 100);
}

#[tokio::test]
async fn disconnect_stops_only_the_socket_that_still_controls_movement() {
    let camera = new_mock_state(CameraModel::Link2);
    let app = build_router(camera.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("ws://{}/ws", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let writes = || {
        let ctrl = camera.lock().unwrap();
        let ServerTransport::Mock(mock) = ctrl.transport() else {
            unreachable!()
        };
        mock.command_log()
            .into_iter()
            .filter(|(_, _, selector, _)| *selector == 0x0b)
            .map(|(_, _, _, data)| data)
            .collect::<Vec<_>>()
    };
    let mut clients = Vec::new();
    for speed in [3, 5] {
        let (mut client, _) = connect_async(&url).await.unwrap();
        client.next().await.unwrap().unwrap();
        let cmd = json!({"type": "ptz", "pan_dir": 1, "pan_speed": speed});
        client
            .send(Message::Text(cmd.to_string().into()))
            .await
            .unwrap();
        client.next().await.unwrap().unwrap();
        clients.push(client);
    }
    // Wait for the server to close the first connection before checking for a stray stop.
    let mut first = clients.remove(0);
    first.close(None).await.unwrap();
    tokio::time::timeout(std::time::Duration::from_secs(2), async {
        while let Some(Ok(_)) = first.next().await {}
    })
    .await
    .expect("server did not close the first connection");
    assert_eq!(writes(), [vec![1, 3, 0, 1], vec![1, 5, 0, 1]]);
    drop(clients);
    tokio::time::timeout(std::time::Duration::from_secs(2), async {
        while writes().len() < 3 {
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
    })
    .await
    .expect("missing stop after disconnect");
    assert_eq!(writes()[2], [0, 1, 0, 1]);
    server.abort();
}

#[tokio::test]
async fn remote_adjusts_framing_and_saves_a_preset() {
    let app = remote();
    post(
        &app,
        "/api/ptz",
        json!({"pan_arcsec": 36000, "tilt_arcsec": -18000, "zoom": 250}),
    )
    .await;

    let snapshot = state(&app).await;
    assert_eq!(snapshot["pan_arcsec"], 36000);
    assert_eq!(snapshot["tilt_arcsec"], -18000);
    assert_eq!(snapshot["zoom"], 250);
    assert_eq!(snapshot["real_zoom"], 250);

    post(
        &app,
        "/api/mode",
        json!({"mode": "DeskView", "pitch": -450, "zoom": 150}),
    )
    .await;
    let snapshot = state(&app).await;
    assert_eq!(snapshot["video_mode"], "DeskView");
    assert_eq!(snapshot["video_aux"]["pitch"], -450);

    post(&app, "/api/preset", json!({"action": "save", "index": 3})).await;
    let snapshot = state(&app).await;
    let slots = snapshot["preset_flags"]["slot_mask"].as_u64().unwrap();
    assert_ne!(slots & (1 << 3), 0);
}

#[tokio::test]
async fn remote_updates_image_tracking_audio_and_privacy() {
    let app = remote();
    post(
        &app,
        "/api/image",
        json!({
            "brightness": 75, "contrast": 65, "wb_auto": false,
            "saturation": 64, "sharpness": 23,
            "wb_kelvin": 5600, "hdr": true, "filter_mode": "Warm",
        }),
    )
    .await;
    let snapshot = state(&app).await;
    assert_eq!(snapshot["brightness"], 75);
    assert_eq!(snapshot["contrast"], 65);
    assert_eq!(snapshot["saturation"], 64);
    assert_eq!(snapshot["sharpness"], 23);
    assert_eq!(snapshot["wb_auto"], false);
    assert_eq!(snapshot["wb_kelvin"], 5600);
    assert_eq!(snapshot["filter_mode"], "Warm");
    assert!(snapshot["extend_functions"]
        .as_array()
        .unwrap()
        .contains(&json!(["Hdr", true])));

    post(
        &app,
        "/api/tracking",
        json!({
            "track_speed": "Fast", "composition_style": "WholeBody",
            "gesture_binding": ["Palm", "AutoFraming"],
        }),
    )
    .await;
    let snapshot = state(&app).await;
    assert_eq!(snapshot["track_speed"], "Fast");
    assert_eq!(snapshot["composition_style"], "WholeBody");
    assert!(snapshot["gesture_bindings"]
        .as_array()
        .unwrap()
        .contains(&json!(["Palm", "AutoFraming"])));

    post(
        &app,
        "/api/audio",
        json!({"audio_mode": "VoiceSuppression"}),
    )
    .await;
    post(
        &app,
        "/api/system",
        json!({"privacy_mode": true, "horizontal_correction": false}),
    )
    .await;
    let snapshot = state(&app).await;
    assert_eq!(snapshot["audio_mode"], "VoiceSuppression");
    assert_eq!(snapshot["privacy_mode"], true);
    assert_eq!(snapshot["horizontal_correction"], false);
}

#[tokio::test]
async fn invalid_settings_leave_the_previous_shot_intact() {
    let app = remote();
    post(&app, "/api/ptz", json!({"pan_arcsec": 36000, "zoom": 400})).await;
    post(&app, "/api/preset", json!({"action": "save", "index": 5})).await;
    let original = state(&app).await;
    for (path, command, field) in [
        ("/api/ptz", json!({"pan_arcsec": 0, "zoom": 401}), "zoom"),
        (
            "/api/ptz",
            json!({"reset_gimbal": true, "tilt_dir": -2}),
            "direction",
        ),
        ("/api/ptz", json!({"zoom": 100, "roll": 1801}), "roll"),
        (
            "/api/ptz",
            json!({"auto_focus": false, "focus": 101}),
            "focus",
        ),
        ("/api/mode", json!({"mode": "DeskView", "zoom": 99}), "zoom"),
        (
            "/api/preset",
            json!({"action": "recall", "index": 6}),
            "preset",
        ),
        (
            "/api/image",
            json!({"contrast": 70, "sharpness": 101}),
            "sharpness",
        ),
    ] {
        let response = app
            .clone()
            .oneshot(
                Request::post(path)
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(command.to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::BAD_REQUEST, "{command}");
        let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        let reply: Value = serde_json::from_slice(&body).unwrap();
        assert!(
            reply["error"].as_str().unwrap().contains(field),
            "{command}"
        );
        assert_eq!(reply["state"], original, "{command}");
    }
}

#[tokio::test]
async fn remote_reports_unsupported_control_with_current_state() {
    let app = build_router(new_mock_state(CameraModel::Link));
    let response = app
        .clone()
        .oneshot(
            Request::post("/api/image")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(r#"{"brightness":75,"filter_mode":"Warm"}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
    let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let error: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(error["status"], 422);
    assert!(error["error"].as_str().unwrap().contains("hardware filter"));
    assert_eq!(error["state"]["model"], "Link");
    assert_eq!(error["state"]["brightness"], 75);
    assert_eq!(error["state"]["filter_mode"], "None");
    assert_eq!(state(&app).await, error["state"]);
}
