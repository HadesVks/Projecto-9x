import json
import re
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

PROJECT_ROOT = Path(__file__).resolve().parent.parent
if str(PROJECT_ROOT) not in sys.path:
    sys.path.insert(0, str(PROJECT_ROOT))

import suspense_analyzer as sa
import tiktok_cdrama_engine as engine


def _make_synthetic_video(out_path: Path, dur_sec: float = 22.0, width: int = 720, height: int = 1280):
    """Genera un MP4 sintético con silencio dramático + pico de audio alto en la mitad para pruebas reales."""
    # Audio: quiet (0-7s), dramatic silence (7-9s), loud climax tone (9-14s), medium tail (14-end)
    audio_expr = (
        f"aevalsrc="
        f"if(lt(t\\,7)\\,0.08*sin(2*PI*330*t)\\,"
        f"if(lt(t\\,9)\\,0.001*sin(2*PI*220*t)\\,"
        f"if(lt(t\\,14)\\,0.65*sin(2*PI*440*t)+0.25*sin(2*PI*880*t)\\,"
        f"0.12*sin(2*PI*350*t)))):s=44100:d={dur_sec:.1f}"
    )
    cmd = [
        "ffmpeg", "-y", "-v", "error",
        "-f", "lavfi", "-i", f"testsrc2=size={width}x{height}:rate=30:duration={dur_sec:.1f}",
        "-f", "lavfi", "-i", audio_expr,
        "-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p",
        "-c:a", "aac", "-b:a", "128k", "-ac", "2",
        str(out_path),
    ]
    subprocess.run(cmd, check=True, timeout=45)


def _sample_drama_subs(total_dur: float = 260.0) -> list[dict]:
    """Construye subtítulos realistas de novela con picos dramáticos y cliffhangers claros."""
    templates = [
        ("Buenos días, ¿ya llegó el director a la oficina?", 3.2),
        ("Todavía no, pero están preparando la reunión anual.", 3.4),
        ("¡Cállate! ¿Quién te crees para hablarle así al presidente?", 3.1),
        ("Guardias, sáquenlo de aquí ahora mismo o llamo a la policía.", 3.3),
        ("Se burlaron frente a todos sin saber el secreto de su identidad...", 3.6),
        ("¿De verdad crees que puedes despedir al verdadero dueño?", 3.0),
        ("Mira el contrato: él acaba de comprar toda la empresa por millones.", 3.5),
        ("¡Imposible! ¡Eso tiene que ser una mentira o una trampa!", 3.2),
        ("Te juré que algún día te arrodillarías a pedir perdón...", 3.4),
        ("La verdad acaba de salir a la luz frente a toda la familia.", 3.3),
        ("Espera... ¿qué hiciste con la prueba de ADN de mi hijo?", 3.2),
        ("Esto fue una traición planeada desde el primer día.", 3.1),
    ]
    subs = []
    t = 2.0
    i = 0
    while t < total_dur - 4.0:
        txt, dur = templates[i % len(templates)]
        # Add natural dramatic pauses after questions/exclamations
        gap = 0.85 if (txt.endswith("?") or txt.endswith("!")) else 0.25
        en = min(total_dur - 0.5, t + dur)
        subs.append({"start": round(t, 2), "end": round(en, 2), "text": txt})
        t = en + gap
        i += 1
    return subs


