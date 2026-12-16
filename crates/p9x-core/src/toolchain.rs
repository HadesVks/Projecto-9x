//! Deterministic toolchain resolution for Projecto-9x workers.
//!
//! Resolves explicit binary paths for `yt-dlp`, `node`, `ffmpeg`, `ffprobe`,
//! `chrome`, and per-worker `python3` without relying on ambient `PATH`
//! differences between `systemd` and interactive shells.

use std::path::{Path, PathBuf};

use crate::error::{P9xError, P9xResult};

pub const ENV_YTDLP_BIN: &str = "P9X_YTDLP_BIN";
pub const ENV_NODE_BIN: &str = "P9X_NODE_BIN";
pub const ENV_FFMPEG_BIN: &str = "P9X_FFMPEG_BIN";
pub const ENV_FFPROBE_BIN: &str = "P9X_FFPROBE_BIN";
pub const ENV_CHROME_BIN: &str = "P9X_CHROME_BIN";
pub const ENV_PYTHON_BIN: &str = "P9X_PYTHON_BIN";

pub const DEFAULT_NODE_CANDIDATES: &[&str] = &["/usr/bin/node", "/usr/local/bin/node"];
pub const DEFAULT_FFMPEG_CANDIDATES: &[&str] = &["/usr/bin/ffmpeg", "/usr/local/bin/ffmpeg"];
pub const DEFAULT_FFPROBE_CANDIDATES: &[&str] = &["/usr/bin/ffprobe", "/usr/local/bin/ffprobe"];
pub const DEFAULT_SYSTEM_YTDLP_CANDIDATES: &[&str] = &["/usr/local/bin/yt-dlp", "/usr/bin/yt-dlp"];
pub const DEFAULT_CHROME_CANDIDATES: &[&str] = &[
    "/home/hades/.cache/ms-playwright/chromium-1255/chrome-linux64/chrome",
    "/usr/bin/google-chrome-stable",
    "/usr/bin/google-chrome",
    "/usr/bin/chromium",
    "/usr/bin/chromium-browser",
];
pub const DEFAULT_SYSTEM_PYTHON: &str = "/usr/bin/python3";

#[cfg(unix)]
fn is_executable_file(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(path)
        .map(|m| m.is_file() && (m.permissions().mode() & 0o111 != 0))
        .unwrap_or(false)
}

#[cfg(not(unix))]
fn is_executable_file(path: &Path) -> bool {
    path.is_file()
}

/// Resolve a binary deterministically using an explicit override (highest priority)
/// or an ordered list of canonical filesystem candidates.
pub fn resolve_binary_with_override(
    name: &str,
    env_var: &str,
    override_path: Option<&Path>,
    candidates: &[PathBuf],
) -> P9xResult<PathBuf> {
    if let Some(explicit) = override_path {
        if is_executable_file(explicit) {
            return Ok(explicit.to_path_buf());
        }
        return Err(P9xError::ServiceUnavailable(format!(
            "Binario '{name}' configurado en {env_var} no existe o no es ejecutable: {}",
            explicit.display()
        )));
    }

    for candidate in candidates {
        if is_executable_file(candidate) {
            return Ok(candidate.clone());
        }
    }

    let checked = candidates
        .iter()
        .map(|p| p.display().to_string())
        .collect::<Vec<_>>()
        .join(", ");
    Err(P9xError::ServiceUnavailable(format!(
        "Binario requerido '{name}' no encontrado (override: {env_var}; rutas verificadas: {checked})"
    )))
}

fn env_path_override(env_var: &str) -> Option<PathBuf> {
    std::env::var(env_var)
        .ok()
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
}

pub fn resolve_ytdlp_bin(project_root: &Path) -> P9xResult<PathBuf> {
    let mut candidates = vec![project_root.join("venv/bin/yt-dlp")];
    candidates.extend(DEFAULT_SYSTEM_YTDLP_CANDIDATES.iter().map(PathBuf::from));
    let override_path = env_path_override(ENV_YTDLP_BIN);
    resolve_binary_with_override("yt-dlp", ENV_YTDLP_BIN, override_path.as_deref(), &candidates)
}

