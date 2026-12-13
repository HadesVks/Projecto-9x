//! Layer 2 — Direct Chrome DevTools Protocol (CDP) client over `tokio-tungstenite`.
//!
//! Launches Playwright Chromium (or system Chrome/Chromium) with anti-detection flags,
//! zero WebDriver binary, and zero `Runtime.enable` leaks.
//! Migrated from `stealth_engine.py` Layer 2 (`find_chrome_binary`, `inject_cookies`,
//! `open_stealth_browser`).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use base64::Engine as _;
use futures_util::{SinkExt, StreamExt};
use p9x_core::{BrowserCookie, P9xError, P9xResult};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::{Child, Command};
use tokio::sync::{Mutex, broadcast, mpsc, oneshot};
use tokio_tungstenite::tungstenite::Message as WsMessage;
use tracing::{debug, warn};
use uuid::Uuid;

/// Default Playwright Chromium binary path on HADES.
pub const DEFAULT_PLAYWRIGHT_CHROME: &str =
    "/home/hades/.cache/ms-playwright/chromium-1255/chrome-linux64/chrome";

/// CDP `Network.CookieParam` compatible structure for `Network.setCookies`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct CdpCookieParam {
    pub name: String,
    pub value: String,
    pub domain: String,
    #[serde(default = "default_cookie_path")]
    pub path: String,
    #[serde(default = "default_true")]
    pub secure: bool,
    #[serde(default)]
    pub http_only: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub same_site: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expires: Option<f64>,
}

fn default_cookie_path() -> String {
    "/".to_string()
}

fn default_true() -> bool {
    true
}

impl CdpCookieParam {
    /// Construct a cookie with standard secure defaults.
    pub fn new(
        name: impl Into<String>,
        value: impl Into<String>,
        domain: impl Into<String>,
    ) -> Self {
        Self {
            name: name.into(),
            value: value.into(),
            domain: domain.into(),
            path: "/".to_string(),
            secure: true,
            http_only: false,
            same_site: None,
            expires: None,
        }
    }

    /// Convert a [`BrowserCookie`] from `p9x-core` into a [`CdpCookieParam`].
    pub fn from_browser_cookie(ck: &BrowserCookie, default_domain: &str) -> Option<Self> {
        let name = ck.name.trim();
        if name.is_empty() {
            return None;
        }
        let domain = if ck.domain.trim().is_empty() {
            default_domain.to_string()
        } else {
            ck.domain.trim().to_string()
        };
        let same_site = ck
            .same_site
            .as_deref()
            .and_then(normalize_same_site)
            .map(str::to_string);
        let mut secure = ck.secure;
        if same_site.as_deref() == Some("None") {
            secure = true;
        }
        Some(Self {
            name: name.to_string(),
            value: ck.value.clone(),
            domain,
            path: if ck.path.trim().is_empty() {
                "/".to_string()
            } else {
                ck.path.clone()
            },
            secure,
            http_only: ck.http_only,
            same_site,
            expires: ck
                .expiration_date
                .or_else(|| ck.extra.get("expires").and_then(Value::as_f64))
                .filter(|e| *e > 0.0),
        })
    }
}

/// Normalize raw `sameSite` values (`no_restriction`, `unspecified`, etc.) to CDP enum strings.
pub fn normalize_same_site(raw: &str) -> Option<&'static str> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "strict" => Some("Strict"),
        "lax" | "unspecified" => Some("Lax"),
        "none" | "no_restriction" => Some("None"),
        _ => None,
    }
}

/// Outbound JSON-RPC CDP request frame.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct CdpRequest {
    pub id: u64,
    pub method: String,
    #[serde(default)]
    pub params: Value,
}

/// CDP JSON-RPC error object.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct CdpError {
    pub code: i64,
    pub message: String,
    #[serde(default)]
    pub data: Option<Value>,
}

/// Inbound CDP event frame (messages without an `id`).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct CdpEvent {
    pub method: String,
    #[serde(default)]
    pub params: Value,
}

/// Parsed inbound WebSocket CDP message.
#[derive(Debug, Clone, PartialEq)]
pub enum CdpIncoming {
    Response {
        id: u64,
        result: Option<Value>,
        error: Option<CdpError>,
    },
    Event(CdpEvent),
}

/// Serialize a CDP request frame to JSON text.
pub fn build_cdp_request_frame(id: u64, method: &str, params: Value) -> P9xResult<String> {
    let req = CdpRequest {
        id,
        method: method.to_string(),
        params,
    };
    serde_json::to_string(&req)
        .map_err(|e| P9xError::Internal(format!("Failed to serialize CDP request: {e}")))
}

