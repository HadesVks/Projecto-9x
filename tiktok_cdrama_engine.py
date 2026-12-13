#!/usr/bin/env python3
"""
tiktok_cdrama_engine.py — Gestor de Series Completas en Partes Secuenciales para TikTok (Projecto 9x)

Flujo real:
1. --ingest-series --url <URL> [--title "Nombre"] [--clip-sec 65]:
   - Descarga la serie/novela COMPLETA en 720p HD (con audio real en español) a cdrama_inbox/.
   - Descarga subtítulos en formato json3 (sin duplicados ni parpadeo de auto-captions SRT).
   - Divide TODA la serie cronológicamente de 00:00 hasta el FINAL en partes continuas (Parte 1..N)
     cortando exactamente en pausas naturales entre frases para no cortar diálogos a la mitad.
2. --out <mp4> (usado por el Piloto Automático de GrowthStudio):
   - Toma la siguiente parte pendiente de la serie activa (Parte 1 -> Parte 2 -> ... -> FINAL).
   - Corta al instante desde el archivo local (sin volver a descargar).
   - Renderiza 1080x1920 encuadre cine limpio (recorte 10% inferior para quitar texto quemado) +
     titular orgánico arriba + subtítulos limpios sincronizados abajo.
3. --list-series / --activate-series <id> / --delete-series <id>: control directo desde la UI web.
"""
import argparse
import hashlib
import json
import os
import re
import subprocess
import sys
import tempfile
import time
import urllib.request
from pathlib import Path

from suspense_analyzer import (
    BOT_TELL_RE,
    POWER_WORD_RE,
    VALID_MODES,
    VALID_MOMENT_TYPES,
    VALID_RENDER_ENGINES,
    VALID_SUSPENSE_LEVELS,
    _format_natural_question,
    analyze_audio_drama_curve,
    analyze_speech_pacing,
    clean_quote,
    compute_avg_suspense_score,
    extract_epic_moments,
    extract_power_words,
    normalize_mode,
    normalize_moment_type,
    normalize_render_engine,
    normalize_suspense_level,
    score_cliffhanger_line,
    score_narrative_text,
    score_window,
    segment_story_arc,
    select_climax_window,
)

PROJECT_DIR = Path(__file__).resolve().parent
DATA_DIR = PROJECT_DIR / "data"
INBOX_DIR = PROJECT_DIR / "cdrama_inbox"
QUEUE_FILE = DATA_DIR / "cdrama_series_queue.json"
BGM_FILE = DATA_DIR / "cdrama_bgm.mp3"
SFX_DIR = DATA_DIR / "sfx"
SFX_WHOOSH = SFX_DIR / "whoosh_in.wav"
SFX_BOOM = SFX_DIR / "boom_impact.wav"
SFX_POP = SFX_DIR / "pop_caption.wav"
REMOTION_PACK_SCRIPT = PROJECT_DIR / "remotion_studio" / "render_suspense_pack.mjs"
LLM_ENDPOINT = os.environ.get("P9X_LLM_ENDPOINT", "http://127.0.0.1:11434/v1/chat/completions")

WIDTH = 1080
HEIGHT = 1920
FPS = 30
OUTRO_FREEZE_SEC = 2.0
INTRO_OVERLAY_MIN_SEC = 2.6
INTRO_OVERLAY_MAX_SEC = 3.0


def _load_queue() -> dict:
    try:
        if QUEUE_FILE.exists():
            data = json.loads(QUEUE_FILE.read_text(encoding="utf-8"))
            if isinstance(data, dict) and isinstance(data.get("series"), list):
                return data
    except Exception:
        pass
    return {"series": [], "updated_at": ""}


def _save_queue(data: dict):
    DATA_DIR.mkdir(parents=True, exist_ok=True)
    data["updated_at"] = time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime())
    tmp = QUEUE_FILE.with_suffix(".json.tmp")
    tmp.write_text(json.dumps(data, ensure_ascii=False, indent=2), encoding="utf-8")
    os.replace(tmp, QUEUE_FILE)


def _ffprobe_info(video_path: Path) -> dict:
    cmd = [
        "ffprobe", "-v", "error",
        "-select_streams", "v:0",
        "-show_entries", "stream=width,height",
        "-show_entries", "format=duration",
        "-of", "json",
        str(video_path),
    ]
    res = subprocess.run(cmd, capture_output=True, text=True, check=True, timeout=25)
    j = json.loads(res.stdout or "{}")
    st = (j.get("streams") or [{}])[0]
    fmt = j.get("format") or {}
    return {
        "width": int(st.get("width") or 1280),
        "height": int(st.get("height") or 720),
        "duration": float(fmt.get("duration") or 0.0),
    }


def _parse_json3_subtitles(json3_path: Path) -> list[dict]:
    """Parsea subtítulos json3 de YouTube en frases limpias con timestamps exactos sin duplicados ni solapamientos."""
    raw = json.loads(json3_path.read_text(encoding="utf-8", errors="ignore"))
    events = raw.get("events") or []

    # Extraer palabras individuales con timestamp exacto (tStartMs + tOffsetMs)
    words = []
    for ev in events:
        t_start_ms = ev.get("tStartMs")
        if t_start_ms is None:
            continue
        d_dur_ms = int(ev.get("dDurationMs") or 2000)
        segs = ev.get("segs") or []
        if not segs:
            continue

        # Si el evento tiene múltiples segs con tOffsetMs, extraer palabra a palabra
        ev_words = []
        for seg in segs:
            txt = str(seg.get("utf8") or "")
            txt = txt.replace("\n", " ").strip()
            txt = re.sub(r"\[.*?\]", "", txt).strip()
            if not txt:
                continue
            off_ms = int(seg.get("tOffsetMs") or 0)
            w_start = (float(t_start_ms) + float(off_ms)) / 1000.0
            for tok in txt.split():
                if tok:
                    ev_words.append({"text": tok, "start": w_start})

        if not ev_words:
            continue
        ev_end = (float(t_start_ms) + float(d_dur_ms)) / 1000.0
        for idx, w in enumerate(ev_words):
            if idx + 1 < len(ev_words):
                nxt = ev_words[idx + 1]["start"]
                w["end"] = max(w["start"] + 0.08, nxt if nxt > w["start"] else w["start"] + 0.25)
            else:
                w["end"] = max(w["start"] + 0.15, min(ev_end, w["start"] + 0.65))
            words.append(w)

    if not words:
        return []

    # Ordenar y agrupar en bloques limpios de 3-5 palabras (max ~28 chars) respetando pausas > 0.6s
    words.sort(key=lambda x: x["start"])
    chunks = []
    cur = []
    for w in words:
        if cur:
            gap = w["start"] - cur[-1]["end"]
            cur_chars = sum(len(x["text"]) + 1 for x in cur)
            prev_ends_sent = bool(re.search(r"[.!?¿¡]$", cur[-1]["text"]))
            if gap > 0.55 or len(cur) >= 5 or (cur_chars + len(w["text"]) > 28) or (prev_ends_sent and len(cur) >= 2):
                chunks.append({
                    "start": cur[0]["start"],
                    "end": max(cur[-1]["end"], cur[0]["start"] + 0.25),
                    "text": " ".join(x["text"] for x in cur),
                })
                cur = []
        cur.append(w)
    if cur:
        chunks.append({
            "start": cur[0]["start"],
            "end": max(cur[-1]["end"], cur[0]["start"] + 0.25),
            "text": " ".join(x["text"] for x in cur),
        })

    # Garantizar cero solapamiento entre bloques consecutivos
    clean = []
    for ch in chunks:
        if clean and ch["start"] < clean[-1]["end"]:
            clean[-1]["end"] = max(clean[-1]["start"] + 0.12, ch["start"] - 0.03)
        if ch["end"] > ch["start"] + 0.08:
            clean.append(ch)
    return clean


def _parse_ts_sec(ts_str: str) -> float:
    parts = ts_str.strip().replace(",", ".").split(":")
    if len(parts) == 3:
        return float(parts[0]) * 3600.0 + float(parts[1]) * 60.0 + float(parts[2])
    if len(parts) == 2:
        return float(parts[0]) * 60.0 + float(parts[1])
    return float(parts[0])


def _parse_vtt_or_srt_subtitles(sub_path: Path) -> list[dict]:
    """Parsea subtítulos .vtt o .srt en bloques limpios sin solapamientos."""
    raw = sub_path.read_text(encoding="utf-8", errors="ignore")
    blocks = re.split(r"\r?\n\r?\n+", raw)
    ts_re = re.compile(r"(\d{1,2}:\d{2}:\d{2}[.,]\d{1,3}|\d{2}:\d{2}[.,]\d{1,3})\s*-->\s*(\d{1,2}:\d{2}:\d{2}[.,]\d{1,3}|\d{2}:\d{2}[.,]\d{1,3})")
    out = []
    for blk in blocks:
        lines = [ln.strip() for ln in blk.splitlines() if ln.strip()]
        if not lines:
            continue
        ts_idx = next((i for i, ln in enumerate(lines) if ts_re.search(ln)), None)
        if ts_idx is None:
            continue
        m = ts_re.search(lines[ts_idx])
        if not m:
            continue
        st = _parse_ts_sec(m.group(1))
        en = _parse_ts_sec(m.group(2))
        txt = " ".join(lines[ts_idx + 1:])
        txt = re.sub(r"<[^>]+>|\[.*?\]", " ", txt)
        txt = re.sub(r"\s+", " ", txt).strip()
        if not txt or en <= st + 0.08:
            continue
        if out and st < out[-1]["end"]:
            out[-1]["end"] = max(out[-1]["start"] + 0.10, st - 0.02)
        out.append({"start": round(st, 3), "end": round(en, 3), "text": txt})
    return out


def _load_any_subtitles(sub_path: Path | None) -> list[dict]:
    """Carga subtítulos .json3, .vtt, .srt o intervalos acústicos .segments.json."""
    if not sub_path or not sub_path.exists():
        return []
    name = sub_path.name.lower()
    try:
        if name.endswith(".segments.json"):
            data = json.loads(sub_path.read_text(encoding="utf-8"))
            return data if isinstance(data, list) else []
        if name.endswith(".json3"):
            return _parse_json3_subtitles(sub_path)
        if name.endswith(".vtt") or name.endswith(".srt"):
            return _parse_vtt_or_srt_subtitles(sub_path)
    except Exception:
        return []
    return []


def _detect_speech_segments_ffmpeg(video_path: Path, total_dur: float) -> list[dict]:
    """Extrae intervalos reales de habla con FFmpeg silencedetect para series sin subtítulos (ej. Dailymotion)."""
    cmd = [
        "ffmpeg", "-hide_banner", "-vn",
        "-i", str(video_path),
        "-af", "silencedetect=noise=-32dB:d=0.36",
        "-f", "null", "-",
    ]
    res = subprocess.run(cmd, capture_output=True, text=True, timeout=360)
    log = res.stderr or ""
    s_starts = [float(x) for x in re.findall(r"silence_start:\s*([0-9.]+)", log)]
    s_ends = [float(x) for x in re.findall(r"silence_end:\s*([0-9.]+)", log)]

    silences = []
    for i, st in enumerate(s_starts):
        en = s_ends[i] if i < len(s_ends) else total_dur
        if en > st:
            silences.append((st, min(total_dur, en)))

    speech_chunks = []
    cur = 0.0
    for s_st, s_en in silences:
        if s_st - cur >= 0.18:
            # Dividir frases largas (>3.6s) en sub-bloques continuos para puntos finos de corte
            pos = cur
            while pos < s_st - 0.15:
                nxt = min(s_st, pos + 2.8)
                if s_st - nxt < 0.6:
                    nxt = s_st
                speech_chunks.append({"start": round(pos, 3), "end": round(nxt, 3), "text": ""})
                pos = nxt
        cur = max(cur, s_en)
    if total_dur - cur >= 0.18:
        pos = cur
        while pos < total_dur - 0.15:
            nxt = min(total_dur, pos + 2.8)
            if total_dur - nxt < 0.6:
                nxt = total_dur
            speech_chunks.append({"start": round(pos, 3), "end": round(nxt, 3), "text": ""})
            pos = nxt

    return speech_chunks


_WHISPER_MODEL = None


def _transcribe_episode_whisper(video_path: Path, start_sec: float, end_sec: float) -> list[dict]:
    """Transcribe en segundos el audio de un episodio (~1-2 min) con faster-whisper int8 para obtener diálogo exacto."""
    global _WHISPER_MODEL
    dur = max(5.0, end_sec - start_sec)
    try:
        import wave
        import numpy as np
        from faster_whisper import WhisperModel
    except Exception:
        return []

    with tempfile.TemporaryDirectory(prefix="p9x_whisper_") as tmpd:
        wav_path = Path(tmpd) / "ep_audio.wav"
        subprocess.run(
            [
                "ffmpeg", "-y", "-v", "error",
                "-ss", f"{start_sec:.2f}",
                "-t", f"{dur:.2f}",
                "-i", str(video_path),
                "-vn", "-ac", "1", "-ar", "16000", "-c:a", "pcm_s16le",
                str(wav_path),
            ],
            check=True,
            timeout=45,
        )
        with wave.open(str(wav_path), "rb") as wf:
            pcm_bytes = wf.readframes(wf.getnframes())
        audio_np = np.frombuffer(pcm_bytes, dtype=np.int16).astype(np.float32) / 32768.0
        if audio_np.size < 1600:
            return []

        if _WHISPER_MODEL is None:
            _WHISPER_MODEL = WhisperModel("base", device="cpu", compute_type="int8", cpu_threads=6)

        segments, _ = _WHISPER_MODEL.transcribe(
            audio_np,
            language="es",
            beam_size=2,
            vad_filter=True,
            word_timestamps=True,
        )

        words = []
        for seg in segments:
            if getattr(seg, "words", None):
                for w in seg.words:
                    wt = str(w.word or "").strip()
                    if wt:
                        words.append({
                            "text": wt,
                            "start": round(start_sec + float(w.start), 3),
                            "end": round(start_sec + max(float(w.start) + 0.08, float(w.end)), 3),
                        })
            else:
                st_t = str(seg.text or "").strip()
                if st_t:
                    words.append({
                        "text": st_t,
                        "start": round(start_sec + float(seg.start), 3),
                        "end": round(start_sec + max(float(seg.start) + 0.20, float(seg.end)), 3),
                    })

    if not words:
        return []

    chunks = []
    cur = []
    for w in words:
        if cur:
            gap = w["start"] - cur[-1]["end"]
            cur_chars = sum(len(x["text"]) + 1 for x in cur)
            prev_ends = bool(re.search(r"[.!?¿¡…]$", cur[-1]["text"]))
            if gap > 0.48 or len(cur) >= 5 or (cur_chars + len(w["text"]) > 30) or (prev_ends and len(cur) >= 2):
                chunks.append({
                    "start": cur[0]["start"],
                    "end": max(cur[-1]["end"], cur[0]["start"] + 0.22),
                    "text": " ".join(x["text"] for x in cur),
                })
                cur = []
        cur.append(w)
    if cur:
        chunks.append({
            "start": cur[0]["start"],
            "end": max(cur[-1]["end"], cur[0]["start"] + 0.22),
            "text": " ".join(x["text"] for x in cur),
        })

    clean = []
    for ch in chunks:
        if clean and ch["start"] < clean[-1]["end"]:
            clean[-1]["end"] = max(clean[-1]["start"] + 0.10, ch["start"] - 0.02)
        if ch["end"] > ch["start"] + 0.08:
            clean.append(ch)
    return clean


