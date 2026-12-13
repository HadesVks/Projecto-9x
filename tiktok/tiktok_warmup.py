#!/usr/bin/env python3
"""
tiktok_warmup.py — Macro ultra-natural de Warm-Up & Revival para cuentas de TikTok (Zendriver CDP).

Usa `stealth_engine.open_stealth_browser` (Zendriver + Chrome real, cero Playwright)
y el cargador de cookies de `tiktok/tiktok_uploader.py`.

Características clave:
  1. Ritmo bimodal/orgánico de visualización (25% skip rápido, 45% vista media, 20% vista profunda/re-watch,
     10% pausa/lectura de comentarios) con verificación activa de reproducción `<video>`.
  2. Mecánica humana fluida: trayectorias Bézier suavizadas de ratón, scroll por rueda en pasos con
     aceleración/desaceleración mezclado con ArrowDown, escritura con cadencia realista (55–180ms +
     eventual typo+Backspace en búsquedas).
  3. Fases orgánicas ricas con orden sutilmente aleatorizado:
     - FYP Immersion (lectura de comentarios sin publicar, likes selectivos nunca >2 seguidos y nunca <6s,
       bookmarks/favoritos, comentarios contextuales vía LLM local o pool curado).
     - Organic Search & Rabbit Hole (búsqueda por barra o URL, scroll, 1–3 videos con consumo largo).
     - Creator Profile Browse + Optional Follow (1–2 perfiles, scroll grid, 1 video, follow opcional).
     - Wind-down breve en FYP antes de cerrar.
  4. Tolerancia a fallos ("que no falle"): cada sub-acción aislada en try/except con warnings suaves;
     solo CAPTCHA o sesión expirada abortan la sesión (nunca intenta evadir CAPTCHAs).
  5. Salida JSON estructurada como ÚLTIMA línea de stdout.
"""

import argparse
import asyncio
import json
import math
import os
import random
import re
import signal
import sys
import time
import urllib.parse
import urllib.request
from pathlib import Path
from typing import Any, Optional

TIKTOK_DIR = Path(__file__).resolve().parent
ROOT_DIR = TIKTOK_DIR.parent
for _p in (str(ROOT_DIR), str(TIKTOK_DIR)):
    if _p not in sys.path:
        sys.path.insert(0, _p)

from stealth_engine import open_stealth_browser
from tiktok_uploader import (
    CAPTCHA_TEXT_RE,
    _browser_tz_locale_for_cookies,
    load_playwright_cookies,
)

FORYOU_URL = "https://www.tiktok.com/foryou"
LLM_CHAT_URL = os.environ.get("P9X_LLM_URL", "http://127.0.0.1:11434/v1/chat/completions")
MAX_DURATION_SEC = 1200

# ─────────────────────────────────────────────────────────────────────────────
# POOLS NATURALES POR NICHO (CERO SPAM, CERO CTAS)
# ─────────────────────────────────────────────────────────────────────────────

NICHE_SEARCH_QUERIES: dict[str, list[str]] = {
    "cdrama": [
        "novela china",
        "drama chino español",
        "minidrama",
        "series chinas suspenso",
        "drama asiatico doblado",
        "novela china parte 1",
        "miniserie china completa",
        "drama chino venganza",
        "cdrama español latino",
        "historia china completa",
    ],
    "gaming": [
        "roblox clips",
        "gta momentos",
        "mejores jugadas gaming",
        "minecraft clips español",
        "videojuegos momentos graciosos",
        "clips gamer viral",
        "fails videojuegos",
        "jugadas epicas gaming",
    ],
    "general": [
        "historias virales",
        "giros inesperados",
        "storytime español",
        "final inesperado",
        "datos curiosos",
        "videos entretenidos",
        "curiosidades sorprendentes",
        "historias reales cortas",
    ],
}

NICHE_COMMENTS: dict[str, list[str]] = {
    "cdrama": [
        "Qué giro tan bueno 😂",
        "No me esperaba ese final para nada",
        "Necesito la parte 2 ya 😭",
        "Esa escena me dejó helado",
        "Qué buena actuación de verdad",
        "Se la devolvió sin decir ni una palabra 👏",
        "Yo también me habría quedado sin palabras ahí",
        "Ahora necesito saber cómo sigue esta historia",
        "Ese silencio dijo más que mil palabras",
        "Qué tensión en ese momento 🔥",
        "Siempre la subestiman y terminan arrepentidos",
        "Me atrapó desde el primer segundo",
        "El karma llegó más rápido de lo que pensaban",
        "La cara que pusieron al final no tiene precio 😂",
        "Qué buen drama, me enganché demasiado",
        "Esa mirada al final lo dijo absolutamente todo",
        "Por favor dime que ya salió la continuación",
        "No puedo creer lo que acabo de ver",
    ],
    "gaming": [
        "Qué jugada tan limpia 😂",
        "No puede ser que haya salido vivo de esa",
        "Ese timing fue increíble 🔥",
        "Jajaja el final me mató",
        "Qué reflejos la verdad 👏",
        "A mí me pasa eso y apago la consola",
        "Momento épico de verdad",
        "Nadie vio venir esa jugada",
        "Ese clutch estuvo de otro nivel",
        "Literalmente un segundo más y no la contaba",
        "Qué locura de clip 😂",
        "Mis respetos por esa reacción",
    ],
    "general": [
        "No me esperaba ese final 😂",
        "Qué buen giro de historia",
        "Me quedé viendo hasta el último segundo",
        "Totalmente inesperado 👏",
        "Qué buen video la verdad",
        "Eso sí que no lo vi venir",
        "Necesito contexto completo de esto 😂",
        "Increíble cómo terminó todo",
        "Me alegró el día este video",
        "Demasiado bueno para ser real jajaja",
        "La paciencia que tuvo ahí es admirable",
        "Qué buena forma de contarlo",
    ],
}

INTENSITY_PROFILES: dict[str, dict[str, Any]] = {
    "light": {
        "default_duration_sec": 210,
        "fyp_min": 6,
        "fyp_max": 9,
        "like_prob": 0.30,
        "bookmark_prob": 0.16,
        "comment_prob": 0.22,
        "comment_read_target": (1, 2),
        "default_max_likes": 3,
        "default_max_comments": 1,
        "default_max_bookmarks": 1,
        "default_max_searches": 1,
        "default_max_follows": 0,
        "search_videos_range": (1, 2),
        "profiles_range": (1, 1),
        "follow_prob": 0.0,
    },
    "normal": {
        "default_duration_sec": 300,
        "fyp_min": 7,
        "fyp_max": 11,
        "like_prob": 0.36,
        "bookmark_prob": 0.22,
        "comment_prob": 0.28,
        "comment_read_target": (1, 3),
        "default_max_likes": 4,
        "default_max_comments": 1,
        "default_max_bookmarks": 1,
        "default_max_searches": 2,
        "default_max_follows": 1,
        "search_videos_range": (1, 2),
        "profiles_range": (1, 2),
        "follow_prob": 0.45,
    },
    "revive": {
        "default_duration_sec": 420,
        "fyp_min": 9,
        "fyp_max": 14,
        "like_prob": 0.42,
        "bookmark_prob": 0.28,
        "comment_prob": 0.33,
        "comment_read_target": (2, 3),
        "default_max_likes": 6,
        "default_max_comments": 2,
        "default_max_bookmarks": 2,
        "default_max_searches": 2,
        "default_max_follows": 1,
        "search_videos_range": (2, 3),
        "profiles_range": (1, 2),
        "follow_prob": 0.55,
    },
}

_FORBIDDEN_COMMENT_RE = re.compile(
    r"(https?://|www\.|sígueme|sigueme|follow me|dm |inbox|link in bio|mi perfil|suscríbete|subscrib)",
    re.IGNORECASE,
)


def _log_stderr(msg: str):
    ts = time.strftime("%H:%M:%S")
    print(f"[warmup {ts}] {msg}", file=sys.stderr, flush=True)


def _normalize_niche(raw: str) -> str:
    key = str(raw or "cdrama").strip().lower()
    if key in NICHE_SEARCH_QUERIES:
        return key
    if any(k in key for k in ("drama", "novela", "serie", "cine")):
        return "cdrama"
    if any(k in key for k in ("game", "gaming", "roblox", "gta", "minecraft")):
        return "gaming"
    return "general"