/// Parse an inbound JSON text message from Chrome DevTools Protocol.
pub fn parse_cdp_incoming_frame(raw: &str) -> P9xResult<CdpIncoming> {
    let v: Value = serde_json::from_str(raw)
        .map_err(|e| P9xError::ServiceUnavailable(format!("Malformed CDP JSON frame: {e}")))?;
    if let Some(id) = v.get("id").and_then(Value::as_u64) {
        let result = v.get("result").cloned();
        let error = v
            .get("error")
            .cloned()
            .and_then(|e| serde_json::from_value::<CdpError>(e).ok());
        return Ok(CdpIncoming::Response { id, result, error });
    }
    if let Some(method) = v.get("method").and_then(Value::as_str) {
        let params = v.get("params").cloned().unwrap_or(Value::Null);
        return Ok(CdpIncoming::Event(CdpEvent {
            method: method.to_string(),
            params,
        }));
    }
    Err(P9xError::ServiceUnavailable(format!(
        "Unrecognized CDP frame: {}",
        &raw[..raw.len().min(200)]
    )))
}

/// Extract `ws://...` DevTools WebSocket URL from Chrome's stderr line.
pub fn parse_devtools_ws_url(line: &str) -> Option<String> {
    let marker = "DevTools listening on ";
    let idx = line.find(marker)?;
    let rest = line[idx + marker.len()..].trim();
    if rest.starts_with("ws://") || rest.starts_with("wss://") {
        Some(rest.split_whitespace().next()?.to_string())
    } else {
        None
    }
}

/// Find the best Chrome/Chromium binary installed on HADES.
pub fn find_chrome_binary() -> Option<PathBuf> {
    if let Ok(env_bin) = std::env::var("P9X_CHROME_BIN") {
        let trimmed = env_bin.trim();
        if !trimmed.is_empty() {
            let p = PathBuf::from(trimmed);
            if p.is_file() {
                return Some(p);
            }
        }
    }

    for name in [
        "google-chrome-stable",
        "google-chrome",
        "chromium",
        "chromium-browser",
    ] {
        if let Some(found) = which_in_path(name) {
            return Some(found);
        }
    }

    let default_pw = PathBuf::from(DEFAULT_PLAYWRIGHT_CHROME);
    if default_pw.is_file() {
        return Some(default_pw);
    }

    for base in [
        "/home/hades/.cache/ms-playwright",
        "/root/.cache/ms-playwright",
    ] {
        if let Some(found) = scan_playwright_chromium_dir(Path::new(base)) {
            return Some(found);
        }
    }

    let opt_chrome = PathBuf::from("/opt/google/chrome/chrome");
    if opt_chrome.is_file() {
        return Some(opt_chrome);
    }

    None
}

