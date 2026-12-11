//! Layer 1 — Anti-detect HTTP client (`reqwest` rustls-tls, randomized Chrome UA/headers,
//! cookie jar, proxy/VPN support).
//!
//! Migrated from `stealth_engine.py` Layer 1 (`http_session`, `http_get`, `http_post`).

use std::collections::HashMap;
use std::time::Duration;

use p9x_core::{P9xError, P9xResult};
use rand::Rng;
use reqwest::header::{HeaderMap, HeaderName, HeaderValue, ACCEPT, ACCEPT_LANGUAGE, COOKIE, USER_AGENT};
use serde::Serialize;

use crate::cdp::CdpCookieParam;

/// Realistic modern Chrome browser fingerprint profiles for HTTP requests.
#[derive(Debug, Clone, Copy)]
pub struct ChromeHttpProfile {
    pub user_agent: &'static str,
    pub sec_ch_ua: &'static str,
    pub sec_ch_ua_platform: &'static str,
}

pub const CHROME_PROFILES: &[ChromeHttpProfile] = &[
    ChromeHttpProfile {
        user_agent: "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/134.0.0.0 Safari/537.36",
        sec_ch_ua: "\"Chromium\";v=\"134\", \"Not:A-Brand\";v=\"24\", \"Google Chrome\";v=\"134\"",
        sec_ch_ua_platform: "\"Linux\"",
    },
    ChromeHttpProfile {
        user_agent: "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/134.0.0.0 Safari/537.36",
        sec_ch_ua: "\"Chromium\";v=\"134\", \"Not:A-Brand\";v=\"24\", \"Google Chrome\";v=\"134\"",
        sec_ch_ua_platform: "\"Windows\"",
    },
    ChromeHttpProfile {
        user_agent: "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/133.0.0.0 Safari/537.36",
        sec_ch_ua: "\"Not(A:Brand\";v=\"99\", \"Google Chrome\";v=\"133\", \"Chromium\";v=\"133\"",
        sec_ch_ua_platform: "\"Linux\"",
    },
    ChromeHttpProfile {
        user_agent: "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/132.0.0.0 Safari/537.36",
        sec_ch_ua: "\"Not A(Brand\";v=\"8\", \"Chromium\";v=\"132\", \"Google Chrome\";v=\"132\"",
        sec_ch_ua_platform: "\"Windows\"",
    },
    ChromeHttpProfile {
        user_agent: "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/134.0.0.0 Safari/537.36",
        sec_ch_ua: "\"Chromium\";v=\"134\", \"Not:A-Brand\";v=\"24\", \"Google Chrome\";v=\"134\"",
        sec_ch_ua_platform: "\"macOS\"",
    },
];

/// Pick a random Chrome HTTP fingerprint profile.
pub fn random_chrome_profile() -> ChromeHttpProfile {
    let mut rng = rand::thread_rng();
    let idx = rng.gen_range(0..CHROME_PROFILES.len());
    CHROME_PROFILES[idx]
}

/// Configuration for [`StealthHttpClient`].
#[derive(Debug, Clone)]
pub struct StealthHttpConfig {
    pub timeout: Duration,
    pub proxy_url: Option<String>,
    pub user_agent: Option<String>,
    pub accept_language: String,
    pub cookie_store: bool,
    pub extra_headers: HashMap<String, String>,
}

impl Default for StealthHttpConfig {
    fn default() -> Self {
        Self {
            timeout: Duration::from_secs(25),
            proxy_url: std::env::var("P9X_HTTP_PROXY")
                .ok()
                .map(|v| v.trim().to_string())
                .filter(|v| !v.is_empty()),
            user_agent: None,
            accept_language: "es-DO,es;q=0.9,en-US;q=0.8,en;q=0.7".to_string(),
            cookie_store: true,
            extra_headers: HashMap::new(),
        }
    }
}

/// Layer 1 HTTP anti-detect client backed by `reqwest` (rustls-tls, HTTP/2, cookie jar).
#[derive(Debug, Clone)]
pub struct StealthHttpClient {
    client: reqwest::Client,
    profile: ChromeHttpProfile,
}