class SuspenseAnalyzerTests(unittest.TestCase):
    def test_audio_drama_curve_detects_silence_and_climax_peak(self):
        with tempfile.TemporaryDirectory(prefix="p9x_test_aud_") as tmpdir:
            vid = Path(tmpdir) / "synth.mp4"
            _make_synthetic_video(vid, dur_sec=18.0, width=360, height=640)
            curve = sa.analyze_audio_drama_curve(vid, total_dur=18.0, bucket_sec=1.0)
            self.assertGreaterEqual(len(curve), 16)
            # Silence window around 7-8s should have much lower RMS than climax window 9-13s
            sil_pts = [p for p in curve if 7.0 <= p["t"] <= 8.5]
            climax_pts = [p for p in curve if 9.0 <= p["t"] <= 13.0]
            self.assertTrue(sil_pts and climax_pts)
            self.assertTrue(any(p["is_silence"] for p in sil_pts))
            avg_sil_score = sum(p["audio_score"] for p in sil_pts) / len(sil_pts)
            avg_climax_score = sum(p["audio_score"] for p in climax_pts) / len(climax_pts)
            self.assertGreater(avg_climax_score, avg_sil_score + 25.0)

    def test_narrative_and_multisignal_scoring_and_anti_bait(self):
        calm = sa.score_narrative_text("Hoy el clima está tranquilo y caminamos por el parque.")
        drama = sa.score_narrative_text(
            "¡Imposible! Descubrí tu traición y el secreto del presidente. ¿Cómo pudiste mentir?",
            gap_after=1.1,
        )
        self.assertGreater(drama["narrative_score"], calm["narrative_score"] + 35.0)
        self.assertIn(drama["moment_type"], sa.VALID_MOMENT_TYPES)
        self.assertGreaterEqual(len(drama["power_words"]), 2)

        subs = _sample_drama_subs(120.0)
        pacing = sa.analyze_speech_pacing(subs, 120.0)
        audio_curve = [
            {"t": float(t), "rms_db": -12.0 if 40 <= t <= 55 else -26.0, "peak_db": -4.0, "is_silence": False,
             "energy_norm": 0.95 if 40 <= t <= 55 else 0.3, "drama_delta": 0.8 if t == 40 else 0.1,
             "audio_score": 90.0 if 40 <= t <= 55 else 30.0}
            for t in range(120)
        ]
        win = sa.score_window(10.0, 75.0, subs, audio_curve=audio_curve, pacing_curve=pacing, suspense_level="high")
        self.assertGreaterEqual(win["suspense_score"], 55)
        self.assertLessEqual(win["suspense_score"], 100)
        self.assertGreaterEqual(win["climax_sec"], 10.0)
        self.assertLessEqual(win["climax_sec"], 75.0)
        self.assertTrue(win["story_beat"])
        self.assertTrue(win["hook_question"].endswith("?"))
        self.assertNotRegex(win["hook_question"].lower(), r"sígueme|dale like|1k|subscribe|follow")

    def test_story_arc_is_chronological_with_continuity_recaps(self):
        subs = _sample_drama_subs(320.0)
        parts = sa.segment_story_arc(
            total_dur=320.0,
            subs=subs,
            audio_curve=[],
            clip_sec=60,
            speed=1.25,
            suspense_level="high",
            use_llm=False,
        )
        self.assertGreaterEqual(len(parts), 3)
        prev_end = 0.0
        for idx, p in enumerate(parts):
            self.assertEqual(p["part"], idx + 1)
            self.assertGreaterEqual(p["start_sec"], prev_end - 0.05)
            self.assertGreater(p["end_sec"], p["start_sec"])
            self.assertIn(p["moment_type"], sa.VALID_MOMENT_TYPES)
            self.assertGreaterEqual(p["suspense_score"], 0)
            self.assertLessEqual(p["suspense_score"], 100)
            self.assertTrue(p["story_beat"])
            self.assertTrue(p["hook_question"])
            if idx == 0:
                self.assertEqual(p["prev_recap"], "")
            else:
                self.assertTrue(len(p["prev_recap"]) > 0)
            prev_end = p["end_sec"]
        # Reaches the end of the story
        self.assertGreaterEqual(parts[-1]["end_sec"], 315.0)

    def test_epic_moments_non_overlapping_ranked_with_and_without_subs(self):
        subs = _sample_drama_subs(480.0)
        # Mode B with subtitles
        moments = sa.extract_epic_moments(
            total_dur=480.0,
            subs=subs,
            audio_curve=[],
            clip_sec=50,
            max_moments=5,
            suspense_level="extreme",
            use_llm=False,
        )
        self.assertGreaterEqual(len(moments), 2)
        self.assertLessEqual(len(moments), 5)
        scores = [m["suspense_score"] for m in moments]
        self.assertEqual(scores, sorted(scores, reverse=True))
        # Strictly non-overlapping
        for i in range(len(moments)):
            for j in range(i + 1, len(moments)):
                a, b = moments[i], moments[j]
                self.assertTrue(a["end_sec"] <= b["start_sec"] or b["end_sec"] <= a["start_sec"])

        # Mode B on pure audio (NO subtitles — e.g., gameplay / action movie / stream)
        audio_curve = []
        for t in range(360):
            is_peak = (60 <= t <= 72) or (180 <= t <= 195) or (290 <= t <= 305)
            audio_curve.append({
                "t": float(t),
                "rms_db": -10.0 if is_peak else -28.0,
                "peak_db": -3.0 if is_peak else -18.0,
                "is_silence": False,
                "energy_norm": 0.95 if is_peak else 0.2,
                "drama_delta": 0.9 if t in (60, 180, 290) else 0.05,
                "audio_score": 94.0 if is_peak else 22.0,
            })
        audio_moments = sa.extract_epic_moments(
            total_dur=360.0,
            subs=[],
            audio_curve=audio_curve,
            clip_sec=45,
            max_moments=3,
            suspense_level="high",
            use_llm=False,
        )
        self.assertEqual(len(audio_moments), 3)
        self.assertGreaterEqual(audio_moments[0]["suspense_score"], 70)

    def test_llm_enrichment_and_fallback(self):
        subs = _sample_drama_subs(120.0)
        moments = [{"part": 1, "start_sec": 2.0, "end_sec": 60.0, "suspense_score": 70, "moment_type": "climax", "story_beat": "Base", "hook_question": "¿Qué?"}]

        class _FakeResp:
            def __enter__(self):
                return self
            def __exit__(self, *a):
                return False
            def read(self):
                return json.dumps({
                    "choices": [{
                        "message": {
                            "content": json.dumps({
                                "items": [{
                                    "part": 1,
                                    "suspense_score": 95,
                                    "moment_type": "revelation",
                                    "story_beat": "El protagonista revela que compró toda la empresa.",
                                    "hook_question": "¿CÓMO REACCIONARÁ EL JEFE AL ENTERARSE?",
                                }]
                            })
                        }
                    }]
                }).encode("utf-8")

        with patch("urllib.request.urlopen", return_value=_FakeResp()):
            enriched = sa.enrich_moments_with_llm(moments, subs, series_title="Test", mode="story_arc")
        self.assertEqual(enriched[0]["moment_type"], "revelation")
        self.assertEqual(enriched[0]["suspense_score"], 80)  # 70*0.6 + 95*0.4 = 80
        self.assertIn("compró toda la empresa", enriched[0]["story_beat"])

        # Resilient fallback on network error
        with patch("urllib.request.urlopen", side_effect=OSError("connection refused")):
            fallback = sa.enrich_moments_with_llm(moments, subs, series_title="Test", mode="story_arc")
        self.assertEqual(fallback[0]["suspense_score"], 80)