fn which_in_path(bin: &str) -> Option<PathBuf> {
    let path_var = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path_var) {
        let candidate = dir.join(bin);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

fn scan_playwright_chromium_dir(base: &Path) -> Option<PathBuf> {
    let entries = std::fs::read_dir(base).ok()?;
    let mut dirs: Vec<PathBuf> = entries
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with("chromium-"))
        })
        .collect();
    dirs.sort();
    for dir in dirs.into_iter().rev() {
        for sub in ["chrome-linux64/chrome", "chrome-linux/chrome"] {
            let candidate = dir.join(sub);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

/// Launch options for [`StealthBrowser`].
#[derive(Debug, Clone)]
pub struct CdpBrowserOptions {
    pub chrome_bin: Option<PathBuf>,
    pub headless: bool,
    pub timezone_id: Option<String>,
    pub locale: Option<String>,
    pub user_agent: Option<String>,
    pub width: u32,
    pub height: u32,
    pub proxy_server: Option<String>,
    pub extra_args: Vec<String>,
    pub cookies: Vec<CdpCookieParam>,
    pub launch_timeout: Duration,
}

impl Default for CdpBrowserOptions {
    fn default() -> Self {
        Self {
            chrome_bin: None,
            headless: true,
            timezone_id: Some("America/Santo_Domingo".to_string()),
            locale: Some("es-DO".to_string()),
            user_agent: None,
            width: 1366,
            height: 900,
            proxy_server: None,
            extra_args: Vec::new(),
            cookies: Vec::new(),
            launch_timeout: Duration::from_secs(18),
        }
    }
}

/// Construct anti-detection Chrome CLI arguments.
pub fn build_chrome_launch_args(opts: &CdpBrowserOptions, profile_dir: &Path) -> Vec<String> {
    let mut args = vec![
        "--remote-debugging-port=0".to_string(),
        "--remote-debugging-address=127.0.0.1".to_string(),
        format!("--user-data-dir={}", profile_dir.display()),
        "--disable-blink-features=AutomationControlled".to_string(),
        "--no-sandbox".to_string(),
        "--disable-dev-shm-usage".to_string(),
        "--disable-gpu".to_string(),
        format!("--window-size={},{}", opts.width, opts.height),
        "--disable-notifications".to_string(),
        "--no-first-run".to_string(),
        "--no-default-browser-check".to_string(),
        "--disable-infobars".to_string(),
        "--disable-background-networking".to_string(),
        "--disable-sync".to_string(),
        "--password-store=basic".to_string(),
        "--use-mock-keychain".to_string(),
    ];

    if opts.headless {
        args.push("--headless=new".to_string());
    }
    if let Some(locale) = opts.locale.as_deref().filter(|s| !s.trim().is_empty()) {
        args.push(format!("--lang={}", locale.trim()));
    }
    if let Some(proxy) = opts
        .proxy_server
        .as_deref()
        .filter(|s| !s.trim().is_empty())
    {
        args.push(format!("--proxy-server={}", proxy.trim()));
    }
    if let Some(ua) = opts.user_agent.as_deref().filter(|s| !s.trim().is_empty()) {
        args.push(format!("--user-agent={}", ua.trim()));
    }
    args.extend(opts.extra_args.iter().cloned());
    args.push("about:blank".to_string());
    args
}

/// Recursively walk a CDP `DOM.getDocument` JSON node tree (including `children`, `shadowRoots`,
/// and `contentDocument`) to find the first `<input type="file">` `nodeId`.
pub fn find_file_input_in_dom_json(node: &Value) -> Option<i64> {
    let node_name = node
        .get("nodeName")
        .and_then(Value::as_str)
        .unwrap_or_default();
    if node_name.eq_ignore_ascii_case("INPUT")
        && let Some(attrs) = node.get("attributes").and_then(Value::as_array)
    {
        let mut i = 0;
        while i + 1 < attrs.len() {
            let k = attrs[i].as_str().unwrap_or_default();
            let v = attrs[i + 1].as_str().unwrap_or_default();
            if k.eq_ignore_ascii_case("type") && v.eq_ignore_ascii_case("file") {
                return node.get("nodeId").and_then(Value::as_i64);
            }
            i += 2;
        }
    }

    if let Some(children) = node.get("children").and_then(Value::as_array) {
        for child in children {
            if let Some(id) = find_file_input_in_dom_json(child) {
                return Some(id);
            }
        }
    }
    if let Some(shadow_roots) = node.get("shadowRoots").and_then(Value::as_array) {
        for sr in shadow_roots {
            if let Some(id) = find_file_input_in_dom_json(sr) {
                return Some(id);
            }
        }
    }
    if let Some(cd) = node.get("contentDocument")
        && let Some(id) = find_file_input_in_dom_json(cd)
    {
        return Some(id);
    }

    None
}

type PendingMap = Arc<Mutex<HashMap<u64, oneshot::Sender<Result<Value, CdpError>>>>>;

/// Active Chrome DevTools Protocol page tab session over WebSocket.
#[derive(Clone)]
pub struct CdpTab {
    next_id: Arc<AtomicU64>,
    tx: mpsc::UnboundedSender<String>,
    pending: PendingMap,
    events_tx: broadcast::Sender<CdpEvent>,
    command_timeout: Duration,
}

impl CdpTab {
    /// Connect to a CDP page WebSocket debugger URL.
    pub async fn connect(ws_url: &str) -> P9xResult<Self> {
        let (ws_stream, _) = tokio_tungstenite::connect_async(ws_url)
            .await
            .map_err(|e| P9xError::ServiceUnavailable(format!("CDP WebSocket connect failed ({ws_url}): {e}")))?;

        let (mut ws_write, mut ws_read) = ws_stream.split();
        let (tx, mut rx) = mpsc::unbounded_channel::<String>();
        let pending: PendingMap = Arc::new(Mutex::new(HashMap::new()));
        let (events_tx, _) = broadcast::channel::<CdpEvent>(256);

        // Writer task
        tokio::spawn(async move {
            while let Some(frame) = rx.recv().await {
                if ws_write.send(WsMessage::Text(frame.into())).await.is_err() {
                    break;
                }
            }
            let _ = ws_write.close().await;
        });

        // Reader / demultiplexer task
        let pending_reader = Arc::clone(&pending);
        let events_reader = events_tx.clone();
        tokio::spawn(async move {
            while let Some(msg) = ws_read.next().await {
                let text = match msg {
                    Ok(WsMessage::Text(t)) => t.to_string(),
                    Ok(WsMessage::Close(_)) => break,
                    Ok(_) => continue,
                    Err(e) => {
                        debug!("CDP WebSocket read ended: {e}");
                        break;
                    }
                };
                match parse_cdp_incoming_frame(&text) {
                    Ok(CdpIncoming::Response { id, result, error }) => {
                        let waiter = pending_reader.lock().await.remove(&id);
                        if let Some(sender) = waiter {
                            if let Some(err) = error {
                                let _ = sender.send(Err(err));
                            } else {
                                let _ = sender.send(Ok(result.unwrap_or(Value::Null)));
                            }
                        }
                    }
                    Ok(CdpIncoming::Event(ev)) => {
                        let _ = events_reader.send(ev);
                    }
                    Err(e) => {
                        debug!("Ignoring unparsed CDP frame: {e}");
                    }
                }
            }
            // Fail any remaining waiters on disconnect
            let mut map = pending_reader.lock().await;
            for (_, sender) in map.drain() {
                let _ = sender.send(Err(CdpError {
                    code: -32000,
                    message: "CDP WebSocket closed".to_string(),
                    data: None,
                }));
            }
        });

        Ok(Self {
            next_id: Arc::new(AtomicU64::new(1)),
            tx,
            pending,
            events_tx,
            command_timeout: Duration::from_secs(30),
        })
    }

    /// Subscribe to asynchronous CDP events (e.g. `Network.responseReceived`).
    pub fn subscribe_events(&self) -> broadcast::Receiver<CdpEvent> {
        self.events_tx.subscribe()
    }

    /// Send a raw CDP method call and await its JSON result.
    pub async fn send(&self, method: &str, params: Value) -> P9xResult<Value> {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let frame = build_cdp_request_frame(id, method, params)?;
        let (resp_tx, resp_rx) = oneshot::channel();
        self.pending.lock().await.insert(id, resp_tx);

        if self.tx.send(frame).is_err() {
            self.pending.lock().await.remove(&id);
            return Err(P9xError::ServiceUnavailable(format!(
                "CDP channel closed while sending {method}"
            )));
        }

        match tokio::time::timeout(self.command_timeout, resp_rx).await {
            Ok(Ok(Ok(val))) => Ok(val),
            Ok(Ok(Err(err))) => Err(P9xError::ServiceUnavailable(format!(
                "CDP {method} error ({}): {}",
                err.code, err.message
            ))),
            Ok(Err(_)) => Err(P9xError::ServiceUnavailable(format!(
                "CDP {method} response channel dropped"
            ))),
            Err(_) => {
                self.pending.lock().await.remove(&id);
                Err(P9xError::ServiceUnavailable(format!(
                    "CDP {method} timed out after {}s",
                    self.command_timeout.as_secs()
                )))
            }
        }
    }

    /// Navigate the page to `url` via `Page.navigate`.
    pub async fn navigate(&self, url: &str) -> P9xResult<()> {
        let res = self.send("Page.navigate", json!({ "url": url })).await?;
        if let Some(err_text) = res.get("errorText").and_then(Value::as_str)
            && !err_text.is_empty()
        {
            return Err(P9xError::ServiceUnavailable(format!(
                "Page.navigate to {url} failed: {err_text}"
            )));
        }
        Ok(())
    }

    /// Evaluate JavaScript in the page context without calling `Runtime.enable`.
    pub async fn evaluate(&self, expression: &str) -> P9xResult<Value> {
        let res = self
            .send(
                "Runtime.evaluate",
                json!({
                    "expression": expression,
                    "returnByValue": true,
                    "awaitPromise": true,
                    "userGesture": true,
                }),
            )
            .await?;

        if let Some(exc) = res.get("exceptionDetails") {
            let msg = exc
                .get("text")
                .and_then(Value::as_str)
                .unwrap_or("JS evaluation exception");
            return Err(P9xError::ServiceUnavailable(format!("CDP Runtime.evaluate: {msg}")));
        }

        Ok(res
            .get("result")
            .and_then(|r| r.get("value"))
            .cloned()
            .unwrap_or(Value::Null))
    }

    /// Evaluate a JS expression returning a boolean (false on error).
    pub async fn evaluate_bool(&self, expression: &str) -> bool {
        self.evaluate(expression)
            .await
            .ok()
            .and_then(|v| v.as_bool())
            .unwrap_or(false)
    }

    /// Evaluate a JS expression returning a string (empty string on error).
    pub async fn evaluate_string(&self, expression: &str) -> String {
        match self.evaluate(expression).await {
            Ok(Value::String(s)) => s,
            Ok(Value::Number(n)) => n.to_string(),
            Ok(Value::Bool(b)) => b.to_string(),
            _ => String::new(),
        }
    }

    /// Return the current `window.location.href`.
    pub async fn current_url(&self) -> String {
        self.evaluate_string("window.location.href").await
    }

    /// Return the current `document.title`.
    pub async fn title(&self) -> String {
        self.evaluate_string("document.title").await
    }

    /// Enable the CDP `Network` domain.
    pub async fn enable_network(&self) -> P9xResult<()> {
        let _ = self.send("Network.enable", json!({})).await?;
        Ok(())
    }

    /// Inject cookies directly via `Network.setCookies`.
    pub async fn inject_cookies(&self, cookies: &[CdpCookieParam]) -> P9xResult<usize> {
        let valid: Vec<&CdpCookieParam> = cookies
            .iter()
            .filter(|c| !c.name.trim().is_empty() && !c.domain.trim().is_empty())
            .collect();
        if valid.is_empty() {
            return Ok(0);
        }
        self.enable_network().await?;
        let count = valid.len();
        self.send("Network.setCookies", json!({ "cookies": valid }))
            .await?;
        Ok(count)
    }

    /// Fetch response body for a `Network.responseReceived` `requestId`.
    /// Returns `(body, base64_encoded)`.
    pub async fn get_response_body(&self, request_id: &str) -> P9xResult<(String, bool)> {
        let res = self
            .send("Network.getResponseBody", json!({ "requestId": request_id }))
            .await?;
        let body = res
            .get("body")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        let is_b64 = res
            .get("base64Encoded")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        Ok((body, is_b64))
    }

    /// Retrieve the full DOM tree via `DOM.getDocument`.
    pub async fn get_document(&self, depth: i32, pierce: bool) -> P9xResult<Value> {
        let res = self
            .send("DOM.getDocument", json!({ "depth": depth, "pierce": pierce }))
            .await?;
        Ok(res.get("root").cloned().unwrap_or(Value::Null))
    }

    /// Locate the first `<input type="file">` `nodeId` across DOM, shadow roots, and iframes.
    pub async fn find_file_input_node_id(&self) -> P9xResult<Option<i64>> {
        let root = self.get_document(-1, true).await?;
        Ok(find_file_input_in_dom_json(&root))
    }

    /// Attach local files to an `<input type="file">` via `DOM.setFileInputFiles`.
    pub async fn set_file_input_files(&self, node_id: i64, files: &[String]) -> P9xResult<()> {
        self.send(
            "DOM.setFileInputFiles",
            json!({
                "nodeId": node_id,
                "files": files,
            }),
        )
        .await?;
        Ok(())
    }

    /// Insert text into the currently focused element via `Input.insertText`.
    pub async fn insert_text(&self, text: &str) -> P9xResult<()> {
        self.send("Input.insertText", json!({ "text": text }))
            .await?;
        Ok(())
    }

    /// Dispatch a single CDP keyboard event via `Input.dispatchKeyEvent`.
    pub async fn dispatch_key_event(
        &self,
        event_type: &str,
        key: &str,
        code: &str,
        vk: Option<i32>,
        text: Option<&str>,
    ) -> P9xResult<()> {
        let mut params = json!({
            "type": event_type,
            "key": key,
            "code": if code.is_empty() { key } else { code },
        });
        if let Some(vk_code) = vk
            && vk_code > 0
        {
            params["windowsVirtualKeyCode"] = json!(vk_code);
            params["nativeVirtualKeyCode"] = json!(vk_code);
        }
        if let Some(t) = text {
            params["text"] = json!(t);
        }
        self.send("Input.dispatchKeyEvent", params).await?;
        Ok(())
    }

    /// Press and release a key with a realistic brief hold.
    pub async fn press_key(&self, key: &str, code: &str, vk: Option<i32>) -> P9xResult<()> {
        self.dispatch_key_event("keyDown", key, code, vk, None)
            .await?;
        tokio::time::sleep(Duration::from_millis(45)).await;
        self.dispatch_key_event("keyUp", key, code, vk, None).await?;
        Ok(())
    }

    /// Dispatch a CDP mouse event (`mouseMoved`, `mousePressed`, `mouseReleased`, `mouseWheel`).
    pub async fn dispatch_mouse_event(&self, params: Value) -> P9xResult<()> {
        self.send("Input.dispatchMouseEvent", params).await?;
        Ok(())
    }

    /// Capture a PNG screenshot via `Page.captureScreenshot` and save it to `path`.
    pub async fn save_screenshot(&self, path: &Path, full_page: bool) -> P9xResult<PathBuf> {
        let res = self
            .send(
                "Page.captureScreenshot",
                json!({
                    "format": "png",
                    "captureBeyondViewport": full_page,
                }),
            )
            .await?;
        let b64 = res
            .get("data")
            .and_then(Value::as_str)
            .ok_or_else(|| P9xError::ServiceUnavailable("Page.captureScreenshot returned no data".into()))?;
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(b64)
            .map_err(|e| P9xError::Internal(format!("Screenshot base64 decode failed: {e}")))?;
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(path, bytes)?;
        Ok(path.to_path_buf())
    }
}

struct BrowserProfile {
    path: PathBuf,
    lease: Option<std::fs::File>,
}

impl BrowserProfile {
    fn open(persistent: Option<PathBuf>) -> P9xResult<Self> {
        use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};

        let path = persistent.clone().unwrap_or_else(|| {
            std::env::temp_dir().join(format!("p9x_cdp_{}", Uuid::new_v4().simple()))
        });
        let mut builder = std::fs::DirBuilder::new();
        builder.mode(0o700);
        match builder.create(&path) {
            Ok(()) => {}
            Err(error) if persistent.is_some() && error.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error.into()),
        }
        if !std::fs::symlink_metadata(&path)?.is_dir() {
            return Err(P9xError::BadRequest("Directorio de perfil CDP inválido.".into()));
        }
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o700))?;
        let lease = if persistent.is_some() {
            let file = std::fs::OpenOptions::new().read(true).write(true).create(true)
                .truncate(false).mode(0o600).open(path.join(".p9x-lock"))?;
            file.try_lock().map_err(|_| P9xError::Conflict("Perfil CDP ocupado.".into()))?;
            Some(file)
        } else {
            None
        };
        Ok(Self { path, lease })
    }
}

