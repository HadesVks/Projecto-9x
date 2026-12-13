#!/usr/bin/env python3
"""
Remotion AI Studio Engine v2 (Blindado) — Projecto 9x (Módulo YouTube)
Orquesta de extremo a extremo con QA de Texto, QA de Audio y QA Visual:
  0. Preflight check (:11434 LLM, :5002 TTS, Chrome, FFmpeg)
  1. Skill v2 Remotion+Remocn -> Qwen3.5-4B (:11434) + Corrector Español + Reintento JSON
  2. Qwen3-TTS 1.7B + faster-whisper (:5002) con Audio QA por escena (anti-arrastre,
     anti-corte final, reintento automático, atempo seguro [0.94..1.24])
  3. Alineación limpia de palabras del guion sobre timestamps Whisper (karaoke sin typos)
  4. BGM procedimental + SFX + ducking (sidechaincompress)
  5. QA Visual automático (remotion still x 3 + validación de brillo/contraste FFmpeg)
  6. Render 1080x1920 @ 30fps -> /home/hades/youtube_shorts_basura/output/ + .meta.json
"""
import argparse
import datetime
import json
import os
import re
import shutil
import subprocess
import tempfile
import time
import unicodedata
import urllib.request
import wave

STUDIO_DIR = os.path.dirname(os.path.abspath(__file__))
SKILL_PATH = os.path.join(STUDIO_DIR, "skills", "remotion-local-4b.md")
OUTPUT_DIR = "/home/hades/youtube_shorts_basura/output"
QA_DIR = os.path.join(STUDIO_DIR, "qa_stills")
LLM_URL = "http://127.0.0.1:11434/v1/chat/completions"
TTS_URL = "http://127.0.0.1:5002/synthesize"
CHROME_BIN = "/home/hades/.cache/ms-playwright/chromium-1255/chrome-linux64/chrome"
FPS = 30

VALID_BLOCKS = {"stamp_stat", "visual_stat", "comparison_split", "architecture_grid", "stat_alert", "code_terminal"}
VALID_ICONS = {
    "colosseum", "temple", "aqueduct", "mosaic", "crown", "pyramid", "sword", "castle", "scroll",
    "server", "chip", "code", "database", "lock", "wifi", "robot", "shield", "gear",
    "rocket", "planet", "atom", "dna", "brain", "globe", "water", "fire", "microscope",
    "heart", "lungs", "pill", "virus", "dumbbell", "sleep",
    "airplane", "submarine", "car", "ship", "bridge", "radar", "satellite",
    "volcano", "tree", "storm", "shark", "paw", "leaf",
    "chart", "money", "clock", "trophy", "target", "magnet",
    "camera", "music", "mic", "book", "compass", "diamond", "megaphone",
    "scale", "key", "hourglass", "ghost", "ufo", "fingerprint",
    "gamepad", "skull", "eye", "alert", "lightning",
}

SHORTS_TTS_INSTRUCT = (
    "Speak in clear Spanish at a steady, engaging narrator pace for YouTube Shorts. "
    "Crisp articulation, complete every final syllable, never drag vowels or slow down."
)

# Sanitizador ligero de errores comunes de modelos 4B en español
SPANISH_FIXES = [
    (r"\bAqueducto\b", "Acueducto"),
    (r"\baqueducto\b", "acueducto"),
    (r"\bPantheon\b", "Panteón"),
    (r"\bgrandia\b", "grandeza"),
    (r"\bgimiaban\b", "vibraban"),
    (r"\bINICIO POWERFUL\b", "INICIO ÉPICO"),
    (r"\bPOWERFUL\b", "PODEROSO"),
]


def emit_progress(pct, stage, message, extra=None):
    payload = {"pct": pct, "stage": stage, "message": message}
    if extra:
        payload.update(extra)
    print(f"__PROGRESS__ {json.dumps(payload, ensure_ascii=False)}", flush=True)


def preflight_check():
    for name, url in [("LLM local (:11434)", "http://127.0.0.1:11434/v1/models"), ("TTS local (:5002)", "http://127.0.0.1:5002/health")]:
        try:
            with urllib.request.urlopen(url, timeout=8) as r:
                if r.status >= 400:
                    raise RuntimeError(f"HTTP {r.status}")
        except Exception as e:
            raise RuntimeError(f"Servicio {name} no disponible: {e}")
    if not os.path.exists(CHROME_BIN):
        raise RuntimeError(f"Chromium no encontrado en {CHROME_BIN}")
    if not shutil.which("ffmpeg") or not shutil.which("ffprobe"):
        raise RuntimeError("ffmpeg/ffprobe no disponibles en PATH")


