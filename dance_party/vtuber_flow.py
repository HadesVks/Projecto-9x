#!/usr/bin/env python3
"""
vtuber_flow.py — Photorealistic AI VTuber Video-State Engine (Google Flow / Veo 3)
for Projecto 9x.

Streams normalized 720x1280 @ 24fps multi-variant state clips
(idle, listen, wave, talk, happy, hype) with smoothstep S-curve numpy crossfades,
ping-pong seamless idle looping, non-repeating variant rotation, queued burst
greetings, live chat & real-time AI/TTS synchronized subtitles, and clean FFmpeg
subprocess lifecycle (zero zombie processes).
"""
import atexit
import collections
import json
import math
import os
import random
import re
import subprocess
import time
import weakref
from pathlib import Path
import numpy as np
from PIL import Image, ImageDraw

W, H = 720, 1280
FRAME_BYTES = W * H * 3
PROFILES_DIR = Path(__file__).resolve().parent / "vtuber_profiles"
PINGPONG_CACHE_DIR = Path("/tmp/vtuber_pp_cache")
VALID_STATES = ("idle", "listen", "wave", "talk", "happy", "hype")
BLEND_FRAMES = 10
PINGPONG_BLEND_FRAMES = 6
MAX_ACTIVE_READERS = 3

STATE_FALLBACKS = {
    "hype": ("happy", "wave", "talk", "idle"),
    "happy": ("wave", "talk", "idle"),
    "wave": ("happy", "talk", "idle"),
    "talk": ("listen", "idle"),
    "listen": ("idle", "talk", "wave", "happy", "hype"),
    "idle": ("listen", "talk", "wave", "happy", "hype"),
}

STATE_LABELS_ES = {
    "idle": "EN VIVO",
    "listen": "ESCUCHANDO",
    "wave": "SALUDANDO",
    "talk": "HABLANDO",
    "happy": "FELIZ",
    "hype": "HYPE",
}

STATE_LABELS_EN = {
    "idle": "LIVE",
    "listen": "LISTENING",
    "wave": "WAVING",
    "talk": "TALKING",
    "happy": "HAPPY",
    "hype": "HYPE",
}

GREET_LINES_ES = (
    "¡Hola {u}! ¡Qué gusto verte por aquí!",
    "¡Hey {u}! ¡Bienvenido al directo!",
    "¡Hola {u}! Ponte cómodo y escríbeme en el chat.",
    "¡Qué tal {u}! Qué bueno que llegaste.",
)

GREET_LINES_EN = (
    "Hey {u}! So glad to see you here!",
    "Hi {u}! Welcome to the stream!",
    "Hello {u}! Drop a message in chat!",
)

BATCH_GREET_ES = (
    "¡Bienvenidos {names} al directo!",
    "¡Hey {names}, qué bueno tenerlos por aquí!",
)

BATCH_GREET_EN = (
    "Welcome {names} to the live stream!",
    "Hey {names}, so glad you all joined!",
)

IDLE_PROMPTS_ES = (
    "¡Escríbeme en el chat, te estoy leyendo en vivo!",
    "¿Desde qué país me estás viendo hoy?",
    "Si acabas de entrar, di hola en el chat para saludarte.",
)

IDLE_PROMPTS_EN = (
    "Drop a message in the chat, I'm reading you live!",
    "Where are you watching from today?",
    "Say hi in chat if you just joined!",
)


def _wrap_text(draw, text, font, max_w, max_lines=3):
    words = str(text or "").strip().split()
    if not words:
        return []
    lines = []
    cur = ""
    for w in words:
        cand = f"{cur} {w}".strip() if cur else w
        if draw.textlength(cand, font=font) <= max_w:
            cur = cand
        else:
            if cur:
                lines.append(cur)
            cur = w
            if len(lines) >= max_lines - 1:
                break
    if cur and len(lines) < max_lines:
        lines.append(cur)
    if len(lines) == max_lines:
        while len(lines[-1]) > 4 and draw.textlength(lines[-1], font=font) > max_w:
            lines[-1] = lines[-1][:-2] + "..."
    return lines


def _smoothstep_blend(prev_frame: np.ndarray, curr_frame: np.ndarray, step: int, total: int) -> np.ndarray:
    """Fast vectorized uint16 fixed-point smoothstep S-curve crossfade."""
    u = max(0.0, min(1.0, float(step) / float(total + 1)))
    alpha = u * u * (3.0 - 2.0 * u)
    w1 = int(round(alpha * 256.0))
    w0 = 256 - w1
    if w1 <= 0:
        return prev_frame
    if w1 >= 256:
        return curr_frame
    return ((prev_frame.astype(np.uint16) * w0 + curr_frame.astype(np.uint16) * w1) >> 8).astype(np.uint8)


