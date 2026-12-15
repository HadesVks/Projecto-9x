//! Native Rust Google Flow (Veo / Imagen) automation via direct stealth CDP + HTTP.
//!
//! Migrated 1:1 from `google_flow_generator.py`:
//! - Session & blocker probing (`probe_flow`)
//! - Policy-safe 9:16 anchor image generation (`create_safe_anchor`)
//! - Frames-to-Video prompt submission, polling, CDP network/DOM MP4 capture,
//!   HTTP download with cookies, and FFmpeg 720x1280@24fps normalization (`generate_clips`,
//!   `download_latest`, `download_batch`).

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use clap::Parser;
use p9x_core::{P9xError, P9xResult};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::process::Command;
use tracing::{info, warn};

use crate::cdp::{CdpBrowserOptions, CdpCookieParam, CdpTab, StealthBrowser, normalize_same_site};
use crate::http::{StealthHttpClient, StealthHttpConfig, cookies_to_header};

pub const DEFAULT_COOKIES: &str = "/home/hades/Proyectos/Projecto-9x/data/google_flow_cookies.json";
pub const DEFAULT_PLAN: &str = "/home/hades/Proyectos/Projecto-9x/data/vtuber_flow_plan.json";
pub const DEFAULT_ANCHOR: &str = "/home/hades/Proyectos/Projecto-9x/data/vtuber_anchor.png";
pub const DEFAULT_OUT_DIR: &str =
    "/home/hades/Proyectos/Projecto-9x/dance_party/vtuber_profiles/default";
pub const DEFAULT_PROJECT_URL: &str =
    "https://flow.google.com/project/2c449ee0-a68e-4ef2-a669-4a946e2df7e2";
pub const FLOW_HOME_URL: &str = "https://flow.google.com/";
pub const DEFAULT_FLOW_MODEL: &str = "Omni 1.2 Flash";
pub const FLOW_USER_AGENT: &str = "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";

/// CLI arguments matching `google_flow_generator.py`.
#[derive(Debug, Clone, Parser)]
#[command(name = "google-flow", about = "Google Flow VTuber clip generator (Direct CDP Stealth)")]
pub struct GoogleFlowCliArgs {
    #[arg(long)]
    pub probe: bool,
    #[arg(long = "create-safe-anchor")]
    pub create_safe_anchor: bool,
    #[arg(long = "download-latest", default_value = "")]
    pub download_latest: String,
    #[arg(long = "download-batch", default_value = "")]
    pub download_batch: String,
    #[arg(long)]
    pub generate: bool,
    #[arg(long, default_value = FLOW_HOME_URL)]
    pub url: String,
    #[arg(long = "project-url", default_value = DEFAULT_PROJECT_URL)]
    pub project_url: String,
    #[arg(long, default_value = DEFAULT_COOKIES)]
    pub cookies: PathBuf,
    #[arg(long, default_value = DEFAULT_PLAN)]
    pub plan: PathBuf,
    #[arg(long = "out-dir", default_value = DEFAULT_OUT_DIR)]
    pub out_dir: PathBuf,
    #[arg(long, default_value = DEFAULT_FLOW_MODEL)]
    pub model: String,
    #[arg(long, default_value = "")]
    pub only: String,
    #[arg(long = "max-clips", default_value_t = 0)]
    pub max_clips: usize,
    #[arg(long, default_value_t = 240)]
    pub timeout: u64,
    #[arg(long = "lock-end-frame")]
    pub lock_end_frame: bool,
    #[arg(long)]
    pub force: bool,
    #[arg(long, default_value = "/tmp/flow_probe.png")]
    pub screenshot: PathBuf,
}