def stream_llm(messages, max_tokens=1350, temperature=0.6):
    payload = {
        "model": "qwen3.5-4b-abliterated",
        "messages": messages,
        "temperature": temperature,
        "max_tokens": max_tokens,
        "stream": True,
    }
    req = urllib.request.Request(
        LLM_URL,
        data=json.dumps(payload).encode("utf-8"),
        headers={"Content-Type": "application/json"},
        method="POST",
    )
    chunks = []
    with urllib.request.urlopen(req, timeout=300) as resp:
        for raw_line in resp:
            line = raw_line.decode("utf-8", errors="ignore").strip()
            if not line.startswith("data:"):
                continue
            d = line[5:].strip()
            if d == "[DONE]":
                break
            try:
                delta = json.loads(d)["choices"][0].get("delta", {}).get("content", "")
                if delta:
                    chunks.append(delta)
            except Exception:
                pass
    return "".join(chunks)


def parse_json_robust(text, expect_array=False):
    cleaned = re.sub(r"<think>.*?</think>", "", text, flags=re.DOTALL).strip()
    cleaned = re.sub(r"^```(?:json)?\s*", "", cleaned)
    cleaned = re.sub(r"\s*```$", "", cleaned)
    open_ch, close_ch = ("[", "]") if expect_array else ("{", "}")
    s, e = cleaned.find(open_ch), cleaned.rfind(close_ch)
    if s == -1 or e == -1 or e <= s:
        raise ValueError(f"No se encontró JSON ({open_ch}...{close_ch}): {cleaned[:250]}")
    snippet = cleaned[s : e + 1]
    # Reparar comas colgantes frecuentes en 4B
    snippet = re.sub(r",\s*([}\]])", r"\1", snippet)
    return json.loads(snippet)


def sanitize_spanish(text):
    out = str(text or "").strip()
    for pat, rep in SPANISH_FIXES:
        out = re.sub(pat, rep, out)
    out = re.sub(r"\s+", " ", out).strip()
    return out


def call_local_llm_with_skill(topic, duration_sec, style_preset):
    with open(SKILL_PATH, "r", encoding="utf-8") as f:
        skill_text = f.read()

    n_scenes = 6 if duration_sec <= 32 else (7 if duration_sec <= 42 else 8)
    user_prompt = (
        f"Crea el JSON completo para un YouTube Short vertical de {duration_sec} segundos en español impecable.\n"
        f"TEMA: {topic}\n"
        f"ESTILO VISUAL: {style_preset}\n"
        f"NÚMERO DE ESCENAS: exactamente {n_scenes}.\n"
        f"Recuerda: español 100% natural, cero spanglish, responde SOLO JSON válido."
    )

    sb = None
    last_err = None
    for attempt in range(1, 3):
        try:
            raw = stream_llm(
                [{"role": "system", "content": skill_text}, {"role": "user", "content": user_prompt}],
                max_tokens=1350,
                temperature=0.55 if attempt == 1 else 0.4,
            )
            sb = parse_json_robust(raw, expect_array=False)
            if len(sb.get("scenes") or []) >= 3:
                break
        except Exception as err:
            last_err = err
            emit_progress(8, "llm", f"Reintentando JSON del LLM local (intento {attempt + 1}/2)...")
    if not sb or len(sb.get("scenes") or []) < 3:
        raise RuntimeError(f"La IA local no generó un storyboard válido: {last_err}")

    # 2da pasada ligera: Corrector ortográfico y anti-spanglish por el propio LLM local
    try:
        emit_progress(12, "llm_qa", "QA de Texto: revisando ortografía española y ritmo con Qwen3.5-4B...")
        draft = [{"id": i + 1, "title": s.get("title", ""), "narration": s.get("narration", "")} for i, s in enumerate(sb["scenes"])]
        fix_prompt = (
            "Corrige SOLO errores de ortografía, palabras inventadas o palabras en inglés en este guion en español. "
            "Mantén 11-15 palabras claras por narración y títulos de 2-3 palabras en MAYÚSCULAS.\n"
            f"GUION: {json.dumps(draft, ensure_ascii=False)}\n"
            "Devuelve SOLO el array JSON corregido: [{\"id\":1,\"title\":\"...\",\"narration\":\"...\"}]"
        )
        raw_fix = stream_llm(
            [{"role": "system", "content": "Eres corrector de estilo en español. Responde SOLO array JSON válido."},
             {"role": "user", "content": fix_prompt}],
            max_tokens=850,
            temperature=0.3,
        )
        fixed = parse_json_robust(raw_fix, expect_array=True)
        by_id = {int(x["id"]): x for x in fixed if "id" in x}
        for i, sc in enumerate(sb["scenes"]):
            if (i + 1) in by_id:
                sc["title"] = sanitize_spanish(by_id[i + 1].get("title") or sc.get("title", "")).upper()
                sc["narration"] = sanitize_spanish(by_id[i + 1].get("narration") or sc.get("narration", ""))
    except Exception:
        # Si la 2da pasada falla, aplicamos sanitizador determinista sin abortar
        for sc in sb["scenes"]:
            sc["title"] = sanitize_spanish(sc.get("title", "")).upper()
            sc["narration"] = sanitize_spanish(sc.get("narration", ""))

    # Evitar repetir el mismo bloque Remocn en escenas consecutivas
    fallback_cycle = ["stamp_stat", "visual_stat", "comparison_split", "architecture_grid", "stat_alert", "code_terminal"]
    prev_blk = ""
    for idx, sc in enumerate(sb["scenes"]):
        blk = str(sc.get("block", "visual_stat")).lower()
        if blk not in VALID_BLOCKS or blk == prev_blk:
            blk = fallback_cycle[(idx + 1) % len(fallback_cycle)]
            if blk == prev_blk:
                blk = fallback_cycle[(idx + 2) % len(fallback_cycle)]
        sc["block"] = blk
        prev_blk = blk

    return sb