impl Drop for BrowserProfile {
    fn drop(&mut self) {
        if self.lease.is_none() {
            let _ = std::fs::remove_dir_all(&self.path);
        }
    }
}

/// Managed isolated stealth Chromium process + main [`CdpTab`].
/// Automatically terminates Chrome and deletes the temporary profile directory on `close()` or `Drop`.
pub struct StealthBrowser {
    child: Option<Child>,
    profile: Option<BrowserProfile>,
    tab: CdpTab,
}

impl StealthBrowser {
    /// Launch a fresh isolated Chromium instance with stealth flags, apply viewport/timezone/locale
    /// overrides, and inject initial cookies.
    pub async fn launch(opts: CdpBrowserOptions) -> P9xResult<Self> {
        Self::launch_with_profile(opts, None).await
    }

    pub async fn launch_persistent(opts: CdpBrowserOptions, profile: PathBuf) -> P9xResult<Self> {
        Self::launch_with_profile(opts, Some(profile)).await
    }

    async fn launch_with_profile(opts: CdpBrowserOptions, persistent: Option<PathBuf>) -> P9xResult<Self> {
        let chrome_bin = match opts.chrome_bin.clone() {
            Some(p) if p.is_file() => p,
            _ => find_chrome_binary().ok_or_else(|| {
                P9xError::Internal(
                    "No se encontró binario Chrome/Chromium para CDP stealth.".to_string(),
                )
            })?,
        };

        let profile = BrowserProfile::open(persistent)?;
        let persistent = profile.lease.is_some();
        let mut args = build_chrome_launch_args(&opts, &profile.path);
        if persistent {
            args.retain(|arg| arg != "--disable-blink-features=AutomationControlled");
            args.push("--no-proxy-server".into());
        }
        debug!(bin = %chrome_bin.display(), "Launching stealth Chromium via direct CDP");

        let mut child = Command::new(&chrome_bin)
            .args(&args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .map_err(|e| {
                P9xError::Internal(format!(
                    "Failed to spawn Chromium ({}): {e}",
                    chrome_bin.display()
                ))
            })?;

        let stderr = child.stderr.take().ok_or_else(|| {
            P9xError::Internal("Chromium stderr pipe unavailable".to_string())
        })?;

        let browser_ws_url = match read_devtools_ws_from_stderr(stderr, opts.launch_timeout).await {
            Ok(url) => url,
            Err(e) => {
                let _ = child.kill().await;
                return Err(e);
            }
        };

        let page_ws_url = match resolve_page_target_ws_url(&browser_ws_url).await {
            Ok(url) => url,
            Err(e) => {
                let _ = child.kill().await;
                return Err(e);
            }
        };

        let tab = match CdpTab::connect(&page_ws_url).await {
            Ok(t) => t,
            Err(e) => {
                let _ = child.kill().await;
                return Err(e);
            }
        };

        // Best-effort stealth emulation overrides (matching stealth_engine.py)
        let _ = tab
            .send(
                "Emulation.setDeviceMetricsOverride",
                json!({
                    "width": opts.width,
                    "height": opts.height,
                    "deviceScaleFactor": 1.0,
                    "mobile": false,
                }),
            )
            .await;

        if let Some(tz) = opts.timezone_id.as_deref().filter(|s| !s.trim().is_empty()) {
            let _ = tab
                .send("Emulation.setTimezoneOverride", json!({ "timezoneId": tz }))
                .await;
        }
        if let Some(loc) = opts.locale.as_deref().filter(|s| !s.trim().is_empty()) {
            let _ = tab
                .send("Emulation.setLocaleOverride", json!({ "locale": loc }))
                .await;
        }
        if let Some(ua) = opts.user_agent.as_deref().filter(|s| !s.trim().is_empty()) {
            let _ = tab
                .send(
                    "Emulation.setUserAgentOverride",
                    json!({ "userAgent": ua }),
                )
                .await;
        }

        let seeded = profile.path.join(".p9x-session-seeded");
        let browser = Self { child: Some(child), profile: Some(profile), tab };
        if !opts.cookies.is_empty() && (!persistent || !seeded.exists()) {
            if let Err(error) = browser.tab.inject_cookies(&opts.cookies).await {
                if persistent {
                    let _ = browser.close().await;
                    return Err(error);
                }
                warn!("Initial cookie injection warning");
            } else if persistent {
                std::fs::write(seeded, [])?;
            }
        }
        Ok(browser)
    }

    /// Borrow the active main page tab.
    pub fn tab(&self) -> &CdpTab {
        &self.tab
    }

    /// Gracefully shut down Chrome and clean up the temporary profile directory.
    pub async fn close(mut self) -> P9xResult<()> {
        let _ = tokio::time::timeout(
            Duration::from_secs(3),
            self.tab.send("Browser.close", json!({})),
        )
        .await;
        if let Some(mut child) = self.child.take()
            && tokio::time::timeout(Duration::from_secs(5), child.wait())
                .await
                .is_err()
        {
            let _ = child.kill().await;
            let _ = child.wait().await;
        }
        Ok(())
    }
}

impl Drop for StealthBrowser {
    fn drop(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.start_kill();
            if let Ok(runtime) = tokio::runtime::Handle::try_current() {
                let profile = self.profile.take();
                runtime.spawn(async move {
                    let _ = child.wait().await;
                    drop(profile);
                });
            }
        }
    }
}

