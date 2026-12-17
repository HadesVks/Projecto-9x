#!/usr/bin/env python3
"""
cdrama_asr_worker.py — Frontera ASR acotada para Projecto-9x (Fase 4).

Extrae un tramo de audio con FFmpeg y transcribe con faster-whisper (int8 CPU),
emitiendo un contrato JSON determinista en stdout:
  {"ok": true, "segments": [{"start": 1.25, "end": 3.40, "text": "..."}]}
"""

import argparse
import json
import os
import subprocess
import sys
import tempfile
import wave
from pathlib import Path


def transcribe_segment(
    video_path: Path,
    start_sec: float,
    end_sec: float,
    language: str,
    model_size: str,
    ffmpeg_bin: str,
) -> list[dict]:
    dur = max(1.0, end_sec - start_sec)
    import numpy as np
    from faster_whisper import WhisperModel

    cpu_threads = int(os.environ.get("OMP_NUM_THREADS") or os.environ.get("OPENBLAS_NUM_THREADS") or "2")
    cpu_threads = max(1, min(6, cpu_threads))

    with tempfile.TemporaryDirectory(prefix="p9x_asr_") as tmpd:
        wav_path = Path(tmpd) / "segment.wav"
        subprocess.run(
            [
                ffmpeg_bin,
                "-y",
                "-v",
                "error",
                "-ss",
                f"{start_sec:.3f}",
                "-t",
                f"{dur:.3f}",
                "-i",
                str(video_path),
                "-vn",
                "-ac",
                "1",
                "-ar",
                "16000",
                "-c:a",
                "pcm_s16le",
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

        model = WhisperModel(model_size, device="cpu", compute_type="int8", cpu_threads=cpu_threads)
        segments, _ = model.transcribe(
            audio_np,
            language=language,
            beam_size=2,
            vad_filter=True,
            word_timestamps=False,
        )

        out = []
        for seg in segments:
            text = str(seg.text or "").strip()
            if not text:
                continue
            seg_start = round(start_sec + float(seg.start), 3)
            seg_end = round(start_sec + max(float(seg.start) + 0.15, float(seg.end)), 3)
            out.append({"start": seg_start, "end": seg_end, "text": text})
        return out


def main() -> int:
    parser = argparse.ArgumentParser(description="Bounded faster-whisper ASR worker for C-Drama")
    parser.add_argument("--video", required=True)
    parser.add_argument("--start", type=float, required=True)
    parser.add_argument("--end", type=float, required=True)
    parser.add_argument("--language", default="es")
    parser.add_argument("--model", default="base")
    parser.add_argument("--ffmpeg", default=os.environ.get("P9X_FFMPEG_BIN", "/usr/bin/ffmpeg"))
    args = parser.parse_args()

    video_path = Path(args.video)
    if not video_path.is_file():
        print(json.dumps({"ok": False, "error": f"Video no encontrado: {video_path}"}, ensure_ascii=False))
        return 1

    try:
        segments = transcribe_segment(
            video_path=video_path,
            start_sec=max(0.0, args.start),
            end_sec=max(args.start + 1.0, args.end),
            language=args.language,
            model_size=args.model,
            ffmpeg_bin=args.ffmpeg,
        )
        print(json.dumps({"ok": True, "segments": segments}, ensure_ascii=False))
        return 0
    except Exception as exc:
        print(json.dumps({"ok": False, "error": str(exc)[:300]}, ensure_ascii=False))
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