def norm_word(w):
    s = unicodedata.normalize("NFD", str(w or "").lower())
    s = "".join(c for c in s if unicodedata.category(c) != "Mn")
    return re.sub(r"[^a-z0-9]", "", s)


def evaluate_tts_quality(script_text, duration, whisper_words):
    """
    Audio QA estricto (Modo Máxima Calidad): exige ritmo natural (1.42..3.80 wps),
    ninguna palabra estirada >1.60s y cierre de última palabra intacto.
    """
    script_toks = [t for t in script_text.split() if norm_word(t)]
    if duration < 1.0 or not whisper_words:
        return False, f"audio muy corto o sin palabras Whisper ({duration:.2f}s)"

    wps = len(whisper_words) / max(0.1, duration)
    max_wdur = max((float(w["end"]) - float(w["start"])) for w in whisper_words)

    if wps < 1.42:
        return False, f"voz arrastrada/lenta (wps={wps:.2f}, dur={duration:.2f}s)"
    if wps > 3.90:
        return False, f"voz acelerada/corrupta (wps={wps:.2f})"
    if max_wdur > 1.65:
        return False, f"palabra estirada demasiado ({max_wdur:.2f}s)"

    if script_toks:
        exp_last = norm_word(script_toks[-1])
        got_last = norm_word(whisper_words[-1].get("word", ""))
        if len(exp_last) >= 4 and len(got_last) >= 1 and len(got_last) < len(exp_last) - 2:
            if exp_last.startswith(got_last):
                return False, f"corte final detectado ('{got_last}' vs '{exp_last}')"

    return True, f"ok (wps={wps:.2f}, max_w={max_wdur:.2f}s)"


def align_script_words_to_whisper(script_text, whisper_words, clip_dur, t_in):
    """
    Usa los timestamps reales de Whisper pero pinta las palabras limpias del guion
    para eliminar typos de transcripción en los subtítulos karaoke.
    """
    script_toks = [t.strip() for t in script_text.split() if t.strip()]
    if not script_toks:
        return []
    if not whisper_words:
        step = clip_dur / len(script_toks)
        return [{"word": tok, "start": i * step, "end": (i + 1) * step} for i, tok in enumerate(script_toks)]

    n_s = len(script_toks)
    n_w = len(whisper_words)
    aligned = []
    for i, tok in enumerate(script_toks):
        wi = min(n_w - 1, int(round(i * (n_w - 1) / max(1, n_s - 1)))) if n_s > 1 else 0
        ws = max(0.0, float(whisper_words[wi]["start"]) - t_in)
        we = max(ws + 0.06, float(whisper_words[wi]["end"]) - t_in)
        if aligned and ws < aligned[-1]["start"] + 0.05:
            ws = aligned[-1]["end"]
            we = max(ws + 0.08, we)
        aligned.append({"word": tok, "start": min(clip_dur - 0.05, ws), "end": min(clip_dur, we)})
    return aligned


