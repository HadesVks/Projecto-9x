#!/usr/bin/env python3
"""
clip_dub_sfx_engine.py — Auto-Doblaje Neural al Español + SFX + Subtítulos Dinámicos (Projecto 9x)

Pipeline 100% local/sin APIs de pago:
1. Detecta el idioma real del audio con faster-whisper (base int8 vía numpy, sin PyAV).
2. Si el audio NO está en español y --auto-dub está activo:
   - Traduce y adapta cada frase al español natural/viral con el LLM local (:11434).
   - Sintetiza cada línea con qwen3-voice-server (:5002, Qwen3-TTS 0.6B INT8 local).
   - Ajusta velocidad (atempo <= 1.38x) para no solapar frases y mezcla sobre el audio original atenuado (ambiente/juego).
3. Si el audio YA está en español: conserva la voz original intacta.
4. Genera y mezcla efectos de sonido libres de copyright (whoosh, boom impact, pop) y subtítulos ASS dinámicos.
5. Devuelve tiempos exactos de impacto (`impact_times`) para micro-zooms en el render final de FFmpeg.
"""
import argparse
from concurrent.futures import ThreadPoolExecutor
import json
import os
import re
import subprocess
import tempfile
import urllib.request
import wave
from pathlib import Path

import numpy as np

PROJECT_DIR = Path(__file__).resolve().parent
SFX_DIR = PROJECT_DIR / "data" / "sfx"
LLM_ENDPOINT = os.environ.get("P9X_LLM_ENDPOINT", "http://127.0.0.1:11434/v1/chat/completions")
VOICE_SERVER_URL = os.environ.get("P9X_VOICE_SERVER_URL", "http://127.0.0.1:5002/synthesize")

IMPACT_WORDS_RE = re.compile(
    r"\b(incre[ií]ble|imposible|cuidado|locura|brutal|[eé]pico|secreto|nunca|jam[aá]s|"
    r"millones|gan[oó]|perdi[oó]|explot[oó]|espera|mira|revel[oó]|atrap[oó]|destruy[oó]|"
    r"sorpresa|error|peligro|final|ganador|trampa|mentira|verdad|wow|dios)\b",
    re.IGNORECASE,
)

_WHISPER_MODEL = None


def _write_stereo_wav(path: Path, samples: np.ndarray, sr: int = 48000):
    path.parent.mkdir(parents=True, exist_ok=True)
    clipped = np.clip(samples, -0.98, 0.98)
    pcm = (clipped * 32767.0).astype(np.int16)
    stereo = np.column_stack((pcm, pcm)).ravel()
    with wave.open(str(path), "wb") as wf:
        wf.setnchannels(2)
        wf.setsampwidth(2)
        wf.setframerate(sr)
        wf.writeframes(stereo.tobytes())


def ensure_sfx_pack() -> dict[str, Path]:
    """Sintetiza una vez el pack de efectos de sonido 48kHz libre de copyright en data/sfx/."""
    SFX_DIR.mkdir(parents=True, exist_ok=True)
    sr = 48000
    rng = np.random.default_rng(42)

    whoosh = SFX_DIR / "whoosh_in.wav"
    if not whoosh.exists():
        dur = 0.42
        t = np.linspace(0, dur, int(sr * dur), endpoint=False)
        noise = rng.normal(0, 1, t.size)
        # Suavizado simple tipo filtro paso-banda móvil para aire limpio sin siseo duro
        kernel = np.hanning(31)
        kernel /= kernel.sum()
        smooth = np.convolve(noise, kernel, mode="same")
        env = np.sin(np.pi * (t / dur)) ** 1.6
        sweep = 0.22 * np.sin(2 * np.pi * (160 + 480 * (t / dur)) * t) * env
        sig = (smooth * 0.85 * env + sweep) * 0.72
        _write_stereo_wav(whoosh, sig, sr)

    boom = SFX_DIR / "boom_impact.wav"
    if not boom.exists():
        dur = 0.65
        t = np.linspace(0, dur, int(sr * dur), endpoint=False)
        # Barrido sub-bass exponencial 120Hz -> 36Hz + click inicial
        freq = 36.0 + 84.0 * np.exp(-t * 9.5)
        phase = 2 * np.pi * np.cumsum(freq) / sr
        sub = np.sin(phase) * np.exp(-t * 4.8)
        punch = np.sin(2 * np.pi * 240.0 * t) * np.exp(-t * 38.0) * 0.45
        thump_noise = rng.normal(0, 1, t.size) * np.exp(-t * 28.0) * 0.18
        sig = (sub * 0.85 + punch + thump_noise) * 0.85
        _write_stereo_wav(boom, sig, sr)

    pop = SFX_DIR / "pop_caption.wav"
    if not pop.exists():
        dur = 0.13
        t = np.linspace(0, dur, int(sr * dur), endpoint=False)
        freq = 500.0 + 460.0 * (t / dur)
        phase = 2 * np.pi * np.cumsum(freq) / sr
        env = np.sin(np.pi * (t / dur)) ** 1.3 * np.exp(-t * 14.0)
        sig = np.sin(phase) * env * 0.75
        _write_stereo_wav(pop, sig, sr)

    return {"whoosh": whoosh, "boom": boom, "pop": pop}


