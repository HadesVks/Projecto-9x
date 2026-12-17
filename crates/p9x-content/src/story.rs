//! Exclusive TikTok gaming stories, mysteries & curiosities generator (Roblox / GTA / Minecraft).
//!
//! Port of `tiktok_story_engine.py`:
//! - Curated 12-story bank + local LLM story generation (`LlmClient`) with history deduplication (`data/tiktok_stories_history.json`).
//! - Neural narration synthesis (`TtsClient`) + word-timing subtitle chunking.
//! - Pure-Rust 1080x1920 @ 30fps procedural dark cinematic visual renderer (gradient + vignette + perspective grid + particles + waveform bars + progress bar) piped to FFmpeg (VAAPI / libx264).
//! - Background Phonk/dark BGM ducked mix + `loudnorm` + metadata-stripped MP4 output.

use chrono::Utc;
use md5::{Digest, Md5};
use p9x_core::{
    AppPaths, ChatMessage, FailureReason, IsolatedCommandSpec, IsolationMode, LlmClient, P9xError,
    P9xResult, ProcessGroupSampler, ProcessTreeGuard, StageMetricRecord, StageOutcome, TtsClient,
    TtsSynthesizeRequest, WorkerRuntime, WorkerStage, apply_worker_thread_env, atomic_write_json,
    dir_size_bytes, global_resource_budget, resolve_ffmpeg_bin, run_isolated_command,
    terminate_process_group,
};
use rand::rngs::StdRng;
use rand::seq::SliceRandom;
use rand::{Rng, SeedableRng};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use tokio::io::AsyncWriteExt;
use tokio::process::Command;