pub fn resolve_node_bin() -> P9xResult<PathBuf> {
    let candidates: Vec<PathBuf> = DEFAULT_NODE_CANDIDATES.iter().map(PathBuf::from).collect();
    let override_path = env_path_override(ENV_NODE_BIN);
    resolve_binary_with_override("node", ENV_NODE_BIN, override_path.as_deref(), &candidates)
}

pub fn resolve_ffmpeg_bin() -> P9xResult<PathBuf> {
    let candidates: Vec<PathBuf> = DEFAULT_FFMPEG_CANDIDATES.iter().map(PathBuf::from).collect();
    let override_path = env_path_override(ENV_FFMPEG_BIN);
    resolve_binary_with_override("ffmpeg", ENV_FFMPEG_BIN, override_path.as_deref(), &candidates)
}

pub fn resolve_ffprobe_bin() -> P9xResult<PathBuf> {
    let candidates: Vec<PathBuf> = DEFAULT_FFPROBE_CANDIDATES.iter().map(PathBuf::from).collect();
    let override_path = env_path_override(ENV_FFPROBE_BIN);
    resolve_binary_with_override("ffprobe", ENV_FFPROBE_BIN, override_path.as_deref(), &candidates)
}

pub fn resolve_chrome_bin() -> P9xResult<PathBuf> {
    let candidates: Vec<PathBuf> = DEFAULT_CHROME_CANDIDATES.iter().map(PathBuf::from).collect();
    let override_path = env_path_override(ENV_CHROME_BIN);
    resolve_binary_with_override("chrome", ENV_CHROME_BIN, override_path.as_deref(), &candidates)
}

pub fn resolve_python_bin(project_root: &Path) -> P9xResult<PathBuf> {
    let candidates = vec![
        project_root.join("venv/bin/python3"),
        PathBuf::from(DEFAULT_SYSTEM_PYTHON),
    ];
    let override_path = env_path_override(ENV_PYTHON_BIN);
    resolve_binary_with_override("python3", ENV_PYTHON_BIN, override_path.as_deref(), &candidates)
}

/// Resolved `yt-dlp` binary paired with its explicit `--js-runtimes node:<path>` argument.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct YtDlpRuntime {
    pub ytdlp_bin: PathBuf,
    pub node_bin: PathBuf,
    pub js_runtime_arg: String,
}

impl YtDlpRuntime {
    pub fn resolve(project_root: &Path) -> P9xResult<Self> {
        let ytdlp_override = env_path_override(ENV_YTDLP_BIN);
        let node_override = env_path_override(ENV_NODE_BIN);
        Self::resolve_with_overrides(
            project_root,
            ytdlp_override.as_deref(),
            node_override.as_deref(),
        )
    }

    pub fn resolve_with_overrides(
        project_root: &Path,
        ytdlp_override: Option<&Path>,
        node_override: Option<&Path>,
    ) -> P9xResult<Self> {
        let mut ytdlp_candidates = vec![project_root.join("venv/bin/yt-dlp")];
        ytdlp_candidates.extend(DEFAULT_SYSTEM_YTDLP_CANDIDATES.iter().map(PathBuf::from));
        let ytdlp_bin = resolve_binary_with_override(
            "yt-dlp",
            ENV_YTDLP_BIN,
            ytdlp_override,
            &ytdlp_candidates,
        )?;

        let node_candidates: Vec<PathBuf> =
            DEFAULT_NODE_CANDIDATES.iter().map(PathBuf::from).collect();
        let node_bin =
            resolve_binary_with_override("node", ENV_NODE_BIN, node_override, &node_candidates)?;

        let js_runtime_arg = format!("node:{}", node_bin.display());
        Ok(Self {
            ytdlp_bin,
            node_bin,
            js_runtime_arg,
        })
    }