DEFAULT_SPEED = 1.30
DEFAULT_CLIP_SEC = 66
SILENCE_GAP_SEC = 0.35
TEASER_SPEED = 1.23
HOOK_DISPLAY_SEC = 2.8

CLIFFHANGER_WORDS_RE = re.compile(
    r"\b(presidente|jefa?|dueñ[oa]|millonari[oa]|billonari[oa]|millones|despedid[oa]|divorci[oa]|"
    r"casar(?:me|se|te)|embaraz[oa]|hij[oa]|padre|madre|cirug[ií]a|hospital|morir|muert[eo]|"
    r"arrod[ií]lla(?:te|nse|r[áe])|ruegue|c[aá]llate|imposible|qui[eé]n\s+eres|qui[eé]n\s+te\s+crees|"
    r"verdad|secreto|contrato|polic[ií]a|guardias|qu[ií]tensel[ao]|qu[ií]tatelo|desnud[oa]|"
    r"fuera\s+de\s+aqu[ií]|largo\s+de|c[aá]rcel|venganza|ruina|quiebra|traici[oó]n|arrepentir[áa]s|"
    r"perd[oó]n|jam[aá]s|nunca|idiota|verg[üu]enza|rid[ií]culo)\b",
    re.IGNORECASE,
)


def _build_active_segments(
    subs: list[dict],
    start_sec: float,
    end_sec: float,
    trim_silence: bool = True,
    max_gap: float = SILENCE_GAP_SEC,
) -> list[tuple[float, float]]:
    """Construye intervalos hablados activos recortando pausas >0.35s sin morder sílabas."""
    st = max(0.0, float(start_sec))
    en = max(st + 1.0, float(end_sec))
    if not trim_silence or not subs:
        return [(round(st, 3), round(en, 3))]

    in_range = [s for s in subs if s["end"] > st + 0.05 and s["start"] < en - 0.05]
    if not in_range:
        return [(round(st, 3), round(en, 3))]

    merged: list[list[float]] = []
    for idx, s in enumerate(in_range):
        prev_end = in_range[idx - 1]["end"] if idx > 0 else st
        next_start = in_range[idx + 1]["start"] if idx + 1 < len(in_range) else en
        gap_before = s["start"] - prev_end
        gap_after = next_start - s["end"]

        # Paddings ágiles: conserva consonantes y breves cambios de plano sin aire muerto
        pad_b = 0.22 if gap_before > 3.5 else 0.08
        pad_a = 0.28 if gap_after > 3.5 else 0.13
        if idx == len(in_range) - 1:
            pad_a = max(pad_a, 0.45)  # reacción facial final del cliffhanger

        a = max(st, s["start"] - pad_b)
        b = min(en, s["end"] + pad_a)
        if b <= a + 0.05:
            continue

        if merged and (a - merged[-1][1]) <= max_gap:
            merged[-1][1] = max(merged[-1][1], b)
        else:
            merged.append([a, b])

    if not merged:
        return [(round(st, 3), round(en, 3))]

    # Permitir hasta 110 sub-segmentos para no re-introducir silencios largos en episodios densos
    while len(merged) > 110:
        min_idx = min(range(len(merged) - 1), key=lambda i: merged[i + 1][0] - merged[i][1])
        merged[min_idx][1] = merged[min_idx + 1][1]
        merged.pop(min_idx + 1)

    return [(round(x[0], 3), round(x[1], 3)) for x in merged if x[1] - x[0] >= 0.12]


def _score_cliffhanger(text: str, gap_after: float) -> float:
    """Puntúa qué tan potente es una frase como cierre de episodio (cliffhanger)."""
    t = (text or "").strip()
    if not t:
        return 0.0
    score = 0.0
    if t.endswith("?"):
        score += 3.4
    elif t.endswith("!"):
        score += 2.8
    elif t.endswith("...") or t.endswith("…"):
        score += 2.1
    elif t.endswith("."):
        score += 0.8

    if CLIFFHANGER_WORDS_RE.search(t):
        score += 2.6
    if gap_after >= 0.65:
        score += min(2.0, gap_after * 0.85)
    return score


def _select_climax_teaser(subs: list[dict], start_sec: float, end_sec: float) -> dict | None:
    """Elige la ventana más explosiva del episodio (2.6–4.2s brutos -> ~3s) para el Flash-Forward inicial."""
    if not subs or (end_sec - start_sec) < 22.0:
        return None
    min_start = start_sec + 7.5
    max_end = end_sec - 1.0
    in_ep = [s for s in subs if s["start"] >= min_start and s["end"] <= max_end]
    if len(in_ep) < 2:
        return None

    best = None
    best_score = -999.0
    ep_span = max(1.0, end_sec - start_sec)

    for i in range(len(in_ep)):
        prev_gap = (in_ep[i]["start"] - in_ep[i - 1]["end"]) if i > 0 else 1.0
        prev_punct = bool(re.search(r"[.!?…]$", in_ep[i - 1]["text"])) if i > 0 else True
        clean_entry = (i == 0) or (prev_gap >= 0.26) or prev_punct

        for j in range(i, min(len(in_ep), i + 6)):
            w_st = in_ep[i]["start"]
            w_en = in_ep[j]["end"]
            span = w_en - w_st
            if span < 2.5:
                continue
            if span > 4.3:
                break

            # Descartar ventanas con huecos muertos internos > 1.0s
            max_internal_gap = 0.0
            for k in range(i, j):
                max_internal_gap = max(max_internal_gap, in_ep[k + 1]["start"] - in_ep[k]["end"])
            if max_internal_gap > 1.05:
                break

            joined = " ".join(in_ep[k]["text"] for k in range(i, j + 1)).strip()
            if len(joined) < 16:
                continue

            next_gap = (in_ep[j + 1]["start"] - w_en) if (j + 1 < len(in_ep)) else 1.0
            ends_clean = bool(re.search(r"[.!?…]$", in_ep[j]["text"])) or (next_gap >= 0.28)

            sc = 0.0
            if clean_entry:
                sc += 2.2
            if ends_clean:
                sc += 2.8
            hits = CLIFFHANGER_WORDS_RE.findall(joined)
            sc += min(7.5, len(hits) * 2.6)
            if "!" in joined or "¡" in joined:
                sc += 2.0
            if "?" in joined or "¿" in joined:
                sc += 1.6
            # Preferir momentos de mitad/clímax del episodio para generar efecto Zeigarnik real
            pos_ratio = (w_st - start_sec) / ep_span
            if 0.22 <= pos_ratio <= 0.92:
                sc += 1.4
            # Preferir cercanía a ~3.4s brutos (~2.8s en pantalla)
            sc -= abs(span - 3.4) * 0.65

            if sc > best_score:
                best_score = sc
                pad_st = max(start_sec, w_st - 0.10)
                pad_en = min(end_sec, w_en + min(0.24, max(0.12, next_gap * 0.4)))
                best = {
                    "start_sec": round(pad_st, 3),
                    "end_sec": round(pad_en, 3),
                    "raw_dur": round(pad_en - pad_st, 3),
                    "out_dur": round((pad_en - pad_st) / TEASER_SPEED, 3),
                    "text": joined,
                    "score": round(sc, 2),
                }

    return best


def _compute_sequential_parts(
    total_dur: float,
    subs: list[dict],
    clip_sec: int = DEFAULT_CLIP_SEC,
    start_cursor: float | None = None,
    start_part_idx: int = 1,
    speed: float = DEFAULT_SPEED,
    trim_silence: bool = True,
) -> list[dict]:
    """Divide la serie en partes ágiles (60–75s finales con teaser): sin pausas >0.35s + 1.30x + corte en Cliffhanger."""
    clip_sec = max(35, min(115, int(clip_sec or DEFAULT_CLIP_SEC)))
    speed = max(1.0, min(1.5, float(speed or DEFAULT_SPEED)))
    parts = []
    cursor = float(start_cursor) if start_cursor is not None else (2.0 if total_dur > 40 else 0.0)
    part_idx = int(start_part_idx)

    while cursor < total_dur - 12.0:
        if not subs or not trim_silence:
            raw_target = clip_sec * speed
            ideal_end = cursor + raw_target
            end_sec = total_dur if (total_dur - ideal_end < 25.0) else min(total_dur, ideal_end)
            out_dur = (end_sec - cursor) / speed
            cliff_txt = ""
        else:
            rem_segs = _build_active_segments(subs, cursor, total_dur, trim_silence=True)
            rem_out_dur = sum(b - a for a, b in rem_segs) / speed
            if rem_out_dur <= clip_sec + 16.0:
                end_sec = total_dur
                out_dur = rem_out_dur
                last_sub = next((s for s in reversed(subs) if s["start"] >= cursor), None)
                cliff_txt = last_sub["text"] if last_sub else ""
            else:
                # Restar ~3s del Flash-Forward para que la duración total quede en el rango objetivo (ej. 60-75s)
                body_target = max(32.0, float(clip_sec) - 3.0)
                min_out = max(30.0, body_target - 8.0)
                max_out = body_target + 8.0
                cand_subs = [i for i, s in enumerate(subs) if s["end"] > cursor + 18.0]

                best_cut = min(total_dur, cursor + body_target * speed * 1.35)
                best_score = -999.0
                best_txt = ""

                # Evaluar acumulador incremental de habla activa con los mismos umbrales de _build_active_segments
                acc_active = 0.0
                prev_b = cursor
                in_win_found = False

                for idx in cand_subs:
                    s = subs[idx]
                    gap_b = s["start"] - prev_b
                    pad_b = 0.22 if gap_b > 3.5 else 0.08
                    next_st = subs[idx + 1]["start"] if idx + 1 < len(subs) else total_dur
                    gap_a = max(0.0, next_st - s["end"])
                    pad_a = 0.28 if gap_a > 3.5 else 0.13

                    seg_a = max(cursor, s["start"] - pad_b)
                    seg_b = min(total_dur, s["end"] + pad_a)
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
                    cliff_sc = _score_cliffhanger(s["text"], gap_a)
                    dist_pen = abs(cur_out - body_target) * 0.11
                    sc = cliff_sc - dist_pen
                    if sc > best_score:
                        best_score = sc
                        best_cut = min(total_dur, s["end"] + min(0.50, max(0.22, gap_a * 0.40)))
                        best_txt = s["text"]

                    if cur_out > max_out + 9.0:
                        break

                end_sec = min(total_dur, max(cursor + 32.0, best_cut))
                segs_part = _build_active_segments(subs, cursor, end_sec, trim_silence=True)
                teaser_est = _select_climax_teaser(subs, cursor, end_sec)
                out_dur = (sum(b - a for a, b in segs_part) / speed) + (teaser_est["out_dur"] if teaser_est else 0.0)
                cliff_txt = best_txt

        parts.append({
            "part": part_idx,
            "start_sec": round(cursor, 2),
            "end_sec": round(end_sec, 2),
            "raw_span_sec": round(end_sec - cursor, 1),
            "duration_sec": round(out_dur, 1),
            "cliffhanger": cliff_txt[:90],
            "uploaded": False,
            "uploaded_at": "",
        })
        cursor = end_sec
        part_idx += 1

    return parts


def _norm_handle(handle: str) -> str:
    return re.sub(r"[^a-z0-9._]", "", str(handle or "").strip().lstrip("@").lower())


def _normalize_part_item(p: dict, fallback_idx: int = 1) -> dict:
    """Devuelve una parte/momento con defaults seguros (100% retrocompatible con series legacy)."""
    part_no = int(p.get("part") or fallback_idx)
    cliff = str(p.get("cliffhanger") or p.get("cliffhanger_quote") or "").strip()
    raw_sc = p.get("suspense_score")
    score_val = int(raw_sc) if raw_sc is not None and str(raw_sc).strip() != "" else None
    out = dict(p)
    out["part"] = part_no
    out["start_sec"] = round(float(p.get("start_sec") or 0.0), 2)
    out["end_sec"] = round(float(p.get("end_sec") or 0.0), 2)
    out["duration_sec"] = round(float(p.get("duration_sec") or max(0.0, out["end_sec"] - out["start_sec"])), 1)
    out["cliffhanger"] = cliff[:90]
    out["cliffhanger_quote"] = str(p.get("cliffhanger_quote") or cliff)[:90]
    out["suspense_score"] = score_val
    out["moment_type"] = str(p.get("moment_type") or "")
    out["story_beat"] = str(p.get("story_beat") or "")
    out["hook_question"] = str(p.get("hook_question") or "")
    out["prev_recap"] = str(p.get("prev_recap") or "")
    out["climax_sec"] = float(p["climax_sec"]) if p.get("climax_sec") is not None else None
    out["uploaded"] = bool(p.get("uploaded", False))
    out["uploaded_at"] = str(p.get("uploaded_at") or "")
    return out


def _series_summary(entry: dict) -> dict:
    """Resume una entrada de serie (sin lista `parts`) rellenando defaults de modo/suspenso/motor para legacy."""
    out = {k: v for k, v in entry.items() if k != "parts"}
    parts = entry.get("parts") or []
    out["mode"] = normalize_mode(entry.get("mode"), default="story_arc")
    out["suspense_level"] = normalize_suspense_level(entry.get("suspense_level"), default="high")
    out["render_engine"] = normalize_render_engine(entry.get("render_engine"), default="hybrid_remotion")
    out["max_moments"] = max(1, min(40, int(entry.get("max_moments") or 12)))
    if entry.get("avg_suspense_score") is not None:
        out["avg_suspense_score"] = int(entry["avg_suspense_score"])
    else:
        out["avg_suspense_score"] = compute_avg_suspense_score(parts)
    return out


def _build_mode_parts(
    total_dur: float,
    subs: list[dict],
    video_path: Path | None,
    mode: str = "story_arc",
    clip_sec: int = DEFAULT_CLIP_SEC,
    speed: float = DEFAULT_SPEED,
    trim_silence: bool = True,
    suspense_level: str = "high",
    max_moments: int = 15,
    start_cursor: float | None = None,
    start_part_idx: int = 1,
    prev_story_beat: str = "",
    uploaded_ranges: list[tuple[float, float]] | None = None,
    series_title: str = "",
    use_llm: bool = True,
) -> list[dict]:
    """Ejecuta el analizador multi-señal en modo `story_arc` o `epic_moments`."""
    eff_mode = normalize_mode(mode, default="story_arc")
    eff_level = normalize_suspense_level(suspense_level, default="high")
    audio_curve = analyze_audio_drama_curve(video_path, total_dur=total_dur) if video_path else []

    if eff_mode == "epic_moments":
        req_max = max(1, min(40, int(max_moments or 15)))
        # Solicitar margen extra si hay rangos ya subidos que debemos excluir
        extra = len(uploaded_ranges or [])
        cands = extract_epic_moments(
            total_dur=total_dur,
            subs=subs,
            audio_curve=audio_curve,
            clip_sec=clip_sec,
            max_moments=min(40, req_max + extra),
            start_cursor=0.0,
            start_part_idx=start_part_idx,
            speed=speed,
            trim_silence=trim_silence,
            suspense_level=eff_level,
            out_intro_sec=2.8,
            out_outro_sec=OUTRO_FREEZE_SEC,
            use_llm=use_llm,
            series_title=series_title,
            llm_endpoint=LLM_ENDPOINT,
        )
        if uploaded_ranges:
            filtered = []
            for m in cands:
                mst, men = float(m["start_sec"]), float(m["end_sec"])
                overlaps_uploaded = any(not (men <= ust + 2.0 or mst >= uen - 2.0) for ust, uen in uploaded_ranges)
                if not overlaps_uploaded:
                    filtered.append(m)
                if len(filtered) >= req_max:
                    break
            cands = filtered
        else:
            cands = cands[:req_max]
        for idx, m in enumerate(cands):
            m["rank"] = idx + 1
            m["part"] = int(start_part_idx) + idx
        return cands

    return segment_story_arc(
        total_dur=total_dur,
        subs=subs,
        audio_curve=audio_curve,
        clip_sec=clip_sec,
        start_cursor=start_cursor,
        start_part_idx=start_part_idx,
        speed=speed,
        trim_silence=trim_silence,
        suspense_level=eff_level,
        prev_story_beat=prev_story_beat,
        out_intro_sec=2.8,
        out_outro_sec=OUTRO_FREEZE_SEC,
        use_llm=use_llm,
        series_title=series_title,
        llm_endpoint=LLM_ENDPOINT,
    )