def _reap_proc(proc):
    """Terminate and reap a subprocess cleanly so zero zombie processes remain."""
    if proc is None:
        return
    try:
        if proc.stdout is not None:
            try:
                proc.stdout.close()
            except Exception:
                pass
        if proc.poll() is None:
            proc.terminate()
            try:
                proc.wait(timeout=0.5)
            except subprocess.TimeoutExpired:
                proc.kill()
                try:
                    proc.wait(timeout=0.5)
                except Exception:
                    pass
        else:
            try:
                proc.wait(timeout=0.1)
            except Exception:
                pass
    except Exception:
        try:
            proc.kill()
            proc.wait(timeout=0.3)
        except Exception:
            pass


def _discover_state_clips(pdir: Path, state: str):
    """Discover multi-variant clips (e.g. idle_1.mp4, idle_2.mp4) and single clips (idle.mp4)."""
    if not pdir.exists():
        return []
    pat = re.compile(rf"^{re.escape(state)}_(\d+)\.mp4$", re.IGNORECASE)
    numbered = []
    for p in pdir.iterdir():
        if not p.is_file():
            continue
        m = pat.match(p.name)
        if m:
            try:
                st = p.stat()
                if st.st_size > 1024:
                    numbered.append((int(m.group(1)), p, st))
            except OSError:
                continue
    numbered.sort(key=lambda item: item[0])
    clips = [item[1] for item in numbered]
    variant_sigs = {(item[2].st_ino, item[2].st_size) for item in numbered}
    variant_sizes = {item[2].st_size for item in numbered}

    base_mp4 = pdir / f"{state}.mp4"
    if base_mp4.is_file():
        try:
            bst = base_mp4.stat()
            if bst.st_size > 1024:
                if not clips:
                    clips.append(base_mp4)
                elif (bst.st_ino, bst.st_size) not in variant_sigs and bst.st_size not in variant_sizes:
                    clips.insert(0, base_mp4)
        except OSError:
            pass
    return clips