async fn read_devtools_ws_from_stderr(
    stderr: tokio::process::ChildStderr,
    timeout: Duration,
) -> P9xResult<String> {
    let mut reader = BufReader::new(stderr).lines();
    let fut = async move {
        let mut last_lines = Vec::new();
        while let Ok(Some(line)) = reader.next_line().await {
            if let Some(ws_url) = parse_devtools_ws_url(&line) {
                return Ok(ws_url);
            }
            if last_lines.len() >= 10 {
                last_lines.remove(0);
            }
            last_lines.push(line);
        }
        Err(P9xError::ServiceUnavailable(format!(
            "Chromium exited before DevTools listening URL appeared: {}",
            last_lines.join(" | ")
        )))
    };

    tokio::time::timeout(timeout, fut)
        .await
        .map_err(|_| {
            P9xError::ServiceUnavailable(format!(
                "Timed out waiting {}s for Chromium DevTools URL",
                timeout.as_secs()
            ))
        })?
}

async fn resolve_page_target_ws_url(browser_ws_url: &str) -> P9xResult<String> {
    let parsed = url::Url::parse(browser_ws_url)
        .map_err(|e| P9xError::ServiceUnavailable(format!("Invalid browser WS URL '{browser_ws_url}': {e}")))?;
    let host = parsed.host_str().unwrap_or("127.0.0.1");
    let port = parsed
        .port()
        .ok_or_else(|| P9xError::ServiceUnavailable("Browser WS URL missing port".into()))?;

    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(5))
        .build()
        .map_err(|e| P9xError::Internal(e.to_string()))?;

    let list_url = format!("http://{host}:{port}/json/list");
    for _ in 0..10 {
        if let Ok(resp) = client.get(&list_url).send().await
            && let Ok(targets) = resp.json::<Vec<Value>>().await
        {
            for t in &targets {
                let kind = t.get("type").and_then(Value::as_str).unwrap_or_default();
                if kind == "page"
                    && let Some(ws) = t.get("webSocketDebuggerUrl").and_then(Value::as_str)
                {
                    return Ok(ws.to_string());
                }
            }
        }
        tokio::time::sleep(Duration::from_millis(150)).await;
    }

    // Fallback: open a new blank target via /json/new
    let new_url = format!("http://{host}:{port}/json/new?about:blank");
    if let Ok(resp) = client.put(&new_url).send().await
        && let Ok(target) = resp.json::<Value>().await
        && let Some(ws) = target.get("webSocketDebuggerUrl").and_then(Value::as_str)
    {
        return Ok(ws.to_string());
    }

    Err(P9xError::ServiceUnavailable(format!(
        "No CDP page target found at {list_url}"
    )))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_cdp_request_and_response_framing() {
        let frame = build_cdp_request_frame(42, "Page.navigate", json!({"url": "https://example.com"}))
            .expect("serialize request");
        let v: Value = serde_json::from_str(&frame).expect("valid json");
        assert_eq!(v["id"], 42);
        assert_eq!(v["method"], "Page.navigate");
        assert_eq!(v["params"]["url"], "https://example.com");

        let ok_resp = parse_cdp_incoming_frame(r#"{"id":42,"result":{"frameId":"ABC"}}"#).unwrap();
        assert_eq!(
            ok_resp,
            CdpIncoming::Response {
                id: 42,
                result: Some(json!({"frameId": "ABC"})),
                error: None,
            }
        );

        let err_resp = parse_cdp_incoming_frame(
            r#"{"id":43,"error":{"code":-32601,"message":"Method not found"}}"#,
        )
        .unwrap();
        match err_resp {
            CdpIncoming::Response { id, error, .. } => {
                assert_eq!(id, 43);
                let err = error.expect("error present");
                assert_eq!(err.code, -32601);
                assert_eq!(err.message, "Method not found");
            }
            _ => panic!("expected response"),
        }

        let ev = parse_cdp_incoming_frame(
            r#"{"method":"Network.responseReceived","params":{"requestId":"r1"}}"#,
        )
        .unwrap();
        assert_eq!(
            ev,
            CdpIncoming::Event(CdpEvent {
                method: "Network.responseReceived".to_string(),
                params: json!({"requestId": "r1"}),
            })
        );
    }

    #[test]
    fn test_parse_devtools_ws_url() {
        let line = "DevTools listening on ws://127.0.0.1:41234/devtools/browser/abc-123";
        assert_eq!(
            parse_devtools_ws_url(line).as_deref(),
            Some("ws://127.0.0.1:41234/devtools/browser/abc-123")
        );
        assert_eq!(parse_devtools_ws_url("unrelated log line"), None);
    }

    #[test]
    fn test_same_site_normalization_and_browser_cookie_conversion() {
        assert_eq!(normalize_same_site("no_restriction"), Some("None"));
        assert_eq!(normalize_same_site("STRICT"), Some("Strict"));
        assert_eq!(normalize_same_site("unspecified"), Some("Lax"));
        assert_eq!(normalize_same_site("unknown"), None);

        let bc = BrowserCookie {
            name: "sessionid".to_string(),
            value: "tok123".to_string(),
            domain: String::new(),
            path: "/".to_string(),
            secure: false,
            http_only: true,
            same_site: Some("no_restriction".to_string()),
            expiration_date: Some(1_900_000_000.0),
            extra: HashMap::new(),
        };
        let cdp = CdpCookieParam::from_browser_cookie(&bc, ".tiktok.com").expect("valid cookie");
        assert_eq!(cdp.domain, ".tiktok.com");
        assert_eq!(cdp.same_site.as_deref(), Some("None"));
        // SameSite=None must force Secure=true
        assert!(cdp.secure);
        assert!(cdp.http_only);
    }

    #[test]
    fn test_find_file_input_in_dom_json_pierces_shadow_roots() {
        let dom = json!({
            "nodeId": 1,
            "nodeName": "#document",
            "children": [{
                "nodeId": 2,
                "nodeName": "DIV",
                "shadowRoots": [{
                    "nodeId": 3,
                    "nodeName": "#document-fragment",
                    "children": [
                        { "nodeId": 4, "nodeName": "INPUT", "attributes": ["type", "text"] },
                        { "nodeId": 5, "nodeName": "INPUT", "attributes": ["class", "up", "type", "file"] }
                    ]
                }]
            }]
        });
        assert_eq!(find_file_input_in_dom_json(&dom), Some(5));
    }

    #[test]
    fn test_build_chrome_launch_args_anti_detection() {
        let opts = CdpBrowserOptions::default();
        let args = build_chrome_launch_args(&opts, Path::new("/tmp/test_prof"));
        assert!(args.iter().any(|a| a == "--disable-blink-features=AutomationControlled"));
        assert!(args.iter().any(|a| a == "--headless=new"));
        assert!(args.iter().any(|a| a == "--remote-debugging-port=0"));
        assert!(args.iter().any(|a| a == "--window-size=1366,900"));
        assert!(args.iter().any(|a| a == "--lang=es-DO"));
    }
}