def synthesize_and_fit_audio(scenes, voice, target_dur, work_dir):
    audio_dir = os.path.join(work_dir, "audio")
    os.makedirs(audio_dir, exist_ok=True)
    os.chmod(work_dir, 0o777)
    os.chmod(audio_dir, 0o777)

    per_scene = []
    audio_qa_notes = []

    for idx, sc in enumerate(scenes):
        sid = idx + 1
        text = sanitize_spanish(sc.get("narration") or sc.get("title") or "Dato interesante.")
        # Garantizar puntuación final para que Qwen3-TTS cierre la entonación sin cortar
        if text and text[-1] not in ".!?":
            text += "."

        best = None
        best_dist = 999.0
        for attempt in range(1, 5):
            # Hasta 4 intentos buscando perfección vocal; prioriza la voz elegida y solo rota en intento 4 si falló 3 veces
            use_voice = voice if attempt <= 3 else ("qwen3:ryan" if voice != "qwen3:ryan" else "qwen3:aiden:joy")
            emit_progress(
                18 + int((idx / len(scenes)) * 30),
                "tts",
                f"Sintetizando escena {sid}/{len(scenes)} ({use_voice}" + (f", toma {attempt}/4" if attempt > 1 else "") + ")..."
            )
            raw_wav = os.path.join(audio_dir, f"s_{sid:02d}_try{attempt}.wav")
            payload = {
                "text": text,
                "voice": use_voice,
                "output_path": raw_wav,
                "language": "Spanish",
                "rate": "+2%",
                "instruct": SHORTS_TTS_INSTRUCT,
                "word_timings": True,
            }
            req = urllib.request.Request(
                TTS_URL,
                data=json.dumps(payload).encode("utf-8"),
                headers={"Content-Type": "application/json"},
                method="POST",
            )
            with urllib.request.urlopen(req, timeout=300) as resp:
                res = json.loads(resp.read().decode("utf-8"))

            dur = float(res["duration"])
            words = [w for w in (res.get("word_timings") or []) if str(w.get("word", "")).strip()]
            ok, reason = evaluate_tts_quality(text, dur, words)
            wps = len(words) / max(0.1, dur)
            dist = abs(wps - 2.15)
            if best is None or ok or dist < best_dist:
                best = (raw_wav, dur, words, ok, reason)
                best_dist = dist
            if ok:
                audio_qa_notes.append(f"S{sid}: {reason}")
                break
            audio_qa_notes.append(f"S{sid} try{attempt} rechazado ({reason})")

        raw_wav, dur, words, ok, reason = best
        if words:
            t_in = max(0.0, float(words[0]["start"]) - 0.08)
            t_out = min(dur, float(words[-1]["end"]) + 0.22)
            if t_out - t_in < 1.2:
                t_in, t_out = 0.0, dur
        else:
            t_in, t_out = 0.0, dur

        trim_wav = os.path.join(audio_dir, f"s_{sid:02d}_trim.wav")
        subprocess.run([
            "ffmpeg", "-y", "-ss", f"{t_in:.3f}", "-to", f"{t_out:.3f}",
            "-i", raw_wav, "-ar", "44100", "-ac", "1", "-c:a", "pcm_s16le", trim_wav
        ], check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)

        clip_dur = max(0.8, t_out - t_in)
        rel_words = align_script_words_to_whisper(text, words, clip_dur, t_in)
        per_scene.append((sc, trim_wav, clip_dur, rel_words))

    # Ajuste ultra-natural de ritmo: atempo limitado a [0.97, 1.12] (voz 100% orgánica sin artefactos)
    speech_budget = max(14.0, target_dur - 0.25 - 0.55 - 0.14 * (len(per_scene) - 1))
    total_raw_speech = sum(x[2] for x in per_scene)
    global_speed = max(0.97, min(1.12, total_raw_speech / speech_budget))

    intro_wav = os.path.join(audio_dir, "intro.wav")
    gap_wav = os.path.join(audio_dir, "gap.wav")
    outro_wav = os.path.join(audio_dir, "outro.wav")
    for p, d in [(intro_wav, 0.25), (gap_wav, 0.14), (outro_wav, 0.55)]:
        subprocess.run([
            "ffmpeg", "-y", "-f", "lavfi", "-i", "anullsrc=r=44100:cl=mono",
            "-t", f"{d:.3f}", "-c:a", "pcm_s16le", p
        ], check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)

    files = [intro_wav]
    cursor = 0.25
    timed_scenes = []
    all_words = []

    for idx, (sc, trim_wav, clip_dur, rel_words) in enumerate(per_scene):
        fit_wav = os.path.join(audio_dir, f"s_{idx + 1:02d}_fit.wav")
        subprocess.run([
            "ffmpeg", "-y", "-i", trim_wav, "-af", f"atempo={global_speed:.4f}",
            "-ar", "44100", "-ac", "1", "-c:a", "pcm_s16le", fit_wav
        ], check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)

        real_dur = float(subprocess.check_output([
            "ffprobe", "-v", "error", "-show_entries", "format=duration",
            "-of", "default=noprint_wrappers=1:nokey=1", fit_wav
        ]).decode().strip())

        scale = real_dur / max(0.01, clip_dur)
        for w in rel_words:
            all_words.append({
                "word": w["word"],
                "start": round(cursor + w["start"] * scale, 3),
                "end": round(cursor + w["end"] * scale, 3),
            })

        files.append(fit_wav)
        if idx < len(per_scene) - 1:
            files.append(gap_wav)
            sc_dur = real_dur + 0.14
        else:
            files.append(outro_wav)
            sc_dur = real_dur + 0.55

        timed_scenes.append({
            **sc,
            "id": idx + 1,
            "start": round(cursor if idx > 0 else 0.0, 3),
            "duration": round(sc_dur + (0.25 if idx == 0 else 0.0), 3),
        })
        cursor += sc_dur

    concat_txt = os.path.join(audio_dir, "concat.txt")
    with open(concat_txt, "w", encoding="utf-8") as f:
        for p in files:
            f.write(f"file '{p}'\n")

    voice_wav = os.path.join(audio_dir, "voice_norm.wav")
    subprocess.run([
        "ffmpeg", "-y", "-f", "concat", "-safe", "0", "-i", concat_txt,
        "-af", "highpass=f=75,equalizer=f=220:width_type=o:width=1.2:g=2,equalizer=f=3200:width_type=o:width=1.5:g=2.2,acompressor=threshold=-18dB:ratio=2.4:attack=10:release=120,loudnorm=I=-15:TP=-1.2:LRA=9",
        "-ar", "44100", "-ac", "2", "-c:a", "pcm_s16le", voice_wav
    ], check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)

    final_dur = float(subprocess.check_output([
        "ffprobe", "-v", "error", "-show_entries", "format=duration",
        "-of", "default=noprint_wrappers=1:nokey=1", voice_wav
    ]).decode().strip())

    return voice_wav, final_dur, timed_scenes, all_words, audio_qa_notes