def _pick_comment_from_llm(video_desc: str, niche: str, used: set[str]) -> Optional[str]:
    """Opcional: genera una reacción corta y natural (3–9 palabras) en español vía LLM local (timeout 10s)."""
    if os.environ.get("P9X_WARMUP_LLM", "1") == "0":
        return None
    snippet = re.sub(r"\s+", " ", str(video_desc or "")).strip()[:240]
    if len(snippet) < 10:
        return None

    payload = {
        "model": "local",
        "messages": [
            {
                "role": "system",
                "content": (
                    "Eres un espectador real en TikTok escribiendo una reacción casual en español. "
                    "Entre 3 y 9 palabras. Cero hashtags, cero enlaces, cero spam, sin pedir seguidores. "
                    "Devuelve únicamente el texto del comentario sin comillas."
                ),
            },
            {
                "role": "user",
                "content": f"Nicho: {niche}. Descripción del video: {snippet}\nComentario natural:",
            },
        ],
        "temperature": 0.88,
        "max_tokens": 36,
    }
    req = urllib.request.Request(
        LLM_CHAT_URL,
        data=json.dumps(payload).encode("utf-8"),
        headers={"Content-Type": "application/json"},
        method="POST",
    )
    try:
        with urllib.request.urlopen(req, timeout=10.0) as resp:
            if resp.status != 200:
                return None
            data = json.loads(resp.read().decode("utf-8", errors="ignore"))
        content = (
            ((data.get("choices") or [{}])[0].get("message") or {}).get("content") or ""
        ).strip()
        content = content.splitlines()[0].strip().strip('"\'«»')
        content = re.sub(r"#\S+", "", content).strip()
        words = [w for w in content.split() if w]
        if len(words) < 3 or len(words) > 11 or len(content) > 85:
            return None
        if _FORBIDDEN_COMMENT_RE.search(content):
            return None
        if content.lower() in {u.lower() for u in used}:
            return None
        return content
    except Exception:
        return None


def _select_comment(niche: str, video_desc: str, used: set[str]) -> str:
    llm_text = _pick_comment_from_llm(video_desc, niche, used)
    if llm_text:
        used.add(llm_text)
        return llm_text

    pool = list(NICHE_COMMENTS.get(niche, NICHE_COMMENTS["general"]))
    candidates = [c for c in pool if c not in used]
    if not candidates:
        candidates = [c for c in NICHE_COMMENTS["general"] if c not in used] or list(
            NICHE_COMMENTS["general"]
        )
    choice = random.choice(candidates)
    used.add(choice)
    return choice


def _sample_human_dwell() -> tuple[str, float]:
    """
    Distribución bimodal/orgánica de visualización humana:
      - 25% skip rápido (2.2–6.5s)
      - 45% vista media (10–28s)
      - 20% vista profunda / re-watch (30–65s)
      - 10% pausa + lectura de comentarios mientras el video hace loop (12–24s)
    """
    r = random.random()
    if r < 0.25:
        return ("quick_skip", random.uniform(2.2, 6.5))
    if r < 0.70:
        return ("medium", random.uniform(10.0, 28.0))
    if r < 0.90:
        return ("deep", random.uniform(30.0, 65.0))
    return ("comment_loop", random.uniform(12.0, 24.0))


# ─────────────────────────────────────────────────────────────────────────────
# MECÁNICA HUMANA FLUIDA SOBRE ZENDRIVER CDP
# ─────────────────────────────────────────────────────────────────────────────

class _MouseTracker:
    """Mantiene la posición actual del cursor para trazar curvas Bézier suaves."""

    def __init__(self):
        self.x = random.uniform(420.0, 860.0)
        self.y = random.uniform(280.0, 560.0)

    async def move_smooth(self, tab, target_x: float, target_y: float):
        from zendriver import cdp

        x0, y0 = self.x, self.y
        x3 = max(12.0, min(1350.0, float(target_x)))
        y3 = max(12.0, min(888.0, float(target_y)))
        dist = math.hypot(x3 - x0, y3 - y0)
        steps = max(6, min(22, int(dist / 35.0) + random.randint(4, 8)))

        # Puntos de control con ligera curvatura orgánica
        spread = min(140.0, max(25.0, dist * 0.28))
        x1 = x0 + (x3 - x0) * random.uniform(0.22, 0.42) + random.uniform(-spread, spread)
        y1 = y0 + (y3 - y0) * random.uniform(0.22, 0.42) + random.uniform(-spread, spread)
        x2 = x0 + (x3 - x0) * random.uniform(0.58, 0.78) + random.uniform(-spread, spread)
        y2 = y0 + (y3 - y0) * random.uniform(0.58, 0.78) + random.uniform(-spread, spread)

        for i in range(1, steps + 1):
            u = i / steps
            # Smoothstep ease-in-out
            t = u * u * (3.0 - 2.0 * u)
            mt = 1.0 - t
            bx = (mt**3) * x0 + 3 * (mt**2) * t * x1 + 3 * mt * (t**2) * x2 + (t**3) * x3
            by = (mt**3) * y0 + 3 * (mt**2) * t * y1 + 3 * mt * (t**2) * y2 + (t**3) * y3
            if i < steps:
                bx += random.uniform(-1.8, 1.8)
                by += random.uniform(-1.8, 1.8)
            bx = max(8.0, min(1356.0, bx))
            by = max(8.0, min(892.0, by))
            try:
                await tab.send(cdp.input_.dispatch_mouse_event(type_="mouseMoved", x=bx, y=by))
            except Exception:
                break
            await asyncio.sleep(random.uniform(0.012, 0.032))

        self.x, self.y = x3, y3

    async def jitter(self, tab):
        tx = max(120.0, min(1240.0, self.x + random.uniform(-140.0, 140.0)))
        ty = max(120.0, min(780.0, self.y + random.uniform(-110.0, 110.0)))
        await self.move_smooth(tab, tx, ty)

    async def click_at(self, tab, x: float, y: float):
        from zendriver import cdp

        jx = float(x) + random.uniform(-3.0, 3.0)
        jy = float(y) + random.uniform(-3.0, 3.0)
        await self.move_smooth(tab, jx, jy)
        await asyncio.sleep(random.uniform(0.04, 0.13))
        await tab.send(
            cdp.input_.dispatch_mouse_event(
                type_="mousePressed",
                x=self.x,
                y=self.y,
                button=cdp.input_.MouseButton.LEFT,
                click_count=1,
            )
        )
        await asyncio.sleep(random.uniform(0.045, 0.115))
        await tab.send(
            cdp.input_.dispatch_mouse_event(
                type_="mouseReleased",
                x=self.x,
                y=self.y,
                button=cdp.input_.MouseButton.LEFT,
                click_count=1,
            )
        )


async def _js(tab, expr: str, default=None):
    try:
        res = await tab.evaluate(expr)
        return res if res is not None else default
    except Exception:
        return default


async def _get_url(tab) -> str:
    url = await _js(tab, "window.location.href", "")
    return str(url or getattr(tab, "url", "") or "")


async def _press_key(tab, key: str, code: str = "", vk: int = 0):
    from zendriver import cdp

    kwargs: dict[str, Any] = {"key": key, "code": code or key}
    if vk:
        kwargs["windows_virtual_key_code"] = vk
    try:
        await tab.send(cdp.input_.dispatch_key_event(type_="keyDown", **kwargs))
        await asyncio.sleep(random.uniform(0.035, 0.085))
        await tab.send(cdp.input_.dispatch_key_event(type_="keyUp", **kwargs))
    except Exception:
        pass


async def _eased_wheel_scroll(
    tab,
    mouse: _MouseTracker,
    total_delta_y: float = 480.0,
    steps: Optional[int] = None,
    x: Optional[float] = None,
    y: Optional[float] = None,
):
    """Scroll por rueda multi-paso con perfil de velocidad suave (campana)."""
    from zendriver import cdp

    n_steps = steps or random.randint(4, 7)
    sx = float(x) if x is not None else random.uniform(460.0, 860.0)
    sy = float(y) if y is not None else random.uniform(300.0, 600.0)
    mouse.x, mouse.y = sx, sy

    weights = [math.sin(math.pi * (i + 0.5) / n_steps) for i in range(n_steps)]
    w_sum = sum(weights) or 1.0
    for w in weights:
        step_dy = float(total_delta_y) * (w / w_sum) * random.uniform(0.88, 1.12)
        try:
            await tab.send(
                cdp.input_.dispatch_mouse_event(
                    type_="mouseWheel",
                    x=sx + random.uniform(-4, 4),
                    y=sy + random.uniform(-4, 4),
                    delta_x=0.0,
                    delta_y=step_dy,
                )
            )
        except Exception:
            await _js(tab, f"window.scrollBy({{ top: {int(step_dy)}, behavior: 'smooth' }})", False)
        await asyncio.sleep(random.uniform(0.04, 0.11))


