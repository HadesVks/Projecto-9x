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
        ("/api/roblox/connect", 400),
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
    use p9x_content::growth::{GrowthStudio, GrowthUploadOptions, TikTokUploadProvider};
    use std::{future::Future, path::Path, pin::Pin, sync::{Arc, atomic::{AtomicUsize, Ordering}}};
    struct FixturePublisher(Arc<AtomicUsize>);
    impl TikTokUploadProvider for FixturePublisher {
        fn upload_clip<'a>(
            &'a self, _account: &'a str, _path: &'a Path, _caption: &'a str,
            _options: &'a GrowthUploadOptions,
        ) -> Pin<Box<dyn Future<Output = p9x_core::P9xResult<Value>> + Send + 'a>> {
            Box::pin(async {
                let attempt = self.0.fetch_add(1, Ordering::SeqCst);
                Ok(if attempt == 0 { json!({"ok":false,"posted":false,"code":"rejected"}) }
                    else { json!({"ok":true,"posted":true}) })
            })
        }
    }
    let uploads = Arc::new(AtomicUsize::new(0));
    state.growth = Arc::new(GrowthStudio::new(
        paths.clone(), state.store.clone(), state.bus.clone(), state.llm.clone(), state.tts.clone(),
        None, Some(Arc::new(FixturePublisher(uploads.clone()))),
    ));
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
    // Native Rust C-Drama mocks (yt-dlp, ffmpeg, ffprobe) — zero tiktok_cdrama_engine.py invocation
    let mock_bin_dir = root.join("mock_cdrama_bin");
    std::fs::create_dir_all(&mock_bin_dir).unwrap();
    let mock_ytdlp = mock_bin_dir.join("yt-dlp");
    let mock_ffmpeg = mock_bin_dir.join("ffmpeg");
    let mock_ffprobe = mock_bin_dir.join("ffprobe");
    let mock_node = mock_bin_dir.join("node");
    std::fs::write(&mock_node, "#!/bin/sh\nexit 0\n").unwrap();
    std::fs::write(
        &mock_ytdlp,
        r#"#!/bin/sh
OUT_TPL=""
while [ "$#" -gt 0 ]; do
  if [ "$1" = "-o" ]; then shift; OUT_TPL="$1"; fi
  shift
done
MP4=$(printf '%s' "$OUT_TPL" | sed 's/%\(ext\)s/mp4/')
printf 'fixture source video' > "$MP4"
printf '%s\n' "$MP4"
"#,
    )
    .unwrap();
    std::fs::write(
        &mock_ffprobe,
        r#"#!/bin/sh
printf '{"streams":[{"width":1080,"height":1920}],"format":{"duration":"45.0"}}\n'
"#,
    )
    .unwrap();
    std::fs::write(
        &mock_ffmpeg,
        r#"#!/bin/sh
LAST=""
for a in "$@"; do LAST="$a"; done
printf 'fixture media' > "$LAST"
"#,
    )
    .unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        for bin in [&mock_ytdlp, &mock_ffmpeg, &mock_ffprobe, &mock_node] {
            let mut perms = std::fs::metadata(bin).unwrap().permissions();
            perms.set_mode(0o755);
            std::fs::set_permissions(bin, perms).unwrap();
        }
    }
    let mut state = state;
    state.cdrama = std::sync::Arc::new(
        p9x_content::CdramaEngine::new(
            paths.clone(),
            p9x_core::LlmClient::new(Some("http://127.0.0.1:9".into()), Some("mock".into())),
        )
            .with_ytdlp_bin_override(mock_ytdlp)
            .with_node_bin_override(mock_node)
            .with_ffmpeg_bin_override(mock_ffmpeg)
            .with_ffprobe_bin_override(mock_ffprobe),
    );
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

    let (status, queued) = post(addr, "/api/growth/cdrama/series", json!({"url":"https://youtu.be/abcdefghijk","title":"Fixture"})).await;
    assert_eq!(status, 202);
    assert_eq!(queued["ingesting"]["running"], true);
    let series_id = timeout(Duration::from_secs(5), async {
        loop {
            let (_, current) = request(addr, "GET", "/api/growth/cdrama/series", "").await;
            if current["ingesting"]["running"] == false {
                assert_eq!(current["ingesting"]["lastError"], "", "{current}");
                let sid = current["series"][0]["id"].as_str().unwrap().to_string();
                assert!(!sid.is_empty());
                break sid;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
    }).await.unwrap();
    let (status, preview) = post(addr, &format!("/api/growth/cdrama/series/{series_id}/preview"), json!({"part":1})).await;
    assert_eq!(status, 200, "{preview}");
    assert_eq!(preview["seriesId"], series_id);
    assert_eq!(preview["clip"]["part"], 1);
    assert_eq!(preview["clip"]["posted"], false);
    assert_eq!(std::fs::read(root.join("growth_clips").join(preview["filename"].as_str().unwrap())).unwrap(), b"fixture media");
    let (_, current) = request(addr, "GET", "/api/growth/cdrama/series", "").await;
    assert_eq!(current["series"][0]["next_part"], 1);
    let queue_before = std::fs::read(&paths.cdrama_series_queue_json).unwrap();

    let (status, _) = post(addr, "/api/growth/targets/fixture/autopilot/run-now", json!({"dryRun":true})).await;
    assert_eq!(status, 202);
    timeout(Duration::from_secs(5), async {
        loop {
            let persisted = p9x_core::AccountStore::load(paths.clone()).unwrap().snapshot();
            let run = &persisted.growth_targets[0].autopilot;
            if run["status"] != "running" {
                assert_eq!(run["status"], "waiting", "{run}");
                let (_, snapshot) = request(addr, "GET", "/api/growth/state", "").await;
                assert!(snapshot["clips"].as_array().unwrap().iter().any(|clip| clip["id"] == run["lastClipId"] && clip["posted"] == false
                    && clip["seriesId"] == series_id && clip["part"] == 1));
                break;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
    }).await.unwrap();

    assert_eq!(std::fs::read(&paths.cdrama_series_queue_json).unwrap(), queue_before);
    let clip_id = preview["clip"]["id"].as_str().unwrap();
    let upload_url = format!("/api/growth/clips/{clip_id}/upload");
    let options = json!({"targetId":"fixture"});
    assert_eq!(post(addr, &upload_url, options.clone()).await.0, 502);
    assert_eq!(std::fs::read(&paths.cdrama_series_queue_json).unwrap(), queue_before);
    let (status, posted) = post(addr, &upload_url, options.clone()).await;
    assert_eq!(status, 200, "{posted}");
    assert_eq!(posted["upload"]["posted"], true);
    let queue_after = std::fs::read(&paths.cdrama_series_queue_json).unwrap();
    let queue: Value = serde_json::from_slice(&queue_after).unwrap();
    assert_eq!(queue["series"][0]["uploaded_parts"], 1);
    assert_eq!(queue["series"][0]["next_part"], 2);
    assert_eq!(post(addr, &upload_url, options.clone()).await.0, 409);
    let duplicate = posted["clips"].as_array().unwrap().iter()
        .find(|clip| clip["seriesId"] == series_id && clip["id"] != clip_id).unwrap();
    let duplicate_url = format!("/api/growth/clips/{}/upload", duplicate["id"].as_str().unwrap());
    assert_eq!(post(addr, &duplicate_url, options).await.0, 409);
    assert_eq!(std::fs::read(&paths.cdrama_series_queue_json).unwrap(), queue_after);
    assert_eq!(uploads.load(Ordering::SeqCst), 2);

    server.abort();
    daemon_task.abort();
    let _ = server.await;
    let _ = daemon_task.await;
    std::fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn phase1_contracts_no_422_and_partial_patches() {
    let root = std::env::temp_dir().join(p9x_core::short_id("p9x-p1-contracts"));
    let mut paths = AppPaths::new(&root);
    paths.kids_shorts_base_dir = root.join("kids");
    let mut state = AppState::bootstrap(paths.clone()).unwrap();
    state.vpn = std::sync::Arc::new(p9x_core::VpnManager::new(Some(root.join("no-vpn.sock"))));
    state.use_vpn = false;
    state.sync_stream_hooks();

    state.store.update_config(|cfg| {
        cfg.accounts.push(p9x_core::Account { id: "acc_1".into(), ..Default::default() });
        cfg.auto_monitors.push(p9x_core::AutoMonitor {
            id: "legacy-orphan".into(), account_id: "missing".into(), enabled: true,
            ..Default::default()
        });
        Ok(())
    }).unwrap();
    let checked = state.monitors.check_monitor("legacy-orphan").await.unwrap();
    assert_eq!(checked.state, "missing_target_account");

    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move { axum::serve(listener, build_app(state)).await.unwrap() });

    let (status, error) = post(addr, "/api/monitors", json!({"accountId":"missing"})).await;
    assert_eq!(status, 400, "{error}");
    let (status, monitors) = request(addr, "GET", "/api/monitors", "").await;
    assert_eq!(status, 200);
    assert_eq!(monitors["monitors"][0]["runtime"]["state"], "missing_target_account");
    let (status, _) = request(addr, "PUT", "/api/monitors/legacy-orphan", r#"{"accountId":"missing"}"#).await;
    assert_eq!(status, 400);

    // 1. POST /api/monitors without `id`, using `tiktokTitle` alias and `useVpn`
    let (status, mon_res) = post(
        addr,
        "/api/monitors",
        json!({
            "name": "Mon UI",
            "accountId": "acc_1",
            "sourceChannelUrl": "https://www.youtube.com/@demo",
            "tiktokTitle": "Live Auto UI",
            "useVpn": true
        }),
    )
    .await;
    assert_eq!(status, 200, "{mon_res}");
    assert_eq!(mon_res["monitor"]["titleTemplate"], "Live Auto UI");
    assert_eq!(mon_res["monitor"]["useVpn"], true);
    assert!(!mon_res["monitor"]["id"].as_str().unwrap().is_empty());

    // 2. POST /api/schedules without `id` -> partial PATCH preserving all fields
    let (status, sched_res) = post(
        addr,
        "/api/schedules",
        json!({
            "name": "Noche Dance",
            "accountId": "acc_1",
            "extraAccountIds": ["acc_2"],
            "mode": "dance_party",
            "danceStyle": "neon_club",
            "startTime": "20:00",
            "endTime": "23:00",
            "daysOfWeek": [1, 3, 5],
            "useVpn": false
        }),
    )
    .await;
    assert_eq!(status, 200, "{sched_res}");
    let sched_id = sched_res["schedule"]["id"].as_str().unwrap().to_string();
    assert!(!sched_id.is_empty());
    assert!(sched_res["schedules"].is_array());

    let (status, patched_sched) = request(
        addr,
        "PATCH",
        &format!("/api/schedules/{sched_id}"),
        &json!({ "enabled": false }).to_string(),
    )
    .await;
    assert_eq!(status, 200, "{patched_sched}");
    assert_eq!(patched_sched["schedule"]["enabled"], false);
    assert_eq!(patched_sched["schedule"]["name"], "Noche Dance");
    assert_eq!(patched_sched["schedule"]["accountId"], "acc_1");
    assert_eq!(patched_sched["schedule"]["extraAccountIds"], json!(["acc_2"]));
    assert_eq!(patched_sched["schedule"]["danceStyle"], "neon_club");
    assert_eq!(patched_sched["schedule"]["startTime"], "20:00");
    assert_eq!(patched_sched["schedule"]["endTime"], "23:00");
    assert_eq!(patched_sched["schedule"]["daysOfWeek"], json!([1, 3, 5]));
    assert_eq!(patched_sched["schedule"]["useVpn"], false);
    assert!(patched_sched["schedules"].is_array());

    // 3. POST & partial PATCH /api/discovery/radar/{handle} without 422
    let (status, radar_add) = post(
        addr,
        "/api/discovery/radar",
        json!({ "handle": "@creador_demo", "note": "nota inicial", "category": "music" }),
    )
    .await;
    assert_eq!(status, 200, "{radar_add}");
    assert!(radar_add["radar"].is_array());

    let (status, radar_patch) = request(
        addr,
        "PATCH",
        "/api/discovery/radar/creador_demo",
        &json!({ "note": "nota actualizada" }).to_string(),
    )
    .await;
    assert_eq!(status, 200, "{radar_patch}");
    assert_eq!(radar_patch["creator"]["handle"], "creador_demo");
    assert_eq!(radar_patch["creator"]["notes"], "nota actualizada");
    assert_eq!(radar_patch["creator"]["category"], "music");
    assert!(radar_patch["radar"].is_array());

    // 4. PATCH /api/tts/config with comma-separated blockedWords string (no 422)
    let (status, tts_res) = request(
        addr,
        "PATCH",
        "/api/tts/config",
        &json!({ "enabled": true, "blockedWords": "spam, link, promo" }).to_string(),
    )
    .await;
    assert_eq!(status, 200, "{tts_res}");
    assert_eq!(
        tts_res["config"]["blockedWords"],
        json!(["spam", "link", "promo"])
    );

    // 5. GET/PATCH /api/vpn/watchdog returns `watchdog` object
    let (status, wd_patch) = request(
        addr,
        "PATCH",
        "/api/vpn/watchdog",
        &json!({ "enabled": true, "failThreshold": 3, "cooldownSec": 120 }).to_string(),
    )
    .await;
    assert_eq!(status, 200, "{wd_patch}");
    assert_eq!(wd_patch["watchdog"]["config"]["enabled"], true);
    assert_eq!(wd_patch["watchdog"]["config"]["failThreshold"], 3);

    server.abort();
    let _ = server.await;
    std::fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn phase1_vpn_routing_503_no_fallback_proxy_only_streamlabs_and_summary() {
    use std::sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    };

    let root = std::env::temp_dir().join(p9x_core::short_id("p9x-p1-vpn"));
    let mut paths = AppPaths::new(&root);
    paths.kids_shorts_base_dir = root.join("kids");
    let mut state = AppState::bootstrap(paths.clone()).unwrap();

    let socket = root.join("vpnd-mock.sock");
    let daemon = tokio::net::UnixListener::bind(&socket).unwrap();
    let tun_up = Arc::new(AtomicBool::new(false));
    let recorded_calls: Arc<Mutex<Vec<Vec<String>>>> = Arc::new(Mutex::new(Vec::new()));

    let tun_up_srv = Arc::clone(&tun_up);
    let calls_srv = Arc::clone(&recorded_calls);
    let daemon_task = tokio::spawn(async move {
        let app = axum::Router::new()
            .route(
                "/status",
                axum::routing::get({
                    let tun_up = Arc::clone(&tun_up_srv);
                    move || {
                        let up = tun_up.load(Ordering::Relaxed);
                        async move {
                            axum::Json(json!({
                                "tunUp": up,
                                "active": "a",
                                "profiles": [{"id": "a", "active": true}]
                            }))
                        }
                    }
                }),
            )
            .route(
                "/tiktok",
                axum::routing::post({
                    let tun_up = Arc::clone(&tun_up_srv);
                    let calls = Arc::clone(&calls_srv);
                    move |axum::Json(body): axum::Json<Value>| {
                        let up = tun_up.load(Ordering::Relaxed);
                        let calls = Arc::clone(&calls);
                        async move {
                            let args: Vec<String> = body["args"]
                                .as_array()
                                .cloned()
                                .unwrap_or_default()
                                .into_iter()
                                .filter_map(|v| v.as_str().map(String::from))
                                .collect();
                            calls.lock().unwrap().push(args.clone());
                            if !up {
                                return (
                                    axum::http::StatusCode::SERVICE_UNAVAILABLE,
                                    axum::Json(json!({ "ok": false, "error": "VPN no activa" })),
                                );
                            }
                            if args.iter().any(|a| a == "--verify") {
                                return (
                                    axum::http::StatusCode::OK,
                                    axum::Json(json!({
                                        "success": true,
                                        "exitCode": 0,
                                        "stdout": json!({
                                            "valid": true,
                                            "auth_mode": "streamlabs",
                                            "can_go_live": true,
                                            "username": "sl_fixture"
                                        }).to_string()
                                    })),
                                );
                            }
                            if args.iter().any(|a| a == "--proxy-only") {
                                let port: u16 = args
                                    .iter()
                                    .position(|a| a == "--listen-port")
                                    .and_then(|i| args.get(i + 1))
                                    .and_then(|p| p.parse().ok())
                                    .unwrap_or(19350);
                                return (
                                    axum::http::StatusCode::OK,
                                    axum::Json(json!({
                                        "success": true,
                                        "exitCode": 0,
                                        "stdout": json!({
                                            "ok": true,
                                            "auth_mode": "proxy_only",
                                            "local_proxy_url": format!("rtmp://10.200.9.2:{port}/live"),
                                            "listen_port": port
                                        }).to_string()
                                    })),
                                );
                            }
                            if args.iter().any(|a| a == "--create") {
                                let port: u16 = args
                                    .iter()
                                    .position(|a| a == "--listen-port")
                                    .and_then(|i| args.get(i + 1))
                                    .and_then(|p| p.parse().ok())
                                    .unwrap_or(19351);
                                return (
                                    axum::http::StatusCode::OK,
                                    axum::Json(json!({
                                        "success": true,
                                        "exitCode": 0,
                                        "stdout": json!({
                                            "ok": true,
                                            "auth_mode": "streamlabs",
                                            "room_id": "room_sl_1",
                                            "local_proxy_url": format!("rtmp://10.200.9.2:{port}/live"),
                                            "listen_port": port,
                                            "stream_url": "rtmp://secret-upstream/live/key-should-not-leak"
                                        }).to_string()
                                    })),
                                );
                            }
                            (
                                axum::http::StatusCode::OK,
                                axum::Json(json!({
                                    "success": true,
                                    "exitCode": 0,
                                    "stdout": json!({ "ended": true }).to_string()
                                })),
                            )
                        }
                    }
                }),
            );
        axum::serve(daemon, app).await.unwrap();
    });

    state.vpn = Arc::new(p9x_core::VpnManager::new(Some(socket)));
    state.use_vpn = true;
    state.sync_stream_hooks();

    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move { axum::serve(listener, build_app(state)).await.unwrap() });

    // Create YouTube account & TikTok Streamlabs account
    let (status, yt_res) = post(
        addr,
        "/api/accounts",
        json!({
            "id": "yt1",
            "name": "YouTube Demo",
            "platform": "youtube",
            "rtmpServer": "rtmp://127.0.0.1:1/live",
            "streamKey": "fixture-yt-key"
        }),
    )
    .await;
    assert_eq!(status, 200, "{yt_res}");

    let (status, sl_res) = post(
        addr,
        "/api/accounts",
        json!({
            "id": "sl1",
            "name": "TikTok SL",
            "platform": "tiktok",
            "authType": "streamlabs",
            "streamlabsToken": "fixture-sl-token",
            "useVpn": true
        }),
    )
    .await;
    assert_eq!(status, 200, "{sl_res}");
    assert_eq!(sl_res["account"]["hasStreamlabsToken"], true);
    assert_eq!(sl_res["account"]["useVpn"], true);
    let sl_file = root.join("tiktok/accounts/sl1/streamlabs.json");
    assert!(sl_file.is_file());

    // With tunUp == false: strict 503 vpnDown, zero silent fallback
    let (status, err_yt) = post(
        addr,
        "/api/streams",
        json!({
            "accountId": "yt1",
            "sourceUrl": "/tmp/nonexistent-p9x-fixture.mp4",
            "mode": "vertical_crop",
            "useVpn": true
        }),
    )
    .await;
    assert_eq!(status, 503, "{err_yt}");
    assert_eq!(err_yt["vpnDown"], true);

    let (status, err_verify) = post(addr, "/api/accounts/sl1/verify", json!({})).await;
    assert_eq!(status, 503, "{err_verify}");
    assert_eq!(err_verify["vpnDown"], true);

    // Without an active PC capture on 19550, /api/roblox/go-live cleanly returns 400
    let (status, err_roblox) = post(
        addr,
        "/api/roblox/go-live",
        json!({ "accountId": "yt1", "useVpn": true }),
    )
    .await;
    assert_eq!(status, 400, "{err_roblox}");
    assert_eq!(err_roblox["ok"], false);
    assert!(err_roblox["error"].as_str().unwrap().contains(":19550"));
    let (status, ingest) = request(addr, "GET", "/api/roblox/ingest", "").await;
    assert_eq!(status, 200);
    for field in ["tcpConnected", "videoReady", "streaming"] {
        assert_eq!(ingest[field], false, "{field}");
    }


    // Bring tun-p9x UP
    tun_up.store(true, Ordering::Relaxed);

    // Verify Streamlabs account & verify-all contract
    let (status, ver_res) = post(addr, "/api/accounts/sl1/verify", json!({})).await;
    assert_eq!(status, 200, "{ver_res}");
    assert_eq!(ver_res["result"]["valid"], true);
    {
        let calls = recorded_calls.lock().unwrap();
        let last = calls.last().unwrap();
        assert!(last.windows(2).any(|w| w == ["--auth-mode", "streamlabs"]));
        assert!(last.iter().any(|a| a == "--token-file"));
    }

    let (status, ver_all) = post(addr, "/api/accounts/verify-all", json!({})).await;
    assert_eq!(status, 200, "{ver_all}");
    assert!(ver_all["results"].is_array());
    assert!(ver_all["cookieHealth"].is_object());

    // Start YouTube stream over p9x-vpn (--proxy-only) and verify enriched StreamSummary
    let (status, yt_stream) = post(
        addr,
        "/api/streams",
        json!({
            "accountId": "yt1",
            "sourceUrl": "/tmp/nonexistent-p9x-fixture.mp4",
            "mode": "vertical_crop",
            "quality": "1080p30",
            "useVpn": true,
            "donation": { "enabled": true, "message": "Apoya" }
        }),
    )
    .await;
    assert_eq!(status, 202, "{yt_stream}");
    let yt_stream_id = yt_stream["stream"]["id"].as_str().unwrap().to_string();
    assert_eq!(yt_stream["stream"]["requestedRoute"], "p9x-vpn");
    assert_eq!(yt_stream["stream"]["effectiveRoute"], "p9x-vpn");
    assert!(yt_stream["stream"]["listenPort"].as_u64().unwrap() >= 19350);
    assert_eq!(
        yt_stream["stream"]["listenPort"],
        yt_stream["stream"]["seiPort"]
    );
    assert_eq!(yt_stream["stream"]["config"]["useVpn"], true);
    assert!(yt_stream["stream"]["hasDrawtextFilter"].is_boolean());
    {
        let calls = recorded_calls.lock().unwrap();
        let proxy_call = calls
            .iter()
            .find(|c| c.first().map(String::as_str) == Some("--proxy-only"))
            .expect("debe invocar --proxy-only en p9x-vpnd");
        assert_eq!(proxy_call[1], "rtmp://127.0.0.1:1/live/fixture-yt-key");
        assert!(proxy_call.windows(2).any(|w| w == ["--listen-host", "10.200.9.2"]));
    }

    // PATCH /api/streams/{id}/donation accepts `enabled` and returns `donation`
    let (status, don_res) = request(
        addr,
        "PATCH",
        &format!("/api/streams/{yt_stream_id}/donation"),
        &json!({ "enabled": false, "text": "Pausado" }).to_string(),
    )
    .await;
    assert_eq!(status, 200, "{don_res}");
    assert_eq!(don_res["donation"]["enabled"], false);
    assert_eq!(don_res["donation"]["text"], "Pausado");
    assert_eq!(don_res["stream"]["donationPaused"], true);

    // Stop stream -> must send --end over VPN using stored used_vpn
    let (status, stop_yt) = post(addr, &format!("/api/streams/{yt_stream_id}/stop"), json!({})).await;
    assert_eq!(status, 200, "{stop_yt}");
    {
        let calls = recorded_calls.lock().unwrap();
        assert!(calls.iter().any(|c| {
            c.first().map(String::as_str) == Some("--end")
                && c.windows(2).any(|w| w == ["--session-id", yt_stream_id.as_str()])
        }));
    }

    // Start Streamlabs TikTok stream (inherits Account.use_vpn == true)
    let (status, sl_stream) = post(
        addr,
        "/api/streams",
        json!({
            "accountId": "sl1",
            "sourceUrl": "/tmp/nonexistent-p9x-fixture.mp4",
            "mode": "vertical_crop",
            "quality": "1080p30"
        }),
    )
    .await;
    assert_eq!(status, 202, "{sl_stream}");
    let sl_stream_id = sl_stream["stream"]["id"].as_str().unwrap().to_string();
    assert_eq!(sl_stream["stream"]["effectiveRoute"], "p9x-vpn");
    assert_eq!(sl_stream["stream"]["tiktokSession"]["roomId"], "room_sl_1");
    assert_eq!(sl_stream["stream"]["tiktokSession"]["authMode"], "streamlabs");
    assert!(
        sl_stream["stream"]["tiktokSession"].get("stream_url").is_none(),
        "stream_url no debe filtrarse en tiktokSession"
    );
    let _ = post(addr, &format!("/api/streams/{sl_stream_id}/stop"), json!({})).await;

    server.abort();
    daemon_task.abort();
    let _ = server.await;
    let _ = daemon_task.await;
    std::fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn phase1_watchdog_failover_and_scheduler_window_close() {
    use chrono::Datelike;
    use std::sync::{Arc, Mutex};

    let root = std::env::temp_dir().join(p9x_core::short_id("p9x-p1-wd-sched"));
    let mut paths = AppPaths::new(&root);
    paths.kids_shorts_base_dir = root.join("kids");
    let mut state = AppState::bootstrap(paths.clone()).unwrap();

    let socket = root.join("vpnd-wd.sock");
    let daemon = tokio::net::UnixListener::bind(&socket).unwrap();
    let activated_profiles: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
    let act_srv = Arc::clone(&activated_profiles);
    let daemon_task = tokio::spawn(async move {
        let app = axum::Router::new()
            .route(
                "/status",
                axum::routing::get(|| async {
                    axum::Json(json!({
                        "tunUp": false,
                        "activeProfileId": "a",
                        "profiles": [
                            {"id": "a", "active": true},
                            {"id": "b", "active": false}
                        ]
                    }))
                }),
            )
            .route(
                "/activate",
                axum::routing::post(move |axum::Json(body): axum::Json<Value>| {
                    let act_srv = Arc::clone(&act_srv);
                    async move {
                        let p = body["id"].as_str().unwrap_or("").to_string();
                        act_srv.lock().unwrap().push(p.clone());
                        axum::Json(json!({ "ok": true, "activeProfileId": p, "tunUp": true }))
                    }
                }),
            );
        axum::serve(daemon, app).await.unwrap();
    });

    state.vpn = Arc::new(p9x_core::VpnManager::new(Some(socket)));
    state.use_vpn = false;
    state.sync_stream_hooks();

    // 1. Watchdog failover activation after fail_threshold consecutive tunUp=false checks
    state
        .store
        .update_config(|cfg| {
            cfg.vpn_watchdog.enabled = true;
            cfg.vpn_watchdog.fail_threshold = 2;
            cfg.vpn_watchdog.cooldown_sec = 0;
            Ok(())
        })
        .unwrap();

    let snap_1 = crate::sse::evaluate_vpn_watchdog_once(&state).await;
    assert_eq!(snap_1["consecutiveFailures"], 1);
    assert_eq!(snap_1["failoverCount"], 0);
    assert!(activated_profiles.lock().unwrap().is_empty());

    let snap_2 = crate::sse::evaluate_vpn_watchdog_once(&state).await;
    assert_eq!(activated_profiles.lock().unwrap().as_slice(), ["b"]);
    assert_eq!(snap_2["failoverCount"], 1);
    assert_eq!(snap_2["lastResult"], "failover_ok:b");

    // 2. Scheduler window open -> starts stream with dance_style & extra_account_ids; window close -> stops it
    state
        .store
        .upsert_account(
            p9x_core::Account {
                id: "yt_sched".into(),
                name: "YT Sched".into(),
                platform: "youtube".into(),
                rtmp_server: "rtmp://127.0.0.1:1/live".into(),
                stream_key: "sched-key".into(),
                use_vpn: Some(false),
                ..Default::default()
            },
            None,
        )
        .unwrap();

    // 2026-05-04T14:30:00Z == Monday 10:30 America/Santo_Domingo (UTC-4)
    let now_open = chrono::DateTime::parse_from_rfc3339("2026-05-04T14:30:00Z")
        .unwrap()
        .with_timezone(&chrono::Utc);
    let now_closed = chrono::DateTime::parse_from_rfc3339("2026-05-04T16:30:00Z")
        .unwrap()
        .with_timezone(&chrono::Utc);
    let open_day = now_open.weekday().num_days_from_sunday();
    let start_hm = "10:00".to_string();
    let end_hm = "11:00".to_string();

    state
        .store
        .upsert_live_schedule(p9x_core::LiveSchedule {
            id: "sched_1".into(),
            name: "Ventana Prueba".into(),
            enabled: true,
            account_id: "yt_sched".into(),
            extra_account_ids: vec!["yt_extra".into()],
            source_url: "/tmp/nonexistent-p9x-fixture.mp4".into(),
            mode: "dance_party".into(),
            dance_style: "neon_club".into(),
            quality: "720p30".into(),
            use_vpn: Some(false),
            days_of_week: vec![open_day],
            start_time: start_hm,
            end_time: end_hm,
            ..Default::default()
        })
        .unwrap();

    let started = crate::sse::tick_live_schedules_at(&state, now_open)
        .await
        .unwrap();
    assert_eq!(started.len(), 1);
    let stream_id = started[0].clone();
    let summary = state.streams.get_stream(&stream_id).expect("stream activo");
    assert_eq!(summary.effective_route, "direct");
    assert_eq!(summary.config.extra_account_ids, vec!["yt_extra"]);
    assert_eq!(
        summary
            .config
            .dance_party
            .as_ref()
            .and_then(|v| v.get("style"))
            .and_then(|v| v.as_str()),
        Some("neon_club")
    );
    let sched_after_open = state
        .store
        .list_live_schedules()
        .into_iter()
        .find(|s| s.id == "sched_1")
        .unwrap();
    assert_eq!(
        sched_after_open.active_stream_id.as_deref(),
        Some(stream_id.as_str())
    );

    let started_closed = crate::sse::tick_live_schedules_at(&state, now_closed)
        .await
        .unwrap();
    assert!(started_closed.is_empty());
    let sched_after_close = state
        .store
        .list_live_schedules()
        .into_iter()
        .find(|s| s.id == "sched_1")
        .unwrap();
    assert!(sched_after_close.active_stream_id.is_none());
    assert!(sched_after_close.last_stopped_at.is_some());
    assert!(!state.streams.is_stream_active(&stream_id));

    daemon_task.abort();
    let _ = daemon_task.await;
    std::fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn phase2_multistream_tee_routes_and_nonblocking_dance_preview() {
    use std::sync::Arc;

    let root = std::env::temp_dir().join(p9x_core::short_id("p9x-p2-tee-preview"));
    let mut paths = AppPaths::new(&root);
    paths.kids_shorts_base_dir = root.join("kids");
    let mut state = AppState::bootstrap(paths).unwrap();

    let socket = root.join("vpnd-p2.sock");
    let daemon = tokio::net::UnixListener::bind(&socket).unwrap();
    let daemon_task = tokio::spawn(async move {
        let app = axum::Router::new()
            .route(
                "/status",
                axum::routing::get(|| async {
                    axum::Json(json!({ "tunUp": true, "activeProfileId": "p1", "profiles": [] }))
                }),
            )
            .route(
                "/tiktok",
                axum::routing::post(|axum::Json(body): axum::Json<Value>| async move {
                    let args: Vec<String> = body["args"]
                        .as_array()
                        .map(|a| {
                            a.iter()
                                .filter_map(|v| v.as_str().map(String::from))
                                .collect()
                        })
                        .unwrap_or_default();
                    let listen_port = args
                        .windows(2)
                        .find(|w| w[0] == "--listen-port")
                        .and_then(|w| w[1].parse::<u16>().ok())
                        .unwrap_or(19350);
                    let stdout = if args.first().map(String::as_str) == Some("--proxy-only") {
                        json!({
                            "ok": true,
                            "local_proxy_url": format!("rtmp://10.200.9.2:{listen_port}/live/obs"),
                            "listen_port": listen_port
                        })
                        .to_string()
                    } else {
                        json!({ "ok": true }).to_string()
                    };
                    axum::Json(json!({ "success": true, "exitCode": 0, "stdout": stdout, "stderr": "" }))
                }),
            );
        axum::serve(daemon, app).await.unwrap();
    });

    state.vpn = Arc::new(p9x_core::VpnManager::new(Some(socket)));
    state.use_vpn = true;
    state.sync_stream_hooks();

    state
        .store
        .upsert_account(
            p9x_core::Account {
                id: "yt_primary".into(),
                name: "YT Primary".into(),
                platform: "youtube".into(),
                rtmp_server: "rtmp://127.0.0.1:1/live".into(),
                stream_key: "primary-key".into(),
                use_vpn: Some(true),
                ..Default::default()
            },
            None,
        )
        .unwrap();
    state
        .store
        .upsert_account(
            p9x_core::Account {
                id: "kick_extra".into(),
                name: "Kick Extra".into(),
                platform: "kick".into(),
                rtmp_server: "rtmp://127.0.0.1:1/app".into(),
                stream_key: "extra-key".into(),
                use_vpn: Some(false),
                ..Default::default()
            },
            None,
        )
        .unwrap();

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let app = build_app(state);
    let server = tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });

    // 1. Start stream in copy mode without donation -> primary p9x-vpn + extra direct (tee fan-out)
    let (st, created) = post(
        addr,
        "/api/streams",
        json!({
            "accountId": "yt_primary",
            "extraAccountIds": ["kick_extra"],
            "sourceUrl": "rtmp://127.0.0.1:1/in/src",
            "mode": "copy",
            "quality": "720p30",
            "encoder": "auto",
            "autoReconnect": false,
            "reconnectDelay": 5,
            "donation": { "enabled": false, "text": "" }
        }),
    )
    .await;
    assert_eq!(st, 202, "body={created}");
    let stream_id = created["stream"]["id"].as_str().unwrap().to_string();
    assert_eq!(created["stream"]["effectiveRoute"], "p9x-vpn");
    assert_eq!(created["stream"]["hasDrawtextFilter"], false);
    assert_eq!(created["stream"]["extraRoutes"].as_array().map(|a| a.len()), Some(1));
    assert_eq!(created["stream"]["extraRoutes"][0]["accountId"], "kick_extra");
    assert_eq!(created["stream"]["extraRoutes"][0]["effectiveRoute"], "direct");

    let (st_stop, _) = post(addr, &format!("/api/streams/{stream_id}/stop"), json!({})).await;
    assert_eq!(st_stop, 200);

    // 2. Non-blocking GET /api/dance-party/preview returns valid PNG
    let mut stream = TcpStream::connect(addr).await.unwrap();
    let req = format!(
        "GET /api/dance-party/preview?style=arena_royale&lang=es HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\n\r\n"
    );
    stream.write_all(req.as_bytes()).await.unwrap();
    let mut raw_resp = Vec::new();
    timeout(Duration::from_secs(10), stream.read_to_end(&mut raw_resp))
        .await
        .unwrap()
        .unwrap();
    let split_pos = raw_resp
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .expect("HTTP header separator");
    let headers = String::from_utf8_lossy(&raw_resp[..split_pos]);
    let body = &raw_resp[split_pos + 4..];
    assert!(headers.starts_with("HTTP/1.1 200"), "headers={headers}");
    assert!(
        headers.to_ascii_lowercase().contains("content-type: image/png"),
        "headers={headers}"
    );
    assert!(body.starts_with(b"\x89PNG\r\n\x1a\n"));

    server.abort();
    daemon_task.abort();
    let _ = server.await;
    let _ = daemon_task.await;
    std::fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn kids_shorts_phase1_api_contracts_cancel_and_unified_accounts() {
    let root = std::env::temp_dir().join(p9x_core::short_id("p9x-kids-p1"));
    let kids_base = root.join("kids");
    std::fs::create_dir_all(kids_base.join("config")).unwrap();
    std::fs::create_dir_all(kids_base.join("data")).unwrap();
    std::fs::create_dir_all(kids_base.join("output")).unwrap();
    std::fs::create_dir_all(kids_base.join("scripts")).unwrap();
    std::fs::create_dir_all(root.join("growth_clips")).unwrap();

    // Fixture youtube_accounts.json with live OAuth2, expired OAuth2, and dynamic channel
    std::fs::write(
        kids_base.join("config/youtube_accounts.json"),
        json!({
            "hades": {
                "channel_name": "Hades Terror",
                "client_id": "cid-hades-1234567890",
                "client_secret": "secret-hades-never-leak",
                "refresh_token": "refresh-hades-never-leak",
                "access_token": "access-hades-never-leak",
                "oauth_expired": false,
                "youtube_title": "Hades VKS",
                "youtube_handle": "@hadesvks",
                "subscriber_count": 12
            },
            "angel": {
                "channel_name": "Angel",
                "client_id": "cid-angel-1234567890",
                "client_secret": "secret-angel-never-leak",
                "refresh_token": "refresh-angel-never-leak",
                "access_token": "",
                "oauth_expired": true,
                "last_oauth_error": "Google rechazó el token de renovación. Reconecta el canal.",
                "youtube_title": "Angel VKS",
                "youtube_handle": "@angelvks"
            },
            "dyn_yt": {
                "channel_name": "Dynamic YT",
                "client_id": "cid-dyn-1234567890",
                "client_secret": "secret-dyn-never-leak",
                "refresh_token": "refresh-dyn-never-leak",
                "oauth_expired": false,
                "youtube_title": "Dynamic YT Official",
                "youtube_handle": "@dynamicyt"
            }
        })
        .to_string(),
    )
    .unwrap();

    // Fixture output video + meta
    std::fs::write(kids_base.join("output/short_shadow_guess_hades_99.mp4"), b"mp4-bytes").unwrap();
    std::fs::write(
        kids_base.join("output/short_shadow_guess_hades_99.mp4.meta.json"),
        json!({
            "title": "Shadow Test #Shorts",
            "account": "hades",
            "template": "shadow_guess",
            "game": "Roblox Doors",
            "vlm_score": 9,
            "hook_text": "¿Quién es?",
            "description": "Desc",
            "upload_status": "simulated",
            "youtube_video_id": "simulated_hades_99"
        })
        .to_string(),
    )
    .unwrap();

    // Fixture slow ai_viral_director.py to verify native Rust->Python log streaming & cancel (zero Node)
    std::fs::write(
        kids_base.join("scripts/ai_viral_director.py"),
        r#"#!/usr/bin/env python3
import os, signal, sys, time
part_path = os.path.join(os.getcwd(), "output", "cancelled_render.mp4.part")
with open(part_path, "w") as f:
    f.write("partial")
sys.stderr.write("Fixture worker iniciado (python)\n")
sys.stderr.flush()
def on_term(signum, frame):
    sys.stderr.write("Fixture SIGTERM recibido\n")
    sys.stderr.flush()
    sys.exit(130)
signal.signal(signal.SIGTERM, on_term)
time.sleep(15)
print('Resultado: {"status": "success", "account": "hades"}')
"#,
    )
    .unwrap();

    // Fixture yt-dlp binary for native Rust YouTube analytics (?refresh=1, zero python/network)
    std::fs::create_dir_all(root.join("venv/bin")).unwrap();
    let fake_ytdlp = root.join("venv/bin/yt-dlp");
    std::fs::write(
        &fake_ytdlp,
        r#"#!/bin/sh
case "$*" in
  *@hadesvks*)
    printf '%s\n' '{"channel":"Hades","channel_follower_count":12,"entries":[{"id":"v1","title":"Sombra Roblox","view_count":500,"like_count":35,"comment_count":4,"duration":30,"upload_date":"20261214"}]}'
    exit 0
    ;;
  *@angelvks*)
    printf '%s\n' '{"channel":"Angel","channel_follower_count":57,"entries":[{"id":"v2","title":"Batalla 1v1 Brawl","view_count":400,"like_count":30,"comment_count":3,"duration":25,"upload_date":"20261214"},{"id":"v3","title":"Duelo FNAF","view_count":300,"like_count":20,"comment_count":2,"duration":28,"upload_date":"20261213"}]}'
    exit 0
    ;;
  *)
    echo "unavailable" >&2
    exit 1
    ;;
esac
"#,
    )
    .unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mut perms = std::fs::metadata(&fake_ytdlp).unwrap().permissions();
        perms.set_mode(0o755);
        std::fs::set_permissions(&fake_ytdlp, perms).unwrap();
    }

    // Native Rust OAuth2 YouTube mock server on 127.0.0.1 (no youtube_publisher.py fixture needed)
    let yt_mock_listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let yt_mock_base = format!("http://{}", yt_mock_listener.local_addr().unwrap());
    let yt_mock_base_srv = yt_mock_base.clone();
    let yt_mock_server = tokio::spawn(async move {
        loop {
            let Ok((mut sock, _)) = yt_mock_listener.accept().await else {
                break;
            };
            let base_srv = yt_mock_base_srv.clone();
            tokio::spawn(async move {
                let mut buf = vec![0u8; 8192];
                let n = sock.read(&mut buf).await.unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]);
                let first = req.lines().next().unwrap_or("");
                let resp = if first.starts_with("POST /token") {
                    let b = r#"{"access_token":"ya29.parity_mock"}"#;
                    format!(
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        b.len(),
                        b
                    )
                } else if first.starts_with("POST /upload/youtube/v3/videos") {
                    format!(
                        "HTTP/1.1 200 OK\r\nLocation: {base_srv}/up/clip1\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                    )
                } else if first.starts_with("PUT /up/clip1") {
                    let b = r#"{"id":"yt_oauth_vid_123"}"#;
                    format!(
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        b.len(),
                        b
                    )
                } else if first.starts_with("GET /youtube/v3/videos") {
                    let b = r#"{"items":[{"id":"yt_oauth_vid_123","status":{"uploadStatus":"processed"}}]}"#;
                    format!(
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        b.len(),
                        b
                    )
                } else {
                    "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".into()
                };
                let _ = sock.write_all(resp.as_bytes()).await;
                let _ = sock.shutdown().await;
            });
        }
    });

    // Fixture growth clip before bootstrap so GrowthStudio indexes it
    std::fs::write(root.join("growth_clips/clip_demo.mp4"), b"clip-mp4").unwrap();
    std::fs::write(
        root.join("growth_clips/clips_index.json"),
        json!([{
            "id": "clip-yt-1",
            "filename": "clip_demo.mp4",
            "hookText": "Clip OAuth2",
            "sourceTitle": "Fuente",
            "caption": "Descripción",
            "hashtags": ["#Shorts", "#Gaming"]
        }])
        .to_string(),
    )
    .unwrap();

    let mut paths = AppPaths::new(&root);
    paths.kids_shorts_base_dir = kids_base.clone();
    let mut state = AppState::bootstrap(paths.clone()).unwrap();
    let mut yt_cfg = p9x_stream::YouTubeAnalyticsConfig::for_paths(
        paths.root.clone(),
        &paths.kids_shorts_base_dir,
    );
    // Point OAuth base to closed loopback port so tests never hit real Google APIs.
    yt_cfg.oauth_token_url = "http://127.0.0.1:9/token".into();
    yt_cfg.youtube_api_base = "http://127.0.0.1:9/v3".into();
    yt_cfg.ytdlp_bin_override = Some(fake_ytdlp);
    state.yt_analytics = std::sync::Arc::new(p9x_stream::YouTubeAnalyticsStore::with_config(
        paths.youtube_analytics_cache_json.clone(),
        600.0,
        yt_cfg,
    ));
    state.kids_shorts = std::sync::Arc::new(
        (*state.kids_shorts)
            .clone()
            .with_youtube_publisher_config(p9x_content::YouTubePublisherConfig {
                api_base: yt_mock_base.clone(),
                oauth_token_url: format!("{yt_mock_base}/token"),
                chunk_size_bytes: 8 * 1024 * 1024,
                status_poll_attempts: 1,
                status_poll_interval: Duration::from_millis(10),
                request_timeout: Duration::from_secs(5),
                retry_backoff_base: Duration::from_millis(10),
            }),
    );
    let bootstrap_accounts = state.build_bootstrap_payload()["accounts"].clone();

    let mut main_rx = state.bus.subscribe_main();
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move { axum::serve(listener, build_app(state)).await.unwrap() });

    // 1. Unified accounts projection on GET /api/accounts & bootstrap.accounts (without mutating AccountStore)
    let (st, acc_res) = request(addr, "GET", "/api/accounts", "").await;
    assert_eq!(st, 200, "{acc_res}");
    assert_eq!(acc_res["accounts"], bootstrap_accounts);
    let accs = acc_res["accounts"].as_array().unwrap();
    assert!(accs.iter().any(|a| a["id"] == "yt-ks-hades" && a["platform"] == "youtube" && a["source"] == "kids_shorts_oauth" && a["verified"] == true));
    assert!(accs.iter().any(|a| a["id"] == "yt-ks-angel" && a["oauthExpired"] == true && a["verified"] == false));
    assert!(accs.iter().any(|a| a["id"] == "yt-ks-dyn_yt" && a["name"] == "Dynamic YT Official"));
    let acc_str = acc_res.to_string();
    assert!(!acc_str.contains("never-leak"));
    assert!(p9x_core::AccountStore::load(paths.clone()).unwrap().list_accounts_safe().is_empty());

    // 2. Kids Shorts state snapshot parity
    let (st, ks) = request(addr, "GET", "/api/kids-shorts/state", "").await;
    assert_eq!(st, 200);
    assert!(ks["characters"].as_array().unwrap().len() >= 25);
    assert_eq!(ks["pendingUploadCount"], 1);
    assert_eq!(ks["videos"][0]["url"], "/kids-shorts-videos/short_shadow_guess_hades_99.mp4");
    assert_eq!(ks["videos"][0]["status"], "simulated");
    assert_eq!(ks["videos"][0]["game"], "Roblox Doors");
    assert_eq!(ks["videos"][0]["vlmScore"], "9/10");
    assert!(ks["settings"]["schedule"][0]["effectiveTime"].is_string());

    // 3. Zendriver save & delete return full snapshot (never wiping UI state)
    let (st, zd_save) = post(
        addr,
        "/api/kids-shorts/zendriver/hades/cookies",
        json!({ "cookies": "SID=aaa; SAPISID=bbb" }),
    )
    .await;
    assert_eq!(st, 200, "{zd_save}");
    assert_eq!(zd_save["ok"], true);
    assert_eq!(zd_save["result"]["count"], 2);
    assert!(zd_save["channels"].is_array());
    assert!(zd_save["videos"].is_array());
    let (st, zd_del) = request(addr, "DELETE", "/api/kids-shorts/zendriver/hades/cookies", "").await;
    assert_eq!(st, 200, "{zd_del}");
    assert_eq!(zd_del["ok"], true);
    assert!(zd_del["channels"].is_array());

    // 4. Delete video returns full snapshot + deleted
    let (st, del_vid) = request(
        addr,
        "DELETE",
        "/api/kids-shorts/videos/short_shadow_guess_hades_99.mp4",
        "",
    )
    .await;
    assert_eq!(st, 200, "{del_vid}");
    assert_eq!(del_vid["ok"], true);
    assert_eq!(del_vid["result"]["deleted"], true);
    assert_eq!(del_vid["videos"].as_array().unwrap().len(), 0);

    // 5. Analytics ?refresh=1 runs script and exposes top-level channels + totals + analytics
    let (st, ana) = request(addr, "GET", "/api/kids-shorts/analytics?refresh=1", "").await;
    assert_eq!(st, 200, "{ana}");
    assert_eq!(ana["ok"], true);
    assert_eq!(ana["totals"]["subscribers"], 69);
    assert_eq!(ana["channels"][0]["id"], "hades");
    assert_eq!(ana["analytics"]["totals"]["views"], 1200);

    // 6. Remotion produce + cancel return full RemotionBridgeState
    let (st, rem_prod) = post(
        addr,
        "/api/kids-shorts/remotion/produce",
        json!({ "topic": "Top 3 secretos de Roblox Doors", "account": "hades" }),
    )
    .await;
    assert_eq!(st, 200, "{rem_prod}");
    assert_eq!(rem_prod["ok"], true);
    assert_eq!(rem_prod["running"], true);
    assert!(rem_prod["job"].is_object());
    let (st, rem_can) = post(addr, "/api/kids-shorts/remotion/cancel", json!({})).await;
    assert_eq!(st, 200, "{rem_can}");
    assert_eq!(rem_can["ok"], true);
    assert_eq!(rem_can["running"], false);
    assert_eq!(rem_can["cancelled"], true);

    // 7. OAuth callback HTML emits postMessage
    let mut cb_stream = TcpStream::connect(addr).await.unwrap();
    cb_stream
        .write_all(format!("GET /oauth/youtube/callback HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\n\r\n").as_bytes())
        .await
        .unwrap();
    let mut cb_resp = String::new();
    timeout(Duration::from_secs(5), cb_stream.read_to_string(&mut cb_resp))
        .await
        .unwrap()
        .unwrap();
    assert!(cb_resp.contains("p9x_youtube_oauth_done"), "cb={cb_resp}");

    // 8. Live log streaming + POST /api/kids-shorts/cancel cleans .mp4.part
    let (st, prod) = post(
        addr,
        "/api/kids-shorts/produce",
        json!({ "account": "hades", "noUpload": true }),
    )
    .await;
    assert_eq!(st, 202, "{prod}");
    timeout(Duration::from_secs(5), async {
        loop {
            if let Ok(ev) = main_rx.recv().await
                && ev.event == "kids_shorts_log"
                && ev.data["message"]
                    .as_str()
                    .is_some_and(|m| m.contains("Fixture worker iniciado"))
            {
                break;
            }
        }
    })
    .await
    .expect("live kids_shorts_log event received");
    assert!(kids_base.join("output/cancelled_render.mp4.part").is_file());
    let (st, cancelled) = post(addr, "/api/kids-shorts/cancel", json!({})).await;
    assert_eq!(st, 200, "{cancelled}");
    assert_eq!(cancelled["ok"], true);
    assert_eq!(cancelled["result"]["cancelled"], true);
    assert!(!kids_base.join("output/cancelled_render.mp4.part").exists());

    // 9. POST /api/youtube/clips/{id}/upload prefers OAuth2 when channel OAuth2 is active (no cookies needed)
    let (st, up_res) = post(
        addr,
        "/api/youtube/clips/clip-yt-1/upload",
        json!({ "account": "hades", "privacy": "public" }),
    )
    .await;
    assert_eq!(st, 200, "{up_res}");
    assert_eq!(up_res["ok"], true);
    assert_eq!(up_res["result"]["video_id"], "yt_oauth_vid_123");
    assert_eq!(up_res["result"]["engine"], "oauth2");

    yt_mock_server.abort();
    server.abort();
    let _ = server.await;
    std::fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn phase2_ui_backend_contracts_and_zero_silent_stubs() {
    use base64::{Engine, engine::general_purpose::STANDARD};

    let root = std::env::temp_dir().join(p9x_core::short_id("p9x-phase2-contracts"));
    let mut paths = AppPaths::new(&root);
    paths.kids_shorts_base_dir = root.join("kids");
    std::fs::create_dir_all(&paths.tiktok_logs_dir).unwrap();
    std::fs::write(
        &paths.rapidapi_quota_json,
        serde_json::to_vec(&json!({
            "limit": 5000,
            "remaining": 4200,
            "reset": 1_800_000_000u64,
            "updated_at": 1_750_000_000.0,
            "source": "test"
        }))
        .unwrap(),
    )
    .unwrap();

    let mut state = AppState::bootstrap(paths.clone()).unwrap();
    state.vpn = std::sync::Arc::new(p9x_core::VpnManager::new(Some(root.join("no-daemon.sock"))));

    // Minimal valid 44-byte + 80-byte PCM16 WAV (44100Hz mono 16-bit)
    let make_wav = || -> Vec<u8> {
        let mut wav = Vec::with_capacity(44 + 8820);
        let data_len: u32 = 8820;
        let riff_len: u32 = 36 + data_len;
        wav.extend_from_slice(b"RIFF");
        wav.extend_from_slice(&riff_len.to_le_bytes());
        wav.extend_from_slice(b"WAVEfmt ");
        wav.extend_from_slice(&16u32.to_le_bytes());
        wav.extend_from_slice(&1u16.to_le_bytes()); // PCM
        wav.extend_from_slice(&1u16.to_le_bytes()); // mono
        wav.extend_from_slice(&44100u32.to_le_bytes());
        wav.extend_from_slice(&88200u32.to_le_bytes());
        wav.extend_from_slice(&2u16.to_le_bytes());
        wav.extend_from_slice(&16u16.to_le_bytes());
        wav.extend_from_slice(b"data");
        wav.extend_from_slice(&data_len.to_le_bytes());
        wav.extend(std::iter::repeat_n(0u8, data_len as usize));
        wav
    };
    let wav_fixture = make_wav();
    let wav_for_mock = wav_fixture.clone();

    let tts_listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let tts_url = format!("http://{}", tts_listener.local_addr().unwrap());
    state.tts = p9x_core::TtsClient::new(Some(tts_url.clone()));
    let tts_server = tokio::spawn(async move {
        let app = axum::Router::new()
            .route(
                "/health",
                axum::routing::get(|| async {
                    axum::Json(json!({ "status": "ok", "qwen3_tts": true, "cloning_ready": true }))
                }),
            )
            .route(
                "/voices",
                axum::routing::get(|| async {
                    axum::Json(json!({
                        "status": "ok",
                        "cloning_ready": true,
                        "voices": [{ "id": "qwen3:ryan", "name": "Ryan" }]
                    }))
                }),
            )
            .route(
                "/synthesize",
                axum::routing::post(move |axum::Json(payload): axum::Json<Value>| {
                    let bytes = wav_for_mock.clone();
                    async move {
                        assert_eq!(payload["rate"], "+10%");
                        assert_eq!(payload["language"], "English");
                        let out_path = payload["output_path"].as_str().unwrap();
                        std::fs::write(out_path, &bytes).unwrap();
                        axum::Json(json!({
                            "status": "ok",
                            "duration": 1.25,
                            "engine": "Piper ONNX (en_US)",
                            "voice": payload["voice"].as_str().unwrap_or("qwen3:ryan"),
                            "output_path": out_path
                        }))
                    }
                }),
            );
        axum::serve(tts_listener, app).await.unwrap();
    });

    // Seed a C-Drama series in cdrama queue JSON so all 6 mutations can be tested deterministically
    let series_dir = root.join("cdrama_fixture");
    std::fs::create_dir_all(&series_dir).unwrap();
    let dummy_vid = series_dir.join("ep1.mp4");
    std::fs::write(&dummy_vid, b"mp4").unwrap();
    std::fs::write(
        &paths.cdrama_series_queue_json,
        serde_json::to_vec_pretty(&json!({
            "series": [{
                "id": "cd-test-1",
                "title": "Serie Prueba",
                "video_path": dummy_vid.to_string_lossy(),
                "next_part": 1,
                "total_parts": 10,
                "active": false,
                "mode": "story_arc",
                "suspense_level": "high",
                "render_engine": "hybrid_remotion",
                "clip_sec": 60,
                "speed": 1.0,
                "target_handle": ""
            }]
        }))
        .unwrap(),
    )
    .unwrap();
    state.cdrama = std::sync::Arc::new(p9x_content::CdramaEngine::new(
        paths.clone(),
        state.llm.clone(),
    ));

    // Seed a TikTok account for safety + streamlabs tests and a Facebook account for FB campaign tests
    state
        .store
        .upsert_account(
            p9x_core::Account {
                id: "acc-sec-tt".into(),
                name: "Canal Test".into(),
                platform: "tiktok".into(),
                auth_type: "cookies".into(),
                username: "canaltest".into(),
                ..Default::default()
            },
            None,
        )
        .unwrap();
    state
        .store
        .upsert_account(
            p9x_core::Account {
                id: "acc-fb-1".into(),
                name: "FB Page Test".into(),
                platform: "facebook".into(),
                auth_type: "token".into(),
                ..Default::default()
            },
            None,
        )
        .unwrap();

    // Check ServerWarmupBusy detects growth_upload_lock contention (no stub `None`)
    assert!(state.warmup.get_status().is_object());
    let lock_guard = state.growth_upload_lock.clone().lock_owned().await;
    // Play TTS with no active streams returns 0 (never stub 1)
    let tmp_wav = root.join("probe_tts.wav");
    std::fs::write(&tmp_wav, &wav_fixture).unwrap();
    assert_eq!(state.streams.play_tts_on_stream("all", &tmp_wav, 100, 35), 0);
    drop(lock_guard);

    // Verify FacebookReelsStudio points to growth_clips (not non-existent clips_out)
    assert_eq!(state.growth.clips_dir, paths.root.join("growth_clips"));

    let state_for_assertions = state.clone();
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        axum::serve(listener, build_app(state)).await.unwrap();
    });

    // 1. Alerts JSON { filename, dataBase64 } upload + validation + delete returns sounds/config
    let tiny_gif: &[u8] = b"GIF89a\x01\x00\x01\x00\x80\x00\x00\x00\x00\x00\xff\xff\xff!\xf9\x04\x01\x00\x00\x00\x00,\x00\x00\x00\x00\x01\x00\x01\x00\x00\x02\x02D\x01\x00;";
    let (st, bad_gif) = post(
        addr,
        "/api/alerts/gifs",
        json!({ "filename": "../evil.gif", "dataBase64": STANDARD.encode(tiny_gif) }),
    )
    .await;
    assert_eq!(st, 400, "{bad_gif}");
    let (st, bad_b64) = post(
        addr,
        "/api/alerts/gifs",
        json!({ "filename": "ok.gif", "dataBase64": "data:image/gif;notbase64,abc" }),
    )
    .await;
    assert_eq!(st, 400, "{bad_b64}");
    let (st, ok_gif) = post(
        addr,
        "/api/alerts/gifs",
        json!({
            "name": "Hype",
            "filename": "hype.gif",
            "dataBase64": format!("data:image/gif;base64,{}", STANDARD.encode(tiny_gif))
        }),
    )
    .await;
    assert_eq!(st, 200, "{ok_gif}");
    assert_eq!(ok_gif["ok"], true);
    let gif_file = ok_gif["gif"]["filename"].as_str().unwrap();
    assert_eq!(
        std::fs::read(paths.alerts_gifs_dir.join(gif_file)).unwrap(),
        tiny_gif,
        "uploaded GIF bytes must match decoded base64, not JSON text"
    );

    let (st, ok_snd) = post(
        addr,
        "/api/alerts/sounds",
        json!({
            "filename": "ding.wav",
            "dataBase64": format!("data:audio/wav;base64,{}", STANDARD.encode(&wav_fixture))
        }),
    )
    .await;
    assert_eq!(st, 200, "{ok_snd}");
    let snd_file = ok_snd["sound"]["filename"].as_str().unwrap();
    assert_eq!(
        std::fs::read(paths.alerts_sounds_dir.join(snd_file)).unwrap(),
        wav_fixture
    );
    let (st, del_snd) = request(
        addr,
        "DELETE",
        &format!("/api/alerts/sounds/{snd_file}"),
        "",
    )
    .await;
    assert_eq!(st, 200, "{del_snd}");
    assert!(del_snd["sounds"].is_array());
    assert!(del_snd["config"].is_object());

    // 2. SSE overlay_init emits `config` and `active`
    let mut sse_stream = TcpStream::connect(addr).await.unwrap();
    sse_stream
        .write_all(
            format!("GET /api/overlay/events HTTP/1.1\r\nHost: {addr}\r\nAccept: text/event-stream\r\n\r\n")
                .as_bytes(),
        )
        .await
        .unwrap();
    let mut sse_buf = vec![0u8; 4096];
    let n = timeout(Duration::from_secs(3), sse_stream.read(&mut sse_buf))
        .await
        .unwrap()
        .unwrap();
    let sse_txt = String::from_utf8_lossy(&sse_buf[..n]);
    assert!(sse_txt.contains("event: overlay_init"), "{sse_txt}");
    let data_line = sse_txt
        .lines()
        .find_map(|l| l.strip_prefix("data: "))
        .expect("overlay_init data line");
    let init_json: Value = serde_json::from_str(data_line).unwrap();
    assert!(init_json["config"].is_object(), "{init_json}");
    assert!(init_json["active"].is_object(), "{init_json}");
    drop(sse_stream);

    // 3. Voice Studio voices (`online`, `cloningReady`) and synthesize (`rate`, `language`, `duration`, `engine`)
    let (st, vs_voices) = request(addr, "GET", "/api/voice-studio/voices", "").await;
    assert_eq!(st, 200, "{vs_voices}");
    assert_eq!(vs_voices["online"], true);
    assert_eq!(vs_voices["cloningReady"], true);
    let (st, vs_synth) = post(
        addr,
        "/api/voice-studio/synthesize",
        json!({
            "text": "Hello stream",
            "voice": "qwen3:ryan",
            "rate": "+10%",
            "language": "English"
        }),
    )
    .await;
    assert_eq!(st, 200, "{vs_synth}");
    assert_eq!(vs_synth["duration"], 1.25);
    assert_eq!(vs_synth["engine"], "Piper ONNX (en_US)");
    assert_eq!(vs_synth["rate"], "+10%");
    assert_eq!(vs_synth["language"], "English");

    // 4. Growth: upsert targets without duplicate, patch followersAbsolute & promoEnabled, merge autopilot
    let (st, _) = post(
        addr,
        "/api/growth/targets",
        json!({
            "id": "gt-1",
            "handle": "canal_one",
            "name": "One",
            "autopilot": { "enabled": true, "status": "waiting", "legacyKeep": 42 }
        }),
    )
    .await;
    assert_eq!(st, 200);
    // Re-POST same id updates instead of duplicating
    let (st, upserted) = post(
        addr,
        "/api/growth/targets",
        json!({
            "id": "gt-1",
            "handle": "canal_one",
            "name": "One Updated",
            "promoEnabled": true
        }),
    )
    .await;
    assert_eq!(st, 200, "{upserted}");
    assert_eq!(state_for_assertions.store.snapshot().growth_targets.len(), 1);
    assert_eq!(upserted["target"]["autopilot"]["legacyKeep"], 42);

    // PATCH target persists followersAbsolute and promoEnabled
    let (st, patched) = request(
        addr,
        "PATCH",
        "/api/growth/targets/gt-1",
        &json!({ "followersAbsolute": 777, "promoEnabled": false }).to_string(),
    )
    .await;
    assert_eq!(st, 200, "{patched}");
    assert_eq!(patched["target"]["currentFollowers"], 777);
    assert_eq!(patched["target"]["promoEnabled"], false);

    // PATCH autopilot merges partially and rejects invalid range
    let (st, _) = request(
        addr,
        "PATCH",
        "/api/growth/targets/gt-1/autopilot",
        &json!({ "intervalMinutes": 0 }).to_string(),
    )
    .await;
    assert_eq!(st, 400);
    let (st, merged_ap) = request(
        addr,
        "PATCH",
        "/api/growth/targets/gt-1/autopilot",
        &json!({ "enabled": false, "intervalMinutes": 90 }).to_string(),
    )
    .await;
    assert_eq!(st, 200, "{merged_ap}");
    assert_eq!(merged_ap["target"]["autopilot"]["enabled"], false);
    assert_eq!(merged_ap["target"]["autopilot"]["intervalMinutes"], 90);
    assert_eq!(merged_ap["target"]["autopilot"]["legacyKeep"], 42);

    // 5. C-Drama: nextPart validation + all mutations return `series` array
    let (st, _) = request(
        addr,
        "PATCH",
        "/api/growth/cdrama/series/cd-test-1/part",
        &json!({ "nextPart": 0 }).to_string(),
    )
    .await;
    assert_eq!(st, 400);
    let (st, cd_part) = request(
        addr,
        "PATCH",
        "/api/growth/cdrama/series/cd-test-1/part",
        &json!({ "nextPart": 5 }).to_string(),
    )
    .await;
    assert_eq!(st, 200, "{cd_part}");
    assert!(cd_part["series"].is_array());
    assert_eq!(cd_part["series"][0]["next_part"], 5);
    let (st, cd_assign) = request(
        addr,
        "PATCH",
        "/api/growth/cdrama/series/cd-test-1/assign",
        &json!({ "targetHandle": "canal_one" }).to_string(),
    )
    .await;
    assert_eq!(st, 200, "{cd_assign}");
    assert!(cd_assign["series"].is_array());
    let (st, cd_act) = post(addr, "/api/growth/cdrama/series/cd-test-1/activate", json!({})).await;
    assert_eq!(st, 200, "{cd_act}");
    assert!(cd_act["series"].is_array());
    let (st, cd_del) = request(addr, "DELETE", "/api/growth/cdrama/series/cd-test-1", "").await;
    assert_eq!(st, 200, "{cd_del}");
    assert!(cd_del["series"].is_array());
    assert_eq!(cd_del["series"].as_array().unwrap().len(), 0);
    let (st, _) = request(addr, "DELETE", "/api/growth/cdrama/series/missing", "").await;
    assert_eq!(st, 404);

    // 6. Facebook delete wrapped in fb_reply
    let (st, fb_c) = post(
        addr,
        "/api/facebook/campaigns",
        json!({ "name": "FB Test", "accountId": "acc-fb-1" }),
    )
    .await;
    assert_eq!(st, 200, "{fb_c}");
    let fb_id = fb_c["campaign"]["id"].as_str().expect("fb campaign id");
    let (st, fb_d) = request(
        addr,
        "DELETE",
        &format!("/api/facebook/campaigns/{fb_id}"),
        "",
    )
    .await;
    assert_eq!(st, 200, "{fb_d}");
    assert_eq!(fb_d["ok"], true);
    assert!(fb_d["campaigns"].is_array());

    // 7. Streamlabs codeOrUrl extraction + validation
    assert_eq!(
        crate::routes_core::extract_streamlabs_code(
            "https://streamlabs.com/auth/callback?state=xyz&code=SL_AUTH_999&foo=bar"
        ),
        "SL_AUTH_999"
    );
    let (st, _) = post(
        addr,
        "/api/accounts/streamlabs/auth-exchange",
        json!({ "codeOrUrl": "" }),
    )
    .await;
    assert_eq!(st, 400);

    // 8. Safety Monitor: real failure returns 502 (not fake ok: true) and persists error
    let (st, _) = post(addr, "/api/safety/acc-sec-tt/check", json!({})).await;
    assert_eq!(st, 502);
    let (st, safety_get) = request(addr, "GET", "/api/safety", "").await;
    assert_eq!(st, 200, "{safety_get}");
    assert!(safety_get["safety"]["accounts"].is_array());
    assert_eq!(safety_get["safety"]["accounts"][0]["status"], "error");

    // 9. Bootstrap telemetry (`vpn`, `system.vaapiSupported`, `system.rapidApiQuota`, `system.network`) + DELETE /api/analytics/live
    let (st, boot) = request(addr, "GET", "/api/bootstrap", "").await;
    assert_eq!(st, 200, "{boot}");
    assert!(boot["vpn"].is_object(), "bootstrap missing vpn");
    assert!(boot["system"]["vaapiSupported"].is_boolean());
    assert_eq!(boot["system"]["rapidApiQuota"]["remaining"], 4200);
    assert!(boot["system"]["network"]["rxBps"].is_number());
    let (st, ana_del) = request(addr, "DELETE", "/api/analytics/live", "").await;
    assert_eq!(st, 200, "{ana_del}");
    assert!(ana_del["analytics"].is_object());

    server.abort();
    tts_server.abort();
    let _ = server.await;
    let _ = tts_server.await;
    std::fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn phase3_roblox_auth_contracts_and_chat_sync() {
    let root = std::env::temp_dir().join(p9x_core::short_id("p9x-phase3-roblox"));
    let mut paths = AppPaths::new(&root);
    paths.kids_shorts_base_dir = root.join("kids");
    let state = AppState::bootstrap(paths.clone()).unwrap();
    let bridge_key = state.roblox_bridge_key();
    assert_eq!(bridge_key.len(), 28);

    // Seed an active roblox_chat oneshot so we can verify alerts_disconnect("roblox") clears it cleanly
    let (tx_stop, mut rx_stop) = tokio::sync::oneshot::channel::<()>();
    *state.roblox_chat.lock().await = Some(tx_stop);
    let state_ref = state.clone();

    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        axum::serve(listener, build_app(state)).await.unwrap();
    });

    // 1. /api/roblox/poll and /api/roblox/avatar MUST reject unauthenticated requests even when PIN is off
    let (st, _) = request(addr, "GET", "/api/roblox/poll", "").await;
    assert_eq!(st, 401, "/api/roblox/poll must reject missing credentials");
    let (st, _) = request(addr, "GET", "/api/roblox/avatar?user=demo", "").await;
    assert_eq!(st, 401, "/api/roblox/avatar must reject missing credentials");
    let (st, _) = request(addr, "GET", "/api/roblox/poll?key=wrongkey", "").await;
    assert_eq!(st, 401, "/api/roblox/poll must reject invalid bridge key");

    // 2. Valid Bridge key via ?key= authorizes poll & avatar
    let (st, poll_ok) = request(
        addr,
        "GET",
        &format!("/api/roblox/poll?key={bridge_key}&since=0"),
        "",
    )
    .await;
    assert_eq!(st, 200, "{poll_ok}");
    assert!(poll_ok["seq"].is_number());
    // Avatar with valid key & empty user returns 400; with unknown user returns 404 (not 401)
    let (st, _) = request(addr, "GET", &format!("/api/roblox/avatar?key={bridge_key}"), "").await;
    assert_eq!(st, 400);
    let (st, _) = request(
        addr,
        "GET",
        &format!("/api/roblox/avatar?key={bridge_key}&user=unknown_demo"),
        "",
    )
    .await;
    assert_eq!(st, 404);

    // 3. Valid Bridge key via x-roblox-key header also works
    let mut stream = TcpStream::connect(addr).await.unwrap();
    let req_hdr = format!(
        "GET /api/roblox/poll HTTP/1.1\r\nHost: {addr}\r\nx-roblox-key: {bridge_key}\r\nConnection: close\r\n\r\n"
    );
    stream.write_all(req_hdr.as_bytes()).await.unwrap();
    let mut resp_hdr = String::new();
    stream.read_to_string(&mut resp_hdr).await.unwrap();
    assert!(resp_hdr.starts_with("HTTP/1.1 200"), "{resp_hdr}");

    // 4. Contracts: /stage (`stageId`), /camera-focus (`durationSec`), /test (`type`, `tiktokUser`, `giftName`)
    let (st, stage_res) = post(addr, "/api/roblox/stage", json!({ "stageId": "cyber_street" })).await;
    assert_eq!(st, 200, "{stage_res}");
    assert_eq!(stage_res["stageId"], "cyber_street");
    assert_eq!(stage_res["event"]["stageId"], "cyber_street");
    assert_eq!(stage_res["state"]["config"]["stageMode"], "cyber_street");

    let (st, cam_res) = post(
        addr,
        "/api/roblox/camera-focus",
        json!({ "slot": "GoldenStatue", "durationSec": 7 }),
    )
    .await;
    assert_eq!(st, 200, "{cam_res}");
    assert_eq!(cam_res["event"]["slot"], "GoldenStatue");
    assert_eq!(cam_res["event"]["durationSec"], 7);

    // /test gift with tiktokUser + giftName
    let (st, gift_res) = post(
        addr,
        "/api/roblox/test",
        json!({
            "type": "gift",
            "tiktokUser": "vip_tester",
            "robloxUsername": "Builderman",
            "giftName": "Galaxy",
            "coins": 120
        }),
    )
    .await;
    assert_eq!(st, 200, "{gift_res}");
    assert_eq!(gift_res["event"]["tiktokUser"], "vip_tester");
    assert_eq!(gift_res["event"]["giftName"], "Galaxy");

    // /test link invalid username -> 400; valid -> 200
    let (st, _) = post(
        addr,
        "/api/roblox/test",
        json!({ "type": "link", "tiktokUser": "vip_tester", "robloxUsername": "!" }),
    )
    .await;
    assert_eq!(st, 400);
    let (st, link_res) = post(
        addr,
        "/api/roblox/test",
        json!({ "type": "link", "tiktokUser": "vip_tester", "robloxUsername": "Player_123" }),
    )
    .await;
    assert_eq!(st, 200, "{link_res}");

    // /test like + chat + reset
    let (st, like_res) = post(
        addr,
        "/api/roblox/test",
        json!({ "type": "like", "tiktokUser": "liker1", "count": 50 }),
    )
    .await;
    assert_eq!(st, 200, "{like_res}");
    let (st, chat_res) = post(
        addr,
        "/api/roblox/test",
        json!({ "type": "chat", "tiktokUser": "chatter1", "robloxUsername": "Roblox" }),
    )
    .await;
    assert_eq!(st, 200, "{chat_res}");
    let (st, reset_res) = post(addr, "/api/roblox/test", json!({ "type": "reset" })).await;
    assert_eq!(st, 200, "{reset_res}");
    assert!(reset_res["state"]["mainDonor"].is_null());

    // 5. Synchronization: alerts_disconnect("roblox") stops state.roblox_chat too
    let (st, disc_res) = post(addr, "/api/alerts/disconnect", json!({ "key": "roblox" })).await;
    assert_eq!(st, 200, "{disc_res}");
    assert!(rx_stop.try_recv().is_ok(), "alerts_disconnect('roblox') must signal roblox_chat stop");
    assert!(state_ref.roblox_chat.lock().await.is_none());

    // The Node child is an explicit fallback fixture (`backend: "node"`): verify handshake without opening a TikTok room.
    std::fs::write(root.join("roblox_chat_listener.js"), r#"
        if (process.argv[2] === 'no_room') {
            console.log(JSON.stringify({type: 'connected', roomId: ''}));
        } else {
            console.log(JSON.stringify({type: 'connected', roomId: 'fixture-room'}));
            process.stdin.resume();
        }
    "#).unwrap();
    let (st, refused) = post(
        addr,
        "/api/roblox/connect",
        json!({ "target": "no_room", "backend": "node" }),
    )
    .await;
    assert_eq!(st, 502, "{refused}");
    assert!(state_ref.roblox_chat.lock().await.is_none());
    let (st, active) = post(
        addr,
        "/api/roblox/connect",
        json!({ "target": "fixture", "backend": "node" }),
    )
    .await;
    assert_eq!(st, 200, "{active}");
    assert_eq!(active["backend"], "node");
    assert!(active["status"]["listeners"].as_array().unwrap().iter().any(|listener|
        listener["key"] == "roblox" && listener["state"] == "connected"
    ));
    let (st, _) = post(addr, "/api/roblox/disconnect", json!({})).await;
    assert_eq!(st, 200);

    // 6. When PIN is enabled, a valid PIN session cookie also authorizes /api/roblox/poll
    let (st, _) = post(addr, "/api/auth/pin", json!({ "pin": "4321" })).await;
    assert_eq!(st, 200);
    // Unauthenticated still 401
    let (st, _) = request(addr, "GET", "/api/roblox/poll", "").await;
    assert_eq!(st, 401);
    // Bridge key still 200 even with PIN enabled
    let (st, _) = request(addr, "GET", &format!("/api/roblox/poll?key={bridge_key}"), "").await;
    assert_eq!(st, 200);

    server.abort();
    let _ = server.await;
    std::fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn phase6_roblox_rust_webcast_parity_exclusivity_and_clean_shutdown() {
    use p9x_tiktok::webcast::{
        ProtoChatMessage, ProtoCommon, ProtoGiftMessage, ProtoGiftStruct, ProtoRoomUserSeqMessage,
        ProtoUser, WebcastResponse, encode_gzip_push_frame, encode_proto_chat,
        encode_proto_envelope, encode_proto_gift, encode_proto_room_user, encode_webcast_response,
        serve_mock_ws_session,
    };

    let root = std::env::temp_dir().join(p9x_core::short_id("p9x-phase6-roblox-rust"));
    let mut paths = AppPaths::new(&root);
    paths.kids_shorts_base_dir = root.join("kids");
    let state = AppState::bootstrap(paths).unwrap();
    let state_ref = state.clone();

    // Build anonymized PushFrame with chat + duplicate chat + combo gift (2 -> dup 2 -> 5 end) + viewers
    let user = ProtoUser {
        user_id: 501,
        nickname: "GifterRust".into(),
        avatar_thumb: None,
        unique_id: "gifter_rust".into(),
        sec_uid: String::new(),
    };
    let chat_msg = encode_proto_envelope(
        "WebcastChatMessage",
        7001,
        encode_proto_chat(&ProtoChatMessage {
            common: Some(ProtoCommon {
                method: "WebcastChatMessage".into(),
                msg_id: 7001,
                room_id: 880011,
                create_time: 1700000000,
                display_text: String::new(),
            }),
            user: Some(user.clone()),
            content: "hola desde rust".into(),
        }),
    );
    let gift_step2 = encode_proto_envelope(
        "WebcastGiftMessage",
        0,
        encode_proto_gift(&ProtoGiftMessage {
            common: None,
            gift_id: 5655,
            repeat_count: 2,
            combo_count: 2,
            user: Some(user.clone()),
            repeat_end: 0,
            group_id: 3001,
            gift: Some(ProtoGiftStruct {
                image: None,
                describe: "Rose".into(),
                id: 5655,
                diamond_count: 1,
                name: "Rose".into(),
                gift_type: 1,
            }),
        }),
    );
    let gift_step5 = encode_proto_envelope(
        "WebcastGiftMessage",
        0,
        encode_proto_gift(&ProtoGiftMessage {
            common: None,
            gift_id: 5655,
            repeat_count: 5,
            combo_count: 5,
            user: Some(user),
            repeat_end: 1,
            group_id: 3001,
            gift: Some(ProtoGiftStruct {
                image: None,
                describe: "Rose".into(),
                id: 5655,
                diamond_count: 1,
                name: "Rose".into(),
                gift_type: 1,
            }),
        }),
    );
    let viewers_msg = encode_proto_envelope(
        "WebcastRoomUserSeqMessage",
        7004,
        encode_proto_room_user(&ProtoRoomUserSeqMessage {
            common: None,
            total: 77,
            total_user: 150,
        }),
    );
    let push_bytes = encode_gzip_push_frame(
        vec![
            chat_msg.clone(),
            chat_msg,
            gift_step2.clone(),
            gift_step2,
            gift_step5,
            viewers_msg,
        ],
        88,
        true,
    );

    // Local mock WebSocket server (serves up to 2 sessions for replace test)
    let ws_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let ws_addr = ws_listener.local_addr().unwrap();
    let push_bytes_clone = push_bytes.clone();
    let ws_srv = tokio::spawn(async move {
        for _ in 0..2 {
            if let Ok((stream, _)) = ws_listener.accept().await {
                let frame = push_bytes_clone.clone();
                tokio::spawn(serve_mock_ws_session(stream, frame));
            }
        }
    });

    // Local mock HTTP sign server
    let sign_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let sign_addr = sign_listener.local_addr().unwrap();
    let ws_url = format!("ws://{ws_addr}/webcast/im/push/");
    let sign_srv = tokio::spawn(async move {
        for _ in 0..2 {
            if let Ok((mut stream, _)) = sign_listener.accept().await {
                let mut buf = [0_u8; 2048];
                let _ = stream.read(&mut buf).await;
                let body = encode_webcast_response(&WebcastResponse {
                    messages: Vec::new(),
                    cursor: "c0".into(),
                    fetch_interval: 1000,
                    now: 1700000000,
                    internal_ext: "ext".into(),
                    fetch_type: 1,
                    route_params: Default::default(),
                    heartbeat_duration: 10,
                    need_ack: false,
                    push_server: ws_url.clone(),
                });
                let header = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = stream.write_all(header.as_bytes()).await;
                let _ = stream.write_all(&body).await;
                let _ = stream.shutdown().await;
            }
        }
    });

    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        axum::serve(listener, build_app(state)).await.unwrap();
    });

    let sign_url = format!("http://{sign_addr}/sign");
    // 1. Default backend is Rust (no Node child spawned)
    let (st, res) = post(
        addr,
        "/api/roblox/connect",
        json!({
            "target": "sala_rust_mock",
            "roomId": "880011",
            "signServerUrl": sign_url,
            "maxReconnects": 0
        }),
    )
    .await;
    assert_eq!(st, 200, "{res}");
    assert_eq!(res["backend"], "rust");
    assert_eq!(res["chatMetrics"]["runtime"], "rust");
    assert_eq!(res["chatMetrics"]["active"], true);

    // 2. Session exclusivity: second connect without replace -> 409 Conflict
    let (st, conflict) = post(
        addr,
        "/api/roblox/connect",
        json!({
            "target": "sala_rust_mock",
            "roomId": "880011",
            "signServerUrl": sign_url
        }),
    )
    .await;
    assert_eq!(st, 409, "second roblox connect must be rejected: {conflict}");

    // Also alerts_connect(key="roblox") must be rejected with 409 while roblox_connect is active
    let (st, conflict_alerts) = post(
        addr,
        "/api/alerts/connect",
        json!({
            "key": "roblox",
            "target": "sala_rust_mock",
            "roomId": "880011",
            "signServerUrl": sign_url
        }),
    )
    .await;
    assert_eq!(st, 409, "alerts_connect('roblox') must not duplicate active roblox session: {conflict_alerts}");

    // 3. Wait briefly for async frames to be processed through RoomEventProcessor + RobloxChatDispatcher
    tokio::time::sleep(std::time::Duration::from_millis(120)).await;
    let (st, rbx_state) = request(addr, "GET", "/api/roblox/state", "").await;
    assert_eq!(st, 200, "{rbx_state}");
    assert_eq!(rbx_state["totalViewers"], 77);
    assert_eq!(rbx_state["mainDonor"]["tiktokUser"], "gifter_rust");
    assert_eq!(
        rbx_state["mainDonor"]["streakCoins"], 5,
        "combo 2 + delta 3 must total 5 streakCoins without duplicates: {}",
        rbx_state["mainDonor"]
    );
    assert_eq!(rbx_state["mainDonor"]["streakGifts"], 2);
    assert_eq!(rbx_state["mainDonor"]["repeatCount"], 3);
    assert_eq!(rbx_state["chatMetrics"]["runtime"], "rust");
    assert!(rbx_state["chatMetrics"]["eventsProcessed"].as_u64().unwrap_or(0) >= 4);
    assert!(rbx_state["chatMetrics"]["eventsDroppedDuplicate"].as_u64().unwrap_or(0) >= 2);

    // 4. Clean replacement (`replace: true`) swaps session without 409
    let (st, replaced) = post(
        addr,
        "/api/roblox/connect",
        json!({
            "target": "sala_rust_mock",
            "roomId": "880011",
            "signServerUrl": sign_url,
            "replace": true
        }),
    )
    .await;
    assert_eq!(st, 200, "{replaced}");
    assert_eq!(replaced["backend"], "rust");

    // 5. Clean shutdown leaves zero active sessions
    let (st, _) = post(addr, "/api/roblox/disconnect", json!({})).await;
    assert_eq!(st, 200);
    tokio::time::sleep(std::time::Duration::from_millis(80)).await;
    assert!(state_ref.roblox_chat.lock().await.is_none());
    assert!(!state_ref.roblox.chat_metrics_snapshot().active);

    ws_srv.abort();
    sign_srv.abort();
    server.abort();
    let _ = server.await;
    std::fs::remove_dir_all(root).unwrap();
}