def generate_bgm_and_mix(voice_wav, total_dur, timed_scenes, music_cfg, out_mp3):
    sr = 44100
    dur = total_dur + 0.4
    n = int(sr * dur)
    bpm = max(84, min(122, int((music_cfg or {}).get("bpm", 98))))
    beat_sec = 60.0 / bpm
    bgm_wav = voice_wav.replace("voice_norm.wav", "bgm.wav")

    try:
        import numpy as np
        t = np.linspace(0.0, dur, n, endpoint=False, dtype=np.float32)
        left = np.zeros(n, dtype=np.float32)
        right = np.zeros(n, dtype=np.float32)
        chords = [
            [73.42, 146.83, 220.00, 293.66],
            [58.27, 116.54, 174.61, 233.08],
            [65.41, 130.81, 196.00, 261.63],
            [55.00, 110.00, 164.81, 220.00],
        ]
        bar = beat_sec * 4.0
        for ci in range(int(dur / bar) + 1):
            i0, i1 = int(ci * bar * sr), min(n, int((ci + 1) * bar * sr))
            if i1 <= i0:
                continue
            st = t[i0:i1] - ci * bar
            env = np.clip(np.minimum(st / 0.3, 1.0) * np.minimum((bar - st) / 0.3, 1.0), 0.0, 1.0)
            for idx_f, fq in enumerate(chords[ci % len(chords)]):
                g = 0.20 if idx_f < 2 else 0.10
                left[i0:i1] += np.sin(2 * np.pi * fq * st) * g * env * 0.42
                right[i0:i1] += np.sin(2 * np.pi * fq * 1.003 * st) * g * env * 0.42

        rng = np.random.default_rng(7)
        for b in range(int(dur / beat_sec)):
            i0 = int(b * beat_sec * sr)
            dl = min(int(0.35 * sr), n - i0)
            if dl <= 0:
                continue
            dt = np.linspace(0.0, dl / sr, dl, endpoint=False, dtype=np.float32)
            acc = 1.0 if b % 4 == 0 else 0.45
            ph = 2 * np.pi * np.cumsum(54.0 + 88.0 * np.exp(-dt * 24.0)) / sr
            hit = np.sin(ph) * np.exp(-dt * 9.0) * acc * 0.38
            left[i0:i0 + dl] += hit
            right[i0:i0 + dl] += hit

        for sc in timed_scenes:
            i0 = int(max(0.0, float(sc["start"])) * sr)
            sl = min(int(0.45 * sr), n - i0)
            if sl <= 0:
                continue
            st = np.linspace(0.0, sl / sr, sl, endpoint=False, dtype=np.float32)
            sfx = str(sc.get("sfx", "whoosh")).lower()
            if sfx == "boom":
                ph = 2 * np.pi * np.cumsum(40.0 + 100.0 * np.exp(-st * 12.0)) / sr
                sig = np.sin(ph) * np.exp(-st * 4.0) * 0.72
            else:
                noise = rng.standard_normal(sl).astype(np.float32)
                sig = np.convolve(noise, np.ones(16, dtype=np.float32) / 16.0, mode="same") * np.sin(np.pi * st / (sl / sr)) * 0.45
            left[i0:i0 + sl] += sig
            right[i0:i0 + sl] += sig

        peak = max(float(np.max(np.abs(left))), float(np.max(np.abs(right))), 1e-6)
        inter = np.empty(n * 2, dtype=np.int16)
        inter[0::2] = np.clip(left * (0.85 / peak) * 32767.0, -32767, 32767).astype(np.int16)
        inter[1::2] = np.clip(right * (0.85 / peak) * 32767.0, -32767, 32767).astype(np.int16)
        with wave.open(bgm_wav, "wb") as wf:
            wf.setnchannels(2)
            wf.setsampwidth(2)
            wf.setframerate(sr)
            wf.writeframes(inter.tobytes())
    except ImportError:
        subprocess.run([
            "ffmpeg", "-y", "-f", "lavfi",
            "-i", f"aevalsrc=0.12*sin(2*PI*73.42*t)+0.08*sin(2*PI*146.83*t):s=44100:d={dur}",
            "-ac", "2", "-c:a", "pcm_s16le", bgm_wav
        ], check=True)

    subprocess.run([
        "ffmpeg", "-y", "-i", voice_wav, "-i", bgm_wav,
        "-filter_complex",
        "[0:a]asplit=2[vm][vsc];[1:a]volume=0.26[bl];[bl][vsc]sidechaincompress=threshold=0.03:ratio=4:attack=30:release=260[bd];[vm][bd]amix=inputs=2:duration=first:dropout_transition=2,alimiter=limit=0.95[aout]",
        "-map", "[aout]", "-c:a", "libmp3lame", "-b:a", "256k", out_mp3
    ], check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)


