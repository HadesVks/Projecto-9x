#!/usr/bin/env python3
"""
war_sfx.py — Procedural 44.1kHz Stereo Military & War Sound Effects Synthesizer
for Projecto 9x 3D War Lives.

Generates crisp, punchy WAV SFX once into dance_party/assets/sfx/ (cached on disk)
for zero-latency polyphonic mixing in both LiveAudioMixer (live TikTok streams) and
offline MP4 demo rendering.
"""
import math
import os
import wave
from pathlib import Path
import numpy as np

SR = 44100
BASE_DIR = Path(__file__).resolve().parent
SFX_DIR = BASE_DIR / "assets" / "sfx"

SFX_NAMES = (
    "cannon",
    "laser",
    "missile",
    "explosion",
    "nuke_siren",
    "nuke_boom",
    "clash",
    "titan",
    "victory",
    "ring_out",
    "nova_blast",
    "shield_up",
    "like_boost",
    "member_join",
    "heli_deploy",
    "countdown_tick",
    "combo_chime",
    "alarm_comeback",
)


def _save_stereo_wav(path: Path, samples_f32: np.ndarray):
    arr = np.clip(samples_f32, -0.98, 0.98)
    pcm = (arr * 32767.0).astype(np.int16)
    if pcm.ndim == 1:
        stereo = np.column_stack([pcm, pcm]).ravel()
    else:
        stereo = pcm.ravel()
    tmp = str(path) + ".tmp"
    with wave.open(tmp, "wb") as wf:
        wf.setnchannels(2)
        wf.setsampwidth(2)
        wf.setframerate(SR)
        wf.writeframes(stereo.tobytes())
    os.replace(tmp, path)


def _lowpass(sig: np.ndarray, alpha: float) -> np.ndarray:
    """Simple fast vectorized smoothing filter using sliding average chunks."""
    win = max(2, int(round(1.0 / max(0.02, alpha))))
    if win <= 1 or len(sig) < win:
        return sig
    kernel = np.ones(win, dtype=np.float32) / float(win)
    return np.convolve(sig, kernel, mode="same").astype(np.float32)


def _synth_cannon() -> np.ndarray:
    dur = 0.28
    t = np.linspace(0, dur, int(SR * dur), endpoint=False, dtype=np.float32)
    rng = np.random.default_rng(101)
    freq = 48.0 + 145.0 * np.exp(-t * 36.0)
    phase = 2.0 * np.pi * np.cumsum(freq) / SR
    thump = np.sin(phase) * np.exp(-t * 16.0) * 0.72
    crack = _lowpass(rng.uniform(-1.0, 1.0, len(t)).astype(np.float32), 0.16) * np.exp(-t * 28.0) * 0.55
    return np.tanh((thump + crack) * 1.45) * 0.72


def _synth_laser() -> np.ndarray:
    dur = 0.20
    t = np.linspace(0, dur, int(SR * dur), endpoint=False, dtype=np.float32)
    freq = 1480.0 * np.exp(-t * 14.5) + 190.0
    phase = 2.0 * np.pi * np.cumsum(freq) / SR
    tone = (np.sin(phase) + 0.35 * np.sin(phase * 2.0)) * np.exp(-t * 14.0)
    return np.tanh(tone * 1.3) * 0.48


def _synth_missile() -> np.ndarray:
    dur = 0.42
    t = np.linspace(0, dur, int(SR * dur), endpoint=False, dtype=np.float32)
    rng = np.random.default_rng(202)
    noise = rng.uniform(-1.0, 1.0, len(t)).astype(np.float32)
    env = np.sin(np.minimum(1.0, t / 0.08) * (np.pi * 0.5)) * np.exp(-t * 4.8)
    whoosh = _lowpass(noise, 0.25) * env * 0.62
    whine = np.sin(2.0 * np.pi * (420.0 + 360.0 * t) * t) * env * 0.18
    return np.tanh((whoosh + whine) * 1.25) * 0.58