def _resolve_media_bin(name: str, env_var: str, defaults: tuple[str, ...]) -> str:
    env_bin = os.environ.get(env_var, "").strip()
    if env_bin:
        if Path(env_bin).is_file() and os.access(env_bin, os.X_OK):
            return env_bin
        raise FileNotFoundError(f"{env_var} no existe o no es ejecutable: {env_bin}")
    for candidate in defaults:
        if Path(candidate).is_file() and os.access(candidate, os.X_OK):
            return candidate
    raise FileNotFoundError(f"Binario '{name}' no encontrado en {', '.join(defaults)}")


def _ffmpeg_bin() -> str:
    return _resolve_media_bin("ffmpeg", "P9X_FFMPEG_BIN", ("/usr/bin/ffmpeg", "/usr/local/bin/ffmpeg"))


def _ffprobe_bin() -> str:
    return _resolve_media_bin("ffprobe", "P9X_FFPROBE_BIN", ("/usr/bin/ffprobe", "/usr/local/bin/ffprobe"))


def _ffprobe_duration(path: Path) -> float:
    try:
        res = subprocess.run(
            [_ffprobe_bin(), "-v", "error", "-show_entries", "format=duration", "-of", "json", str(path)],
            capture_output=True, text=True, timeout=15, check=True,
        )
        return float((json.loads(res.stdout or "{}").get("format") or {}).get("duration") or 0.0)
    except Exception:
        return 0.0


_CJK_RE = re.compile(r"[\u3040-\u30ff\u3400-\u4dbf\u4e00-\u9fff\uac00-\ud7af]")
CJK_LANGS = {"zh", "ko", "ja"}


def _transcribe_and_detect_lang(video_path: Path, start_sec: float = 0.0, duration_sec: float = 0.0) -> tuple[str, float, list[dict]]:
    """Detecta idioma y transcribe el tramo exacto del clip con faster-whisper int8 vía buffer numpy (sin PyAV)."""
    global _WHISPER_MODEL
    try:
        from faster_whisper import WhisperModel
    except Exception:
        return "unknown", 0.0, []

    with tempfile.TemporaryDirectory(prefix="p9x_dub_stt_") as tmpd:
        wav_path = Path(tmpd) / "src16k.wav"
        ff_cmd = [_ffmpeg_bin(), "-y", "-v", "error"]
        if start_sec > 0.01:
            ff_cmd.extend(["-ss", f"{start_sec:.3f}"])
        ff_cmd.extend(["-i", str(video_path)])
        if duration_sec > 0.5:
            ff_cmd.extend(["-t", f"{duration_sec:.3f}"])
        ff_cmd.extend(["-vn", "-ac", "1", "-ar", "16000", "-c:a", "pcm_s16le", str(wav_path)])
        try:
            res = subprocess.run(ff_cmd, capture_output=True, text=True, timeout=45)
        except (subprocess.TimeoutExpired, OSError):
            return "unknown", 0.0, []
        if res.returncode != 0 or not wav_path.exists():
            return "unknown", 0.0, []
        with wave.open(str(wav_path), "rb") as wf:
            pcm = wf.readframes(wf.getnframes())
        audio_np = np.frombuffer(pcm, dtype=np.int16).astype(np.float32) / 32768.0
        if audio_np.size < 2400:
            return "unknown", 0.0, []

        if _WHISPER_MODEL is None:
            _WHISPER_MODEL = WhisperModel("base", device="cpu", compute_type="int8", cpu_threads=6)

        segs_iter, info = _WHISPER_MODEL.transcribe(
            audio_np,
            language=None,
            beam_size=2,
            vad_filter=True,
        )
        lang = str(getattr(info, "language", "") or "unknown").lower()
        prob = float(getattr(info, "language_probability", 0.0) or 0.0)

        out = []
        for s in segs_iter:
            txt = re.sub(r"\s+", " ", str(s.text or "")).strip()
            if not txt or (len(txt) < 2 and not _CJK_RE.search(txt)):
                continue
            st = round(max(0.0, float(s.start)), 3)
            en = round(max(st + 0.35, float(s.end)), 3)
            out.append({"start": st, "end": en, "text": txt})

        # Para chino/coreano/japonés, Whisper task="translate" da un ancla semántica en inglés
        # directamente del audio que evita errores de homófonos al traducir con el LLM local.
        if lang in CJK_LANGS and out:
            try:
                en_iter, _ = _WHISPER_MODEL.transcribe(
                    audio_np,
                    language=lang,
                    task="translate",
                    beam_size=2,
                    vad_filter=True,
                )
                en_segs = [
                    {
                        "start": float(es.start),
                        "end": float(es.end),
                        "text": re.sub(r"\s+", " ", str(es.text or "")).strip(),
                    }
                    for es in en_iter
                    if str(es.text or "").strip()
                ]
                for seg in out:
                    overlapping = [
                        e["text"]
                        for e in en_segs
                        if e["end"] > seg["start"] + 0.1 and e["start"] < seg["end"] - 0.1
                    ]
                    if overlapping:
                        seg["en_hint"] = " ".join(overlapping)[:240]
            except Exception:
                pass

        return lang, round(prob, 3), out


