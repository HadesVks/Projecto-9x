//! Native Rust YouTube Studio uploader via direct stealth CDP (`tokio-tungstenite`).
//!
//! Migrated 1:1 from `youtube_zendriver_uploader.py`:
//! - Loads Google/YouTube cookies and verifies auth tokens (`SID`, `SAPISID`, `__Secure-1PSID`, etc.)
//! - Checks active YouTube Studio session (`check_youtube_session`)
//! - Uploads Shorts/Videos with title, description, tags, made-for-kids radio selection,
//!   and visibility (`PUBLIC` / `UNLISTED` / `PRIVATE`) via `DOM.setFileInputFiles`.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use clap::Parser;
use p9x_core::{P9xError, P9xResult};
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::cdp::{CdpBrowserOptions, CdpCookieParam, StealthBrowser, normalize_same_site};

pub const YT_STUDIO_URL: &str = "https://studio.youtube.com/";

pub const YT_AUTH_COOKIES: &[&str] = &[
    "SID",
    "HSID",
    "SSID",
    "APISID",
    "SAPISID",
    "__Secure-1PSID",
    "__Secure-3PSID",
];

/// YouTube video visibility level.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum YouTubePrivacy {
    #[default]
    Public,
    Unlisted,
    Private,
}

impl YouTubePrivacy {
    pub fn parse(raw: &str) -> P9xResult<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "" | "public" => Ok(Self::Public),
            "unlisted" => Ok(Self::Unlisted),
            "private" => Ok(Self::Private),
            other => Err(P9xError::BadRequest(format!(
                "Invalid YouTube privacy '{other}' (expected public, unlisted, or private)"
            ))),
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Public => "public",
            Self::Unlisted => "unlisted",
            Self::Private => "private",
        }
    }

    pub fn studio_radio_name(&self) -> &'static str {
        match self {
            Self::Public => "PUBLIC",
            Self::Unlisted => "UNLISTED",
            Self::Private => "PRIVATE",
        }
    }
}

/// Options for uploading a video to YouTube Studio.
#[derive(Debug, Clone)]
pub struct YouTubeUploadOptions {
    pub cookies_path: PathBuf,
    pub video_path: PathBuf,
    pub title: String,
    pub description: String,
    pub tags: Vec<String>,
    pub privacy: YouTubePrivacy,
    pub made_for_kids: bool,
}

impl YouTubeUploadOptions {
    pub fn validate(&self) -> P9xResult<()> {
        if self.cookies_path.as_os_str().is_empty() {
            return Err(P9xError::BadRequest("cookies_path is required".into()));
        }
        if self.video_path.as_os_str().is_empty() {
            return Err(P9xError::BadRequest("video_path is required".into()));
        }
        Ok(())
    }
}