def ingest_full_series(
    url: str,
    custom_title: str = "",
    clip_sec: int = DEFAULT_CLIP_SEC,
    burn_subs: bool = False,
    speed: float = DEFAULT_SPEED,
    trim_silence: bool = True,
    target_handle: str = "",
    mode: str = "story_arc",
    suspense_level: str = "high",
    render_engine: str = "hybrid_remotion",
    max_moments: int = 15,
    use_llm: bool = True,
) -> dict:
    """Descarga una serie/novela o video largo COMPLETO + análisis multi-señal de suspenso y genera sus partes/momentos."""
    INBOX_DIR.mkdir(parents=True, exist_ok=True)
    clean_url = str(url or "").strip()
    if not clean_url:
        raise ValueError("Falta --url para agregar la serie.")

    eff_mode = normalize_mode(mode, default="story_arc")
    eff_level = normalize_suspense_level(suspense_level, default="high")
    eff_engine = normalize_render_engine(render_engine, default="hybrid_remotion")
    eff_max_moments = max(1, min(40, int(max_moments or 15)))

    m_dai = re.match(r"^https?://(?:www\.)?dai\.ly/([a-zA-Z0-9]+)", clean_url, re.IGNORECASE)
    if m_dai:
        clean_url = f"https://www.dailymotion.com/video/{m_dai.group(1)}"
    is_dm = bool(re.search(r"(?:dailymotion\.com|dai\.ly)/", clean_url, re.IGNORECASE))
    is_yt = bool(re.search(r"(?:youtube\.com|youtu\.be)/", clean_url, re.IGNORECASE))

    # 1. Metadatos del video (soporta YouTube, Dailymotion, Twitch, podcasts y cualquier fuente yt-dlp)
    meta_res = subprocess.run(
        ["yt-dlp", "--dump-single-json", "--no-warnings", "--no-playlist", clean_url],
        capture_output=True, text=True, timeout=55,
    )
    if meta_res.returncode != 0 or not meta_res.stdout.strip():
        raise RuntimeError(f"No se pudo leer el video: {(meta_res.stderr or '')[:220]}")
    meta = json.loads(meta_res.stdout)
    platform = "dailymotion" if is_dm else ("youtube" if is_yt else str(meta.get("extractor_key") or "video").lower())
    raw_id = str(meta.get("id") or hashlib.md5(clean_url.encode()).hexdigest()[:10]).strip()
    vid_id = f"dm_{raw_id}" if (is_dm and not raw_id.startswith("dm_")) else raw_id
    raw_title = str(custom_title or meta.get("title") or f"Serie {vid_id}").strip()
    clean_title = re.sub(r"[\[\(【].*?[\]\)】]|#\S+", " ", raw_title)
    clean_title = re.sub(r"\s+", " ", clean_title).strip()[:62] or f"Serie {vid_id}"

    video_path = INBOX_DIR / f"series_{vid_id}.mp4"
    sub_base = INBOX_DIR / f"series_{vid_id}"

    # 2. Intentar descargar subtítulos nativos (.json3 / .vtt / .srt) si existen
    sub_fmt = "vtt/srt/best" if is_dm else "json3/vtt/srt"
    subprocess.run(
        [
            "yt-dlp", "--skip-download", "--no-playlist", "--no-warnings",
            "--write-sub", "--write-auto-sub",
            "--sub-lang", "es-orig,es,es-419,es-MX,es-ES,en",
            "--sub-format", sub_fmt,
            "-o", str(sub_base),
            clean_url,
        ],
        capture_output=True, text=True, timeout=60,
    )
    cand_subs = (
        sorted(INBOX_DIR.glob(f"series_{vid_id}*.json3"))
        + sorted(INBOX_DIR.glob(f"series_{vid_id}*.vtt"))
        + sorted(INBOX_DIR.glob(f"series_{vid_id}*.srt"))
    )
    sub_path = cand_subs[0] if cand_subs else None
    subs = _load_any_subtitles(sub_path) if sub_path else []
    has_text_subs = bool(subs)

    # 3. Descargar video COMPLETO (soporta HTTPS MP4 en YouTube y HLS m3u8 multi-hilo en Dailymotion/otros)
    if not video_path.exists():
        if is_dm or not is_yt:
            fmt_sel = (
                "bestvideo[width<=1080][height<=1920]+bestaudio/"
                "best[width<=1080][height<=1920]/"
                "best"
            )
        else:
            fmt_sel = (
                "bestvideo[width<=1080][height<=1920][filesize<2500M][protocol=https][ext=mp4]+bestaudio[language^=es][ext=m4a]/"
                "bestvideo[width<=1080][height<=1920][protocol=https][ext=mp4]+bestaudio[language^=es][ext=m4a]/"
                "bestvideo[width<=1080][height<=1920][filesize<2500M][protocol=https][ext=mp4]+bestaudio[ext=m4a]/"
                "bestvideo[height<=1080][protocol=https][ext=mp4]+bestaudio[language^=es][ext=m4a]/"
                "bestvideo[height<=1080][protocol=https][ext=mp4]+bestaudio[ext=m4a]/"
                "best[width<=1080][height<=1920][ext=mp4]/best"
            )
        dl_cmd = [
            "yt-dlp",
            "--no-playlist",
            "--no-warnings",
            "-N", "12" if is_dm else "4",
            "-f", fmt_sel,
            "--merge-output-format", "mp4",
            "-o", str(video_path),
            clean_url,
        ]
        dl = subprocess.run(dl_cmd, capture_output=True, text=True, timeout=1500)
        if dl.returncode != 0 or not video_path.exists():
            raise RuntimeError(f"Error descargando video completo: {(dl.stderr or '')[:240]}")

    info = _ffprobe_info(video_path)
    total_dur = float(info["duration"] or 0.0)
    if total_dur < 25.0:
        raise RuntimeError("El video descargado es demasiado corto (<25s).")

    # 4. Si no trae subtítulos (típico en Dailymotion/gameplay), extraer pausas reales con FFmpeg silencedetect
    audio_segmented = False
    if not subs:
        seg_path = INBOX_DIR / f"series_{vid_id}.segments.json"
        if seg_path.exists():
            subs = _load_any_subtitles(seg_path)
        if not subs:
            subs = _detect_speech_segments_ffmpeg(video_path, total_dur)
            if subs:
                seg_path.write_text(json.dumps(subs, ensure_ascii=False), encoding="utf-8")
        if subs:
            sub_path = seg_path
            audio_segmented = True

    speed = max(1.0, min(1.5, float(speed or DEFAULT_SPEED)))
    parts = _build_mode_parts(
        total_dur=total_dur,
        subs=subs,
        video_path=video_path,
        mode=eff_mode,
        clip_sec=clip_sec,
        speed=speed,
        trim_silence=bool(trim_silence),
        suspense_level=eff_level,
        max_moments=eff_max_moments,
        series_title=clean_title,
        use_llm=use_llm,
    )
    avg_score = compute_avg_suspense_score(parts)

    q = _load_queue()
    series_list = q.get("series") or []
    norm_target = _norm_handle(target_handle)
    series_list = [s for s in series_list if s.get("id") != vid_id]
    has_active = any(
        s.get("status") == "active" and _norm_handle(s.get("target_handle", "")) == norm_target
        for s in series_list
    )

    now_iso = time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime())
    entry = {
        "id": vid_id,
        "platform": platform,
        "title": clean_title,
        "url": clean_url,
        "target_handle": norm_target,
        "mode": eff_mode,
        "suspense_level": eff_level,
        "render_engine": eff_engine,
        "max_moments": eff_max_moments,
        "avg_suspense_score": avg_score,
        "analyzed_at": now_iso,
        "video_file": video_path.name,
        "sub_file": sub_path.name if sub_path else "",
        "burn_subs": bool(burn_subs),
        "speed": round(speed, 2),
        "trim_silence": bool(trim_silence),
        "width": info["width"],
        "height": info["height"],
        "total_duration_sec": round(total_dur, 1),
        "clip_sec": int(clip_sec),
        "total_parts": len(parts),
        "uploaded_parts": 0,
        "next_part": 1,
        "has_subs": has_text_subs,
        "audio_segmented": audio_segmented,
        "status": "queued" if has_active else "active",
        "created_at": now_iso,
        "parts": parts,
    }
    series_list.append(entry)
    q["series"] = series_list
    _save_queue(q)

    return {
        "ok": True,
        "series": _series_summary(entry),
        "total_parts": len(parts),
        "mode": eff_mode,
        "suspense_level": eff_level,
        "render_engine": eff_engine,
        "avg_suspense_score": avg_score,
        "has_subs": has_text_subs,
        "audio_segmented": audio_segmented,
        "burn_subs": bool(burn_subs),
        "speed": round(speed, 2),
        "trim_silence": bool(trim_silence),
    }