impl StealthHttpClient {
    /// Build a new stealth HTTP client with the given configuration.
    pub fn new(config: StealthHttpConfig) -> P9xResult<Self> {
        let profile = random_chrome_profile();
        let ua = config
            .user_agent
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(profile.user_agent);

        let mut default_headers = HeaderMap::new();
        default_headers.insert(
            USER_AGENT,
            HeaderValue::from_str(ua)
                .map_err(|e| P9xError::BadRequest(format!("Invalid User-Agent header: {e}")))?,
        );
        default_headers.insert(
            ACCEPT,
            HeaderValue::from_static(
                "text/html,application/xhtml+xml,application/xml;q=0.9,image/avif,image/webp,*/*;q=0.8",
            ),
        );
        if let Ok(lang) = HeaderValue::from_str(&config.accept_language) {
            default_headers.insert(ACCEPT_LANGUAGE, lang);
        }
        default_headers.insert(
            HeaderName::from_static("sec-ch-ua"),
            HeaderValue::from_static(profile.sec_ch_ua),
        );
        default_headers.insert(
            HeaderName::from_static("sec-ch-ua-mobile"),
            HeaderValue::from_static("?0"),
        );
        default_headers.insert(
            HeaderName::from_static("sec-ch-ua-platform"),
            HeaderValue::from_static(profile.sec_ch_ua_platform),
        );
        default_headers.insert(
            HeaderName::from_static("sec-fetch-dest"),
            HeaderValue::from_static("document"),
        );
        default_headers.insert(
            HeaderName::from_static("sec-fetch-mode"),
            HeaderValue::from_static("navigate"),
        );
        default_headers.insert(
            HeaderName::from_static("sec-fetch-site"),
            HeaderValue::from_static("none"),
        );
        default_headers.insert(
            HeaderName::from_static("upgrade-insecure-requests"),
            HeaderValue::from_static("1"),
        );

        for (k, v) in &config.extra_headers {
            if let (Ok(name), Ok(val)) = (
                HeaderName::from_bytes(k.as_bytes()),
                HeaderValue::from_str(v),
            ) {
                default_headers.insert(name, val);
            }
        }

        let mut builder = reqwest::Client::builder()
            .timeout(config.timeout)
            .cookie_store(config.cookie_store)
            .default_headers(default_headers)
            .pool_idle_timeout(Duration::from_secs(45));

        if let Some(proxy_url) = config.proxy_url.as_deref().filter(|s| !s.trim().is_empty()) {
            let proxy = reqwest::Proxy::all(proxy_url)
                .map_err(|e| P9xError::BadRequest(format!("Invalid proxy URL '{proxy_url}': {e}")))?;
            builder = builder.proxy(proxy);
        }

        let client = builder
            .build()
            .map_err(|e| P9xError::Internal(format!("Failed to build stealth HTTP client: {e}")))?;

        Ok(Self { client, profile })
    }

    /// Convenience constructor with default Chrome profile and 25s timeout.
    pub fn default_chrome() -> P9xResult<Self> {
        Self::new(StealthHttpConfig::default())
    }

    /// Convenience constructor routed through an explicit HTTP/SOCKS proxy.
    pub fn with_proxy(proxy_url: impl Into<String>) -> P9xResult<Self> {
        let cfg = StealthHttpConfig {
            proxy_url: Some(proxy_url.into()),
            ..Default::default()
        };
        Self::new(cfg)
    }

    /// Access the underlying `reqwest::Client`.
    pub fn inner(&self) -> &reqwest::Client {
        &self.client
    }

    /// The Chrome fingerprint profile selected for this client.
    pub fn profile(&self) -> ChromeHttpProfile {
        self.profile
    }

    /// Start a GET request builder.
    pub fn get(&self, url: &str) -> reqwest::RequestBuilder {
        self.client.get(url)
    }

    /// Start a POST request builder.
    pub fn post(&self, url: &str) -> reqwest::RequestBuilder {
        self.client.post(url)
    }

    /// Execute a stealth GET request with optional query params, headers, and `Cookie` header.
    pub async fn get_with(
        &self,
        url: &str,
        params: Option<&[(String, String)]>,
        headers: Option<&HashMap<String, String>>,
        cookie_header: Option<&str>,
    ) -> P9xResult<reqwest::Response> {
        let mut req = self.client.get(url);
        if let Some(q) = params {
            req = req.query(q);
        }
        req = apply_request_overrides(req, headers, cookie_header);
        req.send()
            .await
            .map_err(|e| P9xError::ServiceUnavailable(format!("Stealth GET {url} failed: {e}")))
    }

