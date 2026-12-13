#!/usr/bin/env python3
"""
dance_worker.py — Real-time High-FPS 3D Interactive Dance Party Stream Generator for Projecto 9x.
Reads JSONL events from stdin (TikTok Live viewers, member, chat, like, gift, ticker) and
outputs smooth 24 FPS 720x1280 rgb24 rawvideo frames to stdout for FFmpeg (h264_vaapi / libx264).
"""
import argparse
import collections
import gc
import json
import math
import os
import pickle
import random
import signal
import sys
import threading
import time
import wave
from pathlib import Path
import numpy as np
from PIL import Image, ImageDraw, ImageFont, ImageFilter

import war_engine
import war_sfx
import goku_host
import vtuber_flow

BASE_DIR = Path(__file__).resolve().parent
ASSETS_DIR = BASE_DIR / "assets"
SPRITES_DIR = ASSETS_DIR / "sprites"
GIFTS_DIR = ASSETS_DIR / "gifts"
STAGE_CACHE_DIR = ASSETS_DIR / "cache"
MUSIC_DIR = BASE_DIR / "music"

W, H = 720, 1280
HD_W, HD_H = 1080, 1920
BPM = 128.0
BEAT_SEC = 60.0 / BPM
MAX_RING_SLOTS = 15  # 15 ring + 2 center + 1 DJ = 18 max on screen
VALID_STYLES = ("faction_war", "arena_royale", "king_duel", "spinner_clash", "club_plaza", "goku_live", "vtuber_flow")
STYLE_ALIASES = {
    "boss_raid": "arena_royale",
    "team_battle": "faction_war",
    "base_war": "faction_war",
    "war": "faction_war",
    "vip_race": "spinner_clash",
    "goku": "goku_live",
    "goku_chat": "goku_live",
    "vtuber": "vtuber_flow",
    "flow": "vtuber_flow",
}


def normalize_style(raw_style):
    s = str(raw_style or "").strip().lower()
    s = STYLE_ALIASES.get(s, s)
    return s if s in VALID_STYLES else "faction_war"

FONT_BLACK = "/usr/share/fonts/truetype/montserrat/Montserrat-Black.ttf"
FONT_EXTRABOLD = "/usr/share/fonts/truetype/montserrat/Montserrat-ExtraBold.ttf"
FONT_BOLD = "/usr/share/fonts/truetype/montserrat/Montserrat-Bold.ttf"
FONT_SEMIBOLD = "/usr/share/fonts/truetype/montserrat/Montserrat-SemiBold.ttf"
FALLBACK_BOLD = "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf"


def load_font(path, size):
    for p in (path, FALLBACK_BOLD):
        if os.path.exists(p):
            try:
                return ImageFont.truetype(p, size)
            except Exception:
                pass
    return ImageFont.load_default()


LANG_PACK = {
    "en": {
        "jumbotron": "VIP STAGE LIVE",
        "vip_focus": "VIP FOCUS",
        "cam_live": "LIVE CAM",
        "king_lbl": "KING:",
        "dj_lbl": "DJ:",
        "cta_list": [
            "Interactive 3D Stage Live!",
            "VIP Spotlight & Stage Effects!",
            "Live 3D Character Show!",
            "Stage Energy Meter Active!",
        ],
        "hype_label": "STAGE ENERGY",
        "hype_cta": "LIVE SHOW OVERDRIVE!",
        "fever_banner": "FEVER STAGE 2X  •  MAX FX!",
        "auto_cues": [
            ("vip", "THRONE SPOTLIGHT", "Featuring {king} on center stage!"),
            ("floor", "DANCE FLOOR CAM", "Welcome to the 3D Dance Stage!"),
            ("dj", "DJ BOOTH LIVE", "Now playing with DJ {dj}!"),
            ("floor2", "VIP SPOTLIGHT", "Fireworks + Dynamic Stage Zoom!"),
        ],
        "gifts": [
            {"key": "rose", "num": "1", "coins": "1", "title": "STAGE ENTRY", "sub": "join the floor", "file": "gift_rose.png", "top": (190, 24, 93), "bot": (49, 12, 38), "border": (251, 113, 133), "glow": (244, 63, 94)},
            {"key": "finger_heart", "num": "2", "coins": "5", "title": "GOLD STYLE", "sub": "sparkle + crown", "file": "gift_finger_heart.png", "top": (217, 119, 6), "bot": (54, 24, 10), "border": (253, 224, 71), "glow": (250, 204, 21)},
            {"key": "headphones", "num": "3", "coins": "20", "title": "DJ BOOTH", "sub": "deck takeover", "file": "gift_headphones.png", "top": (124, 58, 237), "bot": (32, 16, 68), "border": (196, 181, 253), "glow": (168, 85, 247)},
            {"key": "doughnut", "num": "4", "coins": "30", "title": "VIP ZONE", "sub": "fireworks + zoom", "file": "gift_doughnut.png", "top": (14, 116, 144), "bot": (15, 28, 56), "border": (103, 232, 249), "glow": (34, 211, 238)},
            {"key": "hand_hearts", "num": "5", "coins": "100", "title": "CENTER STAR", "sub": "main spotlight", "file": "gift_hand_hearts.png", "top": (225, 29, 72), "bot": (62, 12, 34), "border": (250, 204, 21), "glow": (250, 204, 21)},
        ],
        "battle_gifts": [
            {"key": "rose", "num": "1", "coins": "1", "title": "LASER +REV", "sub": "blaster boost", "file": "gift_rose.png", "top": (190, 24, 93), "bot": (49, 12, 38), "border": (251, 113, 133), "glow": (244, 63, 94)},
            {"key": "finger_heart", "num": "2", "coins": "5", "title": "GOLD SHIELD", "sub": "heal + 1.4x", "file": "gift_finger_heart.png", "top": (217, 119, 6), "bot": (54, 24, 10), "border": (253, 224, 71), "glow": (250, 204, 21)},
            {"key": "headphones", "num": "3", "coins": "20", "title": "SHOCKWAVE", "sub": "aoe lightning", "file": "gift_headphones.png", "top": (124, 58, 237), "bot": (32, 16, 68), "border": (196, 181, 253), "glow": (168, 85, 247)},
            {"key": "doughnut", "num": "4", "coins": "30", "title": "2X TITAN", "sub": "giant + 600hp", "file": "gift_doughnut.png", "top": (14, 116, 144), "bot": (15, 28, 56), "border": (103, 232, 249), "glow": (34, 211, 238)},
            {"key": "hand_hearts", "num": "5", "coins": "100", "title": "METEOR GOD", "sub": "wipe + 2.2x", "file": "gift_hand_hearts.png", "top": (225, 29, 72), "bot": (62, 12, 34), "border": (250, 204, 21), "glow": (250, 204, 21)},
        ],
        "msg_king": "TOOK THE SPOTLIGHT from {old} on Center Stage!",
        "msg_dj": "Replaced {old} at the DJ Booth decks!",
        "msg_vip": "Triggered Fireworks + Gold Outfit on the floor!",
        "msg_gold": "Upgraded to VIP Gold Glow + Crown!",
        "msg_join": "Joined the live 3D dance party!",
        "msg_follow": "NEW CHALLENGER entered the live arena!",
        "msg_shield": "SHIELD ACTIVE! Send >{coins} to dethrone {king}!",
        "msg_boost_laser": "Activated LASER BLASTER + Full Revive!",
        "msg_boost_shield": "Activated GOLDEN SHIELD + Full Heal!",
        "msg_boost_storm": "Unleashed LIGHTNING STORM across rivals!",
        "msg_boost_titan": "Transformed into GIANT 2X TITAN (600 HP)!",
        "msg_boost_meteor": "Summoned METEOR RAIN + GOD TITAN 2.2X!",
        "goal_lbl": "GOAL",
        "whales_empty": "TOP VIP: Waiting for 1st Boost!",
        "battle_royale_lbl": "ARENA ROYALE • RD #{rnd}",
        "king_duel_lbl": "KING DUEL • {king} (STREAK {stk})",
        "spinner_lbl": "SPINNER CLASH • RD #{rnd}",
        "alive_lbl": "ALIVE: {n}",
        "champ_lbl": "TOP:",
    },
    "es": {
        "jumbotron": "ESCENARIO 3D VIVO",
        "vip_focus": "ENFOQUE VIP",
        "cam_live": "CAMARA VIVO",
        "king_lbl": "REY:",
        "dj_lbl": "DJ:",
        "cta_list": [
            "Escenario de Batalla 3D en Vivo!",
            "Likes y Regalos dan Poderes al Instante!",
            "Show PvP Automatico entre Usuarios!",
            "Energia de Arena al Maximo!",
        ],
        "hype_label": "ENERGIA PISTA",
        "hype_cta": "PODER ACTIVO!",
        "fever_banner": "MODO FIEBRE 2X  •  LLUVIA DE PODER!",
        "auto_cues": [
            ("vip", "CENTRO DEL SHOW", "Presentando a {king} en escena!"),
            ("floor", "CAMARA EN ARENA", "Batalla continua entre usuarios del live!"),
            ("dj", "CABINA DJ VIVO", "En consola ahora: DJ {dj}!"),
            ("floor2", "ZONA VIP", "Boosts de Likes + Regalos Activos!"),
        ],
        "gifts": [
            {"key": "rose", "num": "1", "coins": "1", "title": "ENTRA PISTA", "sub": "personaje 3D", "file": "gift_rose.png", "top": (190, 24, 93), "bot": (49, 12, 38), "border": (251, 113, 133), "glow": (244, 63, 94)},
            {"key": "finger_heart", "num": "2", "coins": "5", "title": "TRAJE ORO", "sub": "brillo + corona", "file": "gift_finger_heart.png", "top": (217, 119, 6), "bot": (54, 24, 10), "border": (253, 224, 71), "glow": (250, 204, 21)},
            {"key": "headphones", "num": "3", "coins": "20", "title": "CABINA DJ", "sub": "toma la consola", "file": "gift_headphones.png", "top": (124, 58, 237), "bot": (32, 16, 68), "border": (196, 181, 253), "glow": (168, 85, 247)},
            {"key": "doughnut", "num": "4", "coins": "30", "title": "FRENTE VIP", "sub": "fuegos + zoom", "file": "gift_doughnut.png", "top": (14, 116, 144), "bot": (15, 28, 56), "border": (103, 232, 249), "glow": (34, 211, 238)},
            {"key": "hand_hearts", "num": "5", "coins": "100", "title": "ESTRELLA #1", "sub": "tarima central", "file": "gift_hand_hearts.png", "top": (225, 29, 72), "bot": (62, 12, 34), "border": (250, 204, 21), "glow": (250, 204, 21)},
        ],
        "battle_gifts": [
            {"key": "rose", "num": "1", "coins": "1", "title": "ARMA LASER", "sub": "revive + atk", "file": "gift_rose.png", "top": (190, 24, 93), "bot": (49, 12, 38), "border": (251, 113, 133), "glow": (244, 63, 94)},
            {"key": "finger_heart", "num": "2", "coins": "5", "title": "ESCUDO ORO", "sub": "cura + 1.4x", "file": "gift_finger_heart.png", "top": (217, 119, 6), "bot": (54, 24, 10), "border": (253, 224, 71), "glow": (250, 204, 21)},
            {"key": "headphones", "num": "3", "coins": "20", "title": "TORMENTA", "sub": "rayo en area", "file": "gift_headphones.png", "top": (124, 58, 237), "bot": (32, 16, 68), "border": (196, 181, 253), "glow": (168, 85, 247)},
            {"key": "doughnut", "num": "4", "coins": "30", "title": "TITAN 2X", "sub": "gigante 600hp", "file": "gift_doughnut.png", "top": (14, 116, 144), "bot": (15, 28, 56), "border": (103, 232, 249), "glow": (34, 211, 238)},
            {"key": "hand_hearts", "num": "5", "coins": "100", "title": "METEORO", "sub": "modo dios 2.2x", "file": "gift_hand_hearts.png", "top": (225, 29, 72), "bot": (62, 12, 34), "border": (250, 204, 21), "glow": (250, 204, 21)},
        ],
        "msg_king": "DESTRONO a {old} y tomo el Trono Central!",
        "msg_dj": "Saco a {old} de la consola y tomo control del DJ!",
        "msg_vip": "Activo Fuegos Artificiales + Traje Dorado en pista!",
        "msg_gold": "Subio a Traje Dorado VIP + Corona!",
        "msg_join": "Se unio a la pista de baile 3D!",
        "msg_follow": "NUEVO GUERRERO entro a la batalla del live!",
        "msg_shield": "ESCUDO ACTIVO! Envia >{coins} para destronar a {king}!",
        "msg_boost_laser": "Equipo ARMA LASER + Revive en combate!",
        "msg_boost_shield": "Activo ESCUDO DORADO + Curacion Total!",
        "msg_boost_storm": "Lanza TORMENTA ELECTRICA contra los rivales!",
        "msg_boost_titan": "Evoluciono a GIGANTE TITAN 2X (600 HP)!",
        "msg_boost_meteor": "Desato LLUVIA DE METEOROS + MODO DIOS 2.2X!",
        "goal_lbl": "META",
        "whales_empty": "TOP VIP: Esperando 1er Boost!",
        "battle_royale_lbl": "BATALLA CAMPAL • RD #{rnd}",
        "king_duel_lbl": "REY ARENA • {king} (RACHA {stk})",
        "spinner_lbl": "TROMPOS 3D • RD #{rnd}",
        "alive_lbl": "VIVOS: {n}",
        "champ_lbl": "LIDER:",
    },
}

MODERN_CATALOG = [
    ("spiderman_iron", "spiderman_iron.webp"),
    ("spiderman_4k", "spiderman_4k.webp"),
    ("batman_floss", "batman_floss.webp"),
    ("ironman_dance", "ironman_dance.webp"),
    ("goku_griddy", "goku_griddy.webp"),
    ("gojo_dance", "gojo_dance.webp"),
    ("itachi_dance", "itachi_dance.webp"),
    ("sonic_dance", "sonic_dance.webp"),
    ("freddy_dance", "freddy_dance.webp"),
    ("toothless_meme", "toothless_meme.webp"),
    ("miku_mmd", "miku_mmd.webp"),
    ("uishigure_hd", "uishigure_hd.webp"),
    ("maxwell_cat", "maxwell_cat.webp"),
]

ACCENT_COLORS = [
    (56, 189, 248),
    (244, 114, 182),
    (168, 85, 247),
    (34, 211, 238),
    (45, 212, 191),
    (163, 230, 53),
    (250, 204, 21),
    (96, 165, 250),
    (251, 146, 60),
    (248, 113, 113),
]

AMBIENT_BOT_HANDLES = [
    "@alex_vibes", "@chloe_nyc", "@tyler_gg", "@mia_la", "@jay_blaze",
    "@sophie_tt", "@mason_23", "@zoe_dance", "@noah_drip", "@maya_88",
    "@ethan_pro", "@logan_us", "@luna_vip", "@ryan_beat", "@aria_99",
]


def ensure_default_music():
    """Generates a seamless 16-bar 128 BPM instrumental club loop WAV if missing."""
    MUSIC_DIR.mkdir(parents=True, exist_ok=True)
    wav_path = MUSIC_DIR / "default_club_128bpm.wav"
    if wav_path.exists() and wav_path.stat().st_size > 100000:
        return wav_path

    sr = 44100
    beat_len = 60.0 / BPM
    duration = beat_len * 32.0
    n = int(round(sr * duration))
    t = np.linspace(0, duration, n, endpoint=False)
    audio = np.zeros(n, dtype=np.float32)

    beat_phase = (t % beat_len) / beat_len
    kick_env = np.exp(-beat_phase * 14.0)
    kick_freq = 52.0 + 110.0 * np.exp(-beat_phase * 28.0)
    audio += np.sin(2 * np.pi * kick_freq * (t % beat_len)) * kick_env * 0.52

    two_beat = (t % (beat_len * 2)) / (beat_len * 2)
    rng = np.random.default_rng(42)
    noise = rng.uniform(-1.0, 1.0, n).astype(np.float32)
    for hit in [0.375, 0.75, 0.875]:
        dt = (two_beat - hit) % 1.0
        snare_env = np.where(dt < 0.12, np.exp(-dt * 45.0), 0.0)
        audio += noise * snare_env * 0.20

    sixteenth = (t % (beat_len / 4.0)) / (beat_len / 4.0)
    audio += noise * np.exp(-sixteenth * 25.0) * 0.065

    notes = [110.0, 110.0, 130.81, 164.81, 87.31, 87.31, 130.81, 146.83]
    step_idx = (t / (beat_len / 2.0)).astype(int) % len(notes)
    freqs = np.array(notes, dtype=np.float32)[step_idx]
    step_phase = (t % (beat_len / 2.0)) / (beat_len / 2.0)
    audio += np.tanh(np.sin(2 * np.pi * freqs * t) * 2.2) * np.exp(-step_phase * 4.5) * 0.23
    audio += (np.sin(2 * np.pi * freqs * 2.0 * t) + 0.45 * np.sin(2 * np.pi * freqs * 3.0 * t)) * np.exp(-step_phase * 6.0) * 0.12

    fade_n = int(sr * 0.02)
    ramp = np.linspace(0.0, 1.0, fade_n, dtype=np.float32)
    audio[:fade_n] *= ramp
    audio[-fade_n:] *= ramp[::-1]

    audio = np.clip(audio * 0.82, -0.98, 0.98)
    pcm = (audio * 32767).astype(np.int16)
    stereo = np.column_stack([pcm, pcm]).ravel()

    tmp_wav = str(wav_path) + ".tmp"
    with wave.open(tmp_wav, "wb") as wf:
        wf.setnchannels(2)
        wf.setsampwidth(2)
        wf.setframerate(sr)
        wf.writeframes(stereo.tobytes())
    os.replace(tmp_wav, wav_path)
    return wav_path


def make_vertical_gradient_card(w, h, top_rgb, bot_rgb, radius):
    arr = np.zeros((h, w, 4), dtype=np.uint8)
    t = np.linspace(0.0, 1.0, h, dtype=np.float32)[:, None]
    for c in range(3):
        arr[..., c] = np.clip(top_rgb[c] * (1.0 - t) + bot_rgb[c] * t, 0, 255).astype(np.uint8)
    arr[..., 3] = 242
    grad = Image.fromarray(arr, mode="RGBA")
    mask = Image.new("L", (w, h), 0)
    ImageDraw.Draw(mask).rounded_rectangle([0, 0, w - 1, h - 1], radius=radius, fill=255)
    grad.putalpha(mask)
    return grad