def _fmt_ass_ts(sec: float) -> str:
    sec = max(0.0, sec)
    h = int(sec // 3600)
    m = int((sec % 3600) // 60)
    s = sec % 60
    return f"{h}:{m:02d}:{s:05.2f}"


def _esc_ass(txt: str) -> str:
    return txt.replace("\\", "").replace("{", "(").replace("}", ")").replace("\n", " ").strip()


def _format_hook_two_lines(hook_text: str) -> str:
    """Divide el titular gancho en 2 líneas balanceadas (blanco + dorado cine) para impacto instantáneo."""
    clean = _esc_ass(re.sub(r"\s+", " ", (hook_text or "").strip()).upper())
    words = clean.split()
    if len(words) <= 3 or len(clean) <= 24:
        return f"{{\\fad(100,260)\\c&H0038E2FF&}}{clean}"
    target = len(clean) / 2.0
    best_split = max(1, len(words) // 2)
    best_diff = 999.0
    acc = 0
    for i in range(1, len(words)):
        acc += len(words[i - 1]) + (1 if i > 1 else 0)
        diff = abs(acc - target)
        if diff < best_diff:
            best_diff = diff
            best_split = i
    line1 = " ".join(words[:best_split])
    line2 = " ".join(words[best_split:])
    return f"{{\\fad(100,260)}}{line1}\\N{{\\c&H0038E2FF&}}{line2}"


def _clean_llm_json(raw: str) -> dict:
    txt = str(raw or "")
    txt = re.sub(r"<think>[\s\S]*?</think>", "", txt, flags=re.IGNORECASE)
    if "</think>" in txt:
        txt = txt.split("</think>", 1)[-1]
    txt = txt.strip()
    m = re.search(r"\{[\s\S]*\}", txt)
    if not m:
        return {}
    try:
        return json.loads(m.group(0))
    except Exception:
        return {}


_FALLBACK_HOOKS_POOL = [
    "COMETIERON EL PEOR ERROR SIN SABER QUIÉN ERA",
    "SE BURLARON DE ÉL SIN IMAGINAR SU VERDADERO PODER",
    "NADIE EN LA SALA ESPERABA ESTA REACCIÓN",
    "LO SUBESTIMARON Y AHORA PAGARÁN LAS CONSECUENCIAS",
    "UN SOLO GESTO CAMBIÓ EL DESTINO DE TODOS",
    "CREYERON HABER GANADO HASTA QUE SE SUPO LA VERDAD",
    "LO HUMILLARON EN PÚBLICO SIN SABER SU IDENTIDAD",
    "NADIE IMAGINÓ LO QUE ESTABA A PUNTO DE REVELAR",
    "EL SILENCIO EN LA SALA LO DIJO TODO",
    "DESPRECIARON A LA PERSONA EQUIVOCADA",
    "CUANDO TODOS REÍAN, LA VERDAD SALIÓ A LA LUZ",
    "NO SABÍAN QUE ACABABAN DE CAVAR SU PROPIA TUMBA",
    "UNA SOLA FRASE BASTÓ PARA CALLAR A TODOS",
    "SE CREÍAN DUEÑOS DE TODO HASTA ESTE INSTANTE",
    "EL SECRETO QUE NADIE QUERÍA QUE SE DESCUBRIERA",
    "PENSARON QUE NO SE ATREVERÍA A RESPONDER",
    "EN UN SEGUNDO PASARON DE BURLARSE A TEMBLAR",
    "LA TRAICIÓN QUE NADIE VIO VENIR EN ESTA ESCENA",
]

_FALLBACK_CAPTIONS_POOL = [
    "Nadie en la sala imaginaba con quién se estaban metiendo realmente 😳 ¿Qué harías tú en su lugar?",
    "Se creían intocables hasta que llegó este momento 🔥 ¿Crees que actuó bien?",
    "La cara que pusieron cuando entendieron su error no tiene precio 😱 ¿Esperabas este giro?",
    "Subestimar a alguien en silencio siempre sale caro 👀 ¿Qué crees que pasará ahora?",
    "Un segundo bastó para que cambiara toda la historia 💥 ¿De qué lado estás tú?",
    "Todos se reían al principio, pero nadie se imaginó el final 😳 ¿Tú lo perdonarías?",
    "A veces el que menos habla es el que tiene todo el poder 🔥 ¿Qué harías si fueras él?",
    "Justo cuando pensaban que habían ganado, todo dio un giro inesperado 😱 ¿Te lo esperabas?",
    "Hay verdades que duelen más cuando se descubren frente a todos 👀 ¿Merecían esa lección?",
    "El karma nunca llega tarde en estas historias 💥 ¿Qué opinas de esta escena?",
    "Nadie se atrevió a decir una palabra después de esto 😳 ¿Tú qué habrías respondido?",
    "Lo trataron como si no valiera nada sin saber quién era realmente 🔥 ¿Seguirá la venganza?",
    "Qué frialdad para aguantar todo sin perder la calma 😱 ¿Tú habrías explotado antes?",
    "En cuanto dijo esa frase se les borró la sonrisa de golpe 👀 ¿Viste venir esa reacción?",
    "No hay peor error que humillar a quien guarda silencio 😳 ¿Crees que les dará otra oportunidad?",
    "Se les cayó la máscara justo frente a las personas equivocadas 💥 ¿Merecían quedar expuestos así?",
    "De la burla al pánico en menos de cinco segundos 🔥 ¿Qué harías tú con ese poder?",
    "A veces una sola decisión cambia el destino de toda la familia 😱 ¿Crees que hizo lo correcto?",
    "Nadie esperaba que guardara ese as bajo la manga 👀 ¿Qué pasará en el próximo encuentro?",
    "Qué momento tan incómodo para los que juraban tener el control 😳 ¿Se lo tenían merecido?",
    "Cuando la mentira se derrumba en público no hay donde esconderse 💥 ¿Tú los perdonarías?",
    "Pensaron que podían aplastarlo sin consecuencias y les salió al revés 🔥 ¿Cómo terminará esto?",
    "Esa mirada al final dejó claro que esto apenas comienza 😱 ¿Qué crees que hará ahora?",
    "Pocas escenas dan tanta satisfacción cuando se descubre la verdad 👀 ¿Te sorprendió ese cierre?",
]

_KEYWORD_FALLBACK_VARIANTS = {
    "uniforme": [
        (
            "LO HUMILLARON QUITÁNDOLE HASTA EL UNIFORME",
            "Lo humillaron frente a toda la oficina sin imaginar con quién hablaban 😳 ¿Qué habrías hecho tú?",
        ),
        (
            "CREYERON HUMILLARLO EN PÚBLICO Y SE EQUIVOCARON",
            "Quisieron quitarle la dignidad delante de todos sin saber quién mandaba realmente 🔥 ¿Tú lo dejarías pasar?",
        ),
        (
            "LO DESPRECIARON POR SU ROPA SIN SABER SU IDENTIDAD",
            "Lo juzgaron por su apariencia y no tienen idea de lo que viene ahora 😱 ¿Cómo habrías reaccionado?",
        ),
    ],
    "guardias": [
        (
            "MANDÓ A LOS GUARDIAS A QUITARLE TODO EN PÚBLICO",
            "Ordenó a los guardias humillarlo sin saber el poder real que escondía 🔥 ¿Cómo reaccionarías?",
        ),
        (
            "LLAMARON A SEGURIDAD CONTRA LA PERSONA EQUIVOCADA",
            "Piden a los guardias que lo saquen sin sospechar quién es el verdadero jefe 👀 ¿Qué pasará cuando lo sepan?",
        ),
        (
            "QUISIERON SACARLO A LA FUERZA Y TODO SALIÓ MAL",
            "Pensaron que con los guardias bastaba para callarlo frente a todos 😳 ¿Crees que se quedará callado?",
        ),
    ],
    "arrodill": [
        (
            "JURÓ QUE PRONTO SE ARRODILLARÍAN ANTE ÉL",
            "Se burlaron en su cara cuando les advirtió quién terminaría de rodillas 👀 ¿Crees que cumpla su promesa?",
        ),
        (
            "EXIGIERON QUE SE ARRODILLARA SIN SABER QUIÉN ERA",
            "Le pidieron que rogara perdón sin imaginar cómo cambiarían los papeles 💥 ¿Tú te habrías arrodillado?",
        ),
        (
            "SE RIERON DE SU ADVERTENCIA Y LUEGO SE ARREPINTIERON",
            "Nadie le creyó cuando dijo que pronto le suplicarían 😱 ¿Crees que les tendrá compasión?",
        ),
    ],
    "millon": [
        (
            "CELEBRABAN EL CONTRATO SIN SABER QUIÉN ERA EL DUEÑO",
            "Festejaban los millones sin sospechar que acababan de echar al verdadero dueño 💥 ¿Qué pasará cuando se enteren?",
        ),
        (
            "PRESUMÍAN SU FORTUNA ANTE EL VERDADERO PROPIETARIO",
            "Se jactaban del dinero y del contrato sin saber quién firmaba realmente 😳 ¿Cómo les va a caer la noticia?",
        ),
        (
            "UN SOLO CONTRATO DESTROZÓ TODA SU ARROGANCIA",
            "Creyeron tener la inversión asegurada hasta que escucharon la verdad 🔥 ¿Crees que pierdan todo ahora?",
        ),
    ],
    "policía": [
        (
            "AMENAZARON CON LLAMAR A LA POLICÍA SIN PRUEBAS",
            "Quisieron incriminarlo frente a todos sin saber la sorpresa que les esperaba 😱 ¿Qué harías en su lugar?",
        ),
        (
            "INTENTARON INCRIMINARLO Y LES SALIÓ EL TIRO POR LA CULATA",
            "Lo acusaron delante de todos pensando que no tenía cómo defenderse 👀 ¿Crees que salga la verdad?",
        ),
        (
            "AMENAZARON CON LA CÁRCEL A LA PERSONA EQUIVOCADA",
            "Quisieron intimidarlo con la policía sin imaginar las pruebas que él tenía 💥 ¿Qué pasará ahora?",
        ),
    ],
}

_TRAILING_DANGLING_WORDS = {
    "el", "la", "los", "las", "un", "una", "unos", "unas", "de", "del", "al",
    "a", "en", "con", "por", "para", "sin", "que", "y", "o", "ni", "mi", "tu", "su",
}


def _pick_fallback_index(
    pool_len: int,
    salt: str,
    series_title: str = "",
    climax_text: str = "",
    cliffhanger_text: str = "",
    part_num: int = 1,
) -> int:
    if pool_len <= 1:
        return 0
    seed_material = (
        f"{salt}|{series_title}|{climax_text}|{cliffhanger_text}|"
        f"{int(part_num)}|{time.time_ns()}|{os.urandom(8).hex()}"
    )
    digest = hashlib.sha256(seed_material.encode("utf-8", errors="ignore")).digest()
    return int.from_bytes(digest[:8], "big") % pool_len


def _clean_fallback_quote(raw_text: str, max_len: int = 52) -> str:
    quote = re.sub(r"\s+", " ", (raw_text or "").strip())
    quote = re.sub(r"^[,.;:\-—\s]+", "", quote).strip()
    if len(quote) > max_len:
        cut = quote[:max_len]
        quote = (cut.rsplit(" ", 1)[0] if " " in cut else cut).rstrip(".,;:¿¡")
    # Evitar frases truncadas terminando en artículo/preposición ("PARA TODA LA")
    words = quote.split()
    while len(words) > 3 and words[-1].lower().strip(".,;:!?¡¿") in _TRAILING_DANGLING_WORDS:
        words.pop()
    quote = " ".join(words).rstrip(".,;:¿¡-— ")
    # Balancear signos de apertura si se truncó el cierre
    if quote.startswith("¿") and not quote.endswith("?"):
        quote += "?"
    if quote.startswith("¡") and not quote.endswith("!"):
        quote += "!"
    return quote


def _fallback_hook_and_caption(
    climax_text: str,
    cliffhanger_text: str,
    ep_text: str,
    part_num: int = 1,
    series_title: str = "",
) -> tuple[str, str]:
    blob = f"{climax_text} {cliffhanger_text} {ep_text}".lower()
    kw_key = ""
    if "uniforme" in blob or "desnudo" in blob or "quítatelo" in blob:
        kw_key = "uniforme"
    elif "guardias" in blob or "quítensela" in blob:
        kw_key = "guardias"
    elif "arrodill" in blob or "ruegue" in blob:
        kw_key = "arrodill"
    elif "millon" in blob or "inversión" in blob or "contrato" in blob:
        kw_key = "millon"
    elif "policía" in blob or "cárcel" in blob:
        kw_key = "policía"

    if kw_key:
        variants = _KEYWORD_FALLBACK_VARIANTS[kw_key]
        v_idx = _pick_fallback_index(
            len(variants),
            f"kw:{kw_key}",
            series_title=series_title,
            climax_text=climax_text,
            cliffhanger_text=cliffhanger_text,
            part_num=part_num,
        )
        return variants[v_idx]

    quote = _clean_fallback_quote(climax_text or cliffhanger_text or "")
    if len(quote) >= 20 and len(quote.split()) >= 4:
        hook = quote.upper()
    else:
        h_idx = _pick_fallback_index(
            len(_FALLBACK_HOOKS_POOL),
            "story_hook",
            series_title=series_title,
            climax_text=climax_text,
            cliffhanger_text=cliffhanger_text,
            part_num=part_num,
        )
        hook = _FALLBACK_HOOKS_POOL[h_idx]
    c_idx = _pick_fallback_index(
        len(_FALLBACK_CAPTIONS_POOL),
        "story_caption",
        series_title=series_title,
        climax_text=climax_text,
        cliffhanger_text=cliffhanger_text,
        part_num=part_num,
    )
    cap = _FALLBACK_CAPTIONS_POOL[c_idx]
    return hook, cap


_EPIC_FALLBACK_HOOKS_POOL = [
    "ESTE INSTANTE LO CAMBIÓ ABSOLUTAMENTE TODO",
    "NADIE ESTABA PREPARADO PARA LO QUE PASÓ AQUÍ",
    "AQUÍ FUE DONDE TODO SE SALIÓ DE CONTROL",
    "UN SEGUNDO BASTÓ PARA VOLTEAR LA HISTORIA",
    "MIRA LA CARA QUE PUSIERON AL FINAL",
    "EL GIRO QUE DEJÓ A TODOS EN SILENCIO",
    "NADIE CREÍA POSIBLE QUE ESTO OCURRIERA",
    "AQUÍ FUE DONDE TODO CAMBIÓ PARA SIEMPRE",
]

_EPIC_FALLBACK_CAPTIONS_POOL = [
    "Nadie se esperaba que pasara esto justo ahí 😳 ¿Tú lo viste venir?",
    "Un segundo cambió por completo el rumbo de todo 😳 ¿Cómo habrías reaccionado tú?",
    "Pocas escenas te dejan así en cuestión de segundos 😱 ¿Te esperabas ese final?",
    "Justo cuando parecía decidido, ocurrió este giro inesperado 💥 ¿Lo viste venir?",
    "La reacción al final lo dice absolutamente todo 👀 ¿Qué opinas de esta escena?",
    "Esto se puso bueno desde el primer segundo 🔥 ¿Qué habrías hecho en su lugar?",
    "Qué manera de darle la vuelta a la situación en un instante 😱 ¿Crees que estuvo bien?",
    "Nadie pudo ocultar la cara de sorpresa después de esto 😳 ¿Tú qué habrías dicho?",
    "De la calma total al caos absoluto en dos segundos 💥 ¿Esperabas esa reacción?",
    "Hay escenas que te dejan pensando hasta el final 👀 ¿De qué lado estás tú?",
    "Cuando menos te lo esperas llega un giro así 🔥 ¿Lo habías visto venir?",
    "Ese cierre dejó a todos completamente sin palabras 😱 ¿Qué crees que siga ahora?",
]

_STORY_HASHTAGS = ["#dramachino", "#novelaschinas", "#cdrama", "#suspenso"]
_EPIC_HASHTAGS = ["#momentosepicos", "#suspenso", "#giroinesperado", "#clips"]


def _tailored_hashtags(mode: str, moment_type: str = "") -> list[str]:
    eff_mode = normalize_mode(mode, default="story_arc")
    if eff_mode == "epic_moments":
        tags = list(_EPIC_HASHTAGS)
        extra = {
            "twist": "#plottwist",
            "confrontation": "#drama",
            "revelation": "#revelacion",
            "epic_peak": "#epico",
        }.get(moment_type, "")
        if extra and extra not in tags:
            tags[2] = extra
        return tags[:4]
    tags = list(_STORY_HASHTAGS)
    if moment_type in ("twist", "revelation", "cliffhanger"):
        tags[3] = "#suspenso"
    else:
        tags[3] = "#minidrama"
    return tags[:4]


def _build_overlay_labels(mode: str, part_num: int, is_final: bool) -> tuple[str, str]:
    """Devuelve `(mode_badge, next_label)` limpios estilo editor humano (sin medidores, totales ni etiquetas bot)."""
    eff_mode = normalize_mode(mode, default="story_arc")
    if eff_mode != "story_arc":
        return "", ""
    pno = max(1, int(part_num))
    mode_badge = f"Parte {pno}"
    next_label = f"Parte {pno + 1}" if not is_final else ""
    return mode_badge, next_label


def _is_clean_human_copy(text: str) -> bool:
    s = str(text or "").strip()
    if not s:
        return False
    if BOT_TELL_RE.search(s):
        return False
    if re.search(
        r"\b(s[ií]gueme|dale\s+like|comenta\s+(?:para|con|tu|abajo|qu[eé]|si|aqu[ií]|lo\s+que|esto)|"
        r"deja\s+tu\s+comentario|escribe\s+en\s+los\s+comentarios|dime\s+en\s+los\s+comentarios|"
        r"en\s+los\s+comentarios|1k|live|subscribe|follow)\b",
        s,
        re.IGNORECASE,
    ):
        return False
    return True


def _generate_episode_hook_and_caption(
    ep_subs: list[dict],
    climax_text: str,
    cliffhanger_text: str,
    series_title: str,
    part_num: int,
    is_final: bool,
    mode: str = "story_arc",
    moment_type: str = "",
    story_beat: str = "",
    hook_question: str = "",
) -> dict:
    """Genera titular gancho, caption natural humano, pregunta cliffhanger y hashtags adaptados al modo."""
    eff_mode = normalize_mode(mode, default="story_arc")
    full_dialogue = " ".join(str(s.get("text") or "") for s in ep_subs).strip()
    if eff_mode == "epic_moments":
        quote = _clean_fallback_quote(climax_text or cliffhanger_text or "")
        if len(quote) >= 20 and len(quote.split()) >= 4 and _is_clean_human_copy(quote):
            fb_hook = quote.upper()
        else:
            eh_idx = _pick_fallback_index(
                len(_EPIC_FALLBACK_HOOKS_POOL),
                "epic_hook",
                series_title=series_title,
                climax_text=climax_text,
                cliffhanger_text=cliffhanger_text,
                part_num=part_num,
            )
            fb_hook = _EPIC_FALLBACK_HOOKS_POOL[eh_idx]
        ec_idx = _pick_fallback_index(
            len(_EPIC_FALLBACK_CAPTIONS_POOL),
            "epic_caption",
            series_title=series_title,
            climax_text=climax_text,
            cliffhanger_text=cliffhanger_text,
            part_num=part_num,
        )
        fb_cap = _EPIC_FALLBACK_CAPTIONS_POOL[ec_idx]
    else:
        fb_hook, fb_cap = _fallback_hook_and_caption(
            climax_text,
            cliffhanger_text,
            full_dialogue[:900],
            part_num=part_num,
            series_title=series_title,
        )
        if not _is_clean_human_copy(fb_hook):
            sh_idx = _pick_fallback_index(
                len(_FALLBACK_HOOKS_POOL),
                "story_hook_clean",
                series_title=series_title,
                climax_text=climax_text,
                cliffhanger_text=cliffhanger_text,
                part_num=part_num,
            )
            fb_hook = _FALLBACK_HOOKS_POOL[sh_idx]
        if not _is_clean_human_copy(fb_cap):
            sc_idx = _pick_fallback_index(
                len(_FALLBACK_CAPTIONS_POOL),
                "story_caption_clean",
                series_title=series_title,
                climax_text=climax_text,
                cliffhanger_text=cliffhanger_text,
                part_num=part_num,
            )
            fb_cap = _FALLBACK_CAPTIONS_POOL[sc_idx]

    hook_out = fb_hook
    cap_out = fb_cap
    default_q = "¿Te esperabas ese giro?" if eff_mode == "epic_moments" else "¿Qué hará ahora?"
    raw_in_q = re.sub(r'[#"«»""\r\n]+', "", str(hook_question or "")).strip()
    if 10 <= len(raw_in_q) <= 52 and _is_clean_human_copy(raw_in_q):
        q_out = _format_natural_question(raw_in_q)
    else:
        q_out = default_q

    if full_dialogue:
        sample = full_dialogue[:650]
        if eff_mode == "epic_moments":
            role_desc = (
                "Eres un creador real publicando una escena impactante en TikTok en español.\n"
                "Lee el diálogo real de esta escena y responde SOLO un objeto JSON válido con tres claves:\n"
            )
            hook_rule = (
                '1) "hook": titular corto y natural (6 a 10 palabras, máx 54 caracteres, español neutro) '
                "que dé intriga inmediata para frenar el scroll. "
                'PROHIBIDO poner "Parte", "Episodio", hashtags, comillas, porcentajes o el título del video.\n'
            )
        else:
            role_desc = (
                "Eres un creador real publicando escenas de novelas cortas en TikTok en español.\n"
                "Lee el diálogo real de esta escena y responde SOLO un objeto JSON válido con tres claves:\n"
            )
            hook_rule = (
                '1) "hook": titular dramático y natural (6 a 10 palabras, máx 54 caracteres, español neutro) '
                "que resuma el conflicto, traición o revelación más fuerte para frenar el scroll. "
                'PROHIBIDO poner "Parte", "Episodio", hashtags, comillas, porcentajes o el título de la serie.\n'
            )
        prompt = (
            role_desc
            + hook_rule
            + '2) "caption": 1 reacción corta y espontánea como una persona real + 1 pregunta natural sobre la escena (máx 125 caracteres, español). '
            'PROHIBIDO pedir interacción ("comenta", "deja tu comentario", "comenta tu opinión", "sígueme", "dale like") '
            'ni poner hashtags, "Parte X", "Parte X/Y", porcentajes, puntajes o etiquetas robóticas.\n'
            + '3) "cliffhanger_question": pregunta corta y natural (máx 46 caracteres, en formato oración normal con signos ¿?, sin gritar en mayúsculas) para el cierre.\n\n'
            + f"Resumen escena: {story_beat or 'N/A'}\n"
            + f"Frase fuerte: {climax_text or 'N/A'}\n"
            + f"Cierre: {cliffhanger_text or 'N/A'}\n"
            + f"Diálogo: {sample}\n"
        )
        llm_timeout = max(30, int(os.environ.get("P9X_LLM_TIMEOUT", "110") or "110"))
        try:
            payload = json.dumps({
                "model": "local-model",
                "messages": [{"role": "user", "content": prompt}],
                "temperature": 0.55,
                "max_tokens": 200,
                "chat_template_kwargs": {"enable_thinking": False},
            }).encode("utf-8")
            req = urllib.request.Request(
                LLM_ENDPOINT,
                data=payload,
                headers={"Content-Type": "application/json"},
                method="POST",
            )
            with urllib.request.urlopen(req, timeout=llm_timeout) as resp:
                body = json.loads(resp.read().decode("utf-8", errors="ignore"))
            raw_txt = (((body.get("choices") or [{}])[0]).get("message") or {}).get("content") or ""
            parsed = _clean_llm_json(raw_txt)

            used_llm_caption = False
            cand_h = re.sub(r'[#"«»""\r\n]+', "", str(parsed.get("hook") or "")).strip()
            cand_h = re.sub(r"\b(?:parte|episodio|ep\.?|cap[ií]tulo)\s*\d+(?:\s*/\s*\d+)?[^\w]*", "", cand_h, flags=re.IGNORECASE).strip(" -—:|.")
            if len(cand_h) > 58 and len(cand_h) <= 95:
                cand_h = _clean_fallback_quote(cand_h, max_len=58)
            if (
                16 <= len(cand_h) <= 58
                and cand_h.lower() != series_title.lower()
                and _is_clean_human_copy(cand_h)
                and not re.search(r"\b(the|what|when|part)\b", cand_h, re.IGNORECASE)
            ):
                hook_out = cand_h.upper()

            cand_c = re.sub(r"[#\r\n]+", " ", str(parsed.get("caption") or "")).strip()
            cand_c = re.sub(r"\b(?:parte|episodio|ep\.?|cap[ií]tulo)\s*\d+(?:\s*/\s*\d+)?", "", cand_c, flags=re.IGNORECASE)
            cand_c = re.sub(r"\s{2,}", " ", cand_c).strip(" -—:|")
            if 24 <= len(cand_c) <= 200 and _is_clean_human_copy(cand_c):
                cap_out = cand_c
                used_llm_caption = True

            cand_q = re.sub(r'[#"«»""\r\n]+', "", str(parsed.get("cliffhanger_question") or "")).strip()
            if len(cand_q) > 52 and len(cand_q) <= 72:
                cand_q = _clean_fallback_quote(cand_q, max_len=52)
            if 12 <= len(cand_q) <= 52 and _is_clean_human_copy(cand_q):
                q_out = _format_natural_question(cand_q)

            if not used_llm_caption:
                print(
                    f"[cdrama-copy] LLM caption rejected/empty (part={part_num}, raw_len={len(raw_txt)}, keys={list(parsed.keys())}); using fallback",
                    file=sys.stderr,
                )
        except Exception as e:
            print(
                f"[cdrama-copy] LLM call failed (part={part_num}, timeout={llm_timeout}s): {type(e).__name__}: {e}; using fallback",
                file=sys.stderr,
            )

    # Caption 100% humano: solo "Parte N" en novelas; nada de marcas internas ni totales X/Y.
    ep_tag = f"Parte {part_num}" if eff_mode == "story_arc" else ""
    max_body = 165 - (len(ep_tag) + 3 if ep_tag else 0)
    if len(cap_out) > max_body:
        cap_out = cap_out[:max_body].rsplit(" ", 1)[0].rstrip(".,;:") + "..."
    final_caption = f"{cap_out} - {ep_tag}".strip() if ep_tag else cap_out.strip()

    return {
        "hook_text": hook_out[:58],
        "caption": final_caption,
        "cliffhanger_question": q_out[:52],
        "hashtags": _tailored_hashtags(eff_mode, moment_type=moment_type),
    }


def _highlight_power_words_ass(text: str, suspense_level: str = "high") -> str:
    """Resalta palabras dramáticas/de impacto en subtítulos ASS con color dorado o carmesí sin alterar tiempos."""
    clean = _esc_ass(text)
    if not clean:
        return ""
    lvl = normalize_suspense_level(suspense_level)
    hl_color = "&H0038E2FF&"  # dorado cine siempre (sin rojo "alarma")

    def _repl(m: re.Match[str]) -> str:
        word = m.group(0)
        return f"{{\\c{hl_color}\\fscx108\\fscy108}}{word}{{\\c&H00FFFFFF&\\fscx100\\fscy100}}"

    return POWER_WORD_RE.sub(_repl, clean)


def _write_clean_ass(
    ass_path: Path,
    subs: list[dict],
    start_sec: float,
    end_sec: float,
    hook_text: str,
    is_vertical: bool,
    include_top_hook: bool = True,
    hook_display_sec: float = HOOK_DISPLAY_SEC,
    suspense_level: str = "high",
    mode_badge: str = "",
    prev_recap: str = "",
    outro_card: dict | None = None,
):
    """
    Genera overlay ASS limpio:
    - Subtítulos sincronizados con resaltado de palabras dramáticas y cero solapamiento.
    - Cuando Remotion no está activo (`include_top_hook=True` / `outro_card`), renderiza tarjetas de
      suspenso mejoradas (badge de modo, gancho inicial y tarjeta cliffhanger en el freeze-frame final).
    """
    dur = max(1.0, end_sec - start_sec)
    hook_mv = 215 if is_vertical else 310
    badge_mv = 150 if is_vertical else 240
    sub_mv = 340 if is_vertical else 470
    sub_fs = 50 if is_vertical else 52
    lvl = normalize_suspense_level(suspense_level)
    accent = "&H0038E2FF&"

    header = f"""[Script Info]
ScriptType: v4.00+
PlayResX: {WIDTH}
PlayResY: {HEIGHT}
ScaledBorderAndShadow: yes

[V4+ Styles]
Format: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding
Style: ModeBadge,DejaVu Sans,34,&H00FFFFFF,&H00FFFFFF,&H00000000,&H80000000,-1,0,0,0,100,100,1,0,1,4,2,8,75,75,{badge_mv},1
Style: TopHook,DejaVu Sans,46,&H00FFFFFF,&H0038E2FF,&H00000000,&HA0000000,-1,0,0,0,100,100,0,0,1,7,3,8,75,75,{hook_mv},1
Style: SubClean,DejaVu Sans,{sub_fs},&H00FFFFFF,&H004DD8FF,&H00000000,&H90000000,-1,0,0,0,100,100,0,0,1,6,2,2,85,85,{sub_mv},1
Style: CliffQ,DejaVu Sans,54,&H00FFFFFF,{accent},&H00000000,&HC0000000,-1,0,0,0,100,100,1,0,1,8,3,5,80,80,80,1
Style: CliffNext,DejaVu Sans,36,&H00E6E6E6,&H00FFFFFF,&H00000000,&H80000000,-1,0,0,0,100,100,1,0,1,4,2,2,80,80,440,1

[Events]
Format: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text
"""
    lines = [header]
    if include_top_hook:
        hook_end = _fmt_ass_ts(min(dur, max(1.2, float(hook_display_sec))))
        if mode_badge and mode_badge.strip():
            badge_txt = _esc_ass(mode_badge)
            lines.append(f"Dialogue: 2,0:00:00.00,{hook_end},ModeBadge,,0,0,0,,{{\\fad(100,220)}}{badge_txt}")
        if hook_text and hook_text.strip():
            styled_hook = _format_hook_two_lines(hook_text)
            lines.append(f"Dialogue: 2,0:00:00.00,{hook_end},TopHook,,0,0,0,,{styled_hook}")

    if outro_card and isinstance(outro_card, dict):
        o_st = max(0.0, float(outro_card.get("start_sec") or 0.0))
        o_en = min(dur, float(outro_card.get("end_sec") or dur))
        if o_en > o_st + 0.35:
            q_txt = _esc_ass(str(outro_card.get("question") or "Continuará..."))
            nxt_txt = _esc_ass(str(outro_card.get("next_label") or ""))
            lines.append(
                f"Dialogue: 4,{_fmt_ass_ts(o_st)},{_fmt_ass_ts(o_en)},CliffQ,,0,0,0,,"
                f"{{\\fad(160,120)}}{q_txt}"
            )
            if nxt_txt:
                lines.append(
                    f"Dialogue: 4,{_fmt_ass_ts(o_st + 0.18)},{_fmt_ass_ts(o_en)},CliffNext,,0,0,0,,"
                    f"{{\\fad(180,120)}}{nxt_txt}"
                )

    clip_subs = []
    for s in subs:
        if s["end"] <= start_sec or s["start"] >= end_sec:
            continue
        rel_st = max(0.0, s["start"] - start_sec)
        rel_en = min(dur, s["end"] - start_sec)
        if rel_en - rel_st < 0.12:
            continue
        txt = _highlight_power_words_ass(s["text"], suspense_level=lvl)
        if not txt:
            continue
        clip_subs.append({"start": rel_st, "end": rel_en, "text": txt})

    for idx, cs in enumerate(clip_subs):
        en = cs["end"]
        if idx + 1 < len(clip_subs) and en > clip_subs[idx + 1]["start"]:
            en = max(cs["start"] + 0.12, clip_subs[idx + 1]["start"] - 0.03)
        lines.append(f"Dialogue: 3,{_fmt_ass_ts(cs['start'])},{_fmt_ass_ts(en)},SubClean,,0,0,0,,{cs['text']}")

    ass_path.write_text("\n".join(lines) + "\n", encoding="utf-8")


def _parse_last_json_line(stdout_text: str) -> dict | None:
    for line in reversed((stdout_text or "").splitlines()):
        ln = line.strip()
        if ln.startswith("{") and ln.endswith("}"):
            try:
                obj = json.loads(ln)
                if isinstance(obj, dict):
                    return obj
            except Exception:
                continue
    return None


def _render_remotion_overlays(spec: dict, out_dir: Path, timeout: int = 120) -> dict | None:
    """
    Invoca `remotion_studio/render_suspense_pack.mjs` para generar overlays alpha transparentes
    (`hook_overlay.webm` y `outro_overlay.webm`). Devuelve None si falla para activar fallback FFmpeg/ASS.
    """
    if not REMOTION_PACK_SCRIPT.exists():
        return None
    try:
        out_dir.mkdir(parents=True, exist_ok=True)
        spec_path = out_dir / "suspense_spec.json"
        spec_path.write_text(json.dumps(spec, ensure_ascii=False, indent=2), encoding="utf-8")
        cmd = [
            "node",
            str(REMOTION_PACK_SCRIPT),
            "--spec",
            str(spec_path),
            "--out-dir",
            str(out_dir),
        ]
        res = subprocess.run(cmd, capture_output=True, text=True, timeout=timeout, cwd=str(PROJECT_DIR))
        if res.returncode != 0:
            return None
        parsed = _parse_last_json_line(res.stdout)
        if not parsed or not parsed.get("ok"):
            return None
        hook_p = Path(str(parsed.get("hook_overlay") or ""))
        outro_p = Path(str(parsed.get("outro_overlay") or ""))
        if not hook_p.exists() or hook_p.stat().st_size < 512:
            return None
        if not outro_p.exists() or outro_p.stat().st_size < 512:
            return None
        return parsed
    except Exception:
        return None


def _build_scene_vf(
    in_label: str,
    out_label: str,
    time_chain: str,
    is_vertical: bool,
    zoom: float = 1.04,
    extra_post: str = "",
    suspense_level: str = "high",
) -> str:
    lvl = normalize_suspense_level(suspense_level)
    contrast = {"normal": 1.05, "high": 1.08, "extreme": 1.12}[lvl]
    sat = {"normal": 1.06, "high": 1.09, "extreme": 1.12}[lvl]
    vig = {"normal": "PI/7", "high": "PI/5.6", "extreme": "PI/4.6"}[lvl]
    bar_color = "0x000000@0.35"
    post = f",{extra_post}" if extra_post else ""
    if is_vertical:
        return (
            f"[{in_label}]{time_chain},"
            f"scale={int(WIDTH * zoom)}:{int(HEIGHT * zoom)}:force_original_aspect_ratio=increase:flags=lanczos,"
            f"crop={WIDTH}:{HEIGHT},eq=contrast={contrast:.2f}:saturation={sat:.2f}:brightness=0.01,"
            f"unsharp=3:3:0.35:3:3:0.0,vignette={vig}{post},setsar=1,format=yuv420p[{out_label}]"
        )
    fg_h = int(580 * (zoom / 1.03))
    fg_y = 600 - (fg_h - 580) // 2
    return (
        f"[{in_label}]{time_chain},crop=iw:trunc(ih*0.90/2)*2:0:0,split=2[bg_{out_label}][fg_{out_label}];"
        f"[bg_{out_label}]scale=270:480:force_original_aspect_ratio=increase:flags=fast_bilinear,"
        f"crop=270:480,gblur=sigma=14,scale={WIDTH}:{HEIGHT}:flags=fast_bilinear,"
        f"eq=brightness=-0.28:saturation=0.82[bgc_{out_label}];"
        f"[fg_{out_label}]scale={WIDTH}:{fg_h}:force_original_aspect_ratio=decrease:flags=lanczos,"
        f"eq=contrast={contrast:.2f}:saturation={sat:.2f}:brightness=0.01,unsharp=3:3:0.35:3:3:0.0[fgc_{out_label}];"
        f"[bgc_{out_label}][fgc_{out_label}]overlay=(W-w)/2:{fg_y},"
        f"drawbox=x=0:y=598:w={WIDTH}:h=3:color={bar_color}:t=fill,"
        f"drawbox=x=0:y=1180:w={WIDTH}:h=3:color={bar_color}:t=fill,vignette={vig}{post},setsar=1,format=yuv420p[{out_label}]"
    )


def _pick_series_for_render(
    series_list: list[dict],
    series_id: str = "",
    norm_target: str = "",
    desired_mode: str | None = None,
) -> dict | None:
    if series_id:
        for s in series_list:
            if s.get("id") == series_id:
                return s
        return None

    mode_filter = normalize_mode(desired_mode) if desired_mode else None

    def _matches_mode(s: dict) -> bool:
        if not mode_filter:
            return True
        return normalize_mode(s.get("mode"), default="story_arc") == mode_filter

    # Try mode-matched search first, then graceful fallback without mode filter
    passes = [True, False] if mode_filter else [False]
    for require_mode in passes:
        def _ok(s: dict) -> bool:
            return _matches_mode(s) if require_mode else True

        if norm_target:
            for s in series_list:
                if s.get("status") == "active" and _norm_handle(s.get("target_handle", "")) == norm_target and _ok(s):
                    return s
            for s in series_list:
                if s.get("status") == "queued" and _norm_handle(s.get("target_handle", "")) == norm_target and _ok(s):
                    s["status"] = "active"
                    return s
            any_scoped = any(_norm_handle(s.get("target_handle", "")) for s in series_list)
            if not any_scoped:
                for s in series_list:
                    if s.get("status") == "active" and not _norm_handle(s.get("target_handle", "")) and _ok(s):
                        return s
                for s in series_list:
                    if s.get("status") == "queued" and not _norm_handle(s.get("target_handle", "")) and _ok(s):
                        s["status"] = "active"
                        return s
        else:
            for s in series_list:
                if s.get("status") == "active" and _ok(s):
                    return s
            for s in series_list:
                if s.get("status") == "queued" and _ok(s):
                    s["status"] = "active"
                    return s
    return None


def render_next_part(
    out_mp4: Path,
    series_id: str = "",
    manual_url: str = "",
    preview_only: bool = False,
    target_handle: str = "",
    max_dur: float = 0.0,
    part_num_override: int | None = None,
    mode_override: str | None = None,
    suspense_level_override: str | None = None,
    render_engine_override: str | None = None,
) -> dict:
    """
    Renderiza la siguiente parte (o `--part N` en preview) con:
    - Cold-Open Climax Teaser (2.5–3.5s) + SFX whoosh/boom en el corte.
    - Cuerpo dinámico con ritmo ágil, subtítulos resaltados y BGM adaptativo con ducking.
    - Cliffhanger Freeze-Frame Outro (2.0s) con oscurecimiento/viñeta y golpe cinematográfico.
    - Empaquetado Remotion Alpha Overlay (`hybrid_remotion`) con fallback impecable a FFmpeg/ASS (`ffmpeg_fast`).
    """
    norm_target = _norm_handle(target_handle)
    if manual_url:
        ing = ingest_full_series(
            manual_url,
            target_handle=norm_target,
            mode=mode_override or "story_arc",
            suspense_level=suspense_level_override or "high",
            render_engine=render_engine_override or "hybrid_remotion",
        )
        series_id = ing["series"]["id"]

    q = _load_queue()
    series_list = q.get("series") or []
    target_series = _pick_series_for_render(
        series_list,
        series_id=series_id,
        norm_target=norm_target,
        desired_mode=mode_override,
    )

    if not target_series:
        hint_acc = f" para @{norm_target}" if norm_target else ""
        raise RuntimeError(f"No hay ninguna serie en la cola{hint_acc}. Agrega o asigna una serie en 'Novelas y Series'.")

    video_path = INBOX_DIR / target_series["video_file"]
    if not video_path.exists():
        raise FileNotFoundError(f"Archivo fuente no encontrado: {video_path}")

    parts = target_series.get("parts") or []
    if part_num_override is not None and int(part_num_override) >= 1:
        req_p = int(part_num_override)
        next_part_obj = next((p for p in parts if int(p.get("part") or 0) == req_p), None)
        if not next_part_obj:
            raise ValueError(f"Parte/Momento #{req_p} no encontrada en '{target_series['title']}' (total: {len(parts)}).")
    else:
        next_part_obj = next((p for p in parts if not p.get("uploaded")), None)
        if not next_part_obj:
            target_series["status"] = "completed"
            _save_queue(q)
            raise RuntimeError(f"La serie '{target_series['title']}' ya terminó todas sus partes ({len(parts)}/{len(parts)}).")

    eff_mode = normalize_mode(mode_override or target_series.get("mode"), default="story_arc")
    eff_level = normalize_suspense_level(suspense_level_override or target_series.get("suspense_level"), default="high")
    eff_engine = normalize_render_engine(render_engine_override or target_series.get("render_engine"), default="hybrid_remotion")

    sub_file = target_series.get("sub_file") or ""
    burn_subs = bool(target_series.get("burn_subs", False))
    speed = max(1.0, min(1.5, float(target_series.get("speed") or DEFAULT_SPEED)))
    trim_silence = bool(target_series.get("trim_silence", True))
    timing_subs = _load_any_subtitles(INBOX_DIR / sub_file) if (sub_file and (INBOX_DIR / sub_file).exists()) else []

    part_num = int(next_part_obj["part"])
    total_parts = len(parts)
    is_final = part_num >= total_parts
    st = float(next_part_obj["start_sec"])
    en = float(next_part_obj["end_sec"])

    # Respetar duración máxima solicitada desde la UI (sin cortar diálogos a la mitad ni perder historia)
    if max_dur and max_dur >= 15.0:
        cap_raw = max(12.0, (float(max_dur) - 5.4) * speed)
        if (en - st) > cap_raw + 4.0:
            target_en = st + cap_raw
            if timing_subs:
                cands = [float(s["end"]) for s in timing_subs if (target_en - 6.0) <= float(s["end"]) <= (target_en + 3.0) and float(s["end"]) > st + 10.0]
                if cands:
                    target_en = min(cands, key=lambda x: abs(x - target_en))
            en = round(min(en, max(st + 10.0, target_en)), 2)
            if not preview_only:
                next_part_obj["end_sec"] = en
                cur_idx = parts.index(next_part_obj)
                if eff_mode == "story_arc" and cur_idx + 1 < len(parts) and not parts[cur_idx + 1].get("uploaded"):
                    parts[cur_idx + 1]["start_sec"] = en

    raw_dur = max(6.0, en - st)
    is_vertical = int(target_series.get("height") or 720) >= int(target_series.get("width") or 1280)

    has_ep_text = any(bool(str(s.get("text") or "").strip()) for s in timing_subs if s["end"] > st and s["start"] < en)
    if not has_ep_text:
        whisper_subs = _transcribe_episode_whisper(video_path, st, en)
        if whisper_subs:
            timing_subs = whisper_subs

    segs = _build_active_segments(timing_subs, st, en, trim_silence=trim_silence)
    rel_segs = [(max(0.0, round(a - st, 3)), min(round(raw_dur, 3), round(b - st, 3))) for a, b in segs if b - a >= 0.12]
    if not rel_segs:
        rel_segs = [(0.0, round(raw_dur, 3))]

    active_sum = sum(b - a for a, b in rel_segs)
    body_dur = max(4.0, active_sum / speed)

    # Enriquecer metadata de suspenso al vuelo si la parte viene de una serie legacy sin analizar
    ep_subs = [s for s in timing_subs if s["end"] > st and s["start"] < en]
    if next_part_obj.get("suspense_score") is None or not next_part_obj.get("moment_type"):
        live_meta = score_window(st, en, timing_subs, suspense_level=eff_level, mode=eff_mode)
        suspense_score = int(live_meta["suspense_score"])
        moment_type = live_meta["moment_type"]
        climax_sec = float(live_meta["climax_sec"])
        story_beat = str(next_part_obj.get("story_beat") or live_meta["story_beat"])
        hook_question = str(next_part_obj.get("hook_question") or live_meta["hook_question"])
    else:
        suspense_score = int(next_part_obj.get("suspense_score") or 75)
        moment_type = normalize_moment_type(next_part_obj.get("moment_type"), default="climax")
        climax_sec = float(next_part_obj.get("climax_sec") or (st + raw_dur * 0.58))
        story_beat = str(next_part_obj.get("story_beat") or "")
        hook_question = str(next_part_obj.get("hook_question") or "")

    prev_recap = str(next_part_obj.get("prev_recap") or "").strip()
    if not prev_recap and eff_mode == "story_arc" and part_num > 1:
        cur_idx = parts.index(next_part_obj)
        if cur_idx > 0:
            prev_recap = clean_quote(str(parts[cur_idx - 1].get("story_beat") or ""), max_len=78)

    teaser = select_climax_window(st, en, timing_subs, climax_sec=climax_sec, teaser_speed=TEASER_SPEED)
    teaser_dur = float(teaser["out_dur"]) if teaser else 0.0
    outro_sec = OUTRO_FREEZE_SEC
    outro_start = teaser_dur + body_dur
    out_dur = outro_start + outro_sec

    cliff_txt = str(next_part_obj.get("cliffhanger") or next_part_obj.get("cliffhanger_quote") or (ep_subs[-1]["text"] if ep_subs else ""))
    climax_txt = teaser["text"] if teaser else ""
    pack = _generate_episode_hook_and_caption(
        ep_subs=ep_subs,
        climax_text=climax_txt,
        cliffhanger_text=cliff_txt,
        series_title=target_series["title"],
        part_num=part_num,
        is_final=is_final,
        mode=eff_mode,
        moment_type=moment_type,
        story_beat=story_beat,
        hook_question=hook_question,
    )
    hook_text = pack["hook_text"]
    caption = pack["caption"]
    cliffhanger_question = pack["cliffhanger_question"]
    hashtags = pack["hashtags"]

    # Texto en pantalla estilo editor humano: sin medidores, porcentajes, totales ni etiquetas de sistema.
    mode_badge, next_label = _build_overlay_labels(eff_mode, part_num, is_final)

    # Mapear climax_sec al timeline de salida para aplicar pulso dramático de contraste en el cuerpo
    climax_rel = max(0.0, min(raw_dur, climax_sec - st))
    climax_out_t = teaser_dur + min(body_dur - 0.8, (climax_rel / max(0.1, raw_dur)) * body_dur)

    # Remapear subtítulos al timeline de salida (desplazados tras el Flash-Forward, antes del freeze outro)
    subs_for_ass = []
    if burn_subs and timing_subs:
        for s in timing_subs:
            if s["end"] <= st or s["start"] >= en:
                continue
            rs = max(0.0, s["start"] - st)
            re_ = min(raw_dur, s["end"] - st)
            acc = 0.0
            out_s, out_e = None, None
            for a, b in rel_segs:
                if rs <= b and out_s is None:
                    out_s = teaser_dur + (acc + max(0.0, rs - a)) / speed
                if re_ <= b and out_e is None:
                    out_e = teaser_dur + (acc + max(0.0, re_ - a)) / speed
                    break
                acc += (b - a)
            if out_s is not None and out_e is not None and out_e > out_s + 0.10 and out_s < outro_start - 0.15:
                subs_for_ass.append({"start": out_s, "end": min(outro_start - 0.08, out_e), "text": s["text"]})

    keep_expr = "+".join(f"between(t,{a:.3f},{b:.3f})" for a, b in rel_segs)
    use_jump = len(rel_segs) > 1 or abs(active_sum - raw_dur) > 0.8
    has_bgm = BGM_FILE.exists() and BGM_FILE.stat().st_size > 1000
    has_whoosh = SFX_WHOOSH.exists() and SFX_WHOOSH.stat().st_size > 1000
    has_boom = SFX_BOOM.exists() and SFX_BOOM.stat().st_size > 1000

    remotion_used = False
    intro_overlay_sec = round(
        min(INTRO_OVERLAY_MAX_SEC, max(INTRO_OVERLAY_MIN_SEC, teaser_dur if teaser_dur >= 2.2 else INTRO_OVERLAY_MAX_SEC)), 2
    )

    with tempfile.TemporaryDirectory(prefix="p9x_series_part_") as tmpdir:
        tmp_path = Path(tmpdir)
        remotion_meta = None
        if eff_engine == "hybrid_remotion":
            rem_spec = {
                "mode": eff_mode,
                "suspenseLevel": eff_level,
                "seriesTitle": target_series["title"],
                "part": part_num,
                "totalParts": total_parts,
                "suspenseScore": suspense_score,
                "hookText": hook_text,
                "prevRecap": "",
                "cliffhangerQuestion": cliffhanger_question,
                "nextLabel": next_label,
                "introSec": intro_overlay_sec,
                "outroSec": outro_sec,
                "fps": FPS,
            }
            remotion_meta = _render_remotion_overlays(rem_spec, tmp_path / "remotion_pack")
            remotion_used = remotion_meta is not None

        ass_file = tmp_path / "clean_subs.ass"
        need_ass = (not remotion_used) or bool(subs_for_ass)
        if need_ass:
            _write_clean_ass(
                ass_file,
                subs_for_ass,
                0.0,
                out_dur,
                hook_text,
                is_vertical=is_vertical,
                include_top_hook=not remotion_used,
                hook_display_sec=intro_overlay_sec,
                suspense_level=eff_level,
                mode_badge=mode_badge if not remotion_used else "",
                prev_recap="",
                outro_card=(
                    {
                        "start_sec": max(0.0, outro_start),
                        "end_sec": out_dur,
                        "question": cliffhanger_question,
                        "next_label": next_label,
                    }
                    if not remotion_used
                    else None
                ),
            )
        ass_esc = str(ass_file).replace("\\", "/").replace(":", "\\:")

        inputs: list[str] = []
        fc_parts: list[str] = []
        next_in_idx = 0

        teaser_zoom = {"normal": 1.08, "high": 1.11, "extreme": 1.14}[eff_level]
        if teaser:
            inputs.extend(["-ss", f"{teaser['start_sec']:.2f}", "-t", f"{teaser['raw_dur']:.2f}", "-i", str(video_path)])
            teaser_idx = next_in_idx
            next_in_idx += 1
            inputs.extend(["-ss", f"{st:.2f}", "-t", f"{raw_dur:.2f}", "-i", str(video_path)])
            main_idx = next_in_idx
            next_in_idx += 1

            t_fade_st = max(0.20, teaser_dur - 0.16)
            a_fade_st = max(0.20, teaser_dur - 0.12)
            t_vtime = f"setpts=PTS/{TEASER_SPEED:.4f},fps={FPS},setsar=1"
            fc_parts.append(
                _build_scene_vf(
                    f"{teaser_idx}:v",
                    "tv",
                    t_vtime,
                    is_vertical=is_vertical,
                    zoom=teaser_zoom,
                    extra_post=f"vignette=PI/4.5,fade=t=out:st={t_fade_st:.2f}:d=0.16",
                    suspense_level=eff_level,
                )
            )
            fc_parts.append(
                f"[{teaser_idx}:a:0]atempo={TEASER_SPEED:.4f},aresample=44100,"
                f"aformat=sample_fmts=fltp:sample_rates=44100:channel_layouts=stereo,"
                f"afade=t=out:st={a_fade_st:.2f}:d=0.12[ta]"
            )
            m_post = f"fade=t=in:st=0:d=0.12,tpad=stop_mode=clone:stop_duration={outro_sec:.2f}"
            m_apost = f",afade=t=in:st=0:d=0.08,apad=pad_dur={outro_sec:.2f}"
        else:
            inputs.extend(["-ss", f"{st:.2f}", "-t", f"{raw_dur:.2f}", "-i", str(video_path)])
            main_idx = next_in_idx
            next_in_idx += 1
            m_post = f"tpad=stop_mode=clone:stop_duration={outro_sec:.2f}"
            m_apost = f",apad=pad_dur={outro_sec:.2f}"

        if use_jump:
            m_vtime = f"fps={FPS},select='{keep_expr}',setpts=N/({FPS}*{speed:.4f}*TB),fps={FPS},setsar=1"
            m_achain = (
                f"[{main_idx}:a:0]aselect='{keep_expr}',asetpts=N/SR/TB,atempo={speed:.4f},"
                f"aresample=44100,aformat=sample_fmts=fltp:sample_rates=44100:channel_layouts=stereo{m_apost}[ma]"
            )
        else:
            m_vtime = f"setpts=PTS/{speed:.4f},fps={FPS},setsar=1"
            m_achain = (
                f"[{main_idx}:a:0]atempo={speed:.4f},"
                f"aresample=44100,aformat=sample_fmts=fltp:sample_rates=44100:channel_layouts=stereo{m_apost}[ma]"
            )

        ep_zoom = round(1.04 + ((part_num % 3) * 0.01) + (0.02 if eff_level == "extreme" else 0.0), 2)
        fc_parts.append(
            _build_scene_vf(
                f"{main_idx}:v",
                "mv",
                m_vtime,
                is_vertical=is_vertical,
                zoom=ep_zoom,
                extra_post=m_post,
                suspense_level=eff_level,
            )
        )
        fc_parts.append(m_achain)

        if teaser:
            fc_parts.append("[tv][ta][mv][ma]concat=n=2:v=1:a=1[vcat][acat]")
            cur_v = "vcat"
            voice_src = "acat"
        else:
            cur_v = "mv"
            voice_src = "ma"

        # Efectos cinematográficos de suspenso sobre el timeline unificado:
        # 1) Flash/glitch breve en el corte teaser -> cuerpo
        # 2) Pulso de tensión dramática en el pico clímax
        # 3) Oscurecimiento, desaturación y viñeta profunda en el freeze-frame cliffhanger final
        grade_filters = []
        if teaser and teaser_dur > 0.3:
            fl_st = max(0.0, teaser_dur - 0.06)
            fl_en = teaser_dur + 0.07
            fl_br = 0.24 if eff_level == "extreme" else 0.16
            grade_filters.append(f"eq=brightness={fl_br:.2f}:contrast=1.24:enable='between(t,{fl_st:.3f},{fl_en:.3f})'")
        if eff_level in ("high", "extreme") and body_dur > 6.0:
            cl_st = max(teaser_dur + 0.5, climax_out_t - 0.9)
            cl_en = min(outro_start - 0.2, climax_out_t + 1.6)
            if cl_en > cl_st + 0.4:
                cl_ct = 1.14 if eff_level == "extreme" else 1.09
                grade_filters.append(f"eq=contrast={cl_ct:.2f}:saturation=1.12:enable='between(t,{cl_st:.3f},{cl_en:.3f})'")
        freeze_br = -0.22 if eff_level == "extreme" else -0.17
        freeze_sat = 0.48 if eff_level == "extreme" else 0.58
        grade_filters.append(
            f"eq=brightness={freeze_br:.2f}:contrast=1.12:saturation={freeze_sat:.2f}:enable='gte(t,{outro_start:.3f})'"
        )
        grade_filters.append(f"vignette=angle=PI/3.1:enable='gte(t,{outro_start:.3f})'")
        fc_parts.append(f"[{cur_v}]{','.join(grade_filters)}[vgrade]")
        cur_v = "vgrade"

        if need_ass:
            fc_parts.append(f"[{cur_v}]ass='{ass_esc}'[vsub]")
            cur_v = "vsub"

        # Composición alpha de Remotion (`hook_overlay` + `outro_overlay`)
        if remotion_used and remotion_meta:
            hook_ov = str(remotion_meta["hook_overlay"])
            outro_ov = str(remotion_meta["outro_overlay"])
            ov_codec = str(remotion_meta.get("codec") or "")
            use_vp9_dec = ("vp9" in ov_codec.lower()) or hook_ov.lower().endswith(".webm")

            if use_vp9_dec:
                inputs.extend(["-c:v", "libvpx-vp9", "-i", hook_ov])
            else:
                inputs.extend(["-i", hook_ov])
            hook_in_idx = next_in_idx
            next_in_idx += 1

            if use_vp9_dec:
                inputs.extend(["-c:v", "libvpx-vp9", "-i", outro_ov])
            else:
                inputs.extend(["-i", outro_ov])
            outro_in_idx = next_in_idx
            next_in_idx += 1

            rem_intro = float(remotion_meta.get("intro_sec") or intro_overlay_sec)
            fc_parts.append(f"[{cur_v}]format=yuva420p[vb_alpha]")
            fc_parts.append(f"[{hook_in_idx}:v]setpts=PTS-STARTPTS[hov]")
            fc_parts.append(
                f"[vb_alpha][hov]overlay=0:0:eof_action=pass:shortest=0:enable='between(t,0,{rem_intro:.3f})'[vrem1]"
            )
            fc_parts.append(f"[{outro_in_idx}:v]setpts=PTS-STARTPTS+{outro_start:.3f}/TB[oov]")
            fc_parts.append(
                f"[vrem1][oov]overlay=0:0:eof_action=pass:shortest=0:enable='gte(t,{outro_start:.3f})',format=yuv420p[vrem2]"
            )
            cur_v = "vrem2"

        # Mezcla de audio adaptativa: diálogo + BGM con ducking + SFX (whoosh en cold-open, boom en corte y freeze-frame)
        fc_parts.append(
            f"[{voice_src}]bass=g=1.4:f=140,treble=g=1.0:f=5500,loudnorm=I=-15:TP=-1.5:LRA=11,aresample=44100,"
            f"aformat=sample_fmts=fltp:sample_rates=44100:channel_layouts=stereo[voice_norm]"
        )
        audio_mix_labels: list[str] = []

        if has_bgm:
            bgm_idx = next_in_idx
            next_in_idx += 1
            bgm_offset = round(((part_num * 13) % 72), 1)
            inputs.extend(["-stream_loop", "-1", "-ss", f"{bgm_offset:.1f}", "-i", str(BGM_FILE)])
            bgm_vol = {"normal": 0.11, "high": 0.145, "extreme": 0.175}[eff_level]
            fc_parts.append("[voice_norm]asplit=2[v_mix][v_sc]")
            fc_parts.append(
                f"[{bgm_idx}:a:0]atrim=0:{out_dur + 2.0:.2f},asetpts=PTS-STARTPTS,"
                f"highpass=f=85,lowpass=f=3200,volume={bgm_vol:.3f},afade=t=in:st=0:d=0.35,"
                f"afade=t=out:st={max(0.5, out_dur - 0.45):.2f}:d=0.45,"
                f"aresample=44100,aformat=sample_fmts=fltp:sample_rates=44100:channel_layouts=stereo[bgm_raw]"
            )
            # Sidechain ducking: baja BGM bajo diálogo y sube de forma natural en pausas y en el freeze-frame cliffhanger
            fc_parts.append(
                "[bgm_raw][v_sc]sidechaincompress=threshold=0.035:ratio=6:attack=35:release=320:makeup=1[bgm_duck]"
            )
            audio_mix_labels.extend(["[v_mix]", "[bgm_duck]"])
        else:
            audio_mix_labels.append("[voice_norm]")

        # SFX 1: Whoosh de entrada en Cold-Open Teaser
        if teaser and has_whoosh:
            w_idx = next_in_idx
            next_in_idx += 1
            inputs.extend(["-i", str(SFX_WHOOSH)])
            w_vol = 0.48 if eff_level == "extreme" else 0.38
            fc_parts.append(
                f"[{w_idx}:a:0]aresample=44100,aformat=sample_fmts=fltp:sample_rates=44100:channel_layouts=stereo,"
                f"volume={w_vol:.2f},adelay=40|40[sfx_whoosh]"
            )
            audio_mix_labels.append("[sfx_whoosh]")

        # SFX 2: Boom impact en el corte Teaser -> Cuerpo
        if teaser and has_boom:
            b1_idx = next_in_idx
            next_in_idx += 1
            inputs.extend(["-i", str(SFX_BOOM)])
            cut_ms = max(100, int(round((teaser_dur - 0.06) * 1000)))
            b1_vol = 0.62 if eff_level == "extreme" else 0.50
            fc_parts.append(
                f"[{b1_idx}:a:0]aresample=44100,aformat=sample_fmts=fltp:sample_rates=44100:channel_layouts=stereo,"
                f"volume={b1_vol:.2f},adelay={cut_ms}|{cut_ms}[sfx_boom_cut]"
            )
            audio_mix_labels.append("[sfx_boom_cut]")

        # SFX 3: Golpe de tensión / heartbeat sting al entrar en el Cliffhanger Freeze-Frame Outro
        if has_boom and outro_start > 1.0:
            b2_idx = next_in_idx
            next_in_idx += 1
            inputs.extend(["-i", str(SFX_BOOM)])
            outro_ms = max(500, int(round(outro_start * 1000)))
            b2_vol = 0.52 if eff_level == "extreme" else 0.42
            fc_parts.append(
                f"[{b2_idx}:a:0]aresample=44100,aformat=sample_fmts=fltp:sample_rates=44100:channel_layouts=stereo,"
                f"lowpass=f=900,volume={b2_vol:.2f},adelay={outro_ms}|{outro_ms}[sfx_boom_outro]"
            )
            audio_mix_labels.append("[sfx_boom_outro]")

        if len(audio_mix_labels) > 1:
            fc_parts.append(
                f"{''.join(audio_mix_labels)}amix=inputs={len(audio_mix_labels)}:duration=first:dropout_transition=0:normalize=0,"
                f"alimiter=limit=0.95[afin]"
            )
        else:
            fc_parts.append(f"{audio_mix_labels[0]}alimiter=limit=0.95[afin]")

        def _run_ffmpeg_encode(use_vaapi_flag: bool):
            parts_copy = list(fc_parts)
            if use_vaapi_flag:
                parts_copy.append(f"[{cur_v}]format=nv12,hwupload[vfin]")
                v_map = "[vfin]"
                v_enc = ["-c:v", "h264_vaapi", "-bf", "0", "-b:v", "4500k", "-maxrate", "5500k", "-r", str(FPS), "-g", str(FPS * 2)]
            else:
                v_map = f"[{cur_v}]"
                v_enc = ["-c:v", "libx264", "-preset", "veryfast", "-crf", "20", "-pix_fmt", "yuv420p", "-r", str(FPS), "-g", str(FPS * 2)]
            cmd = [
                "ffmpeg", "-y", "-v", "error",
                *(["-vaapi_device", "/dev/dri/renderD128"] if use_vaapi_flag else []),
                *inputs,
                "-filter_complex", ";".join(parts_copy),
                "-map", v_map,
                "-map", "[afin]",
                *v_enc,
                "-c:a", "aac", "-b:a", "160k", "-ar", "44100", "-ac", "2",
                "-map_metadata", "-1", "-map_chapters", "-1",
                "-fflags", "+bitexact", "-flags:v", "+bitexact", "-flags:a", "+bitexact",
                "-movflags", "+faststart",
                str(out_mp4),
            ]
            subprocess.run(cmd, check=True, timeout=300)

        out_mp4.parent.mkdir(parents=True, exist_ok=True)
        use_vaapi = os.path.exists("/dev/dri/renderD128")
        try:
            _run_ffmpeg_encode(use_vaapi)
        except subprocess.CalledProcessError:
            if not use_vaapi:
                raise
            _run_ffmpeg_encode(False)

    actual_dur = out_dur
    try:
        actual_dur = float(_ffprobe_info(out_mp4)["duration"] or out_dur)
    except Exception:
        pass

    if not preview_only:
        next_part_obj["uploaded"] = True
        next_part_obj["uploaded_at"] = time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime())
        done_cnt = sum(1 for p in parts if p.get("uploaded"))
        target_series["uploaded_parts"] = done_cnt
        target_series["next_part"] = min(total_parts, done_cnt + 1)
        if done_cnt >= total_parts:
            target_series["status"] = "completed"
            done_scope = _norm_handle(target_series.get("target_handle", ""))
            for s in series_list:
                if s.get("status") == "queued" and _norm_handle(s.get("target_handle", "")) == done_scope:
                    s["status"] = "active"
                    break
        _save_queue(q)

    return {
        "ok": True,
        "series_id": target_series["id"],
        "part": part_num,
        "max_parts": total_parts,
        "total_parts": total_parts,
        "mode": eff_mode,
        "suspense_level": eff_level,
        "suspense_score": suspense_score,
        "moment_type": moment_type,
        "story_beat": story_beat,
        "prev_recap": prev_recap,
        "cliffhanger_question": cliffhanger_question,
        "climax_sec": round(climax_sec, 2),
        "render_engine": eff_engine,
        "remotion_used": remotion_used,
        "start_sec": st,
        "end_sec": en,
        "raw_span_sec": round(raw_dur, 1),
        "segments_kept": len(rel_segs),
        "speed": speed,
        "teaser": teaser,
        "hook_text": hook_text,
        "cliffhanger": cliff_txt[:90],
        "title": target_series["title"],
        "caption": caption[:175],
        "hashtags": hashtags,
        "video_path": str(out_mp4),
        "duration": round(actual_dur, 1),
        "source_file": target_series["video_file"],
    }


def reanalyze_series(
    series_id: str = "",
    mode: str | None = None,
    suspense_level: str | None = None,
    render_engine: str | None = None,
    clip_sec: int | None = None,
    max_moments: int | None = None,
    speed: float | None = None,
    trim_silence: bool | None = None,
    use_llm: bool = True,
) -> dict:
    """
    Re-analiza con el motor multi-señal de suspenso ÚNICAMENTE las partes/momentos pendientes
    de una serie existente sin tocar las partes ya publicadas (`uploaded == True`).
    """
    q = _load_queue()
    series_list = q.get("series") or []
    target = None
    for s in series_list:
        if (series_id and s.get("id") == series_id) or (not series_id and s.get("status") == "active"):
            target = s
            break
    if not target:
        raise ValueError(f"Serie no encontrada: {series_id or 'activa'}")

    eff_mode = normalize_mode(mode if mode is not None else target.get("mode"), default="story_arc")
    eff_level = normalize_suspense_level(suspense_level if suspense_level is not None else target.get("suspense_level"), default="high")
    eff_engine = normalize_render_engine(render_engine if render_engine is not None else target.get("render_engine"), default="hybrid_remotion")
    eff_clip_sec = max(35, min(115, int(clip_sec if clip_sec is not None else (target.get("clip_sec") or DEFAULT_CLIP_SEC))))
    eff_max_moments = max(1, min(40, int(max_moments if max_moments is not None else (target.get("max_moments") or 15))))
    eff_speed = max(1.0, min(1.5, float(speed if speed is not None else (target.get("speed") or DEFAULT_SPEED))))
    eff_trim = bool(target.get("trim_silence", True)) if trim_silence is None else bool(trim_silence)

    video_path = INBOX_DIR / str(target.get("video_file") or "")
    sub_file = target.get("sub_file") or ""
    subs = _load_any_subtitles(INBOX_DIR / sub_file) if (sub_file and (INBOX_DIR / sub_file).exists()) else []
    total_dur = float(target.get("total_duration_sec") or 0.0)
    if total_dur <= 0 and video_path.exists():
        total_dur = float(_ffprobe_info(video_path)["duration"])
    if total_dur <= 0:
        raise RuntimeError(f"No se pudo determinar duración para re-analizar '{target.get('id')}'.")

    uploaded_parts = [p for p in (target.get("parts") or []) if p.get("uploaded")]
    start_cursor = float(uploaded_parts[-1]["end_sec"]) if uploaded_parts else (2.0 if total_dur > 40 else 0.0)
    start_idx = len(uploaded_parts) + 1
    prev_beat = str(uploaded_parts[-1].get("story_beat") or uploaded_parts[-1].get("cliffhanger") or "") if uploaded_parts else ""
    uploaded_ranges = [(float(p.get("start_sec") or 0.0), float(p.get("end_sec") or 0.0)) for p in uploaded_parts]

    new_remaining = _build_mode_parts(
        total_dur=total_dur,
        subs=subs,
        video_path=video_path if video_path.exists() else None,
        mode=eff_mode,
        clip_sec=eff_clip_sec,
        speed=eff_speed,
        trim_silence=eff_trim,
        suspense_level=eff_level,
        max_moments=eff_max_moments,
        start_cursor=start_cursor,
        start_part_idx=start_idx,
        prev_story_beat=prev_beat,
        uploaded_ranges=uploaded_ranges,
        series_title=str(target.get("title") or ""),
        use_llm=use_llm,
    )

    all_parts = uploaded_parts + new_remaining
    avg_score = compute_avg_suspense_score(all_parts)
    now_iso = time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime())

    target["parts"] = all_parts
    target["mode"] = eff_mode
    target["suspense_level"] = eff_level
    target["render_engine"] = eff_engine
    target["clip_sec"] = eff_clip_sec
    target["max_moments"] = eff_max_moments
    target["speed"] = round(eff_speed, 2)
    target["trim_silence"] = eff_trim
    target["total_parts"] = len(all_parts)
    target["uploaded_parts"] = len(uploaded_parts)
    target["next_part"] = min(len(all_parts), len(uploaded_parts) + 1) if all_parts else 1
    target["avg_suspense_score"] = avg_score
    target["analyzed_at"] = now_iso
    if len(uploaded_parts) < len(all_parts) and target.get("status") == "completed":
        target["status"] = "active"
    _save_queue(q)

    return {
        "ok": True,
        "series": [_series_summary(s) for s in series_list],
        "updated": _series_summary(target),
        "updated_parts_count": len(new_remaining),
        "total_parts": len(all_parts),
        "avg_suspense_score": avg_score,
        "sample_next_parts": all_parts[len(uploaded_parts):len(uploaded_parts) + 5],
    }


def list_parts(series_id: str) -> dict:
    """Devuelve las partes/momentos detallados con puntaje de suspenso y metadatos para una serie."""
    q = _load_queue()
    series_list = q.get("series") or []
    target = next((s for s in series_list if s.get("id") == series_id), None)
    if not target:
        raise ValueError(f"Serie no encontrada: {series_id}")
    parts = target.get("parts") or []
    norm_parts = [_normalize_part_item(p, i + 1) for i, p in enumerate(parts)]
    eff_mode = normalize_mode(target.get("mode"), default="story_arc")
    eff_level = normalize_suspense_level(target.get("suspense_level"), default="high")
    eff_engine = normalize_render_engine(target.get("render_engine"), default="hybrid_remotion")
    return {
        "ok": True,
        "series_id": target["id"],
        "title": target.get("title") or target["id"],
        "mode": eff_mode,
        "suspense_level": eff_level,
        "render_engine": eff_engine,
        "avg_suspense_score": compute_avg_suspense_score(parts),
        "total_parts": len(norm_parts),
        "uploaded_parts": sum(1 for p in norm_parts if p.get("uploaded")),
        "parts": norm_parts,
    }


def update_settings(
    series_id: str,
    mode: str | None = None,
    suspense_level: str | None = None,
    render_engine: str | None = None,
    max_moments: int | None = None,
) -> dict:
    """Actualiza modo, nivel de suspenso o motor visual de una serie sin alterar partes ni progreso."""
    q = _load_queue()
    series_list = q.get("series") or []
    target = next((s for s in series_list if s.get("id") == series_id), None)
    if not target:
        raise ValueError(f"Serie no encontrada: {series_id}")
    if mode is not None and str(mode).strip():
        target["mode"] = normalize_mode(mode, default="story_arc")
    if suspense_level is not None and str(suspense_level).strip():
        target["suspense_level"] = normalize_suspense_level(suspense_level, default="high")
    if render_engine is not None and str(render_engine).strip():
        target["render_engine"] = normalize_render_engine(render_engine, default="hybrid_remotion")
    if max_moments is not None:
        target["max_moments"] = max(1, min(40, int(max_moments)))
    _save_queue(q)
    return {
        "ok": True,
        "series": [_series_summary(s) for s in series_list],
        "updated": _series_summary(target),
    }


def rebuild_series_parts(
    series_id: str = "",
    clip_sec: int = DEFAULT_CLIP_SEC,
    speed: float = DEFAULT_SPEED,
    trim_silence: bool = True,
) -> dict:
    """Re-segmenta en modo Turbo las partes pendientes conservando intactas las partes ya publicadas."""
    q = _load_queue()
    series_list = q.get("series") or []
    target = None
    for s in series_list:
        if (series_id and s.get("id") == series_id) or (not series_id and s.get("status") == "active"):
            target = s
            break
    if not target:
        raise ValueError(f"Serie no encontrada: {series_id or 'activa'}")

    sub_file = target.get("sub_file") or ""
    subs = _load_any_subtitles(INBOX_DIR / sub_file) if (sub_file and (INBOX_DIR / sub_file).exists()) else []
    total_dur = float(target.get("total_duration_sec") or 0.0)
    if total_dur <= 0:
        total_dur = float(_ffprobe_info(INBOX_DIR / target["video_file"])["duration"])

    uploaded_parts = [p for p in (target.get("parts") or []) if p.get("uploaded")]
    start_cursor = float(uploaded_parts[-1]["end_sec"]) if uploaded_parts else (2.0 if total_dur > 40 else 0.0)
    start_idx = len(uploaded_parts) + 1

    new_remaining = _compute_sequential_parts(
        total_dur,
        subs,
        clip_sec=clip_sec,
        start_cursor=start_cursor,
        start_part_idx=start_idx,
        speed=speed,
        trim_silence=trim_silence,
    )
    all_parts = uploaded_parts + new_remaining
    target["parts"] = all_parts
    target["clip_sec"] = int(clip_sec)
    target["speed"] = round(float(speed), 2)
    target["trim_silence"] = bool(trim_silence)
    target["total_parts"] = len(all_parts)
    target["uploaded_parts"] = len(uploaded_parts)
    target["next_part"] = min(len(all_parts), len(uploaded_parts) + 1)
    if len(uploaded_parts) < len(all_parts) and target.get("status") == "completed":
        target["status"] = "active"
    _save_queue(q)

    return {
        "ok": True,
        "series": _series_summary(target),
        "sample_next_parts": all_parts[len(uploaded_parts):len(uploaded_parts) + 5],
    }


def list_series() -> dict:
    q = _load_queue()
    out = [_series_summary(s) for s in (q.get("series") or [])]
    return {"ok": True, "series": out, "updated_at": q.get("updated_at") or ""}


def activate_series(series_id: str) -> dict:
    q = _load_queue()
    series_list = q.get("series") or []
    target = next((s for s in series_list if s.get("id") == series_id), None)
    if not target:
        raise ValueError(f"Serie no encontrada: {series_id}")
    scope_handle = _norm_handle(target.get("target_handle", ""))
    for s in series_list:
        if s.get("id") == series_id:
            s["status"] = "active"
        elif s.get("status") == "active" and _norm_handle(s.get("target_handle", "")) == scope_handle:
            s["status"] = "queued"
    _save_queue(q)
    return list_series()


def assign_series(series_id: str, target_handle: str = "") -> dict:
    q = _load_queue()
    series_list = q.get("series") or []
    target = next((s for s in series_list if s.get("id") == series_id), None)
    if not target:
        raise ValueError(f"Serie no encontrada: {series_id}")
    new_handle = _norm_handle(target_handle)
    target["target_handle"] = new_handle
    # Si la cuenta destino aún no tiene ninguna serie activa y esta está en cola, activarla automáticamente
    if target.get("status") == "queued":
        has_active = any(
            s.get("id") != series_id
            and s.get("status") == "active"
            and _norm_handle(s.get("target_handle", "")) == new_handle
            for s in series_list
        )
        if not has_active:
            target["status"] = "active"
    elif target.get("status") == "active":
        # Si ya había otra serie activa para la misma cuenta destino, pasar la otra a cola
        for s in series_list:
            if s.get("id") != series_id and s.get("status") == "active" and _norm_handle(s.get("target_handle", "")) == new_handle:
                s["status"] = "queued"
    _save_queue(q)
    return list_series()


def set_next_part(series_id: str, next_part: int) -> dict:
    q = _load_queue()
    series_list = q.get("series") or []
    target = next((s for s in series_list if s.get("id") == series_id), None)
    if not target:
        raise ValueError(f"Serie no encontrada: {series_id}")
    parts = target.get("parts") or []
    total = len(parts)
    if total == 0:
        raise ValueError("La serie no tiene episodios segmentados.")
    n = max(1, min(total, int(next_part)))
    now_iso = time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime())
    for p in parts:
        pno = int(p.get("part") or 0)
        if pno < n:
            p["uploaded"] = True
            p.setdefault("uploaded_at", now_iso)
        else:
            p["uploaded"] = False
            p.pop("uploaded_at", None)
    uploaded_cnt = sum(1 for p in parts if p.get("uploaded"))
    target["uploaded_parts"] = uploaded_cnt
    target["next_part"] = n
    if target.get("status") == "completed":
        target["status"] = "queued"
    _save_queue(q)
    return list_series()