#[derive(Debug, Clone, Deserialize)]
pub struct FlowPlan {
    #[serde(default)]
    pub output_dir: Option<String>,
    #[serde(default)]
    pub visual_identity_bible: Option<FlowIdentityBible>,
    #[serde(default)]
    pub clips: Vec<FlowClipSpec>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct FlowIdentityBible {
    #[serde(default)]
    pub anchor_generation_fallback_prompt: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct FlowClipSpec {
    pub id: String,
    #[serde(default)]
    pub state: String,
    pub filename: String,
    pub prompt: String,
    #[serde(default = "default_priority")]
    pub priority: i32,
    #[serde(default = "default_true")]
    pub use_anchor: bool,
}

fn default_priority() -> i32 {
    999
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FlowProbeResult {
    pub cookies_loaded: usize,
    pub final_url: String,
    pub title: String,
    pub blocker: Option<String>,
    pub screenshot_path: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FlowGenerationSummary {
    pub generated: Vec<String>,
    pub skipped: Vec<String>,
    pub failed: Vec<String>,
    pub blocker: Option<String>,
}

/// Load Google Flow cookies JSON from disk.
pub fn load_flow_cookies(cookies_path: &Path) -> P9xResult<Vec<CdpCookieParam>> {
    let raw = std::fs::read_to_string(cookies_path).map_err(|e| {
        P9xError::NotFound(format!(
            "Failed reading Google Flow cookies {}: {e}",
            cookies_path.display()
        ))
    })?;
    parse_flow_cookies_str(&raw)
}

/// Parse Google Flow cookies JSON array (normalizing `sameSite` and `expirationDate`).
pub fn parse_flow_cookies_str(raw: &str) -> P9xResult<Vec<CdpCookieParam>> {
    let items: Vec<Value> = serde_json::from_str(raw.trim_start_matches('\u{feff}'))
        .map_err(|e| P9xError::BadRequest(format!("Invalid Google Flow cookies JSON: {e}")))?;
    let mut out = Vec::with_capacity(items.len());
    for c in items {
        let Some(obj) = c.as_object() else { continue };
        let name = obj
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .trim()
            .to_string();
        let domain = obj
            .get("domain")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .trim()
            .to_string();
        let Some(val_v) = obj.get("value") else { continue };
        if name.is_empty() || domain.is_empty() || val_v.is_null() {
            continue;
        }
        let value = match val_v {
            Value::String(s) => s.clone(),
            Value::Number(n) => n.to_string(),
            Value::Bool(b) => b.to_string(),
            _ => continue,
        };
        let secure = obj.get("secure").and_then(Value::as_bool).unwrap_or(false);
        let http_only = obj
            .get("httpOnly")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let path = obj
            .get("path")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .unwrap_or("/")
            .to_string();
        let same_site = obj
            .get("sameSite")
            .and_then(Value::as_str)
            .and_then(normalize_same_site)
            .map(|ss| {
                if ss == "None" && !secure {
                    "Lax".to_string()
                } else {
                    ss.to_string()
                }
            });
        let is_session = obj.get("session").and_then(Value::as_bool).unwrap_or(false);
        let expires = if is_session {
            None
        } else {
            obj.get("expirationDate")
                .or_else(|| obj.get("expires"))
                .and_then(Value::as_f64)
                .filter(|e| *e > 0.0)
        };
        out.push(CdpCookieParam {
            name,
            value,
            domain,
            path,
            secure,
            http_only,
            same_site,
            expires,
        });
    }
    Ok(out)
}

/// Pure blocker detection on URL and visible body text (never attempts to bypass CAPTCHAs).
pub fn detect_blocker_from_page(url: &str, body_text: &str) -> Option<String> {
    let url_low = url.to_ascii_lowercase();
    if url_low.contains("accounts.google.com") || url_low.contains("servicelogin") {
        return Some(format!("Google login/auth redirect: {url}"));
    }
    if url_low.contains("sorry/index") || url_low.contains("captcha") {
        return Some(format!("CAPTCHA/anti-bot URL: {url}"));
    }
    let body_low = body_text.chars().take(4000).collect::<String>().to_ascii_lowercase();
    for kw in [
        "unusual traffic",
        "i'm not a robot",
        "verify you are human",
        "recaptcha",
        "not enough credits",
        "out of credits",
        "insufficient credits",
    ] {
        if body_low.contains(kw) {
            return Some(format!("Blocker detected in page text: {kw}"));
        }
    }
    None
}

async fn detect_blocker(tab: &CdpTab) -> Option<String> {
    let url = tab.current_url().await;
    let body = tab
        .evaluate_string("document.body ? document.body.innerText.slice(0, 4000) : ''")
        .await;
    detect_blocker_from_page(&url, &body)
}

/// Normalize a generated clip to 720x1280 @ 24fps H.264 silent (`+faststart`) via FFmpeg.
pub async fn normalize_clip(input_path: &Path, output_path: &Path) -> P9xResult<()> {
    if let Some(parent) = output_path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let out = tokio::time::timeout(
        std::time::Duration::from_secs(180),
        Command::new("ffmpeg")
            .kill_on_drop(true)
            .stdin(std::process::Stdio::null())
            .args([
                "-y",
                "-i",
                &input_path.display().to_string(),
                "-vf",
                "scale=720:1280:force_original_aspect_ratio=increase,crop=720:1280,fps=24,format=yuv420p",
                "-an",
                "-c:v",
                "libx264",
                "-preset",
                "veryfast",
                "-crf",
                "20",
                "-movflags",
                "+faststart",
                &output_path.display().to_string(),
            ])
            .output(),
    )
    .await
    .map_err(|_| P9xError::Internal("ffmpeg normalize_clip timeout (180s)".into()))?
    .map_err(|e| P9xError::Internal(format!("Failed spawning ffmpeg: {e}")))?;

    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        let tail: String = stderr
            .chars()
            .rev()
            .take(500)
            .collect::<String>()
            .chars()
            .rev()
            .collect();
        return Err(P9xError::Internal(format!(
            "FFmpeg normalization failed: {tail}"
        )));
    }
    Ok(())
}

async fn launch_flow_browser(cookies: Vec<CdpCookieParam>) -> P9xResult<StealthBrowser> {
    StealthBrowser::launch(CdpBrowserOptions {
        cookies,
        headless: true,
        locale: Some("en-US".into()),
        user_agent: Some(FLOW_USER_AGENT.into()),
        width: 1440,
        height: 900,
        ..Default::default()
    })
    .await
}

async fn click_button_exact_text(tab: &CdpTab, text: &str, within_overlay: bool) -> bool {
    let txt_json = serde_json::to_string(text).unwrap_or_else(|_| "\"\"".into());
    let root_expr = if within_overlay {
        "document.querySelector('.cdk-overlay-container') || document"
    } else {
        "document"
    };
    tab.evaluate_bool(&format!(
        r#"(() => {{
            const root = {root_expr};
            const want = {txt_json};
            for (const el of root.querySelectorAll('button, [role="button"], [role="option"], span')) {{
                if (el.offsetParent === null) continue;
                if ((el.innerText || '').trim() === want) {{
                    const target = el.closest('button, [role="button"], [role="option"]') || el;
                    target.click();
                    return true;
                }}
            }}
            return false;
        }})()"#
    ))
    .await
}

