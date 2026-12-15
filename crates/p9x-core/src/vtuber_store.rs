use crate::error::{P9xError, P9xResult};
use crate::paths::AppPaths;
use crate::util::atomic_write_json;
use chrono::Utc;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;

pub const VTUBER_CORE_CLIP_STATES: &[&str] = &["idle", "wave", "talk", "happy", "hype"];
pub const VTUBER_CLIP_STATES: &[&str] = &["idle", "wave", "talk", "happy", "hype", "listen"];

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VtuberProfile {
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub persona: String,
    #[serde(default)]
    pub voice: String,
    #[serde(default = "default_lang")]
    pub lang: String,
    #[serde(default = "default_true")]
    pub show_chat: bool,
    #[serde(default = "default_true")]
    pub show_subtitles: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plan_synced_ms: Option<u64>,
    #[serde(default)]
    pub updated_at: String,
    #[serde(default, skip_serializing_if = "HashMap::is_empty")]
    pub clips: HashMap<String, Vec<String>>,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

fn default_lang() -> String {
    "es".to_string()
}
fn default_true() -> bool {
    true
}

pub fn sanitize_vtuber_profile_id(raw: &str) -> String {
    let mut out = String::new();
    let mut last_underscore = false;
    for ch in raw.trim().to_ascii_lowercase().chars() {
        if ch.is_ascii_alphanumeric() || ch == '-' {
            out.push(ch);
            last_underscore = false;
        } else if !last_underscore && !out.is_empty() {
            out.push('_');
            last_underscore = true;
        }
        if out.len() >= 32 {
            break;
        }
    }
    let trimmed = out.trim_matches('_').to_string();
    if trimmed.is_empty() {
        "default".to_string()
    } else {
        trimmed
    }
}

pub struct VtuberStore {
    paths: AppPaths,
}

impl VtuberStore {
    pub fn new(paths: AppPaths) -> Self {
        let _ = fs::create_dir_all(&paths.vtuber_profiles_dir);
        Self { paths }
    }

    pub fn profile_dir(&self, id: &str) -> PathBuf {
        self.paths
            .vtuber_profiles_dir
            .join(sanitize_vtuber_profile_id(id))
    }

    pub fn ensure_default_profile(&self) -> P9xResult<VtuberProfile> {
        let dir = self.profile_dir("default");
        let meta_path = dir.join("profile.json");
        if meta_path.exists() {
            return self.get_profile("default");
        }
        fs::create_dir_all(&dir)?;
        let profile = VtuberProfile {
            id: "default".to_string(),
            name: "Streamer IA".to_string(),
            persona: "Eres una streamer joven carismática, cercana, simpática y energética transmitiendo en vivo en TikTok. Respondes con naturalidad como una persona real, saludas con cariño y haces conversación amena.".to_string(),
            voice: String::new(),
            lang: "es".to_string(),
            show_chat: true,
            show_subtitles: true,
            plan_synced_ms: None,
            updated_at: Utc::now().to_rfc3339(),
            clips: HashMap::new(),
            extra: HashMap::new(),
        };
        atomic_write_json(&meta_path, &profile, None)?;
        Ok(profile)
    }

    pub fn discover_clips(&self, id: &str) -> HashMap<String, Vec<String>> {
        let dir = self.profile_dir(id);
        let mut map: HashMap<String, Vec<String>> = HashMap::new();
        let Ok(entries) = fs::read_dir(&dir) else {
            return map;
        };
        for ent in entries.flatten() {
            let name = ent.file_name().to_string_lossy().to_string();
            if !name.ends_with(".mp4") && !name.ends_with(".webm") {
                continue;
            }
            let stem = name.rsplit_once('.').map(|(s, _)| s).unwrap_or(&name);
            let base_state = stem.split('_').next().unwrap_or(stem);
            if VTUBER_CLIP_STATES.contains(&base_state) {
                map.entry(base_state.to_string()).or_default().push(name);
            }
        }
        for list in map.values_mut() {
            list.sort();
        }
        map
    }

    pub fn get_profile(&self, id: &str) -> P9xResult<VtuberProfile> {
        let clean_id = sanitize_vtuber_profile_id(id);
        let meta_path = self.profile_dir(&clean_id).join("profile.json");
        if !meta_path.exists() {
            return Err(P9xError::NotFound(format!(
                "Perfil VTuber '{clean_id}' no encontrado"
            )));
        }
        let text = fs::read_to_string(&meta_path)?;
        let mut prof: VtuberProfile = serde_json::from_str(&text)?;
        prof.id = clean_id.clone();
        prof.clips = self.discover_clips(&clean_id);
        Ok(prof)
    }

    pub fn list_profiles(&self) -> P9xResult<Vec<VtuberProfile>> {
        let _ = self.ensure_default_profile();
        let mut out = Vec::new();
        if let Ok(entries) = fs::read_dir(&self.paths.vtuber_profiles_dir) {
            for ent in entries.flatten() {
                if ent.file_type().map(|t| t.is_dir()).unwrap_or(false) {
                    let id = ent.file_name().to_string_lossy().to_string();
                    if let Ok(p) = self.get_profile(&id) {
                        out.push(p);
                    }
                }
            }
        }
        out.sort_by(|a, b| a.id.cmp(&b.id));
        Ok(out)
    }

    pub fn save_profile(&self, mut profile: VtuberProfile) -> P9xResult<VtuberProfile> {
        profile.id = sanitize_vtuber_profile_id(&profile.id);
        profile.updated_at = Utc::now().to_rfc3339();
        let dir = self.profile_dir(&profile.id);
        fs::create_dir_all(&dir)?;
        let meta_path = dir.join("profile.json");
        atomic_write_json(&meta_path, &profile, None)?;
        profile.clips = self.discover_clips(&profile.id);
        Ok(profile)
    }

    pub fn delete_profile(&self, id: &str) -> P9xResult<()> {
        let clean_id = sanitize_vtuber_profile_id(id);
        if clean_id == "default" {
            return Err(P9xError::BadRequest(
                "No se puede eliminar el perfil 'default'".into(),
            ));
        }
        let dir = self.profile_dir(&clean_id);
        if dir.exists() {
            let canon = crate::util::ensure_existing_path_within(
                &self.paths.vtuber_profiles_dir,
                &dir,
            )?;
            fs::remove_dir_all(canon)?;
        }
        Ok(())
    }

    fn validate_clip_state(state: &str) -> P9xResult<&str> {
        let clean = crate::util::validate_safe_slug(state, "estado de clip VTuber")?;
        let base_state = clean.split('_').next().unwrap_or(clean);
        if !VTUBER_CLIP_STATES.contains(&base_state) {
            return Err(P9xError::BadRequest(format!(
                "Estado de clip VTuber inválido: {state}"
            )));
        }
        Ok(clean)
    }

    pub fn save_clip(&self, id: &str, state: &str, bytes: &[u8]) -> P9xResult<PathBuf> {
        let clean_id = sanitize_vtuber_profile_id(id);
        let clean_state = Self::validate_clip_state(state)?;
        let dir = self.profile_dir(&clean_id);
        fs::create_dir_all(&dir)?;
        let canon_dir = crate::util::ensure_existing_path_within(
            &self.paths.vtuber_profiles_dir,
            &dir,
        )?;
        let out_path = crate::util::ensure_path_within_for_write(
            &canon_dir,
            &canon_dir.join(format!("{clean_state}.mp4")),
        )?;
        crate::util::atomic_write_bytes(&out_path, bytes, None)?;
        Ok(out_path)
    }

    pub fn delete_clip(&self, id: &str, state: &str) -> P9xResult<()> {
        let clean_id = sanitize_vtuber_profile_id(id);
        let clean_state = Self::validate_clip_state(state)?;
        let dir = self.profile_dir(&clean_id);
        if !dir.exists() {
            return Ok(());
        }
        let canon_dir = crate::util::ensure_existing_path_within(
            &self.paths.vtuber_profiles_dir,
            &dir,
        )?;
        for ext in ["mp4", "webm"] {
            let p = canon_dir.join(format!("{clean_state}.{ext}"));
            if fs::symlink_metadata(&p).is_ok() {
                let verified = crate::util::ensure_existing_path_within(&canon_dir, &p)?;
                fs::remove_file(verified)?;
            }
        }
        Ok(())
    }

    pub fn build_google_flow_prompts(&self, subject: &str, style: &str) -> serde_json::Value {
        let subj = if subject.trim().is_empty() {
            "young charismatic streamer in a cozy neon gaming studio"
        } else {
            subject.trim()
        };
        let st = if style.trim().is_empty() {
            "vertical 9:16, cinematic lighting, 30fps seamless loop"
        } else {
            style.trim()
        };
        serde_json::json!({
            "subject": subj,
            "style": st,
            "prompts": {
                "idle": format!("{subj}, relaxed smile looking at camera, subtle breathing and gentle head sway, {st}"),
                "wave": format!("{subj}, friendly enthusiastic wave at camera welcoming new viewers, {st}"),
                "talk": format!("{subj}, speaking expressively with natural hand gestures to live chat, {st}"),
                "happy": format!("{subj}, joyful laugh and heart gesture celebrating a gift, {st}"),
                "hype": format!("{subj}, super excited celebration pumping fists with neon glow, {st}"),
                "listen": format!("{subj}, attentive nod reading chat comments thoughtfully, {st}")
            }
        })
    }
}

#[cfg(test)]
mod security_tests {
    use super::*;
    use crate::paths::AppPaths;

    #[test]
    fn save_and_delete_clip_reject_traversal_and_invalid_states() {
        let root = std::env::temp_dir().join(crate::util::short_id("p9x-vtuber-sec"));
        let paths = AppPaths::new(&root);
        let store = VtuberStore::new(paths);

        for bad in ["idle_../../evil", "../idle", "idle/../../x", "idle\\foo", "evil", ""] {
            assert!(
                store.save_clip("default", bad, b"mp4").is_err(),
                "save_clip should reject {bad}"
            );
            assert!(
                store.delete_clip("default", bad).is_err(),
                "delete_clip should reject {bad}"
            );
        }

        let saved = store.save_clip("default", "idle_01", b"mp4bytes").unwrap();
        assert!(saved.is_file());
        store.delete_clip("default", "idle_01").unwrap();
        assert!(!saved.exists());

        let _ = fs::remove_dir_all(root);
    }
}