async def _human_type_text(tab, text: str, allow_typo: bool = False):
    """Escribe con cadencia humana (55–180ms/tecla, pausas breves y typo+Backspace ocasional)."""
    from zendriver import cdp

    typo_done = False
    typo_idx = random.randint(2, max(2, len(text) - 3)) if (allow_typo and len(text) >= 6 and random.random() < 0.25) else -1
    nearby = "asdfghjklqwertyuiopzxcvbnm"

    for idx, ch in enumerate(text):
        if idx == typo_idx and not typo_done and ch.isalpha():
            wrong = random.choice(nearby)
            try:
                await tab.send(cdp.input_.insert_text(text=wrong))
            except Exception:
                pass
            await asyncio.sleep(random.uniform(0.14, 0.28))
            await _press_key(tab, "Backspace", "Backspace", 8)
            await asyncio.sleep(random.uniform(0.09, 0.20))
            typo_done = True

        try:
            await tab.send(cdp.input_.insert_text(text=ch))
        except Exception:
            try:
                await tab.send(cdp.input_.dispatch_key_event(type_="char", text=ch))
            except Exception:
                pass

        delay = random.uniform(0.055, 0.180)
        if ch in (" ", ",", ".", "!", "?"):
            delay += random.uniform(0.06, 0.19)
        elif random.random() < 0.08:
            delay += random.uniform(0.12, 0.28)
        await asyncio.sleep(delay)


# ─────────────────────────────────────────────────────────────────────────────
# GUARDS DE SEGURIDAD, OVERLAYS Y TELEMETRÍA DE VIDEO
# ─────────────────────────────────────────────────────────────────────────────

async def _detect_captcha(tab) -> bool:
    found = await _js(
        tab,
        """(() => {
            const sels = [
                'iframe[src*="captcha"]',
                '[id*="captcha-verify"]',
                '.captcha_verify_container',
                '.secsdk-captcha-wrapper',
                '[data-e2e="captcha-verify-container"]',
                '#tiktok-verify-ele'
            ];
            for (const s of sels) {
                const el = document.querySelector(s);
                if (el && el.offsetParent !== null) return true;
            }
            return false;
        })()""",
        False,
    )
    if found:
        return True
    body = await _js(tab, "document.body ? document.body.innerText.slice(0, 2500) : ''", "")
    return bool(body and CAPTCHA_TEXT_RE.search(str(body)))


async def _is_login_wall(tab) -> bool:
    url = (await _get_url(tab)).lower()
    if "/login" in url or "passport.tiktok" in url:
        return True
    res = await _js(
        tab,
        """(() => {
            const loggedInSels = [
                '[data-e2e="profile-icon"]',
                '[data-e2e="nav-profile"]',
                '[data-e2e="upload-icon"]',
                'a[href*="/tiktokstudio"]',
                '[data-e2e="inbox-icon"]'
            ];
            let hasLoggedUi = false;
            for (const s of loggedInSels) {
                const el = document.querySelector(s);
                if (el && el.offsetParent !== null) { hasLoggedUi = true; break; }
            }
            const headings = Array.from(document.querySelectorAll('h1, h2, [data-e2e="login-title"]'));
            const hasLoginTitle = headings.some((h) => {
                if (h.offsetParent === null) return false;
                const t = (h.textContent || '').toLowerCase();
                return t.includes('log in to tiktok') || t.includes('inicia sesión en tiktok') || t.includes('iniciar sesión en tiktok');
            });
            const topLoginBtn = document.querySelector('#header-login-button, [data-e2e="top-login-button"]');
            const hasTopLogin = Boolean(topLoginBtn && topLoginBtn.offsetParent !== null);
            return { hasLoggedUi, hasLoginTitle, hasTopLogin };
        })()""",
        {},
    )
    if isinstance(res, dict):
        if res.get("hasLoggedUi"):
            return False
        if res.get("hasLoginTitle") or res.get("hasTopLogin"):
            return True
    return False


async def _dismiss_benign_overlays(tab):
    """Cierra banners de cookies, popovers, atajos de teclado o nudges no bloqueantes (nunca CAPTCHAs)."""
    dismissed = await _js(
        tab,
        """(() => {
            const isVis = (el) => {
                if (!el) return false;
                const r = el.getBoundingClientRect();
                if (r.width < 2 || r.height < 2) return false;
                const st = getComputedStyle(el);
                return st.display !== 'none' && st.visibility !== 'hidden' && Number(st.opacity) > 0.05;
            };
            const okTexts = new Set([
                'got it', 'entendido', 'not now', 'ahora no', 'maybe later', 'quizás más tarde',
                'accept all', 'aceptar todas', 'allow all', 'aceptar todo', 'accept', 'aceptar',
                'skip', 'omitir', 'decline optional cookies', 'rechazar opcionales',
                'continue as guest', 'cerrar', 'close', 'no, thanks', 'no, gracias'
            ]);
            const containers = document.querySelectorAll(
                'div[role="dialog"], [class*="cookie"], [class*="Cookie"], [class*="banner"], ' +
                '[class*="popover"], [class*="Modal"], [class*="KeyboardShortcut"], [data-e2e="modal-close-inner-button"]'
            );
            for (const c of containers) {
                if (!isVis(c)) continue;
                const txt = (c.innerText || '').toLowerCase();
                if (txt.includes('captcha') || txt.includes('verify') || txt.includes('verifica')) continue;
                if (c.getAttribute('data-e2e') === 'modal-close-inner-button') {
                    c.click();
                    return 'close_btn';
                }
                for (const b of c.querySelectorAll('button, [role="button"]')) {
                    if (!isVis(b)) continue;
                    const t = (b.innerText || '').trim().toLowerCase();
                    const aria = (b.getAttribute('aria-label') || '').trim().toLowerCase();
                    if (okTexts.has(t) || aria === 'close' || aria === 'cerrar') {
                        b.click();
                        return 'btn';
                    }
                }
            }
            return '';
        })()""",
        "",
    )
    if dismissed:
        await asyncio.sleep(random.uniform(0.25, 0.5))


async def _ensure_video_playing(tab, mouse: _MouseTracker) -> bool:
    """Verifica que el `<video>` activo en viewport esté reproduciéndose; si está pausado, lo reactiva suavemente."""
    state = await _js(
        tab,
        """(() => {
            const vh = window.innerHeight || 900;
            const center = vh / 2;
            const vids = Array.from(document.querySelectorAll('video'));
            let best = null;
            let bestDist = Infinity;
            for (const v of vids) {
                const r = v.getBoundingClientRect();
                if (r.height < 120 || r.width < 120) continue;
                const d = Math.abs((r.top + r.bottom) / 2 - center);
                if (d < bestDist) { bestDist = d; best = { v, r }; }
            }
            if (!best) return { found: false };
            const v = best.v;
            if (v.paused) {
                try {
                    const p = v.play();
                    if (p && typeof p.catch === 'function') p.catch(() => {});
                } catch (_) {}
            }
            return {
                found: true,
                paused: Boolean(v.paused),
                readyState: Number(v.readyState || 0),
                currentTime: Number(v.currentTime || 0),
                x: best.r.left + best.r.width / 2,
                y: best.r.top + best.r.height / 2
            };
        })()""",
        {"found": False},
    )
    if not isinstance(state, dict) or not state.get("found"):
        return False
    if state.get("paused"):
        try:
            await mouse.click_at(tab, float(state["x"]), float(state["y"]))
            await asyncio.sleep(0.3)
        except Exception:
            pass
    return True


async def _advance_next_video(tab, mouse: _MouseTracker) -> str:
    """Avanza al siguiente video mezclando ArrowDown (~55%) y scroll suave por rueda (~45%)."""
    if random.random() < 0.55:
        await _press_key(tab, "ArrowDown", "ArrowDown", 40)
        return "arrow_down"
    await _eased_wheel_scroll(tab, mouse, total_delta_y=random.uniform(620.0, 820.0), steps=random.randint(4, 6))
    return "eased_wheel"


async def _get_active_video_meta(tab) -> dict:
    meta = await _js(
        tab,
        """(() => {
            const vh = window.innerHeight || 900;
            const center = vh / 2;
            const items = Array.from(document.querySelectorAll(
                'article, [data-e2e="recommend-list-item-container"], div[class*="DivItemContainer"], div[class*="DivContentContainer"]'
            ));
            let best = null;
            let bestDist = Infinity;
            for (const el of items) {
                const r = el.getBoundingClientRect();
                if (r.height < 200 || r.width < 200) continue;
                const d = Math.abs((r.top + r.bottom) / 2 - center);
                if (d < bestDist) { bestDist = d; best = el; }
            }
            const root = best || document;
            const descEl = root.querySelector(
                '[data-e2e="video-desc"], [data-e2e="browse-video-desc"], [data-e2e="new-desc-span"]'
            );
            const authorEl = root.querySelector('a[href^="/@"]');
            const desc = descEl ? (descEl.innerText || '').trim().slice(0, 260) : '';
            const href = authorEl ? (authorEl.getAttribute('href') || '') : '';
            const m = href.match(/^\\/@([^/?#]+)/);
            return { desc, author: m ? m[1] : '', href };
        })()""",
        {},
    )
    return meta if isinstance(meta, dict) else {"desc": "", "author": "", "href": ""}