/// CLI arguments matching `youtube_zendriver_uploader.py`.
#[derive(Debug, Clone, Parser)]
#[command(name = "youtube-uploader", about = "YouTube Studio Uploader (Direct CDP Stealth)")]
pub struct YouTubeUploaderCliArgs {
    #[arg(long)]
    pub check: bool,
    #[arg(long)]
    pub upload: bool,
    #[arg(long)]
    pub cookies: PathBuf,
    #[arg(long, default_value = "")]
    pub video: String,
    #[arg(long, default_value = "")]
    pub title: String,
    #[arg(long, default_value = "")]
    pub description: String,
    #[arg(long, default_value = "public")]
    pub privacy: String,
    #[arg(long, default_value = "")]
    pub tags: String,
    #[arg(long = "made-for-kids")]
    pub made_for_kids: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct YouTubeCheckResult {
    pub ok: bool,
    pub authenticated: bool,
    pub engine: String,
    pub url: String,
    pub error: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct YouTubeUploadResult {
    pub ok: bool,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub code: String,
    #[serde(default)]
    pub engine: String,
    #[serde(default)]
    pub video_id: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub privacy: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub error: String,
}

/// Sanitize YouTube title: collapse whitespace, fallback to `"Short Viral #Shorts"`, max 100 chars.
pub fn sanitize_youtube_title(title: &str) -> String {
    let collapsed = title.split_whitespace().collect::<Vec<_>>().join(" ");
    let base = if collapsed.is_empty() {
        "Short Viral #Shorts".to_string()
    } else {
        collapsed
    };
    base.chars().take(100).collect()
}

/// Sanitize YouTube description (trimmed, max 4800 chars).
pub fn sanitize_youtube_description(description: &str) -> String {
    description.trim().chars().take(4800).collect()
}

/// Extract an 11-character YouTube video ID from `youtu.be/`, `/shorts/`, or `v=` links.
pub fn extract_youtube_video_id(raw_link: &str) -> Option<String> {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| Regex::new(r"(?:youtu\.be/|/shorts/|v=)([A-Za-z0-9_-]{11})").unwrap());
    re.captures(raw_link)
        .and_then(|c| c.get(1))
        .map(|m| m.as_str().to_string())
}

/// Load Google/YouTube cookies JSON from disk. Returns `(cookies, has_auth)`.
pub fn load_youtube_cookies(cookies_path: &Path) -> P9xResult<(Vec<CdpCookieParam>, bool)> {
    if !cookies_path.exists() {
        return Err(P9xError::NotFound(format!(
            "Cookies YouTube no encontradas: {}",
            cookies_path.display()
        )));
    }
    let raw = std::fs::read_to_string(cookies_path)?;
    parse_youtube_cookies_str(&raw)
}

/// Parse Google/YouTube cookies JSON string (`[...]` or `{"cookies": [...]}`).
pub fn parse_youtube_cookies_str(raw: &str) -> P9xResult<(Vec<CdpCookieParam>, bool)> {
    let trimmed = raw.trim_start_matches('\u{feff}').trim();
    let parsed: Value = serde_json::from_str(trimmed)
        .map_err(|e| P9xError::BadRequest(format!("Invalid YouTube cookies JSON: {e}")))?;

    let items = match &parsed {
        Value::Array(arr) => arr.as_slice(),
        Value::Object(obj) => obj
            .get("cookies")
            .and_then(Value::as_array)
            .map(Vec::as_slice)
            .unwrap_or(&[]),
        _ => &[],
    };

    let mut out = Vec::new();
    let mut has_auth = false;

    for it in items {
        let Some(obj) = it.as_object() else { continue };
        let name = obj
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .trim()
            .to_string();
        if name.is_empty() {
            continue;
        }
        let value = match obj.get("value") {
            Some(Value::String(s)) => s.clone(),
            Some(Value::Number(n)) => n.to_string(),
            _ => String::new(),
        };
        let domain = obj
            .get("domain")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(".youtube.com")
            .to_string();

        if YT_AUTH_COOKIES.contains(&name.as_str()) && !value.is_empty() {
            has_auth = true;
        }

        let same_site = obj
            .get("sameSite")
            .and_then(Value::as_str)
            .and_then(normalize_same_site)
            .map(str::to_string);
        let mut secure = obj.get("secure").and_then(Value::as_bool).unwrap_or(true);
        if same_site.as_deref() == Some("None") {
            secure = true;
        }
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
        let expires = obj
            .get("expires")
            .or_else(|| obj.get("expirationDate"))
            .and_then(|v| {
                v.as_f64()
                    .or_else(|| v.as_str().and_then(|s| s.parse::<f64>().ok()))
            })
            .filter(|e| *e > 0.0);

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

    Ok((out, has_auth))
}

/// Verify that Google/YouTube cookies authenticate on `studio.youtube.com`.
pub async fn check_youtube_session(cookies_path: &Path) -> YouTubeCheckResult {
    let (cookies, has_auth) = match load_youtube_cookies(cookies_path) {
        Ok(v) => v,
        Err(e) => {
            return YouTubeCheckResult {
                ok: false,
                authenticated: false,
                engine: "cdp-rust".into(),
                url: String::new(),
                error: e.to_string(),
            };
        }
    };
    if !has_auth {
        return YouTubeCheckResult {
            ok: false,
            authenticated: false,
            engine: "cdp-rust".into(),
            url: String::new(),
            error: "Cookies sin SID/SAPISID de Google/YouTube.".into(),
        };
    }

    let browser = match StealthBrowser::launch(CdpBrowserOptions {
        cookies,
        locale: Some("es-ES".into()),
        ..Default::default()
    })
    .await
    {
        Ok(b) => b,
        Err(e) => {
            return YouTubeCheckResult {
                ok: false,
                authenticated: false,
                engine: "cdp-rust".into(),
                url: String::new(),
                error: e.to_string(),
            };
        }
    };

    let tab = browser.tab();
    if let Err(e) = tab.navigate(YT_STUDIO_URL).await {
        let _ = browser.close().await;
        return YouTubeCheckResult {
            ok: false,
            authenticated: false,
            engine: "cdp-rust".into(),
            url: String::new(),
            error: e.to_string(),
        };
    }
    tokio::time::sleep(Duration::from_secs(4)).await;
    let url = tab.current_url().await;
    let logged_in = url.contains("studio.youtube.com/channel/")
        || (url.contains("studio.youtube.com") && !url.contains("accounts.google.com"));

    let _ = browser.close().await;
    YouTubeCheckResult {
        ok: logged_in,
        authenticated: logged_in,
        engine: "cdp-rust".into(),
        url,
        error: if logged_in {
            String::new()
        } else {
            "Sesión Google/YouTube Studio expirada.".into()
        },
    }
}

/// Upload an MP4 video/Short to YouTube Studio via direct stealth CDP.
pub async fn upload_video_to_youtube(opts: &YouTubeUploadOptions) -> YouTubeUploadResult {
    let err_res = |code: &str, msg: String| YouTubeUploadResult {
        ok: false,
        code: code.to_string(),
        engine: "cdp-rust".to_string(),
        video_id: String::new(),
        title: String::new(),
        privacy: opts.privacy.as_str().to_string(),
        error: msg,
    };

    if let Err(e) = opts.validate() {
        return err_res("invalid_options", e.to_string());
    }

    let vpath = match std::fs::canonicalize(&opts.video_path) {
        Ok(p) if p.is_file() => p,
        _ => {
            return err_res(
                "video_missing",
                format!("MP4 no encontrado: {}", opts.video_path.display()),
            );
        }
    };

    let (cookies, has_auth) = match load_youtube_cookies(&opts.cookies_path) {
        Ok(v) => v,
        Err(e) => return err_res("cookies_error", e.to_string()),
    };
    if !has_auth {
        return err_res("auth_missing", "Cookies sin SID/SAPISID de Google/YouTube.".into());
    }

    let clean_title = sanitize_youtube_title(&opts.title);
    let clean_desc = sanitize_youtube_description(&opts.description);
    let priv_upper = opts.privacy.studio_radio_name();
    let kids_radio = if opts.made_for_kids {
        "VIDEO_MADE_FOR_KIDS_MFK"
    } else {
        "VIDEO_MADE_FOR_KIDS_NOT_MFK"
    };

    let browser = match StealthBrowser::launch(CdpBrowserOptions {
        cookies,
        locale: Some("es-ES".into()),
        ..Default::default()
    })
    .await
    {
        Ok(b) => b,
        Err(e) => return err_res("browser_error", e.to_string()),
    };

    let tab = browser.tab();
    if let Err(e) = tab.navigate(YT_STUDIO_URL).await {
        let _ = browser.close().await;
        return err_res("nav_error", e.to_string());
    }

    let deadline = Instant::now() + Duration::from_secs(25);
    let mut studio_ready = false;
    while Instant::now() < deadline {
        let url = tab.current_url().await;
        if url.contains("accounts.google.com") {
            let _ = browser.close().await;
            return err_res("auth_expired", "Sesión Google/YouTube expirada.".into());
        }
        if tab
            .evaluate_bool(
                "Boolean(document.querySelector('#create-icon, ytcp-button#create-icon, #upload-icon'))",
            )
            .await
        {
            studio_ready = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(800)).await;
    }
    if !studio_ready {
        let _ = browser.close().await;
        return err_res(
            "studio_timeout",
            "YouTube Studio no cargó el botón de subida en 25s.".into(),
        );
    }

    // Open Upload Videos dialog
    let _ = tab
        .evaluate(
            r#"(() => {
                const up = document.querySelector('#upload-icon');
                if (up) { up.click(); return true; }
                const cr = document.querySelector('#create-icon, ytcp-button#create-icon');
                if (cr) { cr.click(); return true; }
                return false;
            })()"#,
        )
        .await;
    tokio::time::sleep(Duration::from_secs(1)).await;
    let _ = tab
        .evaluate(
            r#"(() => {
                for (const it of document.querySelectorAll('tp-yt-paper-item, ytcp-text-menu tp-yt-paper-item')) {
                    const t = (it.innerText || '').toLowerCase();
                    if (t.includes('subir') || t.includes('upload')) { it.click(); return true; }
                }
                return false;
            })()"#,
        )
        .await;

    let mut file_nid = None;
    for _ in 0..15 {
        if let Ok(Some(nid)) = tab.find_file_input_node_id().await {
            file_nid = Some(nid);
            break;
        }
        tokio::time::sleep(Duration::from_millis(600)).await;
    }
    let Some(nid) = file_nid else {
        let _ = browser.close().await;
        return err_res(
            "input_missing",
            "No apareció el cargador de video en YouTube Studio.".into(),
        );
    };

    if let Err(e) = tab
        .set_file_input_files(nid, &[vpath.display().to_string()])
        .await
    {
        let _ = browser.close().await;
        return err_res("attach_failed", e.to_string());
    }

    // Wait for details editor
    let mut has_title = false;
    for _ in 0..35 {
        if tab
            .evaluate_bool(
                "Boolean(document.querySelector('#textbox[aria-label], ytcp-social-suggestions-textbox #textbox'))",
            )
            .await
        {
            has_title = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(800)).await;
    }
    if !has_title {
        let _ = browser.close().await;
        return err_res(
            "editor_timeout",
            "No apareció el editor de detalles tras cargar el MP4 en YouTube Studio.".into(),
        );
    }

    // Fill title, description, made-for-kids
    let title_json = serde_json::to_string(&clean_title).unwrap_or_else(|_| "\"\"".into());
    let desc_json = serde_json::to_string(&clean_desc).unwrap_or_else(|_| "\"\"".into());
    let has_desc = !clean_desc.is_empty();
    let _ = tab
        .evaluate(&format!(
            r#"(() => {{
                const boxes = Array.from(document.querySelectorAll('ytcp-social-suggestions-textbox #textbox'));
                if (boxes[0]) {{
                    boxes[0].focus();
                    document.execCommand('selectAll', false, null);
                    document.execCommand('insertText', false, {title_json});
                }}
                if (boxes[1] && {has_desc}) {{
                    boxes[1].focus();
                    document.execCommand('selectAll', false, null);
                    document.execCommand('insertText', false, {desc_json});
                }}
                const kids = document.querySelector('tp-yt-paper-radio-button[name="{kids_radio}"]');
                if (kids) kids.click();
                return true;
            }})()"#
        ))
        .await;
    tokio::time::sleep(Duration::from_millis(800)).await;

    // Optional tags (expand "Show more" if tags provided)
    if !opts.tags.is_empty() {
        let tags_csv = opts
            .tags
            .iter()
            .map(|t| t.trim())
            .filter(|t| !t.is_empty())
            .collect::<Vec<_>>()
            .join(", ");
        if !tags_csv.is_empty() {
            let tags_json = serde_json::to_string(&tags_csv).unwrap_or_else(|_| "\"\"".into());
            let _ = tab
                .evaluate(&format!(
                    r#"(() => {{
                        const more = document.querySelector('#toggle-button');
                        if (more) more.click();
                        const tagInp = document.querySelector('input[aria-label*="Tags" i], input[aria-label*="Etiquetas" i], #text-input[placeholder*="tag" i]');
                        if (tagInp) {{
                            tagInp.focus();
                            document.execCommand('insertText', false, {tags_json});
                        }}
                        return true;
                    }})()"#
                ))
                .await;
            tokio::time::sleep(Duration::from_millis(500)).await;
        }
    }

    // Advance Next -> Next -> Next -> Visibility -> Publish
    for _ in 0..3 {
        let _ = tab
            .evaluate("document.querySelector('#next-button')?.click()")
            .await;
        tokio::time::sleep(Duration::from_secs(1)).await;
    }

    let _ = tab
        .evaluate(&format!(
            r#"(() => {{
                const rad = document.querySelector('tp-yt-paper-radio-button[name="{priv_upper}"]');
                if (rad) rad.click();
                return true;
            }})()"#
        ))
        .await;
    tokio::time::sleep(Duration::from_millis(800)).await;

    let raw_link = tab
        .evaluate_string(
            r#"(() => {
                const a = document.querySelector('a.style-scope.ytcp-video-info, a[href*="youtu.be/"], a[href*="/shorts/"]');
                return a ? (a.href || a.textContent || '') : '';
            })()"#,
        )
        .await;
    let vid_id = extract_youtube_video_id(&raw_link).unwrap_or_else(|| {
        let ts = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        format!("cdp_{ts}")
    });

    let clicked_done = tab
        .evaluate_bool(
            r#"(() => {
                const btn = document.querySelector('#done-button');
                if (!btn || btn.disabled || btn.getAttribute('aria-disabled') === 'true') return false;
                btn.click();
                return true;
            })()"#,
        )
        .await;
    if !clicked_done {
        let _ = browser.close().await;
        return err_res(
            "done_button_unavailable",
            "El botón Publicar (#done-button) no estuvo disponible en YouTube Studio.".into(),
        );
    }

    tokio::time::sleep(Duration::from_secs(4)).await;
    let _ = browser.close().await;

    YouTubeUploadResult {
        ok: true,
        code: "published".into(),
        engine: "cdp-rust".into(),
        video_id: vid_id,
        title: clean_title,
        privacy: opts.privacy.as_str().to_string(),
        error: String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_youtube_cookie_parsing_and_auth_detection() {
        let raw = r#"{"cookies":[{"name":"SAPISID","value":"abc/123","domain":".youtube.com","sameSite":"no_restriction","secure":false}]}"#;
        let (cookies, has_auth) = parse_youtube_cookies_str(raw).unwrap();
        assert!(has_auth);
        assert_eq!(cookies.len(), 1);
        assert!(cookies[0].secure);
        assert_eq!(cookies[0].same_site.as_deref(), Some("None"));

        let no_auth = r#"[{"name":"PREF","value":"f1=50000000"}]"#;
        let (c2, auth2) = parse_youtube_cookies_str(no_auth).unwrap();
        assert!(!auth2);
        assert_eq!(c2[0].domain, ".youtube.com");
    }

    #[test]
    fn test_youtube_title_video_id_and_privacy() {
        assert_eq!(sanitize_youtube_title("   "), "Short Viral #Shorts");
        assert_eq!(sanitize_youtube_title("  Hola   Mundo  #Shorts "), "Hola Mundo #Shorts");
        assert_eq!(sanitize_youtube_title(&"a".repeat(150)).len(), 100);

        assert_eq!(
            extract_youtube_video_id("https://youtu.be/dQw4w9WgXcQ"),
            Some("dQw4w9WgXcQ".to_string())
        );
        assert_eq!(
            extract_youtube_video_id("https://youtube.com/shorts/AbCdEf0123_"),
            Some("AbCdEf0123_".to_string())
        );
        assert_eq!(extract_youtube_video_id("https://studio.youtube.com/"), None);

        assert_eq!(YouTubePrivacy::parse("unlisted").unwrap().studio_radio_name(), "UNLISTED");
        assert!(YouTubePrivacy::parse("friends").is_err());
    }

    #[test]
    fn test_youtube_cli_args() {
        let args = YouTubeUploaderCliArgs::try_parse_from([
            "youtube-uploader",
            "--upload",
            "--cookies",
            "/tmp/yt.json",
            "--video",
            "/tmp/short.mp4",
            "--title",
            "Mi Short",
            "--privacy",
            "unlisted",
        ])
        .unwrap();
        assert!(args.upload);
        assert!(!args.made_for_kids);
        assert_eq!(args.privacy, "unlisted");
    }
}
