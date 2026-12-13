#!/usr/bin/env python3
"""
goku_host.py — Interactive 2D/2.5D Anime Son Goku Live Host for Projecto 9x.

Features:
  - Articulated anime-style Son Goku with 4 forms:
      Base -> Super Saiyan (SSJ) -> Super Saiyan Blue (SSB) -> Ultra Instinct (UI)
  - Smooth 24 FPS animations:
      idle, wave (greets every viewer who joins), talk (lip-sync + gestures),
      thumbs_up (new follow), powerup (transformation + rocks + lightning),
      kamehameha (energy charge & beam), genkidama (spirit bomb overhead)
  - Greets EVERY viewer entering the LIVE (queued welcome + wave animation)
  - Live chat conversation (manga speech bubble + AI/TTS lip-sync bridge)
  - Clean 9:16 TikTok broadcast HUD + optional floating gift card
"""
import collections
import math
import random
from PIL import Image, ImageDraw

W, H = 720, 1280

GOKU_FORMS = ("base", "ssj", "ssb", "ui")

FORM_META = {
    "base": {
        "name_es": "GOKU BASE",
        "name_en": "BASE GOKU",
        "hair": (22, 24, 34),
        "hair_hi": (66, 74, 98),
        "eye": (20, 22, 30),
        "aura_outer": (96, 195, 255),
        "aura_inner": (225, 246, 255),
        "accent": (56, 189, 248),
        "sky_top": (18, 44, 96),
        "sky_mid": (58, 134, 214),
        "sky_bot": (244, 174, 98),
        "lightning": False,
        "spiky_up": False,
    },
    "ssj": {
        "name_es": "SUPER SAIYAJIN",
        "name_en": "SUPER SAIYAN",
        "hair": (252, 212, 42),
        "hair_hi": (255, 249, 182),
        "eye": (36, 194, 136),
        "aura_outer": (250, 184, 22),
        "aura_inner": (255, 246, 170),
        "accent": (250, 204, 21),
        "sky_top": (34, 22, 54),
        "sky_mid": (122, 64, 32),
        "sky_bot": (245, 168, 48),
        "lightning": True,
        "spiky_up": True,
    },
    "ssb": {
        "name_es": "SUPER SAIYAJIN BLUE",
        "name_en": "SUPER SAIYAN BLUE",
        "hair": (34, 198, 252),
        "hair_hi": (188, 244, 255),
        "eye": (32, 210, 255),
        "aura_outer": (18, 136, 255),
        "aura_inner": (175, 244, 255),
        "accent": (38, 212, 255),
        "sky_top": (8, 22, 58),
        "sky_mid": (18, 72, 146),
        "sky_bot": (54, 178, 232),
        "lightning": True,
        "spiky_up": True,
    },
    "ui": {
        "name_es": "ULTRA INSTINTO",
        "name_en": "ULTRA INSTINCT",
        "hair": (222, 230, 245),
        "hair_hi": (255, 255, 255),
        "eye": (205, 218, 236),
        "aura_outer": (164, 182, 255),
        "aura_inner": (248, 252, 255),
        "accent": (212, 224, 255),
        "sky_top": (12, 10, 32),
        "sky_mid": (48, 28, 86),
        "sky_bot": (118, 96, 178),
        "lightning": True,
        "spiky_up": True,
    },
}

GOKU_GIFT_DEFAULTS = {
    "es": {
        "rose": "Saludo + Ki",
        "finger_heart": "Super Saiyajin",
        "headphones": "Kamehameha",
        "doughnut": "SSJ Blue",
        "hand_hearts": "Genkidama UI",
    },
    "en": {
        "rose": "Greet + Ki",
        "finger_heart": "Super Saiyan",
        "headphones": "Kamehameha",
        "doughnut": "SSJ Blue",
        "hand_hearts": "Spirit Bomb UI",
    },
}

GREET_LINES_ES = (
    "¡Hola {u}! ¡Qué gusto verte por aquí!",
    "¡Hey {u}! ¡Bienvenido al entrenamiento!",
    "¡Oye {u}! ¡Siento un Ki genial en ti!",
    "¡Qué tal {u}! ¡Quédate a charlar conmigo!",
    "¡Hola {u}! ¡Listo para elevar nuestro Ki!",
)

GREET_LINES_EN = (
    "Hey {u}! Awesome to see you here!",
    "Hi {u}! Welcome to the training live!",
    "Yo {u}! I can sense your strong Ki!",
    "Hey {u}! Come hang out and chat with me!",
)

IDLE_CHAT_ES = (
    "¡Hola a todos! Escriban en el chat, ¡los estoy leyendo!",
    "¿Alguien tiene hambre? ¡Después de entrenar comeré diez platos!",
    "¡Toquen la pantalla para cargar mi Ki al máximo!",
    "¿Qué técnica quieren ver? ¡Puedo hacer el Kamehameha!",
    "¡Pregúntenme lo que quieran en el chat, amigos!",
)

IDLE_CHAT_EN = (
    "Hey everyone! Drop a message in chat, I'm reading you!",
    "Man, training makes me hungry! What are you guys up to?",
    "Tap the screen to power up my Ki to the max!",
    "Ask me anything in the chat! Let's train together!",
)

_BG_CACHE = {}


def _lerp(a, b, t):
    return a + (b - a) * t