    /// Execute a stealth POST request with a JSON payload.
    pub async fn post_json<T: Serialize + ?Sized>(
        &self,
        url: &str,
        body: &T,
        headers: Option<&HashMap<String, String>>,
        cookie_header: Option<&str>,
    ) -> P9xResult<reqwest::Response> {
        let req = apply_request_overrides(self.client.post(url).json(body), headers, cookie_header);
        req.send()
            .await
            .map_err(|e| P9xError::ServiceUnavailable(format!("Stealth POST {url} failed: {e}")))
    }

    /// Execute a stealth POST request with URL-encoded form fields.
    pub async fn post_form(
        &self,
        url: &str,
        form: &[(String, String)],
        headers: Option<&HashMap<String, String>>,
        cookie_header: Option<&str>,
    ) -> P9xResult<reqwest::Response> {
        let req = apply_request_overrides(self.client.post(url).form(form), headers, cookie_header);
        req.send()
            .await
            .map_err(|e| P9xError::ServiceUnavailable(format!("Stealth POST form {url} failed: {e}")))
    }

    /// Download raw bytes (e.g., generated video/image asset) verifying HTTP 2xx status.
    pub async fn download_bytes(
        &self,
        url: &str,
        headers: Option<&HashMap<String, String>>,
        cookie_header: Option<&str>,
    ) -> P9xResult<Vec<u8>> {
        let resp = self.get_with(url, None, headers, cookie_header).await?;
        let status = resp.status();
        if !status.is_success() {
            return Err(P9xError::ServiceUnavailable(format!(
                "Failed to download {url}: HTTP {}",
                status.as_u16()
            )));
        }
        resp.bytes()
            .await
            .map(|b| b.to_vec())
            .map_err(|e| P9xError::ServiceUnavailable(format!("Failed reading body from {url}: {e}")))
    }
}

fn apply_request_overrides(
    mut req: reqwest::RequestBuilder,
    headers: Option<&HashMap<String, String>>,
    cookie_header: Option<&str>,
) -> reqwest::RequestBuilder {
    if let Some(hdrs) = headers {
        for (k, v) in hdrs {
            req = req.header(k.as_str(), v.as_str());
        }
    }
    if let Some(ck) = cookie_header.filter(|s| !s.trim().is_empty()) {
        req = req.header(COOKIE, ck);
    }
    req
}

/// Format a slice of [`CdpCookieParam`] as a standard HTTP `Cookie` header value (`a=1; b=2`).
pub fn cookies_to_header(cookies: &[CdpCookieParam]) -> String {
    cookies
        .iter()
        .filter(|c| !c.name.trim().is_empty())
        .map(|c| format!("{}={}", c.name.trim(), c.value))
        .collect::<Vec<_>>()
        .join("; ")
}

/// One-shot stealth GET matching `stealth_engine.http_get`.
pub async fn http_get(
    url: &str,
    params: Option<&[(String, String)]>,
    headers: Option<&HashMap<String, String>>,
    cookie_header: Option<&str>,
    timeout_secs: u64,
) -> P9xResult<reqwest::Response> {
    let client = StealthHttpClient::new(StealthHttpConfig {
        timeout: Duration::from_secs(timeout_secs.max(1)),
        ..Default::default()
    })?;
    client.get_with(url, params, headers, cookie_header).await
}

/// One-shot stealth JSON POST matching `stealth_engine.http_post`.
pub async fn http_post_json<T: Serialize + ?Sized>(
    url: &str,
    body: &T,
    headers: Option<&HashMap<String, String>>,
    cookie_header: Option<&str>,
    timeout_secs: u64,
) -> P9xResult<reqwest::Response> {
    let client = StealthHttpClient::new(StealthHttpConfig {
        timeout: Duration::from_secs(timeout_secs.max(1)),
        ..Default::default()
    })?;
    client.post_json(url, body, headers, cookie_header).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_random_profile_and_default_client() {
        let profile = random_chrome_profile();
        assert!(profile.user_agent.contains("Chrome/"));
        assert!(profile.sec_ch_ua.contains("Chromium"));

        let client = StealthHttpClient::default_chrome().expect("default chrome client");
        assert!(!client.profile().user_agent.is_empty());
    }

    #[test]
    fn test_cookies_to_header() {
        let cookies = vec![
            CdpCookieParam::new("sessionid", "abc123", ".tiktok.com"),
            CdpCookieParam::new("ttwid", "xyz789", ".tiktok.com"),
        ];
        assert_eq!(cookies_to_header(&cookies), "sessionid=abc123; ttwid=xyz789");
    }

    #[test]
    fn test_invalid_proxy_rejected() {
        let res = StealthHttpClient::with_proxy("://bad-proxy");
        assert!(res.is_err());
    }
}