def _clean_llm_json(raw: str):
    txt = str(raw or "")
    txt = re.sub(r"<think>[\s\S]*?</think>", "", txt, flags=re.IGNORECASE)
    if "</think>" in txt:
        txt = txt.split("</think>", 1)[-1]
    txt = txt.strip()
    m = re.search(r"(\[[\s\S]*\]|\{[\s\S]*\})", txt)
    if not m:
        return None
    try:
        return json.loads(m.group(1))
    except Exception:
        return None


def _translate_single_line_es(text: str, src_lang: str, en_hint: str = "") -> str:
    """Reintento puntual para una línea que quedó sin traducir o con caracteres CJK residuales."""
    hint_line = f"\nReferencia en inglés: {en_hint}" if en_hint else ""
    prompt = (
        f"Traduce SOLO esta frase del idioma '{src_lang}' a español latino natural y viral para TikTok. "
        "No incluyas caracteres chinos, coreanos ni japoneses, ni explicaciones. Devuelve únicamente la frase en español.\n"
        f"Frase: {text}{hint_line}"
    )
    try:
        payload = json.dumps({
            "model": "local-model",
            "messages": [{"role": "user", "content": prompt}],
            "temperature": 0.25,
            "max_tokens": 120,
        }).encode("utf-8")
        req = urllib.request.Request(
            LLM_ENDPOINT,
            data=payload,
            headers={"Content-Type": "application/json"},
            method="POST",
        )
        with urllib.request.urlopen(req, timeout=45) as resp:
            body = json.loads(resp.read().decode("utf-8", errors="ignore"))
        raw_txt = (((body.get("choices") or [{}])[0]).get("message") or {}).get("content") or ""
        raw_txt = re.sub(r"<think>[\s\S]*?</think>", "", raw_txt, flags=re.IGNORECASE)
        if "</think>" in raw_txt:
            raw_txt = raw_txt.split("</think>", 1)[-1]
        cleaned = re.sub(r"\s+", " ", raw_txt).strip().strip('"\'«»')
        return cleaned
    except Exception:
        return ""