def _synth_explosion() -> np.ndarray:
    dur = 0.62
    t = np.linspace(0, dur, int(SR * dur), endpoint=False, dtype=np.float32)
    rng = np.random.default_rng(303)
    noise = rng.uniform(-1.0, 1.0, len(t)).astype(np.float32)
    sub_f = 34.0 + 82.0 * np.exp(-t * 14.0)
    sub_p = 2.0 * np.pi * np.cumsum(sub_f) / SR
    sub = np.sin(sub_p) * np.exp(-t * 6.5) * 0.78
    rumble = _lowpass(noise, 0.07) * np.exp(-t * 5.2) * 0.85
    debris = _lowpass(noise, 0.35) * np.exp(-t * 16.0) * 0.35
    return np.tanh((sub + rumble + debris) * 1.35) * 0.82


def _synth_nuke_siren() -> np.ndarray:
    dur = 0.92
    t = np.linspace(0, dur, int(SR * dur), endpoint=False, dtype=np.float32)
    freq = 620.0 + 260.0 * np.sin(2.0 * np.pi * 2.2 * t)
    phase = 2.0 * np.pi * np.cumsum(freq) / SR
    raw = np.sin(phase) + 0.35 * np.sin(phase * 3.0) * 0.3
    fade = np.minimum(1.0, t / 0.06) * np.minimum(1.0, (dur - t) / 0.12)
    return np.tanh(raw * 1.2) * fade * 0.56


def _synth_nuke_boom() -> np.ndarray:
    dur = 1.45
    t = np.linspace(0, dur, int(SR * dur), endpoint=False, dtype=np.float32)
    rng = np.random.default_rng(404)
    noise = rng.uniform(-1.0, 1.0, len(t)).astype(np.float32)
    sub_f = 26.0 + 68.0 * np.exp(-t * 6.5)
    sub_p = 2.0 * np.pi * np.cumsum(sub_f) / SR
    sub = np.sin(sub_p) * np.exp(-t * 2.6) * 0.92
    blast = _lowpass(noise, 0.05) * np.exp(-t * 2.2) * 1.05
    shock = _lowpass(noise, 0.28) * np.exp(-t * 12.0) * 0.50
    return np.tanh((sub + blast + shock) * 1.45) * 0.92


def _synth_clash() -> np.ndarray:
    dur = 0.24
    t = np.linspace(0, dur, int(SR * dur), endpoint=False, dtype=np.float32)
    rng = np.random.default_rng(505)
    # Metallic Beyblade clang (inharmonic steel partials + brief spark transient)
    clang = (
        np.sin(2.0 * np.pi * 1120.0 * t) * 0.45
        + np.sin(2.0 * np.pi * 1890.0 * t) * 0.38
        + np.sin(2.0 * np.pi * 2940.0 * t) * 0.25
        + np.sin(2.0 * np.pi * 4310.0 * t) * 0.16
    ) * np.exp(-t * 18.0)
    spark = rng.uniform(-1.0, 1.0, len(t)).astype(np.float32) * np.exp(-t * 48.0) * 0.35
    return np.tanh((clang + spark) * 1.3) * 0.56


def _synth_titan() -> np.ndarray:
    dur = 0.72
    t = np.linspace(0, dur, int(SR * dur), endpoint=False, dtype=np.float32)
    # Heavy hydraulic stomp + heroic low brass power-up chord
    stomp = np.sin(2.0 * np.pi * (42.0 + 80.0 * np.exp(-t * 22.0)) * t) * np.exp(-t * 10.0) * 0.72
    chord = (
        np.sin(2.0 * np.pi * 146.83 * t)
        + 0.75 * np.sin(2.0 * np.pi * 220.0 * t)
        + 0.55 * np.sin(2.0 * np.pi * 293.66 * t)
    ) * np.minimum(1.0, t / 0.08) * np.exp(-t * 3.2) * 0.32
    return np.tanh((stomp + chord) * 1.25) * 0.78


def _synth_victory() -> np.ndarray:
    dur = 1.15
    t = np.linspace(0, dur, int(SR * dur), endpoint=False, dtype=np.float32)
    out = np.zeros_like(t)
    notes = [(0.00, 0.18, 523.25), (0.16, 0.18, 659.25), (0.32, 0.18, 783.99), (0.48, 0.65, 1046.50)]
    for t0, nd, f0 in notes:
        m = (t >= t0) & (t < t0 + nd)
        lt = t[m] - t0
        env = np.minimum(1.0, lt / 0.02) * np.exp(-lt * (2.6 if nd > 0.3 else 6.0))
        sig = (np.sin(2.0 * np.pi * f0 * lt) + 0.45 * np.sin(2.0 * np.pi * f0 * 2.0 * lt) + 0.25 * np.sin(2.0 * np.pi * f0 * 0.5 * lt)) * env
        out[m] += sig * 0.42
    return np.tanh(out * 1.2) * 0.76