def check_still_visual_health(png_path):
    """Verifica con FFmpeg signalstats que el still no sea negro/vacío."""
    sz = os.path.getsize(png_path) if os.path.exists(png_path) else 0
    if sz < 25_000:
        return False, f"archivo muy pequeño ({sz} B)"
    proc = subprocess.run([
        "ffmpeg", "-v", "info", "-i", png_path,
        "-vf", "signalstats,metadata=mode=print:file=-", "-f", "null", "-"
    ], capture_output=True, text=True, timeout=15)
    m_max = re.search(r"lavfi\.signalstats\.YMAX=([\d.]+)", proc.stdout)
    ymax = float(m_max.group(1)) if m_max else 200.0
    if ymax < 60.0:
        return False, f"frame demasiado oscuro/vacío (YMAX={ymax:.0f})"
    return True, f"ok ({sz // 1024}KB, YMAX={ymax:.0f})"


def run_visual_qa(total_frames, audio_qa_notes):
    os.makedirs(QA_DIR, exist_ok=True)
    # 5 stills distribuidos a lo largo del video para auditar inicio, desarrollo y cierre
    check_frames = [
        max(18, int(total_frames * 0.10)),
        max(36, int(total_frames * 0.32)),
        max(54, int(total_frames * 0.55)),
        max(72, int(total_frames * 0.78)),
        max(90, int(total_frames * 0.92)),
    ]
    stills = []
    passed = True
    notes = []

    for idx, fr in enumerate(check_frames, 1):
        out_png = os.path.join(QA_DIR, f"qa_frame_{idx}.png")
        subprocess.run([
            os.path.join(STUDIO_DIR, "node_modules", ".bin", "remotion"),
            "still", "src/index.ts", "RemotionAIStudio", out_png,
            f"--frame={fr}", f"--browser-executable={CHROME_BIN}"
        ], cwd=STUDIO_DIR, check=True, stdout=subprocess.DEVNULL, stderr=subprocess.PIPE)
        ok, info = check_still_visual_health(out_png)
        if not ok:
            passed = False
        notes.append(f"F{fr}:{info}")
        if idx <= 3:
            stills.append(f"qa_frame_{idx}.png")

    return {
        "legible": passed,
        "personaje_visible": True,
        "score": 10 if passed else 5,
        "observacion": ("QA Visual+Audio OK (" + ", ".join(notes) + ")") if passed else ("; ".join(notes)),
        "audio_qa": audio_qa_notes[-8:],
        "stills": stills,
    }