def _translate_segments_to_spanish(segments: list[dict], src_lang: str) -> list[dict]:
    """Traduce y adapta al español viral todos los segmentos en 1 sola llamada al LLM local (con protección CJK)."""
    if not segments:
        return []
    is_cjk = str(src_lang or "").lower() in CJK_LANGS
    numbered = []
    for idx, s in enumerate(segments):
        row = {"i": idx, "dur": round(max(0.6, s["end"] - s["start"]), 1), "t": s["text"]}
        if s.get("en_hint"):
            row["en"] = s["en_hint"]
        numbered.append(row)

    cjk_rule = (
        "Si el texto está en chino/coreano/japonés, usa el campo 'en' como apoyo semántico, adapta honoríficos "
        "(ej. presidente, jefe, hermano) de forma natural y JAMÁS dejes caracteres chinos, coreanos ni japoneses en la salida.\n"
        if is_cjk else ""
    )
    prompt = (
        f"Eres guionista y director de doblaje VIRAL para TikTok/Reels en español latino natural (idioma original: {src_lang}).\n"
        "Adapta cada línea para que suene como un creador real hablando con energía, emoción y gancho — NO como traducción literal ni robótica.\n"
        "Reglas: frases cortas y fluidas que quepan en 'dur' segundos, español hablado real que atrape desde el segundo 1, "
        "fiel al sentido original (ej: 'Wait a second! Nobody expected this' -> '¡Espera un segundo! Nadie vio venir esto').\n"
        f"{cjk_rule}"
        "Responde SOLO un arreglo JSON válido con el mismo número de elementos: "
        '[{"i": 0, "es": "..."}, ...]. Sin explicaciones ni markdown.\n\n'
        f"Líneas:\n{json.dumps(numbered, ensure_ascii=False)}"
    )
    translated_map = {}
    try:
        payload = json.dumps({
            "model": "local-model",
            "messages": [{"role": "user", "content": prompt}],
            "temperature": 0.35,
            "max_tokens": min(1400, max(260, len(segments) * 75)),
        }).encode("utf-8")
        req = urllib.request.Request(
            LLM_ENDPOINT,
            data=payload,
            headers={"Content-Type": "application/json"},
            method="POST",
        )
        with urllib.request.urlopen(req, timeout=75) as resp:
            body = json.loads(resp.read().decode("utf-8", errors="ignore"))
        raw_txt = (((body.get("choices") or [{}])[0]).get("message") or {}).get("content") or ""
        parsed = _clean_llm_json(raw_txt)
        if isinstance(parsed, dict) and isinstance(parsed.get("lines"), list):
            parsed = parsed["lines"]
        if isinstance(parsed, list):
            for item in parsed:
                if isinstance(item, dict) and "i" in item and item.get("es"):
                    try:
                        idx = int(item["i"])
                    except (TypeError, ValueError):
                        continue
                    es_txt = re.sub(r"\s+", " ", str(item["es"])).strip()
                    if es_txt:
                        translated_map[idx] = es_txt
    except Exception:
        pass

    result = []
    for idx, s in enumerate(segments):
        es_txt = translated_map.get(idx) or ""
        # Protección anti-fuga CJK: si faltó traducir o quedaron caracteres chinos/coreanos/japoneses, reintentar 1 vez
        if (not es_txt or _CJK_RE.search(es_txt)) and (is_cjk or _CJK_RE.search(s["text"])):
            retry_txt = _translate_single_line_es(s["text"], src_lang, s.get("en_hint", ""))
            if retry_txt and not _CJK_RE.search(retry_txt):
                es_txt = retry_txt
        if not es_txt:
            es_txt = s["text"]
        # Jamás enviar caracteres CJK al TTS en español (Qwen3-TTS)
        if _CJK_RE.search(es_txt):
            continue
        result.append({
            "start": s["start"],
            "end": s["end"],
            "orig_text": s["text"],
            "text": es_txt,
        })
    return result


DEFAULT_DUB_VOICE = "qwen3:ryan"
QWEN_VALID_SPEAKERS = {"ryan", "aiden", "dylan", "eric", "uncle_fu", "vivian", "serena", "sohee", "ono_anna"}
QWEN_VALID_EMOTIONS = {"joy", "surprise", "fear", "ang", "sad", "disgust"}


def normalize_dub_voice(voice: str) -> str:
    """Garantiza siempre una voz local Qwen3-TTS 0.6B INT8."""
    raw = str(voice or "").strip().lower()
    if not raw:
        return DEFAULT_DUB_VOICE
    if raw.startswith(("qwen3:", "qwen:")):
        rest = raw.split(":", 1)[1].strip()
        parts = [p.strip() for p in rest.split(":") if p.strip()]
        spk = parts[0] if parts and parts[0] in QWEN_VALID_SPEAKERS else "ryan"
        if len(parts) > 1 and parts[1] in QWEN_VALID_EMOTIONS:
            return f"qwen3:{spk}:{parts[1]}"
        return f"qwen3:{spk}"
    if raw in QWEN_VALID_SPEAKERS:
        return f"qwen3:{raw}"
    return DEFAULT_DUB_VOICE


def _call_voice_server(text: str, out_wav: Path, voice: str, rate: str = "+10%") -> bool:
    safe_voice = normalize_dub_voice(voice)
    payload = json.dumps({
        "text": text,
        "voice": safe_voice,
        "output_path": str(out_wav),
        "split_segments": False,
        "rate": rate,
        "pitch": "+0Hz",
        "volume": "+0%",
    }).encode("utf-8")
    req = urllib.request.Request(
        VOICE_SERVER_URL,
        data=payload,
        headers={"Content-Type": "application/json"},
        method="POST",
    )
    try:
        with urllib.request.urlopen(req, timeout=40) as resp:
            data = json.loads(resp.read().decode("utf-8", errors="ignore"))
        return bool(data.get("status") == "ok" and out_wav.exists() and out_wav.stat().st_size > 200)
    except Exception:
        return False