def _synth_ring_out() -> np.ndarray:
    return np.concatenate([_synth_clash(), _synth_explosion()[: int(SR * 0.45)]]) * 0.85


def _synth_nova_blast() -> np.ndarray:
    return np.tanh((_synth_explosion() * 0.8 + np.pad(_synth_laser(), (0, max(0, int(SR * 0.62) - int(SR * 0.20))))) * 1.2) * 0.85


def _synth_shield_up() -> np.ndarray:
    dur = 0.55
    t = np.linspace(0, dur, int(SR * dur), endpoint=False, dtype=np.float32)
    f = 380.0 + 520.0 * (1.0 - np.exp(-t * 6.0))
    ph = 2.0 * np.pi * np.cumsum(f) / SR
    env = np.minimum(1.0, t / 0.04) * np.exp(-t * 4.8)
    return np.tanh((np.sin(ph) + 0.4 * np.sin(ph * 1.5)) * env) * 0.65


def _synth_like_boost() -> np.ndarray:
    dur = 0.32
    t = np.linspace(0, dur, int(SR * dur), endpoint=False, dtype=np.float32)
    out = np.zeros_like(t)
    for t0, f0 in ((0.0, 523.25), (0.06, 783.99), (0.12, 1046.5)):
        m = t >= t0
        lt = t[m] - t0
        out[m] += np.sin(2.0 * np.pi * f0 * lt) * np.exp(-lt * 14.0) * 0.42
    return np.tanh(out * 1.15) * 0.72


def _synth_member_join() -> np.ndarray:
    dur = 0.42
    t = np.linspace(0, dur, int(SR * dur), endpoint=False, dtype=np.float32)
    out = np.zeros_like(t)
    for t0, f0 in ((0.0, 659.25), (0.09, 987.77)):
        m = t >= t0
        lt = t[m] - t0
        out[m] += np.sin(2.0 * np.pi * f0 * lt) * np.exp(-lt * 10.0) * 0.38
    return out * 0.72


def _synth_heli_deploy() -> np.ndarray:
    dur = 0.85
    t = np.linspace(0, dur, int(SR * dur), endpoint=False, dtype=np.float32)
    rng = np.random.default_rng(707)
    rotor = 0.55 + 0.45 * np.sin(2.0 * np.pi * 15.0 * t)
    noise = _lowpass(rng.uniform(-1.0, 1.0, len(t)).astype(np.float32), 0.14)
    env = np.minimum(1.0, t / 0.12) * np.minimum(1.0, (dur - t) / 0.18)
    return np.tanh(noise * rotor * env * 1.4) * 0.70


def _synth_bey_launch() -> np.ndarray:
    """Metallic ripcord zip + rising high-RPM gyro turbine spin ('LET IT RIP!')."""
    dur = 0.58
    t = np.linspace(0, dur, int(SR * dur), endpoint=False, dtype=np.float32)
    rng = np.random.default_rng(808)
    # Ripcord gear teeth click-zip (28 Hz -> 145 Hz) + rising metallic gyro whine (420 -> 1680 Hz)
    zip_phase = 2.0 * np.pi * (38.0 * t + 110.0 * (t ** 2))
    teeth = np.sin(zip_phase) * (0.5 + 0.5 * np.sin(zip_phase * 3.0))
    whine_phase = 2.0 * np.pi * (440.0 * t + 1120.0 * (t ** 1.6))
    whine = np.sin(whine_phase) * 0.42 + np.sin(whine_phase * 2.01) * 0.22
    air = _lowpass(rng.uniform(-1.0, 1.0, len(t)).astype(np.float32), 0.34) * np.exp(-t * 5.5) * 0.35
    env = np.minimum(1.0, t / 0.025) * np.exp(-np.maximum(0.0, t - 0.14) * 4.2)
    ring = np.sin(2.0 * np.pi * 2480.0 * t) * np.exp(-t * 9.0) * 0.24
    return np.tanh((teeth * 0.52 + whine + air + ring) * env * 1.35) * 0.80