class _ClipStreamReader:
    """
    Lightweight FFmpeg raw RGB24 frame reader for a normalized 720x1280 clip.
    Supports seamless ping-pong playback (forward then reversed pass cached in /tmp)
    and clean EOF signaling so the engine can crossfade or rotate variants invisibly.
    """

    def __init__(self, clip_path: Path, ping_pong: bool = False):
        self.clip_path = clip_path
        self.ping_pong = bool(ping_pong)
        self.direction = 1  # 1 = forward, -1 = reverse
        self.proc = None
        self._rev_proc = None
        self._rev_path = None
        self._rev_tmp = None
        self._rev_ready = False
        self._rev_failed = False
        self.last_frame = None
        self.frames_in_pass = 0
        self.last_used_at = 0.0
        self.just_looped = False
        self.completed_full_cycle = False

    def _init_rev_paths(self):
        if self._rev_path is not None or not self.clip_path.exists():
            return
        try:
            st = self.clip_path.stat()
            PINGPONG_CACHE_DIR.mkdir(parents=True, exist_ok=True)
            key = f"{self.clip_path.parent.name}_{self.clip_path.stem}_{st.st_size}_{int(st.st_mtime)}"
            self._rev_path = PINGPONG_CACHE_DIR / f"{key}_rev.mp4"
            self._rev_tmp = PINGPONG_CACHE_DIR / f".{key}_{os.getpid()}_rev.tmp.mp4"
            if self._rev_path.is_file() and self._rev_path.stat().st_size > 1024:
                self._rev_ready = True
        except Exception:
            self._rev_failed = True

    def _poll_or_start_rev(self):
        if not self.ping_pong or self._rev_ready or self._rev_failed:
            return
        self._init_rev_paths()
        if self._rev_ready or self._rev_failed or self._rev_path is None:
            return
        if self._rev_proc is not None:
            rc = self._rev_proc.poll()
            if rc is None:
                return
            _reap_proc(self._rev_proc)
            self._rev_proc = None
            if rc == 0 and self._rev_tmp is not None and self._rev_tmp.is_file() and self._rev_tmp.stat().st_size > 1024:
                try:
                    self._rev_tmp.replace(self._rev_path)
                    self._rev_ready = True
                except Exception:
                    self._rev_failed = True
            else:
                self._rev_failed = True
                if self._rev_tmp is not None:
                    try:
                        self._rev_tmp.unlink(missing_ok=True)
                    except Exception:
                        pass
            return

        # Delay background reverse build until clip has actually streamed a few frames
        if self.frames_in_pass < 6:
            return
        cmd = [
            "ffmpeg",
            "-y",
            "-hide_banner",
            "-loglevel", "error",
            "-i", str(self.clip_path),
            "-vf", f"scale={W}:{H}:force_original_aspect_ratio=increase,crop={W}:{H},fps=24,reverse,trim=start_frame=1,setpts=PTS-STARTPTS",
            "-an",
            "-c:v", "libx264",
            "-preset", "ultrafast",
            "-crf", "20",
            "-pix_fmt", "yuv420p",
            str(self._rev_tmp),
        ]
        try:
            self._rev_proc = subprocess.Popen(
                cmd,
                stdout=subprocess.DEVNULL,
                stderr=subprocess.DEVNULL,
                stdin=subprocess.DEVNULL,
            )
        except Exception:
            self._rev_proc = None
            self._rev_failed = True

    def _current_source(self) -> Path:
        if self.ping_pong and self.direction == -1 and self._rev_ready and self._rev_path is not None and self._rev_path.is_file():
            return self._rev_path
        self.direction = 1
        return self.clip_path

    def _spawn_proc(self):
        src = self._current_source()
        if not src.exists():
            return False
        cmd = [
            "ffmpeg",
            "-hide_banner",
            "-loglevel", "error",
            "-i", str(src),
            "-vf", f"scale={W}:{H}:force_original_aspect_ratio=increase,crop={W}:{H}",
            "-r", "24",
            "-an",
            "-f", "rawvideo",
            "-pix_fmt", "rgb24",
            "-",
        ]
        try:
            self.proc = subprocess.Popen(
                cmd,
                stdout=subprocess.PIPE,
                stderr=subprocess.DEVNULL,
                stdin=subprocess.DEVNULL,
            )
            self.frames_in_pass = 0
            return True
        except Exception:
            self.proc = None
            return False

    def _ensure_proc(self):
        if self.proc is not None and self.proc.poll() is None:
            return True
        if self.proc is not None:
            _reap_proc(self.proc)
            self.proc = None
        return self._spawn_proc()

    def _advance_pass(self):
        _reap_proc(self.proc)
        self.proc = None
        self.just_looped = True
        self.completed_full_cycle = False
        if self.ping_pong:
            self._poll_or_start_rev()
            if self._rev_ready:
                if self.direction == 1:
                    self.direction = -1
                else:
                    self.direction = 1
                    self.completed_full_cycle = True
            else:
                self.direction = 1
                self.completed_full_cycle = True
        else:
            self.completed_full_cycle = True

    def read_frame(self):
        self.just_looped = False
        self.completed_full_cycle = False
        for attempt in range(2):
            if not self._ensure_proc():
                return self.last_frame
            try:
                raw = self.proc.stdout.read(FRAME_BYTES)
                if len(raw) == FRAME_BYTES:
                    arr = np.frombuffer(raw, dtype=np.uint8).reshape((H, W, 3))
                    self.last_frame = arr
                    self.frames_in_pass += 1
                    if self.ping_pong:
                        self._poll_or_start_rev()
                    return arr
                # Clean EOF -> advance pass (ping-pong reverse or loop) and immediately read next frame
                self._advance_pass()
                if attempt == 0:
                    continue
            except Exception:
                _reap_proc(self.proc)
                self.proc = None
                break
        return self.last_frame

    def close(self):
        _reap_proc(self.proc)
        self.proc = None
        if self._rev_proc is not None:
            _reap_proc(self._rev_proc)
            self._rev_proc = None
            if self._rev_tmp is not None:
                try:
                    self._rev_tmp.unlink(missing_ok=True)
                except Exception:
                    pass


def _cleanup_weak_vtuber(ref):
    obj = ref()
    if obj is not None:
        obj.close()