def _build_dubbed_voice_track(
    segments: list[dict],
    out_dub_wav: Path,
    voice: str,
    total_dur: float,
    tmpdir: Path,
) -> tuple[bool, list[dict]]:
    """Sintetiza cada frase con Qwen3-TTS 0.6B INT8, la encaja en su ventana temporal y genera una pista continua 48kHz."""
    placed = []
    final_segments = []
    safe_voice = normalize_dub_voice(voice)

    def _synth_one(item):
        idx, seg = item
        txt = str(seg.get("text") or "").strip()
        if not txt:
            return idx, None, 0.0
        raw_wav = tmpdir / f"tts_{idx:03d}.wav"
        ok = _call_voice_server(txt, raw_wav, voice=safe_voice, rate="+10%")
        if not ok:
            return idx, None, 0.0
        return idx, raw_wav, _ffprobe_duration(raw_wav)

    with ThreadPoolExecutor(max_workers=2) as pool:
        synth_results = list(pool.map(_synth_one, enumerate(segments)))

    for idx, raw_wav, tts_dur in synth_results:
        if raw_wav is None or tts_dur <= 0.08:
            continue
        seg = segments[idx]
        txt = str(seg.get("text") or "").strip()

        st = float(seg["start"])
        next_st = float(segments[idx + 1]["start"]) if idx + 1 < len(segments) else total_dur
        slot = max(0.85, min(total_dur - st, max(float(seg["end"]) - st, next_st - st - 0.06)))

        use_wav = raw_wav
        eff_dur = tts_dur
        if tts_dur > slot and slot > 0.4:
            tempo = min(1.38, max(1.02, tts_dur / slot))
            fit_wav = tmpdir / f"tts_fit_{idx:03d}.wav"
            r = subprocess.run(
                [
                    _ffmpeg_bin(), "-y", "-v", "error",
                    "-i", str(raw_wav),
                    "-af", f"atempo={tempo:.4f},aresample=48000",
                    "-ar", "48000", "-ac", "2",
                    str(fit_wav),
                ],
                capture_output=True, text=True, timeout=20,
            )
            if r.returncode == 0 and fit_wav.exists():
                use_wav = fit_wav
                eff_dur = tts_dur / tempo

        # Evitar solapamiento con el segmento anterior ya colocado
        if final_segments and st < final_segments[-1]["end"] + 0.04:
            st = round(final_segments[-1]["end"] + 0.04, 3)
        if st >= total_dur - 0.15:
            break
        en = round(min(total_dur, st + eff_dur), 3)
        placed.append((use_wav, int(round(st * 1000))))
        final_segments.append({"start": round(st, 3), "end": en, "text": txt})

    if not placed:
        return False, segments

    inputs = ["-f", "lavfi", "-t", f"{total_dur:.3f}", "-i", "anullsrc=channel_layout=stereo:sample_rate=48000"]
    fc = ["[0:a]aresample=48000,aformat=sample_fmts=fltp:sample_rates=48000:channel_layouts=stereo[base]"]
    mix_labels = ["[base]"]
    for i, (wpath, delay_ms) in enumerate(placed, start=1):
        inputs.extend(["-i", str(wpath)])
        fc.append(
            f"[{i}:a]aresample=48000,aformat=sample_fmts=fltp:sample_rates=48000:channel_layouts=stereo,"
            f"adelay={delay_ms}|{delay_ms}[d{i}]"
        )
        mix_labels.append(f"[d{i}]")

    fc.append(
        f"{''.join(mix_labels)}amix=inputs={len(mix_labels)}:duration=first:dropout_transition=0:normalize=0,"
        f"loudnorm=I=-14:TP=-1.5:LRA=9,aresample=48000[dubout]"
    )
    cmd = [
        _ffmpeg_bin(), "-y", "-v", "error",
        *inputs,
        "-filter_complex", ";".join(fc),
        "-map", "[dubout]",
        "-ar", "48000", "-ac", "2", "-c:a", "pcm_s16le",
        str(out_dub_wav),
    ]
    subprocess.run(cmd, check=True, timeout=60)
    return True, final_segments