pub const STORY_WIDTH: u32 = 1080;
pub const STORY_HEIGHT: u32 = 1920;
pub const STORY_FPS: u32 = 30;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StoryItem {
    pub id: String,
    pub game: String,
    pub title: String,
    pub hook: String,
    pub body: String,
    pub question: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StoryHistoryEntry {
    pub id: String,
    pub game: String,
    pub title: String,
    pub created_at: String,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

#[derive(Debug, Clone, Copy)]
pub struct StoryPalette {
    pub badge: &'static str,
    pub bg_top: [u8; 3],
    pub bg_bot: [u8; 3],
    pub accent: [u8; 3],
    pub highlight: [u8; 3],
    pub grid: [u8; 3],
    pub tags: &'static [&'static str],
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SubtitleWord {
    pub text: String,
    pub start: f64,
    pub end: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SubtitleChunk {
    pub words: Vec<SubtitleWord>,
    pub start: f64,
    pub end: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StoryRenderResult {
    pub ok: bool,
    pub id: String,
    pub game: String,
    pub title: String,
    pub question: String,
    pub caption: String,
    pub hashtags: Vec<String>,
    pub video_path: String,
    pub duration: f64,
}

pub fn palette_for_game(game: &str) -> StoryPalette {
    match game.trim().to_lowercase().as_str() {
        "gta" => StoryPalette {
            badge: "SECRETO GTA",
            bg_top: [14, 8, 28],
            bg_bot: [28, 14, 8],
            accent: [255, 168, 38],
            highlight: [255, 224, 71],
            grid: [85, 45, 20],
            tags: &["#gta5", "#misteriosgta", "#curiosidadesgamer", "#gaming"],
        },
        "minecraft" => StoryPalette {
            badge: "HISTORIA MINECRAFT",
            bg_top: [6, 20, 16],
            bg_bot: [10, 12, 26],
            accent: [46, 232, 138],
            highlight: [130, 255, 190],
            grid: [18, 72, 50],
            tags: &[
                "#minecraft",
                "#misteriosminecraft",
                "#curiosidadesgamer",
                "#gaming",
            ],
        },
        _ => StoryPalette {
            badge: "MISTERIO ROBLOX",
            bg_top: [12, 6, 24],
            bg_bot: [32, 6, 18],
            accent: [255, 56, 96],
            highlight: [0, 240, 255],
            grid: [90, 22, 55],
            tags: &["#roblox", "#misteriosroblox", "#curiosidadesgamer", "#gaming"],
        },
    }
}

pub fn curated_story_bank() -> Vec<StoryItem> {
    vec![
        StoryItem {
            id: "rbx_john_doe_2017".into(),
            game: "roblox".into(),
            title: "El día que Roblox casi colapsa por John Doe".into(),
            hook: "El 18 de marzo de 2017 millones de jugadores tuvieron miedo de abrir Roblox.".into(),
            body: "Todo empezó con un rumor: la cuenta de prueba John Doe, creada en 2005 por los propios fundadores, iba a hackear el juego entero. Miles de cuentas se vaciaron por pánico y el tráfico rompió récords. Al final era solo una cuenta interna sin uso, pero quedó como el mito más famoso de Roblox.".into(),
            question: "¿Tú estabas jugando Roblox ese día o ni lo conocías?".into(),
        },
        StoryItem {
            id: "gta_monte_gordo".into(),
            game: "gta".into(),
            title: "El fantasma real que solo aparece a las 11 PM en GTA 5".into(),
            hook: "Si subes al Monte Gordo en GTA 5 a las once de la noche, verás algo que no debería estar ahí.".into(),
            body: "Sobre una roca aparece la silueta de Jolene Cranley-Evans mirando al vacío. Si te acercas desaparece, pero deja escrita una palabra en la piedra: Jock, el nombre de su esposo y candidato político. Rockstar confirmó así un crimen oculto dentro del juego que casi ningún jugador resolvió completo.".into(),
            question: "¿Alguna vez fuiste a buscar este fantasma en GTA 5?".into(),
        },
        StoryItem {
            id: "mc_disco_11".into(),
            game: "minecraft".into(),
            title: "El mensaje escondido dentro del Disco 11 de Minecraft".into(),
            hook: "El Disco 11 de Minecraft dura exactamente un minuto con once segundos y guarda un secreto inquietante.".into(),
            body: "Si pasas su audio por un espectrograma, al final aparecen dibujados la cara de Steve y los números 12418. En realidad es la firma del compositor C418, pero la grabación de pasos corriendo y respiración agitada creó una de las teorías más oscuras de toda la comunidad.".into(),
            question: "¿Cuál es el sonido más raro que has escuchado en una cueva de Minecraft?".into(),
        },
        StoryItem {
            id: "rbx_1x1x1x1".into(),
            game: "roblox".into(),
            title: "La verdad detrás del hacker 1x1x1x1 en Roblox".into(),
            hook: "Durante años los jugadores de Roblox juraron que 1x1x1x1 era un hacker capaz de borrar el servidor.".into(),
            body: "La historia nació en los foros oficiales y muchos afirmaban haberlo visto en partidas privadas. Tiempo después Shedletsky, ex director creativo de Roblox, confesó la verdad: la cuenta la creó él mismo para probar errores de seguridad y alimentar el misterio entre los jugadores.".into(),
            question: "¿Creías que 1x1x1x1 era un hacker real o ya sabías la verdad?".into(),
        },
        StoryItem {
            id: "gta_infinito_8".into(),
            game: "gta".into(),
            title: "El misterio sin resolver del Infinito 8 en GTA 5".into(),
            hook: "En el desierto de GTA 5 hay mensajes pintados en las paredes que pocos jugadores se detuvieron a leer.".into(),
            body: "Todos hablan del número ocho y de ocho víctimas escondidas. Si sigues las pistas desde la casa quemada hasta una celda en la prisión y luego buceas al norte del mapa, encuentras los ocho restos en el fondo del mar. Es uno de los secretos más oscuros que diseñó Rockstar.".into(),
            question: "¿Conocías el caso del Infinito 8 o te acabas de enterar?".into(),
        },
        StoryItem {
            id: "mc_far_lands".into(),
            game: "minecraft".into(),
            title: "El muro imposible al final del mundo de Minecraft".into(),
            hook: "En las versiones antiguas de Minecraft, si caminabas doce millones de bloques, el mundo se rompía por completo.".into(),
            body: "El terreno dejaba de generarse normal y se levantaban murallas gigantes llenas de cuevas infinitas llamadas las Far Lands. No era un bioma secreto, sino un fallo matemático del generador de ruido. Un jugador real caminó durante años en directo solo para llegar hasta ellas.".into(),
            question: "¿Sabías que existían las Far Lands antes del borde actual?".into(),
        },
        StoryItem {
            id: "rbx_guest_666".into(),
            game: "roblox".into(),
            title: "Por qué Roblox eliminó a los Guests y nació Guest 666".into(),
            hook: "Antes podías jugar Roblox sin crear cuenta, pero una leyenda oscura se adueñó de esos perfiles.".into(),
            body: "Los jugadores sin registro aparecían como Guests con un número al final. La comunidad inventó que Guest 666 tenía permisos de administrador y podía entrar a cualquier servidor para expulsar a todos. En 2017 Roblox eliminó el sistema de invitados, pero el mito jamás murió.".into(),
            question: "¿Llegaste a jugar como Guest en Roblox o eres de la nueva generación?".into(),
        },
        StoryItem {
            id: "gta_ciudad_bajo_mapa".into(),
            game: "gta".into(),
            title: "La ciudad secreta escondida en el cielo de GTA San Andreas".into(),
            hook: "En GTA San Andreas existe un pedazo entero de Liberty City flotando en el cielo fuera del mapa.".into(),
            body: "Rockstar solo lo construyó para una misión corta en la nieve, pero nunca lo borró del mundo. Con un truco de jetpack dentro de un gimnasio podías atravesar el techo y volar hasta esa ciudad oculta, aunque casi todo el suelo era falso y caías al vacío.".into(),
            question: "¿Alguna vez intentaste llegar a Liberty City en GTA San Andreas?".into(),
        },
        StoryItem {
            id: "mc_herobrine_origen".into(),
            game: "minecraft".into(),
            title: "Cómo una imagen editada creó al personaje más temido de Minecraft".into(),
            hook: "Herobrine nunca existió en el código de Minecraft, pero asustó a millones durante más de diez años.".into(),
            body: "Todo nació en 2010 con una captura borrosa de un Steve con ojos blancos en la niebla. El rumor creció tanto que Mojang empezó a escribir en cada actualización: Herobrine eliminado, solo para bromear con la comunidad y mantener viva la leyenda.".into(),
            question: "¿De pequeño creíste que Herobrine podía aparecer en tu mundo?".into(),
        },
        StoryItem {
            id: "rbx_doors_codigo".into(),
            game: "roblox".into(),
            title: "El detalle en Roblox Doors que te salva de Figure sin correr".into(),
            hook: "La mayoría de jugadores muere en la biblioteca de Roblox Doors por cometer un solo error.".into(),
            body: "Figure es completamente ciego y solo reacciona al sonido y al ritmo cardíaco dentro de los armarios. Si te agachas desde el primer segundo y escuchas el sonido brillante de los libros, puedes pasar a centímetros de él sin que te detecte ni una sola vez.".into(),
            question: "¿Hasta qué puerta has logrado llegar en Roblox Doors?".into(),
        },
        StoryItem {
            id: "gta_monte_chiliad".into(),
            game: "gta".into(),
            title: "El mural del Monte Chiliad que volvió locos a los fans de GTA 5".into(),
            hook: "Durante más de diez años millones de jugadores intentaron descifrar el mural del Monte Chiliad en GTA 5.".into(),
            body: "El dibujo mostraba un ovni, un huevo y un jetpack escondidos dentro de la montaña. Al completar el juego al cien por ciento, a las tres de la mañana con lluvia aparece un ovni real sobre la cima, pero el resto era un adelanto de un DLC cancelado que terminó en GTA Online.".into(),
            question: "¿Crees que GTA 6 traerá un misterio más grande que el Monte Chiliad?".into(),
        },
        StoryItem {
            id: "mc_warden_ciego".into(),
            game: "minecraft".into(),
            title: "Por qué el Warden de Minecraft no está hecho para ser derrotado".into(),
            hook: "El Warden tiene más vida que el Dragón del End y el Wither juntos, y hay una razón detrás.".into(),
            body: "Mojang diseñó las Ciudades Antiguas como un nivel de terror puro. El Warden no te da ningún botín valioso al morir porque el objetivo nunca fue pelear contra él, sino moverte en silencio usando lana para que sus sensores de vibración no te escuchen.".into(),
            question: "¿Alguna vez derrotaste al Warden en supervivencia o prefieres evitarlo?".into(),
        },
    ]
}

pub fn load_story_history(history_path: &Path) -> Vec<StoryHistoryEntry> {
    let Ok(raw) = std::fs::read_to_string(history_path) else {
        return Vec::new();
    };
    serde_json::from_str::<Vec<StoryHistoryEntry>>(&raw).unwrap_or_default()
}

pub fn save_story_history(history_path: &Path, entries: &[StoryHistoryEntry]) -> P9xResult<()> {
    let slice = if entries.len() > 80 {
        &entries[entries.len() - 80..]
    } else {
        entries
    };
    atomic_write_json(history_path, &slice, None)
}

pub async fn generate_llm_story(llm: &LlmClient, used_titles: &[String]) -> Option<StoryItem> {
    let games = ["roblox", "gta", "minecraft"];
    let game = *games.choose(&mut rand::thread_rng())?;
    let game_label = match game {
        "roblox" => "Roblox",
        "gta" => "GTA 5 / GTA San Andreas",
        _ => "Minecraft",
    };
    let avoid: String = used_titles
        .iter()
        .rev()
        .take(12)
        .cloned()
        .collect::<Vec<_>>()
        .join(", ");

    let prompt = format!(
        "Escribe un guion corto para TikTok en español neutro sobre un misterio real, curiosidad o secreto poco conocido de {game_label}. \
         Evita repetir estos temas: {avoid}. \
         Responde SOLO con JSON válido con las claves: title (max 65 chars), hook (1 frase impactante de 10-18 palabras), \
         body (2 o 3 frases claras, 40-55 palabras, sin relleno), question (1 pregunta corta para generar comentarios, sin pedir seguidores ni likes)."
    );

    let raw = llm
        .chat(
            vec![
                ChatMessage::system(
                    "Eres guionista viral de TikTok gaming. Respondes solo JSON limpio.",
                ),
                ChatMessage::user(prompt),
            ],
            None,
            0.85,
            350,
        )
        .await
        .ok()?;

    let s = raw.find('{')?;
    let e = raw.rfind('}')?;
    if e <= s {
        return None;
    }
    let parsed: serde_json::Value = serde_json::from_str(&raw[s..=e]).ok()?;
    let title: String = parsed
        .get("title")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .chars()
        .take(75)
        .collect();
    let hook = parsed
        .get("hook")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    let body = parsed
        .get("body")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    let question = parsed
        .get("question")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();

    if title.len() < 10 || hook.len() < 20 || body.len() < 60 || question.len() < 10 {
        return None;
    }
    let mut hasher = Md5::new();
    hasher.update(title.as_bytes());
    let digest = hex::encode(hasher.finalize());
    let sid = format!("ai_{game}_{}", &digest[..8]);
    Some(StoryItem {
        id: sid,
        game: game.to_string(),
        title,
        hook,
        body,
        question,
    })
}

pub async fn pick_story(
    history_path: &Path,
    llm: &LlmClient,
    preferred_game: &str,
) -> StoryItem {
    let history = load_story_history(history_path);
    let used_ids: HashSet<String> = history.iter().map(|h| h.id.clone()).collect();
    let used_titles: Vec<String> = history.iter().map(|h| h.title.clone()).collect();
    let pref = preferred_game.trim().to_lowercase();

    let bank = curated_story_bank();
    let candidates: Vec<StoryItem> = bank
        .iter()
        .filter(|s| !used_ids.contains(&s.id) && (pref.is_empty() || s.game == pref))
        .cloned()
        .collect();

    if !candidates.is_empty() {
        let mut rng = rand::thread_rng();
        return candidates.choose(&mut rng).cloned().unwrap();
    }

    if let Some(ai_story) = generate_llm_story(llm, &used_titles).await {
        return ai_story;
    }

    let pool: Vec<StoryItem> = bank
        .iter()
        .filter(|s| pref.is_empty() || s.game == pref)
        .cloned()
        .collect();
    let mut rng = rand::thread_rng();
    pool.choose(&mut rng)
        .or_else(|| bank.first())
        .cloned()
        .unwrap()
}

pub fn build_subtitle_chunks(
    full_text: &str,
    duration: f64,
    word_timings: &[SubtitleWord],
) -> Vec<SubtitleChunk> {
    let words: Vec<SubtitleWord> = if word_timings.len() >= 4 {
        word_timings
            .iter()
            .filter(|w| !w.text.trim().is_empty())
            .map(|w| SubtitleWord {
                text: w.text.trim().to_string(),
                start: w.start.max(0.0),
                end: w.end.max(w.start + 0.08),
            })
            .collect()
    } else {
        let raw_words: Vec<&str> = full_text.split_whitespace().collect();
        let step = ((duration - 0.3) / raw_words.len().max(1) as f64).max(0.18);
        raw_words
            .into_iter()
            .enumerate()
            .map(|(i, w)| {
                let st = i as f64 * step;
                SubtitleWord {
                    text: w.to_string(),
                    start: st,
                    end: (st + step).min(duration),
                }
            })
            .collect()
    };

    let mut chunks = Vec::new();
    let mut i = 0;
    while i < words.len() {
        let mut take = 3.min(words.len() - i);
        if take == 3 {
            let total_chars: usize = words[i..i + 3].iter().map(|w| w.text.len()).sum();
            if total_chars > 20 {
                take = 2;
            }
        }
        let grp = words[i..i + take].to_vec();
        let start = grp.first().map(|w| w.start).unwrap_or(0.0);
        let end = grp.last().map(|w| w.end).unwrap_or(start + 0.3);
        chunks.push(SubtitleChunk {
            words: grp,
            start,
            end,
        });
        i += take;
    }
    chunks
}

pub fn build_story_audio_mix_filtergraph(total_dur: f64) -> String {
    let fade_out = (total_dur - 1.2).max(1.0);
    format!(
        "[1:a]aformat=sample_rates=44100:channel_layouts=stereo,volume=1.15[v];\
         [2:a]aformat=sample_rates=44100:channel_layouts=stereo,volume=0.14,afade=t=in:d=0.6,afade=t=out:st={fade_out:.2}:d=1.2[m];\
         [v][m]amix=inputs=2:duration=first:dropout_transition=2,loudnorm=I=-15:TP=-1.5:LRA=11[aout]"
    )
}

fn pick_music_track(music_dir: &Path) -> Option<PathBuf> {
    let preferred = [
        "URBAN_Fired_Up_Phonk.mp3",
        "mwmohwgi_Step_Back_-_1nonly.mp3",
        "EDM_Freakshow_Bounce.mp3",
        "DEMBOW_Alerta_Viral.mp3",
    ];
    for name in preferred {
        let p = music_dir.join(name);
        if p.exists() {
            return Some(p);
        }
    }
    let entries = std::fs::read_dir(music_dir).ok()?;
    let mut tracks: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().and_then(|s| s.to_str()) == Some("mp3"))
        .collect();
    tracks.sort();
    let mut rng = rand::thread_rng();
    tracks.choose(&mut rng).cloned()
}

fn make_base_gradient(top: [u8; 3], bot: [u8; 3]) -> Vec<u8> {
    let w = STORY_WIDTH as usize;
    let h = STORY_HEIGHT as usize;
    let mut buf = vec![0_u8; w * h * 3];
    let cx = w as f32 * 0.5;
    let cy = h as f32 * 0.48;
    let rx = w as f32 * 0.72;
    let ry = h as f32 * 0.62;

    for y in 0..h {
        let fy = y as f32 / (h - 1) as f32;
        let r0 = top[0] as f32 * (1.0 - fy) + bot[0] as f32 * fy;
        let g0 = top[1] as f32 * (1.0 - fy) + bot[1] as f32 * fy;
        let b0 = top[2] as f32 * (1.0 - fy) + bot[2] as f32 * fy;
        let dy = (y as f32 - cy) / ry;
        let dy2 = dy * dy;
        let row_off = y * w * 3;
        for x in 0..w {
            let dx = (x as f32 - cx) / rx;
            let dist = (dx * dx + dy2).sqrt();
            let vig = (1.0 - 0.55 * dist * dist).clamp(0.35, 1.0);
            let idx = row_off + x * 3;
            buf[idx] = (r0 * vig) as u8;
            buf[idx + 1] = (g0 * vig) as u8;
            buf[idx + 2] = (b0 * vig) as u8;
        }
    }
    buf
}

fn fill_rect(buf: &mut [u8], x0: i32, y0: i32, x1: i32, y1: i32, col: [u8; 3]) {
    let w = STORY_WIDTH as i32;
    let h = STORY_HEIGHT as i32;
    let cx0 = x0.clamp(0, w);
    let cx1 = x1.clamp(0, w);
    let cy0 = y0.clamp(0, h);
    let cy1 = y1.clamp(0, h);
    for y in cy0..cy1 {
        let row = (y as usize) * (STORY_WIDTH as usize) * 3;
        for x in cx0..cx1 {
            let i = row + (x as usize) * 3;
            buf[i] = col[0];
            buf[i + 1] = col[1];
            buf[i + 2] = col[2];
        }
    }
}

/// Render a complete 1080x1920 @ 30fps TikTok Story MP4 with TTS narration, procedural visuals,
/// ASS subtitles burned in, BGM ducking, and history persistence.
pub async fn render_story_video(
    paths: &AppPaths,
    tts: &TtsClient,
    story: &StoryItem,
    out_mp4: &Path,
) -> P9xResult<StoryRenderResult> {
    let palette = palette_for_game(&story.game);
    let full_narration = format!("{} {} {}", story.hook, story.body, story.question);

    let tmpdir = std::env::temp_dir().join(format!("p9x_ttstory_{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&tmpdir)?;

    let voice_wav = tmpdir.join("voice.wav");
    let voices = ["qwen3:ryan", "qwen3:aiden:joy", "qwen3:vivian:joy"];
    let chosen_voice = {
        let mut rng = rand::thread_rng();
        *voices.choose(&mut rng).unwrap_or(&"qwen3:ryan")
    };
    let tts_bytes = tts
        .synthesize(&TtsSynthesizeRequest {
            text: full_narration.clone(),
            voice: Some(chosen_voice.to_string()),
            speed: Some(1.04),
            instruct: None,
            lang: Some("es".to_string()),
            ..Default::default()
        })
        .await?;
    std::fs::write(&voice_wav, &tts_bytes)?;

    let voice_dur = crate::clip_dub_sfx::ffprobe_duration(&voice_wav).await;
    if voice_dur <= 1.0 {
        let _ = std::fs::remove_dir_all(&tmpdir);
        return Err(P9xError::ServiceUnavailable(
            "TTS devolvió un audio inválido para la historia.".into(),
        ));
    }

    let total_dur = (voice_dur + 0.8).max(12.0);
    let total_frames = (total_dur * STORY_FPS as f64).ceil() as u32;
    let chunks = build_subtitle_chunks(&full_narration, voice_dur, &[]);

    // Build ASS subtitles for crisp TikTok-style text overlay burned by FFmpeg
    let ass_path = tmpdir.join("story_subs.ass");
    let segs: Vec<crate::clip_dub_sfx::TranscriptSegment> = chunks
        .iter()
        .map(|c| crate::clip_dub_sfx::TranscriptSegment {
            start: c.start,
            end: c.end,
            text: c
                .words
                .iter()
                .map(|w| w.text.as_str())
                .collect::<Vec<_>>()
                .join(" "),
            orig_text: None,
            en_hint: None,
        })
        .collect();
    let ass_content = crate::clip_dub_sfx::build_dynamic_ass(&segs, STORY_WIDTH, STORY_HEIGHT);
    std::fs::write(&ass_path, ass_content)?;

    let raw_video = tmpdir.join("video_only.mp4");
    let use_vaapi = Path::new("/dev/dri/renderD128").exists();
    let ass_esc = ass_path
        .to_string_lossy()
        .replace('\\', "\\\\")
        .replace(':', "\\:");

    let mut ff_args = vec![
        "-y".to_string(),
        "-v".to_string(),
        "error".to_string(),
        "-f".to_string(),
        "rawvideo".to_string(),
        "-vcodec".to_string(),
        "rawvideo".to_string(),
        "-pix_fmt".to_string(),
        "rgb24".to_string(),
        "-s".to_string(),
        format!("{STORY_WIDTH}x{STORY_HEIGHT}"),
        "-r".to_string(),
        STORY_FPS.to_string(),
        "-i".to_string(),
        "pipe:0".to_string(),
    ];

    if use_vaapi {
        ff_args.extend([
            "-vaapi_device".to_string(),
            "/dev/dri/renderD128".to_string(),
            "-vf".to_string(),
            format!("ass='{ass_esc}',format=nv12,hwupload"),
            "-c:v".to_string(),
            "h264_vaapi".to_string(),
            "-b:v".to_string(),
            "4500k".to_string(),
            "-maxrate".to_string(),
            "5500k".to_string(),
        ]);
    } else {
        ff_args.extend([
            "-vf".to_string(),
            format!("ass='{ass_esc}'"),
            "-c:v".to_string(),
            "libx264".to_string(),
            "-preset".to_string(),
            "veryfast".to_string(),
            "-crf".to_string(),
            "20".to_string(),
            "-pix_fmt".to_string(),
            "yuv420p".to_string(),
        ]);
    }
    let _heavy_permit = global_resource_budget().acquire_heavy_render().await?;
    let queue_wait_ms = _heavy_permit.queue_wait_ms;
    let render_started = std::time::Instant::now();
    let ffmpeg_bin = resolve_ffmpeg_bin()?;
    let threads_arg = global_resource_budget()
        .config()
        .worker_threads_limit
        .to_string();
    ff_args.extend([
        "-threads".to_string(),
        threads_arg,
        "-r".to_string(),
        STORY_FPS.to_string(),
        "-g".to_string(),
        (STORY_FPS * 2).to_string(),
        raw_video.to_string_lossy().to_string(),
    ]);

    let mut ff_cmd = Command::new(&ffmpeg_bin);
    ff_cmd
        .kill_on_drop(true)
        .args(&ff_args)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    apply_worker_thread_env(
        &mut ff_cmd,
        global_resource_budget().config().worker_threads_limit,
    );
    #[cfg(unix)]
    ff_cmd.process_group(0);

    let mut child = ff_cmd
        .spawn()
        .map_err(|e| P9xError::Internal(format!("ffmpeg story spawn failed: {e}")))?;
    let child_pid = child.id();
    let story_sampler = child_pid.map(ProcessGroupSampler::start);
    let mut story_pg_guard = ProcessTreeGuard::new(child_pid, None)
        .with_cancel_metric(
            global_resource_budget().clone(),
            WorkerStage::Render,
            "story.ffmpeg_rawvideo".into(),
            render_started,
            queue_wait_ms,
            IsolationMode::ProcessGroup,
        )
        .with_cancel_runtime(WorkerRuntime::Ffmpeg);
    if let Some(ref s) = story_sampler {
        story_pg_guard = story_pg_guard.with_cancel_sampler(s.state());
    }
    let media_duration_ms = (total_dur > 0.0).then_some((total_dur * 1000.0).round() as u64);

    let mut stdin = child
        .stdin
        .take()
        .ok_or_else(|| P9xError::Internal("ffmpeg stdin unavailable".into()))?;

    let base_bg = make_base_gradient(palette.bg_top, palette.bg_bot);
    let mut seed_hash = Md5::new();
    seed_hash.update(story.id.as_bytes());
    let d = seed_hash.finalize();
    let seed = u64::from_le_bytes([d[0], d[1], d[2], d[3], d[4], d[5], d[6], d[7]]);
    let mut prng = StdRng::seed_from_u64(seed);
    let particles: Vec<(f64, f64, f64, i32)> = (0..42)
        .map(|_| {
            (
                prng.gen_range(0.0..STORY_WIDTH as f64),
                prng.gen_range(0.0..STORY_HEIGHT as f64),
                prng.gen_range(18.0..65.0),
                prng.gen_range(3..9),
            )
        })
        .collect();

    let mut frame_buf = vec![0_u8; base_bg.len()];
    for f in 0..total_frames {
        let t = f as f64 / STORY_FPS as f64;
        let progress = (t / total_dur).clamp(0.0, 1.0);
        frame_buf.copy_from_slice(&base_bg);

        // Perspective grid at bottom
        let offset_y = ((t * 48.0) as i32) % 90;
        let mut gy = 1180 + offset_y;
        while gy < STORY_HEIGHT as i32 {
            fill_rect(&mut frame_buf, 0, gy, STORY_WIDTH as i32, gy + 2, palette.grid);
            gy += 90;
        }
        let mut gx = 0_i32;
        while gx < STORY_WIDTH as i32 {
            fill_rect(&mut frame_buf, gx, 1180, gx + 1, STORY_HEIGHT as i32, palette.grid);
            gx += 135;
        }

        // Floating luminous particles
        for (idx, &(px, py, speed, sz)) in particles.iter().enumerate() {
            let cy = (py - t * speed).rem_euclid(STORY_HEIGHT as f64) as i32;
            let cx = (px + (t * 1.3 + idx as f64).sin() * 18.0).rem_euclid(STORY_WIDTH as f64) as i32;
            let col = if idx % 3 == 0 {
                palette.highlight
            } else {
                palette.accent
            };
            fill_rect(&mut frame_buf, cx - sz, cy - sz, cx + sz, cy + sz, col);
        }

        // Top accent bar
        fill_rect(&mut frame_buf, 48, 195, STORY_WIDTH as i32 - 48, 199, palette.accent);

        // Animated audio waveform bars
        let bars = 26_i32;
        let bar_w = 14_i32;
        let bar_gap = 12_i32;
        let total_bars_w = bars * bar_w + (bars - 1) * bar_gap;
        let bx_start = (STORY_WIDTH as i32 - total_bars_w) / 2;
        let base_bar_y = 1495_i32;
        for b in 0..bars {
            let wave = (t * 7.5 + b as f64 * 0.45).sin().abs()
                * (t * 3.1 - b as f64 * 0.25).cos().abs();
            let bh = (16.0 + wave * if t < voice_dur { 95.0 } else { 22.0 }) as i32;
            let bx = bx_start + b * (bar_w + bar_gap);
            let col = if b % 2 == 0 {
                palette.highlight
            } else {
                palette.accent
            };
            fill_rect(&mut frame_buf, bx, base_bar_y - bh, bx + bar_w, base_bar_y + bh / 3, col);
        }

        // Progress bar
        let (bx0, bx1, by0) = (90, STORY_WIDTH as i32 - 90, 1580);
        fill_rect(&mut frame_buf, bx0, by0, bx1, by0 + 12, [45, 45, 60]);
        let fill_x = bx0 + ((bx1 - bx0) as f64 * progress) as i32;
        fill_rect(&mut frame_buf, bx0, by0, fill_x.max(bx0 + 12), by0 + 12, palette.highlight);

        if stdin.write_all(&frame_buf).await.is_err() {
            break;
        }
    }
    drop(stdin);
    let status = match tokio::time::timeout(std::time::Duration::from_secs(300), child.wait()).await
    {
        Ok(Ok(s)) => {
            if let Some(pid) = child_pid {
                terminate_process_group(pid, None);
            }
            story_pg_guard.disarm();
            s
        }
        Ok(Err(e)) => {
            let _ = story_sampler.map(ProcessGroupSampler::finish);
            story_pg_guard.terminate_now();
            let _ = std::fs::remove_dir_all(&tmpdir);
            return Err(P9xError::Internal(format!("ffmpeg story wait failed: {e}")));
        }
        Err(_) => {
            let sampled = story_sampler
                .map(ProcessGroupSampler::finish)
                .unwrap_or_default();
            story_pg_guard.terminate_now();
            let _ = tokio::time::timeout(std::time::Duration::from_secs(2), child.wait()).await;
            let duration_ms = render_started.elapsed().as_millis() as u64;
            global_resource_budget().record_metric(StageMetricRecord {
                timestamp: Utc::now().to_rfc3339(),
                stage: WorkerStage::Render,
                runtime: WorkerRuntime::Ffmpeg,
                job_name: "story.ffmpeg_rawvideo".into(),
                duration_ms,
                queue_wait_ms,
                time_to_first_output_ms: None,
                external_wait_ms: 0,
                cpu_user_ms: sampled.cpu_user_ms,
                cpu_sys_ms: sampled.cpu_sys_ms,
                peak_rss_kb: sampled.peak_rss_kb,
                peak_pss_kb: sampled.peak_pss_kb,
                temp_bytes: dir_size_bytes(&tmpdir),
                media_duration_ms,
                rtf: StageMetricRecord::compute_rtf(duration_ms, media_duration_ms),
                exit_code: None,
                outcome: StageOutcome::Timeout,
                failure_reason: FailureReason::Timeout,
                isolation_mode: IsolationMode::ProcessGroup,
                reason: Some("timeout_300s".into()),
            });
            let _ = std::fs::remove_dir_all(&tmpdir);
            return Err(P9xError::Internal("ffmpeg story render timeout (300s)".into()));
        }
    };
    let sampled = story_sampler
        .map(ProcessGroupSampler::finish)
        .unwrap_or_default();
    let duration_ms = render_started.elapsed().as_millis() as u64;
    global_resource_budget().record_metric(StageMetricRecord {
        timestamp: Utc::now().to_rfc3339(),
        stage: WorkerStage::Render,
        runtime: WorkerRuntime::Ffmpeg,
        job_name: "story.ffmpeg_rawvideo".into(),
        duration_ms,
        queue_wait_ms,
        time_to_first_output_ms: None,
        external_wait_ms: 0,
        cpu_user_ms: sampled.cpu_user_ms,
        cpu_sys_ms: sampled.cpu_sys_ms,
        peak_rss_kb: sampled.peak_rss_kb,
        peak_pss_kb: sampled.peak_pss_kb,
        temp_bytes: dir_size_bytes(&tmpdir),
        media_duration_ms,
        rtf: StageMetricRecord::compute_rtf(duration_ms, media_duration_ms),
        exit_code: status.code(),
        outcome: if status.success() {
            StageOutcome::Ok
        } else {
            StageOutcome::Failed
        },
        failure_reason: if status.success() {
            FailureReason::Completed
        } else {
            FailureReason::NonzeroExit
        },
        isolation_mode: IsolationMode::ProcessGroup,
        reason: if status.success() {
            None
        } else {
            Some(format!("exit_{:?}", status.code()))
        },
    });
    if !status.success() || !raw_video.exists() {
        let _ = std::fs::remove_dir_all(&tmpdir);
        return Err(P9xError::Internal(
            "FFmpeg falló renderizando video base de historia.".into(),
        ));
    }

    if let Some(parent) = out_mp4.parent() {
        std::fs::create_dir_all(parent)?;
    }

    let music_path = pick_music_track(&paths.dance_music_dir);
    let mix_args = if let Some(ref mp) = music_path {
        vec![
            "-y".to_string(),
            "-v".to_string(),
            "error".to_string(),
            "-i".to_string(),
            raw_video.to_string_lossy().to_string(),
            "-i".to_string(),
            voice_wav.to_string_lossy().to_string(),
            "-stream_loop".to_string(),
            "-1".to_string(),
            "-i".to_string(),
            mp.to_string_lossy().to_string(),
            "-filter_complex".to_string(),
            build_story_audio_mix_filtergraph(total_dur),
            "-map".to_string(),
            "0:v:0".to_string(),
            "-map".to_string(),
            "[aout]".to_string(),
            "-c:v".to_string(),
            "copy".to_string(),
            "-c:a".to_string(),
            "aac".to_string(),
            "-b:a".to_string(),
            "160k".to_string(),
            "-ar".to_string(),
            "44100".to_string(),
            "-ac".to_string(),
            "2".to_string(),
            "-shortest".to_string(),
            "-map_metadata".to_string(),
            "-1".to_string(),
            "-map_chapters".to_string(),
            "-1".to_string(),
            "-movflags".to_string(),
            "+faststart".to_string(),
            out_mp4.to_string_lossy().to_string(),
        ]
    } else {
        vec![
            "-y".to_string(),
            "-v".to_string(),
            "error".to_string(),
            "-i".to_string(),
            raw_video.to_string_lossy().to_string(),
            "-i".to_string(),
            voice_wav.to_string_lossy().to_string(),
            "-map".to_string(),
            "0:v:0".to_string(),
            "-map".to_string(),
            "1:a:0".to_string(),
            "-c:v".to_string(),
            "copy".to_string(),
            "-c:a".to_string(),
            "aac".to_string(),
            "-b:a".to_string(),
            "160k".to_string(),
            "-ar".to_string(),
            "44100".to_string(),
            "-ac".to_string(),
            "2".to_string(),
            "-shortest".to_string(),
            "-map_metadata".to_string(),
            "-1".to_string(),
            "-map_chapters".to_string(),
            "-1".to_string(),
            "-movflags".to_string(),
            "+faststart".to_string(),
            out_mp4.to_string_lossy().to_string(),
        ]
    };

    let mut mix_spec = IsolatedCommandSpec::new(
        &ffmpeg_bin,
        mix_args,
        WorkerStage::Render,
        "story.ffmpeg_mix",
        std::time::Duration::from_secs(180),
    );
    mix_spec.heavy_render = false;
    let mix_res = run_isolated_command(mix_spec)
        .await
        .map_err(|e| P9xError::Internal(format!("ffmpeg story mix failed: {e}")))?;
    let _ = std::fs::remove_dir_all(&tmpdir);
    if !mix_res.status.success() {
        return Err(P9xError::Internal(
            "FFmpeg falló mezclando audio de la historia.".into(),
        ));
    }

    let history_path = paths.data_dir.join("tiktok_stories_history.json");
    let mut history = load_story_history(&history_path);
    history.push(StoryHistoryEntry {
        id: story.id.clone(),
        game: story.game.clone(),
        title: story.title.clone(),
        created_at: Utc::now().format("%Y-%m-%dT%H:%M:%SZ").to_string(),
        extra: HashMap::new(),
    });
    let _ = save_story_history(&history_path, &history);

    let caption: String = format!("{} — {}", story.title, story.question)
        .trim()
        .chars()
        .take(175)
        .collect();

    Ok(StoryRenderResult {
        ok: true,
        id: story.id.clone(),
        game: story.game.clone(),
        title: story.title.clone(),
        question: story.question.clone(),
        caption,
        hashtags: palette.tags.iter().map(|s| (*s).to_string()).collect(),
        video_path: out_mp4.to_string_lossy().to_string(),
        duration: (total_dur * 10.0).round() / 10.0,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_story_bank_and_subtitle_chunks() {
        let bank = curated_story_bank();
        assert_eq!(bank.len(), 12);
        assert_eq!(palette_for_game("gta").badge, "SECRETO GTA");
        assert_eq!(palette_for_game("minecraft").badge, "HISTORIA MINECRAFT");
        assert_eq!(palette_for_game("roblox").badge, "MISTERIO ROBLOX");

        let chunks = build_subtitle_chunks("El misterio oculto de Minecraft en la cueva", 10.0, &[]);
        assert!(!chunks.is_empty());
        assert!(chunks[0].words.len() <= 3);

        let fg = build_story_audio_mix_filtergraph(25.0);
        assert!(fg.contains("loudnorm=I=-15"));
        assert!(fg.contains("afade=t=out:st=23.80"));
    }

    #[test]
    fn test_load_real_story_history_losslessly() {
        let path = PathBuf::from("/home/hades/Proyectos/Projecto-9x/data/tiktok_stories_history.json");
        if !path.exists() {
            return;
        }
        let entries = load_story_history(&path);
        assert!(!entries.is_empty());
        assert!(!entries[0].id.is_empty());
    }
}