def _synth_x_dash() -> np.ndarray:
    """High-speed Xtreme Gear Rail lock-on grind + supersonic plasma whoosh."""
    dur = 0.52
    t = np.linspace(0, dur, int(SR * dur), endpoint=False, dtype=np.float32)
    rng = np.random.default_rng(809)
    rail_f = 620.0 + 980.0 * (t / dur)
    gear = np.sin(2.0 * np.pi * rail_f * t) * (0.6 + 0.4 * np.sin(2.0 * np.pi * 64.0 * t))
    whoosh = _lowpass(rng.uniform(-1.0, 1.0, len(t)).astype(np.float32), 0.28) * np.sin(np.pi * (t / dur))
    env = np.minimum(1.0, t / 0.02) * np.exp(-np.maximum(0.0, t - 0.16) * 4.8)
    return np.tanh((gear * 0.58 + whoosh * 0.72) * env * 1.35) * 0.82


def _synth_burst_finish() -> np.ndarray:
    """Explosive Beyblade Burst Finish: heavy sub impact + spring-lock pop + 3-part metallic scatter!"""
    dur = 0.78
    t = np.linspace(0, dur, int(SR * dur), endpoint=False, dtype=np.float32)
    rng = np.random.default_rng(810)
    # Sub-bass kinetic impact punch
    sub = np.sin(2.0 * np.pi * (145.0 * np.exp(-t * 11.0) + 42.0) * t) * np.exp(-t * 5.5) * 0.85
    # Metallic blade/ratchet/bit shatter chimes at staggered micro-impacts
    metal = np.zeros_like(t)
    for t0, f1, f2 in ((0.0, 1820.0, 2940.0), (0.055, 2240.0, 3580.0), (0.12, 1560.0, 2680.0)):
        m = t >= t0
        lt = t[m] - t0
        metal[m] += (np.sin(2.0 * np.pi * f1 * lt) + 0.65 * np.sin(2.0 * np.pi * f2 * lt)) * np.exp(-lt * 13.0) * 0.42
    crunch = _lowpass(rng.uniform(-1.0, 1.0, len(t)).astype(np.float32), 0.36) * np.exp(-t * 8.5) * 0.65
    return np.tanh((sub + metal + crunch) * 1.45) * 0.90


def _synth_countdown_tick() -> np.ndarray:
    """Crisp tactical sonar-clock pulse for final 5..1s of Open-Loop countdown."""
    dur = 0.14
    t = np.linspace(0, dur, int(SR * dur), endpoint=False, dtype=np.float32)
    tone = (np.sin(2.0 * np.pi * 1320.0 * t) * 0.65 + np.sin(2.0 * np.pi * 2640.0 * t) * 0.25)
    env = np.minimum(1.0, t / 0.008) * np.exp(-t * 28.0)
    return np.tanh(tone * env * 1.25) * 0.68


def _synth_combo_chime() -> np.ndarray:
    """Bright golden 3-note rising chime for Variable Crit Drops and streaks."""
    dur = 0.42
    t = np.linspace(0, dur, int(SR * dur), endpoint=False, dtype=np.float32)
    out = np.zeros_like(t)
    for t0, f0 in ((0.0, 880.0), (0.07, 1174.66), (0.14, 1760.0)):
        m = t >= t0
        lt = t[m] - t0
        out[m] += (np.sin(2.0 * np.pi * f0 * lt) + 0.32 * np.sin(2.0 * np.pi * f0 * 2.0 * lt)) * np.exp(-lt * 11.0) * 0.42
    return np.tanh(out * 1.2) * 0.78


def _synth_alarm_comeback() -> np.ndarray:
    """Two-pulse tactical Red Alert horn for bunker destruction & comeback surges."""
    dur = 0.62
    t = np.linspace(0, dur, int(SR * dur), endpoint=False, dtype=np.float32)
    out = np.zeros_like(t)
    for t0 in (0.0, 0.30):
        m = (t >= t0) & (t < t0 + 0.24)
        lt = t[m] - t0
        f = 540.0 + 180.0 * (lt / 0.24)
        ph = 2.0 * np.pi * np.cumsum(f) / SR
        env = np.minimum(1.0, lt / 0.02) * np.minimum(1.0, (0.24 - lt) / 0.04)
        out[m] += (np.sin(ph) + 0.35 * np.sin(ph * 2.0)) * env * 0.55
    return np.tanh(out * 1.25) * 0.76


