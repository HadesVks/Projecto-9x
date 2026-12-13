#!/usr/bin/env python3
"""
suspense_analyzer.py — Motor Multi-Señal de Suspenso, Arco Narrativo y Momentos Épicos (Projecto 9x)

Combina tres señales complementarias (con degradación elegante si alguna falta):
1. Curva de Drama Acústico (FFmpeg single-pass 8kHz PCM -> RMS, picos, silencios dramáticos, contrastes).
2. Dinámica de Ritmo y Escena (densidad de diálogo, cambios rápidos de turno, pausas de impacto, relleno muerto).
3. Puntuación Narrativa e Intriga (léxico dramático/épico multi-género + enriquecimiento opcional vía LLM local).

Soporta dos modos unificados:
- Mode A (`story_arc`): Novelas y series cronológicas de inicio a fin con continuidad (`prev_recap`),
  recorte de relleno muerto, pico clímax y corte exacto en el cliffhanger más potente.
- Mode B (`epic_moments`): Escaneo completo de cualquier video largo (películas, podcasts, anime, streams,
  entrevistas, gameplay o novelas) para extraer los Top N momentos no solapados ordenados por `suspense_score`.
"""
from __future__ import annotations

import array
import json
import math
import os
import re
import subprocess
import urllib.request
from pathlib import Path
from typing import Iterable

try:
    import numpy as np
except Exception:
    np = None  # type: ignore

VALID_MODES = ("story_arc", "epic_moments")
VALID_SUSPENSE_LEVELS = ("normal", "high", "extreme")
VALID_RENDER_ENGINES = ("hybrid_remotion", "ffmpeg_fast")
VALID_MOMENT_TYPES = (
    "climax",
    "twist",
    "confrontation",
    "revelation",
    "cliffhanger",
    "epic_peak",
)

DEFAULT_LLM_ENDPOINT = os.environ.get(
    "P9X_LLM_ENDPOINT", "http://127.0.0.1:11434/v1/chat/completions"
)

SILENCE_GAP_SEC = 0.35
DEFAULT_SPEED = 1.30
DEFAULT_CLIP_SEC = 66
DEFAULT_TEASER_SPEED = 1.23

# Categorized drama, intrigue, and universal epic-moment signals (ES + EN common terms)
_CATEGORY_PATTERNS: dict[str, tuple[float, re.Pattern[str]]] = {
    "revelation": (
        22.0,
        re.compile(
            r"\b(verdad|secreto|identidad|descubr\w*|confes\w*|prueba[s]?|evidencia|"
            r"testamento|adn|resultado[s]?|dueñ[oa]|presidente|jefa?|millonari[oa]|"
            r"billonari[oa]|hereder[oa]|hija|hijo|padre|madre|espos[oa]|"
            r"result[oó]\s+ser|nadie\s+sab[ií]a|en\s+realidad|quien\s+realmente|"
            r"secret|truth|revealed|billionaire|ceo|owner)\b",
            re.IGNORECASE,
        ),
    ),
    "twist": (
        24.0,
        re.compile(
            r"\b(traici[oó]n|traicion\w*|mentira[s]?|mentist\w*|enga[ñn]\w*|trampa|"
            r"complot|imposible|no\s+puede\s+ser|giro|inesperad[oa]|sorpresa|"
            r"nunca\s+imagin\w*|jam[aá]s\s+pens\w*|ocult\w*|fing\w*|doble\s+vida|"
            r"plot\s+twist|betray\w*|impossible|no\s+way)\b",
            re.IGNORECASE,
        ),
    ),
    "confrontation": (
        21.0,
        re.compile(
            r"\b(c[aá]llate|arrod[ií]lla\w*|ruegue|fuera\s+de\s+aqu[ií]|largo\s+de|"
            r"guardias|polic[ií]a|c[aá]rcel|despedid[oa]|divorci[oa]|venganza|"
            r"arrepentir[aá]s|pagar[aá]s|idiota|verg[üu]enza|rid[ií]culo|humill\w*|"
            r"qu[ií]tense\w*|qu[ií]tatelo|desnud[oa]|te\s+atreves|qui[eé]n\s+eres|"
            r"qui[eé]n\s+te\s+crees|ruina|quiebra|demand\w*|amenaz\w*|destruir\w*|"
            r"pelea|batalla|enfrent\w*|fired|guards|kneel|revenge)\b",
            re.IGNORECASE,
        ),
    ),
    "climax": (
        20.0,
        re.compile(
            r"\b(morir|muert[eo]|matar|sangre|dispar\w*|arma|hospital|cirug[ií]a|"
            r"emergencia|accidente|explosi[oó]n|fuego|peligro|salva\w*|escap\w*|"
            r"embaraz[oa]|millones|contrato|firma\w*|juicio|sentencia|final|"
            r"definitiv[oa]|decisi[oó]n|todo\s+o\s+nada)\b",
            re.IGNORECASE,
        ),
    ),
    "epic_peak": (
        22.0,
        re.compile(
            r"\b([eé]pic[oa]|incre[ií]ble|brutal|locura|hist[oó]ric[oa]|legendari[oa]|"
            r"r[eé]cord|clutch|victoria|campe[oó]n|golazo|knockout|ko|jefe\s+final|"
            r"transformaci[oó]n|poder\s+real|nivel\s+dios|insano|espectacular|"
            r"remontada|imparable|destroz[oó]|humill[oó]|insane|legendary|epic|clutch)\b",
            re.IGNORECASE,
        ),
    ),
    "cliffhanger": (
        16.0,
        re.compile(
            r"\b(espera|escucha|mira\s+esto|no\s+te\s+vayas|alto|detente|"
            r"qu[eé]\s+hiciste|qu[eé]\s+pas[oó]|qu[eé]\s+va\s+a\s+pasar|"
            r"d[oó]nde\s+est[aá]|por\s+qu[eé]|c[oó]mo\s+pudiste|ahora\s+ver[aá]s|"
            r"esto\s+no\s+termina|prep[aá]rate|wait|stop|what\s+did\s+you)\b",
            re.IGNORECASE,
        ),
    ),
}

POWER_WORD_RE = re.compile(
    r"\b(verdad|secreto|traici[oó]n|venganza|imposible|millonari[oa]|billonari[oa]|"
    r"presidente|dueñ[oa]|despedid[oa]|divorci[oa]|arrod[ií]lla\w*|guardias|"
    r"polic[ií]a|c[aá]rcel|muert[eo]|morir|embaraz[oa]|contrato|millones|"
    r"mentira|trampa|humill\w*|arrepentir[aá]s|pagar[aá]s|c[aá]llate|"
    r"[eé]pic[oa]|brutal|locura|legendari[oa]|victoria|clutch|r[eé]cord|"
    r"jam[aá]s|nunca|nadie|todo|final|peligro|sangre|secreto|prueba)\b",
    re.IGNORECASE,
)

_TRAILING_DANGLING_WORDS = {
    "el", "la", "los", "las", "un", "una", "unos", "unas", "de", "del", "al",
    "a", "en", "con", "por", "para", "sin", "que", "y", "o", "ni", "mi", "tu", "su",
}

_BANNED_BAIT_RE = re.compile(
    r"\b(s[ií]gueme|dale\s+like|comenta\s+(?:para|con|tu|abajo|qu[eé]|si|aqu[ií]|lo\s+que|esto)|"
    r"deja\s+tu\s+comentario|escribe\s+en\s+los\s+comentarios|dime\s+en\s+los\s+comentarios|"
    r"en\s+los\s+comentarios|1k|live|subscribe|follow\s+me|like\s+y\s+comparte)\b",
    re.IGNORECASE,
)

BOT_TELL_RE = re.compile(
    r"(%|tensi[oó]n|momento\s+[eé]pico|punto\s+de\s+quiebre|momento\s+decisivo|"
    r"\bantes\s*:|historia\s+completa\s+en\s+el\s+perfil|contin[uú]a\s+en\s+la\s+parte|"
    r"\bparte\s*\d+\s*/\s*\d+)",
    re.IGNORECASE,
)

_FALLBACK_HOOK_QUESTIONS = {
    "revelation": "¿Qué pasará cuando todos sepan la verdad?",
    "twist": "¿Quién estaba detrás de todo esto?",
    "confrontation": "¿Cómo va a responder después de esto?",
    "climax": "¿Cómo logrará salir de esta?",
    "epic_peak": "¿Te esperabas que pasara eso?",
    "cliffhanger": "¿Qué crees que va a hacer ahora?",
}