class VtuberFlowState:
    """State machine & video mixer for a Google Flow / Veo 3 AI VTuber."""

    def __init__(self, profile_id="default", lang="es", on_sfx=None):
        self.lang = "en" if str(lang).lower() == "en" else "es"
        self.on_sfx = on_sfx
        self.profile_id = self._sanitize_id(profile_id)
        self.profile_name = "VTuber IA"
        self.show_chat = True
        self.show_subtitles = True

        self.clip_variants = {}       # state -> [Path, ...]
        self.clip_paths = {}          # backwards-compatible primary Path per state
        self.last_variant_by_state = {}
        self.readers = {}             # Path -> _ClipStreamReader

        self.active_state = "idle"
        self.active_clip_path = None
        self.prev_frame = None
        self.last_rendered_raw = None
        self.blend_frames_left = 0
        self.blend_total = BLEND_FRAMES

        self.state_until = 0.0
        self.idle_variant_started_at = 0.0
        self.idle_rotate_interval = random.uniform(7.5, 13.0)

        self.speech_text = ""
        self.speech_user = ""
        self.speech_until = 0.0
        self.talking = False

        self.greet_queue = collections.deque(maxlen=30)
        self._recent_joins = {}
        self.greeted_total = 0
        self.last_greet_at = 0.0
        self.welcome_banner = None
        self.gift_banner = None
        self.chat_feed = collections.deque(maxlen=5)
        self.last_idle_hint = 0.0

        self.like_burst_count = 0
        self.last_like_at = 0.0
        self.last_like_react_at = 0.0

        self.load_profile(self.profile_id)
        atexit.register(_cleanup_weak_vtuber, weakref.ref(self))

    @staticmethod
    def _sanitize_id(raw):
        clean = "".join(c for c in str(raw or "default").strip().lower() if c.isalnum() or c in ("_", "-"))[:32]
        return clean or "default"

    def close(self):
        for r in list(self.readers.values()):
            try:
                r.close()
            except Exception:
                pass
        self.readers.clear()

    def __del__(self):
        try:
            self.close()
        except Exception:
            pass

    def load_profile(self, profile_id):
        pid = self._sanitize_id(profile_id)
        self.profile_id = pid
        pdir = PROFILES_DIR / pid
        meta_path = pdir / "profile.json"
        if meta_path.exists():
            try:
                meta = json.loads(meta_path.read_text(encoding="utf-8"))
                self.profile_name = str(meta.get("name") or pid)[:24]
                if meta.get("lang") in ("es", "en"):
                    self.lang = meta["lang"]
                self.show_chat = meta.get("showChat", True) is not False
                self.show_subtitles = meta.get("showSubtitles", True) is not False
            except Exception:
                self.profile_name = pid
        else:
            self.profile_name = "VTuber IA" if pid == "default" else pid

        self.close()
        self.clip_variants.clear()
        self.clip_paths.clear()
        self.last_variant_by_state.clear()
        self.active_clip_path = None

        for st in VALID_STATES:
            variants = _discover_state_clips(pdir, st)
            if variants:
                self.clip_variants[st] = variants
                self.clip_paths[st] = variants[0]

    def _resolve_clip_state(self, desired):
        if desired in self.clip_variants:
            return desired
        for fb in STATE_FALLBACKS.get(desired, ("idle",)):
            if fb in self.clip_variants:
                return fb
        return None

    def _pick_variant(self, resolved_state, avoid_path=None):
        variants = self.clip_variants.get(resolved_state)
        if not variants:
            return None
        if len(variants) == 1:
            chosen = variants[0]
        else:
            last_used = avoid_path or self.last_variant_by_state.get(resolved_state)
            candidates = [p for p in variants if p != last_used]
            chosen = random.choice(candidates or variants)
        self.last_variant_by_state[resolved_state] = chosen
        return chosen

    def _start_blend(self, frames=BLEND_FRAMES):
        src = self.last_rendered_raw
        if src is None and self.active_clip_path in self.readers:
            src = self.readers[self.active_clip_path].last_frame
        if src is not None:
            self.prev_frame = src.copy()
            self.blend_total = max(1, int(frames))
            self.blend_frames_left = self.blend_total

    def _switch_state(self, desired, now, duration=3.5, force_rotate=False):
        if desired == self.active_state and not force_rotate:
            self.state_until = max(self.state_until, now + duration)
            return

        self.state_until = now + duration
        resolved = self._resolve_clip_state(desired)
        next_path = None
        if resolved is not None:
            avoid = self.active_clip_path if force_rotate else None
            next_path = self._pick_variant(resolved, avoid_path=avoid)

        if next_path is not None and next_path != self.active_clip_path:
            self._start_blend(BLEND_FRAMES)
            self.active_clip_path = next_path
        elif desired != self.active_state and self.active_clip_path is not None:
            # Same clip file (e.g. fallback to idle) — no jarring cut needed
            pass

        self.active_state = desired
        if desired == "idle":
            self.idle_variant_started_at = now
            self.idle_rotate_interval = random.uniform(7.5, 13.0)

    def _sfx(self, name, gain=0.65):
        if callable(self.on_sfx):
            try:
                self.on_sfx(name, gain)
            except Exception:
                pass

    def handle_member(self, user, now):
        clean_u = str(user or "amigo").strip().lstrip("@")[:18]
        self.greeted_total += 1
        self.welcome_banner = {"user": clean_u, "until": now + 3.6}
        self.chat_feed.appendleft({
            "kind": "join",
            "user": clean_u,
            "text": "¡Entró al LIVE!" if self.lang == "es" else "Joined the LIVE!",
            "ts": now,
        })
        # Deduplicate rapid reconnects for the same user within 15s
        key = clean_u.lower()
        if (now - self._recent_joins.get(key, -999.0)) >= 15.0:
            self._recent_joins[key] = now
            if clean_u not in self.greet_queue:
                self.greet_queue.append(clean_u)
            if len(self._recent_joins) > 120:
                cutoff = now - 30.0
                self._recent_joins = {k: ts for k, ts in self._recent_joins.items() if ts >= cutoff}
        self._sfx("member_join", 0.42)

    def handle_chat(self, user, text, now):
        clean_u = str(user or "viewer").strip().lstrip("@")[:18]
        clean_t = str(text or "").strip()[:76]
        if not clean_t:
            return
        self.chat_feed.appendleft({
            "kind": "chat",
            "user": clean_u,
            "text": clean_t,
            "ts": now,
        })
        # Immediately enter attentive 'listen' state while LLM+TTS generates spoken reply
        if self.active_state not in ("hype", "happy") and not self.talking:
            self._switch_state("listen", now, duration=4.5)

    def handle_speech(self, user, text, duration, mood, now):
        clean_t = str(text or "").strip()[:160]
        if not clean_t:
            return
        dur = max(1.8, min(14.0, float(duration or 3.6)))
        self.speech_user = str(user or "").strip().lstrip("@")[:20]
        self.speech_text = clean_t
        self.speech_until = now + dur
        self.talking = True
        desired = (
            "wave" if mood == "member"
            else ("happy" if mood == "follow"
                  else ("hype" if mood == "gift" else "talk"))
        )
        self._switch_state(desired, now, duration=dur)

    def handle_like(self, user, count, now):
        cnt = max(1, int(count or 1))
        if (now - self.last_like_at) > 4.0:
            self.like_burst_count = 0
        self.last_like_at = now
        self.like_burst_count += cnt
        if (
            (self.like_burst_count >= 15 or cnt >= 10)
            and (now - self.last_like_react_at) >= 8.0
            and self.active_state in ("idle", "listen")
            and not self.talking
        ):
            self.like_burst_count = 0
            self.last_like_react_at = now
            self._switch_state("happy", now, duration=2.6)

    def handle_follow(self, user, now):
        clean_u = str(user or "amigo").strip().lstrip("@")[:18]
        self.chat_feed.appendleft({
            "kind": "follow",
            "user": clean_u,
            "text": "¡Nuevo seguidor!" if self.lang == "es" else "New follower!",
            "ts": now,
        })
        self.welcome_banner = {"user": f"{clean_u} (FOLLOW)", "until": now + 4.0}
        if self.active_state != "hype":
            self._switch_state("happy", now, duration=3.8)
        self._sfx("victory_fanfare", 0.5)

    def handle_gift(self, user, gift_name, coins, repeat_count, now):
        clean_u = str(user or "VIP").strip().lstrip("@")[:18]
        total_coins = max(1, int(coins or 1)) * max(1, int(repeat_count or 1))
        gname = str(gift_name or "Regalo").strip()[:22]
        self.gift_banner = {
            "user": clean_u,
            "gift": gname,
            "coins": total_coins,
            "until": now + 5.0,
        }
        self.chat_feed.appendleft({
            "kind": "gift",
            "user": clean_u,
            "text": f"{gname} ({total_coins})",
            "ts": now,
        })
        if total_coins >= 10:
            dur = 6.5 if total_coins >= 100 else 5.2
            self._switch_state("hype", now, duration=dur)
            self._sfx("victory_fanfare", 0.68)
        else:
            # Small gift -> happy (never downgrade an active hype celebration)
            if self.active_state != "hype":
                self._switch_state("happy", now, duration=4.0)
            else:
                self.state_until = max(self.state_until, now + 4.0)
            self._sfx("gift_rose", 0.62)

    def tick(self, now):
        self.talking = now < self.speech_until
        if self.active_state != "idle" and now > self.state_until and not self.talking:
            self._switch_state("idle", now, duration=0.0)

        # Rotate idle variants naturally during prolonged silence
        if (
            self.active_state == "idle"
            and len(self.clip_variants.get("idle", ())) > 1
            and self.idle_variant_started_at > 0.0
            and (now - self.idle_variant_started_at) >= self.idle_rotate_interval
        ):
            self._switch_state("idle", now, duration=0.0, force_rotate=True)
        elif self.active_state == "idle" and self.idle_variant_started_at == 0.0:
            self.idle_variant_started_at = now

        # Greet newcomers cleanly from queue without jarring resets (batch during bursts)
        if (
            self.greet_queue
            and (now - self.last_greet_at) >= 3.0
            and self.active_state not in ("hype", "happy")
            and not self.talking
        ):
            self.last_greet_at = now
            if len(self.greet_queue) >= 3:
                batch = [self.greet_queue.popleft() for _ in range(min(3, len(self.greet_queue)))]
                names_str = ", ".join(f"@{u}" for u in batch[:-1]) + f" & @{batch[-1]}" if self.lang == "en" else ", ".join(f"@{u}" for u in batch[:-1]) + f" y @{batch[-1]}"
                pool = BATCH_GREET_EN if self.lang == "en" else BATCH_GREET_ES
                self.speech_user = batch[0]
                self.speech_text = random.choice(pool).format(names=names_str)
            else:
                uname = self.greet_queue.popleft()
                pool = GREET_LINES_EN if self.lang == "en" else GREET_LINES_ES
                self.speech_user = uname
                self.speech_text = random.choice(pool).format(u=uname)
            self.speech_until = now + 3.2
            self.talking = True
            self._switch_state("wave", now, duration=3.2)

        if (
            not self.talking
            and self.active_state == "idle"
            and (now - self.speech_until) > 14.0
            and (now - self.last_idle_hint) > 18.0
        ):
            self.last_idle_hint = now
            pool = IDLE_PROMPTS_ES if self.lang == "es" else IDLE_PROMPTS_EN
            self.speech_user = ""
            self.speech_text = random.choice(pool)
            self.speech_until = now + 4.5

    def _get_or_open_reader(self, clip_path: Path, is_idle: bool):
        reader = self.readers.get(clip_path)
        if reader is None:
            reader = _ClipStreamReader(clip_path, ping_pong=is_idle)
            self.readers[clip_path] = reader
            # LRU eviction keeping at most MAX_ACTIVE_READERS ffmpeg processes alive
            if len(self.readers) > MAX_ACTIVE_READERS:
                idle_primary = self.clip_paths.get("idle")
                evict_candidates = [
                    (r.last_used_at, p)
                    for p, r in self.readers.items()
                    if p != clip_path and p != idle_primary
                ]
                if not evict_candidates:
                    evict_candidates = [
                        (r.last_used_at, p)
                        for p, r in self.readers.items()
                        if p != clip_path
                    ]
                if evict_candidates:
                    evict_candidates.sort(key=lambda item: item[0])
                    _, victim = evict_candidates[0]
                    self.readers[victim].close()
                    del self.readers[victim]
        reader.last_used_at = time.monotonic()
        return reader

    def next_video_frame(self):
        if self.active_clip_path is None or not self.active_clip_path.exists():
            resolved = self._resolve_clip_state(self.active_state)
            if resolved is None:
                return None
            self.active_clip_path = self._pick_variant(resolved)
            if self.active_clip_path is None:
                return None

        resolved_state = self._resolve_clip_state(self.active_state)
        is_idle_clip = resolved_state == "idle"
        reader = self._get_or_open_reader(self.active_clip_path, is_idle=is_idle_clip)
        frame = reader.read_frame()
        if frame is None:
            return None

        # Handle clip loop / ping-pong seam invisibly
        if reader.just_looped:
            variants = self.clip_variants.get(resolved_state or "", ())
            if reader.completed_full_cycle and len(variants) > 1:
                next_path = self._pick_variant(resolved_state, avoid_path=self.active_clip_path)
                if next_path is not None and next_path != self.active_clip_path:
                    self._start_blend(BLEND_FRAMES)
                    self.active_clip_path = next_path
                    if is_idle_clip:
                        self.idle_variant_started_at = time.monotonic()
                    next_reader = self._get_or_open_reader(next_path, is_idle=is_idle_clip)
                    next_frame = next_reader.read_frame()
                    if next_frame is not None:
                        frame = next_frame
            else:
                blend_len = PINGPONG_BLEND_FRAMES if (is_idle_clip and reader._rev_ready) else BLEND_FRAMES
                self._start_blend(blend_len)

        if self.blend_frames_left > 0 and self.prev_frame is not None:
            step = self.blend_total - self.blend_frames_left + 1
            self.blend_frames_left -= 1
            out = _smoothstep_blend(self.prev_frame, frame, step, self.blend_total)
            self.last_rendered_raw = out
            return Image.fromarray(out, mode="RGB")

        self.last_rendered_raw = frame
        return Image.fromarray(frame, mode="RGB")