    pub fn log_selection(&self, worker: &str) {
        tracing::info!(
            worker = worker,
            ytdlp_bin = %self.ytdlp_bin.display(),
            node_bin = %self.node_bin.display(),
            js_runtime = %self.js_runtime_arg,
            "Selected yt-dlp runtime toolchain"
        );
    }
}

/// Full media toolchain snapshot for Rust workers that invoke `yt-dlp`, `ffmpeg`, and `ffprobe`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MediaToolchain {
    pub ytdlp: YtDlpRuntime,
    pub ffmpeg_bin: PathBuf,
    pub ffprobe_bin: PathBuf,
}

impl MediaToolchain {
    pub fn resolve(project_root: &Path) -> P9xResult<Self> {
        Ok(Self {
            ytdlp: YtDlpRuntime::resolve(project_root)?,
            ffmpeg_bin: resolve_ffmpeg_bin()?,
            ffprobe_bin: resolve_ffprobe_bin()?,
        })
    }

    pub fn log_selection(&self, worker: &str) {
        tracing::info!(
            worker = worker,
            ytdlp_bin = %self.ytdlp.ytdlp_bin.display(),
            node_bin = %self.ytdlp.node_bin.display(),
            js_runtime = %self.ytdlp.js_runtime_arg,
            ffmpeg_bin = %self.ffmpeg_bin.display(),
            ffprobe_bin = %self.ffprobe_bin.display(),
            "Selected media toolchain"
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    fn make_fake_exec(dir: &Path, name: &str) -> PathBuf {
        let p = dir.join(name);
        std::fs::write(&p, "#!/bin/sh\nexit 0\n").unwrap();
        let mut perms = std::fs::metadata(&p).unwrap().permissions();
        perms.set_mode(0o755);
        std::fs::set_permissions(&p, perms).unwrap();
        p
    }

    #[test]
    fn resolves_project_venv_ytdlp_and_node_runtime_arg() {
        let tmp = std::env::temp_dir().join(format!("p9x_tc_test_{}", uuid::Uuid::new_v4()));
        let venv_bin = tmp.join("venv/bin");
        std::fs::create_dir_all(&venv_bin).unwrap();
        let fake_ytdlp = make_fake_exec(&venv_bin, "yt-dlp");
        let fake_node = make_fake_exec(&tmp, "node");

        let rt = YtDlpRuntime::resolve_with_overrides(&tmp, None, Some(&fake_node)).unwrap();
        assert_eq!(rt.ytdlp_bin, fake_ytdlp);
        assert_eq!(rt.node_bin, fake_node);
        assert_eq!(rt.js_runtime_arg, format!("node:{}", fake_node.display()));

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn explicit_missing_override_returns_clear_error() {
        let tmp = std::env::temp_dir().join(format!("p9x_tc_err_{}", uuid::Uuid::new_v4()));
        let missing = tmp.join("does-not-exist-yt-dlp");
        let err = YtDlpRuntime::resolve_with_overrides(&tmp, Some(&missing), None).unwrap_err();
        let msg = err.to_string();
        assert!(msg.contains("yt-dlp"), "unexpected error: {msg}");
        assert!(msg.contains(ENV_YTDLP_BIN), "unexpected error: {msg}");
        assert!(
            msg.contains(&missing.display().to_string()),
            "unexpected error: {msg}"
        );
    }

    #[test]
    fn non_executable_file_is_rejected() {
        let tmp = std::env::temp_dir().join(format!("p9x_tc_noexec_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&tmp).unwrap();
        let non_exec = tmp.join("ffmpeg");
        std::fs::write(&non_exec, "not executable").unwrap();
        let mut perms = std::fs::metadata(&non_exec).unwrap().permissions();
        perms.set_mode(0o644);
        std::fs::set_permissions(&non_exec, perms).unwrap();

        let err = resolve_binary_with_override("ffmpeg", ENV_FFMPEG_BIN, Some(&non_exec), &[])
            .unwrap_err();
        assert!(err.to_string().contains("no existe o no es ejecutable"));

        let _ = std::fs::remove_dir_all(&tmp);
    }
}