def _lerp_rgb(c1, c2, t):
    return (
        int(max(0, min(255, c1[0] + (c2[0] - c1[0]) * t))),
        int(max(0, min(255, c1[1] + (c2[1] - c1[1]) * t))),
        int(max(0, min(255, c1[2] + (c2[2] - c1[2]) * t))),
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
    if len(lines) == max_lines and len(words) > 0:
        while len(lines[-1]) > 4 and draw.textlength(lines[-1], font=font) > max_w:
            lines[-1] = lines[-1][:-2] + "…"
    return lines


def _build_background(form_key):
    if form_key in _BG_CACHE:
        return _BG_CACHE[form_key]

    meta = FORM_META.get(form_key, FORM_META["base"])
    img = Image.new("RGB", (W, H), meta["sky_top"])
    draw = ImageDraw.Draw(img)

    # 1. Sky vertical gradient (horizon at y=760)
    horizon_y = 760
    for y in range(0, horizon_y, 2):
        t = y / float(horizon_y)
        if t < 0.55:
            col = _lerp_rgb(meta["sky_top"], meta["sky_mid"], t / 0.55)
        else:
            col = _lerp_rgb(meta["sky_mid"], meta["sky_bot"], (t - 0.55) / 0.45)
        draw.rectangle([0, y, W, y + 2], fill=col)

    # 2. Sun / Cosmic glow behind Goku
    sun_cx, sun_cy = W // 2, 540
    for r in range(280, 30, -14):
        alpha_t = 1.0 - (r / 280.0)
        glow_col = _lerp_rgb(meta["sky_mid"], meta["aura_inner"], alpha_t * 0.48)
        draw.ellipse([sun_cx - r, sun_cy - r, sun_cx + r, sun_cy + r], fill=glow_col)

    # 3. Stars for UI / SSB / SSJ
    if form_key in ("ui", "ssb", "ssj"):
        rng = random.Random(42 + hash(form_key) % 100)
        for _ in range(55 if form_key == "ui" else 24):
            sx = rng.randint(15, W - 15)
            sy = rng.randint(30, 520)
            sr = rng.choice((1, 1, 2))
            draw.ellipse([sx - sr, sy - sr, sx + sr, sy + sr], fill=(235, 244, 255))

    # 4. Distant Dragon Ball mountains (Mount Paozu / Namek spires)
    m_far = _lerp_rgb(meta["sky_mid"], (24, 30, 52), 0.52)
    m_near = _lerp_rgb(meta["sky_mid"], (18, 22, 36), 0.72)
    draw.polygon([
        (0, horizon_y), (0, 620), (88, 535), (165, 610), (245, 555),
        (335, 640), (430, 575), (535, 515), (625, 605), (720, 545), (720, horizon_y)
    ], fill=m_far)
    draw.polygon([
        (0, horizon_y), (0, 680), (110, 600), (210, 665), (300, 635),
        (450, 650), (575, 590), (665, 655), (720, 620), (720, horizon_y)
    ], fill=m_near)

    # 5. Ground plateau (Tenkaichi Budokai / Rocky training arena perspective)
    g_top = _lerp_rgb(meta["sky_bot"], (72, 58, 48), 0.72)
    g_bot = (22, 20, 28)
    for y in range(horizon_y, H, 2):
        t = (y - horizon_y) / float(H - horizon_y)
        col = _lerp_rgb(g_top, g_bot, t)
        draw.rectangle([0, y, W, y + 2], fill=col)

    # Perspective stone tile grid on arena floor
    tile_col = _lerp_rgb(g_top, (255, 255, 255), 0.14)
    for i in range(-6, 7):
        x_top = W // 2 + i * 48
        x_bot = W // 2 + i * 168
        draw.line([(x_top, horizon_y + 12), (x_bot, H)], fill=tile_col, width=2)
    for r_idx in range(1, 9):
        t = (r_idx / 9.0) ** 1.65
        gy = int(horizon_y + 12 + t * (H - horizon_y - 12))
        draw.line([(0, gy), (W, gy)], fill=tile_col, width=2)

    # Arena floor center ring
    ring_col = _lerp_rgb(meta["accent"], (255, 255, 255), 0.25)
    draw.ellipse([110, 820, W - 110, 1020], outline=ring_col, width=4)
    draw.ellipse([145, 842, W - 145, 998], outline=tile_col, width=2)

    _BG_CACHE[form_key] = img
    return img


class GokuHostState:
    """State machine for the interactive Son Goku Live Host."""

    def __init__(self, lang="es", on_sfx=None, on_tts=None):
        self.lang = "en" if str(lang).lower() == "en" else "es"
        self.on_sfx = on_sfx
        self.on_tts = on_tts

        self.form = "base"
        self.form_until = 0.0
        self.ki_pct = 24.0
        self.power_level = 9001

        self.pose = "idle"
        self.pose_started = 0.0
        self.pose_until = 0.0

        self.speech_text = (
            "¡Hola! Soy Goku. ¡Entra y escríbeme en el chat!"
            if self.lang == "es"
            else "Hey! I'm Goku! Join in and chat with me!"
        )
        self.speech_user = ""
        self.speech_started = 0.0
        self.speech_until = 4.0
        self.talking = False

        self.greet_queue = collections.deque(maxlen=20)
        self.recent_greeted = collections.deque(maxlen=6)
        self.greeted_total = 0
        self.chat_feed = collections.deque(maxlen=5)
        self.last_greet_at = 0.0
        self.last_idle_talk = 0.0

        self.shake_until = 0.0
        self.shake_amp = 0.0
        self.flash_until = 0.0
        self.flash_col = (255, 255, 255)
        self.beam_until = 0.0
        self.beam_start = 0.0

        self.gift_banner = None
        self.particles = []
        self.rocks = [
            {"x": 115 + i * 98, "y": 840 + (i % 3) * 35, "s": 9 + (i % 4) * 4, "ph": i * 1.1}
            for i in range(6)
        ]

    def _sfx(self, name, gain=0.75):
        if callable(self.on_sfx):
            try:
                self.on_sfx(name, gain)
            except Exception:
                pass

    def _quick_reply_for_chat(self, user, text):
        low = str(text or "").lower()
        is_en = self.lang == "en"
        if any(k in low for k in ("hola", "buenas", "saludo", "hey", "hello", "hi", "wenas")):
            return (
                f"¡Hola {user}! ¡Qué alegría saludarte en el LIVE!"
                if not is_en else f"Hey {user}! So glad to see you in the LIVE!"
            )
        if any(k in low for k in ("kame", "ataque", "poder", "pelea", "fight", "battle")):
            return (
                f"¡Oye {user}! ¡Me encantan los combates! ¡Kamehameha!"
                if not is_en else f"Yo {user}! I love a good fight! Kamehameha!"
            )
        if any(k in low for k in ("vegeta", "gohan", "piccolo", "freezer", "broly", "krilin")):
            return (
                f"¡Jaja {user}! ¡Mis amigos siempre me ayudan a ser más fuerte!"
                if not is_en else f"Haha {user}! My rivals always push me to get stronger!"
            )
        if any(k in low for k in ("hambre", "comer", "comida", "food", "eat", "ramen")):
            return (
                f"¡Uf {user}! ¡Me dio hambre solo de escucharte! ¡Vamos a comer!"
                if not is_en else f"Whoa {user}! Now I'm starving just thinking about food!"
            )
        if any(k in low for k in ("ssj", "super", "blue", "instinto", "transform", "ki")):
            return (
                f"¡Mira esto {user}! ¡Vamos a superar nuestros límites!"
                if not is_en else f"Watch this {user}! Let's break past our limits!"
            )
        if "?" in low or "¿" in low:
            return (
                f"¡Buena pregunta {user}! ¡Con entrenamiento todo es posible!"
                if not is_en else f"Great question {user}! With training, anything is possible!"
            )
        return (
            f"¡Genial {user}! ¡Me encanta platicar contigo, sigamos entrenando!"
            if not is_en else f"Awesome {user}! Love chatting with you, let's keep training!"
        )

    def handle_member(self, user, now):
        clean_u = str(user or "amigo").strip().lstrip("@")[:18]
        self.greeted_total += 1
        self.recent_greeted.appendleft(clean_u)
        self.chat_feed.appendleft({
            "kind": "join",
            "user": clean_u,
            "text": "¡Entró al LIVE!" if self.lang == "es" else "Joined the LIVE!",
            "ts": now,
        })
        self.ki_pct = min(100.0, self.ki_pct + 4.0)
        self.power_level += 120
        self.greet_queue.append(clean_u)
        self._sfx("member_join", 0.45)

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
        self.ki_pct = min(100.0, self.ki_pct + 6.0)
        self.power_level += 250

        low = clean_t.lower()
        if "kame" in low:
            self._trigger_kamehameha(clean_u, now)
        elif "ssj" in low or "saiyajin" in low or "saiyan" in low:
            self._set_form("ssj", now, dur=28.0)
        elif "blue" in low:
            self._set_form("ssb", now, dur=28.0)
        elif "instinto" in low or "instinct" in low:
            self._set_form("ui", now, dur=28.0)

        # Show immediate visual reply (will be seamlessly upgraded if AI TTS sends goku_speech)
        reply = self._quick_reply_for_chat(clean_u, clean_t)
        self.set_speech(clean_u, reply, now, duration=4.2, pose="talk")

    def handle_speech(self, user, text, duration, mood, now):
        clean_t = str(text or "").strip()[:140]
        if not clean_t:
            return
        dur = max(1.8, min(11.0, float(duration or 3.6)))
        pose = "wave" if mood == "member" else ("thumbs_up" if mood == "follow" else "talk")
        self.set_speech(str(user or ""), clean_t, now, duration=dur, pose=pose)

    def handle_like(self, user, count, now):
        cnt = max(1, min(100, int(count or 1)))
        self.ki_pct += cnt * 1.4
        self.power_level += cnt * 35
        if self.ki_pct >= 100.0:
            self.ki_pct = 12.0
            idx = GOKU_FORMS.index(self.form)
            nxt = GOKU_FORMS[min(len(GOKU_FORMS) - 1, idx + 1)]
            if nxt == self.form:
                nxt = "ssj"
            self._set_form(nxt, now, dur=35.0)
            lbl = FORM_META[nxt]["name_es" if self.lang == "es" else "name_en"]
            msg = (
                f"¡GRACIAS POR LOS LIKES! ¡{lbl} ACTIVADO!"
                if self.lang == "es" else f"THANKS FOR THE LIKES! {lbl} UNLOCKED!"
            )
            self.set_speech(user, msg, now, duration=4.5, pose="powerup")

    def handle_follow(self, user, now):
        clean_u = str(user or "amigo").strip().lstrip("@")[:18]
        self.chat_feed.appendleft({
            "kind": "follow",
            "user": clean_u,
            "text": "¡Nuevo Guerrero Z!" if self.lang == "es" else "New Z-Fighter!",
            "ts": now,
        })
        self.power_level += 600
        self.ki_pct = min(100.0, self.ki_pct + 15.0)
        msg = (
            f"¡Genial {clean_u}! ¡Ya eres parte de los Guerreros Z!"
            if self.lang == "es" else f"Awesome {clean_u}! You're officially a Z-Fighter!"
        )
        self.set_speech(clean_u, msg, now, duration=4.2, pose="thumbs_up")
        self._sfx("victory_fanfare", 0.55)

    def handle_gift(self, user, gift_name, coins, repeat_count, now):
        clean_u = str(user or "Guerrero").strip().lstrip("@")[:18]
        total_coins = max(1, int(coins or 1)) * max(1, int(repeat_count or 1))
        self.power_level += total_coins * 350
        self.ki_pct = min(100.0, self.ki_pct + total_coins * 3.5)

        if total_coins >= 100:
            self._set_form("ui", now, dur=55.0)
            self._trigger_genkidama(clean_u, now)
            action = "GENKIDAMA ULTRA INSTINTO" if self.lang == "es" else "ULTRA INSTINCT SPIRIT BOMB"
        elif total_coins >= 30:
            self._set_form("ssb", now, dur=45.0)
            action = "SUPER SAIYAJIN BLUE" if self.lang == "es" else "SUPER SAIYAN BLUE"
            msg = (
                f"¡INCREÍBLE {clean_u}! ¡Activaste el Super Saiyajin Blue!"
                if self.lang == "es" else f"INCREDIBLE {clean_u}! Super Saiyan Blue activated!"
            )
            self.set_speech(clean_u, msg, now, duration=5.0, pose="powerup")
        elif total_coins >= 20:
            if self.form == "base":
                self._set_form("ssj", now, dur=35.0)
            self._trigger_kamehameha(clean_u, now)
            action = "KAMEHAMEHA x10"
        elif total_coins >= 5:
            self._set_form("ssj", now, dur=38.0)
            action = "SUPER SAIYAJIN" if self.lang == "es" else "SUPER SAIYAN"
            msg = (
                f"¡GRACIAS {clean_u}! ¡Siente el poder del Super Saiyajin!"
                if self.lang == "es" else f"THANKS {clean_u}! Feel the Super Saiyan power!"
            )
            self.set_speech(clean_u, msg, now, duration=4.6, pose="powerup")
        else:
            action = "SALUDO + KI" if self.lang == "es" else "GREET + KI"
            msg = (
                f"¡Muchas gracias {clean_u} por esa energía! ¡A entrenar!"
                if self.lang == "es" else f"Thank you {clean_u} for the energy! Let's train!"
            )
            self.set_speech(clean_u, msg, now, duration=4.0, pose="wave")
            self._sfx("gift_rose", 0.65)

        self.gift_banner = {
            "user": clean_u,
            "gift": str(gift_name or "Gift")[:20],
            "coins": total_coins,
            "action": action,
            "until": now + 4.8,
        }
        self.chat_feed.appendleft({
            "kind": "gift",
            "user": clean_u,
            "text": f"REGALO: {action} ({total_coins})",
            "ts": now,
        })

    def _set_form(self, form_key, now, dur=35.0):
        if form_key not in FORM_META:
            return
        self.form = form_key
        self.form_until = now + dur
        self.pose = "powerup"
        self.pose_started = now
        self.pose_until = now + 2.6
        self.shake_until = now + 1.2
        self.shake_amp = 9.0
        self.flash_until = now + 0.45
        self.flash_col = FORM_META[form_key]["aura_inner"]
        self._sfx("nuke_impact" if form_key == "ui" else "missile_launch", 0.72)

    def _trigger_kamehameha(self, user, now):
        self.pose = "kamehameha"
        self.pose_started = now
        self.pose_until = now + 4.2
        self.beam_start = now + 1.25
        self.beam_until = now + 4.1
        self.shake_until = now + 3.8
        self.shake_amp = 7.5
        msg = f"¡KA... ME... HA... ME... HAAA! ¡Para ti {user}!" if self.lang == "es" else f"KA... ME... HA... ME... HAAA! For you {user}!"
        self.set_speech(user, msg, now, duration=4.2, pose="kamehameha")
        self._sfx("laser_beam", 0.8)

    def _trigger_genkidama(self, user, now):
        self.pose = "genkidama"
        self.pose_started = now
        self.pose_until = now + 5.5
        self.shake_until = now + 4.8
        self.shake_amp = 10.0
        msg = (
            f"¡TODOS DENME SU ENERGÍA! ¡GENKIDAMA POR {user}!"
            if self.lang == "es" else f"EVERYONE LEND ME YOUR ENERGY! SPIRIT BOMB FOR {user}!"
        )
        self.set_speech(user, msg, now, duration=5.5, pose="genkidama")
        self._sfx("nuke_impact", 0.85)

    def set_speech(self, user, text, now, duration=4.0, pose="talk"):
        self.speech_user = str(user or "").strip().lstrip("@")[:20]
        self.speech_text = str(text or "").strip()[:140]
        self.speech_started = now
        self.speech_until = now + max(1.5, float(duration))
        self.talking = True
        # Don't interrupt epic special attack poses with regular talk/wave
        if self.pose in ("kamehameha", "genkidama", "powerup") and now < self.pose_until and pose in ("talk", "wave"):
            return
        self.pose = pose
        self.pose_started = now
        self.pose_until = max(self.pose_until if pose == self.pose else 0.0, now + max(2.2, float(duration)))

    def tick(self, now):
        # Expire transformation back to Base if timer passed
        if self.form != "base" and self.form_until > 0 and now > self.form_until:
            self.form = "base"
            self.form_until = 0.0

        # Expire pose back to idle
        if self.pose != "idle" and now > self.pose_until:
            self.pose = "idle"

        self.talking = now < self.speech_until

        # Process pending member greetings one by one so EVERY newcomer gets greeted!
        if self.greet_queue and (now - self.last_greet_at) >= 2.2:
            if self.pose not in ("kamehameha", "genkidama", "powerup"):
                uname = self.greet_queue.popleft()
                self.last_greet_at = now
                pool = GREET_LINES_ES if self.lang == "es" else GREET_LINES_EN
                line = random.choice(pool).format(u=uname)
                self.set_speech(uname, line, now, duration=3.2, pose="wave")

        # Keep Goku lively if chat has been quiet for 14 seconds
        if not self.talking and not self.greet_queue and (now - self.last_idle_talk) > 14.0 and (now - self.speech_until) > 9.0:
            self.last_idle_talk = now
            pool = IDLE_CHAT_ES if self.lang == "es" else IDLE_CHAT_EN
            self.set_speech("", random.choice(pool), now, duration=4.8, pose="talk")

        # Update floating Ki energy particles
        target_p = 28 if self.form != "base" or self.pose in ("powerup", "kamehameha", "genkidama") else 12
        while len(self.particles) < target_p:
            self.particles.append({
                "x": W // 2 + random.uniform(-175, 175),
                "y": random.uniform(540, 950),
                "vy": random.uniform(45, 130),
                "vx": random.uniform(-14, 14),
                "r": random.uniform(2.5, 6.5),
                "life": random.uniform(0.4, 1.0),
            })
        alive_p = []
        for p in self.particles:
            p["y"] -= p["vy"] * 0.042
            p["x"] += p["vx"] * 0.042
            p["life"] -= 0.028
            if p["life"] > 0 and p["y"] > 180:
                alive_p.append(p)
        self.particles = alive_p


# ---------------------------------------------------------------------------
# Articulated Anime Son Goku Renderer
# ---------------------------------------------------------------------------

def _rot_pt(cx, cy, dx, dy, ang_rad):
    c = math.cos(ang_rad)
    s = math.sin(ang_rad)
    return (cx + dx * c - dy * s, cy + dx * s + dy * c)


def _draw_capsule(draw, p1, p2, radius, fill, outline=(18, 18, 24), width=3):
    x1, y1 = p1
    x2, y2 = p2
    dx, dy = x2 - x1, y2 - y1
    length = math.hypot(dx, dy)
    if length < 1e-3:
        draw.ellipse([x1 - radius, y1 - radius, x1 + radius, y1 + radius], fill=fill, outline=outline, width=width)
        return
    nx, ny = -dy / length * radius, dx / length * radius
    poly = [(x1 + nx, y1 + ny), (x2 + nx, y2 + ny), (x2 - nx, y2 - ny), (x1 - nx, y1 - ny)]
    draw.ellipse([x1 - radius, y1 - radius, x1 + radius, y1 + radius], fill=fill, outline=outline, width=width)
    draw.ellipse([x2 - radius, y2 - radius, x2 + radius, y2 + radius], fill=fill, outline=outline, width=width)
    draw.polygon(poly, fill=fill)
    draw.line([(x1 + nx, y1 + ny), (x2 + nx, y2 + ny)], fill=outline, width=width)
    draw.line([(x1 - nx, y1 - ny), (x2 - nx, y2 - ny)], fill=outline, width=width)


def _draw_aura(draw, cx, cy, now, meta, intensity=1.0):
    outer = meta["aura_outer"]
    inner = meta["aura_inner"]
    sky = meta["sky_mid"]
    pulse = 1.0 + 0.06 * math.sin(now * 14.0)
    scale = (0.85 + 0.35 * intensity) * pulse

    # Multi-layered flame silhouette behind Goku (pure RGB pre-blended for ultra-fast 60+ FPS!)
    c_outer_soft = _lerp_rgb(sky, outer, min(0.85, 0.48 * intensity))
    c_outer_mid = _lerp_rgb(sky, outer, min(0.95, 0.78 * intensity))
    c_inner = _lerp_rgb(outer, inner, 0.72)
    for layer_idx, (col, sc) in enumerate((
        (c_outer_soft, 1.24 * scale),
        (c_outer_mid, 1.04 * scale),
        (c_inner, 0.82 * scale),
    )):
        pts = []
        n_spikes = 14
        for i in range(n_spikes * 2):
            ang = -math.pi + (i / float(n_spikes * 2)) * 2.0 * math.pi
            is_tip = (i % 2 == 0)
            flicker = 1.0 + 0.14 * math.sin(now * (11.0 + layer_idx * 4.0) + i * 1.7)
            rx = (138 if is_tip else 96) * sc * flicker
            ry = (255 if is_tip else 190) * sc * flicker
            if math.sin(ang) < 0:
                ry *= 1.18
            px = cx + math.cos(ang) * rx
            py = cy - 18 + math.sin(ang) * ry
            pts.append((px, py))
        draw.polygon(pts, fill=col)

    # Lightning bolts for SSJ / SSB / UI
    if meta["lightning"] or intensity > 1.2:
        rng = random.Random(int(now * 16.0))
        bolt_col = (232, 248, 255)
        for _ in range(3 if intensity <= 1.1 else 5):
            bx = cx + rng.uniform(-135, 135)
            by = cy + rng.uniform(-190, 120)
            bpts = [(bx, by)]
            for _s in range(4):
                bx += rng.uniform(-34, 34)
                by += rng.uniform(-42, 42)
                bpts.append((bx, by))
            draw.line(bpts, fill=bolt_col, width=3)


def _draw_goku_hair(draw, hx, hy, meta, now, talking_bob=0.0):
    hair = meta["hair"]
    hi = meta["hair_hi"]
    out = (16, 16, 22)
    sway = math.sin(now * 5.0) * 4.0 + talking_bob * 0.4

    if not meta["spiky_up"]:
        # Iconic Base Goku asymmetric hair silhouette
        # Back-left large spikes (4 iconic spikes)
        left_spikes = [
            [(hx - 48, hy - 14), (hx - 122 + sway, hy - 54), (hx - 42, hy - 48)],
            [(hx - 54, hy - 2), (hx - 134 + sway * 1.1, hy - 12), (hx - 48, hy - 22)],
            [(hx - 50, hy + 12), (hx - 118 + sway, hy + 24), (hx - 46, hy - 2)],
            [(hx - 40, hy - 38), (hx - 98 + sway * 0.8, hy - 96), (hx - 16, hy - 58)],
        ]
        # Back-right iconic spikes (3 spikes)
        right_spikes = [
            [(hx + 46, hy - 20), (hx + 118 + sway, hy - 66), (hx + 28, hy - 54)],
            [(hx + 52, hy - 4), (hx + 126 + sway * 1.1, hy - 16), (hx + 46, hy - 26)],
            [(hx + 48, hy + 10), (hx + 106 + sway, hy + 20), (hx + 44, hy - 4)],
        ]
        # Top crown spikes
        top_spikes = [
            [(hx - 24, hy - 52), (hx - 22 + sway, hy - 114), (hx + 10, hy - 58)],
            [(hx - 4, hy - 56), (hx + 34 + sway, hy - 118), (hx + 36, hy - 50)],
        ]
        for sp in left_spikes + right_spikes + top_spikes:
            draw.polygon(sp, fill=hair, outline=out, width=3)

        # Hair dome
        draw.ellipse([hx - 58, hy - 68, hx + 58, hy + 6], fill=hair, outline=out, width=3)

        # Anime highlight streaks on hair
        draw.polygon([(hx - 34, hy - 52), (hx - 10, hy - 60), (hx - 18, hy - 42)], fill=hi)
        draw.polygon([(hx + 8, hy - 56), (hx + 32, hy - 48), (hx + 14, hy - 40)], fill=hi)
    else:
        # Super Saiyan / SSB / Ultra Instinct full-volume anime hair!
        up_spikes = [
            [(hx - 54, hy - 4), (hx - 118 + sway, hy - 68), (hx - 30, hy - 54)],
            [(hx - 48, hy - 26), (hx - 102 + sway, hy - 122), (hx - 10, hy - 64)],
            [(hx - 34, hy - 46), (hx - 54 + sway, hy - 156), (hx + 10, hy - 64)],
            [(hx - 16, hy - 52), (hx + 4 + sway, hy - 168), (hx + 30, hy - 58)],
            [(hx + 6, hy - 50), (hx + 62 + sway, hy - 146), (hx + 48, hy - 42)],
            [(hx + 28, hy - 38), (hx + 106 + sway, hy - 104), (hx + 54, hy - 10)],
            [(hx + 42, hy - 14), (hx + 112 + sway, hy - 42), (hx + 48, hy + 10)],
            [(hx - 52, hy + 8), (hx - 106 + sway, hy - 22), (hx - 42, hy - 20)],
        ]
        for sp in up_spikes:
            draw.polygon(sp, fill=hair, outline=out, width=3)
        draw.ellipse([hx - 58, hy - 72, hx + 58, hy + 4], fill=hair, outline=out, width=3)
        # Bright golden/cyan/silver inner shine spikes
        draw.polygon([(hx - 20, hy - 62), (hx - 34 + sway, hy - 134), (hx - 2, hy - 68)], fill=hi)
        draw.polygon([(hx + 2, hy - 62), (hx + 8 + sway, hy - 144), (hx + 22, hy - 64)], fill=hi)
        draw.polygon([(hx + 20, hy - 54), (hx + 54 + sway, hy - 118), (hx + 38, hy - 48)], fill=hi)


def _draw_goku_bangs(draw, hx, hy, meta):
    hair = meta["hair"]
    out = (16, 16, 22)
    # Front forehead bangs (drawn AFTER face so they overlap the forehead nicely)
    bangs = [
        [(hx - 34, hy - 42), (hx - 16, hy - 8), (hx - 14, hy - 44)],
        [(hx + 10, hy - 44), (hx + 22, hy - 6), (hx + 32, hy - 42)],
        [(hx - 12, hy - 46), (hx - 2, hy - 18), (hx + 10, hy - 46)],
    ]
    for b in bangs:
        draw.polygon(b, fill=hair, outline=out, width=2)


def _draw_goku_character(canvas, rgba_draw, goku: GokuHostState, now, cx, cy):
    draw = ImageDraw.Draw(canvas)
    meta = FORM_META.get(goku.form, FORM_META["base"])
    out = (18, 18, 26)

    # Breathing + gentle levitation
    hover_y = math.sin(now * 3.1) * 8.0
    if goku.pose in ("powerup", "kamehameha", "genkidama"):
        hover_y = math.sin(now * 16.0) * 3.5 - 10.0
    cy = cy + hover_y

    # Aura intensity
    aura_int = 0.52 if goku.form == "base" else 1.15
    if goku.pose in ("powerup", "kamehameha", "genkidama"):
        aura_int = 1.45

    # Aura & ground shadow already drawn on fx_back behind Goku!

    # Colors (Gi, skin, belt, boots)
    skin = (248, 206, 174)
    skin_sh = (224, 174, 140)
    gi_orange = (244, 106, 24)
    gi_shadow = (206, 74, 14)
    gi_blue = (28, 72, 168)
    gi_blue_hi = (52, 108, 214)

    # Key body anchors
    hip_y = cy + 128
    shoulder_y = cy - 12
    head_x = cx + (math.sin(now * 4.5) * 4.0 if goku.talking else 0.0)
    head_y = cy - 76 + (math.sin(now * 9.0) * 2.5 if goku.talking else 0.0)

    # 1. Legs & Boots (standing / floating martial arts stance)
    leg_spread = 36 if goku.pose != "kamehameha" else 52
    l_hip = (cx - 26, hip_y)
    r_hip = (cx + 26, hip_y)
    l_knee = (cx - leg_spread - 8, hip_y + 74)
    r_knee = (cx + leg_spread + 8, hip_y + 74)
    l_foot = (cx - leg_spread - 16, hip_y + 150)
    r_foot = (cx + leg_spread + 16, hip_y + 150)

    # Baggy orange Gi pants
    _draw_capsule(draw, l_hip, l_knee, 27, gi_orange, out, 3)
    _draw_capsule(draw, r_hip, r_knee, 27, gi_orange, out, 3)
    _draw_capsule(draw, l_knee, (l_foot[0], l_foot[1] - 28), 24, gi_shadow, out, 3)
    _draw_capsule(draw, r_knee, (r_foot[0], r_foot[1] - 28), 24, gi_shadow, out, 3)

    # Blue boots with yellow/red trim
    for fx, fy, side in ((l_foot[0], l_foot[1], -1), (r_foot[0], r_foot[1], 1)):
        draw.rounded_rectangle([fx - 22, fy - 42, fx + 22, fy + 8], radius=10, fill=gi_blue, outline=out, width=3)
        draw.rectangle([fx - 22, fy - 40, fx + 22, fy - 31], fill=(246, 204, 48), outline=out, width=2)
        draw.ellipse([fx - 26 + side * 6, fy - 12, fx + 26 + side * 6, fy + 16], fill=gi_blue, outline=out, width=3)
        draw.line([(fx - 20, fy - 16), (fx + 20, fy - 16)], fill=(230, 54, 46), width=4)

    # 2. Flowing Blue Obi Belt tails (animated with Ki wind)
    wind = math.sin(now * (10.0 if aura_int > 1.0 else 4.0)) * 18.0
    draw.polygon([
        (cx - 24, hip_y - 4), (cx - 10, hip_y - 4),
        (cx - 34 + wind, hip_y + 72), (cx - 52 + wind, hip_y + 64)
    ], fill=gi_blue, outline=out, width=3)
    draw.polygon([
        (cx - 8, hip_y - 4), (cx + 6, hip_y - 4),
        (cx - 14 + wind * 0.8, hip_y + 82), (cx - 30 + wind * 0.8, hip_y + 76)
    ], fill=gi_blue_hi, outline=out, width=3)

    # 3. Torso (Blue undershirt + Orange Gi V-neck + Belt + Kanji badge)
    torso_poly = [
        (cx - 60, shoulder_y - 4),
        (cx + 60, shoulder_y - 4),
        (cx + 44, hip_y + 6),
        (cx - 44, hip_y + 6),
    ]
    draw.polygon(torso_poly, fill=gi_orange, outline=out, width=3)
    # Shading on right side of Gi
    draw.polygon([
        (cx + 22, shoulder_y - 2), (cx + 58, shoulder_y - 2),
        (cx + 42, hip_y + 4), (cx + 16, hip_y + 4)
    ], fill=gi_shadow)
    # Blue undershirt V-neck
    draw.polygon([
        (cx - 34, shoulder_y - 4), (cx + 34, shoulder_y - 4), (cx, shoulder_y + 48)
    ], fill=gi_blue, outline=out, width=3)
    # Gi lapel lines
    draw.line([(cx - 34, shoulder_y - 4), (cx, shoulder_y + 52), (cx + 34, shoulder_y - 4)], fill=out, width=4)
    # Belt around waist
    draw.rounded_rectangle([cx - 48, hip_y - 16, cx + 48, hip_y + 8], radius=8, fill=gi_blue, outline=out, width=3)
    draw.line([(cx - 42, hip_y - 6), (cx + 42, hip_y - 6)], fill=gi_blue_hi, width=3)

    # Iconic white circle badge on left chest
    bx, by = cx + 24, shoulder_y + 34
    draw.ellipse([bx - 16, by - 16, bx + 16, by + 16], fill=(248, 248, 250), outline=out, width=2)
    # Stylized 'Go' kanji strokes inside circle
    draw.line([(bx - 7, by - 7), (bx + 7, by - 7)], fill=(18, 18, 24), width=2)
    draw.line([(bx, by - 9), (bx, by + 7)], fill=(18, 18, 24), width=2)
    draw.rectangle([bx - 6, by - 1, bx + 6, by + 7], outline=(18, 18, 24), width=2)

    # 4. Neck
    draw.rounded_rectangle([cx - 17, shoulder_y - 36, cx + 17, shoulder_y + 4], radius=8, fill=skin_sh, outline=out, width=3)

    # 5. Articulated Arms based on current pose!
    l_sh = (cx - 56, shoulder_y + 8)
    r_sh = (cx + 56, shoulder_y + 8)

    if goku.pose == "wave":
        # Left arm relaxed on hip, Right arm raised high waving hello!
        l_el = (l_sh[0] - 28, l_sh[1] + 54)
        l_ha = (l_sh[0] - 6, l_sh[1] + 102)
        wave_ang = math.sin(now * 12.0) * 0.42
        r_el = (r_sh[0] + 44, r_sh[1] - 28)
        r_ha = _rot_pt(r_el[0], r_el[1], 14, -68, wave_ang)
    elif goku.pose == "thumbs_up":
        l_el = (l_sh[0] - 26, l_sh[1] + 58)
        l_ha = (l_sh[0] - 8, l_sh[1] + 104)
        r_el = (r_sh[0] + 44, r_sh[1] + 14)
        r_ha = (r_sh[0] + 64, r_sh[1] - 40)
    elif goku.pose == "powerup":
        jitter = math.sin(now * 38.0) * 3.5
        l_el = (l_sh[0] - 46 + jitter, l_sh[1] + 42)
        l_ha = (l_sh[0] - 24 + jitter, l_sh[1] + 84)
        r_el = (r_sh[0] + 46 - jitter, r_sh[1] + 42)
        r_ha = (r_sh[0] + 24 - jitter, r_sh[1] + 84)
    elif goku.pose == "kamehameha":
        if now < goku.beam_start:
            # Charging at right hip
            l_el = (l_sh[0] + 24, l_sh[1] + 62)
            l_ha = (cx + 54, hip_y - 12)
            r_el = (r_sh[0] + 46, r_sh[1] + 46)
            r_ha = (cx + 68, hip_y - 4)
        else:
            # Thrusting forward!
            l_el = (l_sh[0] + 14, l_sh[1] + 40)
            l_ha = (cx - 12, shoulder_y + 44)
            r_el = (r_sh[0] - 14, r_sh[1] + 40)
            r_ha = (cx + 12, shoulder_y + 44)
    elif goku.pose == "genkidama":
        # Both arms raised high to the sky!
        l_el = (l_sh[0] - 32, l_sh[1] - 58)
        l_ha = (l_sh[0] - 24, l_sh[1] - 126)
        r_el = (r_sh[0] + 32, r_sh[1] - 58)
        r_ha = (r_sh[0] + 24, r_sh[1] - 126)
    elif goku.pose == "talk":
        g1 = math.sin(now * 6.5) * 14.0
        g2 = math.cos(now * 5.2) * 16.0
        l_el = (l_sh[0] - 34, l_sh[1] + 48)
        l_ha = (l_sh[0] - 18, l_sh[1] + 16 + g1)
        r_el = (r_sh[0] + 36, r_sh[1] + 44)
        r_ha = (r_sh[0] + 26, r_sh[1] + 10 + g2)
    else:
        # Confident martial arts idle
        b = math.sin(now * 3.1) * 5.0
        l_el = (l_sh[0] - 32, l_sh[1] + 54 + b)
        l_ha = (l_sh[0] - 14, l_sh[1] + 96 + b)
        r_el = (r_sh[0] + 34, r_sh[1] + 52 + b)
        r_ha = (r_sh[0] + 18, r_sh[1] + 94 + b)

    # Draw sleeves, upper arms, forearms, blue wristbands, hands
    for sh, el, ha in ((l_sh, l_el, l_ha), (r_sh, r_el, r_ha)):
        # Gi orange shoulder cap
        draw.ellipse([sh[0] - 24, sh[1] - 20, sh[0] + 24, sh[1] + 24], fill=gi_orange, outline=out, width=3)
        # Muscular arm
        _draw_capsule(draw, sh, el, 18, skin, out, 3)
        _draw_capsule(draw, el, ha, 15, skin, out, 3)
        # Blue wristband near hand
        wb = (_lerp(el[0], ha[0], 0.72), _lerp(el[1], ha[1], 0.72))
        _draw_capsule(draw, wb, (_lerp(el[0], ha[0], 0.92), _lerp(el[1], ha[1], 0.92)), 16, gi_blue, out, 3)
        # Hand
        draw.ellipse([ha[0] - 17, ha[1] - 17, ha[0] + 17, ha[1] + 17], fill=skin, outline=out, width=3)

    # Extra open fingers when waving!
    if goku.pose == "wave":
        for fi in range(-2, 3):
            fx = r_ha[0] + fi * 6
            fy = r_ha[1] - 22 + abs(fi) * 2
            draw.line([(r_ha[0] + fi * 4, r_ha[1] - 6), (fx, fy)], fill=skin, width=6)
            draw.line([(r_ha[0] + fi * 4, r_ha[1] - 6), (fx, fy)], fill=out, width=2)
    elif goku.pose == "thumbs_up":
        draw.rounded_rectangle([r_ha[0] - 6, r_ha[1] - 32, r_ha[0] + 8, r_ha[1] - 6], radius=4, fill=skin, outline=out, width=2)

    # 6. Head & Hair (Back hair -> Ears -> Face -> Eyes/Mouth -> Front bangs)
    _draw_goku_hair(draw, head_x, head_y, meta, now, talking_bob=math.sin(now * 10.0) * 2.0 if goku.talking else 0.0)

    # Ears
    draw.ellipse([head_x - 52, head_y - 12, head_x - 34, head_y + 16], fill=skin_sh, outline=out, width=3)
    draw.ellipse([head_x + 34, head_y - 12, head_x + 52, head_y + 16], fill=skin_sh, outline=out, width=3)

    # Anime jawline face polygon
    face_poly = [
        (head_x - 42, head_y - 34),
        (head_x + 42, head_y - 34),
        (head_x + 42, head_y + 8),
        (head_x + 26, head_y + 38),
        (head_x, head_y + 48),
        (head_x - 26, head_y + 38),
        (head_x - 42, head_y + 8),
    ]
    draw.polygon(face_poly, fill=skin, outline=out, width=3)

    # Eyes (natural blink every ~3.6s)
    blink_cycle = now % 3.7
    is_blink = 3.55 < blink_cycle < 3.68 and goku.pose not in ("powerup", "kamehameha", "genkidama")
    is_serious = goku.pose in ("powerup", "kamehameha", "genkidama") or goku.form != "base"

    for side in (-1, 1):
        ex = head_x + side * 19
        ey = head_y - 2
        if is_blink or (goku.pose == "thumbs_up" and side == 1):
            draw.arc([ex - 13, ey - 4, ex + 13, ey + 10], start=190, end=350, fill=out, width=4)
        else:
            # White sclera
            draw.rounded_rectangle([ex - 13, ey - 9, ex + 13, ey + 9], radius=4, fill=(252, 252, 255), outline=out, width=2)
            # Iris + pupil
            iris_col = meta["eye"]
            draw.ellipse([ex - 6, ey - 6, ex + 6, ey + 6], fill=iris_col)
            draw.ellipse([ex - 2, ey - 4, ex + 2, ey], fill=(255, 255, 255))
        # Eyebrows
        brow_col = meta["hair"]
        if is_serious:
            # Determined battle V-brows
            p_in = (ex - side * 14, ey - 9)
            p_out = (ex + side * 15, ey - 17)
        else:
            # Friendly energetic brows
            p_in = (ex - side * 12, ey - 15)
            p_out = (ex + side * 14, ey - 17)
        draw.line([p_in, p_out], fill=out, width=7)
        draw.line([p_in, p_out], fill=brow_col, width=4)

    # Nose
    draw.polygon([(head_x, head_y + 8), (head_x - 4, head_y + 16), (head_x + 3, head_y + 16)], fill=skin_sh)

    # Mouth with real lip-sync animation!
    my = head_y + 27
    if goku.pose in ("powerup", "kamehameha", "genkidama"):
        # Shouting battle mouth
        draw.rounded_rectangle([head_x - 16, my - 6, head_x + 16, my + 12], radius=6, fill=(175, 42, 54), outline=out, width=3)
        draw.rectangle([head_x - 13, my - 5, head_x + 13, my - 1], fill=(252, 252, 255))
    elif goku.talking:
        # 5-state lip-sync driven by speech phase
        phase = int(now * 14.0) % 5
        if phase == 0:
            draw.arc([head_x - 15, my - 8, head_x + 15, my + 8], start=10, end=170, fill=out, width=3)
        elif phase in (1, 3):
            draw.ellipse([head_x - 11, my - 4, head_x + 11, my + 8], fill=(168, 44, 58), outline=out, width=3)
        elif phase == 2:
            draw.rounded_rectangle([head_x - 14, my - 5, head_x + 14, my + 11], radius=6, fill=(168, 44, 58), outline=out, width=3)
            draw.rectangle([head_x - 11, my - 4, head_x + 11, my - 1], fill=(252, 252, 255))
        else:
            draw.ellipse([head_x - 7, my - 4, head_x + 7, my + 8], fill=(168, 44, 58), outline=out, width=3)
    elif goku.pose in ("wave", "thumbs_up"):
        # Big cheerful Goku grin!
        draw.chord([head_x - 17, my - 8, head_x + 17, my + 12], start=0, end=180, fill=(252, 252, 255), outline=out, width=3)
    else:
        # Friendly confident smile
        draw.arc([head_x - 15, my - 8, head_x + 15, my + 8], start=12, end=168, fill=out, width=3)

    # Front forehead bangs
    _draw_goku_bangs(draw, head_x, head_y, meta)

    # 7. Special Energy Attacks (Kamehameha / Genkidama) drawn crisp in RGB
    if goku.pose == "kamehameha":
        if now < goku.beam_start:
            prog = max(0.0, min(1.0, (now - goku.pose_started) / 1.25))
            r_orb = int(18 + prog * 42 + math.sin(now * 28.0) * 5)
            ox, oy = cx + 60, hip_y - 8
            draw.ellipse([ox - r_orb * 1.45, oy - r_orb * 1.45, ox + r_orb * 1.45, oy + r_orb * 1.45], fill=(32, 152, 240))
            draw.ellipse([ox - r_orb, oy - r_orb, ox + r_orb, oy + r_orb], fill=(96, 224, 255))
            draw.ellipse([ox - r_orb * 0.55, oy - r_orb * 0.55, ox + r_orb * 0.55, oy + r_orb * 0.55], fill=(245, 253, 255))
        elif now < goku.beam_until:
            ox, oy = cx, shoulder_y + 44
            pulse_r = int(84 + math.sin(now * 34.0) * 14)
            draw.ellipse([ox - pulse_r * 1.75, oy - pulse_r * 1.75, ox + pulse_r * 1.75, oy + pulse_r * 1.75], fill=(24, 146, 245))
            draw.ellipse([ox - pulse_r * 1.25, oy - pulse_r * 1.25, ox + pulse_r * 1.25, oy + pulse_r * 1.25], fill=(112, 232, 255))
            draw.ellipse([ox - pulse_r * 0.72, oy - pulse_r * 0.72, ox + pulse_r * 0.72, oy + pulse_r * 0.72], fill=(250, 254, 255))

    elif goku.pose == "genkidama":
        prog = max(0.0, min(1.0, (now - goku.pose_started) / 1.8))
        r_sb = int(42 + prog * 115 + math.sin(now * 20.0) * 6)
        sx, sy = cx, head_y - 185
        draw.ellipse([sx - r_sb * 1.25, sy - r_sb * 1.25, sx + r_sb * 1.25, sy + r_sb * 1.25], fill=(42, 162, 238))
        draw.ellipse([sx - r_sb, sy - r_sb, sx + r_sb, sy + r_sb], fill=(125, 226, 255))
        draw.ellipse([sx - r_sb * 0.62, sy - r_sb * 0.62, sx + r_sb * 0.62, sy + r_sb * 0.62], fill=(240, 252, 255))


# ---------------------------------------------------------------------------
# Manga Speech Bubble & Broadcast HUD
# ---------------------------------------------------------------------------

def _draw_speech_bubble(canvas, rgba_draw, goku: GokuHostState, now, fonts):
    if not goku.speech_text:
        return
    # Slight pop-in scale effect
    age = max(0.0, now - goku.speech_started)
    if age > 10.0 and not goku.talking:
        return

    bx1, by1, bx2, by2 = 34, 152, W - 34, 304
    draw = ImageDraw.Draw(canvas)
    meta = FORM_META.get(goku.form, FORM_META["base"])

    # Drop shadow
    draw.rounded_rectangle([bx1 + 6, by1 + 8, bx2 + 6, by2 + 8], radius=24, fill=(14, 18, 32))
    # Manga white bubble with bold black border + accent inner trim
    draw.rounded_rectangle([bx1, by1, bx2, by2], radius=24, fill=(252, 253, 255), outline=(16, 18, 28), width=4)
    draw.rounded_rectangle([bx1 + 5, by1 + 5, bx2 - 5, by2 - 5], radius=20, outline=meta["accent"], width=2)

    # Speech pointer tail toward Goku's head
    tail = [(W // 2 - 22, by2 - 2), (W // 2 + 18, by2 - 2), (W // 2 - 4, by2 + 34)]
    draw.polygon(tail, fill=(252, 253, 255))
    draw.line([tail[0], tail[2], tail[1]], fill=(16, 18, 28), width=4)

    # Speaker pill tag
    tag_txt = f"GOKU -> @{goku.speech_user}" if goku.speech_user else "SON GOKU EN VIVO"
    f_badge = fonts["badge"]
    tw = int(draw.textlength(tag_txt, font=f_badge)) + 22
    draw.rounded_rectangle([bx1 + 18, by1 - 14, bx1 + 18 + tw, by1 + 14], radius=12, fill=meta["accent"], outline=(16, 18, 28), width=2)
    draw.text((bx1 + 29, by1 - 8), tag_txt, font=f_badge, fill=(14, 16, 26))

    # Wrapped speech text
    f_text = fonts.get("goku_speech") or fonts["toast_head"]
    lines = _wrap_text(draw, goku.speech_text, f_text, (bx2 - bx1) - 44, max_lines=3)
    total_h = len(lines) * 32
    ty = by1 + (by2 - by1 - total_h) // 2 + 4
    for line in lines:
        lw = draw.textlength(line, font=f_text)
        draw.text((W // 2 - lw / 2, ty), line, font=f_text, fill=(16, 20, 32))
        ty += 32


def _draw_top_hud(canvas, rgba_draw, goku: GokuHostState, snap, fonts):
    draw = ImageDraw.Draw(canvas)
    meta = FORM_META.get(goku.form, FORM_META["base"])
    form_name = meta["name_es" if goku.lang == "es" else "name_en"]

    # Top sleek bar (y=18..112)
    draw.rounded_rectangle([18, 20, W - 18, 114], radius=18, fill=(14, 18, 34), outline=meta["accent"], width=2)

    # Form badge + Power level
    f_head = fonts["toast_head"]
    f_sub = fonts["toast_sub"]
    f_badge = fonts["badge"]

    draw.text((34, 30), form_name, font=f_head, fill=meta["accent"])
    pwr_lbl = f"KI {goku.power_level:,}"
    draw.text((34, 56), pwr_lbl, font=f_sub, fill=(238, 244, 255))

    # Ki progress bar toward next form
    bar_x1, bar_y1, bar_x2, bar_y2 = 34, 84, 390, 100
    draw.rounded_rectangle([bar_x1, bar_y1, bar_x2, bar_y2], radius=8, fill=(28, 34, 54), outline=(85, 98, 130), width=1)
    fill_w = int((bar_x2 - bar_x1 - 4) * max(0.04, min(1.0, goku.ki_pct / 100.0)))
    draw.rounded_rectangle([bar_x1 + 2, bar_y1 + 2, bar_x1 + 2 + fill_w, bar_y2 - 2], radius=6, fill=meta["accent"])

    # Right stats: Viewers + Greeted count
    viewers = int(snap.get("viewers", 0) or 0)
    v_txt = f"LIVE {viewers}"
    g_txt = f"SALUDADOS {goku.greeted_total}" if goku.lang == "es" else f"GREETED {goku.greeted_total}"
    vw = draw.textlength(v_txt, font=f_head)
    gw = draw.textlength(g_txt, font=f_badge)
    draw.text((W - 34 - vw, 30), v_txt, font=f_head, fill=(248, 113, 113))
    draw.text((W - 34 - gw, 60), g_txt, font=f_badge, fill=(160, 232, 255))
    hint_txt = "ESCRIBE EN EL CHAT!" if goku.lang == "es" else "TYPE IN CHAT!"
    hw = draw.textlength(hint_txt, font=f_badge)
    draw.text((W - 34 - hw, 84), hint_txt, font=f_badge, fill=(250, 204, 21))


def _draw_chat_and_welcome_feed(canvas, rgba_draw, goku: GokuHostState, now, fonts):
    draw = ImageDraw.Draw(canvas)
    f_badge = fonts["badge"]
    f_sub = fonts["toast_sub"]

    # Bottom-left compact live chat / newcomer feed (y=965..1185)
    box_x1, box_y1, box_x2, box_y2 = 18, 965, 452, 1188
    draw.rounded_rectangle([box_x1, box_y1, box_x2, box_y2], radius=16, fill=(14, 18, 32), outline=(72, 110, 168), width=2)

    hdr = "CHAT EN VIVO CON GOKU" if goku.lang == "es" else "LIVE CHAT WITH GOKU"
    draw.text((box_x1 + 14, box_y1 + 10), hdr, font=f_badge, fill=(56, 189, 248))

    y = box_y1 + 34
    items = list(goku.chat_feed)[:5]
    if not items:
        empty_msg = "Entra y saluda a Goku en el chat..." if goku.lang == "es" else "Join and say hi to Goku in chat..."
        draw.text((box_x1 + 14, y + 12), empty_msg, font=f_sub, fill=(180, 196, 224))
    else:
        for it in items:
            kind = it.get("kind", "chat")
            u = it.get("user", "viewer")[:13]
            txt = it.get("text", "")[:32]
            if kind == "join":
                u_col = (56, 232, 212)
            elif kind == "gift":
                u_col = (250, 204, 21)
            elif kind == "follow":
                u_col = (192, 132, 252)
            else:
                u_col = (255, 184, 76)
            u_str = f"@{u}: "
            draw.text((box_x1 + 14, y), u_str, font=f_badge, fill=u_col)
            uw = int(draw.textlength(u_str, font=f_badge))
            draw.text((box_x1 + 14 + uw, y - 1), txt, font=f_badge, fill=(238, 244, 255))
            y += 34

    # Bottom ticker CTA bar
    draw.rounded_rectangle([18, H - 72, W - 18, H - 22], radius=14, fill=(14, 18, 32), outline=(250, 204, 21), width=2)
    cta = (
        "GOKU TE SALUDA AL ENTRAR · ESCRIBE EN EL CHAT Y HABLA CON EL · DALE TAP TAP!"
        if goku.lang == "es"
        else "GOKU GREETS EVERY VIEWER · CHAT TO TALK WITH GOKU · TAP FOR KI!"
    )
    cw = draw.textlength(cta, font=f_badge)
    draw.text((W // 2 - cw / 2, H - 55), cta, font=f_badge, fill=(252, 242, 198))


def _draw_gift_banner(canvas, rgba_draw, goku: GokuHostState, now, fonts):
    gb = goku.gift_banner
    if not gb or now > gb["until"]:
        return
    draw = ImageDraw.Draw(canvas)
    bx1, by1, bx2, by2 = 64, 344, W - 64, 412
    draw.rounded_rectangle([bx1, by1, bx2, by2], radius=18, fill=(24, 16, 44), outline=(250, 204, 21), width=3)
    t1 = f"@{gb['user']} - {gb['action']}!"
    w1 = draw.textlength(t1, font=fonts["toast_head"])
    draw.text((W // 2 - w1 / 2, by1 + 12), t1, font=fonts["toast_head"], fill=(250, 204, 21))
    t2 = f"{gb['gift']} ({gb['coins']} coins)"
    w2 = draw.textlength(t2, font=fonts["badge"])
    draw.text((W // 2 - w2 / 2, by1 + 42), t2, font=fonts["badge"], fill=(235, 244, 255))


def render_goku_frame(frame_idx, now, state, snap, war_float_hud, gift_hud_mode, gift_hud_pos, fonts):
    """Render a single 720x1280 RGB frame of the interactive Son Goku Live Host."""
    goku = state.goku
    goku.tick(now)

    meta = FORM_META.get(goku.form, FORM_META["base"])
    canvas = _build_background(goku.form).copy()

    # Optional screen shake during transformations / Kamehameha / Genkidama
    sx = sy = 0
    if now < goku.shake_until:
        amp = goku.shake_amp
        sx = int(math.sin(now * 62.0) * amp)
        sy = int(math.cos(now * 54.0) * amp * 0.7)

    draw = ImageDraw.Draw(canvas)

    # Floating anime clouds moving gently across sky (pre-blended RGB for 0ms overhead)
    cloud_col = _lerp_rgb(meta["sky_mid"], (255, 255, 255), 0.22)
    for ci in range(4):
        cx_c = int(((ci * 220 + now * (12 + ci * 4)) % (W + 240)) - 120)
        cy_c = 250 + ci * 74
        draw.ellipse([cx_c - 64, cy_c - 20, cx_c + 64, cy_c + 20], fill=cloud_col)
        draw.ellipse([cx_c - 34, cy_c - 32, cx_c + 34, cy_c + 12], fill=cloud_col)

    # Ground shadow + Ki Aura directly in RGB behind Goku (zero RGBA resize/blend!)
    hover_y = math.sin(now * 3.1) * 8.0
    if goku.pose in ("powerup", "kamehameha", "genkidama"):
        hover_y = math.sin(now * 16.0) * 3.5 - 10.0
    aura_int = 0.52 if goku.form == "base" else 1.15
    if goku.pose in ("powerup", "kamehameha", "genkidama"):
        aura_int = 1.45
    sh_rx = int(95 - hover_y * 0.8)
    draw.ellipse([W // 2 + sx - sh_rx, 905, W // 2 + sx + sh_rx, 955], fill=(20, 18, 24))
    _draw_aura(draw, W // 2 + sx, 670 + sy + hover_y + 40, now, meta, intensity=aura_int)

    # Levitating pebbles when powered up
    if goku.form != "base" or goku.pose in ("powerup", "kamehameha", "genkidama"):
        for rk in goku.rocks:
            ry = rk["y"] - ((now * 38.0 + rk["ph"] * 25.0) % 190.0)
            rx = rk["x"] + math.sin(now * 4.0 + rk["ph"]) * 8.0 + sx
            rs = rk["s"]
            draw.polygon([
                (rx, ry - rs), (rx + rs, ry), (rx + rs * 0.6, ry + rs * 0.8), (rx - rs * 0.8, ry + rs * 0.5)
            ], fill=(82, 74, 68), outline=(22, 20, 24))

    # Draw Goku character
    _draw_goku_character(canvas, None, goku, now, W // 2 + sx, 670 + sy)

    # Rising Ki energy sparks in foreground
    acc = meta["aura_inner"]
    for p in goku.particles:
        r = p["r"]
        px, py = p["x"], p["y"]
        draw.ellipse([px - r, py - r, px + r, py + r], fill=acc)

    # Broadcast HUD + Speech Bubble + Chat Feed (pure RGB crisp vector rendering)
    _draw_top_hud(canvas, None, goku, snap, fonts)
    _draw_speech_bubble(canvas, None, goku, now, fonts)
    _draw_gift_banner(canvas, None, goku, now, fonts)
    _draw_chat_and_welcome_feed(canvas, None, goku, now, fonts)

    # Optional floating gift action card (reusing existing HUD card)
    if gift_hud_mode != "hidden" and war_float_hud is not None:
        hw, hh = war_float_hud.size
        if gift_hud_pos == "top_left":
            gx, gy = 14, 126
        elif gift_hud_pos == "top_right":
            gx, gy = W - hw - 14, 126
        elif gift_hud_pos == "bottom_left":
            gx, gy = 14, H - hh - 86
        else:
            gx, gy = W - hw - 14, H - hh - 86
        canvas.paste(war_float_hud, (gx, gy), war_float_hud)

    return canvas