# ─────────────────────────────────────────────────────────────────────────────
# ACCIONES ORGÁNICAS (AISLADAS Y CON MÚLTIPLES FALLBACKS)
# ─────────────────────────────────────────────────────────────────────────────

async def _try_like_current_video(tab, mouse: _MouseTracker) -> str:
    """Retorna: 'liked', 'already_liked', o 'not_found'."""
    info = await _js(
        tab,
        """(() => {
            const vh = window.innerHeight || 900;
            const center = vh / 2;
            const isVis = (el) => {
                if (!el) return false;
                const r = el.getBoundingClientRect();
                return r.width >= 10 && r.height >= 10 && r.bottom > 0 && r.top < vh;
            };
            const candidates = [];
            const sels = [
                '[data-e2e="like-icon"]',
                '[data-e2e="browse-like-icon"]',
                'button[aria-label*="Like" i]',
                'button[aria-label*="Me gusta" i]'
            ];
            for (const s of sels) {
                for (const el of document.querySelectorAll(s)) {
                    const btn = el.closest('button') || el;
                    if (!isVis(btn)) continue;
                    const r = btn.getBoundingClientRect();
                    candidates.push({ btn, dist: Math.abs((r.top + r.bottom) / 2 - center), r });
                }
            }
            if (!candidates.length) return { status: 'not_found' };
            candidates.sort((a, b) => a.dist - b.dist);
            const chosen = candidates[0];
            const btn = chosen.btn;
            const ariaPressed = (btn.getAttribute('aria-pressed') || '').toLowerCase();
            const ariaLabel = (btn.getAttribute('aria-label') || '').toLowerCase();
            if (ariaPressed === 'true' || ariaLabel.includes('unlike') || ariaLabel.includes('quitar me gusta')) {
                return { status: 'already_liked' };
            }
            const svg = btn.querySelector('svg');
            if (svg) {
                const fill = (svg.getAttribute('fill') || getComputedStyle(svg).color || '').toLowerCase();
                if (fill.includes('fe2c55') || fill.includes('254, 44, 85') || fill.includes('ff3b5c')) {
                    return { status: 'already_liked' };
                }
            }
            return {
                status: 'ready',
                x: chosen.r.left + chosen.r.width / 2,
                y: chosen.r.top + chosen.r.height / 2
            };
        })()""",
        {"status": "not_found"},
    )
    if not isinstance(info, dict) or info.get("status") != "ready":
        return str((info or {}).get("status") or "not_found")
    await mouse.click_at(tab, float(info["x"]), float(info["y"]))
    await asyncio.sleep(random.uniform(0.35, 0.75))
    return "liked"


async def _try_bookmark_current_video(tab, mouse: _MouseTracker) -> str:
    """Intenta guardar/marcar como favorito el video actual. Retorna 'bookmarked', 'already_bookmarked', o 'not_found'."""
    info = await _js(
        tab,
        """(() => {
            const vh = window.innerHeight || 900;
            const center = vh / 2;
            const isVis = (el) => {
                if (!el) return false;
                const r = el.getBoundingClientRect();
                return r.width >= 10 && r.height >= 10 && r.bottom > 0 && r.top < vh;
            };
            const candidates = [];
            const sels = [
                '[data-e2e="undefined-icon"]',
                '[data-e2e="collect-icon"]',
                '[data-e2e="bookmark-icon"]',
                'button[aria-label*="Favorites" i]',
                'button[aria-label*="Favoritos" i]',
                'button[aria-label*="Bookmark" i]',
                'button[aria-label*="Guardar" i]'
            ];
            for (const s of sels) {
                for (const el of document.querySelectorAll(s)) {
                    const btn = el.closest('button') || el;
                    if (!isVis(btn)) continue;
                    const aria = (btn.getAttribute('aria-label') || '').toLowerCase();
                    if (s === '[data-e2e="undefined-icon"]' && !(aria.includes('favorit') || aria.includes('bookmark') || aria.includes('guardar'))) {
                        continue;
                    }
                    const r = btn.getBoundingClientRect();
                    candidates.push({ btn, dist: Math.abs((r.top + r.bottom) / 2 - center), r });
                }
            }
            if (!candidates.length) return { status: 'not_found' };
            candidates.sort((a, b) => a.dist - b.dist);
            const chosen = candidates[0];
            const btn = chosen.btn;
            const ariaPressed = (btn.getAttribute('aria-pressed') || '').toLowerCase();
            const ariaLabel = (btn.getAttribute('aria-label') || '').toLowerCase();
            if (ariaPressed === 'true' || ariaLabel.includes('remove from') || ariaLabel.includes('quitar de')) {
                return { status: 'already_bookmarked' };
            }
            const svg = btn.querySelector('svg');
            if (svg) {
                const fill = (svg.getAttribute('fill') || getComputedStyle(svg).color || '').toLowerCase();
                if (fill.includes('face15') || fill.includes('250, 206, 21') || fill.includes('ffd700')) {
                    return { status: 'already_bookmarked' };
                }
            }
            return {
                status: 'ready',
                x: chosen.r.left + chosen.r.width / 2,
                y: chosen.r.top + chosen.r.height / 2
            };
        })()""",
        {"status": "not_found"},
    )
    if not isinstance(info, dict) or info.get("status") != "ready":
        return str((info or {}).get("status") or "not_found")
    await mouse.click_at(tab, float(info["x"]), float(info["y"]))
    await asyncio.sleep(random.uniform(0.4, 0.85))
    return "bookmarked"


async def _open_comments_drawer(tab, mouse: _MouseTracker) -> tuple[bool, bool]:
    """
    Abre el panel de comentarios si no está ya visible.
    Retorna: (panel_visible, we_opened_it).
    """
    already = await _js(
        tab,
        """(() => {
            const el = document.querySelector(
                '[data-e2e="comment-input"], [data-e2e="comment-level-1"], div[class*="DivCommentListContainer"]'
            );
            if (!el) return false;
            const r = el.getBoundingClientRect();
            return r.width >= 60 && r.height >= 20;
        })()""",
        False,
    )
    if already:
        return (True, False)

    btn_pos = await _js(
        tab,
        """(() => {
            const vh = window.innerHeight || 900;
            const center = vh / 2;
            const isVis = (el) => {
                if (!el) return false;
                const r = el.getBoundingClientRect();
                return r.width >= 10 && r.height >= 10 && r.bottom > 0 && r.top < vh;
            };
            const candidates = [];
            const sels = [
                '[data-e2e="comment-icon"]',
                '[data-e2e="browse-comment-icon"]',
                'button[aria-label*="comment" i]',
                'button[aria-label*="comentario" i]'
            ];
            for (const s of sels) {
                for (const el of document.querySelectorAll(s)) {
                    const btn = el.closest('button') || el;
                    if (!isVis(btn)) continue;
                    const r = btn.getBoundingClientRect();
                    candidates.push({ dist: Math.abs((r.top + r.bottom) / 2 - center), r });
                }
            }
            if (!candidates.length) return { found: false };
            candidates.sort((a, b) => a.dist - b.dist);
            const r = candidates[0].r;
            return { found: true, x: r.left + r.width / 2, y: r.top + r.height / 2 };
        })()""",
        {"found": False},
    )
    if not (isinstance(btn_pos, dict) and btn_pos.get("found")):
        return (False, False)

    await mouse.click_at(tab, float(btn_pos["x"]), float(btn_pos["y"]))
    await asyncio.sleep(random.uniform(1.3, 2.3))
    return (True, True)


async def _close_comments_drawer(tab, mouse: _MouseTracker):
    close_pos = await _js(
        tab,
        """(() => {
            const sels = [
                '[data-e2e="browse-close"]',
                'button[aria-label*="Close" i]',
                'button[aria-label*="Cerrar" i]'
            ];
            for (const s of sels) {
                const el = document.querySelector(s);
                if (!el) continue;
                const r = el.getBoundingClientRect();
                if (r.width >= 10 && r.height >= 10) {
                    return { found: true, x: r.left + r.width / 2, y: r.top + r.height / 2 };
                }
            }
            return { found: false };
        })()""",
        {"found": False},
    )
    if isinstance(close_pos, dict) and close_pos.get("found"):
        await mouse.click_at(tab, float(close_pos["x"]), float(close_pos["y"]))
    else:
        await _press_key(tab, "Escape", "Escape", 27)
    await asyncio.sleep(random.uniform(0.4, 0.8))