#[cfg(test)]
mod persistent_profile_tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    #[tokio::test]
    async fn chromium_persists_site_state_and_locks_profiles_exclusively() {
        let root = std::env::temp_dir().join(format!("p9x-profile-test-{}", Uuid::new_v4()));
        std::fs::create_dir(&root).unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let server = tokio::spawn(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                tokio::spawn(async move {
                    let mut buf = [0; 1024];
                    let _ = stream.read(&mut buf).await;
                    let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: 26\r\nConnection: close\r\n\r\n<title>CDP fixture</title>").await;
                });
            }
        });
        let a = root.join("a");
        let b = root.join("b");
        let open = |profile| StealthBrowser::launch_persistent(CdpBrowserOptions::default(), profile);
        let first = open(a.clone()).await.unwrap();
        assert!(matches!(open(a.clone()).await, Err(P9xError::Conflict(_))));
        first.tab().navigate(&url).await.unwrap();
        first.tab().evaluate("localStorage.setItem('fixture','persisted')").await.unwrap();
        first.close().await.unwrap();
        let second = open(b).await.unwrap();
        second.tab().navigate(&url).await.unwrap();
        assert_eq!(second.tab().evaluate("localStorage.getItem('fixture')").await.unwrap(), Value::Null);
        second.close().await.unwrap();
        let reopened = open(a).await.unwrap();
        reopened.tab().navigate(&url).await.unwrap();
        assert_eq!(reopened.tab().evaluate("localStorage.getItem('fixture')").await.unwrap(), "persisted");
        reopened.close().await.unwrap();
        server.abort();
        let _ = server.await;
        std::fs::remove_dir_all(root).unwrap();
    }
}