async fn ensure_direct_mode(tab: &CdpTab) {
    let _ = tab
        .evaluate(
            r#"(() => {
                const closeBtn = document.querySelector('button[aria-label="Close"]');
                if (closeBtn && closeBtn.offsetParent !== null) closeBtn.click();
                return true;
            })()"#,
        )
        .await;
    tokio::time::sleep(Duration::from_millis(600)).await;

    let _ = tab
        .evaluate(
            r#"(() => {
                const fa = document.querySelector('button[aria-label="Flow Agent"]');
                if (fa && !(fa.innerText || '').includes('spark_off')) fa.click();
                return true;
            })()"#,
        )
        .await;
    tokio::time::sleep(Duration::from_millis(800)).await;
}

async fn configure_image_mode_9_16(tab: &CdpTab) {
    ensure_direct_mode(tab).await;
    let _ = tab
        .evaluate("document.querySelector('button[aria-label=\"Settings trigger\"]')?.click()")
        .await;
    tokio::time::sleep(Duration::from_millis(800)).await;
    click_button_exact_text(tab, "Image", false).await;
    tokio::time::sleep(Duration::from_millis(500)).await;

    let need_ratio = tab
        .evaluate_bool(
            r#"(() => {
                const ov = document.querySelector('.cdk-overlay-container');
                if (!ov) return false;
                for (const b of ov.querySelectorAll('button')) {
                    const t = b.innerText || '';
                    if (t.includes('16:9') || t.includes('1:1')) { b.click(); return true; }
                }
                return false;
            })()"#,
        )
        .await;
    if need_ratio {
        tokio::time::sleep(Duration::from_millis(500)).await;
        click_button_exact_text(tab, "9:16", false).await;
        tokio::time::sleep(Duration::from_millis(400)).await;
    }

    click_button_exact_text(tab, "x1", true).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    let _ = tab.press_key("Escape", "Escape", Some(27)).await;
    tokio::time::sleep(Duration::from_millis(500)).await;
}