async def _read_comments_organically(tab, mouse: _MouseTracker, deadline: float) -> bool:
    """Abre el panel de comentarios y scrollea para leerlos durante 6–14s sin publicar."""
    if time.monotonic() >= deadline - 8.0:
        return False
    visible, opened = await _open_comments_drawer(tab, mouse)
    if not visible:
        return False

    panel_xy = await _js(
        tab,
        """(() => {
            const el = document.querySelector(
                'div[class*="DivCommentListContainer"], [data-e2e="comment-list"], [data-e2e="comment-level-1"]'
            );
            if (!el) return { x: 1050, y: 450 };
            const r = el.getBoundingClientRect();
            return { x: r.left + r.width / 2, y: Math.min(720, r.top + r.height / 2) };
        })()""",
        {"x": 1050, "y": 450},
    )
    px = float((panel_xy or {}).get("x") or 1050)
    py = float((panel_xy or {}).get("y") or 450)

    read_end = min(time.monotonic() + random.uniform(6.0, 14.0), deadline - 2.0)
    while time.monotonic() < read_end:
        await _eased_wheel_scroll(
            tab, mouse, total_delta_y=random.uniform(180.0, 380.0), steps=random.randint(3, 5), x=px, y=py
        )
        rem = read_end - time.monotonic()
        if rem <= 0.2:
            break
        await asyncio.sleep(min(rem, random.uniform(1.8, 3.8)))

    if opened:
        await _close_comments_drawer(tab, mouse)
    return True


async def _try_comment_current_video(tab, mouse: _MouseTracker, comment_text: str) -> str:
    """Publica un comentario orgánico con escritura humana. Retorna 'posted' o 'skipped'."""
    visible, opened = await _open_comments_drawer(tab, mouse)
    if not visible:
        return "skipped"

    input_pos = await _js(
        tab,
        """(() => {
            const vh = window.innerHeight || 900;
            const isVis = (el) => {
                if (!el) return false;
                const r = el.getBoundingClientRect();
                return r.width >= 40 && r.height >= 16 && r.bottom > 0 && r.top < vh;
            };
            const sels = [
                '[data-e2e="comment-input"] [contenteditable="true"]',
                '[data-e2e="comment-input"] div[role="textbox"]',
                '[data-e2e="comment-input"]',
                'div[contenteditable="true"][aria-label*="comment" i]',
                'div[contenteditable="true"][aria-label*="comentario" i]'
            ];
            for (const s of sels) {
                const el = document.querySelector(s);
                if (isVis(el)) {
                    const r = el.getBoundingClientRect();
                    return { found: true, x: r.left + r.width / 2, y: r.top + r.height / 2 };
                }
            }
            return { found: false };
        })()""",
        {"found": False},
    )

    if not (isinstance(input_pos, dict) and input_pos.get("found")):
        if opened:
            await _close_comments_drawer(tab, mouse)
        return "skipped"

    await mouse.click_at(tab, float(input_pos["x"]), float(input_pos["y"]))
    await asyncio.sleep(random.uniform(0.4, 0.85))
    await _human_type_text(tab, comment_text, allow_typo=False)
    await asyncio.sleep(random.uniform(0.5, 1.1))

    post_btn = await _js(
        tab,
        """(() => {
            const el = document.querySelector('[data-e2e="comment-post"]');
            if (!el) return { found: false };
            const r = el.getBoundingClientRect();
            if (r.width < 10 || r.height < 10) return { found: false };
            if (el.getAttribute('aria-disabled') === 'true' || el.disabled) return { found: false };
            return { found: true, x: r.left + r.width / 2, y: r.top + r.height / 2 };
        })()""",
        {"found": False},
    )
    if isinstance(post_btn, dict) and post_btn.get("found"):
        await mouse.click_at(tab, float(post_btn["x"]), float(post_btn["y"]))
    else:
        await _press_key(tab, "Enter", "Enter", 13)

    await asyncio.sleep(random.uniform(1.3, 2.3))
    if opened:
        await _close_comments_drawer(tab, mouse)
    return "posted"


async def _try_follow_profile(tab, mouse: _MouseTracker) -> str:
    """Intenta seguir al creador en su página de perfil. Retorna 'followed', 'already_following', o 'not_found'."""
    info = await _js(
        tab,
        """(() => {
            const isVis = (el) => {
                if (!el) return false;
                const r = el.getBoundingClientRect();
                return r.width >= 30 && r.height >= 16 && r.top >= 0 && r.top < 700;
            };
            const sels = [
                '[data-e2e="follow-button"]',
                'button[data-e2e="follow-button"]',
                'button[aria-label*="Follow" i]',
                'button[aria-label*="Seguir" i]'
            ];
            for (const s of sels) {
                const btn = document.querySelector(s);
                if (!isVis(btn)) continue;
                const txt = (btn.innerText || '').trim().toLowerCase();
                if (txt.includes('following') || txt.includes('siguiendo') || txt.includes('friends') || txt.includes('amigos')) {
                    return { status: 'already_following' };
                }
                if (txt === 'follow' || txt === 'seguir' || txt.includes('follow back')) {
                    const r = btn.getBoundingClientRect();
                    return { status: 'ready', x: r.left + r.width / 2, y: r.top + r.height / 2 };
                }
            }
            return { status: 'not_found' };
        })()""",
        {"status": "not_found"},
    )
    if not isinstance(info, dict) or info.get("status") != "ready":
        return str((info or {}).get("status") or "not_found")
    await mouse.click_at(tab, float(info["x"]), float(info["y"]))
    await asyncio.sleep(random.uniform(0.6, 1.2))
    return "followed"


async def _submit_search_query(tab, mouse: _MouseTracker, query: str) -> str:
    """
    Intenta buscar haciendo clic en el input de búsqueda y tecleando orgánicamente;
    si no es visible, navega directamente a `/search/video?q=...`.
    """
    inp = await _js(
        tab,
        """(() => {
            const sels = [
                'input[data-e2e="search-user-input"]',
                'input[type="search"]',
                'input[placeholder*="Search" i]',
                'input[placeholder*="Buscar" i]'
            ];
            for (const s of sels) {
                const el = document.querySelector(s);
                if (!el) continue;
                const r = el.getBoundingClientRect();
                if (r.width >= 80 && r.height >= 18 && r.top >= 0 && r.top < 200) {
                    return { found: true, x: r.left + r.width / 2, y: r.top + r.height / 2 };
                }
            }
            return { found: false };
        })()""",
        {"found": False},
    )
    if isinstance(inp, dict) and inp.get("found"):
        try:
            await mouse.click_at(tab, float(inp["x"]), float(inp["y"]))
            await asyncio.sleep(random.uniform(0.3, 0.6))
            await _js(tab, "document.execCommand('selectAll', false, null); document.execCommand('delete', false, null);", False)
            await asyncio.sleep(random.uniform(0.15, 0.35))
            await _human_type_text(tab, query, allow_typo=True)
            await asyncio.sleep(random.uniform(0.4, 0.85))
            await _press_key(tab, "Enter", "Enter", 13)
            await asyncio.sleep(random.uniform(2.6, 4.2))
            if "/search" in (await _get_url(tab)).lower():
                return "search_bar"
        except Exception:
            pass

    search_url = f"https://www.tiktok.com/search/video?q={urllib.parse.quote(query)}"
    await tab.get(search_url)
    await asyncio.sleep(random.uniform(2.5, 4.0))
    return "search_url"


async def _sleep_watching(tab, mouse: _MouseTracker, dwell_sec: float, deadline: float) -> float:
    """Espera el tiempo de visualización con micro-movimientos orgánicos y chequeo de `<video>`."""
    actual_start = time.monotonic()
    target_end = min(actual_start + max(1.0, dwell_sec), deadline)
    did_jitter = False
    checked_play = False

    while True:
        now = time.monotonic()
        rem = target_end - now
        if rem <= 0.12:
            break
        chunk = min(rem, random.uniform(2.2, 5.2))
        await asyncio.sleep(chunk)
        elapsed = time.monotonic() - actual_start
        if not checked_play and elapsed >= 2.0:
            try:
                await _ensure_video_playing(tab, mouse)
            except Exception:
                pass
            checked_play = True
        if not did_jitter and elapsed >= 4.5 and random.random() < 0.50:
            try:
                await mouse.jitter(tab)
            except Exception:
                pass
            did_jitter = True

    return round(time.monotonic() - actual_start, 1)