SYNTH_MAP = {
    "cannon": _synth_cannon,
    "laser": _synth_laser,
    "missile": _synth_missile,
    "explosion": _synth_explosion,
    "nuke_siren": _synth_nuke_siren,
    "nuke_boom": _synth_nuke_boom,
    "clash": _synth_clash,
    "titan": _synth_titan,
    "victory": _synth_victory,
    "ring_out": _synth_ring_out,
    "nova_blast": _synth_nova_blast,
    "shield_up": _synth_shield_up,
    "like_boost": _synth_like_boost,
    "member_join": _synth_member_join,
    "heli_deploy": _synth_heli_deploy,
    "bey_launch": _synth_bey_launch,
    "x_dash": _synth_x_dash,
    "burst_finish": _synth_burst_finish,
    "countdown_tick": _synth_countdown_tick,
    "combo_chime": _synth_combo_chime,
    "alarm_comeback": _synth_alarm_comeback,
}


def list_sfx_variants(name: str) -> list:
    """Returns all cached WAV variant paths for a given cue (e.g. cannon.wav, cannon_1.wav, cannon_2.wav)."""
    out = []
    base = SFX_DIR / f"{name}.wav"
    if base.exists() and base.stat().st_size >= 1000:
        out.append(base)
    for idx in range(1, 5):
        vp = SFX_DIR / f"{name}_{idx}.wav"
        if vp.exists() and vp.stat().st_size >= 1000:
            out.append(vp)
        else:
            break
    return out


def ensure_war_sfx_assets() -> dict:
    """Ensures all military SFX WAVs exist on disk (preserving studio-mastered assets) and returns {name: Path}."""
    SFX_DIR.mkdir(parents=True, exist_ok=True)
    paths = {}
    for name, fn in SYNTH_MAP.items():
        p = SFX_DIR / f"{name}.wav"
        if not p.exists() or p.stat().st_size < 1000:
            _save_stereo_wav(p, fn())
        paths[name] = p
    return paths


def mix_sfx_timeline_to_wav(events, total_sec: float, out_wav_path: str):
    """Offline mixes [(time_sec, sfx_name, gain), ...] with multi-variant stereo randomization for demo MP4s."""
    paths = ensure_war_sfx_assets()
    banks = {}
    for name, base_p in paths.items():
        vpaths = list_sfx_variants(name) or [base_p]
        vbufs = []
        for p in vpaths:
            with wave.open(str(p), "rb") as wf:
                raw = np.frombuffer(wf.readframes(wf.getnframes()), dtype=np.int16).astype(np.float32) / 32767.0
                vbufs.append(raw.reshape(-1, 2))
        banks[name] = vbufs

    total_samples = max(SR, int(math.ceil(total_sec * SR)))
    mix = np.zeros((total_samples, 2), dtype=np.float32)
    rng = np.random.default_rng(909)
    last_var = {}
    for ev_t, name, gain in events:
        vlist = banks.get(name)
        if not vlist:
            continue
        if len(vlist) == 1:
            buf = vlist[0]
        else:
            prev = last_var.get(name, -1)
            idx = int(rng.integers(0, len(vlist)))
            if idx == prev:
                idx = (idx + 1) % len(vlist)
            last_var[name] = idx
            buf = vlist[idx]
        i0 = int(round(ev_t * SR))
        if i0 < 0 or i0 >= total_samples:
            continue
        i1 = min(total_samples, i0 + len(buf))
        pan = float(rng.uniform(-0.16, 0.16)) if name in ("cannon", "explosion", "laser", "missile", "clash", "like_boost", "bey_launch", "x_dash", "burst_finish") else 0.0
        g = float(gain)
        mix[i0:i1, 0] += buf[: (i1 - i0), 0] * (g * (1.0 - pan * 0.5))
        mix[i0:i1, 1] += buf[: (i1 - i0), 1] * (g * (1.0 + pan * 0.5))

    # Smooth soft limiting (preserves transient punch with zero digital clipping)
    mix = np.tanh(mix * 1.12) * 0.92
    _save_stereo_wav(Path(out_wav_path), mix)
    return out_wav_path


if __name__ == "__main__":
    res = ensure_war_sfx_assets()
    print("WAR_SFX_READY", len(res))