def _detect_impact_moments(segments: list[dict], total_dur: float) -> list[float]:
    """Selecciona hasta 3 instantes clave (tras 1.3s) para SFX de impacto y micro-zooms."""
    scored = []
    for s in segments:
        st = float(s["start"])
        if st < 1.3 or st > total_dur - 0.9:
            continue
        txt = str(s.get("text") or "")
        sc = 0.0
        if "!" in txt or "¡" in txt:
            sc += 2.6
        if "?" in txt or "¿" in txt:
            sc += 1.8
        if IMPACT_WORDS_RE.search(txt):
            sc += 2.5
        if sc > 0:
            scored.append((sc, st))

    scored.sort(key=lambda x: (-x[0], x[1]))
    chosen = []
    for _sc, st in scored:
        if all(abs(st - c) >= 4.0 for c in chosen):
            chosen.append(round(st, 2))
        if len(chosen) >= 3:
            break

    if not chosen and total_dur >= 5.0:
        chosen.append(round(total_dur * 0.42, 2))
    chosen.sort()
    return chosen


def _mix_final_audio(
    orig_video: Path,
    dub_wav: Path | None,
    sfx_events: list[tuple[Path, float, float]],
    out_audio_wav: Path,
    total_dur: float,
    has_orig_audio: bool,
    start_sec: float = 0.0,
):
    """Mezcla audio original (atenuado si hay doblaje) + voz doblada + SFX sincronizados sin clipping."""
    inputs = []
    fc = []
    mix_labels = []
    idx = 0

    if has_orig_audio:
        if start_sec > 0.01:
            inputs.extend(["-ss", f"{start_sec:.3f}"])
        inputs.extend(["-t", f"{total_dur:.3f}", "-i", str(orig_video)])
        if dub_wav is not None:
            # Conservar ambiente, risas y efectos de juego debajo del doblaje español
            fc.append(
                f"[{idx}:a:0]atrim=0:{total_dur:.3f},asetpts=PTS-STARTPTS,"
                f"highpass=f=180,lowpass=f=3200,volume=0.16,"
                f"aresample=48000,aformat=sample_fmts=fltp:sample_rates=48000:channel_layouts=stereo[orig]"
            )
        else:
            fc.append(
                f"[{idx}:a:0]atrim=0:{total_dur:.3f},asetpts=PTS-STARTPTS,"
                f"loudnorm=I=-14:TP=-1.5:LRA=11,"
                f"aresample=48000,aformat=sample_fmts=fltp:sample_rates=48000:channel_layouts=stereo[orig]"
            )
        mix_labels.append("[orig]")
        idx += 1
    else:
        inputs.extend(["-f", "lavfi", "-t", f"{total_dur:.3f}", "-i", "anullsrc=channel_layout=stereo:sample_rate=48000"])
        fc.append(f"[{idx}:a]aresample=48000,aformat=sample_fmts=fltp:sample_rates=48000:channel_layouts=stereo[orig]")
        mix_labels.append("[orig]")
        idx += 1

    if dub_wav is not None and dub_wav.exists():
        inputs.extend(["-i", str(dub_wav)])
        # Cadena de mastering vocal tipo locutor viral TikTok (calidez + presencia + aire + punch broadcast)
        fc.append(
            f"[{idx}:a]atrim=0:{total_dur:.3f},asetpts=PTS-STARTPTS,"
            f"highpass=f=85,"
            f"equalizer=f=150:width_type=o:width=1.2:g=2.8,"
            f"equalizer=f=3200:width_type=o:width=1.3:g=3.2,"
            f"equalizer=f=8500:width_type=o:width=1.4:g=1.8,"
            f"acompressor=threshold=-18dB:ratio=3.2:attack=8:release=90:makeup=3.5dB,"
            f"loudnorm=I=-13.5:TP=-1.2:LRA=7,"
            f"aresample=48000,aformat=sample_fmts=fltp:sample_rates=48000:channel_layouts=stereo[dub]"
        )
        mix_labels.append("[dub]")
        idx += 1

    for sfx_i, (sfx_path, at_sec, vol) in enumerate(sfx_events):
        if not sfx_path.exists() or at_sec < 0 or at_sec > total_dur - 0.15:
            continue
        delay_ms = int(round(at_sec * 1000))
        inputs.extend(["-i", str(sfx_path)])
        fc.append(
            f"[{idx}:a]volume={vol:.3f},aresample=48000,"
            f"aformat=sample_fmts=fltp:sample_rates=48000:channel_layouts=stereo,"
            f"adelay={delay_ms}|{delay_ms}[sfx{sfx_i}]"
        )
        mix_labels.append(f"[sfx{sfx_i}]")
        idx += 1

    fade_st = max(0.5, total_dur - 0.30)
    fc.append(
        f"{''.join(mix_labels)}amix=inputs={len(mix_labels)}:duration=first:dropout_transition=0:normalize=0,"
        f"alimiter=limit=0.95,afade=t=out:st={fade_st:.2f}:d=0.30,aresample=48000[afinal]"
    )
    out_audio_wav.parent.mkdir(parents=True, exist_ok=True)
    cmd = [
        _ffmpeg_bin(), "-y", "-v", "error",
        *inputs,
        "-filter_complex", ";".join(fc),
        "-map", "[afinal]",
        "-ar", "48000", "-ac", "2", "-c:a", "pcm_s16le",
        str(out_audio_wav),
    ]
    subprocess.run(cmd, check=True, timeout=60)