class SuspenseEngineQueueAndRenderTests(unittest.TestCase):
    def _build_legacy_queue(self, tmpdir: Path, video_name: str = "series_legacy1.mp4", sub_name: str = "series_legacy1.segments.json") -> dict:
        return {
            "series": [
                {
                    "id": "legacy1",
                    "title": "Novela Legacy Test",
                    "url": "https://www.youtube.com/watch?v=legacy1",
                    "video_file": video_name,
                    "sub_file": sub_name,
                    "burn_subs": True,
                    "width": 720,
                    "height": 1280,
                    "total_duration_sec": 260.0,
                    "clip_sec": 60,
                    "total_parts": 3,
                    "uploaded_parts": 1,
                    "next_part": 2,
                    "has_subs": True,
                    "status": "active",
                    "created_at": "2026-11-27T18:59:00Z",
                    "parts": [
                        {"part": 1, "start_sec": 2.0, "end_sec": 70.0, "duration_sec": 55.0, "uploaded": True, "uploaded_at": "2026-11-27T19:00:00Z"},
                        {"part": 2, "start_sec": 70.0, "end_sec": 160.0, "duration_sec": 60.0, "uploaded": False, "uploaded_at": ""},
                        {"part": 3, "start_sec": 160.0, "end_sec": 260.0, "duration_sec": 62.0, "uploaded": False, "uploaded_at": ""},
                    ],
                }
            ],
            "updated_at": "2026-11-27T19:00:00Z",
        }

    def test_legacy_queue_backwards_compat_list_settings_and_reanalyze(self):
        with tempfile.TemporaryDirectory(prefix="p9x_test_q_") as tmpdir:
            tmp = Path(tmpdir)
            q_file = tmp / "queue.json"
            inbox = tmp / "inbox"
            inbox.mkdir()
            subs = _sample_drama_subs(260.0)
            (inbox / "series_legacy1.segments.json").write_text(json.dumps(subs), encoding="utf-8")
            q_file.write_text(json.dumps(self._build_legacy_queue(tmp)), encoding="utf-8")

            with patch.object(engine, "QUEUE_FILE", q_file), patch.object(engine, "INBOX_DIR", inbox), patch.object(engine, "DATA_DIR", tmp):
                # 1. list_series fills safe defaults on legacy records
                ls = engine.list_series()
                self.assertTrue(ls["ok"])
                s0 = ls["series"][0]
                self.assertEqual(s0["mode"], "story_arc")
                self.assertEqual(s0["suspense_level"], "high")
                self.assertEqual(s0["render_engine"], "hybrid_remotion")

                # 2. list_parts returns normalized contract
                lp = engine.list_parts("legacy1")
                self.assertTrue(lp["ok"])
                self.assertEqual(lp["series_id"], "legacy1")
                self.assertEqual(len(lp["parts"]), 3)
                self.assertTrue(lp["parts"][0]["uploaded"])

                # 3. update_settings mutates only settings, not parts
                us = engine.update_settings("legacy1", mode="epic_moments", suspense_level="extreme", render_engine="ffmpeg_fast")
                self.assertTrue(us["ok"])
                self.assertEqual(us["updated"]["mode"], "epic_moments")
                self.assertEqual(us["updated"]["suspense_level"], "extreme")
                self.assertEqual(us["updated"]["render_engine"], "ffmpeg_fast")

                # 4. reanalyze_series upgrades ONLY un-uploaded parts & preserves uploaded part 1!
                ra = engine.reanalyze_series("legacy1", mode="story_arc", suspense_level="extreme", render_engine="hybrid_remotion", use_llm=False)
                self.assertTrue(ra["ok"])
                self.assertEqual(ra["updated"]["mode"], "story_arc")
                self.assertEqual(ra["updated"]["uploaded_parts"], 1)
                self.assertGreater(ra["avg_suspense_score"], 0)

                lp2 = engine.list_parts("legacy1")
                # Part 1 MUST remain identical and uploaded
                self.assertTrue(lp2["parts"][0]["uploaded"])
                self.assertEqual(lp2["parts"][0]["end_sec"], 70.0)
                # Upcoming parts MUST have suspense metadata
                upcoming = [p for p in lp2["parts"] if not p["uploaded"]]
                self.assertGreaterEqual(len(upcoming), 2)
                for p in upcoming:
                    self.assertIsNotNone(p["suspense_score"])
                    self.assertIn(p["moment_type"], sa.VALID_MOMENT_TYPES)
                    self.assertTrue(p["story_beat"])

                # 5. reanalyze_series switching to epic_moments skips already uploaded range [2..70]
                ra_epic = engine.reanalyze_series("legacy1", mode="epic_moments", max_moments=4, use_llm=False)
                self.assertTrue(ra_epic["ok"])
                self.assertEqual(ra_epic["updated"]["mode"], "epic_moments")
                lp3 = engine.list_parts("legacy1")
                self.assertTrue(lp3["parts"][0]["uploaded"])
                for p in lp3["parts"][1:]:
                    self.assertGreaterEqual(p["start_sec"], 68.0)

    def test_render_next_part_ffmpeg_fast_remotion_fallback_and_part_preview(self):
        with tempfile.TemporaryDirectory(prefix="p9x_test_rnd_") as tmpdir:
            tmp = Path(tmpdir)
            q_file = tmp / "queue.json"
            inbox = tmp / "inbox"
            inbox.mkdir()
            vid = inbox / "series_smoke.mp4"
            _make_synthetic_video(vid, dur_sec=22.0, width=720, height=1280)

            subs = [
                {"start": 1.0, "end": 4.0, "text": "¿Quién te crees para hablarle así al presidente?"},
                {"start": 4.3, "end": 7.2, "text": "¡Guardias, sáquenlo de aquí ahora mismo!"},
                {"start": 9.2, "end": 12.6, "text": "¡Imposible! Él es el verdadero dueño millonario."},
                {"start": 13.0, "end": 16.5, "text": "Te juré que pagarías por tu traición..."},
                {"start": 17.0, "end": 20.5, "text": "¿Qué harás ahora que todos saben la verdad?"},
            ]
            (inbox / "series_smoke.segments.json").write_text(json.dumps(subs), encoding="utf-8")

            q_data = {
                "series": [
                    {
                        "id": "smoke1",
                        "title": "Prueba Suspenso",
                        "url": "https://www.youtube.com/watch?v=smoke1",
                        "video_file": vid.name,
                        "sub_file": "series_smoke.segments.json",
                        "burn_subs": True,
                        "speed": 1.15,
                        "trim_silence": False,
                        "mode": "story_arc",
                        "suspense_level": "high",
                        "render_engine": "hybrid_remotion",
                        "width": 720,
                        "height": 1280,
                        "total_duration_sec": 22.0,
                        "clip_sec": 35,
                        "total_parts": 2,
                        "uploaded_parts": 0,
                        "next_part": 1,
                        "has_subs": True,
                        "status": "active",
                        "parts": [
                            {
                                "part": 1, "start_sec": 0.5, "end_sec": 21.0, "duration_sec": 20.0,
                                "suspense_score": 88, "moment_type": "revelation", "climax_sec": 10.5,
                                "story_beat": "Se revela que era el verdadero dueño.",
                                "hook_question": "¿CÓMO REACCIONARÁN TODOS?",
                                "cliffhanger": "¿Qué harás ahora que todos saben la verdad?",
                                "prev_recap": "", "uploaded": False, "uploaded_at": "",
                            },
                            {
                                "part": 2, "start_sec": 1.0, "end_sec": 20.5, "duration_sec": 19.0,
                                "suspense_score": 92, "moment_type": "twist", "climax_sec": 12.0,
                                "story_beat": "Un giro inesperado expone la traición.",
                                "hook_question": "¿QUIÉN ESTABA DETRÁS DE TODO?",
                                "cliffhanger": "Te juré que pagarías por tu traición...",
                                "prev_recap": "Se revela que era el verdadero dueño.",
                                "uploaded": False, "uploaded_at": "",
                            },
                        ],
                    }
                ],
                "updated_at": "",
            }
            q_file.write_text(json.dumps(q_data), encoding="utf-8")

            out_mp4 = tmp / "preview_part2.mp4"
            with (
                patch.object(engine, "QUEUE_FILE", q_file),
                patch.object(engine, "INBOX_DIR", inbox),
                patch.object(engine, "DATA_DIR", tmp),
                patch.object(engine, "_render_remotion_overlays", return_value=None) as mock_rem,
                patch("urllib.request.urlopen", side_effect=OSError("offline test")),
            ):
                # Requests hybrid_remotion, simulates Remotion failure -> must fall back cleanly to FFmpeg/ASS!
                res = engine.render_next_part(
                    out_mp4,
                    series_id="smoke1",
                    preview_only=True,
                    part_num_override=2,
                    render_engine_override="hybrid_remotion",
                    suspense_level_override="extreme",
                )
                mock_rem.assert_called_once()

            self.assertTrue(res["ok"])
            self.assertEqual(res["part"], 2)
            self.assertEqual(res["total_parts"], 2)
            self.assertFalse(res["remotion_used"])
            self.assertEqual(res["suspense_score"], 92)
            self.assertEqual(res["moment_type"], "twist")
            self.assertTrue(out_mp4.exists() and out_mp4.stat().st_size > 50000)

            # Verify MP4 streams with ffprobe
            probe = subprocess.run(
                ["ffprobe", "-v", "error", "-show_entries", "stream=codec_type,width,height", "-show_entries", "format=duration", "-of", "json", str(out_mp4)],
                capture_output=True, text=True, check=True, timeout=15,
            )
            pinfo = json.loads(probe.stdout)
            vstreams = [s for s in pinfo.get("streams", []) if s.get("codec_type") == "video"]
            astreams = [s for s in pinfo.get("streams", []) if s.get("codec_type") == "audio"]
            self.assertEqual(len(vstreams), 1)
            self.assertEqual(len(astreams), 1)
            self.assertEqual(vstreams[0]["width"], 1080)
            self.assertEqual(vstreams[0]["height"], 1920)
            self.assertGreater(float(pinfo["format"]["duration"]), 15.0)

            # Preview MUST NOT mark part as uploaded
            saved = json.loads(q_file.read_text(encoding="utf-8"))
            self.assertFalse(saved["series"][0]["parts"][1]["uploaded"])

    def test_render_gracefully_handles_missing_bgm_and_sfx(self):
        with tempfile.TemporaryDirectory(prefix="p9x_test_nosfx_") as tmpdir:
            tmp = Path(tmpdir)
            q_file = tmp / "queue.json"
            inbox = tmp / "inbox"
            inbox.mkdir()
            vid = inbox / "series_nosfx.mp4"
            _make_synthetic_video(vid, dur_sec=14.0, width=640, height=360)

            q_data = {
                "series": [
                    {
                        "id": "nosfx1",
                        "title": "Clip Horizontal Sin Audio Extra",
                        "url": "https://www.youtube.com/watch?v=nosfx1",
                        "video_file": vid.name,
                        "sub_file": "",
                        "burn_subs": False,
                        "speed": 1.1,
                        "trim_silence": False,
                        "mode": "epic_moments",
                        "suspense_level": "normal",
                        "render_engine": "ffmpeg_fast",
                        "width": 640,
                        "height": 360,
                        "total_duration_sec": 14.0,
                        "clip_sec": 35,
                        "total_parts": 1,
                        "uploaded_parts": 0,
                        "next_part": 1,
                        "has_subs": False,
                        "status": "active",
                        "parts": [
                            {"part": 1, "start_sec": 0.5, "end_sec": 13.5, "duration_sec": 13.0, "uploaded": False, "uploaded_at": ""}
                        ],
                    }
                ],
                "updated_at": "",
            }
            q_file.write_text(json.dumps(q_data), encoding="utf-8")
            out_mp4 = tmp / "out_nosfx.mp4"

            with (
                patch.object(engine, "QUEUE_FILE", q_file),
                patch.object(engine, "INBOX_DIR", inbox),
                patch.object(engine, "DATA_DIR", tmp),
                patch.object(engine, "BGM_FILE", tmp / "missing_bgm.mp3"),
                patch.object(engine, "SFX_WHOOSH", tmp / "missing_whoosh.wav"),
                patch.object(engine, "SFX_BOOM", tmp / "missing_boom.wav"),
                patch.object(engine, "_transcribe_episode_whisper", return_value=[]),
            ):
                res = engine.render_next_part(out_mp4, series_id="nosfx1", preview_only=True, render_engine_override="ffmpeg_fast")

            self.assertTrue(res["ok"])
            self.assertEqual(res["mode"], "epic_moments")
            self.assertFalse(res["remotion_used"])
            self.assertIn("#momentosepicos", res["hashtags"])
            self.assertTrue(out_mp4.exists() and out_mp4.stat().st_size > 40000)