_FALLBACK_STORY_BEATS = {
    "revelation": "Una revelación inesperada cambia el rumbo de la escena.",
    "twist": "Un giro imprevisto deja sin palabras a todos los presentes.",
    "confrontation": "El conflicto estalla en un enfrentamiento directo sin vuelta atrás.",
    "climax": "La situación llega a su punto más crítico e irreversible.",
    "epic_peak": "Un instante decisivo cambia el ritmo de toda la escena.",
    "cliffhanger": "La escena queda suspendida justo antes de la decisión clave.",
}


def normalize_mode(val: str | None, default: str = "story_arc") -> str:
    raw = str(val or "").strip().lower()
    if raw in ("epic_moments", "epic", "moments", "viral_moments"):
        return "epic_moments"
    if raw in ("story_arc", "story", "arc", "cdrama", "cdrama_narrated", "novela"):
        return "story_arc"
    return default if default in VALID_MODES else "story_arc"


def normalize_suspense_level(val: str | None, default: str = "high") -> str:
    raw = str(val or "").strip().lower()
    if raw in VALID_SUSPENSE_LEVELS:
        return raw
    return default if default in VALID_SUSPENSE_LEVELS else "high"


def normalize_render_engine(val: str | None, default: str = "hybrid_remotion") -> str:
    raw = str(val or "").strip().lower()
    if raw in ("ffmpeg_fast", "ffmpeg", "fast"):
        return "ffmpeg_fast"
    if raw in ("hybrid_remotion", "remotion", "hybrid"):
        return "hybrid_remotion"
    return default if default in VALID_RENDER_ENGINES else "hybrid_remotion"


def normalize_moment_type(val: str | None, default: str = "climax") -> str:
    raw = str(val or "").strip().lower()
    if raw in VALID_MOMENT_TYPES:
        return raw
    if raw in ("betrayal", "plot_twist"):
        return "twist"
    if raw in ("humiliation", "argument", "fight"):
        return "confrontation"
    if raw in ("epic", "highlight", "peak"):
        return "epic_peak"
    return default if default in VALID_MOMENT_TYPES else "climax"


def extract_power_words(text: str) -> list[str]:
    """Devuelve palabras dramáticas/de impacto detectadas en un texto para resaltado visual."""
    if not text:
        return []
    seen = set()
    out = []
    for m in POWER_WORD_RE.finditer(text):
        w = m.group(0).strip()
        k = w.lower()
        if k not in seen:
            seen.add(k)
            out.append(w)
    return out


def clean_quote(raw_text: str, max_len: int = 86) -> str:
    """Limpia y recorta una cita de diálogo sin cortar palabras ni dejar artículos colgando."""
    quote = re.sub(r"\s+", " ", str(raw_text or "").strip())
    quote = re.sub(r"^[,.;:\-—\s]+", "", quote).strip()
    if len(quote) > max_len:
        cut = quote[:max_len]
        quote = (cut.rsplit(" ", 1)[0] if " " in cut else cut).rstrip(".,;:¿¡")
    words = quote.split()
    while len(words) > 3 and words[-1].lower().strip(".,;:!?¡¿") in _TRAILING_DANGLING_WORDS:
        words.pop()
    quote = " ".join(words).rstrip(".,;:¿¡-— ")
    if quote.startswith("¿") and not quote.endswith("?"):
        quote += "?"
    if quote.startswith("¡") and not quote.endswith("!"):
        quote += "!"
    return quote


def _clamp(val: float, lo: float, hi: float) -> float:
    return max(lo, min(hi, float(val)))