async fn configure_video_frames_mode(tab: &CdpTab, model_name: &str) {
    ensure_direct_mode(tab).await;
    let _ = tab
        .evaluate("document.querySelector('button[aria-label=\"Settings trigger\"]')?.click()")
        .await;
    tokio::time::sleep(Duration::from_millis(800)).await;
    click_button_exact_text(tab, "Video", false).await;
    tokio::time::sleep(Duration::from_millis(400)).await;
    click_button_exact_text(tab, "Frames", false).await;
    tokio::time::sleep(Duration::from_millis(400)).await;
    click_button_exact_text(tab, "9:16", false).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    click_button_exact_text(tab, "720p", false).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    click_button_exact_text(tab, "x1", false).await;
    tokio::time::sleep(Duration::from_millis(300)).await;

    if !model_name.trim().is_empty() {
        let model_json = serde_json::to_string(model_name).unwrap_or_else(|_| "\"\"".into());
        let clicked_menu = tab
            .evaluate_bool(&format!(
                r#"(() => {{
                    const btn = document.querySelector('button[aria-label="Select model family"]');
                    if (btn && !(btn.innerText || '').includes({model_json})) {{ btn.click(); return true; }}
                    return false;
                }})()"#
            ))
            .await;
        if clicked_menu {
            tokio::time::sleep(Duration::from_millis(500)).await;
            click_button_exact_text(tab, model_name, false).await;
            tokio::time::sleep(Duration::from_millis(500)).await;
        }
    }

    let _ = tab.press_key("Escape", "Escape", Some(27)).await;
    tokio::time::sleep(Duration::from_millis(500)).await;
}

async fn attach_project_anchor(tab: &CdpTab, slot_label: &str) -> P9xResult<()> {
    let label_json = serde_json::to_string(slot_label).unwrap_or_else(|_| "\"\"".into());
    let _ = tab
        .evaluate(&format!(
            r#"(() => {{
                for (const b of document.querySelectorAll('button')) {{
                    if ((b.innerText || '').includes({label_json})) {{ b.click(); return true; }}
                }}
                return false;
            }})()"#
        ))
        .await;
    tokio::time::sleep(Duration::from_millis(1200)).await;

    click_button_exact_text(tab, "Images", true).await;
    tokio::time::sleep(Duration::from_millis(800)).await;

    let picked = tab
        .evaluate_bool(
            r#"(() => {
                for (const sel of ['.cdk-overlay-container img', '.cdk-overlay-container [role="option"]', '.cdk-overlay-container [role="listitem"]']) {
                    const el = document.querySelector(sel);
                    if (el && el.offsetParent !== null) { el.click(); return true; }
                }
                return false;
            })()"#,
        )
        .await;
    if !picked {
        let shot = PathBuf::from(format!(
            "/tmp/flow_picker_empty_{}.png",
            slot_label.to_ascii_lowercase()
        ));
        let _ = tab.save_screenshot(&shot, false).await;
        return Err(P9xError::ServiceUnavailable(format!(
            "No anchor image found in project picker for {slot_label}"
        )));
    }

    tokio::time::sleep(Duration::from_millis(800)).await;
    let _ = tab
        .evaluate(
            r#"(() => {
                const ov = document.querySelector('.cdk-overlay-container');
                if (!ov) return false;
                for (const b of ov.querySelectorAll('button')) {
                    if ((b.innerText || '').includes('Add to prompt') && b.offsetParent !== null) { b.click(); return true; }
                }
                return false;
            })()"#,
        )
        .await;
    tokio::time::sleep(Duration::from_secs(1)).await;

    let has_backdrop = tab
        .evaluate_bool("Boolean(document.querySelector('.cdk-overlay-backdrop-showing'))")
        .await;
    if has_backdrop {
        let _ = tab.press_key("Escape", "Escape", Some(27)).await;
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    Ok(())
}

async fn submit_flow_prompt(tab: &CdpTab, prompt: &str) -> P9xResult<()> {
    let focused = tab
        .evaluate_bool(
            r#"(() => {
                const box = document.querySelector('div[role="textbox"][aria-label="What do you want to create?"]');
                if (!box) return false;
                box.click();
                box.focus();
                document.execCommand('selectAll', false, null);
                document.execCommand('delete', false, null);
                return true;
            })()"#,
        )
        .await;
    if !focused {
        return Err(P9xError::ServiceUnavailable(
            "Flow prompt textbox not found in DOM".into(),
        ));
    }
    tab.insert_text(prompt).await?;
    tokio::time::sleep(Duration::from_millis(400)).await;
    let _ = tab
        .evaluate("document.querySelector('button[aria-label=\"Start generation\"]')?.click()")
        .await;
    Ok(())
}