def delete_series(series_id: str) -> dict:
    q = _load_queue()
    remaining = []
    removed = None
    for s in q.get("series") or []:
        if s.get("id") == series_id:
            removed = s
        else:
            remaining.append(s)
    if not removed:
        raise ValueError(f"Serie no encontrada: {series_id}")
    # Limpiar archivos de disco para liberar espacio
    for fname in (removed.get("video_file"), removed.get("sub_file")):
        if fname:
            try:
                (INBOX_DIR / fname).unlink(missing_ok=True)
            except Exception:
                pass
    if removed.get("status") == "active":
        removed_scope = _norm_handle(removed.get("target_handle", ""))
        for s in remaining:
            if s.get("status") == "queued" and _norm_handle(s.get("target_handle", "")) == removed_scope:
                s["status"] = "active"
                break
    q["series"] = remaining
    _save_queue(q)
    return list_series()


def main():
    parser = argparse.ArgumentParser(description="Motor de Novelas con Suspenso y Momentos Épicos para TikTok (Projecto 9x)")
    parser.add_argument("--ingest-series", action="store_true", help="Descargar video/serie completa y analizar en modo story_arc o epic_moments")
    parser.add_argument("--reanalyze-series", default="", help="Re-analizar con suspenso las partes pendientes de una serie existente")
    parser.add_argument("--list-parts", default="", help="Listar partes/momentos con puntajes de suspenso de una serie")
    parser.add_argument("--update-settings", default="", help="Actualizar modo, suspenso o motor visual de una serie sin re-analizar")
    parser.add_argument("--rebuild-series", nargs="?", const="active", default="", help="Re-calcular partes pendientes en modo Turbo")
    parser.add_argument("--list-series", action="store_true", help="Listar series en cola")
    parser.add_argument("--activate-series", default="", help="Marcar una serie como activa")
    parser.add_argument("--assign-series", default="", help="Asignar una serie a una cuenta específica (usar con --target-handle)")
    parser.add_argument("--set-next-part", default="", help="Ajustar el próximo episodio de una serie (usar con --part N)")
    parser.add_argument("--part", type=int, default=None, help="Número de parte/momento específico para --set-next-part o --out --preview")
    parser.add_argument("--delete-series", default="", help="Eliminar una serie y sus archivos")
    parser.add_argument("--target-handle", default="", help="Cuenta TikTok exclusiva para esta serie (vacío = compartida)")
    parser.add_argument("--url", default="", help="URL del video o serie completa (YouTube, Dailymotion, etc.)")
    parser.add_argument("--title", default="", help="Nombre corto opcional para mostrar arriba del video")
    parser.add_argument("--mode", choices=list(VALID_MODES), default=None, help="Modo de extracción: story_arc (novela con hilo) o epic_moments (momentos épicos)")
    parser.add_argument("--suspense-level", choices=list(VALID_SUSPENSE_LEVELS), default=None, help="Nivel de suspenso: normal, high o extreme")
    parser.add_argument("--render-engine", choices=list(VALID_RENDER_ENGINES), default=None, help="Motor visual: hybrid_remotion o ffmpeg_fast")
    parser.add_argument("--max-moments", type=int, default=None, help="Máximo de momentos épicos a extraer en modo epic_moments (1-40)")
    parser.add_argument("--clip-sec", type=int, default=None, help="Duración final por parte en segundos (35-115)")
    parser.add_argument("--max-dur", type=float, default=0.0, help="Duración máxima objetivo por episodio al renderizar (segundos, 0=sin límite)")
    parser.add_argument("--speed", type=float, default=None, help="Factor de velocidad dinámica (1.0-1.5)")
    parser.add_argument("--no-trim-silence", action="store_true", help="Desactivar recorte de silencios muertos")
    parser.add_argument("--series-id", default="", help="ID de serie opcional para renderizar")
    parser.add_argument("--out", default="", help="Ruta de salida del MP4 de la siguiente parte")
    parser.add_argument("--preview", action="store_true", help="Renderizar sin marcar la parte como subida")
    parser.add_argument("--burn-subs", action="store_true", help="Quemar subtítulos ASS sobre el video (desactivado por defecto)")
    args = parser.parse_args()

    try:
        if args.list_series:
            result = list_series()
        elif args.list_parts:
            result = list_parts(args.list_parts)
        elif args.update_settings:
            result = update_settings(
                args.update_settings,
                mode=args.mode,
                suspense_level=args.suspense_level,
                render_engine=args.render_engine,
                max_moments=args.max_moments,
            )
        elif args.reanalyze_series:
            result = reanalyze_series(
                series_id=args.reanalyze_series,
                mode=args.mode,
                suspense_level=args.suspense_level,
                render_engine=args.render_engine,
                clip_sec=args.clip_sec,
                max_moments=args.max_moments,
                speed=args.speed,
                trim_silence=(False if args.no_trim_silence else None),
            )
        elif args.rebuild_series:
            sid = "" if args.rebuild_series == "active" else args.rebuild_series
            result = rebuild_series_parts(
                series_id=sid,
                clip_sec=args.clip_sec if args.clip_sec is not None else DEFAULT_CLIP_SEC,
                speed=args.speed if args.speed is not None else DEFAULT_SPEED,
                trim_silence=not args.no_trim_silence,
            )
        elif args.activate_series:
            result = activate_series(args.activate_series)
        elif args.assign_series:
            result = assign_series(args.assign_series, args.target_handle)
        elif args.set_next_part:
            result = set_next_part(args.set_next_part, args.part if args.part is not None else 1)
        elif args.delete_series:
            result = delete_series(args.delete_series)
        elif args.ingest_series:
            result = ingest_full_series(
                args.url,
                custom_title=args.title,
                clip_sec=args.clip_sec if args.clip_sec is not None else DEFAULT_CLIP_SEC,
                burn_subs=args.burn_subs,
                speed=args.speed if args.speed is not None else DEFAULT_SPEED,
                trim_silence=not args.no_trim_silence,
                target_handle=args.target_handle,
                mode=args.mode or "story_arc",
                suspense_level=args.suspense_level or "high",
                render_engine=args.render_engine or "hybrid_remotion",
                max_moments=args.max_moments if args.max_moments is not None else 15,
            )
        elif args.out:
            result = render_next_part(
                Path(args.out),
                series_id=args.series_id,
                manual_url=args.url,
                preview_only=args.preview,
                target_handle=args.target_handle,
                max_dur=args.max_dur,
                part_num_override=args.part,
                mode_override=args.mode,
                suspense_level_override=args.suspense_level,
                render_engine_override=args.render_engine,
            )
        else:
            parser.error(
                "Debes indicar --ingest-series, --reanalyze-series, --list-parts, --update-settings, "
                "--rebuild-series, --list-series, --activate-series, --delete-series o --out."
            )
        print(json.dumps(result, ensure_ascii=False))
    except Exception as exc:
        print(json.dumps({"ok": False, "error": str(exc)}, ensure_ascii=False))
        sys.exit(1)


if __name__ == "__main__":
    main()