# ─────────────────────────────────────────────────────────────────────────────
# ORQUESTADOR PRINCIPAL DE FASES
# ─────────────────────────────────────────────────────────────────────────────

async def run_warmup_async(
    *,
    cookies_path: str,
    handle: str,
    niche: str,
    intensity: str,
    duration_sec: int,
    max_likes: int,
    max_comments: int,
    max_bookmarks: int,
    max_searches: int,
    max_follows: int,
    dry_run: bool,
) -> dict:
    started_at = time.monotonic()
    clean_handle = str(handle or "").strip().lstrip("@")
    norm_niche = _normalize_niche(niche)
    norm_intensity = intensity if intensity in INTENSITY_PROFILES else "normal"
    prof = INTENSITY_PROFILES[norm_intensity]

    actions_log: list[str] = []
    warnings: list[str] = []
    phases_completed: list[str] = []
    watch_durations: list[float] = []
    stats = {
        "videos_watched": 0,
        "likes_given": 0,
        "bookmarks_given": 0,
        "comments_posted": 0,
        "comments_read": 0,
        "follows_given": 0,
        "searches_done": 0,
        "profiles_visited": 0,
        "captcha_hit": False,
        "auth_expired": False,
    }

    def _warn(msg: str):
        warnings.append(msg[:180])
        _log_stderr(f"WARN: {msg[:180]}")

    def _result(ok: bool, error: str = "", code: str = "ok") -> dict:
        avg_watch = round(sum(watch_durations) / len(watch_durations), 1) if watch_durations else 0.0
        return {
            "ok": ok,
            "code": code,
            "handle": clean_handle,
            "intensity": norm_intensity,
            "duration_sec": int(round(time.monotonic() - started_at)),
            "videos_watched": stats["videos_watched"],
            "likes_given": stats["likes_given"],
            "bookmarks_given": stats["bookmarks_given"],
            "comments_posted": stats["comments_posted"],
            "comments_read": stats["comments_read"],
            "follows_given": stats["follows_given"],
            "searches_done": stats["searches_done"],
            "profiles_visited": stats["profiles_visited"],
            "avg_watch_sec": avg_watch,
            "phases_completed": phases_completed,
            "captcha_hit": stats["captcha_hit"],
            "auth_expired": stats["auth_expired"],
            "warnings": warnings,
            "actions_log": actions_log,
            "error": error,
        }

    # 1. Cargar cookies
    try:
        cookies, has_auth = load_playwright_cookies(cookies_path)
    except Exception as exc:
        return _result(False, error=f"Error cargando cookies: {exc}", code="cookies_error")

    if not has_auth:
        stats["auth_expired"] = True
        actions_log.append("auth_cookies_missing")
        return _result(
            False,
            error="Las cookies no contienen tokens de sesión de TikTok (sessionid/sid_tt).",
            code="auth_expired",
        )

    tz_id, locale = _browser_tz_locale_for_cookies(cookies)
    budget_sec = max(15, min(MAX_DURATION_SEC, int(duration_sec)))
    soft_deadline = started_at + budget_sec
    hard_deadline = started_at + budget_sec + 45.0
    used_comments: set[str] = set()
    candidate_profile_hrefs: list[str] = []
    mouse = _MouseTracker()

    _log_stderr(
        f"Iniciando warmup @{clean_handle} | niche={norm_niche} intensity={norm_intensity} "
        f"budget={budget_sec}s likes={max_likes} bookmarks={max_bookmarks} "
        f"comments={max_comments} searches={max_searches} follows={max_follows} dry_run={dry_run}"
    )

    async def _guard_abort(tab, stage: str) -> Optional[dict]:
        try:
            if await _detect_captcha(tab):
                stats["captcha_hit"] = True
                actions_log.append(f"captcha_detected:{stage}")
                return _result(
                    False,
                    error=f"CAPTCHA detectado en {stage}. Abortando limpiamente sin evadir.",
                    code="captcha_required",
                )
            if await _is_login_wall(tab):
                stats["auth_expired"] = True
                actions_log.append(f"login_wall_detected:{stage}")
                return _result(
                    False,
                    error=f"Sesión expirada o login wall detectado en {stage}.",
                    code="auth_expired",
                )
        except Exception as exc:
            _warn(f"guard_check_err:{stage}:{exc}")
        return None

    async def _collect_author_from_meta(meta: dict):
        author = str(meta.get("author") or "").strip()
        if author and author.lower() != clean_handle.lower():
            href = f"https://www.tiktok.com/@{author}"
            if href not in candidate_profile_hrefs:
                candidate_profile_hrefs.append(href)
        return author

    # ── FASE: FYP IMMERSION ──
    async def _phase_fyp(tab, phase_deadline: float, target_min: int, target_max: int, tag: str = "fyp_immersion"):
        try:
            if "/foryou" not in (await _get_url(tab)).lower():
                await tab.get(FORYOU_URL)
                await asyncio.sleep(random.uniform(2.5, 4.0))
        except Exception as exc:
            _warn(f"{tag}_nav_err:{exc}")
            return None

        consecutive_likes = 0
        comment_read_min, comment_read_max = prof["comment_read_target"]
        comment_reads_target = random.randint(comment_read_min, comment_read_max) if tag == "fyp_immersion" else 0
        fyp_target = random.randint(target_min, target_max)

        for idx in range(fyp_target):
            if time.monotonic() >= min(phase_deadline, hard_deadline) - 3.0:
                break

            abort = await _guard_abort(tab, f"{tag}_{idx + 1}")
            if abort:
                return abort

            try:
                await _dismiss_benign_overlays(tab)
            except Exception:
                pass

            meta = await _get_active_video_meta(tab)
            author = await _collect_author_from_meta(meta)

            bucket, planned_dwell = _sample_human_dwell()
            if tag == "wind_down":
                planned_dwell = random.uniform(8.0, 20.0)
                bucket = "wind_down"

            watched_sec = await _sleep_watching(tab, mouse, planned_dwell, min(phase_deadline, hard_deadline))
            stats["videos_watched"] += 1
            watch_durations.append(watched_sec)
            actions_log.append(f"{tag}_watch:{idx + 1}:bucket={bucket}:sec={watched_sec}:author=@{author or 'unknown'}")

            # Lectura orgánica de comentarios (sin publicar) en 1–3 videos
            want_read = (
                tag == "fyp_immersion"
                and stats["comments_read"] < comment_reads_target
                and (bucket == "comment_loop" or (watched_sec >= 12.0 and random.random() < 0.30))
                and time.monotonic() < min(phase_deadline, hard_deadline) - 10.0
            )
            if want_read:
                try:
                    if await _read_comments_organically(tab, mouse, min(phase_deadline, hard_deadline)):
                        stats["comments_read"] += 1
                        actions_log.append(f"{tag}_comments_read:{idx + 1}")
                except Exception as exc:
                    _warn(f"comments_read_err:{exc}")

            # Like selectivo: nunca en primeros 6s, nunca >2 seguidos
            liked_this = False
            if (
                watched_sec >= 6.0
                and consecutive_likes < 2
                and stats["likes_given"] < max_likes
                and random.random() < prof["like_prob"]
                and time.monotonic() < hard_deadline - 6.0
            ):
                try:
                    like_res = await _try_like_current_video(tab, mouse)
                    if like_res == "liked":
                        stats["likes_given"] += 1
                        consecutive_likes += 1
                        liked_this = True
                        actions_log.append(f"{tag}_like:{idx + 1}")
                    elif like_res == "already_liked":
                        actions_log.append(f"{tag}_like_already:{idx + 1}")
                except Exception as exc:
                    _warn(f"like_err:{exc}")
            if not liked_this:
                consecutive_likes = 0

            # Bookmark/favorito selectivo (tras >= 10s)
            if (
                tag == "fyp_immersion"
                and watched_sec >= 10.0
                and stats["bookmarks_given"] < max_bookmarks
                and random.random() < prof["bookmark_prob"]
                and time.monotonic() < hard_deadline - 6.0
            ):
                try:
                    bm_res = await _try_bookmark_current_video(tab, mouse)
                    if bm_res == "bookmarked":
                        stats["bookmarks_given"] += 1
                        actions_log.append(f"{tag}_bookmark:{idx + 1}")
                except Exception as exc:
                    _warn(f"bookmark_err:{exc}")

            # Comentario contextual de bajo volumen (tras >= 15s)
            if (
                tag == "fyp_immersion"
                and watched_sec >= 15.0
                and stats["comments_posted"] < max_comments
                and random.random() < prof["comment_prob"]
                and time.monotonic() < hard_deadline - 16.0
            ):
                try:
                    comment_txt = _select_comment(norm_niche, meta.get("desc", ""), used_comments)
                    c_res = await _try_comment_current_video(tab, mouse, comment_txt)
                    if c_res == "posted":
                        stats["comments_posted"] += 1
                        actions_log.append(f"{tag}_comment:{idx + 1}:{comment_txt[:40]}")
                    else:
                        actions_log.append(f"{tag}_comment_skipped:{idx + 1}")
                except Exception as exc:
                    _warn(f"comment_err:{exc}")

            # Avanzar al siguiente video
            if idx < fyp_target - 1 and time.monotonic() < min(phase_deadline, hard_deadline) - 3.0:
                try:
                    nav_mode = await _advance_next_video(tab, mouse)
                    actions_log.append(f"{tag}_next:{nav_mode}")
                    await asyncio.sleep(random.uniform(1.0, 2.3))
                except Exception as exc:
                    _warn(f"advance_err:{exc}")

        if tag not in phases_completed:
            phases_completed.append(tag)
        return None

    # ── FASE: ORGANIC SEARCH & RABBIT HOLE ──
    async def _phase_search(tab, phase_deadline: float):
        if max_searches <= 0 or time.monotonic() >= min(phase_deadline, hard_deadline) - 20.0:
            return None

        pool_q = list(NICHE_SEARCH_QUERIES[norm_niche])
        random.shuffle(pool_q)
        queries_to_run = pool_q[: max(0, int(max_searches))]
        sv_min, sv_max = prof["search_videos_range"]

        for q_idx, query in enumerate(queries_to_run):
            if time.monotonic() >= min(phase_deadline, hard_deadline) - 18.0:
                break
            try:
                mode = await _submit_search_query(tab, mouse, query)
                await _dismiss_benign_overlays(tab)
            except Exception as exc:
                _warn(f"search_submit_err:{query}:{exc}")
                continue

            abort = await _guard_abort(tab, f"search_{q_idx + 1}")
            if abort:
                return abort

            stats["searches_done"] += 1
            actions_log.append(f"search:{mode}:{query}")

            # Scroll suave en resultados
            for _ in range(random.randint(1, 3)):
                try:
                    await _eased_wheel_scroll(tab, mouse, total_delta_y=random.uniform(280.0, 560.0))
                except Exception:
                    pass
                await asyncio.sleep(random.uniform(1.1, 2.5))

            video_links = await _js(
                tab,
                """(() => {
                    const out = [];
                    const seen = new Set();
                    const anchors = document.querySelectorAll(
                        '[data-e2e="search_video-item"] a[href*="/video/"], a[href*="/video/"]'
                    );
                    for (const a of anchors) {
                        const href = a.href || a.getAttribute('href') || '';
                        if (!href.includes('/video/')) continue;
                        const clean = href.split('?')[0];
                        if (!seen.has(clean)) {
                            seen.add(clean);
                            out.push(clean);
                        }
                        if (out.length >= 8) break;
                    }
                    return out;
                })()""",
                [],
            )
            if not isinstance(video_links, list) or not video_links:
                _warn(f"search_no_videos:{query}")
                continue

            random.shuffle(video_links)
            vids_to_watch = 1 if q_idx > 0 else random.randint(sv_min, sv_max)
            for v_url in video_links[:vids_to_watch]:
                if time.monotonic() >= min(phase_deadline, hard_deadline) - 14.0:
                    break
                try:
                    await tab.get(v_url)
                    await asyncio.sleep(random.uniform(2.0, 3.3))
                    await _dismiss_benign_overlays(tab)
                except Exception as exc:
                    _warn(f"search_vid_nav_err:{exc}")
                    continue

                abort = await _guard_abort(tab, "search_video")
                if abort:
                    return abort

                m_auth = re.search(r"/@([^/?#]+)", v_url)
                if m_auth and m_auth.group(1).lower() != clean_handle.lower():
                    p_href = f"https://www.tiktok.com/@{m_auth.group(1)}"
                    if p_href not in candidate_profile_hrefs:
                        candidate_profile_hrefs.append(p_href)

                dwell = random.uniform(18.0, 50.0)
                watched_sec = await _sleep_watching(tab, mouse, dwell, min(phase_deadline, hard_deadline) - 4.0)
                stats["videos_watched"] += 1
                watch_durations.append(watched_sec)
                actions_log.append(f"search_video_watch:sec={watched_sec}")

                # Lectura opcional de comentarios en video encontrado
                if watched_sec >= 14.0 and random.random() < 0.35 and time.monotonic() < hard_deadline - 10.0:
                    try:
                        if await _read_comments_organically(tab, mouse, min(phase_deadline, hard_deadline)):
                            stats["comments_read"] += 1
                            actions_log.append("search_video_comments_read")
                    except Exception:
                        pass

                # Like opcional
                if (
                    watched_sec >= 8.0
                    and stats["likes_given"] < max_likes
                    and random.random() < prof["like_prob"]
                    and time.monotonic() < hard_deadline - 6.0
                ):
                    try:
                        if await _try_like_current_video(tab, mouse) == "liked":
                            stats["likes_given"] += 1
                            actions_log.append("search_video_like")
                    except Exception as exc:
                        _warn(f"search_like_err:{exc}")

                # Bookmark opcional
                if (
                    watched_sec >= 12.0
                    and stats["bookmarks_given"] < max_bookmarks
                    and random.random() < prof["bookmark_prob"]
                    and time.monotonic() < hard_deadline - 6.0
                ):
                    try:
                        if await _try_bookmark_current_video(tab, mouse) == "bookmarked":
                            stats["bookmarks_given"] += 1
                            actions_log.append("search_video_bookmark")
                    except Exception as exc:
                        _warn(f"search_bm_err:{exc}")

        if "organic_search" not in phases_completed:
            phases_completed.append("organic_search")
        return None

    # ── FASE: CREATOR PROFILE BROWSE + OPTIONAL FOLLOW ──
    async def _phase_profile_browse(tab, phase_deadline: float):
        if not candidate_profile_hrefs or time.monotonic() >= min(phase_deadline, hard_deadline) - 16.0:
            return None

        p_min, p_max = prof["profiles_range"]
        target_profiles = min(len(candidate_profile_hrefs), random.randint(p_min, p_max))
        chosen_profiles = random.sample(candidate_profile_hrefs, k=target_profiles)

        for prof_url in chosen_profiles:
            if time.monotonic() >= min(phase_deadline, hard_deadline) - 14.0:
                break
            try:
                await tab.get(prof_url)
                await asyncio.sleep(random.uniform(2.2, 3.4))
                await _dismiss_benign_overlays(tab)
            except Exception as exc:
                _warn(f"profile_nav_err:{exc}")
                continue

            abort = await _guard_abort(tab, "profile_browse")
            if abort:
                return abort

            stats["profiles_visited"] += 1
            handle_slug = prof_url.rsplit("/", 1)[-1]
            actions_log.append(f"profile_visit:{handle_slug}")

            # Scroll suave en la cuadrícula del perfil durante 4–8s
            grid_end = min(time.monotonic() + random.uniform(4.0, 8.0), min(phase_deadline, hard_deadline) - 8.0)
            while time.monotonic() < grid_end:
                try:
                    await _eased_wheel_scroll(tab, mouse, total_delta_y=random.uniform(240.0, 480.0))
                except Exception:
                    pass
                await asyncio.sleep(random.uniform(1.4, 2.8))

            # Seguir opcionalmente (estrictamente limitado por max_follows)
            if (
                stats["follows_given"] < max_follows
                and prof["follow_prob"] > 0
                and random.random() < prof["follow_prob"]
                and time.monotonic() < hard_deadline - 10.0
            ):
                try:
                    f_res = await _try_follow_profile(tab, mouse)
                    if f_res == "followed":
                        stats["follows_given"] += 1
                        actions_log.append(f"profile_follow:{handle_slug}")
                except Exception as exc:
                    _warn(f"follow_err:{exc}")

            # Abrir 1 video del perfil y verlo brevemente
            if time.monotonic() < min(phase_deadline, hard_deadline) - 12.0:
                prof_vids = await _js(
                    tab,
                    """(() => {
                        const out = [];
                        for (const a of document.querySelectorAll('[data-e2e="user-post-item"] a[href*="/video/"], a[href*="/video/"]')) {
                            const h = a.href || a.getAttribute('href') || '';
                            if (h.includes('/video/')) out.push(h.split('?')[0]);
                            if (out.length >= 4) break;
                        }
                        return out;
                    })()""",
                    [],
                )
                if isinstance(prof_vids, list) and prof_vids:
                    try:
                        await tab.get(random.choice(prof_vids))
                        await asyncio.sleep(random.uniform(1.8, 2.8))
                        abort = await _guard_abort(tab, "profile_video")
                        if abort:
                            return abort
                        w_sec = await _sleep_watching(
                            tab, mouse, random.uniform(10.0, 24.0), min(phase_deadline, hard_deadline) - 3.0
                        )
                        stats["videos_watched"] += 1
                        watch_durations.append(w_sec)
                        actions_log.append(f"profile_video_watch:{handle_slug}:sec={w_sec}")
                    except Exception as exc:
                        _warn(f"profile_vid_err:{exc}")

        if "profile_browse" not in phases_completed:
            phases_completed.append("profile_browse")
        return None

    try:
        async with open_stealth_browser(
            cookies=cookies,
            headless=True,
            timezone_id=tz_id,
            locale=locale,
            width=1366,
            height=900,
        ) as (_browser, tab):
            # 2. Abrir FYP y validar sesión / CAPTCHA
            await tab.get(FORYOU_URL)
            await asyncio.sleep(random.uniform(3.0, 4.5))
            await _dismiss_benign_overlays(tab)

            abort = await _guard_abort(tab, "init")
            if abort:
                return abort

            actions_log.append(f"session_ready:url={await _get_url(tab)}")

            # Modo --dry-run: verifica sesión, playback y registra plan sin interactuar
            if dry_run:
                meta = await _get_active_video_meta(tab)
                fyp_planned = random.randint(prof["fyp_min"], prof["fyp_max"])
                planned_queries = random.sample(
                    NICHE_SEARCH_QUERIES[norm_niche],
                    k=min(max_searches, len(NICHE_SEARCH_QUERIES[norm_niche])),
                )
                actions_log.append(
                    f"dry_run_plan:budget={budget_sec}s,fyp_videos={fyp_planned},"
                    f"max_likes={max_likes},max_bookmarks={max_bookmarks},"
                    f"max_comments={max_comments},max_follows={max_follows},"
                    f"searches={planned_queries},first_author=@{meta.get('author') or 'unknown'}"
                )
                phases_completed.append("dry_run_verified")
                return _result(True, error="", code="dry_run")

            # Distribuir presupuesto entre fases y aleatorizar orden sutilmente
            fyp_budget = budget_sec * random.uniform(0.50, 0.60)
            search_budget = budget_sec * random.uniform(0.20, 0.28) if max_searches > 0 else 0.0
            profile_budget = budget_sec * random.uniform(0.10, 0.16)
            wind_down_budget = max(18.0, budget_sec - fyp_budget - search_budget - profile_budget)

            # Orden orgánico: normalmente FYP primero, luego Search/Profile en orden aleatorio, y Wind-down final
            middle_phases = ["organic_search", "profile_browse"]
            if random.random() < 0.45:
                middle_phases.reverse()

            # 1) FYP Immersion
            abort = await _phase_fyp(
                tab,
                min(time.monotonic() + fyp_budget, soft_deadline - 25.0),
                prof["fyp_min"],
                prof["fyp_max"],
                tag="fyp_immersion",
            )
            if abort:
                return abort

            # 2) Search & Profile Browse (en orden aleatorizado)
            for phase_name in middle_phases:
                if time.monotonic() >= soft_deadline - 18.0:
                    break
                if phase_name == "organic_search" and search_budget > 0:
                    abort = await _phase_search(tab, min(time.monotonic() + search_budget, soft_deadline - 12.0))
                    if abort:
                        return abort
                elif phase_name == "profile_browse":
                    abort = await _phase_profile_browse(tab, min(time.monotonic() + profile_budget, soft_deadline - 10.0))
                    if abort:
                        return abort

            # 3) Wind-down breve en FYP (1–2 videos antes de salir)
            if time.monotonic() < soft_deadline - 12.0:
                abort = await _phase_fyp(
                    tab,
                    min(time.monotonic() + wind_down_budget, hard_deadline - 4.0),
                    1,
                    2,
                    tag="wind_down",
                )
                if abort:
                    return abort

            return _result(True, error="", code="ok")

    except asyncio.TimeoutError:
        _warn("session_hard_timeout")
        return _result(True, error="", code="timeout")
    except Exception as exc:
        actions_log.append(f"exception:{type(exc).__name__}")
        return _result(False, error=str(exc)[:500], code="runtime_error")