async fn list_grid_media_boxes(tab: &CdpTab) -> Vec<(f64, f64)> {
    let val = tab
        .evaluate(
            r#"(() => {
                const els = Array.from(document.querySelectorAll('img, video'));
                const seen = [];
                const boxes = [];
                for (const el of els) {
                    const r = el.getBoundingClientRect();
                    if (r.width < 100 || r.height < 150 || r.top < 60 || r.left < 180) continue;
                    if (el.tagName === 'IMG' && (!el.complete || el.naturalWidth === 0)) continue;
                    if (el.tagName === 'VIDEO' && el.readyState === 0) continue;
                    const style = window.getComputedStyle(el);
                    if (style && style.filter && style.filter.includes('blur')) continue;
                    const cx = r.left + r.width / 2;
                    const cy = r.top + r.height / 2;
                    if (seen.some(s => Math.abs(s.x - cx) < 30 && Math.abs(s.y - cy) < 30)) continue;
                    seen.push({x: cx, y: cy});
                    boxes.push({x: cx, y: cy, top: Math.round(r.top / 40) * 40, left: r.left});
                }
                boxes.sort((a, b) => (a.top - b.top) || (a.left - b.left));
                return boxes;
            })()"#,
        )
        .await
        .unwrap_or(Value::Null);

    val.as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(|b| Some((b.get("x")?.as_f64()?, b.get("y")?.as_f64()?)))
                .collect()
        })
        .unwrap_or_default()
}

async fn capture_video_at_index(
    tab: &CdpTab,
    http: &StealthHttpClient,
    cookie_header: &str,
    index: usize,
    dest_raw_path: &Path,
) -> P9xResult<bool> {
    let _ = tab.enable_network().await;
    let mut events_rx = tab.subscribe_events();

    let _ = tab
        .evaluate(
            r#"(() => {
                for (const b of document.querySelectorAll('button')) {
                    if ((b.innerText || '').includes('Videos') && b.offsetParent !== null) { b.click(); return true; }
                }
                return false;
            })()"#,
        )
        .await;
    tokio::time::sleep(Duration::from_millis(1500)).await;

    let boxes = list_grid_media_boxes(tab).await;
    if index >= boxes.len() {
        return Err(P9xError::NotFound(format!(
            "Requested video tile index {index}, only {} found",
            boxes.len()
        )));
    }
    let (cx, cy) = boxes[index];
    let _ = tab
        .dispatch_mouse_event(json!({
            "type": "mousePressed",
            "x": cx,
            "y": cy,
            "button": "left",
            "clickCount": 1
        }))
        .await;
    let _ = tab
        .dispatch_mouse_event(json!({
            "type": "mouseReleased",
            "x": cx,
            "y": cy,
            "button": "left",
            "clickCount": 1
        }))
        .await;
    tokio::time::sleep(Duration::from_millis(3500)).await;

    let mut captured_urls: Vec<String> = Vec::new();
    while let Ok(ev) = events_rx.try_recv() {
        if ev.method == "Network.responseReceived" {
            let url = ev
                .params
                .pointer("/response/url")
                .and_then(Value::as_str)
                .unwrap_or_default();
            let ct = ev
                .params
                .pointer("/response/mimeType")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_ascii_lowercase();
            let u_low = url.to_ascii_lowercase();
            if (ct.contains("video/")
                || u_low.contains(".mp4")
                || u_low.contains("flow-content.google/video"))
                && !url.contains("landing_")
                && !url.contains("banners/")
                && !captured_urls.iter().any(|x| x == url)
            {
                captured_urls.push(url.to_string());
            }
        }
    }

    let dom_srcs = tab
        .evaluate(
            "Array.from(document.querySelectorAll('video, video source')).map(v => v.src || v.currentSrc || '').filter(Boolean)",
        )
        .await
        .unwrap_or(Value::Null);
    if let Some(arr) = dom_srcs.as_array() {
        for s in arr.iter().filter_map(Value::as_str) {
            if !s.contains("landing_")
                && !s.contains("banners/")
                && !captured_urls.iter().any(|x| x == s)
            {
                captured_urls.push(s.to_string());
            }
        }
    }

    if let Some(video_url) = captured_urls.last() {
        let bytes = http
            .download_bytes(video_url, None, Some(cookie_header))
            .await?;
        std::fs::write(dest_raw_path, bytes)?;
        let _ = tab.press_key("Escape", "Escape", Some(27)).await;
        tokio::time::sleep(Duration::from_millis(800)).await;
        return Ok(true);
    }

    let _ = tab
        .save_screenshot(Path::new("/tmp/flow_detail_debug.png"), false)
        .await;
    let _ = tab.press_key("Escape", "Escape", Some(27)).await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    Ok(false)
}