def draw_crown_vector(d, cx, cy, scale=1.0, fill=(250, 204, 21, 255)):
    w = int(16 * scale)
    h = int(11 * scale)
    pts = [
        (cx - w, cy + h),
        (cx - w - int(3 * scale), cy - h),
        (cx - w // 2, cy - int(2 * scale)),
        (cx, cy - h - int(5 * scale)),
        (cx + w // 2, cy - int(2 * scale)),
        (cx + w + int(3 * scale), cy - h),
        (cx + w, cy + h),
    ]
    d.polygon(pts, fill=fill, outline=(255, 255, 255, 245))
    for px, py in [(cx - w - int(2 * scale), cy - h), (cx, cy - h - int(5 * scale)), (cx + w + int(2 * scale), cy - h)]:
        r = max(2, int(3.2 * scale))
        d.ellipse([px - r, py - r, px + r, py + r], fill=(255, 250, 200, 255))


def draw_star_vector(d, cx, cy, r_outer=10, fill=(250, 204, 21, 255)):
    pts = []
    r_inner = r_outer * 0.45
    for i in range(10):
        ang = -math.pi / 2 + i * (math.pi / 5)
        r = r_outer if i % 2 == 0 else r_inner
        pts.append((cx + math.cos(ang) * r, cy + math.sin(ang) * r))
    d.polygon(pts, fill=fill, outline=(255, 255, 255, 235))


def draw_eye_vector(d, cx, cy, scale=1.0, color=(255, 255, 255, 255)):
    ew = int(11 * scale)
    eh = int(6.5 * scale)
    d.arc([cx - ew, cy - eh, cx + ew, cy + eh], start=180, end=360, fill=color, width=max(2, int(2.4 * scale)))
    d.arc([cx - ew, cy - eh, cx + ew, cy + eh], start=0, end=180, fill=color, width=max(2, int(2.4 * scale)))
    ir = max(3, int(3.6 * scale))
    d.ellipse([cx - ir, cy - ir, cx + ir, cy + ir], fill=color)


def _render_courtyard_hd_phase(phase):
    """Generates one 1080x1920 vibrant neon club festival plaza phase."""
    yy, xx = np.mgrid[0:HD_H, 0:HD_W].astype(np.float32)
    cx, cy = HD_W / 2.0, 1215.0
    dx = (xx - cx) / 485.0
    dy = (yy - cy) / 390.0
    r_plaza = np.sqrt(dx ** 2 + dy ** 2)

    persp_scale = 1.0 + (1215.0 - yy) * 0.00036
    tx = (xx - cx) * persp_scale / 26.0
    ty = (yy - cy) * persp_scale / 19.0
    tile_grid = np.cos(tx * math.pi) * np.cos(ty * math.pi)
    mortar = (np.abs(tile_grid) < 0.11).astype(np.float32)
    tile_shimmer = (np.sin(tx * 1.4 + ty * 2.1 + phase * 0.6) * 0.5 + 0.5)

    # Rich dark obsidian-indigo club floor so neon sprites & spotlight colors pop hard
    stone_r = 46.0 - mortar * 14.0 + tile_shimmer * 18.0 - (r_plaza ** 1.2) * 14.0
    stone_g = 36.0 - mortar * 12.0 + tile_shimmer * 14.0 - (r_plaza ** 1.2) * 12.0
    stone_b = 78.0 - mortar * 18.0 + tile_shimmer * 24.0 - (r_plaza ** 1.2) * 18.0

    inner_ring = np.exp(-((r_plaza - 0.39) * 32.0) ** 2)
    mid_ring = np.exp(-((r_plaza - 0.72) * 34.0) ** 2)
    outer_curb = np.exp(-((r_plaza - 1.01) * 24.0) ** 2)
    center_spot = np.exp(-(r_plaza / 0.38) ** 2)

    grass_r = 16.0 + (1.0 - yy / HD_H) * 18.0 + tile_shimmer * 4.0
    grass_g = 24.0 + (1.0 - yy / HD_H) * 28.0 + tile_shimmer * 6.0
    grass_b = 46.0 + (1.0 - yy / HD_H) * 36.0 + tile_shimmer * 8.0
    plaza_mask = np.clip((1.02 - r_plaza) / 0.025, 0.0, 1.0)

    pulse_cols = [(250, 204, 21), (244, 63, 94), (0, 242, 254), (168, 85, 247)]
    p_col = pulse_cols[(phase // 2) % len(pulse_cols)]
    p_col2 = pulse_cols[((phase // 2) + 2) % len(pulse_cols)]
    beat_pulse = 0.65 + 0.35 * math.sin(phase * math.pi / 2.0)

    sr = stone_r + center_spot * 46.0 + inner_ring * (p_col2[0] * 0.45) * beat_pulse + mid_ring * (p_col[0] * 0.42) + outer_curb * 110.0
    sg = stone_g + center_spot * 34.0 + inner_ring * (p_col2[1] * 0.45) * beat_pulse + mid_ring * (p_col[1] * 0.42) + outer_curb * 75.0
    sb = stone_b + center_spot * 68.0 + inner_ring * (p_col2[2] * 0.45) * beat_pulse + mid_ring * (p_col[2] * 0.42) + outer_curb * 150.0

    rgb = np.zeros((HD_H, HD_W, 3), dtype=np.float32)
    rgb[..., 0] = sr * plaza_mask + grass_r * (1.0 - plaza_mask)
    rgb[..., 1] = sg * plaza_mask + grass_g * (1.0 - plaza_mask)
    rgb[..., 2] = sb * plaza_mask + grass_b * (1.0 - plaza_mask)

    img = Image.fromarray(np.clip(rgb, 0, 255).astype(np.uint8), mode="RGB").convert("RGBA")

    ss = 2
    props = Image.new("RGBA", (HD_W * ss, HD_H * ss), (0, 0, 0, 0))
    pd = ImageDraw.Draw(props, "RGBA")

    # Flanking glowing club palms / festival pillars
    trees = [
        (95, 360, 110), (225, 295, 92), (65, 535, 100),
        (985, 350, 112), (855, 295, 92), (1015, 535, 100),
    ]
    for tx_p, ty_p, tr in trees:
        pd.ellipse([(tx_p - tr) * ss, (ty_p + tr * 0.55) * ss, (tx_p + tr) * ss, (ty_p + tr * 1.05) * ss], fill=(8, 10, 22, 120))
        pd.rounded_rectangle([(tx_p - 14) * ss, ty_p * ss, (tx_p + 14) * ss, (ty_p + tr * 0.78) * ss], radius=8 * ss, fill=(58, 36, 48, 255))
        pd.ellipse([(tx_p - tr) * ss, (ty_p - tr * 0.85) * ss, (tx_p + tr) * ss, (ty_p + tr * 0.45) * ss], fill=(24, 58, 86, 255))
        pd.ellipse([(tx_p - tr * 0.82) * ss, (ty_p - tr * 1.05) * ss, (tx_p + tr * 0.75) * ss, (ty_p + tr * 0.15) * ss], fill=(34, 88, 112, 255))
        for lx_o, ly_o, lcol in [(-tr * 0.4, -tr * 0.3, (250, 204, 21)), (tr * 0.35, -tr * 0.45, (244, 63, 94)), (0, -tr * 0.7, (0, 242, 254))]:
            lx = int((tx_p + lx_o) * ss)
            ly = int((ty_p + ly_o) * ss)
            pd.ellipse([lx - 7 * ss, ly - 7 * ss, lx + 7 * ss, ly + 7 * ss], fill=(*lcol, 245))

    # Red & Gold VIP Carpet to Center Throne
    c_pts = [
        ((HD_W // 2 - 66) * ss, 520 * ss),
        ((HD_W // 2 + 66) * ss, 520 * ss),
        ((HD_W // 2 + 96) * ss, 830 * ss),
        ((HD_W // 2 - 96) * ss, 830 * ss),
    ]
    pd.polygon([(p[0] + 10, p[1] + 12) for p in c_pts], fill=(8, 10, 18, 145))
    pd.polygon(c_pts, fill=(190, 24, 64, 255))
    pd.line([c_pts[0], c_pts[3]], fill=(250, 204, 21, 255), width=6 * ss)
    pd.line([c_pts[1], c_pts[2]], fill=(250, 204, 21, 255), width=6 * ss)

    for step_y in [585, 685, 785]:
        t_r = (step_y - 520) / (830 - 520)
        half_w = int(76 + 32 * t_r)
        for side in [-1, 1]:
            sx = (HD_W // 2 + side * half_w) * ss
            sy = step_y * ss
            pd.ellipse([sx - 10 * ss, sy - 5 * ss, sx + 10 * ss, sy + 5 * ss], fill=(180, 130, 20, 255))
            pd.line([(sx, sy), (sx, sy - 26 * ss)], fill=(250, 204, 21, 255), width=6 * ss)
            pd.ellipse([sx - 7 * ss, sy - 33 * ss, sx + 7 * ss, sy - 19 * ss], fill=(254, 240, 138, 255))

    # DJ Booth + Glowing Subwoofers
    dj_cx, dj_cy = (HD_W // 2 + 340) * ss, 615 * ss
    for sp_side in [-1, 1]:
        sx0 = dj_cx + sp_side * 96 * ss - 22 * ss
        sy0 = dj_cy - 54 * ss
        pd.rounded_rectangle([sx0, sy0, sx0 + 44 * ss, sy0 + 78 * ss], radius=8 * ss, fill=(24, 24, 38, 255), outline=(168, 85, 247, 230), width=2 * ss)
        woofer_r = (13 if phase % 2 == 0 else 15) * ss
        pd.ellipse([sx0 + 22 * ss - woofer_r, sy0 + 50 * ss - woofer_r, sx0 + 22 * ss + woofer_r, sy0 + 50 * ss + woofer_r], fill=(45, 45, 68, 255), outline=(56, 189, 248, 255), width=2 * ss)
        pd.ellipse([sx0 + 13 * ss, sy0 + 12 * ss, sx0 + 31 * ss, sy0 + 30 * ss], fill=(45, 45, 68, 255), outline=(244, 114, 182, 255), width=2 * ss)

    pd.ellipse([dj_cx - 88 * ss, dj_cy - 28 * ss, dj_cx + 88 * ss, dj_cy + 34 * ss], fill=(24, 18, 46, 235), outline=(192, 132, 252, 255), width=4 * ss)
    pd.rounded_rectangle([dj_cx - 68 * ss, dj_cy + 4 * ss, dj_cx + 68 * ss, dj_cy + 40 * ss], radius=10 * ss, fill=(15, 23, 42, 250), outline=(56, 189, 248, 255), width=3 * ss)
    for vx in [dj_cx - 38 * ss, dj_cx + 38 * ss]:
        pd.ellipse([vx - 14 * ss, dj_cy + 10 * ss, vx + 14 * ss, dj_cy + 34 * ss], fill=(30, 41, 59, 255), outline=(250, 204, 21, 240), width=2 * ss)
        pd.ellipse([vx - 4 * ss, dj_cy + 19 * ss, vx + 4 * ss, dj_cy + 25 * ss], fill=(244, 63, 94, 255))

    # Dynamic multi-beam laser sweep cones baked cleanly per phase
    spot_layer = Image.new("RGBA", (HD_W * ss, HD_H * ss), (0, 0, 0, 0))
    sd = ImageDraw.Draw(spot_layer, "RGBA")
    sway_ang = math.sin(phase * 2 * math.pi / 8.0) * 145 * ss
    sway2 = math.cos(phase * 2 * math.pi / 8.0) * 120 * ss
    sd.polygon([(260 * ss, 260 * ss), (310 * ss, 260 * ss), (540 * ss + sway_ang, 1520 * ss), (160 * ss + sway_ang, 1520 * ss)], fill=(0, 242, 254, 34))
    sd.polygon([(820 * ss, 260 * ss), (770 * ss, 260 * ss), (940 * ss - sway_ang, 1520 * ss), (540 * ss - sway_ang, 1520 * ss)], fill=(244, 63, 94, 34))
    sd.polygon([(540 * ss, 240 * ss), (565 * ss, 240 * ss), (700 * ss + sway2, 1480 * ss), (380 * ss + sway2, 1480 * ss)], fill=(250, 204, 21, 24))
    props = Image.alpha_composite(props, spot_layer)

    return Image.alpha_composite(img, props.resize((HD_W, HD_H), Image.Resampling.LANCZOS))


def _render_arena_royale_hd_phase(phase):
    """Generates one 1080x1920 Cyber Octagon Battle Royale Arena phase."""
    yy, xx = np.mgrid[0:HD_H, 0:HD_W].astype(np.float32)
    cx, cy = HD_W / 2.0, 1080.0
    dx = np.abs(xx - cx) / 485.0
    dy = np.abs(yy - cy) / 485.0
    oct_d = np.maximum(np.maximum(dx, dy), (dx + dy) * 0.7071)
    r_rad = np.sqrt(dx ** 2 + dy ** 2)

    persp = 1.0 + (1080.0 - yy) * 0.00038
    gx = np.cos((xx - cx) * persp / 34.0 * math.pi)
    gy = np.cos((yy - cy) * persp / 28.0 * math.pi)
    grid_line = (np.abs(gx * gy) < 0.09).astype(np.float32)
    pulse = 0.65 + 0.35 * math.sin(phase * math.pi / 2.0)

    arena_mask = np.clip((1.0 - oct_d) / 0.025, 0.0, 1.0)
    barrier = np.exp(-((oct_d - 0.99) * 32.0) ** 2)
    center_ring = np.exp(-((r_rad - 0.36) * 28.0) ** 2)

    rgb = np.zeros((HD_H, HD_W, 3), dtype=np.float32)
    floor_r = 26.0 + center_ring * 44.0 - grid_line * 8.0 + barrier * 220.0 * pulse
    floor_g = 22.0 + center_ring * 130.0 * pulse - grid_line * 6.0 + barrier * 45.0
    floor_b = 52.0 + center_ring * 185.0 * pulse + grid_line * 12.0 + barrier * 110.0
    out_r = 10.0 + (1.0 - yy / HD_H) * 14.0
    out_g = 12.0 + (1.0 - yy / HD_H) * 16.0
    out_b = 26.0 + (1.0 - yy / HD_H) * 26.0

    rgb[..., 0] = floor_r * arena_mask + out_r * (1.0 - arena_mask) + barrier * 140.0
    rgb[..., 1] = floor_g * arena_mask + out_g * (1.0 - arena_mask) + barrier * 30.0
    rgb[..., 2] = floor_b * arena_mask + out_b * (1.0 - arena_mask) + barrier * 70.0

    img = Image.fromarray(np.clip(rgb, 0, 255).astype(np.uint8), mode="RGB").convert("RGBA")
    ss = 2
    props = Image.new("RGBA", (HD_W * ss, HD_H * ss), (0, 0, 0, 0))
    pd = ImageDraw.Draw(props, "RGBA")

    oct_pts = []
    for i in range(8):
        ang = (i / 8.0) * 2 * math.pi + math.pi / 8.0
        oct_pts.append(((cx + math.cos(ang) * 475) * ss, (cy + math.sin(ang) * 475) * ss))
    pd.polygon(oct_pts, outline=(244, 63, 94, 235), width=5 * ss)
    pd.ellipse([(cx - 170) * ss, (cy - 170) * ss, (cx + 170) * ss, (cy + 170) * ss], outline=(0, 242, 254, 170), width=3 * ss)

    sway = math.sin(phase * 2 * math.pi / 8.0) * 135 * ss
    pd.polygon([(190 * ss, 360 * ss), (245 * ss, 360 * ss), (540 * ss + sway, 1420 * ss), (330 * ss + sway, 1420 * ss)], fill=(0, 242, 254, 24))
    pd.polygon([(890 * ss, 360 * ss), (835 * ss, 360 * ss), (750 * ss - sway, 1420 * ss), (540 * ss - sway, 1420 * ss)], fill=(244, 63, 94, 26))

    return Image.alpha_composite(img, props.resize((HD_W, HD_H), Image.Resampling.LANCZOS))


def _render_king_duel_hd_phase(phase):
    """Generates one 1080x1920 King of the Ring Hexagonal Arena phase."""
    yy, xx = np.mgrid[0:HD_H, 0:HD_W].astype(np.float32)
    cx, cy = HD_W / 2.0, 1080.0
    dx = (xx - cx) / 470.0
    dy = (yy - cy) / 455.0
    r_arena = np.sqrt(dx ** 2 + dy ** 2)

    persp = 1.0 + (1080.0 - yy) * 0.00038
    tile = np.cos((xx - cx) * persp / 30.0 * math.pi) * np.cos((yy - cy) * persp / 24.0 * math.pi)
    mortar = (np.abs(tile) < 0.10).astype(np.float32)
    pulse = 0.7 + 0.3 * math.sin(phase * math.pi / 2.0)

    throne_ring = np.exp(-((r_arena - 0.36) * 28.0) ** 2)
    outer_ring = np.exp(-((r_arena - 0.96) * 26.0) ** 2)
    arena_mask = np.clip((1.01 - r_arena) / 0.03, 0.0, 1.0)

    rgb = np.zeros((HD_H, HD_W, 3), dtype=np.float32)
    floor_r = 28.0 + throne_ring * 215.0 * pulse - mortar * 10.0 + outer_ring * 150.0
    floor_g = 20.0 + throne_ring * 160.0 * pulse - mortar * 8.0 + outer_ring * 60.0
    floor_b = 64.0 + throne_ring * 24.0 + mortar * 14.0 + outer_ring * 210.0

    rgb[..., 0] = floor_r * arena_mask + 12.0 * (1.0 - arena_mask)
    rgb[..., 1] = floor_g * arena_mask + 14.0 * (1.0 - arena_mask)
    rgb[..., 2] = floor_b * arena_mask + 30.0 * (1.0 - arena_mask)

    img = Image.fromarray(np.clip(rgb, 0, 255).astype(np.uint8), mode="RGB").convert("RGBA")
    ss = 2
    props = Image.new("RGBA", (HD_W * ss, HD_H * ss), (0, 0, 0, 0))
    pd = ImageDraw.Draw(props, "RGBA")

    hex_pts = []
    for i in range(6):
        ang = (i / 6.0) * 2 * math.pi
        hex_pts.append(((cx + math.cos(ang) * 172) * ss, (cy + math.sin(ang) * 152) * ss))
    pd.polygon(hex_pts, fill=(46, 26, 14, 210), outline=(250, 204, 21, 250), width=5 * ss)
    pd.ellipse([(cx - 460) * ss, (cy - 440) * ss, (cx + 460) * ss, (cy + 440) * ss], outline=(168, 85, 247, 230), width=4 * ss)

    # Inward assault arrows
    for i in range(8):
        ang = (i / 8.0) * 2 * math.pi + phase * 0.1
        rx = cx + math.cos(ang) * 340
        ry = cy + math.sin(ang) * 320
        ix = cx + math.cos(ang) * 270
        iy = cy + math.sin(ang) * 255
        pd.line([(rx * ss, ry * ss), (ix * ss, iy * ss)], fill=(0, 242, 254, 150), width=4 * ss)

    return Image.alpha_composite(img, props.resize((HD_W, HD_H), Image.Resampling.LANCZOS))


def _render_spinner_stadium_hd_phase(phase):
    """Generates one 1080x1920 Cyber Beyblade Bowl Stadium phase."""
    yy, xx = np.mgrid[0:HD_H, 0:HD_W].astype(np.float32)
    cx, cy = HD_W / 2.0, 1080.0
    dx = (xx - cx) / 480.0
    dy = (yy - cy) / 470.0
    r = np.sqrt(dx ** 2 + dy ** 2)
    ang = np.arctan2(dy, dx)

    swirl = np.sin(ang * 6.0 + r * 8.0 - phase * math.pi / 2.0) * 0.5 + 0.5
    bowl_shade = 1.0 - np.clip(r, 0.0, 1.0) * 0.45
    ring1 = np.exp(-((r - 0.34) * 34.0) ** 2)
    ring2 = np.exp(-((r - 0.68) * 34.0) ** 2)
    rim = np.exp(-((r - 0.98) * 26.0) ** 2)
    bowl_mask = np.clip((1.02 - r) / 0.03, 0.0, 1.0)

    rgb = np.zeros((HD_H, HD_W, 3), dtype=np.float32)
    floor_r = 18.0 * bowl_shade + swirl * 14.0 + ring1 * 210.0 + ring2 * 35.0 + rim * 230.0
    floor_g = 28.0 * bowl_shade + swirl * 22.0 + ring1 * 170.0 + ring2 * 195.0 + rim * 90.0
    floor_b = 58.0 * bowl_shade + swirl * 32.0 + ring1 * 40.0 + ring2 * 230.0 + rim * 165.0

    rgb[..., 0] = floor_r * bowl_mask + 10.0 * (1.0 - bowl_mask)
    rgb[..., 1] = floor_g * bowl_mask + 12.0 * (1.0 - bowl_mask)
    rgb[..., 2] = floor_b * bowl_mask + 24.0 * (1.0 - bowl_mask)

    img = Image.fromarray(np.clip(rgb, 0, 255).astype(np.uint8), mode="RGB").convert("RGBA")
    ss = 2
    props = Image.new("RGBA", (HD_W * ss, HD_H * ss), (0, 0, 0, 0))
    pd = ImageDraw.Draw(props, "RGBA")

    pd.ellipse([(cx - 475) * ss, (cy - 465) * ss, (cx + 475) * ss, (cy + 465) * ss], outline=(244, 63, 94, 245), width=6 * ss)
    pd.ellipse([(cx - 325) * ss, (cy - 318) * ss, (cx + 325) * ss, (cy + 318) * ss], outline=(0, 242, 254, 180), width=3 * ss)
    pd.ellipse([(cx - 160) * ss, (cy - 156) * ss, (cx + 160) * ss, (cy + 156) * ss], outline=(250, 204, 21, 210), width=3 * ss)

    return Image.alpha_composite(img, props.resize((HD_W, HD_H), Image.Resampling.LANCZOS))


STAGE_RENDERERS = {
    "arena_royale": _render_arena_royale_hd_phase,
    "king_duel": _render_king_duel_hd_phase,
    "spinner_clash": _render_spinner_stadium_hd_phase,
    "club_plaza": _render_courtyard_hd_phase,
}

_STAGE_BANK_CACHE = collections.OrderedDict()
_STAGE_BANK_LOCK = threading.Lock()


def _trim_rgba_entry(im):
    """Crops transparent margins once at load time to cut per-frame alpha compositing cost."""
    bb = im.getbbox()
    if not bb:
        return im.crop((0, 0, 1, 1)), 0, 0, im.width, im.height
    return im.crop(bb), bb[0], bb[1], im.width, im.height


def ensure_stage_caches(style="club_plaza"):
    """Loads or builds the 8 beat-synced stages at both 720x1280 and 1080x1920 for a given style."""
    style = normalize_style(style) if style in STYLE_ALIASES or style in STAGE_RENDERERS else "club_plaza"
    if style not in STAGE_RENDERERS:
        style = "arena_royale"
    STAGE_CACHE_DIR.mkdir(parents=True, exist_ok=True)
    prefix = "stage_v2" if style == "club_plaza" else f"stage_v4_{style}"
    raw_name = "stages_v2_raw.bin" if style == "club_plaza" else f"stages_v4_{style}_raw.bin"
    raw_cache_path = STAGE_CACHE_DIR / raw_name

    wide_stages = []
    hd_stages = []
    png_sig = []
    all_pngs_exist = True
    for phase in range(8):
        hd_path = STAGE_CACHE_DIR / f"{prefix}_hd_{phase}.png"
        wide_path = STAGE_CACHE_DIR / f"{prefix}_wide_{phase}.png"
        if hd_path.exists() and wide_path.exists():
            sh = hd_path.stat()
            sw = wide_path.stat()
            png_sig.append((phase, sh.st_size, sh.st_mtime_ns, sw.st_size, sw.st_mtime_ns))
        else:
            all_pngs_exist = False

    if all_pngs_exist and raw_cache_path.exists():
        try:
            with open(raw_cache_path, "rb") as f:
                saved_sig = pickle.load(f)
                if saved_sig == png_sig:
                    wide_raw = pickle.load(f)
                    hd_raw = pickle.load(f)
                    wide_stages = [Image.frombytes("RGB", (W, H), b) for b in wide_raw]
                    hd_stages = [Image.frombytes("RGB", (HD_W, HD_H), b) for b in hd_raw]
                    with _STAGE_BANK_LOCK:
                        _STAGE_BANK_CACHE[style] = (wide_stages, hd_stages)
                        _STAGE_BANK_CACHE.move_to_end(style)
                        while len(_STAGE_BANK_CACHE) > 2:
                            _STAGE_BANK_CACHE.popitem(last=False)
                    return wide_stages, hd_stages
        except Exception:
            pass

    renderer = STAGE_RENDERERS[style]
    png_sig = []
    for phase in range(8):
        hd_path = STAGE_CACHE_DIR / f"{prefix}_hd_{phase}.png"
        wide_path = STAGE_CACHE_DIR / f"{prefix}_wide_{phase}.png"
        if hd_path.exists() and wide_path.exists():
            hd_img = Image.open(hd_path).convert("RGB")
            wide_img = Image.open(wide_path).convert("RGB")
        else:
            hd_img = renderer(phase).convert("RGB")
            wide_img = hd_img.resize((W, H), Image.Resampling.LANCZOS)
            hd_img.save(hd_path)
            wide_img.save(wide_path)
        sh = hd_path.stat()
        sw = wide_path.stat()
        png_sig.append((phase, sh.st_size, sh.st_mtime_ns, sw.st_size, sw.st_mtime_ns))
        hd_stages.append(hd_img)
        wide_stages.append(wide_img)

    tmp_raw = f"{raw_cache_path}.{os.getpid()}.tmp"
    try:
        with open(tmp_raw, "wb") as wf:
            pickle.dump(png_sig, wf, protocol=pickle.HIGHEST_PROTOCOL)
            pickle.dump([im.tobytes() for im in wide_stages], wf, protocol=pickle.HIGHEST_PROTOCOL)
            pickle.dump([im.tobytes() for im in hd_stages], wf, protocol=pickle.HIGHEST_PROTOCOL)
        os.replace(tmp_raw, raw_cache_path)
    except Exception:
        try:
            os.unlink(tmp_raw)
        except Exception:
            pass
    with _STAGE_BANK_LOCK:
        _STAGE_BANK_CACHE[style] = (wide_stages, hd_stages)
        _STAGE_BANK_CACHE.move_to_end(style)
        while len(_STAGE_BANK_CACHE) > 2:
            _STAGE_BANK_CACHE.popitem(last=False)
    return wide_stages, hd_stages


def get_stage_bank(style, default_wide=None, default_hd=None):
    """Returns cached (wide_stages, hd_stages) for the active style, loading on demand if hot-swapped."""
    style = normalize_style(style)
    if style == "club_plaza" and default_wide is not None and default_hd is not None:
        return default_wide, default_hd
    with _STAGE_BANK_LOCK:
        hit = _STAGE_BANK_CACHE.get(style)
        if hit is not None:
            _STAGE_BANK_CACHE.move_to_end(style)
            return hit
    return ensure_stage_caches(style)


def ensure_all_stage_caches():
    """Pre-generates disk caches for legacy 2D stage styles."""
    for st in STAGE_RENDERERS:
        ensure_stage_caches(st)


def load_gift_icons(lang_cfg):
    icons = {}
    toast_icons = {}
    for g in lang_cfg["gifts"]:
        p = GIFTS_DIR / g["file"]
        if p.exists():
            im = Image.open(p).convert("RGBA")
        else:
            im = Image.new("RGBA", (128, 128), (0, 0, 0, 0))
            ImageDraw.Draw(im).ellipse([16, 16, 112, 112], fill=(*g["glow"], 255), outline=(255, 255, 255, 255), width=6)
        icons[g["key"]] = im
        t_im = im.copy()
        t_im.thumbnail((60, 60), Image.Resampling.LANCZOS)
        toast_icons[g["key"]] = t_im
    coin_p = GIFTS_DIR / "tiktok_coin.png"
    if coin_p.exists():
        coin_icon = Image.open(coin_p).convert("RGBA")
    else:
        coin_icon = Image.new("RGBA", (64, 64), (0, 0, 0, 0))
        ImageDraw.Draw(coin_icon).ellipse([4, 4, 60, 60], fill=(250, 204, 21, 255), outline=(255, 255, 255, 255), width=3)
    return icons, toast_icons, coin_icon


def build_top_hud(lang_cfg, gift_icons, coin_icon, gifts_key="gifts"):
    ss = 3
    hud_w, hud_h = W * ss, 162 * ss
    hud = Image.new("RGBA", (hud_w, hud_h), (0, 0, 0, 0))

    f_num = load_font(FONT_BLACK, 12 * ss)
    f_coin = load_font(FONT_BLACK, 14 * ss)
    f_title = load_font(FONT_BLACK, 12 * ss)
    f_sub = load_font(FONT_SEMIBOLD, 10 * ss)

    margin_x = 10 * ss
    gap = 7 * ss
    card_w = (hud_w - margin_x * 2 - gap * 4) // 5
    card_h = 140 * ss
    top_y = 8 * ss

    for idx, g in enumerate(lang_cfg.get(gifts_key, lang_cfg["gifts"])):
        x0 = margin_x + idx * (card_w + gap)
        y0 = top_y
        x1 = x0 + card_w
        y1 = y0 + card_h

        sh = Image.new("RGBA", (hud_w, hud_h), (0, 0, 0, 0))
        ImageDraw.Draw(sh).rounded_rectangle([x0 + 2 * ss, y0 + 5 * ss, x1 + 2 * ss, y1 + 5 * ss], radius=16 * ss, fill=(0, 0, 0, 145))
        sh = sh.filter(ImageFilter.GaussianBlur(4 * ss))
        hud = Image.alpha_composite(hud, sh)

        card_bg = make_vertical_gradient_card(card_w, card_h, g["top"], g["bot"], 16 * ss)
        hud.alpha_composite(card_bg, (x0, y0))

        glow = Image.new("RGBA", (card_w, card_h), (0, 0, 0, 0))
        gd = ImageDraw.Draw(glow, "RGBA")
        gcx, gcy = card_w // 2, 56 * ss
        gd.ellipse([gcx - 36 * ss, gcy - 36 * ss, gcx + 36 * ss, gcy + 36 * ss], fill=(*g["glow"], 120))
        glow = glow.filter(ImageFilter.GaussianBlur(10 * ss))
        hud.alpha_composite(glow, (x0, y0))

        d = ImageDraw.Draw(hud, "RGBA")
        d.rounded_rectangle([x0 + 3 * ss, y0 + 3 * ss, x1 - 3 * ss, y0 + 30 * ss], radius=12 * ss, fill=(255, 255, 255, 28))
        d.rounded_rectangle([x0, y0, x1, y1], radius=16 * ss, outline=(*g["border"], 245), width=2 * ss)

        d.ellipse([x0 + 7 * ss, y0 + 7 * ss, x0 + 26 * ss, y0 + 26 * ss], fill=(255, 255, 255, 240), outline=(*g["top"], 255), width=ss)
        nw = d.textlength(g["num"], font=f_num)
        d.text((x0 + 16.5 * ss - nw / 2, y0 + 8.5 * ss), g["num"], font=f_num, fill=(20, 20, 35, 255))

        price_w = d.textlength(g["coins"], font=f_coin)
        pill_w = int(price_w + 26 * ss)
        px0 = x1 - pill_w - 6 * ss
        d.rounded_rectangle([px0, y0 + 6 * ss, x1 - 6 * ss, y0 + 27 * ss], radius=10 * ss, fill=(10, 12, 24, 200), outline=(250, 204, 21, 195), width=ss)
        coin_sz = 15 * ss
        hud.alpha_composite(coin_icon.resize((coin_sz, coin_sz), Image.Resampling.LANCZOS), (int(px0 + 4 * ss), int(y0 + 9 * ss)))
        d.text((px0 + 21 * ss, y0 + 7 * ss), g["coins"], font=f_coin, fill=(254, 240, 138, 255))

        g_img = gift_icons[g["key"]].copy()
        g_img.thumbnail((62 * ss, 62 * ss), Image.Resampling.LANCZOS)
        gx = x0 + (card_w - g_img.width) // 2
        gy = y0 + 27 * ss + (62 * ss - g_img.height) // 2
        hud.alpha_composite(g_img, (gx, gy))

        d = ImageDraw.Draw(hud, "RGBA")
        d.rounded_rectangle([x0 + 5 * ss, y1 - 45 * ss, x1 - 5 * ss, y1 - 5 * ss], radius=11 * ss, fill=(8, 10, 20, 180))
        tw = d.textlength(g["title"], font=f_title)
        d.text((x0 + (card_w - tw) / 2, y1 - 42 * ss), g["title"], font=f_title, fill=(255, 255, 255, 255))
        sw = d.textlength(g["sub"], font=f_sub)
        d.text((x0 + (card_w - sw) / 2, y1 - 23 * ss), g["sub"], font=f_sub, fill=(*g["border"], 255))

    return hud.resize((W, 162), Image.Resampling.LANCZOS)


def build_viewers_pill_bg():
    ss = 3
    pw, ph = 148 * ss, 34 * ss
    im = Image.new("RGBA", (pw, ph), (0, 0, 0, 0))
    d = ImageDraw.Draw(im, "RGBA")
    d.rounded_rectangle([2 * ss, 2 * ss, pw - 2 * ss, ph - 2 * ss], radius=16 * ss, fill=(14, 16, 30, 225), outline=(244, 63, 94, 220), width=2 * ss)
    d.ellipse([12 * ss, 11 * ss, 22 * ss, 21 * ss], fill=(239, 68, 68, 255))
    draw_eye_vector(d, 37 * ss, 16.5 * ss, scale=0.85 * ss, color=(255, 255, 255, 240))
    return im.resize((148, 34), Image.Resampling.LANCZOS)


def load_cached_ui_assets(lang, lang_cfg, gift_icons, coin_icon):
    """Loads or builds disk-cached top HUD and viewers pill background."""
    STAGE_CACHE_DIR.mkdir(parents=True, exist_ok=True)
    sig = [lang, [(g["title"], g["sub"]) for g in lang_cfg["gifts"]]]
    for g in lang_cfg["gifts"]:
        p = GIFTS_DIR / g["file"]
        if p.exists():
            st = p.stat()
            sig.append((g["file"], st.st_size, st.st_mtime_ns))
    cp = GIFTS_DIR / "tiktok_coin.png"
    if cp.exists():
        st = cp.stat()
        sig.append(("tiktok_coin.png", st.st_size, st.st_mtime_ns))

    cache_path = STAGE_CACHE_DIR / f"ui_v3_{lang}.bin"
    if cache_path.exists():
        try:
            with open(cache_path, "rb") as f:
                saved_sig = pickle.load(f)
                if saved_sig == sig:
                    hw, hh, hraw = pickle.load(f)
                    vw, vh, vraw = pickle.load(f)
                    top_hud = Image.frombytes("RGBA", (hw, hh), hraw)
                    viewers_pill = Image.frombytes("RGBA", (vw, vh), vraw)
                    return _trim_rgba_entry(top_hud), viewers_pill
        except Exception:
            pass

    top_hud = build_top_hud(lang_cfg, gift_icons, coin_icon)
    viewers_pill = build_viewers_pill_bg()
    tmp_path = f"{cache_path}.{os.getpid()}.tmp"
    try:
        with open(tmp_path, "wb") as wf:
            pickle.dump(sig, wf, protocol=pickle.HIGHEST_PROTOCOL)
            pickle.dump((top_hud.width, top_hud.height, top_hud.tobytes()), wf, protocol=pickle.HIGHEST_PROTOCOL)
            pickle.dump((viewers_pill.width, viewers_pill.height, viewers_pill.tobytes()), wf, protocol=pickle.HIGHEST_PROTOCOL)
        os.replace(tmp_path, cache_path)
    except Exception:
        try:
            os.unlink(tmp_path)
        except Exception:
            pass
    return _trim_rgba_entry(top_hud), viewers_pill


def load_battle_top_hud(lang, lang_cfg, gift_icons, coin_icon):
    """Loads or builds disk-cached top HUD with combat boost cards."""
    STAGE_CACHE_DIR.mkdir(parents=True, exist_ok=True)
    gifts_list = lang_cfg.get("battle_gifts", lang_cfg["gifts"])
    sig = [lang, [(g["title"], g["sub"]) for g in gifts_list]]
    cache_path = STAGE_CACHE_DIR / f"ui_v4_battle_{lang}.bin"
    if cache_path.exists():
        try:
            with open(cache_path, "rb") as f:
                if pickle.load(f) == sig:
                    hw, hh, hraw = pickle.load(f)
                    return _trim_rgba_entry(Image.frombytes("RGBA", (hw, hh), hraw))
        except Exception:
            pass
    hud_im = build_top_hud(lang_cfg, gift_icons, coin_icon, gifts_key="battle_gifts")
    tmp_path = f"{cache_path}.{os.getpid()}.tmp"
    try:
        with open(tmp_path, "wb") as wf:
            pickle.dump(sig, wf, protocol=pickle.HIGHEST_PROTOCOL)
            pickle.dump((hud_im.width, hud_im.height, hud_im.tobytes()), wf, protocol=pickle.HIGHEST_PROTOCOL)
        os.replace(tmp_path, cache_path)
    except Exception:
        try:
            os.unlink(tmp_path)
        except Exception:
            pass
    return _trim_rgba_entry(hud_im)


def build_jumbotron_variants(lang_title, king_user, king_col, queen_user, queen_col):
    """Pre-renders 4 beat-phase variants of the Jumbotron quickly at crisp 500x268 and 373x200."""
    s_list = []
    l_list = []
    bw, bh = 500, 268
    f_arch = load_font(FONT_BLACK, 17)
    f_init = load_font(FONT_BLACK, 22)
    f_tag = load_font(FONT_BOLD, 12)
    f_vs = load_font(FONT_BLACK, 14)

    base = Image.new("RGBA", (bw, bh), (0, 0, 0, 0))
    d = ImageDraw.Draw(base, "RGBA")
    d.rounded_rectangle([10, 14, bw - 6, bh - 4], radius=22, fill=(0, 0, 0, 120))
    d.rounded_rectangle([6, 6, bw - 6, bh - 6], radius=22, fill=(18, 16, 36, 248), outline=(250, 204, 21, 255), width=3)
    d.rounded_rectangle([14, 14, bw - 14, bh - 14], radius=16, fill=(28, 22, 54, 245), outline=(244, 63, 94, 210), width=2)

    d.rounded_rectangle([48, 24, bw - 48, 64], radius=12, fill=(190, 18, 60, 255), outline=(250, 204, 21, 255), width=2)
    draw_crown_vector(d, 76, 44, scale=0.75, fill=(250, 204, 21, 255))
    draw_crown_vector(d, bw - 76, 44, scale=0.75, fill=(250, 204, 21, 255))
    tw = d.textlength(lang_title, font=f_arch)
    d.text(((bw - tw) / 2, 34), lang_title, font=f_arch, fill=(255, 255, 255, 255))

    lx, ly, pr = 148, 138, 39
    d.ellipse([lx - pr - 5, ly - pr - 5, lx + pr + 5, ly + pr + 5], fill=(250, 204, 21, 255))
    d.ellipse([lx - pr, ly - pr, lx + pr, ly + pr], fill=(*king_col, 255))
    init_k = king_user.lstrip("@")[:2].upper() or "K"
    d.text((lx - d.textlength(init_k, font=f_init) / 2, ly - 13), init_k, font=f_init, fill=(15, 23, 42, 255))
    draw_crown_vector(d, lx, ly - pr - 14, scale=0.85, fill=(250, 204, 21, 255))
    d.rounded_rectangle([lx - 68, ly + pr + 8, lx + 68, ly + pr + 34], radius=10, fill=(10, 14, 28, 245), outline=(250, 204, 21, 230), width=1)
    d.text((lx - d.textlength(king_user[:12], font=f_tag) / 2, ly + pr + 13), king_user[:12], font=f_tag, fill=(254, 240, 138, 255))

    cx = bw // 2
    d.ellipse([cx - 20, ly - 20, cx + 20, ly + 20], fill=(244, 63, 94, 255), outline=(255, 255, 255, 235), width=2)
    d.text((cx - 10, ly - 12), "VS", font=f_vs, fill=(255, 255, 255, 255))

    rx = bw - 148
    d.ellipse([rx - pr - 5, ly - pr - 5, rx + pr + 5, ly + pr + 5], fill=(244, 114, 182, 255))
    d.ellipse([rx - pr, ly - pr, rx + pr, ly + pr], fill=(*queen_col, 255))
    init_q = queen_user.lstrip("@")[:2].upper() or "Q"
    d.text((rx - d.textlength(init_q, font=f_init) / 2, ly - 13), init_q, font=f_init, fill=(15, 23, 42, 255))
    draw_star_vector(d, rx, ly - pr - 14, r_outer=11, fill=(244, 114, 182, 255))
    d.rounded_rectangle([rx - 68, ly + pr + 8, rx + 68, ly + pr + 34], radius=10, fill=(10, 14, 28, 245), outline=(244, 114, 182, 230), width=1)
    d.text((rx - d.textlength(queen_user[:12], font=f_tag) / 2, ly + pr + 13), queen_user[:12], font=f_tag, fill=(255, 228, 240, 255))

    bulb_cols = [(250, 204, 21), (244, 63, 94), (0, 242, 254)]
    eq_cols = [(0, 242, 254), (244, 114, 182), (250, 204, 21), (168, 85, 247)]

    for phase in range(4):
        p_img = base.copy()
        pd = ImageDraw.Draw(p_img, "RGBA")
        for bi, bx in enumerate(range(32, bw - 26, 26)):
            c = bulb_cols[(bi + phase) % len(bulb_cols)]
            pd.ellipse([bx - 3, 8, bx + 3, 14], fill=(*c, 255))
            pd.ellipse([bx - 3, bh - 14, bx + 3, bh - 8], fill=(*c, 255))
        for side in [0, 1]:
            base_x = 30 if side == 0 else bw - 66
            for bi in range(4):
                bh_eq = int(16 + 34 * abs(math.sin(bi * 0.9 + phase * math.pi / 2.0)))
                bx0 = base_x + bi * 10
                pd.rounded_rectangle([bx0, 188 - bh_eq, bx0 + 6, 188], radius=3, fill=(*eq_cols[bi], 220))
        l_list.append(p_img)
        s_list.append(p_img.resize((373, 200), Image.Resampling.BILINEAR))

    return s_list, l_list


def make_user_pill(username, accent_rgb, role_type="normal", is_vip=False, chat_text=None):
    """Creates a crisp user badge at normal and zoom scales."""
    ss = 2
    has_chat = bool(chat_text)
    bw = 132 * ss
    bh = (52 if has_chat else 27) * ss
    im = Image.new("RGBA", (bw, bh), (0, 0, 0, 0))
    d = ImageDraw.Draw(im, "RGBA")
    f_txt = load_font(FONT_BOLD, 11 * ss)

    pill_y = bh - 27 * ss
    bg = (45, 20, 10, 235) if is_vip else (14, 20, 36, 215)
    border = (250, 204, 21, 250) if is_vip else (*accent_rgb, 235)

    d.rounded_rectangle([2 * ss, pill_y + 2 * ss, bw - 2 * ss, pill_y + 25 * ss], radius=12 * ss, fill=bg, outline=border, width=2 * ss)
    if role_type == "king":
        draw_crown_vector(d, 15 * ss, pill_y + 14 * ss, scale=0.45 * ss, fill=(250, 204, 21, 255))
    elif role_type == "vip":
        draw_star_vector(d, 15 * ss, pill_y + 13.5 * ss, r_outer=6.5 * ss, fill=(250, 204, 21, 255))
    else:
        d.ellipse([7 * ss, pill_y + 7 * ss, 20 * ss, pill_y + 20 * ss], fill=(*accent_rgb, 255))

    d.text((25 * ss, pill_y + 6 * ss), username[:12], font=f_txt, fill=(254, 240, 138, 255) if is_vip else (255, 255, 255, 255))

    if has_chat:
        f_chat = load_font(FONT_SEMIBOLD, 10 * ss)
        clean_c = str(chat_text).strip()[:16]
        d.rounded_rectangle([4 * ss, 2 * ss, bw - 4 * ss, 22 * ss], radius=8 * ss, fill=(255, 255, 255, 248), outline=(*accent_rgb, 255), width=ss)
        cw = d.textlength(clean_c, font=f_chat)
        d.text(((bw - cw) / 2, 5 * ss), clean_c, font=f_chat, fill=(15, 23, 42, 255))

    norm_img = im.resize((92, 37 if has_chat else 19), Image.Resampling.LANCZOS)
    zoom_img = im.resize((124, 49 if has_chat else 25), Image.Resampling.LANCZOS)
    return norm_img, zoom_img


def _make_gold_variant(pil_rgba):
    np_rgba = np.array(pil_rgba, dtype=np.float32)
    lum = 0.299 * np_rgba[..., 0] + 0.587 * np_rgba[..., 1] + 0.114 * np_rgba[..., 2]
    g_arr = np_rgba.copy()
    g_arr[..., 0] = np.clip(np_rgba[..., 0] * 0.55 + lum * 0.60 + 42, 0, 255)
    g_arr[..., 1] = np.clip(np_rgba[..., 1] * 0.48 + lum * 0.48 + 22, 0, 255)
    g_arr[..., 2] = np.clip(np_rgba[..., 2] * 0.24 + lum * 0.10, 0, 255)
    return Image.fromarray(g_arr.astype(np.uint8), mode="RGBA")


def _sprites_signature():
    sig = []
    for key, filename in MODERN_CATALOG:
        p = SPRITES_DIR / filename
        if p.exists():
            st = p.stat()
            sig.append((key, filename, st.st_size, st.st_mtime_ns))
        else:
            sig.append((key, filename, 0, 0))
    return sig


def load_all_sprites():
    """Streams crisp 142px (s) & 188px (l) scales trimmed to bounding boxes for fast compositing."""
    STAGE_CACHE_DIR.mkdir(parents=True, exist_ok=True)
    cache_path = STAGE_CACHE_DIR / "sprites_v4_cache.bin"
    cur_sig = _sprites_signature()

    if cache_path.exists():
        try:
            with open(cache_path, "rb") as f:
                saved_sig = pickle.load(f)
                if saved_sig == cur_sig:
                    n_models = pickle.load(f)
                    bank = {}
                    for _ in range(n_models):
                        key, raw_s, raw_l = pickle.load(f)
                        bank[key] = {
                            "s": [_trim_rgba_entry(Image.frombytes("RGBA", (w, h), raw)) for (w, h, raw) in raw_s],
                            "l": [_trim_rgba_entry(Image.frombytes("RGBA", (w, h), raw)) for (w, h, raw) in raw_l],
                            "gold": collections.OrderedDict(),
                        }
                        del raw_s, raw_l
                    gc.collect()
                    return bank
        except Exception:
            pass

    bank = {}
    h_s, h_l = 142, 188
    tmp_cache = str(cache_path) + ".tmp"
    wrote_ok = False
    try:
        with open(tmp_cache, "wb") as wf:
            pickle.dump(cur_sig, wf, protocol=pickle.HIGHEST_PROTOCOL)
            pickle.dump(len(MODERN_CATALOG), wf, protocol=pickle.HIGHEST_PROTOCOL)
            for key, filename in MODERN_CATALOG:
                path = SPRITES_DIR / filename
                s_imgs, l_imgs = [], []
                raw_s, raw_l = [], []
                if path.exists():
                    im = Image.open(path)
                    nf = getattr(im, "n_frames", 1)
                    for idx in range(nf):
                        im.seek(idx)
                        fr = im.convert("RGBA")
                        aspect = fr.width / max(1, fr.height)
                        for th, im_dst, raw_dst in ((h_s, s_imgs, raw_s), (h_l, l_imgs, raw_l)):
                            nw = max(36, int(round(th * aspect)))
                            if nw > int(th * 1.45):
                                nw = int(th * 1.45)
                                nh = max(36, int(round(nw / max(0.2, aspect))))
                            else:
                                nh = th
                            r_img = fr.resize((nw, nh), Image.Resampling.BILINEAR)
                            im_dst.append(_trim_rgba_entry(r_img))
                            raw_dst.append((r_img.width, r_img.height, r_img.tobytes()))
                else:
                    for th, im_dst, raw_dst in ((h_s, s_imgs, raw_s), (h_l, l_imgs, raw_l)):
                        w_fb = int(th * 0.7)
                        fb = Image.new("RGBA", (w_fb, th), (0, 0, 0, 0))
                        ImageDraw.Draw(fb).rounded_rectangle([6, 6, w_fb - 6, th - 6], radius=16, fill=(56, 189, 248, 255))
                        im_dst.append(_trim_rgba_entry(fb))
                        raw_dst.append((fb.width, fb.height, fb.tobytes()))
                pickle.dump((key, raw_s, raw_l), wf, protocol=pickle.HIGHEST_PROTOCOL)
                del raw_s, raw_l
                bank[key] = {"s": s_imgs, "l": l_imgs, "gold": collections.OrderedDict()}
        os.replace(tmp_cache, cache_path)
        wrote_ok = True
    except Exception:
        if not wrote_ok:
            try:
                os.unlink(tmp_cache)
            except Exception:
                pass
    gc.collect()
    return bank


def get_sprite_frame(bank_entry, scale_key, anim_idx, is_gold):
    bucket = "s" if scale_key == "s" else "l"
    frames = bank_entry[bucket]
    idx = anim_idx % len(frames)
    entry = frames[idx]
    if not is_gold:
        return entry
    ck = (bucket, idx)
    gcache = bank_entry["gold"]
    hit = gcache.get(ck)
    if hit is not None:
        gcache.move_to_end(ck)
        return hit
    sp_im, ox, oy, orig_w, orig_h = entry
    gold_entry = (_make_gold_variant(sp_im), ox, oy, orig_w, orig_h)
    gcache[ck] = gold_entry
    if len(gcache) > 220:
        gcache.popitem(last=False)
    return gold_entry


_SPINNER_CACHE = collections.OrderedDict()


def get_scaled_sprite_frame(bank_entry, scale_mult, anim_idx, is_gold=False):
    """Returns a quantized, LRU-cached upscaled sprite frame for Titan/King/Boss fighters."""
    frames = bank_entry["l"]
    idx = anim_idx % len(frames)
    q_scale = round(max(1.15, min(2.25, float(scale_mult))) * 4.0) / 4.0
    ck = (idx, q_scale, bool(is_gold))
    sc_cache = bank_entry.setdefault("scaled", collections.OrderedDict())
    hit = sc_cache.get(ck)
    if hit is not None:
        sc_cache.move_to_end(ck)
        return hit
    sp_im, ox, oy, orig_w, orig_h = get_sprite_frame(bank_entry, "l", idx, is_gold)
    nw = max(32, int(round(sp_im.width * q_scale)))
    nh = max(32, int(round(sp_im.height * q_scale)))
    scaled_im = sp_im.resize((nw, nh), Image.Resampling.BILINEAR)
    entry = (scaled_im, int(round(ox * q_scale)), int(round(oy * q_scale)), int(round(orig_w * q_scale)), int(round(orig_h * q_scale)))
    sc_cache[ck] = entry
    if len(sc_cache) > 180:
        sc_cache.popitem(last=False)
    return entry


def get_spinner_sprite(tier, rot_idx, accent_rgb, scale_mult=1.0, has_shield=False):
    """Pre-renders and LRU-caches 3D isometric cyber Beyblade combat tops."""
    rot = int(rot_idx) % 12
    q_scale = round(max(0.85, min(2.15, float(scale_mult))) * 4.0) / 4.0
    key = (int(tier), rot, tuple(accent_rgb), q_scale, bool(has_shield))
    hit = _SPINNER_CACHE.get(key)
    if hit is not None:
        _SPINNER_CACHE.move_to_end(key)
        return hit

    base_sz = int(round(138 * q_scale))
    bw, bh = base_sz, int(round(base_sz * 0.78))
    im = Image.new("RGBA", (bw, bh), (0, 0, 0, 0))
    d = ImageDraw.Draw(im, "RGBA")
    cx, cy = bw // 2, int(bh * 0.52)
    rx, ry = int(bw * 0.43), int(bh * 0.36)
    base_ang = (rot / 12.0) * math.pi * 2.0

    # Ground metallic tip & kinetic energy ring
    d.ellipse([cx - int(rx * 0.28), cy + int(ry * 0.65), cx + int(rx * 0.28), cy + int(ry * 1.05)], fill=(226, 232, 240, 220))
    if has_shield:
        d.ellipse([cx - rx - 8, cy - ry - 7, cx + rx + 8, cy + ry + 7], outline=(250, 204, 21, 245), width=4)

    # Outer motion blur speed arcs
    for a_i in range(3):
        a0 = rot * 30 + a_i * 120
        d.arc([cx - rx - 4, cy - ry - 3, cx + rx + 4, cy + ry + 3], start=a0, end=a0 + 62, fill=(*accent_rgb, 185), width=3)

    # 3D beveled lower disk + dark metal body
    d.ellipse([cx - rx, cy - ry + 6, cx + rx, cy + ry + 6], fill=(15, 23, 42, 245), outline=(71, 85, 105, 255), width=2)
    rim_col = (250, 204, 21) if tier >= 2 else accent_rgb
    d.ellipse([cx - rx, cy - ry, cx + rx, cy + ry], fill=(24, 32, 58, 250), outline=(*rim_col, 255), width=3)

    # Rotating cyber attack blades (4 or 6 blades depending on tier)
    blades = 6 if tier >= 2 else 4
    blade_col = (254, 240, 138, 245) if tier >= 2 else (226, 232, 240, 235)
    for bi in range(blades):
        ang = base_ang + bi * (2.0 * math.pi / blades)
        ang2 = ang + 0.36
        p0 = (cx + math.cos(ang) * rx * 0.36, cy + math.sin(ang) * ry * 0.36)
        p1 = (cx + math.cos(ang + 0.14) * rx * 1.04, cy + math.sin(ang + 0.14) * ry * 1.04)
        p2 = (cx + math.cos(ang2) * rx * 0.72, cy + math.sin(ang2) * ry * 0.72)
        d.polygon([p0, p1, p2], fill=blade_col, outline=(*accent_rgb, 255))

    # Glowing inner energy core + center bolt
    crx, cry = max(10, int(rx * 0.42)), max(8, int(ry * 0.42))
    d.ellipse([cx - crx, cy - cry, cx + crx, cy + cry], fill=(*accent_rgb, 240), outline=(255, 255, 255, 245), width=2)
    d.ellipse([cx - max(5, crx // 2), cy - max(4, cry // 2) - 2, cx + max(5, crx // 2), cy + max(4, cry // 2) - 2], fill=(255, 255, 255, 235))

    trimmed = _trim_rgba_entry(im)
    _SPINNER_CACHE[key] = trimmed
    if len(_SPINNER_CACHE) > 260:
        _SPINNER_CACHE.popitem(last=False)
    return trimmed


def build_shadow_ovals():
    ovals = {}
    for key, rw, rh, mode in [
        ("s_norm", 34, 10, "norm"),
        ("s_vip", 42, 12, "vip"),
        ("s_spot", 46, 14, "spot"),
        ("m_norm", 42, 12, "norm"),
        ("m_vip", 52, 15, "vip"),
        ("m_spot", 56, 16, "spot"),
        ("l_norm", 54, 16, "norm"),
        ("l_vip", 66, 19, "vip"),
        ("l_spot", 70, 20, "spot"),
    ]:
        pad = 10
        im = Image.new("RGBA", (rw * 2 + pad * 2, rh * 2 + pad * 2), (0, 0, 0, 0))
        d = ImageDraw.Draw(im, "RGBA")
        cx, cy = im.width // 2, im.height // 2
        d.ellipse([cx - rw, cy - rh, cx + rw, cy + rh], fill=(10, 8, 22, 135))
        if mode == "vip":
            d.ellipse([cx - rw - 5, cy - rh - 3, cx + rw + 5, cy + rh + 3], outline=(250, 204, 21, 245), width=3)
        elif mode == "spot":
            d.ellipse([cx - rw - 5, cy - rh - 3, cx + rw + 5, cy + rh + 3], outline=(0, 242, 254, 245), width=3)
        ovals[key] = _trim_rgba_entry(im)
    return ovals


def build_firework_frames():
    """Pre-renders 24 frames of multi-burst fireworks at normal and zoom scale."""
    norm_fw = []
    zoom_fw = []
    colors = [(250, 204, 21), (244, 63, 94), (0, 242, 254), (168, 85, 247), (34, 197, 94)]
    size = 240
    cx, cy = size // 2, size // 2
    for f_i in range(24):
        age = (f_i / 23.0) * 1.8
        im = Image.new("RGBA", (size, size), (0, 0, 0, 0))
        d = ImageDraw.Draw(im, "RGBA")
        for b_idx, (bx_o, by_o, delay) in enumerate([(-48, -30, 0.0), (48, -40, 0.2), (0, -68, 0.4), (-54, 18, 0.65)]):
            bt = age - delay
            if bt <= 0 or bt > 1.1:
                continue
            prog = bt / 1.1
            rad = 12 + prog * 74
            alpha = int(255 * (1.0 - prog))
            col = colors[b_idx % len(colors)]
            bcx, bcy = cx + bx_o, cy + by_o
            for ray in range(12):
                ang = (ray / 12.0) * 2 * math.pi + b_idx * 0.35
                px0 = bcx + int(math.cos(ang) * (rad * 0.32))
                py0 = bcy + int(math.sin(ang) * (rad * 0.32))
                px1 = bcx + int(math.cos(ang) * rad)
                py1 = bcy + int(math.sin(ang) * rad)
                d.line([(px0, py0), (px1, py1)], fill=(*col, alpha), width=3)
                d.ellipse([px1 - 3, py1 - 3, px1 + 3, py1 + 3], fill=(255, 255, 255, alpha))
        zoom_fw.append(_trim_rgba_entry(im))
        norm_fw.append(_trim_rgba_entry(im.resize((170, 170), Image.Resampling.BILINEAR)))
    return norm_fw, zoom_fw


class RenderUICache:
    """Caches slow-changing HUD strips so render_frame avoids per-frame TrueType layout."""

    def __init__(self):
        self.viewers = collections.OrderedDict()
        self.hype = collections.OrderedDict()
        self.ticker = collections.OrderedDict()
        self.toast = collections.OrderedDict()
        self.whales = collections.OrderedDict()
        self.clock = collections.OrderedDict()
        self.boss = collections.OrderedDict()
        self.team = collections.OrderedDict()
        self.race = collections.OrderedDict()

    @staticmethod
    def _lru(cache, key, limit, builder):
        hit = cache.get(key)
        if hit is not None:
            cache.move_to_end(key)
            return hit
        val = builder()
        cache[key] = val
        while len(cache) > limit:
            cache.popitem(last=False)
        return val

    def get_viewers_pill(self, viewers, viewers_pill_bg, font):
        def _build():
            im = viewers_pill_bg.copy()
            d = ImageDraw.Draw(im, "RGBA")
            d.text((56, 8), f"{viewers:,}", font=font, fill=(255, 255, 255, 255))
            return im
        return self._lru(self.viewers, int(viewers), 64, _build)

    def get_live_clock_pill(self, elapsed_sec, style_key, fonts):
        sec = max(0, int(elapsed_sec))
        s_norm = normalize_style(style_key)
        key = (sec, s_norm)
        tag_map = {"arena_royale": "PVP", "king_duel": "REY", "spinner_clash": "3D", "club_plaza": "VIP"}
        mode_tag = tag_map.get(s_norm, "LIVE")
        fnt = fonts.get("badge", fonts["hype"])

        def _build():
            im = Image.new("RGBA", (148, 26), (0, 0, 0, 0))
            d = ImageDraw.Draw(im, "RGBA")
            d.rounded_rectangle([1, 1, 146, 24], radius=12, fill=(10, 14, 28, 220), outline=(34, 197, 94, 210), width=1)
            dot_col = (34, 197, 94, 255) if (sec % 2 == 0) else (134, 239, 172, 255)
            d.ellipse([9, 8, 17, 16], fill=dot_col)
            mm, ss = divmod(sec, 60)
            hh, mm = divmod(mm, 60)
            t_str = f"{hh}:{mm:02d}:{ss:02d}" if hh > 0 else f"{mm:02d}:{ss:02d}"
            d.text((23, 6), f"LIVE {t_str} • {mode_tag}", font=fnt, fill=(226, 232, 240, 255))
            return im

        return self._lru(self.clock, key, 64, _build)

    def get_hype_bar(self, hpct, is_fever, lang_cfg, font):
        def _build():
            im = Image.new("RGBA", (538, 38), (0, 0, 0, 0))
            d = ImageDraw.Draw(im, "RGBA")
            bx0, by0, bx1, by1 = 2, 2, 536, 36
            outline = (250, 204, 21, 250) if is_fever else (0, 242, 254, 210)
            d.rounded_rectangle([bx0, by0, bx1, by1], radius=16, fill=(14, 16, 30, 225), outline=outline, width=2)
            fill_w = max(26, int((bx1 - bx0 - 6) * (hpct / 100.0)))
            fill_col = (244, 63, 94, 235) if is_fever else ((250, 204, 21, 225) if hpct >= 75 else (14, 165, 233, 215))
            d.rounded_rectangle([bx0 + 3, by0 + 3, bx0 + 3 + fill_w, by1 - 3], radius=13, fill=fill_col)
            hype_txt = lang_cfg["fever_banner"] if is_fever else f"{lang_cfg['hype_label']}: {hpct}%  •  {lang_cfg['hype_cta']}"
            d.text((bx0 + 34, by0 + 9), hype_txt, font=font, fill=(255, 255, 255, 255))
            draw_star_vector(d, bx0 + 18, by0 + 17, r_outer=7, fill=(254, 240, 138, 255) if is_fever else (0, 242, 254, 255))
            return im
        return self._lru(self.hype, (hpct, bool(is_fever)), 256, _build)

    def get_top_whales_strip(self, top3_tuple, goal_coins, goal_target, shield_rem, lang_cfg, fonts):
        key = (top3_tuple, int(goal_coins), int(goal_target), int(shield_rem))
        f_txt = fonts.get("badge", fonts["hype"])

        def _build():
            im = Image.new("RGBA", (676, 32), (0, 0, 0, 0))
            d = ImageDraw.Draw(im, "RGBA")
            d.rounded_rectangle([1, 1, 674, 30], radius=13, fill=(12, 14, 28, 225), outline=(56, 189, 248, 180), width=1)
            # Goal mini-progress pill on left (0..225)
            pct = min(1.0, max(0.0, goal_coins / max(1, goal_target)))
            d.rounded_rectangle([6, 5, 216, 26], radius=9, fill=(24, 30, 52, 245), outline=(250, 204, 21, 190), width=1)
            gw = max(14, int(204 * pct))
            d.rounded_rectangle([8, 7, 8 + gw, 24], radius=7, fill=(217, 119, 6, 230))
            g_str = f"{lang_cfg['goal_lbl']}: {goal_coins:,}/{goal_target:,}"
            d.text((15, 9), g_str, font=f_txt, fill=(255, 255, 255, 255))

            if shield_rem > 0:
                d.rounded_rectangle([224, 5, 368, 26], radius=9, fill=(14, 116, 144, 235), outline=(103, 232, 249, 255), width=1)
                d.text((233, 9), f"SHIELD KING: {int(shield_rem)}s", font=f_txt, fill=(255, 255, 255, 255))
                wx = 376
            else:
                wx = 228

            if not top3_tuple:
                d.text((wx, 9), lang_cfg["whales_empty"], font=f_txt, fill=(186, 230, 253, 255))
            else:
                medals = [("#1", (250, 204, 21, 255)), ("#2", (203, 213, 225, 255)), ("#3", (251, 146, 60, 255))]
                for i, (u, c) in enumerate(top3_tuple[:3]):
                    lbl, col = medals[i]
                    chunk = f"{lbl} {u[:10]} ({c})"
                    if wx + d.textlength(chunk, font=f_txt) > 668:
                        break
                    d.text((wx, 9), chunk, font=f_txt, fill=col)
                    wx += int(d.textlength(chunk, font=f_txt)) + 14
            return im

        return self._lru(self.whales, key, 128, _build)

    def get_boss_hud(self, boss_level, boss_name, hp_cur, hp_max, mvp_user, mvp_dmg, last_hit, is_zoom, lang_cfg, fonts):
        hp_bucket = int(round(hp_cur))
        key = (boss_level, boss_name, hp_bucket, hp_max, mvp_user, mvp_dmg, last_hit, bool(is_zoom))
        f_head = fonts.get("toast_head", fonts["hype"])
        f_sub = fonts.get("badge", fonts["hype"])

        def _build():
            bw, bh = 500, 152
            im = Image.new("RGBA", (bw, bh), (0, 0, 0, 0))
            d = ImageDraw.Draw(im, "RGBA")
            d.rounded_rectangle([4, 4, bw - 4, bh - 4], radius=20, fill=(18, 12, 30, 242), outline=(244, 63, 94, 250), width=3)
            d.rounded_rectangle([14, 14, bw - 14, 48], radius=10, fill=(159, 18, 57, 250), outline=(250, 204, 21, 240), width=2)
            title = f"{lang_cfg['boss_title'].format(lvl=boss_level)}  •  {boss_name}"
            tw = d.textlength(title, font=f_head)
            d.text(((bw - tw) / 2, 22), title, font=f_head, fill=(255, 255, 255, 255))

            # Segmented Boss HP Bar
            bx0, by0, bx1, by1 = 22, 60, bw - 22, 96
            d.rounded_rectangle([bx0, by0, bx1, by1], radius=12, fill=(15, 23, 42, 255), outline=(244, 63, 94, 225), width=2)
            ratio = min(1.0, max(0.0, hp_cur / max(1, hp_max)))
            fw = max(20, int((bx1 - bx0 - 6) * ratio))
            bar_col = (239, 68, 68, 255) if ratio > 0.35 else (250, 204, 21, 255)
            d.rounded_rectangle([bx0 + 3, by0 + 3, bx0 + 3 + fw, by1 - 3], radius=9, fill=bar_col)
            hp_txt = f"HP: {hp_bucket:,} / {hp_max:,}  ({int(round(ratio * 100))}%)"
            htw = d.textlength(hp_txt, font=f_head)
            d.text(((bw - htw) / 2, by0 + 9), hp_txt, font=f_head, fill=(255, 255, 255, 255))

            mvp_str = f"{lang_cfg['boss_mvp']} {mvp_user[:14]} ({mvp_dmg:,} DMG)" if mvp_dmg > 0 else f"{lang_cfg['boss_mvp']} --"
            d.text((24, 112), mvp_str, font=f_sub, fill=(254, 240, 138, 255))
            if last_hit:
                lw = d.textlength(last_hit, font=f_head)
                d.rounded_rectangle([bw - lw - 42, 106, bw - 20, 134], radius=8, fill=(225, 29, 72, 235))
                d.text((bw - lw - 31, 111), last_hit, font=f_head, fill=(255, 255, 255, 255))

            return im if is_zoom else im.resize((373, 114), Image.Resampling.BILINEAR)

        return self._lru(self.boss, key, 64, _build)

    def get_team_battle_hud(self, red_score, blue_score, red_wins, blue_wins, rem_sec, red_capt, blue_capt, is_zoom, lang_cfg, fonts):
        key = (int(red_score), int(blue_score), red_wins, blue_wins, int(rem_sec), red_capt, blue_capt, bool(is_zoom))
        f_head = fonts.get("toast_head", fonts["hype"])
        f_sub = fonts.get("badge", fonts["hype"])

        def _build():
            bw, bh = 500, 152
            im = Image.new("RGBA", (bw, bh), (0, 0, 0, 0))
            d = ImageDraw.Draw(im, "RGBA")
            d.rounded_rectangle([4, 4, bw - 4, bh - 4], radius=20, fill=(14, 16, 34, 242), outline=(250, 204, 21, 245), width=3)

            mm, ss = divmod(max(0, int(rem_sec)), 60)
            top_txt = f"{lang_cfg['team_red']} [{red_wins}]  •  {mm:02d}:{ss:02d}  •  [{blue_wins}] {lang_cfg['team_blue']}"
            tw = d.textlength(top_txt, font=f_head)
            d.text(((bw - tw) / 2, 18), top_txt, font=f_head, fill=(255, 255, 255, 255))

            # Tug-of-war bar
            bx0, by0, bx1, by1 = 22, 52, bw - 22, 90
            tot = max(1, red_score + blue_score)
            red_ratio = min(0.92, max(0.08, red_score / tot))
            split_x = int(bx0 + (bx1 - bx0) * red_ratio)
            d.rounded_rectangle([bx0, by0, bx1, by1], radius=12, fill=(14, 165, 233, 245), outline=(255, 255, 255, 220), width=2)
            d.rounded_rectangle([bx0 + 2, by0 + 2, split_x, by1 - 2], radius=10, fill=(225, 29, 72, 245))
            d.line([(split_x, by0 - 3), (split_x, by1 + 3)], fill=(250, 204, 21, 255), width=4)

            d.text((bx0 + 12, by0 + 10), f"{int(round(red_score / tot * 100))}% ({red_score:,})", font=f_sub, fill=(255, 255, 255, 255))
            b_lbl = f"({blue_score:,}) {int(round(blue_score / tot * 100))}%"
            d.text((bx1 - d.textlength(b_lbl, font=f_sub) - 12, by0 + 10), b_lbl, font=f_sub, fill=(255, 255, 255, 255))

            d.text((24, 102), f"MVP: {red_capt[:14]}", font=f_sub, fill=(251, 113, 133, 255))
            bc_lbl = f"MVP: {blue_capt[:14]}"
            d.text((bw - d.textlength(bc_lbl, font=f_sub) - 24, 102), bc_lbl, font=f_sub, fill=(103, 232, 249, 255))
            hint = lang_cfg["team_hint"]
            d.text(((bw - d.textlength(hint, font=f_sub)) / 2, 124), hint, font=f_sub, fill=(254, 240, 138, 255))

            return im if is_zoom else im.resize((373, 114), Image.Resampling.BILINEAR)

        return self._lru(self.team, key, 64, _build)

    def get_race_hud(self, lap, champ_user, leaders_tuple, is_zoom, lang_cfg, fonts):
        key = (lap, champ_user, leaders_tuple, bool(is_zoom))
        f_head = fonts.get("toast_head", fonts["hype"])
        f_sub = fonts.get("badge", fonts["hype"])

        def _build():
            bw, bh = 500, 152
            im = Image.new("RGBA", (bw, bh), (0, 0, 0, 0))
            d = ImageDraw.Draw(im, "RGBA")
            d.rounded_rectangle([4, 4, bw - 4, bh - 4], radius=20, fill=(14, 18, 36, 242), outline=(0, 242, 254, 245), width=3)
            d.rounded_rectangle([14, 14, bw - 14, 46], radius=10, fill=(14, 116, 144, 245), outline=(250, 204, 21, 235), width=2)
            t_str = f"{lang_cfg['race_title'].format(lap=lap)}  •  {lang_cfg['race_champ']} {champ_user[:11]}"
            d.text(((bw - d.textlength(t_str, font=f_head)) / 2, 22), t_str, font=f_head, fill=(255, 255, 255, 255))

            y_cur = 58
            bar_cols = [(250, 204, 21, 235), (56, 189, 248, 230), (244, 114, 182, 225)]
            for idx, (u, pct) in enumerate(leaders_tuple[:3]):
                d.text((22, y_cur + 4), f"#{idx + 1} {u[:12]}", font=f_sub, fill=(255, 255, 255, 255))
                bx0, bx1 = 175, bw - 74
                d.rounded_rectangle([bx0, y_cur + 2, bx1, y_cur + 22], radius=8, fill=(15, 23, 42, 255), outline=(71, 85, 105, 220), width=1)
                fw = max(12, int((bx1 - bx0 - 4) * min(1.0, max(0.0, pct / 100.0))))
                d.rounded_rectangle([bx0 + 2, y_cur + 4, bx0 + 2 + fw, y_cur + 20], radius=6, fill=bar_cols[idx % 3])
                d.text((bx1 + 10, y_cur + 4), f"{int(pct)}%", font=f_sub, fill=(254, 240, 138, 255))
                y_cur += 29

            return im if is_zoom else im.resize((373, 114), Image.Resampling.BILINEAR)

        return self._lru(self.race, key, 64, _build)

    def get_ticker_bar(self, king_user, dj_user, cta_idx, custom_ticker, lang_cfg, fonts):
        key = (king_user, dj_user, cta_idx, custom_ticker)
        def _build():
            im = Image.new("RGBA", (676, 52), (0, 0, 0, 0))
            d = ImageDraw.Draw(im, "RGBA")
            d.rounded_rectangle([2, 2, 674, 50], radius=16, fill=(14, 16, 30, 228), outline=(250, 204, 21, 190), width=2)
            cta_text = custom_ticker or lang_cfg["cta_list"][cta_idx]
            parts = [
                (lang_cfg["king_lbl"] + " ", fonts["ticker_hl"], (250, 204, 21, 255)),
                (king_user + "  |  ", fonts["ticker"], (255, 255, 255, 255)),
                (lang_cfg["dj_lbl"] + " ", fonts["ticker_hl"], (192, 132, 252, 255)),
                (dj_user + "  |  ", fonts["ticker"], (255, 255, 255, 255)),
                (cta_text, fonts["ticker"], (103, 232, 249, 255)),
            ]
            total_tw = sum(d.textlength(txt, font=fnt) for txt, fnt, _ in parts)
            cx_t = max(14.0, (676.0 - total_tw) / 2.0)
            for txt, fnt, col in parts:
                d.text((cx_t, 18), txt, font=fnt, fill=col)
                cx_t += d.textlength(txt, font=fnt)
            return im
        return self._lru(self.ticker, key, 32, _build)

    def get_gift_toast(self, gift_key, head, sub, gift_icons, lang_cfg, fonts):
        key = (gift_key, head, sub)
        def _build():
            im = Image.new("RGBA", (684, 88), (0, 0, 0, 0))
            d = ImageDraw.Draw(im, "RGBA")
            d.rounded_rectangle([2, 2, 682, 86], radius=18, fill=(14, 14, 28, 240), outline=(250, 204, 21, 250), width=2)
            t_gift = gift_icons[gift_key]
            d.ellipse([16, 14, 80, 78], fill=(250, 204, 21, 45), outline=(250, 204, 21, 180), width=2)
            im.paste(t_gift, (18 + (60 - t_gift.width) // 2, 14 + (60 - t_gift.height) // 2), t_gift)
            d = ImageDraw.Draw(im, "RGBA")
            d.rounded_rectangle([92, 14, 194, 36], radius=8, fill=(225, 29, 72, 255))
            d.text((102, 18), lang_cfg["vip_focus"], font=fonts["badge"], fill=(255, 255, 255, 255))
            d.text((204, 17), head[:36], font=fonts["toast_head"], fill=(254, 240, 138, 255))
            d.text((92, 46), sub[:54], font=fonts["toast_sub"], fill=(255, 255, 255, 255))
            return im
        return self._lru(self.toast, key, 16, _build)

    def get_battle_top_hud(self, lang, lang_cfg):
        cache = self.__dict__.setdefault("_battle_hud_cache", {})
        hit = cache.get(lang)
        if hit is not None:
            return hit
        full_icons, _, coin_icon = load_gift_icons(lang_cfg)
        entry = load_battle_top_hud(lang, lang_cfg, full_icons, coin_icon)
        cache[lang] = entry
        return entry

    def get_war_top_hud(self, lang, style, lang_cfg, gift_labels=None):
        variant = "faction" if style == "faction_war" else ("spinner" if style == "spinner_clash" else "royale")
        clean_lbls = war_engine.sanitize_gift_labels(gift_labels)
        key = (lang, variant, tuple(sorted(clean_lbls.items())))
        cache = self.__dict__.setdefault("_war_hud_cache", collections.OrderedDict())
        hit = cache.get(key)
        if hit is not None:
            cache.move_to_end(key)
            return hit
        full_icons, _, coin_icon = load_gift_icons(lang_cfg)
        wlang = war_engine.WAR_LANG.get(lang, war_engine.WAR_LANG["es"])
        base_gifts = wlang["war_gifts"] if variant == "faction" else (wlang["spinner_gifts"] if variant == "spinner" else wlang["royale_gifts"])
        gifts_list = war_engine.apply_custom_gifts(base_gifts, clean_lbls)
        font_paths = {"black": FONT_BLACK, "semibold": FONT_SEMIBOLD}
        im = war_engine.build_compact_war_top_hud(
            gifts_list, full_icons, coin_icon, load_font, make_vertical_gradient_card, font_paths
        )
        cache[key] = im
        while len(cache) > 16:
            cache.popitem(last=False)
        return im

    def get_war_float_hud(self, lang, style, lang_cfg, gift_labels=None, title_override=""):
        if style == "goku_live":
            variant = "goku"
        else:
            variant = "faction" if style == "faction_war" else ("spinner" if style == "spinner_clash" else "royale")
        clean_lbls = war_engine.sanitize_gift_labels(gift_labels)
        wlang = war_engine.WAR_LANG.get(lang, war_engine.WAR_LANG["es"])
        if variant == "goku":
            def_title = "GOKU POWERS" if lang == "en" else "PODERES DE GOKU"
        elif variant == "spinner":
            def_title = "BEYBLADE POWERS" if lang == "en" else "PODERES BEYBLADE"
        else:
            def_title = wlang["widget_title"]
        title_txt = str(title_override or "").strip()[:24] or def_title
        key = (lang, variant, title_txt, tuple(sorted(clean_lbls.items())))
        cache = self.__dict__.setdefault("_war_float_cache", collections.OrderedDict())
        hit = cache.get(key)
        if hit is not None:
            cache.move_to_end(key)
            return hit
        full_icons, _, coin_icon = load_gift_icons(lang_cfg)
        if variant == "goku":
            gdef = goku_host.GOKU_GIFT_DEFAULTS.get("en" if lang == "en" else "es", goku_host.GOKU_GIFT_DEFAULTS["es"])
            base_gifts = war_engine.apply_custom_gifts(wlang["royale_gifts"], gdef)
        else:
            base_gifts = wlang["war_gifts"] if variant == "faction" else (wlang["spinner_gifts"] if variant == "spinner" else wlang["royale_gifts"])
        gifts_list = war_engine.apply_custom_gifts(base_gifts, clean_lbls)
        font_paths = {"black": FONT_BLACK, "semibold": FONT_SEMIBOLD}
        im = war_engine.build_floating_gift_window(
            gifts_list, title_txt, full_icons, coin_icon, load_font, font_paths
        )
        cache[key] = im
        while len(cache) > 16:
            cache.popitem(last=False)
        return im

    def get_battle_scoreboard_hud(self, style, round_num, sec_left, alive_cnt, total_cnt, leader_user, leader_stat, lang_cfg, fonts):
        sec_i = max(0, int(round(sec_left)))
        key = (style, int(round_num), sec_i, int(alive_cnt), int(total_cnt), leader_user[:14], str(leader_stat)[:18])
        cache = self.__dict__.setdefault("_scoreboard_cache", collections.OrderedDict())
        f_title = fonts.get("badge", fonts["hype"])
        f_sub = fonts.get("ticker", fonts["hype"])
        f_hl = fonts.get("ticker_hl", fonts["viewers"])

        def _build():
            im = Image.new("RGBA", (544, 52), (0, 0, 0, 0))
            d = ImageDraw.Draw(im, "RGBA")
            if style == "arena_royale":
                badge_txt, col, bdr = f"PVP R{round_num}", (244, 63, 94), (0, 242, 254)
                stat_txt = f"VIVOS {alive_cnt}/{total_cnt}  •  {sec_i}s"
            elif style == "king_duel":
                badge_txt, col, bdr = "REY ARENA", (250, 204, 21), (250, 204, 21)
                stat_txt = f"RETADORES {alive_cnt}  •  {sec_i}s"
            elif style == "spinner_clash":
                badge_txt, col, bdr = f"TROMPOS R{round_num}", (56, 189, 248), (168, 85, 247)
                stat_txt = f"EN ARENA {alive_cnt}/{total_cnt}  •  {sec_i}s"
            else:
                badge_txt, col, bdr = "CLUB VIP", (236, 72, 153), (250, 204, 21)
                stat_txt = f"ESCUDO {sec_i}s  •  VIP {alive_cnt}"

            d.rounded_rectangle([1, 1, 542, 50], radius=14, fill=(10, 14, 28, 228), outline=(*bdr, 215), width=2)
            bw = int(max(78, d.textlength(badge_txt, font=f_title) + 18))
            d.rounded_rectangle([8, 6, 8 + bw, 24], radius=7, fill=(*col, 245))
            t_col = (15, 23, 42, 255) if style == "king_duel" else (255, 255, 255, 255)
            d.text((16, 9), badge_txt, font=f_title, fill=t_col)
            d.text((16 + bw, 8), stat_txt, font=f_sub, fill=(226, 232, 240, 255))

            draw_crown_vector(d, 20, 37, scale=0.52, fill=(250, 204, 21, 255))
            d.text((34, 29), f"{leader_user[:14]}  •  {leader_stat}", font=f_hl, fill=(254, 240, 138, 255))
            return im

        return self._lru(cache, key, 48, _build)

    def get_club_scoreboard_hud(self, king_user, queen_user, shield_rem, active_cnt, lang_cfg, fonts):
        return self.get_battle_scoreboard_hud(
            "club_plaza", 1, shield_rem, active_cnt, MAX_RING_SLOTS,
            king_user, f"REINA {queen_user[:12]}", lang_cfg, fonts,
        )


class DanceWorldState:
    def __init__(self, lang="en", ambient_bots=True, style="faction_war", goal_target=500, team_a="", team_b="", gift_hud_mode="floating", gift_hud_pos="bottom_right", gift_hud_title="", gift_labels=None, vtuber_profile="default", on_sfx=None, on_tts=None, on_music_intensity=None):
        self.lock = threading.Lock()
        self.lang = lang if lang in LANG_PACK else "en"
        self.lang_cfg = LANG_PACK[self.lang]
        self.ambient_bots = bool(ambient_bots)
        self.style = normalize_style(style)
        self.gift_hud_mode = war_engine.normalize_gift_hud_mode(gift_hud_mode)
        self.gift_hud_pos = war_engine.normalize_gift_hud_pos(gift_hud_pos)
        self.gift_hud_title = str(gift_hud_title or "").strip()[:24]
        self.gift_labels = war_engine.sanitize_gift_labels(gift_labels)
        self.on_sfx = on_sfx
        self.live_viewers = 0
        self.total_likes_by_user = collections.OrderedDict()
        self.custom_ticker = ""

        # Monetization & Goal Tracking
        self.donor_totals = collections.Counter()
        self.goal_coins = 0
        self.goal_target = max(100, int(goal_target))
        self.king_shield_until = -999.0

        # Hype Meter & Fever Mode
        self.hype_pct = 42.0
        self.last_hype_tick = time.monotonic()
        self.last_sim_tick = self.last_hype_tick
        self.fever_until = -999.0
        self.start_time = self.last_hype_tick

        # 3D Faction War Simulation State
        self.war3d = war_engine.WarBattlefield3D(
            lang=self.lang, team_a=team_a, team_b=team_b,
            ambient_bots=bool(ambient_bots), now=self.start_time,
            on_sfx=on_sfx, on_tts=on_tts, on_music_intensity=on_music_intensity,
        )
        # Interactive Anime Goku Live Host State
        self.goku = goku_host.GokuHostState(lang=self.lang, on_sfx=on_sfx, on_tts=on_tts)
        # Photorealistic Google Flow / Veo 3 AI VTuber State
        self.vtuber = vtuber_flow.VtuberFlowState(profile_id=vtuber_profile, lang=self.lang, on_sfx=on_sfx)

        arena_cx, arena_cy = HD_W // 2, 1215
        self.arena_cx = arena_cx
        self.arena_cy = arena_cy
        self.dj_x = HD_W // 2 + 340
        self.dj_y = 615

        self.ring_coords = []
        for i in range(MAX_RING_SLOTS):
            ang = (i / MAX_RING_SLOTS) * 2.0 * math.pi + 0.68 * math.pi
            self.ring_coords.append((
                int(arena_cx + math.cos(ang) * 385),
                int(arena_cy + math.sin(ang) * 280),
            ))

        self.ring_dancers = [None] * MAX_RING_SLOTS
        self.tag_cache = collections.OrderedDict()
        self.jumbotron_cache = collections.OrderedDict()
        self.ejected = []
        self.spotlight_slot = 0

        # Autonomous Battle Arena State (shared across arena_royale, king_duel, spinner_clash)
        self.fighters = []
        self.combat_fx = []
        self.kill_totals = collections.Counter()
        self.round_num = 1
        self.stadium_idx = 0
        self.round_duration = 65.0 if self.style == "spinner_clash" else 75.0
        self.round_start = self.last_hype_tick
        self.next_arena_event_t = self.last_hype_tick + 6.5
        self.last_round_winner = "@dj_hades"
        self.king_streak = 0
        self.arena_king_user = AMBIENT_BOT_HANDLES[0] if ambient_bots else "@dj_hades"
        self.wave_idx = 1
        self.storm_radius = war_engine.ARENA_MAX_STORM_R
        self.storm_extra_shrink = 0.0
        self.arena_dmg_mult = 1.0
        self.arena_dmg_mult_until = -999.0
        self.last_king_rage_t = -999.0

        # Center Throne (#1 King, #2 Queen) & DJ Booth for Club Plaza
        self.king = self._make_dancer("@dj_hades", "spiderman_iron", (250, 204, 21), role="king", gold=True, vip=True, is_bot=True)
        self.king["shield_power"] = 100
        self.queen = self._make_dancer("@mia_queen", "miku_mmd", (236, 72, 153), role="vip", gold=False, vip=True, is_bot=True)
        self.dj = self._make_dancer("@dj_9x", "batman_floss", (56, 189, 248), role="vip", gold=False, vip=True, is_bot=True)

        if ambient_bots:
            bot_total = 6 if self.style == "spinner_clash" else 10
            for i in range(10):
                handle = AMBIENT_BOT_HANDLES[i % len(AMBIENT_BOT_HANDLES)]
                model_key = MODERN_CATALOG[(i + 1) % len(MODERN_CATALOG)][0]
                col = ACCENT_COLORS[i % len(ACCENT_COLORS)]
                d = self._make_dancer(handle, model_key, col, role="king" if i == 0 else "normal", gold=(i == 0), vip=(i == 0), is_bot=True)
                d["joined_at"] = -10.0
                if i < MAX_RING_SLOTS:
                    self.ring_dancers[i] = d
                if i < bot_total:
                    is_kd_king = (i == 0 and self.style == "king_duel")
                    f = self._make_fighter(handle, model_key, col, idx=i, is_bot=True, is_king=is_kd_king)
                    self.fighters.append(f)

        # Priority gift camera cue: {t0, t1, tx, ty, tz, gift_key, head, sub}
        self.camera_cue = None
        self.ui_cache = RenderUICache()

    def _norm_user(self, raw):
        u = str(raw or "viewer").strip().lstrip("@").strip()
        return f"@{(u or 'viewer')[:16]}"

    def _get_tag_pair(self, username, accent_rgb, role="normal", is_vip=False, chat_text=None):
        key = (username, accent_rgb, role, is_vip, chat_text or "")
        hit = self.tag_cache.get(key)
        if hit is not None:
            self.tag_cache.move_to_end(key)
            return hit
        self.tag_cache[key] = make_user_pill(username, accent_rgb, role_type=role, is_vip=is_vip, chat_text=chat_text)
        while len(self.tag_cache) > 250:
            self.tag_cache.popitem(last=False)
        return self.tag_cache[key]

    def _make_dancer(self, username, model_key, color, role="normal", gold=False, vip=False, is_bot=False):
        now = time.monotonic()
        return {
            "user": username,
            "model": model_key,
            "color": color,
            "role": role,
            "gold": gold,
            "vip": vip,
            "is_bot": is_bot,
            "team": "red",
            "joined_at": now,
            "last_active": now,
            "fireworks_at": -999.0,
            "turbo_until": -999.0,
            "chat_text": None,
            "chat_until": -999.0,
            "score": 0,
        }

    def _sync_fighter_legacy_xy(self, f):
        lx, ly = war_engine.xz_to_legacy_xy(f["wx"], f["wz"], self.arena_cx, self.arena_cy - 15.0)
        f["x"] = lx
        f["y"] = ly
        f["vx"] = f["wvx"] * (415.0 / war_engine.WORLD_HALF_R)
        f["vy"] = f["wvz"] * (305.0 / war_engine.WORLD_HALF_R)

    def _safe_arena_spawn_xz(self, ang, r_want, rad=0.80):
        best_wx, best_wz = math.cos(ang) * r_want, math.sin(ang) * r_want
        best_clear = -1e9
        for attempt in range(12):
            cand_ang = ang + attempt * 0.5236  # ~30° golden step search
            cand_r = r_want - (attempt % 3) * 0.55
            wx = math.cos(cand_ang) * max(1.6, cand_r)
            wz = math.sin(cand_ang) * max(1.6, cand_r)
            if self.style == "arena_royale":
                for bx, bz, hx, hz in war_engine.ARENA_ROYALE_BUNKERS:
                    wx, wz, _, _, _ = war_engine.resolve_circle_aabb(wx, wz, rad + 0.15, bx, bz, hx, hz)
                lim = max(1.5, self.storm_radius - rad - 0.25)
                d = math.hypot(wx, wz)
                if d > lim:
                    wx, wz = (wx / d) * lim, (wz / d) * lim
            elif self.style == "spinner_clash":
                lim = max(1.2, war_engine.SPINNER_BOWL_WALL_R - rad - 0.25)
                d = math.hypot(wx, wz)
                if d > lim:
                    wx, wz = (wx / d) * lim, (wz / d) * lim
            elif self.style == "king_duel":
                d = max(1e-4, math.hypot(wx, wz))
                r_c = max(war_engine.KING_MOAT_R + 0.35, min(war_engine.KING_OUTER_R - rad, d))
                wx, wz = (wx / d) * r_c, (wz / d) * r_c
            min_gap = 999.0
            for ex in self.fighters:
                if not ex.get("alive"):
                    continue
                gap = math.hypot(wx - ex.get("wx", 0.0), wz - ex.get("wz", 0.0)) - (rad + 0.90)
                if gap < min_gap:
                    min_gap = gap
            if min_gap >= 0.15:
                return wx, wz
            if min_gap > best_clear:
                best_clear = min_gap
                best_wx, best_wz = wx, wz
        return best_wx, best_wz

    @staticmethod
    def _beyblade_profile_for_user(username):
        """100% deterministic unique Beyblade archetype + vivid anime color per @user."""
        low = str(username or "@viewer").lower()
        h = 2166136261
        for ch in low:
            h = ((h ^ ord(ch)) * 16777619) & 0xFFFFFFFF
        btype = war_engine.BEYBLADE_ARCHETYPES[h % len(war_engine.BEYBLADE_ARCHETYPES)]
        pal = war_engine.BEYBLADE_PALETTE_255[(h // 7) % len(war_engine.BEYBLADE_PALETTE_255)]
        return btype, pal

    def _make_fighter(self, username, model_key, color, idx=0, is_bot=False, is_king=False):
        now = time.monotonic()
        bey_type, bey_col = self._beyblade_profile_for_user(username)
        if self.style == "spinner_clash" and not is_king:
            color = bey_col
        ang = (idx / 10.0) * math.tau + 0.31
        if is_king:
            wx, wz = 0.0, 0.0
            wvx, wvz = 0.0, 0.0
        else:
            r_spawn = 4.55 if self.style == "spinner_clash" else (4.85 if self.style == "king_duel" else (4.65 + (idx % 2) * 0.65))
            wx, wz = self._safe_arena_spawn_xz(ang, r_spawn, rad=0.85)
            tang = ang + math.pi * 0.5
            wvx = math.cos(tang) * (7.2 if self.style == "spinner_clash" else 3.0)
            wvz = math.sin(tang) * (7.2 if self.style == "spinner_clash" else 3.0)

        if is_king and self.style == "king_duel":
            max_hp = 2200.0
        elif self.style == "arena_royale":
            max_hp = 340.0
        elif self.style == "spinner_clash":
            base_sp_hp = 375.0 if bey_type == "bey_defense" else (345.0 if bey_type == "bey_balance" else 325.0)
            max_hp = base_sp_hp if not is_bot else base_sp_hp * 0.85
        else:
            max_hp = 180.0
        seed = sum(ord(c) for c in username)
        veh_type = "artillery" if (seed % 4 == 2) else "tank"
        hull_yaw = math.atan2(wvx, wvz) if (abs(wvx) + abs(wvz) > 1e-3) else math.atan2(-wx, -wz)
        chute_idx = int(round((math.atan2(wz, wx) - math.pi * 0.25) / (math.pi * 0.5))) % 4
        launch_ang = chute_idx * (math.pi * 0.5) + math.pi * 0.25
        base_rpm = 1880.0 if bey_type == "bey_stamina" else 1720.0
        f = {
            "user": username,
            "model": model_key,
            "color": color,
            "bey_type": bey_type,
            "veh_type": veh_type,
            "role": "king" if is_king else "normal",
            "gold": is_king,
            "vip": is_king,
            "is_bot": is_bot,
            "wx": float(wx),
            "wz": float(wz),
            "wvx": float(wvx),
            "wvz": float(wvz),
            "hull_yaw": hull_yaw,
            "aim_yaw": math.atan2(-wx, -wz) if not is_king else 0.0,
            "orbit_ang": float(ang),
            "hp": max_hp,
            "max_hp": max_hp,
            "atk": 48.0 if (is_king and self.style == "king_duel") else 24.0,
            "speed": 4.35,
            "scale_mult": 1.38 if is_king else (1.08 if (self.style == "spinner_clash" and not is_bot) else 1.0),
            "alive": True,
            "kills": 0,
            "score": 0,
            "joined_at": now,
            "last_active": now,
            "fireworks_at": -999.0,
            "turbo_until": -999.0,
            "shield_until": -999.0,
            "laser_until": -999.0,
            "titan_until": -999.0,
            "hit_until": -999.0,
            "launch_until": (now + 0.85) if (self.style == "spinner_clash" and not is_bot) else -999.0,
            "launch_ang": launch_ang,
            "x_dash_until": -999.0,
            "x_dash_cd": now + random.uniform(0.8, 2.4),
            "attack_cd": random.uniform(0.10, 0.35),
            "clash_cd": 0.0,
            "respawn_at": -999.0,
            "spinner_angle": (idx * 37.0) % 360.0,
            "spinner_rpm": base_rpm + float((seed % 6) * 55),
            "spinner_tier": 1,
            "chat_text": None,
            "chat_until": -999.0,
        }
        self._sync_fighter_legacy_xy(f)
        return f

    def _add_hype(self, amount, now):
        if now < self.fever_until:
            self.fever_until = min(now + 5.5, self.fever_until + amount * 0.015)
            return
        self.hype_pct += amount
        if self.hype_pct >= 100.0:
            self.hype_pct = 100.0
            self.fever_until = now + 5.0
            self.king["fireworks_at"] = now
            self.queen["fireworks_at"] = now
            self.dj["fireworks_at"] = now
            for d in self.ring_dancers:
                if d:
                    d["turbo_until"] = now + 5.0
            for f in self.fighters:
                if f["alive"]:
                    f["turbo_until"] = max(f["turbo_until"], now + 4.5)

    def _push_fx(self, fx_type, now, dur=0.55, **kw):
        if len(self.combat_fx) >= 48:
            self.combat_fx.pop(0)
        item = {"type": fx_type, "t0": now, "t1": now + dur}
        item.update(kw)
        self.combat_fx.append(item)

    def _find_ring_user(self, uname):
        low = uname.lower()
        for idx, d in enumerate(self.ring_dancers):
            if d and d["user"].lower() == low:
                return idx, d
        return -1, None

    def _pick_ring_slot(self, now):
        for i, d in enumerate(self.ring_dancers):
            if d is None:
                return i
        bots = [(d["last_active"], i) for i, d in enumerate(self.ring_dancers) if d and d["is_bot"]]
        if bots:
            bots.sort()
            return bots[0][1]
        reals = [(d["score"], d["last_active"], i) for i, d in enumerate(self.ring_dancers) if d]
        reals.sort()
        return reals[0][2]

    def _ensure_on_ring(self, uname, now):
        idx, d = self._find_ring_user(uname)
        if d is not None:
            d["is_bot"] = False
            d["last_active"] = now
            return idx, d
        slot = self._pick_ring_slot(now)
        seed = sum(ord(c) for c in uname)
        model_key = MODERN_CATALOG[seed % len(MODERN_CATALOG)][0]
        color = ACCENT_COLORS[seed % len(ACCENT_COLORS)]
        new_d = self._make_dancer(uname, model_key, color, role="normal", is_bot=False)
        self.ring_dancers[slot] = new_d
        self.spotlight_slot = slot
        return slot, new_d

    def _retire_excess_spinner_bots(self):
        """Yields bot slots immediately when real viewers enter so the Beystadium stays crisp & readable!"""
        if self.style != "spinner_clash":
            return
        alive_humans = sum(1 for item in self.fighters if item["alive"] and not item.get("is_bot"))
        max_total = 7
        alive_bots = [item for item in self.fighters if item["alive"] and item.get("is_bot")]
        while alive_bots and (alive_humans + len(alive_bots)) > max_total:
            victim_b = min(alive_bots, key=lambda x: x.get("hp", 0.0))
            victim_b["alive"] = False
            victim_b["hp"] = 0.0
            self.war3d.spinner_trails.pop(victim_b["user"], None)
            alive_bots.remove(victim_b)

    def _trigger_bey_launch_fx(self, f, now):
        """Fires the iconic 3D Ripcord Launcher Ramp drop-in + audio cue for a real viewer!"""
        if self.style != "spinner_clash":
            return
        chute_idx = int(round((math.atan2(f["wz"], f["wx"]) - math.pi * 0.25) / (math.pi * 0.5))) % 4
        f["launch_ang"] = chute_idx * (math.pi * 0.5) + math.pi * 0.25
        f["launch_until"] = now + 0.85
        f["spinner_rpm"] = max(f.get("spinner_rpm", 1800.0), 2250.0)
        f["turbo_until"] = max(f["turbo_until"], now + 4.0)
        f["scale_mult"] = max(f["scale_mult"], 1.08)
        self._retire_excess_spinner_bots()
        wy = war_engine.wr.spinner_bowl_height(f["wx"], f["wz"]) + 1.15
        self.war3d._push_popup(f["wx"], wy, f["wz"], "¡LET IT RIP!", war_engine.GOLD_255, now, dur=1.05)
        self.war3d.emit_sfx("bey_launch", now, gain=0.82, min_gap=0.35)

    def _check_beyblade_evolution(self, f, now):
        """100% Automatic Beyblade Evolution (Nv.1 -> Nv.2 -> Nv.3 Legend) from Likes, Kills, or Gifts!"""
        if self.style != "spinner_clash" or f.get("is_bot"):
            return
        low = f["user"].lower()
        likes = self.total_likes_by_user.get(low, 0)
        coins = self.donor_totals.get(f["user"], 0)
        kos = f.get("kills", 0)
        cur_tier = int(f.get("spinner_tier", 1))
        want_tier = cur_tier
        if coins >= 30 or likes >= 36 or kos >= 4:
            want_tier = max(want_tier, 3)
        elif coins >= 5 or likes >= 10 or kos >= 2:
            want_tier = max(want_tier, 2)
        if want_tier > cur_tier:
            f["spinner_tier"] = want_tier
            if want_tier >= 3:
                f["max_hp"] = max(f["max_hp"], 560.0)
                f["hp"] = max(f["hp"] + 160.0, f["max_hp"] * 0.90)
                f["scale_mult"] = max(f["scale_mult"], 1.50)
                f["spinner_rpm"] = max(f["spinner_rpm"], 3150.0)
                lbl_evo = "BEY LEGEND NV.3!"
                col_evo = war_engine.GOLD_255
                self.war3d.emit_sfx("titan", now, gain=0.85, min_gap=0.35)
            else:
                f["max_hp"] = max(f["max_hp"], 430.0)
                f["hp"] = min(f["max_hp"], f["hp"] + 110.0)
                f["scale_mult"] = max(f["scale_mult"], 1.26)
                f["spinner_rpm"] = max(f["spinner_rpm"], 2650.0)
                lbl_evo = "EVOLUCION NV.2!"
                col_evo = war_engine.CYAN_255
                self.war3d.emit_sfx("shield_up", now, gain=0.80, min_gap=0.30)
            wy_e = war_engine.wr.spinner_bowl_height(f["wx"], f["wz"]) + 1.25
            self.war3d._push_popup(f["wx"], wy_e, f["wz"], lbl_evo, col_evo, now, dur=1.15)
            self.war3d._push_vfx("ring", f["wx"], wy_e - 0.85, f["wz"], war_engine.GOLD_GL, now, dur=0.65, max_r=2.8)
            self.war3d._push_kill_feed(f"{f['user'][:10]} -> {lbl_evo}", col_evo, now)

    def _ensure_fighter(self, uname, now, revive=False):
        low = uname.lower()
        for idx, f in enumerate(self.fighters):
            if f["user"].lower() == low:
                was_bot = bool(f.get("is_bot"))
                was_dead = not f["alive"]
                f["is_bot"] = False
                f["last_active"] = now
                if self.style == "spinner_clash":
                    btype, bcol = self._beyblade_profile_for_user(uname)
                    f["bey_type"] = btype
                    f["color"] = bcol
                if revive and was_dead:
                    f["alive"] = True
                    f["hp"] = f["max_hp"]
                    f["joined_at"] = now
                    ang = random.uniform(0.0, math.tau)
                    r_rev = 4.45 if self.style == "spinner_clash" else (4.9 if self.style == "king_duel" else min(4.6, self.storm_radius - 1.1))
                    f["wx"], f["wz"] = self._safe_arena_spawn_xz(ang, max(1.6, r_rev), rad=0.85)
                    f["orbit_ang"] = ang
                    if self.style == "spinner_clash":
                        tang = ang + math.pi * 0.5
                        f["wvx"] = math.cos(tang) * 8.2
                        f["wvz"] = math.sin(tang) * 8.2
                        self._trigger_bey_launch_fx(f, now)
                    self._sync_fighter_legacy_xy(f)
                elif was_bot and self.style == "spinner_clash":
                    self._trigger_bey_launch_fx(f, now)
                return idx, f

        seed = sum(ord(c) for c in uname)
        model_key = MODERN_CATALOG[seed % len(MODERN_CATALOG)][0]
        color = ACCENT_COLORS[seed % len(ACCENT_COLORS)]
        max_pool = 8 if self.style == "spinner_clash" else 12

        if len(self.fighters) < max_pool:
            nf = self._make_fighter(uname, model_key, color, idx=len(self.fighters), is_bot=False)
            self.fighters.append(nf)
            if self.style == "spinner_clash":
                self._trigger_bey_launch_fx(nf, now)
            return len(self.fighters) - 1, nf

        bot_cands = [(not f["alive"], f["last_active"], i) for i, f in enumerate(self.fighters) if f["is_bot"]]
        if bot_cands:
            bot_cands.sort(key=lambda it: (not it[0], it[1]))
            slot = bot_cands[0][2]
        else:
            real_cands = [(f["score"], f["last_active"], i) for i, f in enumerate(self.fighters) if f["user"].lower() != self.arena_king_user.lower()]
            real_cands.sort()
            slot = real_cands[0][2] if real_cands else 0

        nf = self._make_fighter(uname, model_key, color, idx=slot, is_bot=False)
        self.fighters[slot] = nf
        if self.style == "spinner_clash":
            self._trigger_bey_launch_fx(nf, now)
        return slot, nf

    def _bound_counters(self):
        if len(self.donor_totals) > 600:
            self.donor_totals = collections.Counter(dict(self.donor_totals.most_common(300)))
        if len(self.kill_totals) > 600:
            self.kill_totals = collections.Counter(dict(self.kill_totals.most_common(300)))

    def _crown_new_king(self, new_king, now, banner_sub=None, min_hp=2200.0):
        """Cleanly transfers the Golden Citadel crown in king_duel and evicts the old King to the outer ring."""
        if not banner_sub:
            banner_sub = "NEW CITADEL KING!" if self.lang == "en" else "NUEVO REY DE LA FORTALEZA!"
        old_low = self.arena_king_user.lower()
        new_low = new_king["user"].lower()
        if old_low != new_low:
            for prev in self.fighters:
                if prev["user"].lower() == old_low and prev is not new_king:
                    prev["role"] = "normal"
                    prev["gold"] = False
                    prev["titan_until"] = -999.0
                    prev["scale_mult"] = 1.0
                    prev["max_hp"] = 180.0
                    prev["hp"] = min(prev["hp"], 180.0) if prev["alive"] else 0.0
                    prev["atk"] = 24.0
                    # Eject previous King cleanly out to the outer siege ring so 2 Titans NEVER overlap!
                    evict_ang = random.uniform(0.0, math.tau)
                    prev["orbit_ang"] = evict_ang
                    prev["wx"], prev["wz"] = math.cos(evict_ang) * 5.15, math.sin(evict_ang) * 5.15
                    prev["wvx"], prev["wvz"] = 0.0, 0.0
                    self._sync_fighter_legacy_xy(prev)
            self.king_streak = 1
            self.war3d.push_arena_victory(new_king["user"], banner_sub, now, dur=2.2)
            kf_lbl = "NEW KING" if self.lang == "en" else "NUEVO REY"
            self.war3d._push_kill_feed(f"{kf_lbl}: {new_king['user'][:12]}!", war_engine.GOLD_255, now)
            self.war3d.emit_sfx("victory", now, gain=0.84, min_gap=1.2)
            self.war3d.emit_tts("new_king", now, priority=2, min_gap=8.0, user=new_king["user"].lstrip("@")[:16])
        self.arena_king_user = new_king["user"]
        new_king["alive"] = True
        new_king["role"] = "king"
        new_king["gold"] = True
        new_king["vip"] = True
        new_king["max_hp"] = max(new_king["max_hp"], float(min_hp))
        new_king["hp"] = new_king["max_hp"]
        new_king["atk"] = 48.0
        new_king["scale_mult"] = max(1.38, min(1.52, new_king["scale_mult"]))
        new_king["wx"], new_king["wz"] = 0.0, 0.0
        new_king["wvx"], new_king["wvz"] = 0.0, 0.0
        self._sync_fighter_legacy_xy(new_king)
        self.war3d._trigger_shake(0.65, now, dur=0.45)
        self.war3d._push_vfx("explosion", 0.0, 1.4, 0.0, war_engine.GOLD_GL, now, dur=0.65, max_r=2.8)
        self._push_fx("shockwave", now, dur=0.75, wx=0.0, wz=0.0, x=self.arena_cx, y=self.arena_cy - 15, max_r=240.0, color=(250, 204, 21))

    def _reset_battle_round(self, now, winner_name=None, winner_stat=""):
        if winner_name and self.style in ("arena_royale", "spinner_clash"):
            def_stat = f"ROUND #{self.round_num} WON!" if self.lang == "en" else f"RONDA #{self.round_num} GANADA!"
            stat_txt = winner_stat or def_stat
            self.war3d.push_arena_victory(winner_name, stat_txt, now, dur=2.6)
            self.war3d.emit_sfx("victory", now, gain=0.88, min_gap=1.0)
            self.war3d.emit_music_intensity(0.55, now)
            self.war3d.emit_tts("arena_victory", now, priority=2, min_gap=6.0, winner=winner_name.lstrip("@")[:16])
        self.round_num += 1
        self.round_duration = 65.0 if self.style == "spinner_clash" else 75.0
        if self.style == "spinner_clash":
            self.stadium_idx = (self.round_num - 1) % len(war_engine.wr.SPINNER_STADIUMS)
            st_m = war_engine.wr.SPINNER_STADIUMS[self.stadium_idx]
            is_en = (self.lang == "en")
            st_title = f"STADIUM #{self.stadium_idx + 1}: {st_m['name_en']}" if is_en else f"CAMPO #{self.stadium_idx + 1}: {st_m['name_es']}"
            st_sub = st_m["sub_en"] if is_en else st_m["sub_es"]
            self.war3d._push_banner(st_title, st_sub, st_m["badge_rgb"], now, dur=4.2)
            self.war3d.burst_parts.clear()
        self.round_start = now
        self.next_arena_event_t = now + 6.5
        self.storm_radius = war_engine.ARENA_MAX_STORM_R
        self.storm_extra_shrink = 0.0
        if winner_name:
            self.last_round_winner = winner_name
        self.war3d.spinner_trails.clear()
        self.war3d.craters.clear()
        self.war3d.supply_drop = None
        self.war3d.next_supply_t = now + 3.0
        n = max(1, len(self.fighters))
        ch_idx = 0
        n_ch = max(1, n - (1 if self.style == "king_duel" else 0))
        base_hp = 340.0 if self.style == "arena_royale" else (335.0 if self.style == "spinner_clash" else 180.0)
        for i, f in enumerate(self.fighters):
            is_excess_bot = (self.style == "spinner_clash" and f.get("is_bot") and i >= 6 and sum(1 for x in self.fighters if not x.get("is_bot")) > 0)
            f["alive"] = not is_excess_bot
            f["joined_at"] = now
            f["respawn_at"] = -999.0
            f["attack_cd"] = random.uniform(0.08, 0.30)
            f["clash_cd"] = 0.0
            f["x_dash_until"] = -999.0
            f["x_dash_cd"] = now + random.uniform(0.8, 2.5)
            is_kd_king = (self.style == "king_duel" and f["user"].lower() == self.arena_king_user.lower())
            if is_kd_king:
                f["max_hp"] = 2200.0
                f["hp"] = 2200.0
                f["atk"] = 48.0
                f["role"], f["gold"], f["vip"], f["scale_mult"] = "king", True, True, 1.38
                f["wx"], f["wz"], f["wvx"], f["wvz"] = 0.0, 0.0, 0.0, 0.0
                f["aim_yaw"] = 0.0
            else:
                ang = (ch_idx / n_ch) * math.tau + (self.round_num * 0.42)
                ch_idx += 1
                f["orbit_ang"] = ang
                if self.style == "spinner_clash":
                    btype, bcol = self._beyblade_profile_for_user(f["user"])
                    f["bey_type"] = btype
                    f["color"] = bcol
                    s_tier = int(f.get("spinner_tier", 1))
                    tier_hp = 560.0 if s_tier >= 3 else (430.0 if s_tier == 2 else (base_hp if not f.get("is_bot") else base_hp * 0.85))
                    f["max_hp"] = tier_hp
                    f["hp"] = tier_hp if f["alive"] else 0.0
                else:
                    f["max_hp"] = base_hp
                    f["hp"] = base_hp
                f["atk"] = 24.0
                f["speed"] = 4.35
                if now >= f["titan_until"]:
                    if self.style == "spinner_clash":
                        st_s = int(f.get("spinner_tier", 1))
                        f["scale_mult"] = 1.50 if st_s >= 3 else (1.26 if st_s == 2 else (1.08 if not f.get("is_bot") else 0.94))
                    else:
                        f["scale_mult"] = 1.12 if f["vip"] else 1.0
                    f["gold"] = False
                    f["role"] = "vip" if f["vip"] else "normal"
                r_spawn = 4.45 if self.style == "spinner_clash" else (4.85 if self.style == "king_duel" else 4.95)
                f["wx"], f["wz"] = self._safe_arena_spawn_xz(ang, r_spawn, rad=0.85)
                tang = ang + math.pi * 0.5
                f["wvx"] = math.cos(tang) * (8.0 if self.style == "spinner_clash" else 3.0)
                f["wvz"] = math.sin(tang) * (8.0 if self.style == "spinner_clash" else 3.0)
                f["hull_yaw"] = math.atan2(f["wvx"], f["wvz"])
                f["aim_yaw"] = math.atan2(-f["wx"], -f["wz"])
                if self.style == "spinner_clash" and not f.get("is_bot") and f["alive"]:
                    chute_idx = int(round((math.atan2(f["wz"], f["wx"]) - math.pi * 0.25) / (math.pi * 0.5))) % 4
                    f["launch_ang"] = chute_idx * (math.pi * 0.5) + math.pi * 0.25
                    f["launch_until"] = now + 0.80
            seed = sum(ord(c) for c in f["user"])
            champ_bonus = 300.0 if (self.style == "spinner_clash" and self.stadium_idx == 4) else 0.0
            f["spinner_rpm"] = 1750.0 + float((seed % 6) * 60) + champ_bonus
            self._sync_fighter_legacy_xy(f)
        if self.style == "spinner_clash":
            self._retire_excess_spinner_bots()
            self.war3d.emit_sfx("bey_launch", now, gain=0.78, min_gap=0.4)
        self._push_fx("shockwave", now, dur=0.85, wx=0.0, wz=0.0, x=self.arena_cx, y=self.arena_cy - 15, max_r=360.0, color=(0, 242, 254))

    def _apply_damage(self, attacker, victim, raw_dmg, now, knock=2.8, is_rim_ko=False):
        if not victim["alive"]:
            return 0.0
        dmg = float(raw_dmg)
        if now < self.arena_dmg_mult_until:
            dmg *= self.arena_dmg_mult
        if now < victim["shield_until"]:
            dmg *= 0.28
        victim["hp"] -= dmg
        victim["hit_until"] = now + 0.18

        dx = victim["wx"] - attacker["wx"]
        dz = victim["wz"] - attacker["wz"]
        dist = max(0.05, math.hypot(dx, dz))
        nx, nz = dx / dist, dz / dist
        if not (self.style == "king_duel" and victim["user"].lower() == self.arena_king_user.lower()):
            victim["wvx"] += nx * knock
            victim["wvz"] += nz * knock

        if self.style == "spinner_clash":
            # Dynamic RPM stamina transfer on real Beyblade hits!
            victim["spinner_rpm"] = max(520.0, victim["spinner_rpm"] - dmg * 3.8)
            attacker["spinner_rpm"] = min(4800.0, attacker["spinner_rpm"] + dmg * 2.2)

        if victim["hp"] <= 0:
            victim["hp"] = 0.0
            victim["alive"] = False
            victim["respawn_at"] = now + (1.7 if self.style == "king_duel" else 999.0)
            attacker["kills"] += 1
            attacker["score"] += 25
            attacker["hp"] = min(attacker["max_hp"], attacker["hp"] + (65.0 if self.style == "king_duel" else 55.0))
            attacker["fireworks_at"] = now
            self.kill_totals[attacker["user"]] += 1

            wx_v, wz_v = victim["wx"], victim["wz"]
            self._sync_fighter_legacy_xy(victim)
            self.war3d._trigger_shake(0.55, now, dur=0.32)
            self._push_fx("shockwave", now, dur=0.62, wx=wx_v, wz=wz_v, x=victim["x"], y=victim["y"], max_r=175.0, color=(244, 63, 94))
            self._push_fx("text", now, dur=0.90, x=victim["x"], y=victim["y"] - 85, text="K.O.!", color=(250, 204, 21))

            if self.style == "spinner_clash":
                self.war3d.spinner_trails.pop(victim["user"], None)
                wy_v = war_engine.wr.spinner_bowl_height(wx_v, wz_v)
                v_col_gl = war_engine._rgb255_to_gl(victim["color"])
                v_sc = war_engine.spinner_visual_scale(victim["scale_mult"])
                v_mesh = "bey_legend" if int(victim.get("spinner_tier", 1)) >= 3 else str(victim.get("bey_type") or "bey_attack")
                self.war3d._push_vfx("explosion", wx_v, wy_v + 0.55, wz_v, v_col_gl, now, dur=0.68, max_r=2.3)
                self.war3d._push_vfx("ring", wx_v, wy_v + 0.22, wz_v, war_engine.GOLD_GL, now, dur=0.60, max_r=3.1)
                if is_rim_ko or math.hypot(wx_v, wz_v) > 4.65:
                    lbl = "RING-OUT!"
                    self.war3d.push_ring_out(wx_v, wy_v, wz_v, v_col_gl, v_sc, now, dir_x=nx, dir_z=nz, label=lbl, bey_mesh=v_mesh)
                else:
                    lbl = "BURST FINISH!"
                    self.war3d.push_burst_finish(wx_v, wy_v, wz_v, v_col_gl, v_sc, now)
                    self._push_fx("sparks", now, dur=0.52, wx=wx_v, wz=wz_v, color=victim["color"])
                self._check_beyblade_evolution(attacker, now)
                self.war3d._push_kill_feed(f"{lbl} {attacker['user'][:9]} > {victim['user'][:9]}", attacker["color"], now)
                self.war3d.emit_tts("burst_ko", now, priority=1, min_gap=12.0, user=attacker["user"].lstrip("@")[:16])
            else:
                self.war3d.emit_sfx("explosion", now, gain=0.80, min_gap=0.16)
                self.war3d._push_vfx("explosion", wx_v, 0.75, wz_v, war_engine.ORANGE_GL, now, dur=0.68, max_r=2.3)
                self.war3d._push_vfx("smoke", wx_v, 0.85, wz_v, war_engine.SMOKE_GL, now, dur=0.95, max_r=1.25)
                self.war3d._push_vfx("ring", wx_v, 0.16, wz_v, war_engine.GOLD_GL, now, dur=0.55, max_r=2.6)
                if self.style == "arena_royale":
                    self.war3d._push_crater(wx_v, wz_v, 0.78, now, dur=7.5)
                self.war3d._push_popup(wx_v, 2.8 if (self.style == "king_duel" and victim["user"].lower() == self.arena_king_user.lower()) else 1.5, wz_v, "K.O.!", war_engine.GOLD_255, now, dur=0.90)
                self.war3d._push_kill_feed(f"{attacker['user'][:11]} K.O. {victim['user'][:10]}", attacker["color"], now)

            if self.style == "king_duel" and victim["user"].lower() == self.arena_king_user.lower():
                self._crown_new_king(attacker, now, min_hp=2200.0)
                self._add_hype(42.0, now)
            elif self.style == "king_duel" and attacker["user"].lower() == self.arena_king_user.lower():
                self.king_streak += 1
        return dmg

    def _step_combat_simulation(self, now):
        dt = min(0.06, max(0.0, now - self.last_sim_tick))
        self.last_sim_tick = now
        if dt <= 0.0 or self.style == "club_plaza":
            return
        if self.style == "faction_war":
            self.war3d.step(dt, now, is_fever=(now < self.fever_until))
            return

        self.war3d.step_shared_effects(dt, now, style=self.style)
        while self.war3d.kill_feed and now >= self.war3d.kill_feed[-1]["t1"]:
            self.war3d.kill_feed.pop()
        self.combat_fx = [fx for fx in self.combat_fx if now < fx["t1"]]

        round_elapsed = now - self.round_start
        alive_list = [f for f in self.fighters if f["alive"]]

        # Adaptive music intensity for all 3 arena war modes
        rem_sec = max(0.0, self.round_duration - round_elapsed)
        is_fever_now = (now < self.fever_until)
        if is_fever_now or rem_sec <= 18.0 or (self.style != "king_duel" and len(alive_list) <= 3):
            self.war3d.emit_music_intensity(1.0, now)
        elif round_elapsed >= self.round_duration * 0.42:
            self.war3d.emit_music_intensity(0.88, now)
        else:
            self.war3d.emit_music_intensity(0.72, now)

        # Apply REAL gameplay effects when Arena Open-Loop events trigger!
        if self.war3d.pending_arena_event is not None:
            ev_style, ev_idx, _ev_title = self.war3d.pending_arena_event
            self.war3d.pending_arena_event = None
            if ev_style == "spinner_clash":
                if ev_idx == 0:  # X-RAIL TURBO
                    for sf in alive_list:
                        sf["spinner_rpm"] = min(4800.0, sf["spinner_rpm"] + 900.0)
                        sf["x_dash_until"] = max(sf.get("x_dash_until", -999.0), now + 2.2)
                        spd = max(0.2, math.hypot(sf["wvx"], sf["wvz"]))
                        sf["wvx"] += (sf["wvx"] / spd) * 4.8
                        sf["wvz"] += (sf["wvz"] / spd) * 4.8
                elif ev_idx == 1:  # HOT ZONE 2X
                    self.arena_dmg_mult = 2.0
                    self.arena_dmg_mult_until = now + 10.0
                else:  # GOLDEN DROP
                    pool = [f for f in alive_list if not f.get("is_bot")] or alive_list
                    if pool:
                        lucky = random.choice(pool)
                        lucky["shield_until"] = max(lucky["shield_until"], now + 7.0)
                        lucky["gold"] = True
                        lucky["spinner_rpm"] = min(4800.0, lucky["spinner_rpm"] + 800.0)
                        lucky["hp"] = min(lucky["max_hp"], lucky["hp"] + 120.0)
                        self.war3d._push_popup(lucky["wx"], 1.5, lucky["wz"], "GOLDEN DROP!", war_engine.GOLD_255, now, dur=1.2)
                        self.war3d.emit_sfx("combo_chime", now, gain=0.82, min_gap=0.3)
            elif ev_style == "arena_royale":
                if ev_idx == 0:  # FIRE STORM
                    self.storm_extra_shrink = min(2.8, self.storm_extra_shrink + 1.35)
                    self.storm_radius = max(2.2, self.storm_radius - 1.35)
                    self._push_fx("shockwave", now, dur=0.80, wx=0.0, wz=0.0, x=self.arena_cx, y=self.arena_cy - 15, max_r=310.0, color=(239, 68, 68))
                elif ev_idx == 1:  # COLOSO DROP
                    pool = [f for f in alive_list if not f.get("is_bot")] or alive_list
                    if pool:
                        lucky = random.choice(pool)
                        lucky["titan_until"] = max(lucky["titan_until"], now + 11.0)
                        lucky["scale_mult"] = max(lucky["scale_mult"], 1.48)
                        lucky["max_hp"] = max(lucky["max_hp"], 600.0)
                        lucky["hp"] = min(lucky["max_hp"], lucky["hp"] + 260.0)
                        lucky["gold"] = True
                        self.war3d._push_popup(lucky["wx"], 1.8, lucky["wz"], "COLOSO DROP!", war_engine.GOLD_255, now, dur=1.2)
                        self.war3d.emit_sfx("titan", now, gain=0.84, min_gap=0.4)
                else:  # SUDDEN DEATH 2X
                    self.arena_dmg_mult = 2.0
                    self.arena_dmg_mult_until = now + 10.0
            elif ev_style == "king_duel":
                kf = next((f for f in alive_list if f["user"].lower() == self.arena_king_user.lower()), None)
                if ev_idx == 0:  # SHIELD BREAK
                    if kf is not None:
                        kf["shield_until"] = -999.0
                        self.war3d._push_popup(0.0, 2.8, 0.0, "SHIELD BROKEN!", war_engine.RED_255, now, dur=1.2)
                    self.arena_dmg_mult = 1.75
                    self.arena_dmg_mult_until = now + 10.0
                elif ev_idx == 1:  # CHALLENGER RUSH
                    for cf in alive_list:
                        if cf is not kf:
                            cf["hp"] = min(cf["max_hp"], cf["hp"] + 90.0)
                            cf["turbo_until"] = max(cf["turbo_until"], now + 7.0)
                            cf["laser_until"] = max(cf["laser_until"], now + 6.0)
                else:  # CRIT STRIKE 3X
                    self.arena_dmg_mult = 2.5
                    self.arena_dmg_mult_until = now + 8.0

        if self.style in ("arena_royale", "spinner_clash"):
            # Keep arena packed & intense during first 42s of the round (respecting human priority in spinner_clash!)
            min_alive_want = 5 if self.style == "spinner_clash" else 6
            if self.ambient_bots and round_elapsed < (self.round_duration - 22.0) and len(alive_list) < min_alive_want:
                dead_bots = [f for f in self.fighters if not f["alive"] and f["is_bot"]]
                if dead_bots:
                    rf_bot = dead_bots[0]
                    ang = random.uniform(0.0, math.tau)
                    r_drop = 4.25 if self.style == "spinner_clash" else max(2.2, self.storm_radius - 1.5)
                    rf_bot["alive"] = True
                    rf_bot["max_hp"] = 340.0 if self.style == "arena_royale" else 285.0
                    rf_bot["hp"] = rf_bot["max_hp"]
                    rf_bot["wx"], rf_bot["wz"] = self._safe_arena_spawn_xz(ang, r_drop, rad=0.85)
                    rf_bot["wvx"] = -math.cos(ang) * (7.2 if self.style == "spinner_clash" else 2.5)
                    rf_bot["wvz"] = -math.sin(ang) * (7.2 if self.style == "spinner_clash" else 2.5)
                    rf_bot["spinner_rpm"] = 1820.0
                    rf_bot["scale_mult"] = 0.92 if self.style == "spinner_clash" else 1.0
                    rf_bot["joined_at"] = now
                    self._sync_fighter_legacy_xy(rf_bot)
                    self._push_fx("beam", now, dur=0.55, wx=rf_bot["wx"], wz=rf_bot["wz"], x=rf_bot["x"], y=rf_bot["y"], color=(0, 242, 254))
                    self.war3d._push_vfx("ring", rf_bot["wx"], 0.25, rf_bot["wz"], war_engine.CYAN_GL, now, dur=0.45, max_r=1.8)
                    alive_list.append(rf_bot)

            if round_elapsed >= self.round_duration or (round_elapsed > 14.0 and len(alive_list) <= 1):
                if self.style == "spinner_clash":
                    win_f = max(alive_list, key=lambda x: (not x.get("is_bot", False), x["kills"], x["spinner_rpm"], x["hp"])) if alive_list else (max(self.fighters, key=lambda x: x["kills"]) if self.fighters else None)
                else:
                    win_f = max(alive_list, key=lambda x: (x["kills"], x["hp"])) if alive_list else (max(self.fighters, key=lambda x: x["kills"]) if self.fighters else None)
                w_stat = ""
                if win_f:
                    last_s = "LAST STANDING!" if self.lang == "en" else "ULTIMO EN PIE!"
                    w_stat = f"{int(win_f['spinner_rpm'])} RPM • {win_f['kills']} BURSTS/K.O.!" if self.style == "spinner_clash" else f"{win_f['kills']} K.O. • {last_s}"
                self._reset_battle_round(now, winner_name=win_f["user"] if win_f else None, winner_stat=w_stat)
                return
        elif self.style == "king_duel":
            king_f = next((f for f in self.fighters if f["user"].lower() == self.arena_king_user.lower()), None)
            if king_f is None or not king_f["alive"]:
                if alive_list:
                    new_k = max(alive_list, key=lambda x: (x["kills"], x["hp"]))
                    self._crown_new_king(new_k, now, min_hp=2200.0)
            elif (king_f["hp"] / max(1.0, king_f["max_hp"])) <= 0.30 and (now - self.last_king_rage_t) >= 26.0:
                self.last_king_rage_t = now
                king_f["shield_until"] = max(king_f["shield_until"], now + 5.0)
                king_f["hp"] = min(king_f["max_hp"], king_f["hp"] + 320.0)
                rage_t = "KING RAGE MODE!" if self.lang == "en" else "FURIA DEL REY!"
                self.war3d._push_banner(rage_t, "+SHIELD & +320 HP", war_engine.RED_255, now, dur=2.4)
                self.war3d._push_kill_feed(f"RED ALERT: {rage_t}", war_engine.GOLD_255, now)
                self.war3d._trigger_shake(0.60, now, dur=0.45)
                self._push_fx("shockwave", now, dur=0.75, wx=0.0, wz=0.0, x=self.arena_cx, y=self.arena_cy - 15, max_r=260.0, color=(239, 68, 68))
                self.war3d.emit_sfx("alarm_comeback", now, gain=0.82, min_gap=1.0)
                self.war3d.emit_tts("king_rage", now, priority=2, min_gap=18.0)
            for idx, f in enumerate(self.fighters):
                if not f["alive"] and now >= f["respawn_at"]:
                    ang = ((idx + self.wave_idx * 1.37) / max(1, len(self.fighters))) * math.tau
                    f["alive"] = True
                    f["role"], f["gold"], f["scale_mult"] = "normal", False, 1.0
                    f["max_hp"], f["hp"], f["atk"] = 180.0, 180.0, 24.0
                    f["orbit_ang"] = ang
                    f["wx"], f["wz"] = math.cos(ang) * 5.55, math.sin(ang) * 5.55
                    f["wvx"], f["wvz"] = 0.0, 0.0
                    f["hull_yaw"] = math.atan2(-f["wx"], -f["wz"])
                    f["aim_yaw"] = f["hull_yaw"]
                    f["joined_at"] = now
                    self._sync_fighter_legacy_xy(f)
                    self._push_fx("beam", now, dur=0.55, wx=f["wx"], wz=f["wz"], x=f["x"], y=f["y"], color=f["color"])
                    self.wave_idx += 1

        # Synchronized 3D storm radius for Arena Royale (exact 1:1 with GPU storm wall!)
        if self.style == "arena_royale":
            shrink = max(0.48, 1.0 - 0.52 * (round_elapsed / self.round_duration))
            self.storm_radius = max(2.2, war_engine.ARENA_MAX_STORM_R * shrink - self.storm_extra_shrink)
        else:
            self.storm_radius = war_engine.ARENA_MAX_STORM_R

        # Explosive Periodic Special Events so ALL 3 arena modes stay dramatic & nonstop!
        if now >= self.next_arena_event_t and alive_list:
            if self.style == "arena_royale":
                self.next_arena_event_t = now + 8.5
                self.war3d._trigger_shake(0.62, now, dur=0.45)
                self.war3d.emit_sfx("missile", now, gain=0.72, min_gap=0.3)
                self.war3d._push_kill_feed("BOMBARDEO AEREO EN ARENA!", war_engine.ORANGE_255 if hasattr(war_engine, "ORANGE_255") else (255, 130, 30), now)
                for k_m, tgt_m in enumerate(random.sample(alive_list, min(3, len(alive_list)))):
                    self._push_fx("meteor", now + k_m * 0.12, dur=0.62, wx=tgt_m["wx"], wz=tgt_m["wz"], x=tgt_m["x"], y=tgt_m["y"], color=(244, 63, 94))
                    self.war3d._push_vfx("explosion", tgt_m["wx"], 0.75, tgt_m["wz"], war_engine.ORANGE_GL, now + 0.42 + k_m * 0.12, dur=0.60, max_r=2.2)
                    tgt_m["hp"] = max(20.0, tgt_m["hp"] - 42.0)
                    tgt_m["hit_until"] = now + 0.25
            elif self.style == "king_duel":
                self.next_arena_event_t = now + 5.5
                king_f = next((kf for kf in alive_list if kf["user"].lower() == self.arena_king_user.lower()), None)
                if king_f is not None:
                    self.war3d._trigger_shake(0.60, now, dur=0.42)
                    self.war3d.emit_sfx("nova_blast", now, gain=0.88, min_gap=0.35)
                    self.war3d._push_vfx("ring", 0.0, 0.42, 0.0, war_engine.GOLD_GL, now, dur=0.65, max_r=5.8)
                    self.war3d._push_vfx("explosion", 0.0, 1.5, 0.0, war_engine.GOLD_GL, now, dur=0.52, max_r=2.4)
                    self.war3d._push_popup(0.0, 3.2, 0.0, "NOVA DEL REY!", war_engine.GOLD_255, now, dur=0.95)
                    for ch in alive_list:
                        if ch is king_f:
                            continue
                        if math.hypot(ch["wx"], ch["wz"]) < 5.6:
                            self._apply_damage(king_f, ch, 48.0, now, knock=4.2)
            elif self.style == "spinner_clash":
                self.next_arena_event_t = now + 6.8
                st_idx = self.stadium_idx % len(war_engine.wr.SPINNER_STADIUMS)
                self.war3d._trigger_shake(0.45, now, dur=0.32)
                if st_idx == 1:
                    # Magma Crater Eruption!
                    self.war3d.emit_sfx("explosion", now, gain=0.76, min_gap=0.3)
                    self.war3d._push_vfx("explosion", 0.0, -0.15, 0.0, war_engine.ORANGE_GL, now, dur=0.65, max_r=2.8)
                    self.war3d._push_vfx("ring", 0.0, -0.25, 0.0, war_engine.ORANGE_GL, now, dur=0.65, max_r=5.8)
                    self.war3d._push_popup(0.0, 1.2, 0.0, "ERUPCION MAGMA!", war_engine.ORANGE_255, now, dur=1.0)
                    for sp in alive_list:
                        d_c = max(0.25, math.hypot(sp["wx"], sp["wz"]))
                        sp["wvx"] += (sp["wx"] / d_c) * 5.2
                        sp["wvz"] += (sp["wz"] / d_c) * 5.2
                elif st_idx == 3:
                    # Storm Reactor Electromagnetic Pull + Chain Lightning!
                    self.war3d.emit_sfx("laser", now, gain=0.76, min_gap=0.3)
                    self.war3d._push_vfx("ring", 0.0, -0.25, 0.0, war_engine.VIOLET_GL, now, dur=0.65, max_r=5.6)
                    self.war3d._push_popup(0.0, 1.2, 0.0, "VORTICE TORMENTA!", war_engine.CYAN_255, now, dur=1.0)
                    for sp in alive_list:
                        sp["spinner_rpm"] = min(4800.0, sp["spinner_rpm"] + 310.0)
                        d_c = max(0.2, math.hypot(sp["wx"], sp["wz"]))
                        sp["wvx"] += (-sp["wx"] / d_c) * 6.4
                        sp["wvz"] += (-sp["wz"] / d_c) * 6.4
                        self._push_fx("lightning", now, dur=0.45, wx=sp["wx"], wz=sp["wz"], x=sp["x"], y=sp["y"], color=(168, 85, 247))
                else:
                    # Xtreme Overdrive Surge!
                    self.war3d.emit_sfx("x_dash", now, gain=0.74, min_gap=0.3)
                    self.war3d._push_vfx("ring", 0.0, -0.25, 0.0, war_engine.CYAN_GL if st_idx in (0, 2) else war_engine.GOLD_GL, now, dur=0.65, max_r=5.8)
                    self.war3d._push_popup(0.0, 1.15, 0.0, "XTREME OVERDRIVE!", war_engine.GOLD_255, now, dur=0.95)
                    for sp in alive_list:
                        sp["spinner_rpm"] = min(4800.0, sp["spinner_rpm"] + 280.0)
                        sp["turbo_until"] = max(sp["turbo_until"], now + 3.8)
                        d_c = max(0.2, math.hypot(sp["wx"], sp["wz"]))
                        sp["wvx"] += (-sp["wx"] / d_c) * 5.0
                        sp["wvz"] += (-sp["wz"] / d_c) * 5.0

        # Arena Royale Central Golden Supply Drop mechanic
        if self.style == "arena_royale":
            sd = self.war3d.supply_drop
            if sd is None and now >= self.war3d.next_supply_t:
                self.war3d.supply_drop = {"x": 0.0, "z": 0.0, "t0": now, "t1": now + 11.0}
                self.war3d.emit_sfx("titan", now, gain=0.45, min_gap=1.0)
                sd = self.war3d.supply_drop
            elif sd is not None and now >= sd["t1"]:
                self.war3d.supply_drop = None
                self.war3d.next_supply_t = now + 7.0
                sd = None
            if sd is not None:
                for f in alive_list:
                    if math.hypot(f["wx"] - sd["x"], f["wz"] - sd["z"]) <= 1.25:
                        f["hp"] = min(f["max_hp"] + 120.0, f["hp"] + 150.0)
                        f["max_hp"] = max(f["max_hp"], f["hp"])
                        f["laser_until"] = max(f["laser_until"], now + 8.5)
                        f["turbo_until"] = max(f["turbo_until"], now + 6.0)
                        self.war3d._trigger_shake(0.40, now, dur=0.28)
                        self.war3d._push_vfx("explosion", 0.0, 0.65, 0.0, war_engine.GOLD_GL, now, dur=0.55, max_r=2.2)
                        self._push_fx("shockwave", now, dur=0.65, wx=0.0, wz=0.0, x=self.arena_cx, y=self.arena_cy - 15, max_r=175.0, color=(250, 204, 21))
                        self.war3d._push_popup(0.0, 1.8, 0.0, "CAJA +LASER!", war_engine.GOLD_255, now, dur=1.0)
                        self.war3d._push_kill_feed(f"{f['user'][:11]} CAJA DORADA!", war_engine.GOLD_255, now)
                        self.war3d.emit_sfx("shield_up", now, gain=0.82, min_gap=0.35)
                        self.war3d.supply_drop = None
                        self.war3d.next_supply_t = now + 7.5
                        break

        def _fighter_radius(f_item):
            if self.style == "spinner_clash":
                return war_engine.spinner_collision_radius(f_item["scale_mult"])
            is_k = (self.style == "king_duel" and f_item["user"].lower() == self.arena_king_user.lower())
            is_t = (now < f_item["titan_until"]) or f_item["scale_mult"] >= 1.50 or is_k
            return war_engine.arena_collision_radius(f_item["scale_mult"], is_titan=is_t)

        # 1. AI Steering, Targeting & Explosive Ranged/Boss Combat in exact 3D world coordinates
        for i, f in enumerate(self.fighters):
            is_king_self = (self.style == "king_duel" and f["user"].lower() == self.arena_king_user.lower())
            if now >= f["titan_until"] and not is_king_self:
                if self.style == "spinner_clash":
                    st_t = int(f.get("spinner_tier", 1))
                    f["scale_mult"] = 1.50 if st_t >= 3 else (1.26 if st_t == 2 else (1.08 if not f.get("is_bot") else 0.94))
                else:
                    f["scale_mult"] = 1.12 if f["vip"] else 1.0
            if not f["alive"]:
                continue

            is_turbo = (now < f["turbo_until"]) or (now < self.fever_until)
            f["attack_cd"] = max(0.0, f["attack_cd"] - dt)
            f["clash_cd"] = max(0.0, f.get("clash_cd", 0.0) - dt)

            if self.style == "spinner_clash":
                b_type = f.get("bey_type", "bey_attack")
                st_idx = self.stadium_idx % len(war_engine.wr.SPINNER_STADIUMS)
                hp_frac = max(0.15, min(1.0, f["hp"] / max(1.0, f["max_hp"])))
                champ_rpm = 250.0 if st_idx == 4 else 0.0
                sta_bonus = 220.0 if b_type == "bey_stamina" else 0.0
                base_rpm = (1600.0 + sta_bonus + champ_rpm + hp_frac * 680.0) * (1.25 if is_turbo else 1.0)
                decay_rate = 12.0 if b_type == "bey_stamina" else 20.0
                if not is_turbo and f["spinner_rpm"] > base_rpm:
                    f["spinner_rpm"] = max(base_rpm, f["spinner_rpm"] - decay_rate * dt)
                # Storm Reactor center vortex passively charges RPM!
                r_spin = math.hypot(f["wx"], f["wz"])
                if st_idx == 3 and r_spin < 2.35:
                    f["spinner_rpm"] = min(4800.0, f["spinner_rpm"] + 95.0 * dt)
                # Magma Crater outer rim heat scorches slow/trapped Beyblades!
                elif st_idx == 1 and r_spin > 5.25 and now >= f.get("x_dash_until", -999.0):
                    f["hp"] = max(8.0, f["hp"] - 14.0 * dt)
                # Trigger Xtreme Gear Rail ("X-DASH!") when catching the outer stadium gear track!
                if r_spin >= 4.92 and now >= f.get("x_dash_cd", 0.0) and now >= f.get("launch_until", -999.0):
                    cd_next = 2.5 if st_idx == 0 else 4.2
                    f["x_dash_until"] = now + 0.56
                    f["x_dash_cd"] = now + cd_next + random.uniform(0.0, 0.8)
                    f["spinner_rpm"] = min(4800.0, f["spinner_rpm"] + 360.0)
                    wy_x = war_engine.wr.spinner_bowl_height(f["wx"], f["wz"]) + 0.85
                    if not f.get("is_bot") or random.random() < 0.45:
                        self.war3d._push_popup(f["wx"], wy_x, f["wz"], "X-DASH!", war_engine.CYAN_255, now, dur=0.72)
                    self.war3d.emit_sfx("x_dash", now, gain=0.68 if not f.get("is_bot") else 0.45, min_gap=0.32)
                f["spinner_angle"] = (f["spinner_angle"] + f["spinner_rpm"] * dt * 0.38) % 360.0

            is_king_challenger = (self.style == "king_duel" and not is_king_self)
            target = None
            best_d2 = 1e12
            if is_king_challenger:
                king_f = next((kf for kf in self.fighters if kf["alive"] and kf["user"].lower() == self.arena_king_user.lower()), None)
                if king_f:
                    target = king_f
                    best_d2 = (king_f["wx"] - f["wx"]) ** 2 + (king_f["wz"] - f["wz"]) ** 2
            if target is None:
                for j, o in enumerate(self.fighters):
                    if j == i or not o["alive"]:
                        continue
                    d2 = (o["wx"] - f["wx"]) ** 2 + (o["wz"] - f["wz"]) ** 2
                    if d2 < best_d2:
                        best_d2 = d2
                        target = o

            if target is not None:
                dx = target["wx"] - f["wx"]
                dz = target["wz"] - f["wz"]
                dist = max(0.05, math.hypot(dx, dz))
                ux, uz = dx / dist, dz / dist
                f["aim_yaw"] = math.atan2(ux, uz)

                if self.style == "spinner_clash":
                    in_xd = now < f.get("x_dash_until", -999.0)
                    xd_rem = f.get("x_dash_until", -999.0) - now
                    if in_xd and xd_rem > 0.16:
                        # Ride the outer Xtreme Gear Rail at blistering tangential speed!
                        r_d = max(0.2, math.hypot(f["wx"], f["wz"]))
                        rx_n, rz_n = f["wx"] / r_d, f["wz"] / r_d
                        tx_n, tz_n = -rz_n, rx_n
                        f["wvx"] = tx_n * 15.6 + (5.25 - r_d) * rx_n * 6.0
                        f["wvz"] = tz_n * 15.6 + (5.25 - r_d) * rz_n * 6.0
                    elif in_xd:
                        # X-Dash Slingshot Smash straight into target!
                        f["wvx"] = ux * 16.2
                        f["wvz"] = uz * 16.2
                    else:
                        b_type = f.get("bey_type", "bey_attack")
                        atk_spd = 1.14 if b_type == "bey_attack" else (1.08 if b_type == "bey_balance" else 1.0)
                        rpm_boost = max(0.88, min(2.1, f["spinner_rpm"] / 1650.0))
                        accel = 16.2 * atk_spd * rpm_boost * (1.28 if is_turbo else 1.0)
                        grav = 1.85 if (self.stadium_idx % 5 == 3) else 1.48
                        f["wvx"] += (ux * accel - uz * 4.4 - f["wx"] * grav) * dt
                        f["wvz"] += (uz * accel + ux * 4.4 - f["wz"] * grav) * dt
                elif is_king_challenger:
                    # Fast, dynamic 360° siege orbit around the Golden Citadel moat!
                    f["orbit_ang"] = (f.get("orbit_ang", i * 0.7) + dt * (0.50 if is_turbo else 0.38)) % math.tau
                    r_goal = 4.65 + math.sin(now * 2.0 + i) * 0.38
                    gx = math.cos(f["orbit_ang"]) * r_goal
                    gz = math.sin(f["orbit_ang"]) * r_goal
                    f["wvx"] += ((gx - f["wx"]) * 3.4 - f["wvx"]) * min(1.0, dt * 5.5)
                    f["wvz"] += ((gz - f["wz"]) * 3.4 - f["wvz"]) * min(1.0, dt * 5.5)
                elif is_king_self:
                    f["wvx"], f["wvz"] = 0.0, 0.0
                else:
                    # Arena Royale high-speed tactical flanking!
                    spd = f["speed"] * (1.38 if is_turbo else 1.0)
                    r_self = math.hypot(f["wx"], f["wz"])
                    if r_self > self.storm_radius - 1.35:
                        desired_vx = -(f["wx"] / max(0.1, r_self)) * spd * 1.20
                        desired_vz = -(f["wz"] / max(0.1, r_self)) * spd * 1.20
                    elif self.war3d.supply_drop is not None and r_self < 5.0 and i % 3 == 0:
                        sdist = max(0.1, r_self)
                        desired_vx = (-f["wx"] / sdist) * spd * 1.18
                        desired_vz = (-f["wz"] / sdist) * spd * 1.18
                    elif dist < 2.40:
                        strafe_dir = 1.0 if (i % 2 == 0) else -1.0
                        desired_vx = (-uz * strafe_dir * 0.90 - ux * 0.32) * spd
                        desired_vz = (ux * strafe_dir * 0.90 - uz * 0.32) * spd
                    else:
                        desired_vx = ux * spd + math.sin(now * 2.6 + i) * 0.95
                        desired_vz = uz * spd + math.cos(now * 2.3 + i) * 0.95
                    f["wvx"] += (desired_vx - f["wvx"]) * min(1.0, dt * 5.8)
                    f["wvz"] += (desired_vz - f["wvz"]) * min(1.0, dt * 5.8)

                # Explosive rapid ranged weapons for Arena Royale & King Duel!
                if self.style != "spinner_clash":
                    has_laser = now < f["laser_until"]
                    rng = 6.9 if (is_king_self or is_king_challenger) else (5.6 if has_laser else 4.6)
                    if dist <= rng and f["attack_cd"] <= 0.0:
                        f["attack_cd"] = (0.30 if is_turbo else 0.44) if not is_king_self else (0.28 if is_turbo else 0.38)
                        base_dmg = f["atk"] * (1.35 if now < f["titan_until"] else 1.0)
                        is_t = (now < f["titan_until"]) or f["scale_mult"] >= 1.50
                        sc_f = war_engine.arena_vehicle_scale(f["scale_mult"], is_titan=(is_t or is_king_self))
                        if is_king_self:
                            dmg_done = self._apply_damage(f, target, base_dmg * 1.18, now, knock=2.8)
                            mx1 = math.sin(f["aim_yaw"]) * 1.15
                            mz1 = math.cos(f["aim_yaw"]) * 1.15
                            self.war3d._push_vfx("muzzle", mx1, 2.08, mz1, war_engine.GOLD_GL, now, dur=0.10, max_r=0.45)
                            self.war3d._push_vfx("explosion", target["wx"], 0.72, target["wz"], war_engine.GOLD_GL, now + 0.04, dur=0.34, max_r=1.15)
                            self._push_fx(
                                "laser", now, dur=0.22,
                                wx1=mx1, wy1=2.08, wz1=mz1,
                                wx2=target["wx"], wy2=0.68, wz2=target["wz"],
                                color=(250, 204, 21),
                            )
                            self.war3d.emit_sfx("laser", now, gain=0.64, min_gap=0.18)
                        elif is_king_challenger:
                            dmg_done = self._apply_damage(f, target, base_dmg * 0.44, now, knock=0.0)
                            mx1 = f["wx"] + math.sin(f["aim_yaw"]) * (1.05 * sc_f)
                            mz1 = f["wz"] + math.cos(f["aim_yaw"]) * (1.05 * sc_f)
                            self.war3d._push_vfx("muzzle", mx1, 0.72 * sc_f, mz1, (1.0, 0.90, 0.42), now, dur=0.09, max_r=0.34)
                            self.war3d._push_vfx("explosion", random.uniform(-0.55, 0.55), 1.80, random.uniform(-0.55, 0.55), war_engine.ORANGE_GL, now + 0.22, dur=0.32, max_r=1.05)
                            self._push_fx(
                                "shell", now, dur=0.24,
                                wx1=mx1, wy1=0.72 * sc_f, wz1=mz1,
                                wx2=0.0, wy2=1.85, wz2=0.0,
                                color=f["color"], to_king=True,
                            )
                            self.war3d.emit_sfx("cannon", now, gain=0.48, min_gap=0.18)
                        else:
                            dmg_done = self._apply_damage(f, target, base_dmg * (1.22 if has_laser else 1.05), now, knock=2.4)
                            muzzle_y = (1.15 if is_t else 0.72) * sc_f
                            mx1 = f["wx"] + math.sin(f["aim_yaw"]) * (1.05 * sc_f)
                            mz1 = f["wz"] + math.cos(f["aim_yaw"]) * (1.05 * sc_f)
                            tgt_t = (now < target["titan_until"]) or target["scale_mult"] >= 1.50
                            tgt_y = 1.15 if tgt_t else 0.65
                            self.war3d._push_vfx("muzzle", mx1, muzzle_y, mz1, (1.0, 0.92, 0.45), now, dur=0.09, max_r=0.38)
                            if has_laser:
                                self.war3d._push_vfx("explosion", target["wx"], tgt_y, target["wz"], war_engine.CYAN_GL, now + 0.04, dur=0.32, max_r=1.10)
                                self._push_fx(
                                    "laser", now, dur=0.20,
                                    wx1=mx1, wy1=muzzle_y, wz1=mz1,
                                    wx2=target["wx"], wy2=tgt_y, wz2=target["wz"],
                                    color=(0, 242, 254),
                                )
                                self.war3d.emit_sfx("laser", now, gain=0.60, min_gap=0.18)
                            else:
                                self.war3d._push_vfx("explosion", target["wx"], tgt_y, target["wz"], war_engine.ORANGE_GL, now + 0.18, dur=0.36, max_r=1.22)
                                self._push_fx(
                                    "shell", now, dur=0.20,
                                    wx1=mx1, wy1=muzzle_y, wz1=mz1,
                                    wx2=target["wx"], wy2=tgt_y, wz2=target["wz"],
                                    color=(250, 204, 21) if f["gold"] else f["color"],
                                )
                                self.war3d.emit_sfx("cannon", now, gain=0.52, min_gap=0.18)
                        if dmg_done > 0 and (dmg_done >= 22.0 or random.random() < 0.45):
                            self.war3d._push_popup(target["wx"], 2.4 if is_king_challenger else 1.25, target["wz"], f"-{int(round(dmg_done))}", (255, 240, 140), now, dur=0.55)

            # Integrate velocity & smoothly align hull_yaw to true 3D motion
            if self.style == "spinner_clash":
                is_cryo = (self.stadium_idx % 5 == 2)
                in_xd = now < f.get("x_dash_until", -999.0)
                max_spd = 16.8 if in_xd else (14.6 if is_cryo else 13.0)
            else:
                max_spd = 6.8
            cur_spd = math.hypot(f["wvx"], f["wvz"])
            if cur_spd > max_spd:
                f["wvx"] = (f["wvx"] / cur_spd) * max_spd
                f["wvz"] = (f["wvz"] / cur_spd) * max_spd
            if self.style == "spinner_clash":
                drag_k = 0.08 if (self.stadium_idx % 5 == 2) else 0.20
                f["wvx"] *= max(0.0, 1.0 - drag_k * dt)
                f["wvz"] *= max(0.0, 1.0 - drag_k * dt)
            f["wx"] += f["wvx"] * dt
            f["wz"] += f["wvz"] * dt
            if cur_spd > 0.25:
                des_hy = math.atan2(f["wvx"], f["wvz"])
                f["hull_yaw"] = f["hull_yaw"] + war_engine._angle_diff(f["hull_yaw"], des_hy) * min(1.0, dt * 9.0)

        # 2. Rigid 4-Iteration Collision Solver (Fighter-Fighter + Bunkers + Moat + Walls!)
        alive_now = [f for f in self.fighters if f["alive"]]
        for it_pass in range(4):
            for i in range(len(alive_now)):
                fa = alive_now[i]
                if not fa["alive"]:
                    continue
                is_ka = (self.style == "king_duel" and fa["user"].lower() == self.arena_king_user.lower())
                ra = _fighter_radius(fa)
                for j in range(i + 1, len(alive_now)):
                    fb = alive_now[j]
                    if not fb["alive"]:
                        continue
                    is_kb = (self.style == "king_duel" and fb["user"].lower() == self.arena_king_user.lower())
                    rb = _fighter_radius(fb)
                    min_d = ra + rb + (0.06 if self.style == "spinner_clash" else 0.10)
                    sdx = fb["wx"] - fa["wx"]
                    sdz = fb["wz"] - fa["wz"]
                    d2 = sdx * sdx + sdz * sdz
                    if d2 < min_d * min_d:
                        if d2 < 1e-6:
                            nx, nz, d = 1.0, 0.0, 0.001
                        else:
                            d = math.sqrt(d2)
                            nx, nz = sdx / d, sdz / d
                        overlap = min_d - d
                        ma = 1e6 if is_ka else (fa["scale_mult"] ** 2)
                        mb = 1e6 if is_kb else (fb["scale_mult"] ** 2)
                        inv_a = 0.0 if is_ka else (1.0 / ma)
                        inv_b = 0.0 if is_kb else (1.0 / mb)
                        inv_sum = max(1e-6, inv_a + inv_b)
                        fa["wx"] -= nx * overlap * (inv_a / inv_sum)
                        fa["wz"] -= nz * overlap * (inv_a / inv_sum)
                        fb["wx"] += nx * overlap * (inv_b / inv_sum)
                        fb["wz"] += nz * overlap * (inv_b / inv_sum)

                        # Explosive elastic collision impulse & metal-on-metal Beyblade CLASH on first pass!
                        if it_pass == 0:
                            rvx = fb["wvx"] - fa["wvx"]
                            rvz = fb["wvz"] - fa["wvz"]
                            vn = rvx * nx + rvz * nz
                            if vn < 0.0:
                                rest = 0.96 if self.style == "spinner_clash" else 0.40
                                j_imp = -(1.0 + rest) * vn / inv_sum
                                fa["wvx"] -= nx * j_imp * inv_a
                                fa["wvz"] -= nz * j_imp * inv_a
                                fb["wvx"] += nx * j_imp * inv_b
                                fb["wvz"] += nz * j_imp * inv_b

                            if self.style == "spinner_clash" and fa["clash_cd"] <= 0.0 and fb["clash_cd"] <= 0.0:
                                fa["clash_cd"] = 0.20
                                fb["clash_cd"] = 0.20
                                cx_hit = fa["wx"] + nx * ra
                                cz_hit = fa["wz"] + nz * ra
                                wy_hit = war_engine.wr.spinner_bowl_height(cx_hit, cz_hit) + 0.46
                                xd_a = 1.42 if now < fa.get("x_dash_until", -999.0) else 1.0
                                xd_b = 1.42 if now < fb.get("x_dash_until", -999.0) else 1.0
                                atk_m_a = 1.16 if fa.get("bey_type") == "bey_attack" else (1.08 if fa.get("bey_type") == "bey_balance" else 1.0)
                                atk_m_b = 1.16 if fb.get("bey_type") == "bey_attack" else (1.08 if fb.get("bey_type") == "bey_balance" else 1.0)
                                pwr_a = (fa["spinner_rpm"] / 1550.0) * fa["scale_mult"] * xd_a * atk_m_a
                                pwr_b = (fb["spinner_rpm"] / 1550.0) * fb["scale_mult"] * xd_b * atk_m_b
                                dmg_to_b = 23.0 * pwr_a * (1.30 if now < fa["titan_until"] else 1.0)
                                dmg_to_a = 23.0 * pwr_b * (1.30 if now < fb["titan_until"] else 1.0)
                                recoil = 8.8 if (self.stadium_idx % 5 == 2 or max(xd_a, xd_b) > 1.1) else 7.6
                                kb_res_a = 0.78 if fa.get("bey_type") == "bey_defense" else 1.0
                                kb_res_b = 0.78 if fb.get("bey_type") == "bey_defense" else 1.0
                                fa["wvx"] -= nx * recoil * (inv_a / inv_sum) * kb_res_a
                                fa["wvz"] -= nz * recoil * (inv_a / inv_sum) * kb_res_a
                                fb["wvx"] += nx * recoil * (inv_b / inv_sum) * kb_res_b
                                fb["wvz"] += nz * recoil * (inv_b / inv_sum) * kb_res_b
                                self.war3d._trigger_shake(0.46 if max(xd_a, xd_b) > 1.1 else 0.36, now, dur=0.20)
                                self.war3d._push_vfx("explosion", cx_hit, wy_hit, cz_hit, war_engine.GOLD_GL, now, dur=0.30, max_r=1.40 if max(xd_a, xd_b) > 1.1 else 1.22)
                                self._push_fx("sparks", now, dur=0.40, wx=cx_hit, wz=cz_hit, color=(250, 204, 21))
                                self._push_fx("shockwave", now, dur=0.30, wx=cx_hit, wz=cz_hit, max_r=115.0, color=fa["color"] if pwr_a >= pwr_b else fb["color"])
                                self.war3d.emit_sfx("clash", now, gain=0.82, min_gap=0.11)
                                if max(xd_a, xd_b) > 1.1:
                                    self.war3d._push_popup(cx_hit, wy_hit + 0.72, cz_hit, "X-SMASH!", war_engine.CYAN_255, now, dur=0.65)
                                elif max(dmg_to_a, dmg_to_b) >= 28.0:
                                    self.war3d._push_popup(cx_hit, wy_hit + 0.65, cz_hit, "CLASH!", war_engine.GOLD_255, now, dur=0.55)
                                self._apply_damage(fa, fb, dmg_to_b, now, knock=3.0 * kb_res_b)
                                if fb["alive"]:
                                    self._apply_damage(fb, fa, dmg_to_a, now, knock=3.0 * kb_res_a)

            # Enforce solid arena obstacles & exact world walls!
            for f in alive_now:
                if not f["alive"]:
                    continue
                is_k = (self.style == "king_duel" and f["user"].lower() == self.arena_king_user.lower())
                if is_k:
                    f["wx"], f["wz"], f["wvx"], f["wvz"] = 0.0, 0.0, 0.0, 0.0
                    continue
                rf = _fighter_radius(f)
                if self.style == "arena_royale":
                    # Solid collision against ALL 4 Armored Cover Bunkers (ZERO passthrough!)
                    for bx, bz, hx, hz in war_engine.ARENA_ROYALE_BUNKERS:
                        f["wx"], f["wz"], hit_b, bnx, bnz = war_engine.resolve_circle_aabb(f["wx"], f["wz"], rf, bx, bz, hx, hz)
                        if hit_b:
                            vn_b = f["wvx"] * bnx + f["wvz"] * bnz
                            if vn_b < 0.0:
                                f["wvx"] -= bnx * vn_b * 1.15
                                f["wvz"] -= bnz * vn_b * 1.15
                    # Exact 1:1 shrinking storm wall constraint & storm burn
                    r_cur = math.hypot(f["wx"], f["wz"])
                    r_lim = max(1.4, self.storm_radius - rf * 0.55)
                    if r_cur > r_lim:
                        nx, nz = f["wx"] / r_cur, f["wz"] / r_cur
                        f["wx"], f["wz"] = nx * r_lim, nz * r_lim
                        vn_w = f["wvx"] * nx + f["wvz"] * nz
                        if vn_w > 0.0:
                            f["wvx"] -= nx * vn_w * 1.5
                            f["wvz"] -= nz * vn_w * 1.5
                        if it_pass == 0 and round_elapsed > 3.5:
                            f["hp"] -= 26.0 * dt
                            if f["hp"] <= 0.0:
                                f["hp"] = 0.0
                                f["alive"] = False
                                self.war3d.emit_sfx("explosion", now, gain=0.74, min_gap=0.22)
                                self.war3d._push_popup(f["wx"], 1.3, f["wz"], "TORMENTA!", war_engine.RED_255, now, dur=0.8)
                                self.war3d._push_kill_feed(f"TORMENTA K.O. {f['user'][:10]}", war_engine.RED_255, now)
                elif self.style == "king_duel":
                    r_cur = math.hypot(f["wx"], f["wz"])
                    if r_cur < 1e-4:
                        f["wx"], r_cur = war_engine.KING_MOAT_R + rf, war_engine.KING_MOAT_R + rf
                    nx, nz = f["wx"] / r_cur, f["wz"] / r_cur
                    min_moat = war_engine.KING_MOAT_R + rf * 0.25
                    max_wall = war_engine.KING_OUTER_R - rf
                    if r_cur < min_moat:
                        f["wx"], f["wz"] = nx * min_moat, nz * min_moat
                    elif r_cur > max_wall:
                        f["wx"], f["wz"] = nx * max_wall, nz * max_wall
                elif self.style == "spinner_clash":
                    r_cur = math.hypot(f["wx"], f["wz"])
                    r_lim = max(1.4, war_engine.SPINNER_BOWL_WALL_R - rf)
                    if r_cur > r_lim:
                        nx, nz = f["wx"] / r_cur, f["wz"] / r_cur
                        f["wx"], f["wz"] = nx * r_lim, nz * r_lim
                        vn_w = f["wvx"] * nx + f["wvz"] * nz
                        if vn_w > 0.0:
                            f["wvx"] -= nx * vn_w * 1.80
                            f["wvz"] -= nz * vn_w * 1.80
                        if it_pass == 0 and f["hp"] < f["max_hp"] * 0.30 and vn_w > 1.8:
                            # Genuine high-speed Ring-Out launch over the stadium rim!
                            f["hp"] = 0.0
                            f["alive"] = False
                            self.war3d.spinner_trails.pop(f["user"], None)
                            wy_r = war_engine.wr.spinner_bowl_height(f["wx"], f["wz"])
                            rmesh = "bey_legend" if int(f.get("spinner_tier", 1)) >= 3 else str(f.get("bey_type") or "bey_attack")
                            self.war3d.push_ring_out(
                                f["wx"], wy_r, f["wz"],
                                war_engine._rgb255_to_gl(f["color"]),
                                war_engine.spinner_visual_scale(f["scale_mult"]),
                                now, dir_x=nx, dir_z=nz, label="RING-OUT!", bey_mesh=rmesh,
                            )
                            self.war3d._push_kill_feed(f"RING-OUT BORDE: {f['user'][:11]}!", f["color"], now)

        # Sync exact legacy (x, y) on all fighters for backwards compatibility & tests
        for f in self.fighters:
            self._sync_fighter_legacy_xy(f)

    def _trigger_like_boost(self, uname, count, tot_likes, now):
        _, f = self._ensure_fighter(uname, now, revive=True)
        _, d = self._ensure_on_ring(uname, now)
        cnt = max(1, int(count))
        f["turbo_until"] = max(f["turbo_until"], now + 6.0)
        d["turbo_until"] = max(d["turbo_until"], now + 6.0)
        f["score"] += max(4, cnt * 2)
        if self.style == "spinner_clash":
            # EVERY single like immediately surges RPM + turbo speed + triggers automatic Beyblade Evolution!
            rpm_gain = min(680.0, 110.0 + cnt * 42.0)
            f["spinner_rpm"] = min(4800.0, f["spinner_rpm"] + rpm_gain)
            f["hp"] = min(f["max_hp"], f["hp"] + 22.0 + cnt * 5.0)
            spd_cur = math.hypot(f["wvx"], f["wvz"])
            if spd_cur > 0.1:
                f["wvx"] += (f["wvx"] / spd_cur) * 3.6
                f["wvz"] += (f["wvz"] / spd_cur) * 3.6
            wy_l = war_engine.wr.spinner_bowl_height(f["wx"], f["wz"]) + 1.05
            self.war3d._push_popup(f["wx"], wy_l, f["wz"], f"+{int(rpm_gain)} RPM!", war_engine.CYAN_255, now, dur=0.90)
            self.war3d._push_vfx("ring", f["wx"], wy_l - 0.65, f["wz"], war_engine.CYAN_GL, now, dur=0.45, max_r=2.2)
            self._push_fx("beam", now, dur=0.55, wx=f["wx"], wz=f["wz"], x=f["x"], y=f["y"], color=f["color"])
            self.war3d.emit_sfx("like_boost", now, gain=0.66, min_gap=0.18)
            self.war3d._push_kill_feed(f"LIKE {uname[:10]} +{int(rpm_gain)} RPM!", f["color"], now)
            self._check_beyblade_evolution(f, now)
            if random.random() < 0.18:
                f["shield_until"] = max(f["shield_until"], now + 5.5)
                f["gold"] = True
                f["spinner_rpm"] = min(4800.0, f["spinner_rpm"] + 650.0)
                self.war3d._push_popup(f["wx"], wy_l + 0.55, f["wz"], "GOLD CRIT!", war_engine.GOLD_255, now, dur=1.10)
                self.war3d.emit_sfx("combo_chime", now, gain=0.80, min_gap=0.35)
                self.war3d.emit_tts("crit_spawn", now, priority=1, min_gap=12.0, user=uname.lstrip("@")[:16])
        else:
            hp_gain = 24.0 + cnt * 4.0
            f["hp"] = min(f["max_hp"], f["hp"] + hp_gain)
            f["laser_until"] = max(f["laser_until"], now + 3.8)
            f["spinner_rpm"] = min(4800.0, f["spinner_rpm"] + 95.0 + cnt * 35.0)
            if self.style in ("arena_royale", "king_duel"):
                if random.random() < 0.18:
                    f["shield_until"] = max(f["shield_until"], now + 5.5)
                    f["gold"] = True
                    f["hp"] = min(f["max_hp"], f["hp"] + 140.0)
                    self.war3d._push_popup(f["wx"], 1.9, f["wz"], "GOLD CRIT!", war_engine.GOLD_255, now, dur=1.10)
                    self.war3d.emit_sfx("combo_chime", now, gain=0.80, min_gap=0.35)
                    self.war3d._push_kill_feed(f"CRIT! {uname[:10]} GOLD SHIELD!", war_engine.GOLD_255, now)
                    self.war3d.emit_tts("crit_spawn", now, priority=1, min_gap=12.0, user=uname.lstrip("@")[:16])
                else:
                    self.war3d._push_popup(f["wx"], 1.5, f["wz"], "+TURBO +HP!", war_engine.CYAN_255, now, dur=0.85)
                    self.war3d.emit_sfx("like_boost", now, gain=0.62, min_gap=0.20)
                    self.war3d._push_kill_feed(f"LIKE {uname[:10]} -> +TURBO!", war_engine.CYAN_255, now)
                self.war3d._push_vfx("ring", f["wx"], 0.16, f["wz"], war_engine.CYAN_GL, now, dur=0.45, max_r=2.0)
                self._push_fx("beam", now, dur=0.55, wx=f["wx"], wz=f["wz"], x=f["x"], y=f["y"], color=(0, 242, 254))

    def _trigger_gift_powerup(self, uname, total_coins, gift_name, now):
        _, f = self._ensure_fighter(uname, now, revive=True)
        f["score"] += total_coins * 10
        f["turbo_until"] = now + 7.0
        f["fireworks_at"] = now
        f["gold"] = f["gold"] or (total_coins >= 5 and self.style != "spinner_clash")
        f["vip"] = True
        if total_coins >= 5:
            f["role"] = "king" if (self.style == "king_duel" and f["user"].lower() == self.arena_king_user.lower()) else "vip"

        if total_coins >= 100:
            f["titan_until"] = now + 18.0
            f["shield_until"] = now + 12.0
            f["laser_until"] = now + 16.0
            f["max_hp"] = max(f["max_hp"], 780.0)
            f["hp"] = f["max_hp"]
            f["scale_mult"] = 1.80
            f["spinner_tier"] = 3
            f["spinner_rpm"] = 4200.0 if self.style == "spinner_clash" else 3600.0
            g_key = "hand_hearts"
            sub_msg = ("SUPERNOVA BIT-BEAST + MULTI BURST!" if self.lang == "en" else "¡SUPERNOVA LEGENDARIA + MULTI BURST!") if self.style == "spinner_clash" else self.lang_cfg.get("msg_boost_meteor", "METEOR STORM + 2X GOD TITAN!")
            self._push_fx("beam", now, dur=1.1, wx=f["wx"], wz=f["wz"], x=f["x"], y=f["y"], color=(250, 204, 21))
            self.war3d.emit_sfx("burst_finish" if self.style == "spinner_clash" else "nuke_boom", now, gain=0.95, min_gap=0.35)
            self.war3d._push_kill_feed(f"{'SUPERNOVA' if self.style == 'spinner_clash' else 'METEORO DIOS'}: {uname[:10]} ({total_coins})", war_engine.GOLD_255, now)
            for idx_e, foe in enumerate([o for o in self.fighters if o["alive"] and o["user"].lower() != uname.lower()][:4]):
                self._apply_damage(f, foe, 165.0 if self.style == "spinner_clash" else 125.0, now, knock=5.2)
                self._push_fx("meteor", now + idx_e * 0.08, dur=0.65, wx=foe["wx"], wz=foe["wz"], x=foe["x"], y=foe["y"], color=(244, 63, 94))
        elif total_coins >= 30:
            f["titan_until"] = now + 15.0
            f["shield_until"] = now + 9.0
            f["max_hp"] = max(f["max_hp"], 600.0)
            f["hp"] = f["max_hp"]
            f["scale_mult"] = 1.65
            f["spinner_tier"] = 3
            f["spinner_rpm"] = 3550.0 if self.style == "spinner_clash" else 3100.0
            g_key = "doughnut"
            sub_msg = ("BEYBLADE LEGEND 2X UNLOCKED!" if self.lang == "en" else "¡EVOLUCION BEYBLADE LEGENDARIO 2X!") if self.style == "spinner_clash" else self.lang_cfg.get("msg_boost_titan", "GIANT 2X TITAN (600 HP)!")
            self.war3d.emit_sfx("titan", now, gain=0.88, min_gap=0.4)
            self.war3d._push_kill_feed(f"{'BEY LEGEND 2X' if self.style == 'spinner_clash' else 'TITAN 2X'}: {uname[:11]}!", war_engine.GOLD_255, now)
            self._push_fx("beam", now, dur=1.0, wx=f["wx"], wz=f["wz"], x=f["x"], y=f["y"], color=(250, 204, 21))
            self._push_fx("text", now, dur=1.2, x=f["x"], y=f["y"] - 125, text="BEY LEGEND 2X!" if self.style == "spinner_clash" else "TITAN 2X!", color=(250, 204, 21))
        elif total_coins >= 20:
            f["laser_until"] = now + 12.0
            f["hp"] = min(f["max_hp"] + 120.0, f["hp"] + 150.0)
            f["max_hp"] = max(f["max_hp"], f["hp"])
            f["spinner_tier"] = max(f["spinner_tier"], 2)
            f["spinner_rpm"] = 3150.0 if self.style == "spinner_clash" else 2850.0
            if self.style == "spinner_clash":
                f["x_dash_until"] = now + 0.85
            g_key = "headphones"
            sub_msg = ("THUNDER X-STORM + MULTI SMASH!" if self.lang == "en" else "¡RAYO XTREME + IMPACTO MULTIPLE!") if self.style == "spinner_clash" else self.lang_cfg.get("msg_boost_storm", "LIGHTNING STORM AoE ACTIVATED!")
            self.war3d.emit_sfx("x_dash" if self.style == "spinner_clash" else "laser", now, gain=0.84, min_gap=0.3)
            self.war3d._push_kill_feed(f"{'RAYO XTREME' if self.style == 'spinner_clash' else 'TORMENTA AoE'}: {uname[:11]}!", war_engine.CYAN_255, now)
            for foe in [o for o in self.fighters if o["alive"] and o["user"].lower() != uname.lower()][:4]:
                self._apply_damage(f, foe, 95.0 if self.style == "spinner_clash" else 80.0, now, knock=4.2)
                self._push_fx("lightning", now, dur=0.55, wx=foe["wx"], wz=foe["wz"], x=foe["x"], y=foe["y"], color=(56, 189, 248))
        elif total_coins >= 5:
            f["shield_until"] = now + 10.0
            f["max_hp"] = max(f["max_hp"], 430.0 if self.style == "spinner_clash" else 280.0)
            f["hp"] = f["max_hp"]
            f["scale_mult"] = max(f["scale_mult"], 1.32)
            f["spinner_tier"] = max(f["spinner_tier"], 2)
            f["spinner_rpm"] = max(f["spinner_rpm"], 2750.0)
            g_key = "finger_heart"
            sub_msg = ("EVOLUTION LV.2 + REFLECT SHIELD!" if self.lang == "en" else "¡EVOLUCION NV.2 + ESCUDO TOTAL!") if self.style == "spinner_clash" else self.lang_cfg.get("msg_boost_shield", "GOLDEN SHIELD + FULL HEAL!")
            self.war3d.emit_sfx("shield_up", now, gain=0.80, min_gap=0.3)
            self.war3d._push_kill_feed(f"{'EVO NV.2' if self.style == 'spinner_clash' else 'ESCUDO VIP'}: {uname[:12]}!", war_engine.GOLD_255, now)
            self._push_fx("shockwave", now, dur=0.75, wx=f["wx"], wz=f["wz"], x=f["x"], y=f["y"], max_r=170.0, color=(250, 204, 21))
            self._push_fx("text", now, dur=1.1, x=f["x"], y=f["y"] - 110, text="EVOLUCION NV.2!" if self.style == "spinner_clash" else "ESCUDO VIP!", color=(250, 204, 21))
        else:
            f["laser_until"] = now + 10.0
            f["hp"] = min(f["max_hp"], f["hp"] + 90.0)
            f["spinner_rpm"] = min(4400.0, f["spinner_rpm"] + 700.0)
            if self.style == "spinner_clash":
                f["x_dash_until"] = now + 0.65
            g_key = "rose"
            sub_msg = ("X-DASH LAUNCH +700 RPM!" if self.lang == "en" else "¡LANZAMIENTO X-DASH +700 RPM!") if self.style == "spinner_clash" else self.lang_cfg.get("msg_boost_laser", "LASER BLASTER + REVIVE!")
            self.war3d.emit_sfx("x_dash" if self.style == "spinner_clash" else "laser", now, gain=0.74, min_gap=0.25)
            self.war3d._push_kill_feed(f"{'X-DASH +700' if self.style == 'spinner_clash' else 'LASER'}: {uname[:11]}!", war_engine.CYAN_255, now)
            self._push_fx("beam", now, dur=0.65, wx=f["wx"], wz=f["wz"], x=f["x"], y=f["y"], color=f["color"] if self.style == "spinner_clash" else (0, 242, 254))
            self._push_fx("text", now, dur=1.0, x=f["x"], y=f["y"] - 105, text="X-DASH +700!" if self.style == "spinner_clash" else "ARMA LASER!", color=(0, 242, 254))

        # In King Duel, a 20+ coin gift cleanly crowns the donor & evicts the old King (ZERO double-king or stale banner!)
        if self.style == "king_duel" and total_coins >= 20:
            boss_hp = 2600.0 if total_coins >= 100 else (2400.0 if total_coins >= 30 else 2200.0)
            citadel_sub = "CLAIMED THE GOLDEN CITADEL!" if self.lang == "en" else "TOMO LA FORTALEZA DORADA!"
            self._crown_new_king(f, now, banner_sub=citadel_sub, min_hp=boss_hp)

        self._add_hype(min(85.0, 14.0 + total_coins * 1.1), now)
        g_label = (gift_name or g_key.upper()).upper()
        self._set_camera_cue(
            now, f["x"], max(760.0, f["y"] - 45.0), 1.36, g_key,
            f"{g_label} ({total_coins}) • {uname}", sub_msg, duration=2.6,
        )

    def _set_camera_cue(self, now, tx, ty, tz, gift_key, head, sub, duration=3.6):
        self.camera_cue = {
            "t0": now, "t1": now + duration,
            "tx": float(tx), "ty": float(ty), "tz": float(tz),
            "gift_key": gift_key, "head": head, "sub": sub,
        }

    @staticmethod
    def _safe_int(val, default=0):
        try:
            return int(val)
        except (TypeError, ValueError):
            return default

    def apply_event(self, ev):
        if not isinstance(ev, dict):
            return
        etype = str(ev.get("type") or "").lower()
        now = time.monotonic()

        with self.lock:
            if etype == "style":
                next_style = normalize_style(ev.get("style"))
                if next_style in VALID_STYLES:
                    self.style = next_style
                    self.camera_cue = None
                    self.round_start = now
                    self.war3d.arena_victory = None
                    self.war3d.ring_outs.clear()
                    self.war3d.burst_parts.clear()
                    self.war3d.spinner_trails.clear()
                    if next_style == "spinner_clash":
                        self.round_num = 0
                    if next_style == "faction_war":
                        self.war3d.last_wave_t = now - 1.2
                    elif next_style not in ("club_plaza", "goku_live", "vtuber_flow"):
                        self._reset_battle_round(now)
                return

            if etype == "vtuber_profile":
                self.vtuber.load_profile(ev.get("profile") or "default")
                return

            if etype == "vtuber_speech":
                self.vtuber.handle_speech(
                    ev.get("user") or "",
                    ev.get("text") or "",
                    ev.get("duration") or 3.6,
                    ev.get("mood") or "chat",
                    now,
                )
                return

            if etype == "goku_speech":
                self.goku.handle_speech(
                    ev.get("user") or "",
                    ev.get("text") or "",
                    ev.get("duration") or 3.6,
                    ev.get("mood") or "chat",
                    now,
                )
                return

            if etype == "hud":
                if "giftHudMode" in ev or "mode" in ev:
                    self.gift_hud_mode = war_engine.normalize_gift_hud_mode(ev.get("giftHudMode") or ev.get("mode"))
                if "giftHudPos" in ev or "pos" in ev:
                    self.gift_hud_pos = war_engine.normalize_gift_hud_pos(ev.get("giftHudPos") or ev.get("pos"))
                if "giftHudTitle" in ev:
                    self.gift_hud_title = str(ev.get("giftHudTitle") or "").strip()[:24]
                if "giftLabels" in ev:
                    self.gift_labels = war_engine.sanitize_gift_labels(ev.get("giftLabels"))
                return

            if etype == "teams":
                self.war3d.set_teams(ev.get("teamA"), ev.get("teamB"))
                return

            if etype == "goal":
                new_target = self._safe_int(ev.get("target"), self.goal_target)
                self.goal_target = max(100, min(50000, new_target))
                if ev.get("reset"):
                    self.goal_coins = 0
                return

            if etype == "viewers":
                cnt = self._safe_int(ev.get("count"), -1)
                if cnt >= 0:
                    self.live_viewers = cnt
                return

            if etype == "ticker":
                self.custom_ticker = str(ev.get("text") or "").strip()[:64]
                return

            uname = self._norm_user(ev.get("user") or ev.get("nickname") or "viewer")

            if etype == "member":
                if self.style == "vtuber_flow":
                    self.vtuber.handle_member(uname, now)
                    self._add_hype(4.0, now)
                    return
                if self.style == "goku_live":
                    self.goku.handle_member(uname, now)
                    self._add_hype(4.0, now)
                    return
                self._ensure_on_ring(uname, now)
                _, f = self._ensure_fighter(uname, now, revive=True)
                if self.style == "vtuber_flow":
                    self.vtuber.handle_gift(uname, gift_name, coins, repeat, now)
                    self._add_hype(min(100.0, 16.0 + total_coins * 1.5), now)
                    return

                if self.style == "goku_live":
                    self.goku.handle_gift(uname, gift_name, coins, repeat, now)
                    self._add_hype(min(100.0, 16.0 + total_coins * 1.5), now)
                    return

                if self.style == "faction_war":
                    team = self.war3d.pick_team_for_user(uname)
                    u = self.war3d.spawn_unit(team, "trooper", uname, now=now, is_bot=False)
                    if u is not None:
                        self.war3d._push_popup(u["x"], u["y"] + 1.5, u["z"], "¡ENTRO!", war_engine.CYAN_255, now, dur=1.0)
                else:
                    self._push_fx("beam", now, dur=0.75, wx=f["wx"], wz=f["wz"], x=f["x"], y=f["y"], color=(0, 242, 254))
                    wy_m = (war_engine.wr.spinner_bowl_height(f["wx"], f["wz"]) + 1.1) if self.style == "spinner_clash" else 1.5
                    self.war3d._push_popup(f["wx"], wy_m, f["wz"], "¡ENTRO!", war_engine.CYAN_255, now, dur=1.0)
                self.war3d.push_welcome_banner(uname, self.style, now, is_hint=False)
                self.war3d.emit_sfx("member_join", now, gain=0.54, min_gap=1.6)
                self.war3d._push_kill_feed(f"ENTRO {uname[:11]} -> ¡Toca LIKE!", war_engine.CYAN_255, now)
                self._add_hype(4.0, now)
                return

            if etype == "follow":
                if self.style == "vtuber_flow":
                    self.vtuber.handle_follow(uname, now)
                    self._add_hype(12.0, now)
                    return
                if self.style == "goku_live":
                    self.goku.handle_follow(uname, now)
                    self._add_hype(12.0, now)
                    return
                slot, d = self._ensure_on_ring(uname, now)
                _, f = self._ensure_fighter(uname, now, revive=True)
                d["chat_text"] = f["chat_text"] = "NEW FOLLOW!"
                d["chat_until"] = f["chat_until"] = now + 5.5
                d["turbo_until"] = f["turbo_until"] = now + 4.5
                f["shield_until"] = max(f["shield_until"], now + 4.5)
                f["hp"] = min(f["max_hp"], f["hp"] + 45.0)
                self.spotlight_slot = slot
                self._push_fx("beam", now, dur=0.8, x=f["x"], y=f["y"], color=(168, 85, 247))
                if self.style == "vtuber_flow":
                    self.vtuber.handle_gift(uname, gift_name, coins, repeat, now)
                    self._add_hype(min(100.0, 16.0 + total_coins * 1.5), now)
                    return

                if self.style == "goku_live":
                    self.goku.handle_gift(uname, gift_name, coins, repeat, now)
                    self._add_hype(min(100.0, 16.0 + total_coins * 1.5), now)
                    return

                if self.style == "faction_war":
                    self.war3d.handle_follow(uname, now)
                else:
                    self.war3d.emit_sfx("shield_up", now, gain=0.76, min_gap=0.45)
                self._add_hype(12.0, now)
                return

            if etype == "chat":
                if self.style == "vtuber_flow":
                    self.vtuber.handle_chat(uname, str(ev.get("text") or "").strip(), now)
                    self._add_hype(5.0, now)
                    return
                if self.style == "goku_live":
                    self.goku.handle_chat(uname, str(ev.get("text") or "").strip(), now)
                    self._add_hype(5.0, now)
                    return
                slot, d = self._ensure_on_ring(uname, now)
                _, f = self._ensure_fighter(uname, now, revive=True)
                txt = str(ev.get("text") or "").strip()
                if txt:
                    d["chat_text"] = f["chat_text"] = txt[:18]
                    d["chat_until"] = f["chat_until"] = now + 5.0
                    low_t = txt.lower()
                    if any(w in low_t for w in ("escudo", "shield", "cura", "heal")):
                        f["shield_until"] = max(f["shield_until"], now + 3.5)
                        f["hp"] = min(f["max_hp"], f["hp"] + 25.0)
                        if self.style != "faction_war":
                            self.war3d.emit_sfx("shield_up", now, gain=0.64, min_gap=0.5)
                    elif any(w in low_t for w in ("turbo", "atk", "fuego", "fire", "rip")):
                        f["turbo_until"] = max(f["turbo_until"], now + 4.0)
                        if self.style != "faction_war":
                            self.war3d.emit_sfx("like_boost", now, gain=0.58, min_gap=0.5)
                if self.style == "spinner_clash":
                    f["spinner_rpm"] = min(4800.0, f["spinner_rpm"] + 160.0)
                    f["turbo_until"] = max(f["turbo_until"], now + 3.8)
                    self.war3d.push_welcome_banner(uname, self.style, now, is_hint=False)
                self.spotlight_slot = slot
                if self.style == "vtuber_flow":
                    self.vtuber.handle_gift(uname, gift_name, coins, repeat, now)
                    self._add_hype(min(100.0, 16.0 + total_coins * 1.5), now)
                    return

                if self.style == "goku_live":
                    self.goku.handle_gift(uname, gift_name, coins, repeat, now)
                    self._add_hype(min(100.0, 16.0 + total_coins * 1.5), now)
                    return

                if self.style == "faction_war":
                    self.war3d.handle_chat(uname, txt, now)
                self._add_hype(5.0, now)
                return

            if etype == "like":
                cnt = max(1, self._safe_int(ev.get("count"), 1))
                if self.style == "vtuber_flow":
                    self.vtuber.handle_like(uname, cnt, now)
                    self._add_hype(min(22.0, cnt * 2.2), now)
                    return
                if self.style == "goku_live":
                    self.goku.handle_like(uname, cnt, now)
                    self._add_hype(min(22.0, cnt * 2.2), now)
                    return
                lkey = uname.lower()
                tot = self.total_likes_by_user.get(lkey, 0) + cnt
                self.total_likes_by_user[lkey] = tot
                self.total_likes_by_user.move_to_end(lkey)
                while len(self.total_likes_by_user) > 2000:
                    self.total_likes_by_user.popitem(last=False)
                self._trigger_like_boost(uname, cnt, tot, now)
                if self.style == "vtuber_flow":
                    self.vtuber.handle_gift(uname, gift_name, coins, repeat, now)
                    self._add_hype(min(100.0, 16.0 + total_coins * 1.5), now)
                    return

                if self.style == "goku_live":
                    self.goku.handle_gift(uname, gift_name, coins, repeat, now)
                    self._add_hype(min(100.0, 16.0 + total_coins * 1.5), now)
                    return

                if self.style == "faction_war":
                    self.war3d.handle_like(uname, cnt, tot, now)
                self._add_hype(min(22.0, cnt * 2.2), now)
                return

            if etype == "gift":
                coins = max(1, self._safe_int(ev.get("coins"), 1))
                repeat = max(1, self._safe_int(ev.get("repeatCount"), 1))
                total_coins = coins * repeat
                gift_name = str(ev.get("giftName") or "").strip()

                self.donor_totals[uname] += total_coins
                self.goal_coins += total_coins
                if self.goal_coins >= self.goal_target:
                    self._add_hype(100.0, now)
                    if self.goal_target < 50000:
                        self.goal_target = min(50000, self.goal_target * 2)
                self._bound_counters()

                if self.style == "vtuber_flow":
                    self.vtuber.handle_gift(uname, gift_name, coins, repeat, now)
                    self._add_hype(min(100.0, 16.0 + total_coins * 1.5), now)
                    return

                if self.style == "goku_live":
                    self.goku.handle_gift(uname, gift_name, coins, repeat, now)
                    self._add_hype(min(100.0, 16.0 + total_coins * 1.5), now)
                    return

                if self.style == "faction_war":
                    _team, g_key, sub_msg = self.war3d.handle_gift(uname, total_coins, gift_name, now)
                    g_label = (gift_name or g_key.upper()).upper()
                    self._add_hype(min(100.0, 16.0 + total_coins * 1.5), now)
                    self._set_camera_cue(
                        now, HD_W / 2.0, HD_H / 2.0, 1.04, g_key,
                        f"{g_label} ({total_coins}) • {uname}", sub_msg, duration=3.2,
                    )
                    return

                if self.style != "club_plaza":
                    self._trigger_gift_powerup(uname, total_coins, gift_name, now)
                    return

                # Classic VIP Dance Club Gift Escalation
                if total_coins >= 100:
                    old_king = self.king
                    shield_active = now < self.king_shield_until and old_king and old_king["user"].lower() != uname.lower()
                    if shield_active and total_coins <= old_king.get("shield_power", 100):
                        slot, d = self._ensure_on_ring(uname, now)
                        d["gold"], d["vip"], d["role"] = True, True, "vip"
                        d["score"] += total_coins
                        d["fireworks_at"] = now
                        d["turbo_until"] = now + 5.0
                        rx, ry = self.ring_coords[slot]
                        g_label = (gift_name or "HAND HEARTS").upper()
                        self._add_hype(45.0, now)
                        self._set_camera_cue(
                            now, rx, ry - 40, 1.44, "hand_hearts",
                            f"{g_label} ({total_coins}) • {uname}",
                            self.lang_cfg["msg_shield"].format(coins=old_king.get("shield_power", 100), king=old_king["user"]),
                            duration=3.5,
                        )
                        return

                    if old_king and old_king["user"].lower() != uname.lower():
                        self.ejected.append({
                            "user": old_king["user"], "model": old_king["model"],
                            "color": (239, 68, 68), "start_x": self.arena_cx - 64, "start_y": self.arena_cy + 8,
                            "dx": -310, "dy_peak": 320, "t0": now, "dur": 1.6,
                        })
                    r_idx, _ = self._find_ring_user(uname)
                    if r_idx != -1:
                        self.ring_dancers[r_idx] = None
                    seed = sum(ord(c) for c in uname)
                    king_model = MODERN_CATALOG[seed % 4][0]
                    self.king = self._make_dancer(uname, king_model, (250, 204, 21), role="king", gold=True, vip=True, is_bot=False)
                    self.king["score"] = max(old_king.get("score", 0) + 1, total_coins)
                    self.king["shield_power"] = total_coins
                    self.king["fireworks_at"] = now
                    self.king_shield_until = now + 30.0
                    g_label = (gift_name or "HAND HEARTS").upper()
                    self._add_hype(100.0, now)
                    self._set_camera_cue(
                        now, HD_W / 2.0, 995.0, 1.46, "hand_hearts",
                        f"{g_label} ({total_coins}) • {uname}",
                        self.lang_cfg["msg_king"].format(old=old_king["user"]),
                        duration=4.2,
                    )
                elif total_coins >= 30:
                    slot, d = self._ensure_on_ring(uname, now)
                    d["gold"], d["vip"], d["role"] = True, True, "vip"
                    d["score"] += total_coins
                    d["fireworks_at"] = now
                    d["turbo_until"] = now + 5.0
                    rx, ry = self.ring_coords[slot]
                    g_label = (gift_name or "DOUGHNUT").upper()
                    self._add_hype(55.0, now)
                    self._set_camera_cue(now, rx, ry - 40, 1.46, "doughnut", f"{g_label} ({total_coins}) • {uname}", self.lang_cfg["msg_vip"], duration=3.6)
                elif total_coins >= 20:
                    old_dj = self.dj
                    if old_dj and old_dj["user"].lower() != uname.lower():
                        self.ejected.append({
                            "user": old_dj["user"], "model": old_dj["model"], "color": (239, 68, 68),
                            "start_x": self.dj_x, "start_y": self.dj_y, "dx": 300, "dy_peak": 210, "t0": now, "dur": 1.3,
                        })
                    seed = sum(ord(c) for c in uname)
                    dj_model = MODERN_CATALOG[(seed + 4) % len(MODERN_CATALOG)][0]
                    self.dj = self._make_dancer(uname, dj_model, (250, 204, 21), role="vip", gold=True, vip=True, is_bot=False)
                    self.dj["score"] += total_coins
                    self.dj["fireworks_at"] = now
                    g_label = (gift_name or "HEADPHONES").upper()
                    self._add_hype(40.0, now)
                    self._set_camera_cue(now, HD_W / 2.0 + 215.0, 595.0, 1.46, "headphones", f"{g_label} ({total_coins}) • {uname}", self.lang_cfg["msg_dj"].format(old=old_dj["user"]), duration=3.8)
                elif total_coins >= 5:
                    slot, d = self._ensure_on_ring(uname, now)
                    d["gold"], d["vip"], d["role"] = True, True, "vip"
                    d["score"] += total_coins
                    d["turbo_until"] = now + 4.5
                    rx, ry = self.ring_coords[slot]
                    g_label = (gift_name or "FINGER HEART").upper()
                    self._add_hype(22.0, now)
                    self._set_camera_cue(now, rx, ry - 40, 1.40, "finger_heart", f"{g_label} ({total_coins}) • {uname}", self.lang_cfg["msg_gold"], duration=3.0)
                else:
                    slot, d = self._ensure_on_ring(uname, now)
                    d["score"] += total_coins
                    d["turbo_until"] = now + 3.5
                    rx, ry = self.ring_coords[slot]
                    g_label = (gift_name or "ROSE").upper()
                    self._add_hype(14.0, now)
                    self._set_camera_cue(now, rx, ry - 40, 1.35, "rose", f"{g_label} ({total_coins}) • {uname}", self.lang_cfg["msg_join"], duration=2.6)

    def _compute_auto_director(self, now, is_fever):
        t = now - self.start_time
        beat_pulse = 0.025 * abs(math.sin(now * math.pi / BEAT_SEC))
        shot_dur = 4.2
        cycle_idx = int(t // shot_dur) % 4
        local_u = (t % shot_dur) / shot_dur
        s = (lambda u: u * u * (3 - 2 * u))(min(1.0, local_u / 0.25) if local_u < 0.25 else (max(0.0, (1.0 - local_u) / 0.22) if local_u > 0.78 else 1.0))

        base_cx, base_cy, base_z = HD_W / 2.0 + math.sin(now * 0.9) * 28.0, HD_H / 2.0 + 75.0, 1.04 + beat_pulse
        if self.style in ("arena_royale", "spinner_clash"):
            targets = [
                (HD_W / 2.0 + math.sin(now * 1.1) * 32.0, HD_H / 2.0 + 75.0, 1.04 + beat_pulse),
                (HD_W / 2.0 - 70.0 + local_u * 140.0, 1140.0, 1.22 + beat_pulse),
                (HD_W / 2.0, 1165.0, 1.16 + beat_pulse),
                (HD_W / 2.0 + 70.0 - local_u * 140.0, 1130.0, 1.22 + beat_pulse),
            ]
        elif self.style == "king_duel":
            targets = [
                (HD_W / 2.0, HD_H / 2.0 + 75.0, 1.05 + beat_pulse),
                (HD_W / 2.0, 1135.0, 1.25 + beat_pulse),
                (HD_W / 2.0 - 95.0, 1175.0, 1.20 + beat_pulse),
                (HD_W / 2.0 + 95.0, 1175.0, 1.20 + beat_pulse),
            ]
        else:
            targets = [
                (HD_W / 2.0 + math.sin(now * 1.3) * 40.0, HD_H / 2.0 + 60.0, 1.08 + beat_pulse),
                (HD_W / 2.0, 1130.0, 1.28 + beat_pulse),
                (HD_W / 2.0 + 185.0, 680.0, 1.32 + beat_pulse),
                (HD_W / 2.0 - 110.0 + local_u * 220.0, 1160.0, 1.25 + beat_pulse),
            ]

        tx, ty, tz = targets[cycle_idx]
        if is_fever:
            tz += 0.03 * math.sin(now * 14.0)
            tx += 6.0 * math.sin(now * 20.0)
        return base_cx + (tx - base_cx) * s, base_cy + (ty - base_cy) * s, base_z + (tz - base_z) * s

    def get_camera_state(self, now, is_fever):
        cue = self.camera_cue
        if cue and now <= cue["t1"]:
            t0, t1 = cue["t0"], cue["t1"]
            u = (now - t0) / 0.35 if now < t0 + 0.35 else ((t1 - now) / 0.45 if now > t1 - 0.45 else 1.0)
            s = u * u * (3 - 2 * u)
            def_cx, def_cy, def_z = HD_W / 2.0, HD_H / 2.0 + 75.0, 1.04
            cx = def_cx + (cue["tx"] - def_cx) * s
            cy = def_cy + (cue["ty"] - def_cy) * s
            z = def_z + (cue["tz"] - def_z) * s + 0.02 * abs(math.sin(now * math.pi / BEAT_SEC))
            return {"cx": cx, "cy": cy, "z": z, "is_gift": True, "gift_key": cue["gift_key"], "head": cue["head"], "sub": cue["sub"], "blend": s}
        self.camera_cue = None
        cx, cy, z = self._compute_auto_director(now, is_fever)
        return {"cx": cx, "cy": cy, "z": z, "is_gift": False}

    def snapshot_render_data(self, now):
        with self.lock:
            dt = max(0.0, now - self.last_hype_tick)
            self.last_hype_tick = now
            if now >= self.fever_until:
                if self.hype_pct >= 100.0:
                    self.hype_pct = 32.0
                else:
                    self._add_hype(dt * 0.9, now)
            is_fever = now < self.fever_until

            if self.style in ("goku_live", "vtuber_flow"):
                return {
                    "style": self.style,
                    "elapsed_sec": max(0.0, now - self.start_time),
                    "viewers": self.live_viewers,
                    "hype_pct": self.hype_pct,
                    "is_fever": is_fever,
                    "goal_coins": self.goal_coins,
                    "goal_target": self.goal_target,
                }

            self._step_combat_simulation(now)
            self.ejected = [ej for ej in self.ejected if (now - ej["t0"]) < ej["dur"]]

            ring_snap = []
            for idx, d in enumerate(self.ring_dancers):
                if d is not None:
                    rx, ry = self.ring_coords[idx]
                    ring_snap.append((idx, rx, ry, dict(d)))

            fighters_snap = [dict(f) for f in self.fighters]
            alive_fighters = [f for f in fighters_snap if f["alive"]]
            pool = alive_fighters or fighters_snap
            if self.style == "spinner_clash":
                # Prioritize highest-RPM / highest-KO Beyblades (favoring active human bladers on ties!)
                top_leader = max(pool, key=lambda x: (x["spinner_rpm"], x["kills"], not x.get("is_bot", False), x["hp"])) if pool else None
                top_rpm_val = int(round(top_leader["spinner_rpm"])) if top_leader else 1800
            else:
                top_leader = max(pool, key=lambda x: (x["kills"], x["hp"])) if pool else None
                top_rpm_val = int(round(top_leader["spinner_rpm"])) if top_leader else 1800

            return {
                "style": self.style,
                "stadium_idx": self.stadium_idx,
                "elapsed_sec": max(0.0, now - self.start_time),
                "viewers": self.live_viewers,
                "king": dict(self.king),
                "queen": dict(self.queen),
                "dj": dict(self.dj),
                "ring": ring_snap,
                "ejected": list(self.ejected),
                "fighters": fighters_snap,
                "combat_fx": [dict(fx) for fx in self.combat_fx],
                "round_num": self.round_num,
                "round_rem": max(0.0, self.round_duration - (now - self.round_start)),
                "storm_radius": float(self.storm_radius),
                "alive_cnt": len(alive_fighters),
                "total_fighters": len(fighters_snap),
                "top_killer": top_leader["user"] if top_leader else self.last_round_winner,
                "top_kills": top_leader["kills"] if top_leader else 0,
                "arena_king_user": self.arena_king_user,
                "king_streak": self.king_streak,
                "top_rpm": top_rpm_val,
                "cam": self.get_camera_state(now, is_fever),
                "ticker": self.custom_ticker,
                "hype_pct": self.hype_pct,
                "is_fever": is_fever,
                "spot_slot": (self.spotlight_slot + int(now // 3.5)) % MAX_RING_SLOTS,
                "top_whales": tuple(self.donor_totals.most_common(3)),
                "goal_coins": self.goal_coins,
                "goal_target": self.goal_target,
                "shield_rem": max(0.0, self.king_shield_until - now) if self.style == "club_plaza" else 0.0,
            }


def _draw_battle_fx(rgba_draw, combat_fx, now, cx0, cy0, proj, fonts):
    if not combat_fx:
        return
    d = rgba_draw
    f_pop = fonts.get("badge", fonts["hype"])
    for fx in combat_fx:
        dur = max(0.05, fx["t1"] - fx["t0"])
        prog = min(1.0, max(0.0, (now - fx["t0"]) / dur))
        alpha = int(255 * (1.0 - prog))
        col = fx.get("color", (0, 242, 254))
        ftype = fx["type"]

        if ftype == "beam":
            sx = int(round((fx["x"] - cx0) * proj))
            sy = int(round((fx["y"] - cy0) * proj))
            bw = max(4, int(22 * proj * (1.0 - prog * 0.6)))
            d.rectangle([sx - bw, 225, sx + bw, max(230, sy)], fill=(*col, min(145, alpha)))
            d.ellipse([sx - 34, sy - 14, sx + 34, sy + 14], outline=(*col, alpha), width=3)
        elif ftype == "laser":
            if "x1" in fx:
                fx_x1, fx_y1, fx_x2, fx_y2 = fx["x1"], fx["y1"], fx["x2"], fx["y2"]
            elif "wx1" in fx:
                fx_x1, fx_y1 = war_engine.xz_to_legacy_xy(fx["wx1"], fx["wz1"])
                fx_x2, fx_y2 = war_engine.xz_to_legacy_xy(fx["wx2"], fx["wz2"])
            else:
                continue
            x1 = int(round((fx_x1 - cx0) * proj))
            y1 = int(round((fx_y1 - cy0) * proj))
            x2 = int(round((fx_x2 - cx0) * proj))
            y2 = int(round((fx_y2 - cy0) * proj))
            d.line([(x1, y1), (x2, y2)], fill=(*col, alpha), width=5)
            d.line([(x1, y1), (x2, y2)], fill=(255, 255, 255, alpha), width=2)
            d.ellipse([x2 - 12, y2 - 12, x2 + 12, y2 + 12], fill=(255, 255, 255, alpha))
        elif ftype == "lightning":
            tx = int(round((fx["x"] - cx0) * proj))
            ty = int(round((fx["y"] - cy0) * proj))
            pts = [(tx + (18 if k % 2 == 0 else -18), 230 + int((ty - 230) * (k / 4.0))) for k in range(5)]
            pts[-1] = (tx, ty)
            d.line(pts, fill=(*col, alpha), width=5)
            d.line(pts, fill=(255, 255, 255, alpha), width=2)
        elif ftype == "meteor":
            tx = int(round((fx["x"] - cx0) * proj))
            ty = int(round((fx["y"] - cy0) * proj))
            cur_x = int(tx - 160 * (1.0 - prog))
            cur_y = int(max(220, ty - 420 * (1.0 - prog)))
            d.line([(cur_x - 35, cur_y - 95), (cur_x, cur_y)], fill=(250, 204, 21, alpha), width=7)
            d.ellipse([cur_x - 16, cur_y - 16, cur_x + 16, cur_y + 16], fill=(244, 63, 94, 255), outline=(254, 240, 138, 255), width=2)
            if prog > 0.72:
                r = int(115 * (prog - 0.72) / 0.28)
                d.ellipse([tx - r, ty - r * 0.65, tx + r, ty + r * 0.65], outline=(250, 204, 21, alpha), width=4)
        elif ftype == "shockwave":
            sx = int(round((fx["x"] - cx0) * proj))
            sy = int(round((fx["y"] - cy0) * proj))
            r = max(8, int(fx.get("max_r", 90.0) * proj * prog))
            d.ellipse([sx - r, sy - int(r * 0.65), sx + r, sy + int(r * 0.65)], outline=(*col, alpha), width=3)
        elif ftype == "text":
            sx = int(round((fx["x"] - cx0) * proj))
            sy = int(round((fx["y"] - cy0) * proj - prog * 34))
            if 240 <= sy <= H - 115:
                d.text((sx - 24, sy), fx.get("text", ""), font=f_pop, fill=(*col, min(255, alpha + 30)))


def _render_entity_sprite(canvas, rgb_draw, rgba_draw, ent, frame_idx, now, cam_z, cx0, cy0, proj, is_zoom, is_fever, state, sprites_bank, shadow_ovals, fw_list):
    d = ent["d"]
    fx = int(round((ent["x"] - cx0) * proj))
    fy = int(round((ent["y"] - cy0) * proj))
    if fx + 150 < 0 or fx - 150 > W or fy + 60 < 0 or fy - 340 > H:
        return

    is_spinner = bool(ent.get("is_spinner"))
    eff_scale = cam_z * ent["scale_mult"]
    sk = "s" if eff_scale < 1.22 else ("m" if eff_scale < 1.56 else "l")

    mdata = sprites_bank.get(d["model"]) or next(iter(sprites_bank.values()))
    is_turbo = is_fever or (now < d.get("turbo_until", -999.0))
    step_speed = 2 if is_turbo else 1

    if is_spinner:
        rot_idx = int((d.get("spinner_angle", 0.0) / 30.0)) % 12
        has_sh = now < d.get("shield_until", -999.0)
        sp_im, sp_ox, sp_oy, sw, sh = get_spinner_sprite(d.get("spinner_tier", 1), rot_idx, d["color"], scale_mult=ent["scale_mult"], has_shield=has_sh)
        ov_im, ov_ox, ov_oy, ov_w, ov_h = shadow_ovals[f"{sk}_{'vip' if d.get('vip') else 'norm'}"]
    elif ent["scale_mult"] >= 1.32:
        sp_im, sp_ox, sp_oy, sw, sh = get_scaled_sprite_frame(mdata, ent["scale_mult"], frame_idx * step_speed + ent["idx"] * 5, d.get("gold", False))
        ov_im, ov_ox, ov_oy, ov_w, ov_h = shadow_ovals["l_vip"]
    else:
        sp_im, sp_ox, sp_oy, sw, sh = get_sprite_frame(mdata, sk, frame_idx * step_speed + ent["idx"] * 7, d.get("gold", False))
        ov_mode = "vip" if d.get("vip") else ("spot" if ent["is_spot"] else "norm")
        ov_im, ov_ox, ov_oy, ov_w, ov_h = shadow_ovals[f"{sk}_{ov_mode}"]

    bounce_y = int(abs(math.sin(now * 14.0 + ent["idx"])) * (-10 * proj)) if (is_turbo and not is_spinner) else 0
    if now < d.get("hit_until", -999.0):
        fx += int(math.sin(now * 68.0) * 7 * proj)
    age = now - d.get("joined_at", -10.0)
    drop_y = int(-180 * proj * math.exp(-age * 8.5)) if 0 <= age < 0.50 else 0

    canvas.paste(ov_im, (fx - ov_w // 2 + ov_ox, fy - ov_h // 2 + ov_oy), ov_im)

    dx = fx - sw // 2
    dy = fy - sh + int(8 * proj) + bounce_y + drop_y
    if cam_z <= 1.02:
        dx = max(4, min(W - sw - 4, dx))
        dy = max(254, min(H - sh - 108, dy))
    canvas.paste(sp_im, (dx + sp_ox, dy + sp_oy), sp_im)

    # Golden/Cyan Active Shield Aura for Battle Modes
    if not is_spinner and now < d.get("shield_until", -999.0):
        rgba_draw.ellipse([fx - sw // 2 - 4, dy - 4, fx + sw // 2 + 4, fy + 6], outline=(250, 204, 21, 210), width=3)

    fw_age = now - d.get("fireworks_at", -999.0)
    if 0 <= fw_age <= 1.6:
        fw_idx = min(len(fw_list) - 1, int((fw_age / 1.6) * len(fw_list)))
        fw_im, fw_ox, fw_oy, fw_w, fw_h = fw_list[fw_idx]
        canvas.paste(fw_im, (fx - fw_w // 2 + fw_ox, dy + sh // 3 - fw_h // 2 + fw_oy), fw_im)

    chat_txt = d.get("chat_text") if now < d.get("chat_until", -999.0) else None
    norm_tag, zoom_tag = state._get_tag_pair(d["user"], d["color"], role=d.get("role", "normal"), is_vip=bool(d.get("vip")), chat_text=chat_txt)
    t_img = zoom_tag if is_zoom else norm_tag
    tw, th_tag = t_img.size
    tx = fx - tw // 2
    ty = dy - th_tag - (10 if ent.get("show_hp") else 2)
    if cam_z <= 1.02:
        tx = max(4, min(W - tw - 4, tx))
        ty = max(254, min(H - 122 - th_tag, ty))
    canvas.paste(t_img, (tx, ty), t_img)

    if ent.get("show_hp"):
        hp_frac = max(0.0, min(1.0, d["hp"] / max(1.0, d["max_hp"])))
        bw = 54
        bx0 = max(6, min(W - bw - 6, fx - bw // 2))
        by0 = max(254, ty + th_tag + 2)
        rgb_draw.rectangle([bx0 - 1, by0 - 1, bx0 + bw + 1, by0 + 6], fill=(10, 14, 28), outline=(148, 163, 184))
        fill_col = (250, 204, 21) if now < d.get("titan_until", -999.0) else ((34, 197, 94) if hp_frac > 0.45 else (244, 63, 94))
        fill_w = max(2, int(bw * hp_frac))
        rgb_draw.rectangle([bx0, by0, bx0 + fill_w, by0 + 5], fill=fill_col)


_LAZY_CLUB_CACHE = {"wide": None, "hd": None, "sprites": None}


def render_frame(frame_idx, now, state, sprites_bank, wide_stages, hd_stages, top_hud, viewers_pill_bg, gift_icons, shadow_ovals, fw_frames, fonts):
    snap = state.snapshot_render_data(now)
    style = snap["style"]
    if style == "vtuber_flow":
        if "vtuber_sub" not in fonts:
            fonts["vtuber_sub"] = load_font(FONT_EXTRABOLD, 21)
        war_float_hud = state.ui_cache.get_war_float_hud(
            state.lang, style, state.lang_cfg, gift_labels=state.gift_labels, title_override=state.gift_hud_title
        )
        return vtuber_flow.render_vtuber_frame(
            frame_idx, now, state, snap, war_float_hud, state.gift_hud_mode, state.gift_hud_pos, fonts
        )
    if style == "goku_live":
        if "goku_speech" not in fonts:
            fonts["goku_speech"] = load_font(FONT_EXTRABOLD, 22)
        war_float_hud = state.ui_cache.get_war_float_hud(
            state.lang, style, state.lang_cfg, gift_labels=state.gift_labels, title_override=state.gift_hud_title
        )
        return goku_host.render_goku_frame(
            frame_idx, now, state, snap, war_float_hud, state.gift_hud_mode, state.gift_hud_pos, fonts
        )
    if style in war_engine.WAR_STYLES:
        if "big" not in fonts:
            fonts["big"] = load_font(FONT_BLACK, 24)
        war_float_hud = state.ui_cache.get_war_float_hud(
            state.lang, style, state.lang_cfg, gift_labels=state.gift_labels, title_override=state.gift_hud_title
        )
        return war_engine.render_war_frame_3d(
            frame_idx, now, state, snap, None, war_float_hud, state.gift_hud_mode, gift_icons, fonts,
            gift_hud_pos=state.gift_hud_pos,
        )

    if wide_stages is None or hd_stages is None:
        if _LAZY_CLUB_CACHE["wide"] is None:
            _LAZY_CLUB_CACHE["wide"], _LAZY_CLUB_CACHE["hd"] = ensure_stage_caches("club_plaza")
        wide_stages, hd_stages = _LAZY_CLUB_CACHE["wide"], _LAZY_CLUB_CACHE["hd"]
    if sprites_bank is None:
        if _LAZY_CLUB_CACHE["sprites"] is None:
            _LAZY_CLUB_CACHE["sprites"] = load_all_sprites()
        sprites_bank = _LAZY_CLUB_CACHE["sprites"]
    cur_wide, cur_hd = get_stage_bank(style, wide_stages, hd_stages)
    is_fever = snap["is_fever"]
    beat_idx = int((now / BEAT_SEC) * (4 if is_fever else 2)) % 8
    cam = snap["cam"]
    cam_cx, cam_cy, cam_z = cam["cx"], cam["cy"], cam["z"]

    if cam_z <= 1.015:
        canvas = cur_wide[beat_idx].copy()
        cx0, cy0 = 0.0, 0.0
        proj = W / HD_W
    else:
        crop_w = HD_W / cam_z
        crop_h = HD_H / cam_z
        cx0 = max(0.0, min(HD_W - crop_w, cam_cx - crop_w / 2.0))
        cy0 = max(0.0, min(HD_H - crop_h, cam_cy - crop_h / 2.0))
        crop_box = (int(cx0), int(cy0), int(cx0 + crop_w), int(cy0 + crop_h))
        canvas = cur_hd[beat_idx].resize((W, H), Image.Resampling.NEAREST, box=crop_box)
        proj = W / crop_w

    is_zoom = cam_z >= 1.24
    king = snap["king"]
    queen = snap["queen"]
    dj = snap["dj"]
    ui = state.ui_cache
    rgb_draw = ImageDraw.Draw(canvas)
    rgba_draw = ImageDraw.Draw(canvas, "RGBA")

    # 1. Dynamic Arena Shrinking Barrier (Arena Royale) & Entities Sorted by Y
    if style == "arena_royale":
        shrink = max(0.46, 1.0 - 0.54 * ((22.0 - snap["round_rem"]) / 22.0))
        acx = int(round((state.arena_cx - cx0) * proj))
        acy = int(round((state.arena_cy - 15 - cy0) * proj))
        arx = int(round(415.0 * shrink * proj))
        ary = int(round(305.0 * shrink * proj))
        rgba_draw.ellipse([acx - arx, acy - ary, acx + arx, acy + ary], outline=(244, 63, 94, 195), width=3)

    entities = []
    spot_slot = snap["spot_slot"]
    if style in ("arena_royale", "king_duel", "spinner_clash"):
        for idx, f in enumerate(snap["fighters"]):
            if not f["alive"]:
                continue
            entities.append({
                "idx": idx,
                "x": f["x"],
                "y": f["y"],
                "d": f,
                "scale_mult": f["scale_mult"],
                "is_spot": f["user"].lower() == snap["top_killer"].lower(),
                "is_spinner": (style == "spinner_clash"),
                "show_hp": True,
            })
    else:
        for idx, rx, ry, d in snap["ring"]:
            entities.append({"idx": idx, "x": rx, "y": ry, "d": d, "scale_mult": 1.18 if d["vip"] else 1.0, "is_spot": idx == spot_slot, "show_hp": False})
        entities.append({"idx": 50, "x": state.dj_x, "y": state.dj_y, "d": dj, "scale_mult": 1.15, "is_spot": False, "show_hp": False})
        entities.append({"idx": 60, "x": state.arena_cx + 68, "y": state.arena_cy - 6, "d": queen, "scale_mult": 1.20, "is_spot": False, "show_hp": False})
        entities.append({"idx": 70, "x": state.arena_cx - 64, "y": state.arena_cy + 8, "d": king, "scale_mult": 1.24, "is_spot": False, "show_hp": False})
        for ej_i, ej in enumerate(snap["ejected"]):
            age = now - ej["t0"]
            prog = age / ej["dur"]
            ex = int(ej["start_x"] + ej["dx"] * age)
            ey = int(ej["start_y"] - math.sin(prog * math.pi) * ej["dy_peak"])
            entities.append({
                "idx": 90 + ej_i, "x": ex, "y": ey,
                "d": {"user": ej["user"], "model": ej["model"], "color": ej["color"], "role": "normal", "gold": False, "vip": False, "joined_at": -10, "fireworks_at": -999, "turbo_until": -999, "chat_text": None, "chat_until": -999},
                "scale_mult": 0.92, "is_spot": False, "show_hp": False,
            })

    entities.sort(key=lambda it: it["y"])
    fw_list = fw_frames[1] if is_zoom else fw_frames[0]
    for ent in entities:
        _render_entity_sprite(canvas, rgb_draw, rgba_draw, ent, frame_idx, now, cam_z, cx0, cy0, proj, is_zoom, is_fever, state, sprites_bank, shadow_ovals, fw_list)

    if style != "club_plaza":
        _draw_battle_fx(rgba_draw, snap["combat_fx"], now, cx0, cy0, proj, fonts)

    # 2. Fixed Screen-Space Top HUD + Hype Meter + Viewers + Scoreboard (y=0..248, ZERO OVERLAP)
    active_hud = top_hud if style == "club_plaza" else ui.get_battle_top_hud(state.lang, state.lang_cfg)
    hud_im, hud_ox, hud_oy, _, _ = active_hud
    canvas.paste(hud_im, (hud_ox, hud_oy), hud_im)

    viewers_pill = ui.get_viewers_pill(snap["viewers"], viewers_pill_bg, fonts["viewers"])
    canvas.paste(viewers_pill, (W - 158, 160), viewers_pill)

    clock_pill = ui.get_live_clock_pill(snap["elapsed_sec"], style, fonts)
    canvas.paste(clock_pill, (W - 158, 196), clock_pill)

    hpct = int(round(snap["hype_pct"]))
    hype_bar = ui.get_hype_bar(hpct, is_fever, state.lang_cfg, fonts["hype"])
    canvas.paste(hype_bar, (12, 158), hype_bar)

    if style == "arena_royale":
        sb_im = ui.get_battle_scoreboard_hud("arena_royale", snap["round_num"], snap["round_rem"], snap["alive_cnt"], snap["total_fighters"], snap["top_killer"], f"{snap['top_kills']} K.O.", state.lang_cfg, fonts)
    elif style == "king_duel":
        sb_im = ui.get_battle_scoreboard_hud("king_duel", snap["round_num"], snap["round_rem"], max(0, snap["alive_cnt"] - 1), snap["total_fighters"], snap["arena_king_user"], f"RACHA {snap['king_streak']} K.O.", state.lang_cfg, fonts)
    elif style == "spinner_clash":
        sb_im = ui.get_battle_scoreboard_hud("spinner_clash", snap["round_num"], snap["round_rem"], snap["alive_cnt"], snap["total_fighters"], snap["top_killer"], f"{snap['top_rpm']} RPM", state.lang_cfg, fonts)
    else:
        sb_im = ui.get_club_scoreboard_hud(king["user"], queen["user"], snap["shield_rem"], len(snap["ring"]), state.lang_cfg, fonts)
    canvas.paste(sb_im, (12, 196), sb_im)

    # 3. Fever Frame / Gift Boost Toast / Top Donors + Goal Bar / Ticker
    if is_fever or (cam["is_gift"] and cam["blend"] > 0.15):
        rgb_draw = ImageDraw.Draw(canvas)
        if is_fever:
            f_col = [(250, 204, 21), (0, 242, 254), (244, 63, 94)][frame_idx % 3]
            rgb_draw.rounded_rectangle([6, 6, W - 6, H - 6], radius=18, outline=f_col, width=4)
        if cam["is_gift"] and cam["blend"] > 0.15:
            rgb_draw.rounded_rectangle([8, 8, W - 8, H - 8], radius=18, outline=(250, 204, 21), width=3)

    if cam["is_gift"]:
        toast_im = ui.get_gift_toast(cam["gift_key"], cam["head"], cam["sub"], gift_icons, state.lang_cfg, fonts)
        canvas.paste(toast_im, (18, H - 108), toast_im)
    else:
        whales_strip = ui.get_top_whales_strip(snap["top_whales"], snap["goal_coins"], snap["goal_target"], snap["shield_rem"], state.lang_cfg, fonts)
        canvas.paste(whales_strip, (22, H - 106), whales_strip)
        cta_idx = int(now // 5.0) % len(state.lang_cfg["cta_list"])
        lead_user = king["user"] if style == "club_plaza" else (snap["arena_king_user"] if style == "king_duel" else snap["top_killer"])
        ticker_im = ui.get_ticker_bar(lead_user, dj["user"], cta_idx, snap["ticker"], state.lang_cfg, fonts)
        canvas.paste(ticker_im, (22, H - 70), ticker_im)

    return canvas


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--fps", type=int, default=24)
    parser.add_argument("--lang", type=str, default="en")
    parser.add_argument("--style", type=str, default="faction_war")
    parser.add_argument("--goal-coins", type=int, default=500)
    parser.add_argument("--ambient-bots", type=int, default=1)
    parser.add_argument("--team-a", type=str, default="")
    parser.add_argument("--team-b", type=str, default="")
    parser.add_argument("--gift-hud", type=str, default="floating")
    parser.add_argument("--gift-hud-pos", type=str, default="bottom_right")
    parser.add_argument("--gift-hud-title", type=str, default="")
    parser.add_argument("--gift-labels", type=str, default="")
    parser.add_argument("--vtuber-profile", type=str, default="default")
    parser.add_argument("--sfx", type=int, default=1)
    parser.add_argument("--ensure-assets", action="store_true")
    parser.add_argument("--benchmark", action="store_true")
    parser.add_argument("--preview-out", type=str, default="")
    args = parser.parse_args()

    ensure_default_music()
    war_sfx.ensure_war_sfx_assets()
    if args.ensure_assets:
        ensure_all_stage_caches()
        load_all_sprites()
        print("DANCE_ASSETS_READY", flush=True)
        return

    style = normalize_style(args.style)
    # Lazy-load heavy 2D dance sprites only if starting in club_plaza (saves ~340 MB RAM in 3D War modes!)
    if style == "club_plaza":
        wide_stages, hd_stages = ensure_stage_caches(style)
        sprites_bank = load_all_sprites()
    else:
        wide_stages, hd_stages, sprites_bank = None, None, None

    def _emit_sfx_stderr(name, gain=0.85):
        try:
            sys.stderr.write(f"SFX:{name}:{gain:.2f}\n")
            sys.stderr.flush()
        except Exception:
            pass

    def _emit_tts_stderr(priority, text):
        try:
            clean = str(text or "").replace("\n", " ").replace("\r", " ").strip()[:200]
            if clean:
                sys.stderr.write(f"TTS:{int(priority)}:{clean}\n")
                sys.stderr.flush()
        except Exception:
            pass

    def _emit_music_intensity_stderr(level):
        try:
            sys.stderr.write(f"MUSIC_INTENSITY:{float(level):.2f}\n")
            sys.stderr.flush()
        except Exception:
            pass

    is_live_mode = (not args.preview_out and not args.benchmark)
    sfx_cb = _emit_sfx_stderr if (args.sfx and is_live_mode) else None
    tts_cb = _emit_tts_stderr if is_live_mode else None
    music_cb = _emit_music_intensity_stderr if is_live_mode else None

    parsed_gift_labels = {}
    if args.gift_labels.strip():
        try:
            parsed_gift_labels = war_engine.sanitize_gift_labels(json.loads(args.gift_labels.strip()))
        except Exception:
            parsed_gift_labels = {}

    fps = max(10, min(30, args.fps))
    state = DanceWorldState(
        lang=args.lang,
        ambient_bots=bool(args.ambient_bots),
        style=style,
        goal_target=args.goal_coins,
        team_a=args.team_a,
        team_b=args.team_b,
        gift_hud_mode=args.gift_hud,
        gift_hud_pos=args.gift_hud_pos,
        gift_hud_title=args.gift_hud_title,
        gift_labels=parsed_gift_labels,
        vtuber_profile=args.vtuber_profile,
        on_sfx=sfx_cb,
        on_tts=tts_cb,
        on_music_intensity=music_cb,
    )
    gift_icons, toast_icons, coin_icon = load_gift_icons(state.lang_cfg)
    top_hud, viewers_pill_bg = load_cached_ui_assets(state.lang, state.lang_cfg, gift_icons, coin_icon)
    if style in war_engine.WAR_STYLES or style in ("goku_live", "vtuber_flow"):
        state.ui_cache.get_war_float_hud(state.lang, style, state.lang_cfg, gift_labels=state.gift_labels, title_override=state.gift_hud_title)
    elif style != "club_plaza":
        state.ui_cache.get_battle_top_hud(state.lang, state.lang_cfg)
    shadow_ovals = build_shadow_ovals()
    fw_frames = build_firework_frames()

    fonts = {
        "viewers": load_font(FONT_EXTRABOLD, 15),
        "hype": load_font(FONT_EXTRABOLD, 12),
        "badge": load_font(FONT_BLACK, 11),
        "toast_head": load_font(FONT_BLACK, 15),
        "toast_sub": load_font(FONT_SEMIBOLD, 13),
        "ticker": load_font(FONT_BOLD, 13),
        "ticker_hl": load_font(FONT_BLACK, 13),
        "big": load_font(FONT_BLACK, 24),
    }

    if args.preview_out:
        state.apply_event({"type": "viewers", "count": 482})
        t_sim = time.monotonic()
        if style == "vtuber_flow":
            state.apply_event({"type": "member", "user": "@carlos_rd"})
            state.apply_event({"type": "chat", "user": "@sofia_pr", "text": "Hola! Como estas hoy?"})
            state.apply_event({"type": "vtuber_speech", "user": "@sofia_pr", "text": "¡Hola Sofia! Todo increíble por aquí, ¿desde dónde nos ves?", "duration": 4.5, "mood": "chat"})
        elif style == "goku_live":
            state.apply_event({"type": "member", "user": "@carlos_rd"})
            state.apply_event({"type": "chat", "user": "@sofia_pr", "text": "Hola Goku! Como estas hoy?"})
            state.apply_event({"type": "gift", "user": "@carlos_rd", "giftName": "Finger Heart", "coins": 5, "repeatCount": 1})
        elif style == "faction_war":
            state.apply_event({"type": "chat", "user": "@carlos_rd", "text": state.war3d.team_a_name})
            state.apply_event({"type": "chat", "user": "@sofia_pr", "text": state.war3d.team_b_name})
            state.apply_event({"type": "gift", "user": "@carlos_rd", "giftName": "Doughnut", "coins": 30, "repeatCount": 1})
            state.apply_event({"type": "gift", "user": "@sofia_pr", "giftName": "Finger Heart", "coins": 5, "repeatCount": 1})
        else:
            state.apply_event({"type": "gift", "user": "@carlos_rd", "giftName": "Doughnut", "coins": 30, "repeatCount": 1})
        img = None
        for i in range(42):
            t_sim += 1.0 / 24.0
            img = render_frame(i, t_sim, state, sprites_bank, wide_stages, hd_stages, top_hud, viewers_pill_bg, toast_icons, shadow_ovals, fw_frames, fonts)
        img.save(args.preview_out, format="PNG")
        state.vtuber.close()
        print(f"PREVIEW_READY {args.preview_out}", flush=True)
        return

    if args.benchmark:
        state.apply_event({"type": "viewers", "count": 1436})
        t_auto = []
        for i in range(48):
            t0 = time.perf_counter()
            img = render_frame(i, time.monotonic(), state, sprites_bank, wide_stages, hd_stages, top_hud, viewers_pill_bg, toast_icons, shadow_ovals, fw_frames, fonts)
            _ = img.tobytes()
            t_auto.append((time.perf_counter() - t0) * 1000.0)
        state.apply_event({"type": "gift", "user": "@king_marcus", "giftName": "Hand Hearts", "coins": 100, "repeatCount": 1})
        t_zoom = []
        for i in range(48):
            t0 = time.perf_counter()
            img = render_frame(i, time.monotonic(), state, sprites_bank, wide_stages, hd_stages, top_hud, viewers_pill_bg, toast_icons, shadow_ovals, fw_frames, fonts)
            _ = img.tobytes()
            t_zoom.append((time.perf_counter() - t0) * 1000.0)
        state.vtuber.close()
        print(f"BENCHMARK style={style} auto_avg={sum(t_auto)/len(t_auto):.2f}ms zoom_avg={sum(t_zoom)/len(t_zoom):.2f}ms", flush=True)
        return

    stop_flag = threading.Event()

    def handle_sig(_sig, _frame):
        stop_flag.set()

    signal.signal(signal.SIGTERM, handle_sig)
    signal.signal(signal.SIGINT, handle_sig)

    def stdin_reader():
        try:
            for line in sys.stdin:
                line = line.strip()
                if not line:
                    continue
                try:
                    ev = json.loads(line)
                    state.apply_event(ev)
                except Exception:
                    pass
        except Exception:
            pass
        finally:
            stop_flag.set()

    threading.Thread(target=stdin_reader, daemon=True).start()
    sys.stderr.write("DANCE_WORKER_READY\n")
    sys.stderr.flush()

    frame_idx = 0
    frame_period = 1.0 / float(fps)
    next_frame_t = time.monotonic()
    try:
        while not stop_flag.is_set():
            now = time.monotonic()
            screen = render_frame(frame_idx, now, state, sprites_bank, wide_stages, hd_stages, top_hud, viewers_pill_bg, toast_icons, shadow_ovals, fw_frames, fonts)
            sys.stdout.buffer.write(screen.tobytes())
            sys.stdout.buffer.flush()
            frame_idx += 1
            next_frame_t += frame_period
            now_after = time.monotonic()
            delay = next_frame_t - now_after
            if delay > 0.001:
                time.sleep(min(delay, frame_period))
            elif delay < -0.5:
                next_frame_t = now_after
    except (BrokenPipeError, OSError, ValueError):
        pass
    finally:
        state.vtuber.close()


if __name__ == "__main__":
    main()