def _install_sigterm_handler():
    def _on_term(_signum, _frame):
        sys.exit(143)

    try:
        signal.signal(signal.SIGTERM, _on_term)
    except Exception:
        pass


def build_arg_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(
        description="TikTok Account Warm-Up & Revival Macro (Zendriver Stealth)"
    )
    parser.add_argument("--cookies", required=True, help="Ruta al archivo de cookies JSON/Netscape")
    parser.add_argument("--handle", required=True, help="Handle de la cuenta TikTok (con o sin @)")
    parser.add_argument(
        "--niche",
        default="cdrama",
        help="Nicho de interés para búsquedas y comentarios (cdrama|gaming|general)",
    )
    parser.add_argument(
        "--intensity",
        choices=["light", "normal", "revive"],
        default="normal",
        help="Intensidad de la sesión (light|normal|revive)",
    )
    parser.add_argument(
        "--duration-sec",
        type=int,
        default=None,
        help="Presupuesto de duración en segundos, 15..1200 (default: 420 revive, 300 normal, 210 light)",
    )
    parser.add_argument(
        "--max-likes",
        type=int,
        default=None,
        help="Límite máximo de likes por sesión (default: 6 revive, 4 normal, 3 light)",
    )
    parser.add_argument(
        "--max-comments",
        type=int,
        default=None,
        help="Límite máximo de comentarios por sesión (default: 2 revive, 1 normal/light)",
    )
    parser.add_argument(
        "--max-bookmarks",
        type=int,
        default=None,
        help="Límite máximo de guardados/favoritos por sesión (default: 2 revive, 1 normal/light)",
    )
    parser.add_argument(
        "--max-searches",
        type=int,
        default=None,
        help="Límite máximo de búsquedas por nicho (default: 2 revive/normal, 1 light)",
    )
    parser.add_argument(
        "--max-follows",
        type=int,
        default=None,
        help="Límite máximo de follows por sesión (default: 1 revive/normal, 0 light)",
    )
    parser.add_argument(
        "--dry-run",
        action="store_true",
        help="Valida sesión/CAPTCHA y registra el plan sin interactuar",
    )
    return parser