def _build_placeholder_frame(vt: VtuberFlowState, now, fonts):
    """Clean modern studio guide screen shown when no Google Flow clips are uploaded yet."""
    img = Image.new("RGB", (W, H), (14, 18, 30))
    draw = ImageDraw.Draw(img)
    for y in range(0, 420, 4):
        c = int(18 + (1.0 - y / 420.0) * 34)
        draw.rectangle([0, y, W, y + 4], fill=(c, c + 6, c + 28))

    draw.rounded_rectangle([46, 260, W - 46, 860], radius=24, fill=(20, 26, 44), outline=(56, 189, 248), width=3)
    f_big = fonts.get("big") or fonts["toast_head"]
    f_head = fonts["toast_head"]
    f_sub = fonts["toast_sub"]
    f_badge = fonts["badge"]

    title = "ESTUDIO VTUBER IA (GOOGLE FLOW)"
    tw = draw.textlength(title, font=f_head)
    draw.text((W // 2 - tw / 2, 300), title, font=f_head, fill=(56, 189, 248))

    pname = f"Perfil: {vt.profile_name}"
    pw = draw.textlength(pname, font=f_big)
    draw.text((W // 2 - pw / 2, 344), pname, font=f_big, fill=(245, 248, 255))

    steps = [
        "1. Genera tus clips 9:16 en Google Flow (Veo 3)",
        "2. Sube idle.mp4 / idle_1.mp4 (obligatorio)",
        "3. Sube listen, wave, talk, happy y hype",
        "4. Activa el Co-Host Voz IA (:5002 + :11434)",
        "5. Inicia el LIVE: saluda y conversa 24/7!",
    ]
    sy = 430
    for line in steps:
        draw.text((78, sy), line, font=f_sub, fill=(215, 226, 245))
        sy += 48

    pulse = int(140 + 80 * abs(math.sin(now * 2.5)))
    draw.rounded_rectangle([140, 720, W - 140, 780], radius=16, fill=(28, 38, 66), outline=(56, pulse, 248), width=2)
    wait_txt = "ESPERANDO CLIP idle.mp4..."
    ww = draw.textlength(wait_txt, font=f_head)
    draw.text((W // 2 - ww / 2, 740), wait_txt, font=f_head, fill=(250, 204, 21))

    sub_hint = "Usa el Generador de Prompts de Google Flow en el panel"
    hw = draw.textlength(sub_hint, font=f_badge)
    draw.text((W // 2 - hw / 2, 808), sub_hint, font=f_badge, fill=(148, 163, 184))
    return img


def render_vtuber_frame(frame_idx, now, state, snap, war_float_hud, gift_hud_mode, gift_hud_pos, fonts):
    """Render one 720x1280 RGB frame of the photorealistic AI VTuber."""
    vt = state.vtuber
    vt.tick(now)

    canvas = vt.next_video_frame()
    if canvas is None:
        canvas = _build_placeholder_frame(vt, now, fonts)

    draw = ImageDraw.Draw(canvas)
    f_head = fonts["toast_head"]
    f_sub = fonts["toast_sub"]
    f_badge = fonts["badge"]
    f_speech = fonts.get("vtuber_sub") or fonts.get("goku_speech") or fonts["toast_head"]

    # 1. Clean Top Streamer Pill (Name + State + Viewers + Greeted)
    draw.rounded_rectangle([18, 22, W - 18, 86], radius=18, fill=(12, 16, 28), outline=(56, 189, 248), width=2)
    draw.ellipse([34, 45, 50, 61], fill=(239, 68, 68))
    draw.text((60, 32), vt.profile_name.upper(), font=f_head, fill=(248, 250, 255))
    lbl_map = STATE_LABELS_ES if vt.lang == "es" else STATE_LABELS_EN
    st_name = lbl_map.get(vt.active_state, vt.active_state.upper())
    st_lbl = f"ESTADO: {st_name}" if vt.lang == "es" else f"STATE: {st_name}"
    draw.text((60, 58), st_lbl, font=f_badge, fill=(56, 189, 248))

    viewers = int(snap.get("viewers", 0) or 0)
    v_txt = f"LIVE {viewers}"
    g_txt = f"SALUDADOS {vt.greeted_total}" if vt.lang == "es" else f"GREETED {vt.greeted_total}"
    vw = draw.textlength(v_txt, font=f_head)
    gw = draw.textlength(g_txt, font=f_badge)
    draw.text((W - 34 - vw, 31), v_txt, font=f_head, fill=(248, 113, 113))
    draw.text((W - 34 - gw, 58), g_txt, font=f_badge, fill=(160, 232, 255))

    # 2. Welcome pill when a viewer joins
    if vt.welcome_banner and now < vt.welcome_banner["until"]:
        wb_txt = (
            f"BIENVENIDO @{vt.welcome_banner['user']}!"
            if vt.lang == "es"
            else f"WELCOME @{vt.welcome_banner['user']}!"
        )
        tw = int(draw.textlength(wb_txt, font=f_head)) + 44
        x1 = max(24, W // 2 - tw // 2)
        draw.rounded_rectangle([x1, 102, x1 + tw, 148], radius=18, fill=(16, 24, 44), outline=(56, 232, 212), width=2)
        draw.text((W // 2 - draw.textlength(wb_txt, font=f_head) / 2, 115), wb_txt, font=f_head, fill=(56, 232, 212))

    # 3. Gift celebration banner
    if vt.gift_banner and now < vt.gift_banner["until"]:
        gb = vt.gift_banner
        draw.rounded_rectangle([54, 162, W - 54, 224], radius=18, fill=(26, 18, 46), outline=(250, 204, 21), width=3)
        t1 = f"GRACIAS @{gb['user']} - {gb['gift']} ({gb['coins']})"
        draw.text((W // 2 - draw.textlength(t1, font=f_head) / 2, 182), t1, font=f_head, fill=(250, 204, 21))

    # 4. Real-time synchronized subtitles (when speaking)
    if vt.show_subtitles and vt.speech_text and now < vt.speech_until:
        lines = _wrap_text(draw, vt.speech_text, f_speech, W - 108, max_lines=3)
        if lines:
            box_h = 34 + len(lines) * 32
            by2 = 950
            by1 = by2 - box_h
            draw.rounded_rectangle([32, by1, W - 32, by2], radius=18, fill=(10, 14, 24), outline=(56, 189, 248), width=2)
            if vt.speech_user:
                tag = f"@{vt.speech_user}"
                tw = int(draw.textlength(tag, font=f_badge)) + 20
                draw.rounded_rectangle([48, by1 - 12, 48 + tw, by1 + 12], radius=10, fill=(56, 189, 248))
                draw.text((58, by1 - 7), tag, font=f_badge, fill=(12, 16, 26))
            ty = by1 + 18
            for line in lines:
                lw = draw.textlength(line, font=f_speech)
                draw.text((W // 2 - lw / 2, ty), line, font=f_speech, fill=(250, 252, 255))
                ty += 32

    # 5. Compact Live Chat Feed (bottom-left)
    if vt.show_chat:
        bx1, by1, bx2, by2 = 18, 972, 454, 1188
        draw.rounded_rectangle([bx1, by1, bx2, by2], radius=16, fill=(12, 16, 28), outline=(72, 98, 146), width=2)
        hdr = "CHAT EN VIVO" if vt.lang == "es" else "LIVE CHAT"
        draw.text((bx1 + 14, by1 + 10), hdr, font=f_badge, fill=(56, 189, 248))
        y = by1 + 34
        items = list(vt.chat_feed)[:5]
        if not items:
            ph = "Saluda en el chat para hablar en vivo..." if vt.lang == "es" else "Say hi in chat to talk live..."
            draw.text((bx1 + 14, y + 10), ph, font=f_sub, fill=(168, 182, 208))
        else:
            for it in items:
                kind = it.get("kind", "chat")
                u = it.get("user", "viewer")[:13]
                txt = it.get("text", "")[:32]
                u_col = (56, 232, 212) if kind == "join" else ((250, 204, 21) if kind == "gift" else ((192, 132, 252) if kind == "follow" else (255, 196, 92)))
                u_str = f"@{u}: "
                draw.text((bx1 + 14, y), u_str, font=f_badge, fill=u_col)
                uw = int(draw.textlength(u_str, font=f_badge))
                draw.text((bx1 + 14 + uw, y - 1), txt, font=f_badge, fill=(240, 244, 255))
                y += 34

    # 6. Bottom CTA bar
    draw.rounded_rectangle([18, H - 70, W - 18, H - 22], radius=14, fill=(12, 16, 28), outline=(56, 189, 248), width=2)
    cta = (
        "ESCRIBE EN EL CHAT Y HABLA EN VIVO · TE SALUDO AL ENTRAR!"
        if vt.lang == "es"
        else "WRITE IN CHAT TO TALK LIVE · EVERY VIEWER GETS GREETED!"
    )
    draw.text((W // 2 - draw.textlength(cta, font=f_badge) / 2, H - 53), cta, font=f_badge, fill=(235, 244, 255))

    # 7. Optional floating gift HUD
    if gift_hud_mode != "hidden" and war_float_hud is not None:
        hw, hh = war_float_hud.size
        if gift_hud_pos == "top_left":
            gx, gy = 14, 102
        elif gift_hud_pos == "top_right":
            gx, gy = W - hw - 14, 102
        elif gift_hud_pos == "bottom_left":
            gx, gy = 14, H - hh - 84
        else:
            gx, gy = W - hw - 14, H - hh - 84
        canvas.paste(war_float_hud, (gx, gy), war_float_hud)

    return canvas