/// Probe Google Flow session, title, blocker status, and save a screenshot.
pub async fn probe_flow(
    cookies_path: &Path,
    url: &str,
    screenshot_path: &Path,
) -> P9xResult<FlowProbeResult> {
    let cookies = load_flow_cookies(cookies_path)?;
    let cookies_loaded = cookies.len();
    let browser = launch_flow_browser(cookies).await?;
    let tab = browser.tab();

    tab.navigate(url).await?;
    tokio::time::sleep(Duration::from_secs(5)).await;

    let final_url = tab.current_url().await;
    let title = tab.title().await;
    let blocker = detect_blocker(tab).await;
    let saved = tab.save_screenshot(screenshot_path, false).await?;
    let _ = browser.close().await;

    Ok(FlowProbeResult {
        cookies_loaded,
        final_url,
        title,
        blocker,
        screenshot_path: saved.display().to_string(),
    })
}

/// Generate a 0-credit policy-safe 9:16 studio anchor image in the Flow project.
pub async fn create_safe_anchor(args: &GoogleFlowCliArgs) -> P9xResult<PathBuf> {
    let plan: FlowPlan = serde_json::from_str(&std::fs::read_to_string(&args.plan)?)?;
    let prompt = plan
        .visual_identity_bible
        .as_ref()
        .map(|b| b.anchor_generation_fallback_prompt.clone())
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| {
            P9xError::BadRequest(
                "vtuber_flow_plan.json missing visual_identity_bible.anchor_generation_fallback_prompt".into(),
            )
        })?;

    let cookies = load_flow_cookies(&args.cookies)?;
    let browser = launch_flow_browser(cookies).await?;
    let tab = browser.tab();

    tab.navigate(&args.project_url).await?;
    tokio::time::sleep(Duration::from_secs(4)).await;

    if let Some(blocker) = detect_blocker(tab).await {
        let _ = tab
            .save_screenshot(Path::new("/tmp/flow_blocker.png"), false)
            .await;
        let _ = browser.close().await;
        return Err(P9xError::ServiceUnavailable(format!("Google Flow blocker: {blocker}")));
    }

    configure_image_mode_9_16(tab).await;
    submit_flow_prompt(tab, &prompt).await?;

    let deadline = Instant::now() + Duration::from_secs(90);
    while Instant::now() < deadline {
        tokio::time::sleep(Duration::from_secs(4)).await;
        let ready = tab
            .evaluate_bool(
                "Array.from(document.querySelectorAll('img')).some(i => i.naturalWidth >= 400 && i.naturalHeight >= 600)",
            )
            .await;
        if ready {
            break;
        }
    }

    let preview = PathBuf::from("/tmp/flow_safe_anchor.png");
    tab.save_screenshot(&preview, false).await?;
    let _ = browser.close().await;
    Ok(preview)
}

/// Download and normalize the newest video in the Flow project.
pub async fn download_latest(args: &GoogleFlowCliArgs, filename: &str) -> P9xResult<PathBuf> {
    let paths = download_batch(args, &[filename.to_string()]).await?;
    paths
        .into_iter()
        .next()
        .ok_or_else(|| P9xError::ServiceUnavailable(format!("Failed to capture latest video {filename}")))
}

