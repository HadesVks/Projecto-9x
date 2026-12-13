use crate::{AppPaths, AppState, build_app};
use serde_json::{Value, json};
use std::{net::SocketAddr, time::Duration};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    time::timeout,
};

async fn post(addr: SocketAddr, path: &str, payload: Value) -> (u16, Value) {
    request(addr, "POST", path, &payload.to_string()).await
}

async fn request(addr: SocketAddr, method: &str, path: &str, body: &str) -> (u16, Value) {
    let mut stream = TcpStream::connect(addr).await.unwrap();
    let request = format!(
        "{method} {path} HTTP/1.1\r\nHost: {addr}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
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
    state.vpn = std::sync::Arc::new(p9x_core::VpnManager::new(Some(root.join("no-daemon.sock"))));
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
        ("/api/alerts/connect", 400),
        ("/api/kids-shorts/trending-characters/sync", 424),
        ("/api/growth/targets/missing/autopilot/run-now", 404),
        ("/api/growth/targets/missing/verify", 404),
        ("/api/growth/targets/missing/sync-followers", 404),
        ("/api/growth/targets/missing/check-upload-session", 404),
        ("/api/growth/targets/missing/audit-fyp", 404),
        ("/api/vpn/reset-traffic", 503),
        ("/api/streams/fixture/live-goal", 404),
        ("/api/roblox/connect", 503),
    ] {
        let (actual, error) = post(addr, route, json!({})).await;
        assert_eq!(actual, code, "{route}");
        assert_eq!(error["success"], false);
        assert!(!error["error"].as_str().unwrap().is_empty());
    }

    let (code, _) = post(addr, "/api/growth/clips/render", json!({"sourceUrl":"http://127.0.0.1/media.mp4"})).await;
    assert_eq!(code, 400);
    let (code, tick) = post(addr, "/api/schedules/tick", json!({})).await;
    assert_eq!(code, 200);
    assert_eq!(tick["startedStreamIds"], json!([]));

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

#[tokio::test]
async fn operational_routes_use_vpn_results_and_report_failed_ffmpeg() {
    use axum::{
        Json, Router,
        routing::{get, post as route_post},
    };
    use std::sync::{Arc, Mutex};
    let root = std::env::temp_dir().join(p9x_core::short_id("p9x-operational"));
    let mut paths = AppPaths::new(&root);
    paths.kids_shorts_base_dir = root.join("kids");
    let mut state = AppState::bootstrap(paths.clone()).unwrap();
    let socket = root.join("vpn.sock");
    let listener = tokio::net::UnixListener::bind(&socket).unwrap();
    state.vpn = Arc::new(p9x_core::VpnManager::new(Some(socket)));
    let active = Arc::new(Mutex::new("a".to_string()));
    let copy = active.clone();
    let mock = Router::new()
        .route("/status", get(move || {
            let active = copy.lock().unwrap().clone();
            async move { Json(json!({"tunUp":true,"activeProfileId":active,"profiles":[{"id":"a"},{"id":"b"}]})) }
        }))
        .route("/exit-ip", get(|| async { Json(json!({"success":true,"ip":"192.0.2.10"})) }))
        .route("/activate", route_post(move |Json(body): Json<Value>| {
            let incoming = body["id"].as_str().unwrap().to_string();
            let mut current = active.lock().unwrap();
            assert_ne!(*current, incoming);
            *current = incoming.clone();
            async move { Json(json!({"success":true,"tunUp":true,"activeProfileId":incoming})) }
        }));
    let daemon = tokio::spawn(async move { axum::serve(listener, mock).await.unwrap() });
    let app_listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let addr = app_listener.local_addr().unwrap();
    let mut events = state.bus.subscribe_main();
    let streams = state.streams.clone();
    let server =
        tokio::spawn(async move { axum::serve(app_listener, build_app(state)).await.unwrap() });

    let (_, without_ip) = request(addr, "GET", "/api/vpn/status", "").await;
    assert!(without_ip.get("exitIp").is_none());
    let (code, status) = request(addr, "GET", "/api/vpn/status?checkIp=1", "").await;
    assert_eq!(code, 200);
    assert_eq!(status["exitIp"]["ip"], "192.0.2.10");
    let (code, rotated) = post(addr, "/api/vpn/failover", json!({})).await;
    assert_eq!(code, 200);
    assert_eq!(rotated["activeProfileId"], "b");

    let media = root.join("invalid.mp4");
    std::fs::write(&media, b"synthetic media that ffmpeg must reject").unwrap();
    let summary = streams
        .create_and_start_stream(
            p9x_stream::StreamConfig {
                source_url: media.to_string_lossy().into_owned(),
                mode: "copy".into(),
                quality: "720p30".into(),
                auto_reconnect: false,
                ..Default::default()
            },
            p9x_core::Account {
                id: "local-fixture".into(),
                platform: "fixture".into(),
                rtmp_server: "rtmp://127.0.0.1:1/test".into(),
                stream_key: "synthetic".into(),
                ..Default::default()
            },
        )
        .await
        .unwrap();
    assert_eq!(summary.status, "starting");
    timeout(Duration::from_secs(15), async {
        loop {
            let event = events.recv().await.unwrap();
            if event.event != "stream_status" || event.data["id"] != summary.id {
                continue;
            }
            assert_ne!(event.data["status"], "running");
            if event.data["status"] == "error" {
                break;
            }
        }
    })
    .await
    .expect("FFmpeg debe emitir el fallo terminal");
    server.abort();
    daemon.abort();
    let _ = server.await;
    let _ = daemon.await;
    std::fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn a_rejected_growth_upload_leaves_clip_unposted() {
    use p9x_content::growth::{GrowthStudio, GrowthUploadOptions, TikTokUploadProvider};
    use p9x_core::{AccountStore, EventBus, GrowthTarget, LlmClient, P9xResult, TtsClient};
    use std::{future::Future, path::Path, pin::Pin, sync::Arc};
    struct RejectedPublisher;
    impl TikTokUploadProvider for RejectedPublisher {
        fn upload_clip<'a>(
            &'a self,
            _account: &'a str,
            _path: &'a Path,
            _caption: &'a str,
            _options: &'a GrowthUploadOptions,
        ) -> Pin<Box<dyn Future<Output = P9xResult<Value>> + Send + 'a>> {
            Box::pin(async { Ok(json!({"ok":false,"posted":true,"code":"captcha_required"})) })
        }
    }
    let root = std::env::temp_dir().join(p9x_core::short_id("p9x-rejected-upload"));
    let paths = AppPaths::new(&root);
    let clips = root.join("growth_clips");
    std::fs::create_dir_all(&clips).unwrap();
    let index = r#"[{"id":"clip","filename":"fixture.mp4","targetId":"target","posted":false}]"#;
    std::fs::write(clips.join("clips_index.json"), index).unwrap();
    std::fs::write(clips.join("fixture.mp4"), b"fixture").unwrap();
    let store = Arc::new(AccountStore::load(paths.clone()).unwrap());
    store
        .update_config(|cfg| {
            cfg.growth_targets.push(GrowthTarget {
                id: "target".into(),
                account_id: "fixture".into(),
                ..Default::default()
            });
            Ok(())
        })
        .unwrap();
    let growth = GrowthStudio::new(
        paths,
        store,
        EventBus::new(16),
        LlmClient::default(),
        TtsClient::default(),
        None,
        Some(Arc::new(RejectedPublisher)),
    );
    let result = growth
        .upload_clip_to_tiktok("clip", &GrowthUploadOptions::default())
        .await
        .unwrap();
    assert_eq!(result["ok"], false);
    assert!(!growth.list_clips()[0].posted);
    assert_eq!(
        std::fs::read_to_string(clips.join("clips_index.json")).unwrap(),
        index
    );
    std::fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn phase_one_uses_fixture_workers_and_persists_results() {
    let root = std::env::temp_dir().join(p9x_core::short_id("p9x-phase-one"));
    let mut paths = AppPaths::new(&root);
    paths.kids_shorts_base_dir = root.join("kids");
    let mut state = AppState::bootstrap(paths.clone()).unwrap();
    let socket = root.join("vpn-fixture.sock");
    let daemon = tokio::net::UnixListener::bind(&socket).unwrap();
    state.vpn = std::sync::Arc::new(p9x_core::VpnManager::new(Some(socket)));
    state.use_vpn = true;
    let vpn = state.vpn.clone();
    let counters = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(500));
    let daemon_task = tokio::spawn(async move {
        let app = axum::Router::new()
            .route("/tiktok", axum::routing::post(|axum::Json(body): axum::Json<Value>| async move {
                assert_eq!(body["args"], json!(["--public-stats", "--handle", "fixture"]));
                axum::Json(json!({
                    "success":true, "exitCode":0,
                    "stdout":json!({"valid":true,"followers_count":55,"videos_count":3}).to_string()
                }))
            }))
            .route("/netdev", axum::routing::get(move || {
                let bytes = counters.fetch_add(100, std::sync::atomic::Ordering::Relaxed);
                async move { axum::Json(json!({"ifacePresent":true,"rxBytes":bytes,"txBytes":60})) }
            }));
        axum::serve(daemon, app).await.unwrap();
    });
    state.store.update_config(|cfg| {
        cfg.growth_targets.push(p9x_core::GrowthTarget {
            id: "fixture".into(), handle: "fixture".into(), current_followers: 50,
            extra: [("promoteInLive".into(), json!(true))].into(), ..Default::default()
        });
        Ok(())
    }).unwrap();
    let scripts = paths.kids_shorts_base_dir.join("scripts");
    std::fs::create_dir_all(&scripts).unwrap();
    std::fs::write(scripts.join("trending_characters.py"), r#"
import json, sys
from pathlib import Path
catalog = Path('data/trending_characters.json')
if sys.argv[1:] == ['--weekly-sync', '--download-top', '3']:
    catalog.write_text(json.dumps({'characters':[{'id':'demo','installed':False}]}))
elif sys.argv[1:] == ['--download', 'demo']:
    Path('data/demo.png').write_bytes(b'fixture sprite')
else:
    raise SystemExit(2)
print(json.dumps({'ok':True}))
"#).unwrap();
    std::fs::write(root.join("tiktok_cdrama_engine.py"), r#"
import json, sys
from pathlib import Path
if sys.argv[1] == '--ingest-series':
    Path('data/cdrama_series_queue.json').write_text(json.dumps({
        'series':[{'id':'demo','title':'Fixture','status':'active','next_part':1,
        'total_parts':1,'parts':[{'part':1,'start_sec':0,'end_sec':2}]}]}))
else:
    assert '--preview' in sys.argv and '--series-id=demo' in sys.argv
    Path(sys.argv[sys.argv.index('--out') + 1]).write_bytes(b'fixture media')
print(json.dumps({'ok':True,'part':1,'total_parts':1}))
"#).unwrap();
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move { axum::serve(listener, build_app(state)).await.unwrap(); });

    let (status, result) = post(addr, "/api/growth/targets/fixture/sync-followers", json!({})).await;
    assert_eq!(status, 200);
    assert_eq!(result["sync"]["delta"], 5);
    let persisted = p9x_core::AccountStore::load(paths.clone()).unwrap().snapshot();
    assert_eq!(persisted.growth_targets[0].current_followers, 55);
    assert_eq!(persisted.growth_targets[0].extra["followerHistory"][0]["followers"], 55);
    let (status, _) = post(addr, "/api/growth/funnel/apply-live", json!({"enabled": true})).await;
    assert_eq!(status, 200);
    assert!(p9x_core::AccountStore::load(paths.clone()).unwrap().snapshot().growth_funnel.enabled);

    let (status, reset) = post(addr, "/api/vpn/reset-traffic", json!({})).await;
    assert_eq!(status, 200);
    assert_eq!(reset["network"]["totalBytes"], 0);
    assert_eq!(reset["network"]["ifaceTotalBytes"], 560);
    assert_eq!(vpn.sample_traffic(false).await.unwrap()["rxBytes"], 100);

    assert_eq!(post(addr, "/api/kids-shorts/trending-characters/sync", json!({})).await.0, 200);
    let (status, kids) = post(addr, "/api/kids-shorts/characters/download", json!({"id":"demo"})).await;
    assert_eq!(status, 200);
    assert_eq!(kids["trendingCharacters"]["characters"][0]["installed"], true);
    assert!(paths.kids_shorts_base_dir.join("data/demo.png").is_file());

    let (status, queued) = post(addr, "/api/growth/cdrama/series", json!({"url":"https://youtu.be/abcdefghijk"})).await;
    assert_eq!(status, 202);
    assert_eq!(queued["ingesting"]["running"], true);
    timeout(Duration::from_secs(3), async {
        loop {
            let (_, current) = request(addr, "GET", "/api/growth/cdrama/series", "").await;
            if current["ingesting"]["running"] == false {
                assert_eq!(current["series"][0]["id"], "demo");
                break;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
    }).await.unwrap();
    let (status, preview) = post(addr, "/api/growth/cdrama/series/demo/preview", json!({"part":1})).await;
    assert_eq!(status, 200);
    assert_eq!(std::fs::read(root.join("growth_clips").join(preview["filename"].as_str().unwrap())).unwrap(), b"fixture media");
    let (_, current) = request(addr, "GET", "/api/growth/cdrama/series", "").await;
    assert_eq!(current["series"][0]["next_part"], 1);

    let (status, _) = post(addr, "/api/growth/targets/fixture/autopilot/run-now", json!({"dryRun":true})).await;
    assert_eq!(status, 202);
    timeout(Duration::from_secs(3), async {
        loop {
            let persisted = p9x_core::AccountStore::load(paths.clone()).unwrap().snapshot();
            let run = &persisted.growth_targets[0].autopilot;
            if run["status"] != "running" {
                assert_eq!(run["status"], "waiting", "{run}");
                let (_, snapshot) = request(addr, "GET", "/api/growth/state", "").await;
                assert!(snapshot["clips"].as_array().unwrap().iter().any(|clip| clip["id"] == run["lastClipId"] && clip["posted"] == false));
                break;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
    }).await.unwrap();

    server.abort();
    daemon_task.abort();
    let _ = server.await;
    let _ = daemon_task.await;
    std::fs::remove_dir_all(root).unwrap();
}