def analyze_audio_drama_curve(
    video_path: Path | str | None,
    total_dur: float = 0.0,
    bucket_sec: float = 1.0,
    timeout: int = 180,
) -> list[dict]:
    """
    Escaneo acústico single-pass con FFmpeg (8kHz mono PCM s16le) -> curva de drama segundo a segundo.
    Detecta confrontaciones (picos altos), silencios tensos repentinos, subidas musicales y reacciones.
    """
    if not video_path:
        return []
    vp = Path(video_path)
    if not vp.exists() or not vp.is_file():
        return []

    sample_rate = 8000
    bucket_sec = max(0.5, float(bucket_sec or 1.0))
    samples_per_bucket = max(1, int(round(sample_rate * bucket_sec)))
    bytes_per_bucket = samples_per_bucket * 2  # int16 = 2 bytes

    cmd = [
        "ffmpeg",
        "-hide_banner",
        "-v",
        "error",
        "-vn",
        "-i",
        str(vp),
        "-ac",
        "1",
        "-ar",
        str(sample_rate),
        "-f",
        "s16le",
        "-",
    ]

    rms_dbs: list[float] = []
    peak_dbs: list[float] = []
    proc = None
    try:
        proc = subprocess.Popen(
            cmd,
            stdout=subprocess.PIPE,
            stderr=subprocess.DEVNULL,
        )
        assert proc.stdout is not None
        # Read 16 buckets at a time to keep memory tiny even on 3-hour videos
        chunk_bytes = bytes_per_bucket * 16
        leftover = b""
        while True:
            raw = proc.stdout.read(chunk_bytes)
            if not raw:
                break
            buf = leftover + raw
            full_buckets = len(buf) // bytes_per_bucket
            consume = full_buckets * bytes_per_bucket
            leftover = buf[consume:]
            if full_buckets <= 0:
                continue

            if np is not None:
                arr = np.frombuffer(buf[:consume], dtype=np.int16).astype(np.float32) / 32768.0
                mat = arr.reshape((full_buckets, samples_per_bucket))
                rms = np.sqrt(np.mean(mat * mat, axis=1) + 1e-12)
                peak = np.max(np.abs(mat), axis=1) + 1e-12
                rms_b = 20.0 * np.log10(rms)
                peak_b = 20.0 * np.log10(peak)
                rms_dbs.extend(float(x) for x in rms_b)
                peak_dbs.extend(float(x) for x in peak_b)
            else:
                ints = array.array("h")
                ints.frombytes(buf[:consume])
                for b_i in range(full_buckets):
                    sl = ints[b_i * samples_per_bucket : (b_i + 1) * samples_per_bucket]
                    sq = 0.0
                    pk = 0.0
                    for v in sl:
                        fv = abs(v) / 32768.0
                        sq += fv * fv
                        if fv > pk:
                            pk = fv
                    rms_v = math.sqrt((sq / max(1, len(sl))) + 1e-12)
                    rms_dbs.append(20.0 * math.log10(rms_v))
                    peak_dbs.append(20.0 * math.log10(max(pk, 1e-6)))

        # Tail partial bucket if >= 25% of a bucket
        if len(leftover) >= bytes_per_bucket // 4:
            usable = (len(leftover) // 2) * 2
            if usable >= 2:
                if np is not None:
                    arr = np.frombuffer(leftover[:usable], dtype=np.int16).astype(np.float32) / 32768.0
                    rms_v = float(np.sqrt(np.mean(arr * arr) + 1e-12))
                    pk_v = float(np.max(np.abs(arr)) + 1e-12)
                else:
                    ints = array.array("h")
                    ints.frombytes(leftover[:usable])
                    sq = sum((v / 32768.0) ** 2 for v in ints)
                    rms_v = math.sqrt((sq / max(1, len(ints))) + 1e-12)
                    pk_v = max((abs(v) / 32768.0 for v in ints), default=1e-6)
                rms_dbs.append(20.0 * math.log10(rms_v))
                peak_dbs.append(20.0 * math.log10(max(pk_v, 1e-6)))

        proc.wait(timeout=timeout)
    except Exception:
        if proc is not None:
            try:
                proc.kill()
            except Exception:
                pass
        return []
    finally:
        if proc is not None and proc.stdout is not None:
            try:
                proc.stdout.close()
            except Exception:
                pass

    if not rms_dbs:
        return []

    # Robust percentile normalization relative to this video's own loudness floor/ceiling
    sorted_rms = sorted(rms_dbs)
    n = len(sorted_rms)
    p20 = sorted_rms[min(n - 1, int(n * 0.20))]
    p95 = sorted_rms[min(n - 1, int(n * 0.95))]
    dyn_range = max(6.0, p95 - p20)
    silence_thresh = min(-34.0, p20 - 4.0)

    curve: list[dict] = []
    for i, (r_db, p_db) in enumerate(zip(rms_dbs, peak_dbs)):
        t = round(i * bucket_sec, 2)
        if total_dur > 0 and t > total_dur + bucket_sec:
            break
        energy_norm = _clamp((r_db - p20) / dyn_range, 0.0, 1.0)
        is_sil = r_db < silence_thresh

        # Contrast / drama delta: sharp loudness surge OR dramatic silence-to-spike OR spike-to-silence
        prev_window = rms_dbs[max(0, i - 3) : i]
        next_window = rms_dbs[i + 1 : min(n, i + 3)]
        prev_avg = sum(prev_window) / len(prev_window) if prev_window else r_db
        next_avg = sum(next_window) / len(next_window) if next_window else r_db

        surge = max(0.0, r_db - prev_avg)
        drop_after = max(0.0, r_db - next_avg)
        # Silence immediately preceding a shout/impact is classic suspense tension
        had_tense_silence = any(x < silence_thresh + 2.0 for x in prev_window) and r_db > p20 + dyn_range * 0.45
        crest = max(0.0, p_db - r_db)  # punchy transients (slap, slam, gasp, boom)

        drama_delta = (
            _clamp(surge / 12.0, 0.0, 1.0) * 0.50
            + _clamp(drop_after / 12.0, 0.0, 1.0) * 0.22
            + (0.28 if had_tense_silence else 0.0)
            + _clamp((crest - 8.0) / 14.0, 0.0, 0.20)
        )
        drama_delta = _clamp(drama_delta, 0.0, 1.0)

        audio_score = _clamp(
            energy_norm * 58.0 + drama_delta * 42.0 - (14.0 if is_sil else 0.0),
            0.0,
            100.0,
        )
        curve.append(
            {
                "t": t,
                "rms_db": round(r_db, 2),
                "peak_db": round(p_db, 2),
                "is_silence": bool(is_sil),
                "energy_norm": round(energy_norm, 3),
                "drama_delta": round(drama_delta, 3),
                "audio_score": round(audio_score, 1),
            }
        )
    return curve


def analyze_speech_pacing(
    subs: list[dict],
    total_dur: float,
    bucket_sec: float = 1.0,
) -> list[dict]:
    """
    Calcula dinámica de ritmo hablado y cambios de diálogo segundo a segundo:
    - Ráfagas rápidas de intercambio (discusiones, revelaciones intensas).
    - Pausas dramáticas tras frases con exclamación/interrogación.
    - Zonas de relleno sin habla.
    """
    n_buckets = max(1, int(math.ceil(max(1.0, total_dur) / bucket_sec)))
    word_counts = [0.0] * n_buckets
    turn_counts = [0.0] * n_buckets
    pause_drama = [0.0] * n_buckets

    for idx, s in enumerate(subs or []):
        st = max(0.0, float(s.get("start") or 0.0))
        en = max(st + 0.05, float(s.get("end") or st + 0.2))
        txt = str(s.get("text") or "").strip()
        w_cnt = len(txt.split()) if txt else max(2, int(round((en - st) * 2.3)))
        b_st = min(n_buckets - 1, int(st // bucket_sec))
        b_en = min(n_buckets - 1, int(en // bucket_sec))
        span_b = max(1, b_en - b_st + 1)
        for b in range(b_st, b_en + 1):
            word_counts[b] += w_cnt / span_b
        turn_counts[b_st] += 1.0

        # Check dramatic pause after intense line
        nxt_st = float(subs[idx + 1]["start"]) if idx + 1 < len(subs) else total_dur
        gap_after = max(0.0, nxt_st - en)
        if gap_after >= 0.60 and (
            "?" in txt or "!" in txt or "..." in txt or "…" in txt or POWER_WORD_RE.search(txt)
        ):
            pause_drama[b_en] = max(pause_drama[b_en], min(1.0, gap_after / 1.8))

    out: list[dict] = []
    for b in range(n_buckets):
        # Smooth over 3-second local neighborhood to detect sustained dialogue intensity
        lo = max(0, b - 1)
        hi = min(n_buckets, b + 2)
        w_avg = sum(word_counts[lo:hi]) / max(1, hi - lo)
        t_avg = sum(turn_counts[lo:hi]) / max(1, hi - lo)
        p_max = max(pause_drama[lo:hi])
        # ~3.2 words/sec + rapid turns = heated argument or urgent narration
        density_norm = _clamp(w_avg / 4.2, 0.0, 1.0)
        turn_norm = _clamp(t_avg / 0.85, 0.0, 1.0)
        pacing_score = _clamp(density_norm * 50.0 + turn_norm * 32.0 + p_max * 24.0, 0.0, 100.0)
        out.append(
            {
                "t": round(b * bucket_sec, 2),
                "speech_density": round(w_avg, 2),
                "turn_rate": round(t_avg, 2),
                "pause_drama": round(p_max, 2),
                "pacing_score": round(pacing_score, 1),
            }
        )
    return out


def score_narrative_text(text: str, gap_after: float = 0.0) -> dict:
    """Puntúa intriga, traición, revelación, confrontación, giro y épica en texto de diálogo."""
    t = str(text or "").strip()
    if not t:
        return {
            "narrative_score": 0.0,
            "moment_type": "climax",
            "matched_categories": [],
            "power_words": [],
        }

    cat_scores: dict[str, float] = {}
    matched_cats: list[str] = []
    total_cat_pts = 0.0

    for cat, (weight, pat) in _CATEGORY_PATTERNS.items():
        hits = pat.findall(t)
        if hits:
            matched_cats.append(cat)
            # Diminishing returns per category so multiple distinct signals score highest
            pts = min(weight * 2.2, weight * (1.0 + 0.45 * (len(hits) - 1)))
            cat_scores[cat] = pts
            total_cat_pts += pts

    # Punctuation & emotional cadence
    q_cnt = t.count("?") + t.count("¿")
    ex_cnt = t.count("!") + t.count("¡")
    ell_cnt = t.count("...") + t.count("…")
    punct_pts = min(22.0, q_cnt * 4.5 + ex_cnt * 4.0 + ell_cnt * 3.5)

    # Dramatic pause bonus at the end of an intense line
    pause_pts = min(12.0, gap_after * 6.0) if gap_after >= 0.55 else 0.0

    # Baseline narrative density so real dialogue isn't zero when calm
    word_cnt = len(t.split())
    base_pts = min(14.0, word_cnt * 0.25) if word_cnt >= 4 else 0.0

    raw_score = base_pts + min(68.0, total_cat_pts * 0.72) + punct_pts + pause_pts
    score = _clamp(raw_score, 0.0, 100.0)

    if cat_scores:
        moment_type = max(cat_scores.items(), key=lambda kv: kv[1])[0]
    elif t.endswith("?") or t.endswith("...") or t.endswith("…"):
        moment_type = "cliffhanger"
    elif "!" in t:
        moment_type = "climax"
    else:
        moment_type = "climax"

    return {
        "narrative_score": round(score, 1),
        "moment_type": normalize_moment_type(moment_type),
        "matched_categories": matched_cats,
        "power_words": extract_power_words(t),
    }


def score_cliffhanger_line(
    text: str,
    gap_after: float = 0.0,
    audio_peak_at_cut: float = 0.0,
) -> float:
    """Puntúa qué tan afilado es un punto de corte como cliffhanger de cierre."""
    t = (text or "").strip()
    score = 0.0
    if t:
        if t.endswith("?"):
            score += 3.8
        elif t.endswith("!"):
            score += 3.1
        elif t.endswith("...") or t.endswith("…"):
            score += 2.6
        elif t.endswith("."):
            score += 0.9

        nar = score_narrative_text(t, gap_after=gap_after)
        score += (nar["narrative_score"] / 100.0) * 4.2

    if gap_after >= 0.55:
        score += min(2.4, gap_after * 0.95)
    if audio_peak_at_cut > 0.0:
        score += (audio_peak_at_cut / 100.0) * 2.2
    return round(score, 3)


def _slice_curve(curve: list[dict] | None, start_sec: float, end_sec: float) -> list[dict]:
    if not curve:
        return []
    return [pt for pt in curve if float(pt.get("t", 0.0)) >= start_sec - 0.5 and float(pt.get("t", 0.0)) <= end_sec + 0.5]


def _build_heuristic_story_beat(
    ep_subs: list[dict],
    moment_type: str,
    cliff_quote: str,
    mode: str = "story_arc",
) -> str:
    """Construye un resumen de 1 oración limpio y útil sin depender del LLM."""
    text_subs = [s for s in ep_subs if str(s.get("text") or "").strip()]
    if text_subs:
        # Pick the single most dramatic sentence in the window
        best_s = max(
            text_subs,
            key=lambda s: score_narrative_text(str(s.get("text") or ""))["narrative_score"],
        )
        best_txt = clean_quote(str(best_s.get("text") or ""), max_len=78)
        if len(best_txt) >= 18:
            prefix = {
                "revelation": "Revelación clave: ",
                "twist": "Giro inesperado: ",
                "confrontation": "Choque directo: ",
                "epic_peak": "Escena destacada: ",
                "cliffhanger": "Cierre en suspenso: ",
            }.get(moment_type, "Punto clave: ")
            return f"{prefix}«{best_txt}»"[:110]

    if cliff_quote and len(cliff_quote) >= 14:
        return f"Cierre en suspenso: «{clean_quote(cliff_quote, max_len=74)}»"[:110]

    if mode == "epic_moments" and moment_type == "climax":
        return _FALLBACK_STORY_BEATS["epic_peak"]
    return _FALLBACK_STORY_BEATS.get(moment_type, _FALLBACK_STORY_BEATS["climax"])


def _format_natural_question(text: str) -> str:
    q = re.sub(r"\s+", " ", str(text or "")).strip()
    if not q:
        return ""
    if not q.endswith("?"):
        q = q.rstrip(".! ") + "?"
    if not q.startswith("¿"):
        q = "¿" + q.lstrip("¿¡ ")
    # Convertir texto gritando en MAYÚSCULAS a formato frase natural
    letters = [ch for ch in q if ch.isalpha()]
    if letters and sum(1 for ch in letters if ch.isupper()) / len(letters) > 0.75:
        q = q.lower()
    if len(q) > 1 and q[0] == "¿":
        q = "¿" + q[1].upper() + q[2:]
    return q


def _build_heuristic_hook_question(
    moment_type: str,
    cliff_quote: str,
    mode: str = "story_arc",
) -> str:
    """Genera una pregunta de intriga natural (cero bait ni etiquetas de bot) para el freeze-frame final."""
    q = clean_quote(cliff_quote, max_len=52)
    if (
        q.endswith("?")
        and 14 <= len(q) <= 52
        and not _BANNED_BAIT_RE.search(q)
        and not BOT_TELL_RE.search(q)
    ):
        return _format_natural_question(q)
    if mode == "epic_moments" and moment_type == "climax":
        return _FALLBACK_HOOK_QUESTIONS["epic_peak"]
    return _FALLBACK_HOOK_QUESTIONS.get(moment_type, _FALLBACK_HOOK_QUESTIONS["cliffhanger"])


def score_window(
    start_sec: float,
    end_sec: float,
    subs: list[dict],
    audio_curve: list[dict] | None = None,
    pacing_curve: list[dict] | None = None,
    suspense_level: str = "high",
    mode: str = "story_arc",
) -> dict:
    """
    Evalúa una ventana [start_sec, end_sec] combinando:
    - Audio drama curve (picos + contraste dinámico)
    - Narrativa/diálogo (intriga, traición, revelación, confrontación, épica)
    - Ritmo hablado y pausas de impacto
    Devuelve score 0..100, moment_type, climax_sec, story_beat, hook_question y cliffhanger_quote.
    """
    st = max(0.0, float(start_sec))
    en = max(st + 1.0, float(end_sec))
    span = max(1.0, en - st)
    lvl = normalize_suspense_level(suspense_level)

    ep_subs = [s for s in (subs or []) if float(s.get("end", 0)) > st and float(s.get("start", 0)) < en]
    text_subs = [s for s in ep_subs if str(s.get("text") or "").strip()]
    joined_text = " ".join(str(s["text"]).strip() for s in text_subs)

    # 1. Narrative score (evaluate whole window AND top dramatic burst inside window)
    has_text = bool(joined_text)
    nar_info = score_narrative_text(joined_text) if has_text else {
        "narrative_score": 0.0,
        "moment_type": "epic_peak" if mode == "epic_moments" else "climax",
        "matched_categories": [],
        "power_words": [],
    }
    best_line_score = 0.0
    best_line_t = st + span * 0.55
    best_line_type = nar_info["moment_type"]
    for i, s in enumerate(text_subs):
        nxt = float(text_subs[i + 1]["start"]) if i + 1 < len(text_subs) else en
        gap_a = max(0.0, nxt - float(s["end"]))
        ls = score_narrative_text(str(s["text"]), gap_after=gap_a)
        # Prefer climax between 22% and 88% of the window for great cold-open flash-forward
        pos_ratio = (float(s["start"]) - st) / span
        pos_bonus = 6.0 if 0.22 <= pos_ratio <= 0.88 else 0.0
        eff = ls["narrative_score"] + pos_bonus
        if eff > best_line_score:
            best_line_score = eff
            best_line_t = float(s["start"])
            if ls["narrative_score"] >= 35.0:
                best_line_type = ls["moment_type"]

    nar_score = max(nar_info["narrative_score"], min(100.0, best_line_score * 0.92)) if has_text else 0.0

    # 2. Audio drama curve score
    a_slice = _slice_curve(audio_curve, st, en)
    has_audio = bool(a_slice)
    audio_score = 0.0
    best_audio_t = st + span * 0.55
    if has_audio:
        a_scores = sorted((float(p["audio_score"]) for p in a_slice), reverse=True)
        top_k = max(1, min(6, len(a_scores) // 5 + 1))
        top_avg = sum(a_scores[:top_k]) / top_k
        mean_a = sum(a_scores) / len(a_scores)
        max_delta = max(float(p.get("drama_delta", 0.0)) for p in a_slice)
        audio_score = _clamp(top_avg * 0.62 + mean_a * 0.23 + max_delta * 25.0, 0.0, 100.0)

        # Find strongest audio peak in the ideal climax zone (20%..90%)
        climax_candidates = [
            p for p in a_slice if (st + span * 0.20) <= float(p["t"]) <= (st + span * 0.90)
        ] or a_slice
        best_pt = max(
            climax_candidates,
            key=lambda p: float(p["audio_score"]) + float(p.get("drama_delta", 0.0)) * 22.0,
        )
        best_audio_t = float(best_pt["t"])

    # 3. Speech pacing score
    p_slice = _slice_curve(pacing_curve, st, en)
    has_pacing = bool(p_slice)
    pacing_score = 0.0
    if has_pacing:
        p_vals = sorted((float(p["pacing_score"]) for p in p_slice), reverse=True)
        top_p = sum(p_vals[: max(1, len(p_vals) // 4)]) / max(1, len(p_vals) // 4)
        mean_p = sum(p_vals) / len(p_vals)
        pacing_score = _clamp(top_p * 0.65 + mean_p * 0.35, 0.0, 100.0)
    elif ep_subs:
        # Lightweight inline pacing estimate if caller didn't precompute pacing_curve
        rate = len(ep_subs) / max(1.0, span)
        pacing_score = _clamp(rate * 125.0, 12.0, 85.0)
        has_pacing = True

    # Dynamic weight blending based on available signals
    w_nar = 0.48 if has_text else 0.0
    w_aud = 0.34 if has_audio else 0.0
    w_pac = 0.18 if has_pacing else 0.0
    w_sum = w_nar + w_aud + w_pac

    if w_sum > 0:
        combined = (nar_score * w_nar + audio_score * w_aud + pacing_score * w_pac) / w_sum
    else:
        combined = 42.0

    # Synergy boost when BOTH audio peak AND dramatic dialogue align!
    if has_text and has_audio and nar_score >= 60.0 and audio_score >= 60.0:
        combined = min(100.0, combined + 8.5)

    # Calibrate slightly by suspense_level emphasis (extreme emphasizes peaks sharper)
    if lvl == "extreme" and combined >= 55.0:
        combined = min(100.0, combined + 4.0)
    elif lvl == "normal":
        combined = _clamp(combined * 0.96, 0.0, 100.0)

    suspense_score = int(round(_clamp(combined, 0.0, 100.0)))

    # Pick exact climax_sec combining narrative burst + audio peak
    if has_text and has_audio:
        if abs(best_line_t - best_audio_t) <= 6.0:
            climax_sec = (best_line_t + best_audio_t) / 2.0
        elif nar_score >= audio_score:
            climax_sec = best_line_t
        else:
            climax_sec = best_audio_t
    elif has_text:
        climax_sec = best_line_t
    elif has_audio:
        climax_sec = best_audio_t
    else:
        climax_sec = st + span * 0.58
    climax_sec = round(_clamp(climax_sec, st + 1.0, max(st + 1.0, en - 1.5)), 2)

    # Determine moment_type cleanly
    if has_text:
        moment_type = best_line_type if best_line_score >= 42.0 else nar_info["moment_type"]
    elif has_audio and audio_score >= 70.0:
        moment_type = "epic_peak" if mode == "epic_moments" else "climax"
    else:
        moment_type = "epic_peak" if mode == "epic_moments" else "cliffhanger"

    # Extract cliffhanger quote from the tail of the window
    cliff_quote = ""
    if text_subs:
        tail_subs = text_subs[-2:]
        tail_best = max(
            tail_subs,
            key=lambda s: score_cliffhanger_line(str(s.get("text") or ""), 0.5),
        )
        cliff_quote = clean_quote(str(tail_best.get("text") or ""), max_len=90)

    story_beat = _build_heuristic_story_beat(ep_subs, moment_type, cliff_quote, mode=mode)
    hook_question = _build_heuristic_hook_question(moment_type, cliff_quote, mode=mode)

    return {
        "suspense_score": suspense_score,
        "moment_type": normalize_moment_type(moment_type),
        "climax_sec": climax_sec,
        "climax_score": round(max(nar_score, audio_score), 1),
        "cliffhanger_quote": cliff_quote,
        "story_beat": story_beat,
        "hook_question": hook_question,
        "audio_score": round(audio_score, 1),
        "narrative_score": round(nar_score, 1),
        "pacing_score": round(pacing_score, 1),
    }


def select_climax_window(
    start_sec: float,
    end_sec: float,
    subs: list[dict],
    audio_curve: list[dict] | None = None,
    climax_sec: float | None = None,
    teaser_speed: float = DEFAULT_TEASER_SPEED,
) -> dict | None:
    """
    Elige la ventana más explosiva (2.6–4.0s brutos -> ~2.5–3.3s salida) para el Cold-Open Teaser.
    Funciona tanto con subtítulos de diálogo como en modo solo-audio (videos sin subtítulos).
    """
    span = end_sec - start_sec
    if span < 16.0:
        return None

    min_start = start_sec + min(7.0, span * 0.22)
    max_end = end_sec - 1.0
    a_map = {int(round(float(p["t"]))): float(p["audio_score"]) for p in (audio_curve or [])}

    text_in_ep = [
        s for s in (subs or [])
        if float(s.get("start", 0)) >= min_start
        and float(s.get("end", 0)) <= max_end
        and str(s.get("text") or "").strip()
    ]

    best = None
    best_score = -999.0

    if len(text_in_ep) >= 2:
        for i in range(len(text_in_ep)):
            prev_gap = (text_in_ep[i]["start"] - text_in_ep[i - 1]["end"]) if i > 0 else 1.0
            prev_punct = bool(re.search(r"[.!?…]$", text_in_ep[i - 1]["text"])) if i > 0 else True
            clean_entry = (i == 0) or (prev_gap >= 0.24) or prev_punct

            for j in range(i, min(len(text_in_ep), i + 6)):
                w_st = float(text_in_ep[i]["start"])
                w_en = float(text_in_ep[j]["end"])
                w_span = w_en - w_st
                if w_span < 2.4:
                    continue
                if w_span > 4.2:
                    break

                max_internal_gap = 0.0
                for k in range(i, j):
                    max_internal_gap = max(max_internal_gap, text_in_ep[k + 1]["start"] - text_in_ep[k]["end"])
                if max_internal_gap > 1.05:
                    break

                joined = " ".join(str(text_in_ep[k]["text"]) for k in range(i, j + 1)).strip()
                if len(joined) < 14:
                    continue

                next_gap = (text_in_ep[j + 1]["start"] - w_en) if (j + 1 < len(text_in_ep)) else 1.0
                ends_clean = bool(re.search(r"[.!?…]$", text_in_ep[j]["text"])) or (next_gap >= 0.26)

                nar = score_narrative_text(joined, gap_after=next_gap)
                sc = (nar["narrative_score"] / 10.0)
                if clean_entry:
                    sc += 2.2
                if ends_clean:
                    sc += 2.6
                if "!" in joined or "¡" in joined:
                    sc += 1.6
                if "?" in joined or "¿" in joined:
                    sc += 1.4

                # Audio boost if available
                if a_map:
                    a_vals = [a_map.get(sec, 0.0) for sec in range(int(w_st), int(w_en) + 1)]
                    if a_vals:
                        sc += (max(a_vals) / 100.0) * 4.0

                # Bonus for proximity to analyzed climax_sec
                if climax_sec is not None and abs(((w_st + w_en) * 0.5) - climax_sec) <= 5.0:
                    sc += 2.0

                pos_ratio = (w_st - start_sec) / max(1.0, span)
                if 0.25 <= pos_ratio <= 0.90:
                    sc += 1.4
                sc -= abs(w_span - 3.3) * 0.65

                if sc > best_score:
                    best_score = sc
                    pad_st = max(start_sec, w_st - 0.10)
                    pad_en = min(end_sec, w_en + min(0.24, max(0.12, next_gap * 0.4)))
                    raw_d = pad_en - pad_st
                    best = {
                        "start_sec": round(pad_st, 3),
                        "end_sec": round(pad_en, 3),
                        "raw_dur": round(raw_d, 3),
                        "out_dur": round(raw_d / max(1.0, teaser_speed), 3),
                        "text": joined,
                        "score": round(sc, 2),
                    }

    if best:
        return best

    # Fallback without text subtitles: use climax_sec or highest audio peak inside [min_start, max_end - 3.2]
    anchor = climax_sec
    if anchor is None and audio_curve:
        a_slice = _slice_curve(audio_curve, min_start, max(min_start + 1.0, max_end - 3.0))
        if a_slice:
            anchor = float(max(a_slice, key=lambda p: float(p["audio_score"]))["t"])
    if anchor is None:
        anchor = start_sec + span * 0.60

    raw_len = min(3.6, max(2.8, span * 0.12))
    pad_st = _clamp(anchor - raw_len * 0.35, min_start, max(min_start, max_end - raw_len))
    pad_en = min(end_sec, pad_st + raw_len)
    if pad_en - pad_st < 2.2:
        return None
    raw_d = pad_en - pad_st
    return {
        "start_sec": round(pad_st, 3),
        "end_sec": round(pad_en, 3),
        "raw_dur": round(raw_d, 3),
        "out_dur": round(raw_d / max(1.0, teaser_speed), 3),
        "text": "",
        "score": round(a_map.get(int(round(anchor)), 50.0) / 10.0, 2),
    }


def _build_active_segments_internal(
    subs: list[dict],
    start_sec: float,
    end_sec: float,
    trim_silence: bool = True,
    max_gap: float = SILENCE_GAP_SEC,
) -> list[tuple[float, float]]:
    st = max(0.0, float(start_sec))
    en = max(st + 1.0, float(end_sec))
    if not trim_silence or not subs:
        return [(round(st, 3), round(en, 3))]

    in_range = [s for s in subs if float(s["end"]) > st + 0.05 and float(s["start"]) < en - 0.05]
    if not in_range:
        return [(round(st, 3), round(en, 3))]

    merged: list[list[float]] = []
    for idx, s in enumerate(in_range):
        prev_end = float(in_range[idx - 1]["end"]) if idx > 0 else st
        next_start = float(in_range[idx + 1]["start"]) if idx + 1 < len(in_range) else en
        gap_before = float(s["start"]) - prev_end
        gap_after = next_start - float(s["end"])

        pad_b = 0.22 if gap_before > 3.5 else 0.08
        pad_a = 0.28 if gap_after > 3.5 else 0.13
        if idx == len(in_range) - 1:
            pad_a = max(pad_a, 0.45)

        a = max(st, float(s["start"]) - pad_b)
        b = min(en, float(s["end"]) + pad_a)
        if b <= a + 0.05:
            continue

        if merged and (a - merged[-1][1]) <= max_gap:
            merged[-1][1] = max(merged[-1][1], b)
        else:
            merged.append([a, b])

    if not merged:
        return [(round(st, 3), round(en, 3))]

    while len(merged) > 110:
        min_idx = min(range(len(merged) - 1), key=lambda i: merged[i + 1][0] - merged[i][1])
        merged[min_idx][1] = merged[min_idx + 1][1]
        merged.pop(min_idx + 1)

    return [(round(x[0], 3), round(x[1], 3)) for x in merged if x[1] - x[0] >= 0.12]


def _clean_llm_json(raw: str) -> dict | list:
    txt = str(raw or "")
    txt = re.sub(r"<think>[\s\S]*?</think>", "", txt, flags=re.IGNORECASE)
    if "</think>" in txt:
        txt = txt.split("</think>", 1)[-1]
    txt = txt.strip()
    for pat in (r"\{[\s\S]*\}", r"\[[\s\S]*\]"):
        m = re.search(pat, txt)
        if m:
            try:
                return json.loads(m.group(0))
            except Exception:
                pass
    return {}


def enrich_moments_with_llm(
    moments: list[dict],
    subs: list[dict],
    series_title: str = "",
    mode: str = "story_arc",
    llm_endpoint: str = DEFAULT_LLM_ENDPOINT,
    max_batches: int = 3,
    batch_size: int = 5,
    timeout: int = 35,
) -> list[dict]:
    """
    Enriquece los momentos/partes con el LLM local en lotes compactos:
    - `story_beat` (resumen de 1 oración de la trama)
    - `hook_question` (pregunta intrigante para cliffhanger, sin engagement-bait)
    - `moment_type` y refinamiento de `suspense_score` (60% multi-señal + 40% LLM)
    Si el LLM no responde o falla, devuelve los momentos intactos con el análisis heurístico.
    """
    if not moments or not llm_endpoint:
        return moments

    # Only enrich moments that have text dialogue to analyze
    eligible_indices = []
    for idx, m in enumerate(moments):
        st, en = float(m.get("start_sec", 0)), float(m.get("end_sec", 0))
        snippet = " ".join(
            str(s.get("text") or "").strip()
            for s in (subs or [])
            if float(s.get("end", 0)) > st and float(s.get("start", 0)) < en and str(s.get("text") or "").strip()
        )
        if len(snippet) >= 30:
            eligible_indices.append((idx, snippet[:380]))

    if not eligible_indices:
        return moments

    # Limit total batches so long 50-part series stay snappy during ingest/reanalyze
    max_items = max(1, max_batches * batch_size)
    eligible_indices = eligible_indices[:max_items]

    for b_start in range(0, len(eligible_indices), batch_size):
        batch = eligible_indices[b_start : b_start + batch_size]
        items_desc = []
        for idx, snippet in batch:
            m = moments[idx]
            items_desc.append(
                {
                    "part": int(m.get("part", idx + 1)),
                    "base_score": int(m.get("suspense_score", 60)),
                    "dialogue": snippet,
                }
            )

        mode_hint = (
            "novela/serie cronológica con hilo narrativo"
            if mode == "story_arc"
            else "escenas virales independientes de un video largo"
        )
        prompt = (
            f"Eres un creador humano editando clips para TikTok ({mode_hint}).\n"
            f"Título: {series_title or 'Video'}\n"
            "Evalúa cada segmento y devuelve SOLO un JSON válido con clave \"items\" (lista de objetos):\n"
            '{"items": [{"part": 1, "suspense_score": 85, "moment_type": "revelation", '
            '"story_beat": "Oración breve en español de qué ocurre (máx 90 chars).", '
            '"hook_question": "¿Pregunta corta y natural? (máx 48 chars, tono humano, sin mayúsculas gritadas)"}]}\n'
            "PROHIBIDO incluir porcentajes (%), puntajes numéricos, etiquetas técnicas, formato X/Y, 'sígueme' o 'dale like' en hook_question.\n"
            f"Valores válidos para moment_type: {', '.join(VALID_MOMENT_TYPES)}.\n"
            f"Segmentos:\n{json.dumps(items_desc, ensure_ascii=False)}\n"
        )

        try:
            payload = json.dumps(
                {
                    "model": "local-model",
                    "messages": [{"role": "user", "content": prompt}],
                    "temperature": 0.4,
                    "max_tokens": 520,
                    "chat_template_kwargs": {"enable_thinking": False},
                }
            ).encode("utf-8")
            req = urllib.request.Request(
                llm_endpoint,
                data=payload,
                headers={"Content-Type": "application/json"},
                method="POST",
            )
            with urllib.request.urlopen(req, timeout=timeout) as resp:
                body = json.loads(resp.read().decode("utf-8", errors="ignore"))
            raw_txt = (((body.get("choices") or [{}])[0]).get("message") or {}).get("content") or ""
            parsed = _clean_llm_json(raw_txt)
            items = parsed.get("items") if isinstance(parsed, dict) else (parsed if isinstance(parsed, list) else [])
            if not isinstance(items, list):
                continue

            by_part = {int(moments[idx].get("part", idx + 1)): idx for idx, _ in batch}
            for item in items:
                if not isinstance(item, dict):
                    continue
                try:
                    pno = int(item.get("part") or 0)
                except Exception:
                    continue
                if pno not in by_part:
                    continue
                target = moments[by_part[pno]]

                # Blend LLM score (40%) with multi-signal score (60%)
                try:
                    llm_sc = float(item.get("suspense_score"))
                    if 0 <= llm_sc <= 100:
                        base_sc = float(target.get("suspense_score", 60))
                        target["suspense_score"] = int(round(_clamp(base_sc * 0.60 + llm_sc * 0.40, 0.0, 100.0)))
                except Exception:
                    pass

                mtype = str(item.get("moment_type") or "").strip().lower()
                if mtype in VALID_MOMENT_TYPES:
                    target["moment_type"] = mtype

                beat = re.sub(r"[\r\n#]+", " ", str(item.get("story_beat") or "")).strip()
                if 16 <= len(beat) <= 120 and not _BANNED_BAIT_RE.search(beat) and not BOT_TELL_RE.search(beat):
                    target["story_beat"] = beat

                hq = re.sub(r"[\r\n#\"'«»]+", " ", str(item.get("hook_question") or "")).strip()
                if 12 <= len(hq) <= 56 and not _BANNED_BAIT_RE.search(hq) and not BOT_TELL_RE.search(hq):
                    target["hook_question"] = _format_natural_question(hq)
        except Exception:
            # Stop retrying LLM on connection/timeout failure so we don't stall remaining batches
            break

    return moments


def _refresh_story_arc_continuity(parts: list[dict], initial_prev_beat: str = "") -> list[dict]:
    """Enlaza cada parte con el resumen (`prev_recap`) de la parte anterior para continuidad real."""
    prev_beat = clean_quote(initial_prev_beat, max_len=78) if initial_prev_beat else ""
    for p in parts:
        p["prev_recap"] = prev_beat
        cur_beat = str(p.get("story_beat") or "").strip()
        prev_beat = clean_quote(cur_beat, max_len=78) if cur_beat else ""
    return parts


def segment_story_arc(
    total_dur: float,
    subs: list[dict],
    audio_curve: list[dict] | None = None,
    clip_sec: int = DEFAULT_CLIP_SEC,
    start_cursor: float | None = None,
    start_part_idx: int = 1,
    speed: float = DEFAULT_SPEED,
    trim_silence: bool = True,
    suspense_level: str = "high",
    prev_story_beat: str = "",
    out_intro_sec: float = 2.8,
    out_outro_sec: float = 2.0,
    use_llm: bool = False,
    series_title: str = "",
    llm_endpoint: str = DEFAULT_LLM_ENDPOINT,
) -> list[dict]:
    """
    Mode A (`story_arc`): Segmentación cronológica para novelas/series con hilo + suspenso.
    - Nunca pierde el hilo de la historia.
    - Comprime silencios/relleno muerto (>0.35s) manteniendo cada giro narrativo.
    - Ancla el corte final en el cliffhanger más afilado (diálogo + pausa + curva acústica).
    - Adjunta `suspense_score`, `moment_type`, `climax_sec`, `story_beat`, `hook_question`, `prev_recap`.
    """
    clip_sec = max(35, min(115, int(clip_sec or DEFAULT_CLIP_SEC)))
    speed = max(1.0, min(1.5, float(speed or DEFAULT_SPEED)))
    lvl = normalize_suspense_level(suspense_level)
    pacing_curve = analyze_speech_pacing(subs, total_dur) if subs else []
    a_map = {int(round(float(p["t"]))): float(p["audio_score"]) for p in (audio_curve or [])}

    parts: list[dict] = []
    cursor = float(start_cursor) if start_cursor is not None else (2.0 if total_dur > 40 else 0.0)
    part_idx = int(start_part_idx)
    packaging_overhead = max(0.0, float(out_intro_sec) + float(out_outro_sec))

    while cursor < total_dur - 12.0:
        if not subs or not trim_silence:
            body_target = max(28.0, float(clip_sec) - packaging_overhead)
            raw_target = body_target * speed
            ideal_end = cursor + raw_target
            if total_dur - ideal_end < 22.0:
                end_sec = total_dur
            else:
                # Snap to dramatic audio drop/peak near ideal_end if audio_curve is available
                end_sec = min(total_dur, ideal_end)
                if audio_curve:
                    win_lo = max(cursor + 24.0, ideal_end - 10.0)
                    win_hi = min(total_dur, ideal_end + 10.0)
                    cands = [p for p in audio_curve if win_lo <= float(p["t"]) <= win_hi]
                    if cands:
                        best_p = max(
                            cands,
                            key=lambda p: (
                                float(p["audio_score"]) * 0.55
                                + float(p.get("drama_delta", 0.0)) * 45.0
                                - abs(float(p["t"]) - ideal_end) * 1.6
                            ),
                        )
                        end_sec = min(total_dur, float(best_p["t"]) + 0.45)
            out_dur = ((end_sec - cursor) / speed) + (packaging_overhead if (end_sec - cursor) >= 16.0 else out_outro_sec)
            cliff_txt = ""
        else:
            rem_segs = _build_active_segments_internal(subs, cursor, total_dur, trim_silence=True)
            rem_out_dur = sum(b - a for a, b in rem_segs) / speed
            if rem_out_dur <= clip_sec + 14.0:
                end_sec = total_dur
                out_dur = rem_out_dur + (packaging_overhead if (end_sec - cursor) >= 16.0 else out_outro_sec)
                last_sub = next((s for s in reversed(subs) if float(s["start"]) >= cursor), None)
                cliff_txt = str(last_sub.get("text") or "") if last_sub else ""
            else:
                body_target = max(28.0, float(clip_sec) - packaging_overhead)
                min_out = max(26.0, body_target - 8.5)
                max_out = body_target + 8.5
                cand_subs = [i for i, s in enumerate(subs) if float(s["end"]) > cursor + 16.0]

                best_cut = min(total_dur, cursor + body_target * speed * 1.35)
                best_score = -999.0
                best_txt = ""

                acc_active = 0.0
                prev_b = cursor
                in_win_found = False

                for idx in cand_subs:
                    s = subs[idx]
                    gap_b = float(s["start"]) - prev_b
                    pad_b = 0.22 if gap_b > 3.5 else 0.08
                    next_st = float(subs[idx + 1]["start"]) if idx + 1 < len(subs) else total_dur
                    gap_a = max(0.0, next_st - float(s["end"]))
                    pad_a = 0.28 if gap_a > 3.5 else 0.13

                    seg_a = max(cursor, float(s["start"]) - pad_b)
                    seg_b = min(total_dur, float(s["end"]) + pad_a)
                    if seg_a > prev_b + SILENCE_GAP_SEC:
                        acc_active += max(0.0, seg_b - seg_a)
                    else:
                        acc_active += max(0.0, seg_b - prev_b)
                    prev_b = max(prev_b, seg_b)

                    cur_out = acc_active / speed
                    if cur_out < min_out:
                        continue
                    if cur_out > max_out and in_win_found:
                        break

                    in_win_found = True
                    a_peak = a_map.get(int(round(float(s["end"]))), 0.0)
                    cliff_sc = score_cliffhanger_line(str(s.get("text") or ""), gap_a, audio_peak_at_cut=a_peak)
                    dist_pen = abs(cur_out - body_target) * 0.11
                    sc = cliff_sc - dist_pen
                    if sc > best_score:
                        best_score = sc
                        best_cut = min(total_dur, float(s["end"]) + min(0.50, max(0.22, gap_a * 0.40)))
                        best_txt = str(s.get("text") or "")

                    if cur_out > max_out + 9.0:
                        break

                end_sec = min(total_dur, max(cursor + 28.0, best_cut))
                segs_part = _build_active_segments_internal(subs, cursor, end_sec, trim_silence=True)
                teaser_est = select_climax_window(cursor, end_sec, subs, audio_curve=audio_curve)
                teaser_d = float(teaser_est["out_dur"]) if teaser_est else 0.0
                out_dur = (sum(b - a for a, b in segs_part) / speed) + teaser_d + out_outro_sec
                cliff_txt = best_txt

        win_meta = score_window(
            cursor,
            end_sec,
            subs,
            audio_curve=audio_curve,
            pacing_curve=pacing_curve,
            suspense_level=lvl,
            mode="story_arc",
        )
        final_cliff = clean_quote(cliff_txt or win_meta["cliffhanger_quote"], max_len=90)

        parts.append(
            {
                "part": part_idx,
                "start_sec": round(cursor, 2),
                "end_sec": round(end_sec, 2),
                "raw_span_sec": round(end_sec - cursor, 1),
                "duration_sec": round(out_dur, 1),
                "cliffhanger": final_cliff,
                "cliffhanger_quote": final_cliff,
                "suspense_score": int(win_meta["suspense_score"]),
                "moment_type": win_meta["moment_type"],
                "climax_sec": win_meta["climax_sec"],
                "story_beat": win_meta["story_beat"],
                "hook_question": win_meta["hook_question"],
                "prev_recap": "",
                "uploaded": False,
                "uploaded_at": "",
            }
        )
        cursor = end_sec
        part_idx += 1

    if use_llm and parts:
        enrich_moments_with_llm(
            parts,
            subs,
            series_title=series_title,
            mode="story_arc",
            llm_endpoint=llm_endpoint,
        )

    _refresh_story_arc_continuity(parts, initial_prev_beat=prev_story_beat)
    return parts


def extract_epic_moments(
    total_dur: float,
    subs: list[dict],
    audio_curve: list[dict] | None = None,
    clip_sec: int = 58,
    max_moments: int = 15,
    start_cursor: float = 0.0,
    start_part_idx: int = 1,
    speed: float = 1.25,
    trim_silence: bool = True,
    suspense_level: str = "high",
    out_intro_sec: float = 2.8,
    out_outro_sec: float = 2.0,
    use_llm: bool = False,
    series_title: str = "",
    llm_endpoint: str = DEFAULT_LLM_ENDPOINT,
) -> list[dict]:
    """
    Mode B (`epic_moments`): Escanea TODO el video (novela, película, podcast, anime, stream,
    entrevista, gameplay) y extrae hasta `max_moments` momentos independientes de máximo impacto
    (no solapados), ordenados por `suspense_score` descendente, listos para el piloto automático.
    """
    total_dur = max(1.0, float(total_dur or 0.0))
    start_cursor = _clamp(float(start_cursor or 0.0), 0.0, max(0.0, total_dur - 15.0))
    usable_dur = total_dur - start_cursor
    clip_sec = max(25, min(115, int(clip_sec or 58)))
    max_moments = max(1, min(40, int(max_moments or 15)))
    speed = max(1.0, min(1.5, float(speed or 1.25)))
    lvl = normalize_suspense_level(suspense_level)
    packaging_overhead = max(0.0, float(out_intro_sec) + float(out_outro_sec))
    body_target = max(18.0, float(clip_sec) - packaging_overhead)
    raw_win = min(usable_dur, max(20.0, body_target * speed))

    pacing_curve = analyze_speech_pacing(subs, total_dur) if subs else []

    # Very short video: return single full-span epic moment cleanly
    if usable_dur <= raw_win * 1.15:
        st = round(start_cursor, 2)
        en = round(total_dur, 2)
        win_meta = score_window(st, en, subs, audio_curve=audio_curve, pacing_curve=pacing_curve, suspense_level=lvl, mode="epic_moments")
        segs = _build_active_segments_internal(subs, st, en, trim_silence=trim_silence)
        out_dur = (sum(b - a for a, b in segs) / speed) + (packaging_overhead if (en - st) >= 16.0 else out_outro_sec)
        moments = [
            {
                "part": int(start_part_idx),
                "rank": 1,
                "start_sec": st,
                "end_sec": en,
                "raw_span_sec": round(en - st, 1),
                "duration_sec": round(out_dur, 1),
                "cliffhanger": win_meta["cliffhanger_quote"],
                "cliffhanger_quote": win_meta["cliffhanger_quote"],
                "suspense_score": int(win_meta["suspense_score"]),
                "moment_type": win_meta["moment_type"],
                "climax_sec": win_meta["climax_sec"],
                "story_beat": win_meta["story_beat"],
                "hook_question": win_meta["hook_question"],
                "prev_recap": "",
                "uploaded": False,
                "uploaded_at": "",
            }
        ]
        if use_llm:
            enrich_moments_with_llm(moments, subs, series_title=series_title, mode="epic_moments", llm_endpoint=llm_endpoint)
        return moments

    # Build a 1-second combined intensity timeline to locate peak anchors fast across even 3h videos
    n_sec = max(1, int(math.ceil(total_dur)))
    a_scores = [0.0] * n_sec
    for pt in (audio_curve or []):
        sec_i = int(round(float(pt.get("t", 0.0))))
        if 0 <= sec_i < n_sec:
            a_scores[sec_i] = float(pt.get("audio_score", 0.0)) + float(pt.get("drama_delta", 0.0)) * 20.0

    p_scores = [0.0] * n_sec
    for pt in pacing_curve:
        sec_i = int(round(float(pt.get("t", 0.0))))
        if 0 <= sec_i < n_sec:
            p_scores[sec_i] = float(pt.get("pacing_score", 0.0))

    n_scores = [0.0] * n_sec
    for s in (subs or []):
        txt = str(s.get("text") or "").strip()
        if not txt:
            continue
        ns = score_narrative_text(txt)["narrative_score"]
        s_i = max(0, min(n_sec - 1, int(float(s["start"]))))
        e_i = max(s_i, min(n_sec - 1, int(float(s["end"]))))
        for sec_i in range(s_i, e_i + 1):
            if ns > n_scores[sec_i]:
                n_scores[sec_i] = ns

    has_aud = bool(audio_curve)
    has_txt = any(v > 0.0 for v in n_scores)
    has_pac = bool(pacing_curve)

    # Sliding candidate anchor evaluation across the full usable range
    step = max(6.0, min(18.0, usable_dur / max(24.0, float(max_moments) * 5.0)))
    candidates: list[dict] = []
    pos = start_cursor + raw_win * 0.40
    max_pos = total_dur - raw_win * 0.20

    while pos <= max_pos:
        # Find local peak within [pos - step*0.6, pos + step*0.6]
        lo_i = max(int(start_cursor), int(pos - step * 0.6))
        hi_i = min(n_sec - 1, int(pos + step * 0.6))
        best_sec = int(pos)
        best_sig = -1.0
        for sec_i in range(lo_i, hi_i + 1):
            sig = (
                (n_scores[sec_i] * 0.50 if has_txt else 0.0)
                + (a_scores[sec_i] * 0.35 if has_aud else 0.0)
                + (p_scores[sec_i] * 0.15 if has_pac else 0.0)
            )
            if sig > best_sig:
                best_sig = sig
                best_sec = sec_i

        # Expand smart buildup lead-in (~38% before peak) + climax + punchy ending (~62% after peak)
        raw_st = _clamp(best_sec - raw_win * 0.38, start_cursor, max(start_cursor, total_dur - raw_win))
        raw_en = min(total_dur, raw_st + raw_win)

        # Snap start to clean speech/sentence start if subs exist
        if subs:
            near_st = [
                float(s["start"])
                for s in subs
                if (raw_st - 4.0) <= float(s["start"]) <= (raw_st + 4.5) and float(s["start"]) >= start_cursor
            ]
            if near_st:
                raw_st = max(start_cursor, min(near_st, key=lambda x: abs(x - raw_st)) - 0.15)

            # Snap end to sharpest cliffhanger / sentence end within [raw_en - 6s, raw_en + 8s]
            end_cands = [
                (i, s)
                for i, s in enumerate(subs)
                if (raw_en - 6.0) <= float(s["end"]) <= min(total_dur, raw_en + 8.0)
                and float(s["end"]) > raw_st + 18.0
            ]
            if end_cands:
                best_end_s = max(
                    end_cands,
                    key=lambda pair: score_cliffhanger_line(
                        str(pair[1].get("text") or ""),
                        gap_after=max(
                            0.0,
                            (float(subs[pair[0] + 1]["start"]) if pair[0] + 1 < len(subs) else total_dur)
                            - float(pair[1]["end"]),
                        ),
                        audio_peak_at_cut=a_scores[min(n_sec - 1, int(float(pair[1]["end"])))],
                    )
                    - abs(float(pair[1]["end"]) - raw_en) * 0.15,
                )
                raw_en = min(total_dur, float(best_end_s[1]["end"]) + 0.35)

        if raw_en - raw_st >= 16.0:
            win_meta = score_window(
                raw_st,
                raw_en,
                subs,
                audio_curve=audio_curve,
                pacing_curve=pacing_curve,
                suspense_level=lvl,
                mode="epic_moments",
            )
            candidates.append(
                {
                    "start_sec": round(raw_st, 2),
                    "end_sec": round(raw_en, 2),
                    "win_meta": win_meta,
                }
            )
        pos += step

    # Rank candidates by suspense_score descending (tie-break by climax_score)
    candidates.sort(
        key=lambda c: (c["win_meta"]["suspense_score"], c["win_meta"]["climax_score"]),
        reverse=True,
    )

    # Greedy non-overlapping selection with minimum separation buffer
    selected: list[dict] = []
    min_sep = 4.0  # seconds separation so moments never repeat the same scene

    for cand in candidates:
        if len(selected) >= max_moments:
            break
        st = cand["start_sec"]
        en = cand["end_sec"]
        overlaps = any(not (en + min_sep <= s["start_sec"] or st >= s["end_sec"] + min_sep) for s in selected)
        if overlaps:
            continue
        selected.append(cand)

    # Build final standardized part objects ranked by suspense_score descending
    moments: list[dict] = []
    for idx, sel in enumerate(selected):
        st = sel["start_sec"]
        en = sel["end_sec"]
        meta = sel["win_meta"]
        segs = _build_active_segments_internal(subs, st, en, trim_silence=trim_silence)
        teaser_est = select_climax_window(st, en, subs, audio_curve=audio_curve, climax_sec=meta["climax_sec"])
        teaser_d = float(teaser_est["out_dur"]) if teaser_est else 0.0
        out_dur = (sum(b - a for a, b in segs) / speed) + teaser_d + out_outro_sec

        moments.append(
            {
                "part": int(start_part_idx) + idx,
                "rank": idx + 1,
                "start_sec": st,
                "end_sec": en,
                "raw_span_sec": round(en - st, 1),
                "duration_sec": round(out_dur, 1),
                "cliffhanger": meta["cliffhanger_quote"],
                "cliffhanger_quote": meta["cliffhanger_quote"],
                "suspense_score": int(meta["suspense_score"]),
                "moment_type": meta["moment_type"],
                "climax_sec": meta["climax_sec"],
                "story_beat": meta["story_beat"],
                "hook_question": meta["hook_question"],
                "prev_recap": "",
                "uploaded": False,
                "uploaded_at": "",
            }
        )

    if use_llm and moments:
        enrich_moments_with_llm(
            moments,
            subs,
            series_title=series_title,
            mode="epic_moments",
            llm_endpoint=llm_endpoint,
        )
        # Re-sort by refined suspense_score descending and re-number rank/part cleanly
        moments.sort(key=lambda m: int(m.get("suspense_score", 0)), reverse=True)
        for idx, m in enumerate(moments):
            m["rank"] = idx + 1
            m["part"] = int(start_part_idx) + idx

    return moments


def compute_avg_suspense_score(parts: Iterable[dict]) -> int:
    scores = [
        int(p["suspense_score"])
        for p in (parts or [])
        if isinstance(p, dict) and p.get("suspense_score") is not None
    ]
    if not scores:
        return 0
    return int(round(sum(scores) / len(scores)))