/// Download and normalize the newest N videos in order (index 0 = newest).
pub async fn download_batch(
    args: &GoogleFlowCliArgs,
    filenames: &[String],
) -> P9xResult<Vec<PathBuf>> {
    let cookies = load_flow_cookies(&args.cookies)?;
    let cookie_hdr = cookies_to_header(&cookies);
    let http = StealthHttpClient::new(StealthHttpConfig {
        timeout: Duration::from_secs(120),
        user_agent: Some(FLOW_USER_AGENT.into()),
        ..Default::default()
    })?;
    std::fs::create_dir_all(&args.out_dir)?;

    let browser = launch_flow_browser(cookies).await?;
    let tab = browser.tab();
    tab.navigate(&args.project_url).await?;
    tokio::time::sleep(Duration::from_millis(4500)).await;

    let mut saved = Vec::new();
    for (idx, fname) in filenames.iter().enumerate() {
        let stem = Path::new(fname)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("clip");
        let raw_path = PathBuf::from(format!("/tmp/flow_raw_{stem}.mp4"));
        let out_path = args.out_dir.join(fname);
        if capture_video_at_index(tab, &http, &cookie_hdr, idx, &raw_path).await? {
            normalize_clip(&raw_path, &out_path).await?;
            saved.push(out_path);
        } else {
            warn!(index = idx, filename = fname, "Failed to capture Flow video");
        }
    }

    let _ = browser.close().await;
    Ok(saved)
}