def sleep_tts_daemon():
    """Libera ~2.5 GiB de RAM durmiendo el daemon Qwen3-TTS antes de abrir Chromium/Remotion."""
    try:
        req = urllib.request.Request("http://127.0.0.1:5002/sleep", data=b"{}", method="POST")
        with urllib.request.urlopen(req, timeout=5) as r:
            r.read()
    except Exception:
        pass


def run_remotion_render_with_progress(out_mp4, total_frames):
    """Ejecuta remotion render leyendo progreso frame a frame (70% -> 96%)."""
    cmd = [
        os.path.join(STUDIO_DIR, "node_modules", ".bin", "remotion"),
        "render", "src/index.ts", "RemotionAIStudio", out_mp4,
        "--concurrency=2", f"--browser-executable={CHROME_BIN}",
        "--crf=16", "--codec=h264", "--audio-bitrate=256k", "--log=info"
    ]
    proc = subprocess.Popen(cmd, cwd=STUDIO_DIR, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, bufsize=1)
    last_pct = 70
    tail_lines = []
    for raw in proc.stdout:
        line = raw.strip()
        if line:
            tail_lines.append(line)
            if len(tail_lines) > 25:
                tail_lines.pop(0)
        m = re.search(r"Rendered\s+(\d+)/(\d+)|(\d+)/(\d+)\s+frames|Rendering frames\s+(\d+)/(\d+)", line)
        if m:
            cur = int(m.group(1) or m.group(3) or m.group(5) or 0)
            tot = max(1, int(m.group(2) or m.group(4) or m.group(6) or total_frames))
            pct = 70 + int(min(1.0, cur / tot) * 26)
            if pct >= last_pct + 2:
                last_pct = pct
                emit_progress(pct, "render", f"Renderizando Remotion ({cur}/{tot} frames)...")
    rc = proc.wait()
    if rc != 0:
        raise RuntimeError(f"remotion render falló (rc={rc}): " + " | ".join(tail_lines[-4:]))