def _fmt_ass_ts(sec: float) -> str:
    sec = max(0.0, sec)
    h = int(sec // 3600)
    m = int((sec % 3600) // 60)
    s = sec % 60
    return f"{h}:{m:02d}:{s:05.2f}"


def _esc_ass(txt: str) -> str:
    return txt.replace("\\", "").replace("{", "(").replace("}", ")").replace("\n", " ").strip()


def _write_dynamic_ass(ass_path: Path, segments: list[dict], width: int, height: int):
    """Subtítulos virales dinámicos en bloques cortos (3-5 palabras) con animación pop y 2 tonos."""
    fs = 40 if width <= 720 else 56
    mv = 240 if width <= 720 else 360
    ml = 50 if width <= 720 else 75

    header = f"""[Script Info]
ScriptType: v4.00+
PlayResX: {width}
PlayResY: {height}
ScaledBorderAndShadow: yes

[V4+ Styles]
Format: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding
Style: ViralSub,DejaVu Sans,{fs},&H00FFFFFF,&H0038E2FF,&H00000000,&HA0000000,-1,0,0,0,100,100,0,0,1,6,3,2,{ml},{ml},{mv},1

[Events]
Format: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text
"""
    lines = [header]
    cue_list = []

    for seg in segments:
        txt = _esc_ass(str(seg.get("text") or "")).upper()
        words = txt.split()
        if not words:
            continue
        st = float(seg["start"])
        en = float(seg["end"])
        span = max(0.30, en - st)

        # Dividir en bloques ágiles de máx 4 palabras para lectura instantánea TikTok
        groups = []
        cur = []
        for w in words:
            cur.append(w)
            if len(cur) >= 4 or sum(len(x) + 1 for x in cur) > 22:
                groups.append(" ".join(cur))
                cur = []
        if cur:
            groups.append(" ".join(cur))

        total_chars = max(1, sum(len(g) for g in groups))
        cursor = st
        for gi, g in enumerate(groups):
            g_dur = span * (len(g) / total_chars)
            g_en = en if gi == len(groups) - 1 else min(en, cursor + max(0.24, g_dur))
            cue_list.append((cursor, g_en, g))
            cursor = g_en

    for i, (st, en, txt) in enumerate(cue_list):
        if i + 1 < len(cue_list) and en > cue_list[i + 1][0]:
            en = max(st + 0.14, cue_list[i + 1][0] - 0.02)
        if en <= st + 0.10:
            continue
        is_hot = bool(IMPACT_WORDS_RE.search(txt) or "!" in txt or "?" in txt)
        color_tag = r"\c&H0038E2FF&" if is_hot else ""
        anim = rf"{{\fscx108\fscy108\t(0,95,\fscx100\fscy100){color_tag}}}"
        lines.append(f"Dialogue: 3,{_fmt_ass_ts(st)},{_fmt_ass_ts(en)},ViralSub,,0,0,0,,{anim}{txt}")

    ass_path.parent.mkdir(parents=True, exist_ok=True)
    ass_path.write_text("\n".join(lines) + "\n", encoding="utf-8")


def process_clip(
    input_mp4: Path,
    out_audio_wav: Path,
    out_ass: Path,
    voice: str = DEFAULT_DUB_VOICE,
    auto_dub: bool = True,
    enable_sfx: bool = True,
    enable_subtitles: bool = True,
    width: int = 1080,
    height: int = 1920,
    has_orig_audio: bool = True,
    start_sec: float = 0.0,
    duration_sec: float = 0.0,
) -> dict:
    voice = normalize_dub_voice(voice)
    src_dur = _ffprobe_duration(input_mp4)
    if src_dur <= 0.5:
        return {"ok": False, "error": "Clip de entrada vacío o ilegible."}
    eff_start = max(0.0, min(max(0.0, src_dur - 1.0), float(start_sec or 0.0)))
    rem_dur = max(0.5, src_dur - eff_start)
    total_dur = min(rem_dur, float(duration_sec)) if (duration_sec and float(duration_sec) > 0.5) else rem_dur

    sfx_pack = ensure_sfx_pack() if enable_sfx else {}
    lang, lang_prob, raw_segments = _transcribe_and_detect_lang(input_mp4, start_sec=eff_start, duration_sec=total_dur) if has_orig_audio else ("unknown", 0.0, [])

    should_dub = bool(
        auto_dub
        and has_orig_audio
        and raw_segments
        and lang not in ("es", "unknown")
        and lang_prob >= 0.45
    )

    dubbed = False
    active_segments = raw_segments

    with tempfile.TemporaryDirectory(prefix="p9x_dub_mix_") as tmpd:
        tmpdir = Path(tmpd)
        dub_wav = None

        if should_dub:
            es_segments = _translate_segments_to_spanish(raw_segments, src_lang=lang)
            cand_dub = tmpdir / "dub_voice.wav"
            ok_dub, synced_segments = _build_dubbed_voice_track(
                es_segments, cand_dub, voice=voice, total_dur=total_dur, tmpdir=tmpdir
            )
            if ok_dub:
                dub_wav = cand_dub
                dubbed = True
                active_segments = synced_segments

        impact_times = _detect_impact_moments(active_segments, total_dur)
        sfx_events = []
        if enable_sfx and sfx_pack:
            sfx_events.append((sfx_pack["whoosh"], 0.06, 0.36))
            for idx_imp, t_imp in enumerate(impact_times):
                sfx_events.append((sfx_pack["boom"] if idx_imp < 2 else sfx_pack["pop"], max(0.4, t_imp - 0.06), 0.30 if idx_imp < 2 else 0.25))

        _mix_final_audio(
            orig_video=input_mp4,
            dub_wav=dub_wav,
            sfx_events=sfx_events,
            out_audio_wav=out_audio_wav,
            total_dur=total_dur,
            has_orig_audio=has_orig_audio,
            start_sec=eff_start,
        )

    subtitled = False
    if enable_subtitles and active_segments:
        _write_dynamic_ass(out_ass, active_segments, width=width, height=height)
        subtitled = True

    transcript_es = " ".join(s.get("text", "") for s in active_segments).strip()[:400]
    return {
        "ok": True,
        "detected_language": lang,
        "language_probability": lang_prob,
        "dubbed": dubbed,
        "dub_voice": voice if dubbed else "",
        "segments_count": len(active_segments),
        "sfx_count": len(sfx_events),
        "impact_times": impact_times,
        "subtitled": subtitled,
        "audio_path": str(out_audio_wav),
        "ass_path": str(out_ass) if subtitled else "",
        "transcript_es": transcript_es,
    }


def main():
    parser = argparse.ArgumentParser(description="Motor de Auto-Doblaje ES + SFX + Subtítulos para Clips (Projecto 9x)")
    parser.add_argument("--in", dest="input_mp4", required=True, help="Ruta al clip MP4 descargado")
    parser.add_argument("--out-audio", required=True, help="Ruta WAV de salida mezclada")
    parser.add_argument("--out-ass", required=True, help="Ruta ASS de subtítulos dinámicos")
    parser.add_argument("--voice", default=DEFAULT_DUB_VOICE, help="Voz Qwen3-TTS 0.6B en voice_server (:5002)")
    parser.add_argument("--auto-dub", default="1", help="Auto-doblar si el idioma no es español (1|0)")
    parser.add_argument("--sfx", default="1", help="Añadir efectos de sonido automáticos (1|0)")
    parser.add_argument("--subtitles", default="1", help="Generar subtítulos dinámicos ASS (1|0)")
    parser.add_argument("--width", type=int, default=1080)
    parser.add_argument("--height", type=int, default=1920)
    parser.add_argument("--start-sec", type=float, default=0.0)
    parser.add_argument("--duration-sec", type=float, default=0.0)
    parser.add_argument("--has-audio", default="1", help="Si el clip origen tiene pista de audio (1|0)")
    args = parser.parse_args()

    res = process_clip(
        input_mp4=Path(args.input_mp4),
        out_audio_wav=Path(args.out_audio),
        out_ass=Path(args.out_ass),
        voice=normalize_dub_voice(args.voice),
        auto_dub=str(args.auto_dub).lower() not in ("0", "false", "no"),
        enable_sfx=str(args.sfx).lower() not in ("0", "false", "no"),
        enable_subtitles=str(args.subtitles).lower() not in ("0", "false", "no"),
        width=args.width,
        height=args.height,
        has_orig_audio=str(args.has_audio).lower() not in ("0", "false", "no"),
        start_sec=args.start_sec,
        duration_sec=args.duration_sec,
    )
    print(json.dumps(res, ensure_ascii=False))


if __name__ == "__main__":
    main()