/// Generate all planned VTuber clips in Google Flow, polling for completion and normalizing each MP4.
pub async fn generate_clips(args: &GoogleFlowCliArgs) -> P9xResult<FlowGenerationSummary> {
    let plan: FlowPlan = serde_json::from_str(&std::fs::read_to_string(&args.plan)?)?;
    let out_dir = if !args.out_dir.as_os_str().is_empty() {
        args.out_dir.clone()
    } else if let Some(d) = plan.output_dir.as_deref() {
        PathBuf::from(d)
    } else {
        PathBuf::from(DEFAULT_OUT_DIR)
    };
    std::fs::create_dir_all(&out_dir)?;

    let mut clips = plan.clips;
    clips.sort_by_key(|c| c.priority);
    if !args.only.trim().is_empty() {
        let allowed: Vec<String> = args
            .only
            .split(',')
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();
        clips.retain(|c| allowed.iter().any(|a| a == &c.id));
    }
    if args.max_clips > 0 {
        clips.truncate(args.max_clips);
    }

    let cookies = load_flow_cookies(&args.cookies)?;
    let cookie_hdr = cookies_to_header(&cookies);
    let http = StealthHttpClient::new(StealthHttpConfig {
        timeout: Duration::from_secs(120),
        user_agent: Some(FLOW_USER_AGENT.into()),
        ..Default::default()
    })?;

    let mut summary = FlowGenerationSummary {
        generated: Vec::new(),
        skipped: Vec::new(),
        failed: Vec::new(),
        blocker: None,
    };

    let browser = launch_flow_browser(cookies).await?;
    let tab = browser.tab();
    let target_url = if args.project_url.trim().is_empty() {
        FLOW_HOME_URL
    } else {
        args.project_url.as_str()
    };
    tab.navigate(target_url).await?;
    tokio::time::sleep(Duration::from_secs(5)).await;

    if let Some(blocker) = detect_blocker(tab).await {
        let _ = tab
            .save_screenshot(Path::new("/tmp/flow_blocker.png"), false)
            .await;
        let _ = browser.close().await;
        summary.blocker = Some(blocker);
        return Ok(summary);
    }

    configure_video_frames_mode(tab, &args.model).await;

    for clip in clips {
        let out_path = out_dir.join(&clip.filename);
        if !args.force
            && let Ok(meta) = std::fs::metadata(&out_path)
            && meta.len() > 10_000
        {
            info!(clip_id = %clip.id, "Skipping existing clip");
            summary.skipped.push(clip.id);
            continue;
        }

        let _ = tab
            .evaluate(
                r#"(() => {
                    for (const b of document.querySelectorAll('button')) {
                        if ((b.innerText || '').includes('All media') && b.offsetParent !== null) { b.click(); return true; }
                    }
                    return false;
                })()"#,
            )
            .await;
        tokio::time::sleep(Duration::from_secs(1)).await;

        let tiles_before = list_grid_media_boxes(tab).await.len();
        let failed_before = tab
            .evaluate("Array.from(document.querySelectorAll('*')).filter(el => el.children.length === 0 && (el.textContent || '').trim() === 'Failed').length")
            .await
            .ok()
            .and_then(|v| v.as_u64())
            .unwrap_or(0);

        if clip.use_anchor {
            if let Err(e) = attach_project_anchor(tab, "Start").await {
                warn!(clip_id = %clip.id, "Start anchor attach failed: {e}");
                summary.failed.push(clip.id);
                continue;
            }
            if args.lock_end_frame
                && let Err(e) = attach_project_anchor(tab, "End").await
            {
                warn!(clip_id = %clip.id, "End anchor attach failed: {e}");
                summary.failed.push(clip.id);
                continue;
            }
        }

        let prompt_text = clip.prompt.replace("yellow strap top", "yellow scoop-neck top");
        if let Err(e) = submit_flow_prompt(tab, &prompt_text).await {
            warn!(clip_id = %clip.id, "Prompt submit failed: {e}");
            summary.failed.push(clip.id);
            continue;
        }
        tokio::time::sleep(Duration::from_secs(2)).await;

        let start = Instant::now();
        let deadline = start + Duration::from_secs(args.timeout.max(30));
        let mut clip_ready = false;
        let mut clip_failed = false;

        while Instant::now() < deadline {
            if let Some(blocker) = detect_blocker(tab).await {
                let _ = tab
                    .save_screenshot(Path::new("/tmp/flow_blocker.png"), false)
                    .await;
                let _ = browser.close().await;
                summary.blocker = Some(blocker);
                return Ok(summary);
            }

            let failed_now = tab
                .evaluate("Array.from(document.querySelectorAll('*')).filter(el => el.children.length === 0 && (el.textContent || '').trim() === 'Failed').length")
                .await
                .ok()
                .and_then(|v| v.as_u64())
                .unwrap_or(0);
            if failed_now > failed_before {
                let _ = tab
                    .save_screenshot(
                        &PathBuf::from(format!("/tmp/flow_failed_{}.png", clip.id)),
                        false,
                    )
                    .await;
                clip_failed = true;
                break;
            }

            if start.elapsed() >= Duration::from_secs(25)
                && list_grid_media_boxes(tab).await.len() > tiles_before
            {
                clip_ready = true;
                break;
            }
            tokio::time::sleep(Duration::from_secs(4)).await;
        }

        if clip_failed || !clip_ready {
            if !clip_failed {
                let _ = tab
                    .save_screenshot(
                        &PathBuf::from(format!("/tmp/flow_timeout_{}.png", clip.id)),
                        false,
                    )
                    .await;
            }
            summary.failed.push(clip.id);
            continue;
        }

        tokio::time::sleep(Duration::from_secs(2)).await;
        let raw_path = PathBuf::from(format!("/tmp/flow_raw_{}.mp4", clip.id));
        match capture_video_at_index(tab, &http, &cookie_hdr, 0, &raw_path).await {
            Ok(true) => {
                if let Err(e) = normalize_clip(&raw_path, &out_path).await {
                    warn!(clip_id = %clip.id, "FFmpeg normalization failed: {e}");
                    summary.failed.push(clip.id);
                } else {
                    summary.generated.push(clip.id);
                }
            }
            _ => {
                summary.failed.push(clip.id);
            }
        }
    }

    let _ = browser.close().await;
    Ok(summary)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_flow_cookie_conversion_insecure_none_downgrades_to_lax() {
        let raw = r#"[
            {"name":"SID","value":"v1","domain":".google.com","secure":false,"sameSite":"no_restriction","expirationDate":1900000000},
            {"name":"HSID","value":"v2","domain":".google.com","secure":true,"sameSite":"no_restriction","session":true}
        ]"#;
        let cookies = parse_flow_cookies_str(raw).unwrap();
        assert_eq!(cookies.len(), 2);
        assert_eq!(cookies[0].same_site.as_deref(), Some("Lax"));
        assert_eq!(cookies[0].expires, Some(1_900_000_000.0));
        assert_eq!(cookies[1].same_site.as_deref(), Some("None"));
        assert_eq!(cookies[1].expires, None);
    }

    #[test]
    fn test_flow_blocker_detection() {
        assert!(detect_blocker_from_page("https://accounts.google.com/v3/signin", "").is_some());
        assert!(detect_blocker_from_page("https://flow.google.com/p/1", "You are out of credits").is_some());
        assert!(detect_blocker_from_page("https://flow.google.com/p/1", "Create a video").is_none());
    }

    #[test]
    fn test_flow_cli_args() {
        let args = GoogleFlowCliArgs::try_parse_from([
            "google-flow",
            "--generate",
            "--only",
            "idle,wave",
            "--max-clips",
            "2",
            "--lock-end-frame",
            "--force",
        ])
        .unwrap();
        assert!(args.generate);
        assert_eq!(args.only, "idle,wave");
        assert_eq!(args.max_clips, 2);
        assert!(args.lock_end_frame);
        assert!(args.force);
    }
}