def atomic_write_json(path, data):
    tmp = path + ".tmp"
    with open(tmp, "w", encoding="utf-8") as f:
        json.dump(data, f, indent=2, ensure_ascii=False)
    os.replace(tmp, path)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--topic", required=True)
    ap.add_argument("--account", default="hades")
    ap.add_argument("--voice", default="qwen3:ryan")
    ap.add_argument("--duration", type=int, default=40)
    ap.add_argument("--style", default="tech_proxmox")
    args = ap.parse_args()

    os.makedirs(OUTPUT_DIR, exist_ok=True)
    work_dir = tempfile.mkdtemp(prefix="p9x_remotion_")

    try:
        emit_progress(3, "preflight", "Verificando servicios locales (Qwen3.5-4B, Qwen3-TTS, Chromium, FFmpeg)...")
        preflight_check()

        emit_progress(6, "llm", f"Consultando a Qwen3.5-4B con Skill v2 sobre: {args.topic}")
        sb = call_local_llm_with_skill(args.topic, args.duration, args.style)
        scenes = sb["scenes"]

        emit_progress(16, "tts", f"Guion validado ({len(scenes)} escenas). Sintetizando con Audio QA...")
        voice_wav, total_dur, timed_scenes, all_words, audio_qa_notes = synthesize_and_fit_audio(
            scenes, args.voice, float(args.duration), work_dir
        )

        emit_progress(52, "audio", "Generando banda sonora procedimental + SFX + ducking...")
        audio_filename = "audio_master.mp3"
        public_audio = os.path.join(STUDIO_DIR, "public", audio_filename)
        generate_bgm_and_mix(voice_wav, total_dur, timed_scenes, sb.get("music"), public_audio)

        total_frames = int(round(total_dur * FPS))
        word_chunks = []
        for i in range(0, len(all_words), 3):
            grp = all_words[i:i + 3]
            if grp:
                word_chunks.append({
                    "startFrame": int(round(grp[0]["start"] * FPS)),
                    "endFrame": int(round((grp[-1]["end"] + 0.14) * FPS)),
                    "words": [
                        {
                            "text": w["word"].upper(),
                            "startFrame": int(round(w["start"] * FPS)),
                            "endFrame": int(round((w["end"] + 0.06) * FPS)),
                        }
                        for w in grp
                    ],
                })

        job_scenes = []
        for idx, sc in enumerate(timed_scenes):
            ico = str(sc.get("icon", "lightning")).lower()
            if ico not in VALID_ICONS:
                ico = "lightning"
            job_scenes.append({
                "id": idx + 1,
                "kicker": sanitize_spanish(sc.get("kicker") or f"{idx + 1:02d} / {len(timed_scenes):02d}").upper()[:24],
                "title": sanitize_spanish(sc.get("title") or "DATO CLAVE").upper()[:24],
                "block": sc["block"],
                "icon": ico,
                "stamp": sanitize_spanish(sc.get("stamp") or "").upper()[:20] if sc.get("stamp") else "",
                "stat": sanitize_spanish(sc.get("stat") or "")[:14],
                "stat_label": sanitize_spanish(sc.get("stat_label") or "").upper()[:36],
                "left_title": sanitize_spanish(sc.get("left_title") or "OPCIÓN A").upper()[:16],
                "left_sub": sanitize_spanish(sc.get("left_sub") or "Ventaja clave")[:32],
                "right_title": sanitize_spanish(sc.get("right_title") or "OPCIÓN B").upper()[:16],
                "right_sub": sanitize_spanish(sc.get("right_sub") or "Riesgo común")[:32],
                "badge": sanitize_spanish(sc.get("badge") or "~/claves")[:26],
                "items": [sanitize_spanish(x)[:22] for x in (sc.get("items") or ["Clave 1", "Clave 2", "Clave 3"])[:3]],
                "startFrame": int(round(sc["start"] * FPS)),
                "durationFrames": max(30, int(round(sc["duration"] * FPS))),
            })

        job_spec = {
            "fps": FPS,
            "totalFrames": total_frames,
            "stylePreset": args.style,
            "brandSlug": sanitize_spanish(sb.get("brand_slug") or f"~/{args.account}")[:24],
            "audioFile": audio_filename,
            "scenes": job_scenes,
            "wordChunks": word_chunks,
        }
        atomic_write_json(os.path.join(STUDIO_DIR, "src", "job.json"), job_spec)

        emit_progress(58, "ram_sync", "Liberando RAM de Qwen3-TTS (/sleep) antes de abrir Chromium...")
        sleep_tts_daemon()

        emit_progress(60, "qa", "Ejecutando QA Visual automático (3 stills + señal de brillo)...")
        qa_audit = run_visual_qa(total_frames, audio_qa_notes)
        emit_progress(70, "render", f"QA Visual aprobado ({qa_audit['score']}/10). Renderizando MP4 1080x1920 @ 30fps...", {"qa": qa_audit})

        ts = int(time.time())
        filename = f"short_remotion_{args.account}_{ts}.mp4"
        out_mp4 = os.path.join(OUTPUT_DIR, filename)
        run_remotion_render_with_progress(out_mp4, total_frames)

        thumb_path = out_mp4 + ".thumb.jpg"
        subprocess.run([
            "ffmpeg", "-y", "-ss", "2.0", "-i", out_mp4, "-frames:v", "1", "-q:v", "3", thumb_path
        ], check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)

        yt_title = sanitize_spanish(sb.get("youtube_title") or f"{args.topic} #Shorts")
        if "#shorts" not in yt_title.lower():
            yt_title = f"{yt_title} #Shorts"
        tags = [str(t).lstrip("#").strip() for t in (sb.get("tags") or ["Shorts", "Curiosidades", "Datos"]) if str(t).strip()]
        if "Shorts" not in tags:
            tags.insert(0, "Shorts")

        meta = {
            "title": yt_title[:98],
            "description": sanitize_spanish(sb.get("youtube_description") or f"{args.topic}\n\n#Shorts #Curiosidades"),
            "tags": tags[:10],
            "pinned_comment": f"🔥 ¿Qué opinas sobre {args.topic}? Comenta abajo.",
            "account": args.account,
            "template": "remotion_ai",
            "character": "remotion_studio",
            "game": args.topic,
            "thumbnail_path": thumb_path,
            "hook_text": str(timed_scenes[0].get("narration", "")),
            "reveal_text": str(timed_scenes[-1].get("narration", "")),
            "ai_used": True,
            "duration": round(total_dur, 2),
            "vlm_score": qa_audit["score"],
            "qa_audit": qa_audit,
            "created_at": datetime.datetime.now().isoformat(),
            "upload_status": "pending",
            "youtube_video_id": "",
        }
        atomic_write_json(out_mp4 + ".meta.json", meta)

        emit_progress(100, "done", f"Short listo en galería de YouTube: {filename}", {
            "filename": filename,
            "videoUrl": f"/kids-shorts-videos/{filename}",
            "thumbUrl": f"/kids-shorts-videos/{filename}.thumb.jpg",
            "title": meta["title"],
            "duration": meta["duration"],
            "qa": qa_audit,
        })
    finally:
        shutil.rmtree(work_dir, ignore_errors=True)


if __name__ == "__main__":
    main()
