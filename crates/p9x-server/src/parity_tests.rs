use crate::{AppPaths, AppState, build_app};
use serde_json::{Value, json};
use std::{net::SocketAddr, time::Duration};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    time::timeout,
};

async fn post(addr: SocketAddr, path: &str, payload: Value) -> (u16, Value) {
    let body = payload.to_string();
    let mut stream = TcpStream::connect(addr).await.unwrap();
    let request = format!(
        "POST {path} HTTP/1.1\r\nHost: {addr}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    stream.write_all(request.as_bytes()).await.unwrap();
    let mut response = String::new();
    timeout(Duration::from_secs(5), stream.read_to_string(&mut response))
        .await
        .unwrap()
        .unwrap();
    let (headers, body) = response.split_once("\r\n\r\n").unwrap();
    let status = headers.split_whitespace().nth(1).unwrap().parse().unwrap();
    (status, serde_json::from_str(body).unwrap())
}

#[tokio::test]
async fn repaired_routes_persist_state_emit_alert_events_and_report_unavailable_operations() {
    let root = std::env::temp_dir().join(p9x_core::short_id("p9x-parity"));
    let mut paths = AppPaths::new(&root);
    paths.kids_shorts_base_dir = root.join("kids");
    let mut state = AppState::bootstrap(paths.clone()).unwrap();
    let llm = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let mock_url = format!("http://{}", llm.local_addr().unwrap());
    state.llm = p9x_core::LlmClient::new(Some(mock_url.clone()), None);
    state.tts = p9x_core::TtsClient::new(Some(mock_url));
    let reference_dir = paths.voice_studio_out_dir.clone();
    let llm_task = tokio::spawn(async move {
        let app = axum::Router::new()
            .route("/v1/chat/completions", axum::routing::post(|| async {
                axum::http::StatusCode::SERVICE_UNAVAILABLE
            }))
            .route("/clone", axum::routing::post(move |axum::Json(payload): axum::Json<Value>| async move {
                let file = std::path::Path::new(payload["audio_path"].as_str().unwrap());
                assert_eq!(file.parent(), Some(reference_dir.as_path()));
                assert_eq!(std::fs::read(file).unwrap(), vec![42; 2048]);
                assert_eq!(payload["name"], "Voz de prueba");
                assert_eq!(payload["ref_text"], "Lectura de prueba");
                axum::Json(json!({"status": "ok", "voice": {"id": "fixture"}, "voices": [{"id": "fixture"}]}))
            }));
        axum::serve(llm, app).await.unwrap();
    });

    let mut overlay = state.bus.subscribe_overlay();
    state
        .alerts
        .register_listener("manual", "fixture", "", false, true)
        .unwrap();
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        axum::serve(listener, build_app(state)).await.unwrap();
    });

    let (_, added) = post(
        addr,
        "/api/growth/targets",
        json!({
            "id": "fixture", "handle": "fixture",
            "autopilot": {"enabled": true, "legacyField": 7}
        }),
    )
    .await;
    assert_eq!(added["target"]["id"], "fixture");
    let cooldown = "/api/growth/targets/fixture/cooldown";
    let (code, result) = post(addr, cooldown, json!({"hours": 1})).await;
    assert_eq!(code, 200);
    let persisted = p9x_core::AccountStore::load(paths.clone())
        .unwrap()
        .snapshot();
    let autopilot = &persisted.growth_targets[0].autopilot;
    assert_eq!(autopilot, &result["target"]["autopilot"]);
    assert_eq!(autopilot["status"], "cooldown");
    assert_eq!(autopilot["legacyField"], 7);
    assert!(autopilot["cooldownUntil"].is_string());
    assert_eq!(autopilot["cooldownUntil"], autopilot["nextRunAt"]);
    let (_, cleared) = post(addr, cooldown, json!({"hours": 0})).await;
    assert_eq!(cleared["target"]["autopilot"]["status"], "waiting");
    assert!(cleared["target"]["autopilot"]["cooldownUntil"].is_null());

    let (_, pack) = post(
        addr,
        "/api/growth/clips/ai-suggest",
        json!({"sourceTitle": "Partida de prueba"}),
    )
    .await;
    assert!(!pack["hookText"].as_str().unwrap().is_empty());
    assert!(!pack["hashtags"].as_array().unwrap().is_empty());
    assert_eq!(pack["aiUsed"], false);

    let route = "/api/voice-studio/clone";
    let (code, _) = post(
        addr,
        route,
        json!({"name": "Voz de prueba", "audioBase64": "!"}),
    )
    .await;
    assert_eq!(code, 400);
    use base64::{Engine, engine::general_purpose::STANDARD};
    let (code, cloned) = post(
        addr,
        route,
        json!({
            "name": "Voz de prueba", "filename": "recording.ogg",
            "refText": "Lectura de prueba", "audioBase64": STANDARD.encode(vec![42; 2048]),
        }),
    )
    .await;
    assert_eq!(code, 200);
    assert_eq!(cloned["voice"]["id"], "fixture");
    assert_eq!(cloned["voices"][0]["id"], "fixture");
    assert_eq!(
        std::fs::read_dir(&paths.voice_studio_out_dir)
            .unwrap()
            .count(),
        0
    );

    let (_, disconnected) = post(addr, "/api/alerts/disconnect", json!({"key": "manual"})).await;
    assert_eq!(disconnected["disconnected"], true);
    let (_, already_disconnected) =
        post(addr, "/api/alerts/disconnect", json!({"key": "manual"})).await;
    assert_eq!(already_disconnected["disconnected"], false);

    assert_eq!(
        post(addr, "/api/alerts/clear", json!({"streamId": "all"}))
            .await
            .0,
        200
    );
    let events: Vec<_> = std::iter::from_fn(|| overlay.try_recv().ok()).collect();
    assert!(
        events
            .iter()
            .any(|ev| ev.event == "alert_clear" && ev.data["streamId"] == "preview")
    );

    for (route, code) in [
        ("/api/alerts/connect", 501),
        ("/api/growth/clips/render", 501),
        ("/api/vpn/reset-traffic", 501),
        ("/api/streams/fixture/live-goal", 501),
        ("/api/roblox/connect", 503),
    ] {
        let (actual, error) = post(addr, route, json!({})).await;
        assert_eq!(actual, code, "{route}");
        assert_eq!(error["success"], false);
        assert!(!error["error"].as_str().unwrap().is_empty());
    }

    server.abort();
    llm_task.abort();
    let _ = server.await;
    let _ = llm_task.await;
    std::fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn obs_overlay_aliases_serve_the_same_uncached_html_without_redirects() {
    let root = std::env::temp_dir().join(p9x_core::short_id("p9x-overlay"));
    let mut paths = AppPaths::new(&root);
    paths.kids_shorts_base_dir = root.join("kids");
    std::fs::create_dir_all(&paths.public_dir).unwrap();
    let html = include_str!("../../../public/overlay.html");
    assert!(html.contains("/api/overlay/events"));
    std::fs::write(paths.public_dir.join("overlay.html"), html).unwrap();

    let app = build_app(AppState::bootstrap(paths).unwrap());
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    for path in [
        "/overlay?embed=1",
        "/overlay/?embed=1",
        "/overlay/example?key=test",
        "/overlay/example/",
        "/overlay.html",
    ] {
        let mut stream = TcpStream::connect(addr).await.unwrap();
        stream
            .write_all(
                format!("GET {path} HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\n\r\n")
                    .as_bytes(),
            )
            .await
            .unwrap();
        let mut response = String::new();
        timeout(Duration::from_secs(5), stream.read_to_string(&mut response))
            .await
            .unwrap()
            .unwrap();
        let (headers, body) = response.split_once("\r\n\r\n").unwrap();
        assert!(headers.starts_with("HTTP/1.1 200 "), "{path}: {headers}");
        let headers = headers.to_ascii_lowercase();
        assert!(headers.contains("\r\ncache-control: no-cache"));
        assert!(headers.contains("\r\ncontent-type: text/html; charset=utf-8"));
        assert_eq!(body, html, "{path}");
    }
    server.abort();
    let _ = server.await;
    std::fs::remove_dir_all(root).unwrap();
}