def main():
    _install_sigterm_handler()
    parser = build_arg_parser()
    args = parser.parse_args()

    prof = INTENSITY_PROFILES.get(args.intensity, INTENSITY_PROFILES["normal"])
    duration_sec = (
        max(15, min(MAX_DURATION_SEC, int(args.duration_sec)))
        if args.duration_sec is not None
        else int(prof["default_duration_sec"])
    )
    max_likes = max(0, int(args.max_likes)) if args.max_likes is not None else int(prof["default_max_likes"])
    max_comments = max(0, int(args.max_comments)) if args.max_comments is not None else int(prof["default_max_comments"])
    max_bookmarks = max(0, int(args.max_bookmarks)) if args.max_bookmarks is not None else int(prof["default_max_bookmarks"])
    max_searches = max(0, int(args.max_searches)) if args.max_searches is not None else int(prof["default_max_searches"])
    max_follows = max(0, int(args.max_follows)) if args.max_follows is not None else int(prof["default_max_follows"])

    async def _run_with_hard_cap():
        return await asyncio.wait_for(
            run_warmup_async(
                cookies_path=args.cookies,
                handle=args.handle,
                niche=args.niche,
                intensity=args.intensity,
                duration_sec=duration_sec,
                max_likes=max_likes,
                max_comments=max_comments,
                max_bookmarks=max_bookmarks,
                max_searches=max_searches,
                max_follows=max_follows,
                dry_run=bool(args.dry_run),
            ),
            timeout=duration_sec + 55.0,
        )

    try:
        res = asyncio.run(_run_with_hard_cap())
    except Exception as exc:
        res = {
            "ok": False,
            "code": "fatal_error",
            "handle": str(args.handle or "").strip().lstrip("@"),
            "intensity": args.intensity,
            "duration_sec": 0,
            "videos_watched": 0,
            "likes_given": 0,
            "bookmarks_given": 0,
            "comments_posted": 0,
            "comments_read": 0,
            "follows_given": 0,
            "searches_done": 0,
            "profiles_visited": 0,
            "avg_watch_sec": 0.0,
            "phases_completed": [],
            "captcha_hit": False,
            "auth_expired": False,
            "warnings": [],
            "actions_log": [],
            "error": str(exc)[:500],
        }

    # Última línea de stdout: siempre un único objeto JSON válido
    print(json.dumps(res, ensure_ascii=False), flush=True)


if __name__ == "__main__":
    main()