class AntiBotTellRegressionTests(unittest.TestCase):
    BANNED_PATTERNS = [
        r"TENSI[ÓO]N",
        r"%",
        r"MOMENTO\s+[ÉE]PICO",
        r"PUNTO\s+DE\s+QUIEBRE",
        r"MOMENTO\s+DECISIVO",
        r"\bANTES\s*:",
        r"HISTORIA\s+COMPLETA\s+EN\s+EL\s+PERFIL",
        r"CONTIN[ÚU]A\s+EN\s+LA\s+PARTE",
        r"DejaVu\s+Sans\s+Mono",
        r"\bParte\s*\d+\s*/\s*\d+",
        r"/\s*54\b",
    ]

    def _assert_no_bot_tells(self, text: str, label: str = "output"):
        for pat in self.BANNED_PATTERNS:
            self.assertIsNone(
                re.search(pat, text, re.IGNORECASE),
                f"{label} leaked banned bot-tell pattern {pat!r}: {text!r}",
            )

    def test_overlay_labels_story_arc_and_epic_moments(self):
        # story_arc non-final -> clean "Parte N" / "Parte N+1"
        badge, nxt = engine._build_overlay_labels("story_arc", part_num=3, is_final=False)
        self.assertEqual(badge, "Parte 3")
        self.assertEqual(nxt, "Parte 4")
        self._assert_no_bot_tells(badge, "mode_badge")
        self._assert_no_bot_tells(nxt, "next_label")

        # story_arc final -> clean "Parte N" and empty next_label
        badge_fin, nxt_fin = engine._build_overlay_labels("story_arc", part_num=12, is_final=True)
        self.assertEqual(badge_fin, "Parte 12")
        self.assertEqual(nxt_fin, "")

        # epic_moments -> empty mode_badge and empty next_label
        badge_ep, nxt_ep = engine._build_overlay_labels("epic_moments", part_num=2, is_final=False)
        self.assertEqual(badge_ep, "")
        self.assertEqual(nxt_ep, "")

    def test_write_clean_ass_no_boxed_styles_no_prev_recap_no_bot_tells(self):
        with tempfile.TemporaryDirectory(prefix="p9x_test_ass_") as tmpdir:
            ass_path = Path(tmpdir) / "clean.ass"
            subs = [
                {"start": 3.0, "end": 5.2, "text": "¡Imposible! Nadie esperaba la verdad."},
                {"start": 5.5, "end": 8.0, "text": "¿Qué harás ahora frente a todos?"},
            ]
            mode_badge, next_label = engine._build_overlay_labels("story_arc", part_num=3, is_final=False)
            engine._write_clean_ass(
                ass_path,
                subs,
                start_sec=0.0,
                end_sec=12.0,
                hook_text="SE BURLARON DE ÉL SIN SABER QUIÉN ERA",
                is_vertical=True,
                include_top_hook=True,
                hook_display_sec=2.8,
                suspense_level="extreme",
                mode_badge=mode_badge,
                prev_recap="ANTES: El presidente compró toda la empresa en secreto.",
                outro_card={
                    "start_sec": 10.0,
                    "end_sec": 12.0,
                    "question": "¿Cómo reaccionarán ahora?",
                    "next_label": next_label,
                },
            )
            content = ass_path.read_text(encoding="utf-8")
            self._assert_no_bot_tells(content, "ASS content")
            # prev_recap MUST NEVER be burned into ASS
            self.assertNotIn("compró toda la empresa", content)
            self.assertIn("Parte 3", content)
            self.assertIn("Parte 4", content)
            # Every Style line must have BorderStyle=1 (field index 15), NEVER BorderStyle=3
            style_lines = [ln for ln in content.splitlines() if ln.startswith("Style:")]
            self.assertGreaterEqual(len(style_lines), 5)
            for sl in style_lines:
                fields = sl.split(":", 1)[1].strip().split(",")
                self.assertEqual(
                    fields[15].strip(),
                    "1",
                    f"Style must use floating outlined BorderStyle=1 (never boxed 3): {sl}",
                )
            # Snappy intro timing (<= 3.0s)
            self.assertIn("0:00:02.80", content)

    def test_hook_caption_and_question_reject_poisoned_llm_and_legacy_inputs(self):
        ep_subs = [
            {"start": 1.0, "end": 4.0, "text": "Nadie sabía que él era el verdadero dueño del edificio."},
            {"start": 4.2, "end": 7.5, "text": "¿Cómo te atreves a humillarlo frente a todos?"},
        ]

        class _PoisonedResp:
            def __enter__(self):
                return self

            def __exit__(self, *a):
                return False

            def read(self):
                return json.dumps({
                    "choices": [{
                        "message": {
                            "content": json.dumps({
                                "hook": "TENSIÓN 92% - MOMENTO ÉPICO #2 PUNTO DE QUIEBRE",
                                "caption": "ANTES: Parte 3/54 TENSIÓN 92% HISTORIA COMPLETA EN EL PERFIL sígueme",
                                "cliffhanger_question": "¿MOMENTO DECISIVO CONTINÚA EN LA PARTE 4 95%?",
                            })
                        }
                    }]
                }).encode("utf-8")

        for mode in ("story_arc", "epic_moments"):
            for part_num in (1, 3, 7):
                with patch("urllib.request.urlopen", return_value=_PoisonedResp()):
                    pack = engine._generate_episode_hook_and_caption(
                        ep_subs=ep_subs,
                        climax_text="TENSIÓN 92% MOMENTO ÉPICO #2",
                        cliffhanger_text="¿Cómo te atreves a humillarlo?",
                        series_title="Novela Test",
                        part_num=part_num,
                        is_final=False,
                        mode=mode,
                        moment_type="revelation",
                        story_beat="Se descubre su identidad real.",
                        hook_question="TENSIÓN 94% ¿CONTINÚA EN LA PARTE 4?",
                    )
                self._assert_no_bot_tells(pack["hook_text"], f"{mode} hook_text")
                self._assert_no_bot_tells(pack["caption"], f"{mode} caption")
                self._assert_no_bot_tells(pack["cliffhanger_question"], f"{mode} cliffhanger_question")
                self.assertNotRegex(pack["caption"].lower(), r"sígueme|dale like|comenta para")
                if mode == "story_arc":
                    self.assertIn(f"Parte {part_num}", pack["caption"])
                    self.assertNotRegex(pack["caption"], r"Parte\s+\d+\s*/\s*\d+")
                else:
                    self.assertNotRegex(pack["caption"], r"\bParte\s+\d+")

    def test_comment_bait_captions_are_rejected(self):
        ep_subs = [
            {"start": 1.0, "end": 4.5, "text": "El virus se está propagando rápido por todo el laboratorio."},
            {"start": 4.8, "end": 8.0, "text": "¿Podrás detenerlo antes de que sea demasiado tarde?"},
        ]
        bait_samples = [
            "¿Podrás detener el virus a tiempo? Comenta con tu opinión.",
            "Esto se puso intenso, deja tu comentario aquí.",
            "¿Qué habrías hecho tú? Comenta abajo.",
            "Nadie lo esperaba, comenta qué opinas.",
            "¿Te lo esperabas? Escribe en los comentarios.",
        ]
        for sample in bait_samples:
            self.assertFalse(engine._is_clean_human_copy(sample), f"Must reject comment-bait: {sample!r}")

            class _BaitResp:
                def __enter__(self):
                    return self

                def __exit__(self, *a):
                    return False

                def read(self, _cap=sample):
                    return json.dumps({
                        "choices": [{
                            "message": {
                                "content": json.dumps({
                                    "hook": "EL VIRUS ESTÁ FUERA DE CONTROL",
                                    "caption": _cap,
                                    "cliffhanger_question": "¿Lograrán detenerlo a tiempo?",
                                })
                            }
                        }]
                    }).encode("utf-8")

            with patch("urllib.request.urlopen", return_value=_BaitResp()):
                pack = engine._generate_episode_hook_and_caption(
                    ep_subs=ep_subs,
                    climax_text="El virus se está propagando rápido",
                    cliffhanger_text="¿Podrás detenerlo a tiempo?",
                    series_title="Virus Test",
                    part_num=1,
                    is_final=False,
                    mode="story_arc",
                )
            self.assertNotRegex(
                pack["caption"].lower(),
                r"comenta\s+(?:para|con|tu|abajo|qu[eé]|si|aqu[ií])|deja\s+tu\s+comentario|en\s+los\s+comentarios",
                f"Comment-bait leaked into caption: {pack['caption']!r}",
            )
            self.assertIn("Parte 1", pack["caption"])

    def test_suspense_analyzer_rejects_poisoned_llm_hook_question_and_preserves_metadata(self):
        subs = _sample_drama_subs(120.0)
        moments = [{
            "part": 1,
            "start_sec": 2.0,
            "end_sec": 60.0,
            "suspense_score": 78,
            "moment_type": "climax",
            "story_beat": "Se revela el contrato secreto.",
            "hook_question": "¿Qué pasará ahora?",
        }]

        class _PoisonedAnalyzerResp:
            def __enter__(self):
                return self

            def __exit__(self, *a):
                return False

            def read(self):
                return json.dumps({
                    "choices": [{
                        "message": {
                            "content": json.dumps({
                                "items": [{
                                    "part": 1,
                                    "suspense_score": 91,
                                    "moment_type": "twist",
                                    "story_beat": "TENSIÓN 91% MOMENTO ÉPICO #1",
                                    "hook_question": "¿TENSIÓN 91% CONTINÚA EN LA PARTE 2?",
                                }]
                            })
                        }
                    }]
                }).encode("utf-8")

        with patch("urllib.request.urlopen", return_value=_PoisonedAnalyzerResp()):
            enriched = sa.enrich_moments_with_llm(moments, subs, series_title="Test", mode="story_arc")
        # Poisoned beat and hook_question must be rejected while internal score/type update cleanly
        self._assert_no_bot_tells(enriched[0]["hook_question"], "analyzer hook_question")
        self._assert_no_bot_tells(enriched[0]["story_beat"], "analyzer story_beat")
        self.assertEqual(enriched[0]["moment_type"], "twist")
        self.assertGreater(enriched[0]["suspense_score"], 0)

    def test_render_next_part_remotion_spec_pacing_and_clean_outputs(self):
        with tempfile.TemporaryDirectory(prefix="p9x_test_spec_") as tmpdir:
            tmp = Path(tmpdir)
            q_file = tmp / "queue.json"
            inbox = tmp / "inbox"
            inbox.mkdir()
            vid = inbox / "series_spec.mp4"
            _make_synthetic_video(vid, dur_sec=16.0, width=720, height=1280)
            subs = [
                {"start": 1.0, "end": 4.2, "text": "¿Quién te crees para hablarle así al presidente?"},
                {"start": 4.6, "end": 8.0, "text": "¡Imposible! Él acaba de comprar toda la empresa."},
                {"start": 8.5, "end": 12.2, "text": "La verdad acaba de salir a la luz frente a todos."},
                {"start": 12.5, "end": 15.2, "text": "¿Qué harás ahora que todos saben tu secreto?"},
            ]
            (inbox / "series_spec.segments.json").write_text(json.dumps(subs), encoding="utf-8")
            q_data = {
                "series": [{
                    "id": "spec1",
                    "title": "Serie Spec Test",
                    "url": "https://www.youtube.com/watch?v=spec1",
                    "video_file": vid.name,
                    "sub_file": "series_spec.segments.json",
                    "burn_subs": True,
                    "speed": 1.15,
                    "trim_silence": False,
                    "mode": "story_arc",
                    "suspense_level": "high",
                    "render_engine": "hybrid_remotion",
                    "width": 720,
                    "height": 1280,
                    "total_duration_sec": 16.0,
                    "clip_sec": 35,
                    "total_parts": 54,
                    "uploaded_parts": 2,
                    "next_part": 3,
                    "has_subs": True,
                    "status": "active",
                    "parts": [
                        {"part": 1, "start_sec": 0.0, "end_sec": 5.0, "duration_sec": 5.0, "uploaded": True, "uploaded_at": ""},
                        {"part": 2, "start_sec": 5.0, "end_sec": 10.0, "duration_sec": 5.0, "uploaded": True, "uploaded_at": ""},
                        {
                            "part": 3, "start_sec": 0.5, "end_sec": 15.5, "duration_sec": 15.0,
                            "suspense_score": 92, "moment_type": "revelation", "climax_sec": 6.0,
                            "story_beat": "Se revela que era el dueño real.",
                            "hook_question": "TENSIÓN 92% ¿QUÉ PASARÁ?",
                            "cliffhanger": "¿Qué harás ahora que todos saben tu secreto?",
                            "prev_recap": "ANTES: Lo humillaron en la reunión.",
                            "uploaded": False, "uploaded_at": "",
                        },
                        {"part": 4, "start_sec": 10.0, "end_sec": 15.5, "duration_sec": 5.0, "uploaded": False, "uploaded_at": ""},
                    ],
                }],
                "updated_at": "",
            }
            q_file.write_text(json.dumps(q_data), encoding="utf-8")

            captured_specs = []
            captured_ass = []
            orig_write_ass = engine._write_clean_ass

            def _capture_rem(spec, out_dir, timeout=120):
                captured_specs.append(dict(spec))
                return None  # Trigger ASS fallback so we inspect both rem_spec and ASS!

            def _capture_ass(ass_path, *args, **kwargs):
                orig_write_ass(ass_path, *args, **kwargs)
                captured_ass.append(ass_path.read_text(encoding="utf-8"))

            out_mp4 = tmp / "spec_out.mp4"
            with (
                patch.object(engine, "QUEUE_FILE", q_file),
                patch.object(engine, "INBOX_DIR", inbox),
                patch.object(engine, "DATA_DIR", tmp),
                patch.object(engine, "_render_remotion_overlays", side_effect=_capture_rem),
                patch.object(engine, "_write_clean_ass", side_effect=_capture_ass),
                patch("urllib.request.urlopen", side_effect=OSError("offline test")),
            ):
                res = engine.render_next_part(out_mp4, series_id="spec1", preview_only=True, part_num_override=3)

            self.assertEqual(len(captured_specs), 1)
            spec = captured_specs[0]
            # Snappy organic pacing
            self.assertGreaterEqual(spec["introSec"], 2.6)
            self.assertLessEqual(spec["introSec"], 3.0)
            self.assertGreaterEqual(spec["outroSec"], 1.8)
            self.assertLessEqual(spec["outroSec"], 2.2)
            # Clean overlay fields in Remotion spec
            self.assertEqual(spec["nextLabel"], "Parte 4")
            self.assertEqual(spec["prevRecap"], "")
            self._assert_no_bot_tells(spec["hookText"], "rem_spec.hookText")
            self._assert_no_bot_tells(spec["cliffhangerQuestion"], "rem_spec.cliffhangerQuestion")
            self._assert_no_bot_tells(spec["nextLabel"], "rem_spec.nextLabel")
            # Clean ASS output
            self.assertEqual(len(captured_ass), 1)
            self._assert_no_bot_tells(captured_ass[0], "rendered ASS")
            self.assertNotIn("Lo humillaron en la reunión", captured_ass[0])
            # Clean published TikTok caption (no /totalParts, no tension %, no bot tells)
            self._assert_no_bot_tells(res["caption"], "res.caption")
            self._assert_no_bot_tells(res["hook_text"], "res.hook_text")
            self._assert_no_bot_tells(res["cliffhanger_question"], "res.cliffhanger_question")
            self.assertIn("Parte 3", res["caption"])
            # Internal UI/JSON metadata preserved strictly in return payload
            self.assertEqual(res["suspense_score"], 92)
            self.assertEqual(res["moment_type"], "revelation")
            self.assertEqual(res["story_beat"], "Se revela que era el dueño real.")
            self.assertIn("Lo humillaron", res["prev_recap"])


if __name__ == "__main__":
    unittest.main()
