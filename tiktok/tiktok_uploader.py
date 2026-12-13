#!/usr/bin/env python3
"""
tiktok_uploader.py — Headless TikTok Studio uploader vía Zendriver (CDP directo, cero Playwright).

Usa `stealth_engine.open_stealth_browser` (Zendriver + Chrome real):
  - Sin fugas `navigator.webdriver` ni `Runtime.enable` de Playwright.
  - ~120–200 MB RAM en Linux headless.
  - 100% compatible con la interfaz de `tiktok_manager.py`, `growth_studio.js` y `p9x-vpnd`.
"""

import argparse
import asyncio
import base64
import json
import os
import re
import signal
import sys
import time
from pathlib import Path

ROOT_DIR = Path(__file__).resolve().parent.parent
if str(ROOT_DIR) not in sys.path:
    sys.path.insert(0, str(ROOT_DIR))

from stealth_engine import open_stealth_browser

LOGS_ROOT = Path(__file__).resolve().parent / "logs"
LOGS_ROOT.mkdir(parents=True, exist_ok=True)

STUDIO_UPLOAD_URLS = [
    "https://www.tiktok.com/tiktokstudio/upload?from=creator_center",
    "https://www.tiktok.com/creator-center/upload",
]
STUDIO_CONTENT_URL = "https://www.tiktok.com/tiktokstudio/content"

AUTH_COOKIE_NAMES = {
    "sessionid",
    "sessionid_ss",
    "sid_tt",
    "sid_guard",
    "uid_tt",
    "uid_tt_ss",
}

SAME_SITE_MAP = {
    "strict": "Strict",
    "lax": "Lax",
    "none": "None",
    "no_restriction": "None",
    "unspecified": "Lax",
}

CAPTCHA_TEXT_RE = re.compile(
    r"(verify to continue|drag the slider|select 2 objects|fit the puzzle|"
    r"verifica para continuar|arrastra el control|selecciona 2 objetos|"
    r"security verification|verificación de seguridad)",
    re.IGNORECASE,
)

POST_SUCCESS_TEXT_RE = re.compile(
    r"(your video (has been|is being) uploaded|video uploaded|manage your posts|"
    r"upload another video|tu video (se ha|está) (subido|publicado)|"
    r"administrar tus publicaciones|subir otro video|se publicó tu video|"
    r"video published|successfully posted)",
    re.IGNORECASE,
)

VISIBILITY_LABELS = {
    "public": ["Everyone", "Todo el mundo", "Todos", "Public", "Público"],
    "friends": ["Friends", "Amigos"],
    "private": ["Only you", "Solo yo", "Private", "Privado"],
}

_REGION_BROWSER_TZ = {
    "us": ("America/Los_Angeles", "en-US"),
    "gb": ("Europe/London", "en-GB"),
    "uk": ("Europe/London", "en-GB"),
    "fr": ("Europe/Paris", "en-US"),
    "de": ("Europe/Berlin", "en-US"),
    "nl": ("Europe/Amsterdam", "en-US"),
    "es": ("Europe/Madrid", "es-ES"),
    "do": ("America/Santo_Domingo", "es-DO"),
    "mx": ("America/Mexico_City", "es-MX"),
    "co": ("America/Bogota", "es-CO"),
    "ar": ("America/Argentina/Buenos_Aires", "es-AR"),
}


def _normalize_same_site(raw):
    if raw is None:
        return None
    return SAME_SITE_MAP.get(str(raw).strip().lower())


def _browser_tz_locale_for_cookies(cookies) -> tuple[str, str]:
    if os.environ.get("P9X_DIRECT_MODE") == "1":
        return ("America/Santo_Domingo", "es-DO")
    for ck in cookies or []:
        if isinstance(ck, dict) and str(ck.get("name") or "").lower() == "store-country-code":
            reg = str(ck.get("value") or "").strip().lower()
            if reg in _REGION_BROWSER_TZ:
                return _REGION_BROWSER_TZ[reg]
    return ("America/Los_Angeles", "en-US")


def sanitize_caption_for_tiktok(caption: str, handle: str = "") -> str:
    """Normaliza la descripción para TikTok Studio eliminando etiquetas YouTube y auto-menciones que rompen DraftJS/FYP."""
    text = re.sub(r"\r\n?", "\n", str(caption or "")).strip()
    if not text:
        return ""
    clean_h = str(handle or "").strip().lstrip("@")
    if clean_h:
        text = re.sub(rf"(?i)(?<!\w)@{re.escape(clean_h)}\b", "", text)
    text = re.sub(r"(?i)(?<!\w)#(?:youtubeshorts|shorts)\b", "", text)
    lines = [re.sub(r"[ \t]{2,}", " ", ln).strip() for ln in text.split("\n")]
    cleaned = "\n".join(ln for ln in lines if ln).strip()
    return cleaned[:2150]


def load_playwright_cookies(cookies_path: str):
    """Carga cookies.json (array, wrapper, dict o Netscape) y las normaliza para .tiktok.com."""
    cpath = Path(cookies_path)
    if not cpath.exists():
        raise FileNotFoundError(f"Archivo de cookies no encontrado: {cpath}")

    raw_text = cpath.read_text(encoding="utf-8-sig").strip()
    if not raw_text:
        raise ValueError("El archivo de cookies está vacío.")

    raw_items = []
    if raw_text.startswith("[") or raw_text.startswith("{"):
        parsed = json.loads(raw_text)
        if isinstance(parsed, dict):
            if isinstance(parsed.get("cookies"), list):
                raw_items = parsed["cookies"]
            elif isinstance(parsed.get("data"), list):
                raw_items = parsed["data"]
            elif "name" in parsed and "value" in parsed:
                raw_items = [parsed]
            else:
                for k, v in parsed.items():
                    if k and isinstance(v, (str, int, float)):
                        raw_items.append({"name": str(k).strip(), "value": str(v).strip()})
        elif isinstance(parsed, list):
            raw_items = parsed
    else:
        for raw_line in raw_text.splitlines():
            line = raw_line.strip()
            if not line:
                continue
            if line.lower().startswith("#httponly_"):
                line = line[len("#httponly_"):]
            elif line.startswith("#"):
                continue
            cols = line.split("\t")
            if len(cols) >= 7:
                raw_items.append({
                    "domain": cols[0].strip(),
                    "path": cols[2].strip() or "/",
                    "secure": cols[3].strip().upper() == "TRUE",
                    "expires": cols[4].strip(),
                    "name": cols[5].strip(),
                    "value": "\t".join(cols[6:]).strip(),
                })
                continue
            if "=" in line:
                cleaned = line[len("cookie:"):].strip() if line.lower().startswith("cookie:") else line
                for part in cleaned.split(";"):
                    seg = part.strip()
                    if "=" not in seg:
                        continue
                    k, v = seg.split("=", 1)
                    k, v = k.strip(), v.strip()
                    if k and k.lower() not in ("path", "domain", "expires", "max-age", "secure", "httponly", "samesite"):
                        raw_items.append({"name": k, "value": v})

    if not raw_items:
        raise ValueError("No se encontraron cookies válidas en el archivo.")

    by_key = {}
    has_auth = False

    def _put(name, value, domain, path_val, http_only, secure, same_site, expires_val):
        nonlocal has_auth
        if name in AUTH_COOKIE_NAMES and value:
            has_auth = True
        ck = {
            "name": name,
            "value": value,
            "domain": domain,
            "path": path_val or "/",
            "httpOnly": bool(http_only),
            "secure": bool(secure),
        }
        if same_site:
            ck["sameSite"] = same_site
            if same_site == "None":
                ck["secure"] = True
        if expires_val is not None:
            ck["expires"] = expires_val
        key = (name, domain, ck["path"])
        if key not in by_key or value:
            by_key[key] = ck

    for item in raw_items:
        if not isinstance(item, dict):
            continue
        name = str(item.get("name") or item.get("key") or item.get("Name") or "").strip()
        val = item.get("value") if "value" in item else item.get("val", item.get("Value", ""))
        if not name or val is None:
            continue
        val_str = str(val).strip()
        raw_domain = str(item.get("domain") or item.get("Domain") or "").strip().lower()
        path_val = str(item.get("path") or item.get("Path") or "/").strip() or "/"
        http_only = bool(item.get("httpOnly", item.get("http_only", False)))
        secure = bool(item.get("secure", item.get("Secure", False)))
        same_site = _normalize_same_site(item.get("sameSite", item.get("same_site")))

        raw_exp = item.get("expires", item.get("expirationDate", item.get("expiry")))
        expires_val = None
        if raw_exp is not None:
            try:
                exp_f = float(raw_exp)
                if exp_f > 0:
                    expires_val = exp_f
            except (TypeError, ValueError):
                expires_val = None

        if raw_domain and ("tiktok.com" in raw_domain):
            norm_dom = raw_domain if raw_domain.startswith(".") or raw_domain.startswith("www.") else f".{raw_domain}"
            _put(name, val_str, norm_dom, path_val, http_only, secure, same_site, expires_val)
        else:
            _put(name, val_str, ".tiktok.com", path_val, http_only, secure, same_site, expires_val)
            if raw_domain and "tiktokv." in raw_domain:
                norm_dom = raw_domain if raw_domain.startswith(".") else f".{raw_domain}"
                _put(name, val_str, norm_dom, path_val, http_only, secure, same_site, expires_val)

    return list(by_key.values()), has_auth


# ─────────────────────────────────────────────────────────────────────────────
# HELPERS ASYNC SOBRE ZENDRIVER CDP
# ─────────────────────────────────────────────────────────────────────────────

async def _js(tab, expr: str, default=None):
    try:
        res = await tab.evaluate(expr)
        return res if res is not None else default
    except Exception:
        return default


async def _safe_screenshot(tab, tag: str) -> str:
    try:
        clean_tag = re.sub(r"[^a-zA-Z0-9._-]+", "_", str(tag or "debug"))[:48]
        out = LOGS_ROOT / f"upload_{clean_tag}.png"
        await tab.save_screenshot(filename=str(out), format="png", full_page=False)
        return str(out)
    except Exception:
        return ""


async def _get_url(tab) -> str:
    url = await _js(tab, "window.location.href", "")
    return str(url or getattr(tab, "url", "") or "")


async def _detect_captcha(tab) -> bool:
    found = await _js(
        tab,
        """(() => {
            const sels = [
                'iframe[src*="captcha"]',
                '[id*="captcha-verify"]',
                '.captcha_verify_container',
                '.secsdk-captcha-wrapper',
                '[data-e2e="captcha-verify-container"]'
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
    body = await _js(tab, "document.body ? document.body.innerText.slice(0, 3000) : ''", "")
    return bool(body and CAPTCHA_TEXT_RE.search(str(body)))


async def _is_login_page(tab) -> bool:
    url = (await _get_url(tab)).lower()
    if "/login" in url or "passport.tiktok" in url:
        return True
    has_h2 = await _js(
        tab,
        """(() => {
            for (const h of document.querySelectorAll('h1, h2')) {
                const t = (h.textContent || '').toLowerCase();
                if (t.includes('log in to tiktok') || t.includes('inicia sesión en tiktok')) return true;
            }
            return false;
        })()""",
        False,
    )
    return bool(has_h2)


async def _dismiss_benign_modals(tab):
    """Cierra avisos informativos/onboarding/joyride/revisiones automáticas de TikTok Studio (nunca CAPTCHAs)."""
    await _js(
        tab,
        """(() => {
            const isVis = (el) => {
                if (!el) return false;
                const r = el.getBoundingClientRect();
                if (r.width < 2 || r.height < 2) return false;
                const st = getComputedStyle(el);
                return st.display !== 'none' && st.visibility !== 'hidden' && Number(st.opacity) > 0.05;
            };
            // 1. react-joyride tours
            const joy = document.querySelector('#react-joyride-portal');
            if (joy) {
                const jBtn = joy.querySelector('button[data-action="skip"], button[data-action="close"], button');
                if (isVis(jBtn)) jBtn.click();
            }
            // 2. Modal de "revisiones automáticas de contenido" / "automatic content checks"
            for (const dlg of document.querySelectorAll('div[role="dialog"], [class*="modal"], [class*="Modal"]')) {
                if (!isVis(dlg)) continue;
                const txt = (dlg.innerText || '').toLowerCase();
                if (txt.includes('revisiones automáticas') || txt.includes('automatic content checks')) {
                    const btns = Array.from(dlg.querySelectorAll('button'));
                    const act = btns.find((b) => /^(activar|turn on|enable)$/i.test((b.innerText || '').trim()));
                    if (act && isVis(act)) { act.click(); break; }
                    const closeX = btns.find((b) => /close|cerrar/i.test(b.getAttribute('aria-label') || ''));
                    if (closeX && isVis(closeX)) { closeX.click(); break; }
                }
            }
            // 3. Popovers / tooltips / cookies benignos
            const okTexts = new Set([
                'got it', 'entendido', 'not now', 'ahora no',
                'accept all', 'aceptar todas', 'allow all',
                'skip', 'omitir', 'turn off'
            ]);
            const containers = document.querySelectorAll(
                'div[role="dialog"], [role="tooltip"], [class*="cookie"], [class*="popover"], [class*="Popover"], [class*="modal"], [class*="Modal"]'
            );
            for (const c of containers) {
                if (!isVis(c)) continue;
                for (const b of c.querySelectorAll('button')) {
                    const t = (b.innerText || '').trim().toLowerCase();
                    if (okTexts.has(t) && isVis(b)) {
                        b.click();
                        break;
                    }
                }
            }
            return true;
        })()""",
        False,
    )


async def _find_file_input_node_id(tab) -> int | None:
    """Localiza el node_id CDP del input[type=file] en el DOM (incluyendo shadow/iframes)."""
    from zendriver import cdp
    try:
        doc = await tab.send(cdp.dom.get_document(depth=-1, pierce=True))
    except Exception:
        return None

    def _walk(node):
        if getattr(node, "node_name", "").upper() == "INPUT":
            attrs = getattr(node, "attributes", None) or []
            kv = {attrs[i].lower(): attrs[i + 1] for i in range(0, len(attrs) - 1, 2)}
            if kv.get("type", "").lower() == "file":
                return node.node_id
        for child in (getattr(node, "children", None) or []):
            found = _walk(child)
            if found:
                return found
        for sr in (getattr(node, "shadow_roots", None) or []):
            found = _walk(sr)
            if found:
                return found
        cd = getattr(node, "content_document", None)
        if cd:
            found = _walk(cd)
            if found:
                return found
        return None

    return _walk(doc)


async def _open_studio_upload(tab) -> dict:
    last_err = ""
    for url in STUDIO_UPLOAD_URLS:
        try:
            await tab.get(url)
        except Exception as exc:
            last_err = str(exc)
            continue

        deadline = time.monotonic() + 26.0
        while time.monotonic() < deadline:
            if await _is_login_page(tab):
                return {"ok": False, "code": "auth_expired", "url": await _get_url(tab)}
            if await _detect_captcha(tab):
                return {"ok": False, "code": "captcha_required", "url": await _get_url(tab)}
            await _dismiss_benign_modals(tab)
            nid = await _find_file_input_node_id(tab)
            if nid:
                return {"ok": True, "url": await _get_url(tab), "file_node_id": nid}
            await asyncio.sleep(0.8)
    return {
        "ok": False,
        "code": "studio_load_failed",
        "url": await _get_url(tab),
        "error": last_err or "No apareció el cargador de video en TikTok Studio.",
    }


async def _set_caption_text(tab, caption: str, handle: str = "") -> bool:
    from zendriver import cdp
    text = sanitize_caption_for_tiktok(caption, handle=handle)
    if not text:
        return True

    focused = await _js(
        tab,
        """(() => {
            const sels = [
                'div.public-DraftEditor-content[contenteditable="true"]',
                '[data-e2e="caption_editor"] [contenteditable="true"]',
                'div[contenteditable="true"][role="textbox"]',
                'div[contenteditable="true"]'
            ];
            for (const s of sels) {
                const el = document.querySelector(s);
                if (el && el.offsetParent !== null) {
                    el.scrollIntoView({ block: 'center' });
                    el.click();
                    el.focus();
                    return true;
                }
            }
            return false;
        })()""",
        False,
    )
    if not focused:
        return False

    await asyncio.sleep(0.25)
    # Seleccionar todo y borrar
    try:
        await _js(tab, "document.execCommand('selectAll', false, null); document.execCommand('delete', false, null);", False)
        await asyncio.sleep(0.15)
        await tab.send(cdp.input_.insert_text(text=text))
        await asyncio.sleep(0.35)
        # Cerrar cualquier popover de hashtags/menciones con Escape
        await tab.send(cdp.input_.dispatch_key_event(type_="keyDown", key="Escape", code="Escape"))
        await tab.send(cdp.input_.dispatch_key_event(type_="keyUp", key="Escape", code="Escape"))
        return True
    except Exception:
        return False


async def _apply_visibility(tab, visibility: str):
    labels = VISIBILITY_LABELS.get(str(visibility or "public").lower(), VISIBILITY_LABELS["public"])
    await _js(
        tab,
        f"""(() => {{
            const labels = {json.dumps(labels)};
            const low = labels.map((l) => l.toLowerCase());
            const sel = document.querySelector('[data-e2e="video_visibility"] button, [data-e2e="video_visibility"] [role="combobox"], select[aria-label*="who can watch" i]');
            if (sel && sel.tagName === 'SELECT') {{
                for (const o of sel.options) {{
                    if (low.some((l) => (o.textContent || '').toLowerCase().includes(l))) {{
                        sel.value = o.value;
                        sel.dispatchEvent(new Event('change', {{ bubbles: true }}));
                        return true;
                    }}
                }}
            }}
            return false;
        }})()""",
        False,
    )


async def _apply_interactions(tab, allow_comments: bool, allow_duet: bool, allow_stitch: bool):
    await _js(
        tab,
        f"""(() => {{
            const want = [
                [['comment', 'comentarios'], {json.dumps(bool(allow_comments))}],
                [['duet', 'dúo', 'duo'], {json.dumps(bool(allow_duet))}],
                [['stitch', 'pegar'], {json.dumps(bool(allow_stitch))}]
            ];
            for (const inp of document.querySelectorAll('input[type="checkbox"]')) {{
                const lbl = ((inp.closest('label')?.innerText || '') + ' ' + (inp.getAttribute('aria-label') || '')).toLowerCase();
                for (const [keys, targetVal] of want) {{
                    if (keys.some((k) => lbl.includes(k))) {{
                        if (Boolean(inp.checked) !== targetVal) inp.click();
                    }}
                }}
            }}
            return true;
        }})()""",
        False,
    )


async def _apply_playlist(tab, playlist_name: str) -> str:
    """Selecciona automáticamente la Playlist con el nombre de la serie si la cuenta tiene Playlists habilitadas."""
    target = str(playlist_name or "").strip()
    if not target:
        return "skipped"
    target_low = re.sub(r"\s+", " ", target).lower()
    opened = await _js(
        tab,
        """(() => {
            const isVis = (el) => el && el.offsetParent !== null;
            const cands = document.querySelectorAll('[data-e2e*="playlist"], button, div[role="combobox"]');
            for (const el of cands) {
                if (!isVis(el)) continue;
                const t = (el.innerText || '').trim().toLowerCase();
                if (t.length < 60 && (t.includes('add to playlist') || t.includes('select a playlist') || t.includes('agregar a lista de reproducción') || t.includes('añadir a lista de reproducción') || t.includes('seleccionar lista de reproducción'))) {
                    el.scrollIntoView({ block: 'center' });
                    el.click();
                    return true;
                }
            }
            return false;
        })()""",
        False,
    )
    if not opened:
        return "not_available"

    await asyncio.sleep(0.5)
    picked = await _js(
        tab,
        f"""(() => {{
            const target = {json.dumps(target_low)};
            const opts = document.querySelectorAll('[role="option"], [role="menuitem"], [class*="playlist"] li, [class*="SelectOption"]');
            for (const o of opts) {{
                if (!o || o.offsetParent === null) continue;
                const t = (o.innerText || '').replace(/\\s+/g, ' ').trim().toLowerCase();
                if (t && (t === target || t.includes(target) || target.includes(t))) {{
                    o.click();
                    return true;
                }}
            }}
            return false;
        }})()""",
        False,
    )
    if picked:
        await asyncio.sleep(0.3)
        return "selected"
    try:
        from zendriver import cdp
        await tab.send(cdp.input_.dispatch_key_event(type_="keyDown", key="Escape", code="Escape"))
        await tab.send(cdp.input_.dispatch_key_event(type_="keyUp", key="Escape", code="Escape"))
    except Exception:
        pass
    return "not_found"


async def _post_button_state(tab) -> dict:
    return await _js(
        tab,
        """(() => {
            const findBtn = () => {
                const direct = document.querySelector('button[data-e2e="post_video_button"]');
                if (direct && direct.offsetParent !== null) return direct;
                for (const b of document.querySelectorAll('button')) {
                    if (b.offsetParent === null) continue;
                    const t = (b.innerText || '').trim();
                    if (/^(post|publicar)$/i.test(t)) return b;
                }
                return null;
            };
            const btn = findBtn();
            if (!btn) return { found: false, ready: false };
            const disabled = btn.disabled
                || btn.getAttribute('aria-disabled') === 'true'
                || btn.getAttribute('data-disabled') === 'true'
                || btn.getAttribute('data-loading') === 'true';
            return { found: true, ready: !disabled };
        })()""",
        {"found": False, "ready": False},
    )


async def _click_post_button(tab) -> bool:
    return bool(await _js(
        tab,
        """(() => {
            const direct = document.querySelector('button[data-e2e="post_video_button"]');
            const btn = (direct && direct.offsetParent !== null)
                ? direct
                : Array.from(document.querySelectorAll('button')).find((b) => b.offsetParent !== null && /^(post|publicar)$/i.test((b.innerText || '').trim()));
            if (!btn) return false;
            btn.scrollIntoView({ block: 'center' });
            btn.click();
            return true;
        })()""",
        False,
    ))


# ─────────────────────────────────────────────────────────────────────────────
# API PÚBLICA SINCRÓNICA (compatible 1:1 con tiktok_manager.py)
# ─────────────────────────────────────────────────────────────────────────────

async def _check_upload_session_async(cookies_path: str, handle: str = "") -> dict:
    try:
        cookies, has_auth = load_playwright_cookies(cookies_path)
    except Exception as exc:
        return {"ok": False, "authenticated": False, "code": "cookies_error", "error": str(exc)}

    if not has_auth:
        return {
            "ok": False,
            "authenticated": False,
            "code": "auth_missing",
            "error": "Las cookies no contienen sessionid/sid_tt válidos para iniciar sesión en TikTok Studio.",
        }

    tz_id, locale = _browser_tz_locale_for_cookies(cookies)
    async with open_stealth_browser(cookies=cookies, headless=True, timezone_id=tz_id, locale=locale) as (_b, tab):
        try:
            opened = await _open_studio_upload(tab)
            if not opened.get("ok"):
                code = opened.get("code", "studio_load_failed")
                shot = await _safe_screenshot(tab, f"check_{handle or 'acc'}_{code}")
                msg = {
                    "auth_expired": "Sesión expirada en TikTok Studio. Vuelve a exportar cookies.json de esta cuenta.",
                    "captcha_required": "TikTok solicitó verificación/CAPTCHA al abrir Studio. Requiere revisión manual.",
                }.get(code, opened.get("error") or "No se pudo cargar TikTok Studio.")
                return {
                    "ok": False,
                    "authenticated": False,
                    "code": code,
                    "url": opened.get("url", ""),
                    "screenshot": shot,
                    "error": msg,
                }
            return {
                "ok": True,
                "authenticated": True,
                "code": "session_ok",
                "engine": "zendriver",
                "url": opened.get("url", ""),
                "message": "Sesión activa en TikTok Studio Upload (Zendriver Stealth).",
            }
        except Exception as exc:
            shot = await _safe_screenshot(tab, f"check_exc_{handle or 'acc'}")
            return {
                "ok": False,
                "authenticated": False,
                "code": "check_exception",
                "url": await _get_url(tab),
                "screenshot": shot,
                "error": str(exc)[:600],
            }


def check_upload_session(cookies_path: str, handle: str = "") -> dict:
    """Verifica con Zendriver que las cookies abren TikTok Studio Upload sin pedir login ni CAPTCHA."""
    try:
        return asyncio.run(_check_upload_session_async(cookies_path=cookies_path, handle=handle))
    except Exception as exc:
        return {"ok": False, "authenticated": False, "code": "browser_error", "error": str(exc)[:600]}


async def _upload_video_async(
    *,
    video_path: str,
    cookies_path: str,
    caption: str = "",
    visibility: str = "public",
    allow_comments: bool = True,
    allow_duet: bool = True,
    allow_stitch: bool = True,
    playlist: str = "",
    dry_run: bool = False,
    handle: str = "",
) -> dict:
    from zendriver import cdp

    vpath = Path(video_path).resolve()
    if not vpath.exists() or not vpath.is_file():
        return {"ok": False, "code": "video_missing", "error": f"Video MP4 no encontrado: {vpath}"}

    try:
        cookies, has_auth = load_playwright_cookies(cookies_path)
    except Exception as exc:
        return {"ok": False, "code": "cookies_error", "error": str(exc)}

    if not has_auth:
        return {"ok": False, "code": "auth_missing", "error": "Cookies sin sessionid/sid_tt válidos."}

    started_at = time.monotonic()
    tz_id, locale = _browser_tz_locale_for_cookies(cookies)

    async with open_stealth_browser(cookies=cookies, headless=True, timezone_id=tz_id, locale=locale) as (_b, tab):
        try:
            opened = await _open_studio_upload(tab)
            if not opened.get("ok"):
                code = opened.get("code", "studio_load_failed")
                shot = await _safe_screenshot(tab, f"open_{handle or 'acc'}_{code}")
                return {
                    "ok": False,
                    "code": code,
                    "url": opened.get("url", ""),
                    "screenshot": shot,
                    "error": opened.get("error") or f"No se pudo abrir TikTok Studio ({code}).",
                }

            file_node_id = opened["file_node_id"]
            await tab.send(cdp.dom.set_file_input_files(files=[str(vpath)], node_id=file_node_id))

            # Esperar a que cargue el video y aparezca el botón Publicar habilitado
            ready_deadline = time.monotonic() + 80.0
            while time.monotonic() < ready_deadline:
                if await _detect_captcha(tab):
                    shot = await _safe_screenshot(tab, f"ready_{handle or 'acc'}_captcha")
                    return {
                        "ok": False,
                        "code": "captcha_required",
                        "screenshot": shot,
                        "error": "TikTok solicitó CAPTCHA antes de publicar. Autopilot pausado.",
                    }
                await _dismiss_benign_modals(tab)
                st = await _post_button_state(tab)
                if st.get("found") and st.get("ready"):
                    break
                await asyncio.sleep(1.0)

            if caption:
                await _dismiss_benign_modals(tab)
                await _set_caption_text(tab, caption, handle=handle)
                await asyncio.sleep(0.4)

            await _dismiss_benign_modals(tab)
            await _apply_visibility(tab, visibility)
            await _apply_interactions(
                tab,
                allow_comments=allow_comments,
                allow_duet=allow_duet,
                allow_stitch=allow_stitch,
            )
            playlist_status = await _apply_playlist(tab, playlist) if playlist else "skipped"
            await asyncio.sleep(0.4)

            btn_deadline = time.monotonic() + 30.0
            st = await _post_button_state(tab)
            while time.monotonic() < btn_deadline and not (st.get("found") and st.get("ready")):
                await _dismiss_benign_modals(tab)
                await asyncio.sleep(0.8)
                st = await _post_button_state(tab)

            if not st.get("found"):
                shot = await _safe_screenshot(tab, f"missing_post_{handle or 'acc'}")
                return {
                    "ok": False,
                    "code": "post_button_missing",
                    "screenshot": shot,
                    "error": "No se encontró el botón Publicar en TikTok Studio.",
                }
            if not st.get("ready"):
                shot = await _safe_screenshot(tab, f"disabled_post_{handle or 'acc'}")
                return {
                    "ok": False,
                    "code": "post_button_disabled",
                    "screenshot": shot,
                    "error": "El botón Publicar permaneció deshabilitado (posible carga incompleta o restricción de cuenta).",
                }

            if dry_run:
                shot = await _safe_screenshot(tab, f"dryrun_{handle or 'acc'}")
                return {
                    "ok": True,
                    "posted": False,
                    "dry_run": True,
                    "code": "dry_run_ready",
                    "engine": "zendriver",
                    "playlist": playlist,
                    "playlist_status": playlist_status,
                    "url": await _get_url(tab),
                    "screenshot": shot,
                    "elapsed_sec": round(time.monotonic() - started_at, 1),
                    "message": "Simulación exitosa (Zendriver): video cargado, caption listo y botón Publicar habilitado.",
                }

            await _dismiss_benign_modals(tab)
            clicked = await _click_post_button(tab)
            if not clicked:
                shot = await _safe_screenshot(tab, f"click_fail_{handle or 'acc'}")
                return {"ok": False, "code": "post_click_failed", "screenshot": shot, "error": "No se pudo pulsar Publicar."}

            # Confirmar publicación
            confirm_deadline = time.monotonic() + 50.0
            confirmed = False
            while time.monotonic() < confirm_deadline:
                if await _detect_captcha(tab):
                    shot = await _safe_screenshot(tab, f"post_{handle or 'acc'}_captcha")
                    return {
                        "ok": False,
                        "code": "captcha_required",
                        "screenshot": shot,
                        "error": "TikTok solicitó CAPTCHA al pulsar Publicar. Autopilot pausado.",
                    }

                cur_url = (await _get_url(tab)).lower()
                if "/content" in cur_url and "/upload" not in cur_url:
                    confirmed = True
                    break

                # Modal opcional "Post now" / "Publicar ahora" / "Continuar"
                await _js(
                    tab,
                    """(() => {
                        for (const b of document.querySelectorAll('div[role="dialog"] button')) {
                            if (b.offsetParent === null) continue;
                            const t = (b.innerText || '').trim().toLowerCase();
                            if (['post now', 'continue to post', 'publicar ahora', 'continuar'].includes(t)) {
                                b.click();
                                return true;
                            }
                        }
                        return false;
                    })()""",
                    False,
                )

                body_txt = await _js(tab, "document.body ? document.body.innerText.slice(0, 3500) : ''", "")
                if body_txt and POST_SUCCESS_TEXT_RE.search(str(body_txt)):
                    confirmed = True
                    break

                await asyncio.sleep(1.0)

            if not confirmed:
                shot = await _safe_screenshot(tab, f"unconfirmed_{handle or 'acc'}")
                return {
                    "ok": False,
                    "code": "publish_unconfirmed",
                    "url": await _get_url(tab),
                    "screenshot": shot,
                    "error": "Se pulsó Publicar pero TikTok no mostró confirmación en 50s (revisa el perfil o screenshot).",
                }

            return {
                "ok": True,
                "posted": True,
                "dry_run": False,
                "code": "published",
                "engine": "zendriver",
                "playlist": playlist,
                "playlist_status": playlist_status,
                "url": await _get_url(tab),
                "elapsed_sec": round(time.monotonic() - started_at, 1),
                "message": "Video publicado en TikTok Studio (Zendriver Stealth).",
            }
        except Exception as exc:
            shot = await _safe_screenshot(tab, f"exc_{handle or 'acc'}")
            return {
                "ok": False,
                "code": "upload_exception",
                "url": await _get_url(tab),
                "screenshot": shot,
                "error": str(exc)[:600],
            }


def upload_video_to_tiktok(
    *,
    video_path: str,
    cookies_path: str,
    caption: str = "",
    visibility: str = "public",
    allow_comments: bool = True,
    allow_duet: bool = True,
    allow_stitch: bool = True,
    playlist: str = "",
    dry_run: bool = False,
    handle: str = "",
) -> dict:
    """Sube y publica un video MP4 en TikTok Studio usando Zendriver + cookies.json."""
    try:
        return asyncio.run(_upload_video_async(
            video_path=video_path,
            cookies_path=cookies_path,
            caption=caption,
            visibility=visibility,
            allow_comments=allow_comments,
            allow_duet=allow_duet,
            allow_stitch=allow_stitch,
            playlist=playlist,
            dry_run=dry_run,
            handle=handle,
        ))
    except Exception as exc:
        return {"ok": False, "code": "browser_error", "error": str(exc)[:600]}


async def _inspect_studio_posts_async(cookies_path: str, handle: str = "") -> dict:
    from zendriver import cdp

    try:
        cookies, has_auth = load_playwright_cookies(cookies_path)
    except Exception as exc:
        return {"ok": False, "code": "cookies_error", "error": str(exc)}
    if not has_auth:
        return {"ok": False, "code": "auth_missing", "error": "Cookies sin sessionid/sid_tt válidos."}

    captured_by_id = {}
    captured_src_len = {}
    pending_reqs = {}
    req_attempts = {}
    tz_id, locale = _browser_tz_locale_for_cookies(cookies)

    async with open_stealth_browser(cookies=cookies, headless=True, timezone_id=tz_id, locale=locale) as (_b, tab):
        await tab.send(cdp.network.enable())

        def _on_resp(ev: cdp.network.ResponseReceived):
            url = str(getattr(ev.response, "url", "") or "")
            if "creator/manage/item_list" in url and getattr(ev.response, "status", 0) == 200:
                pending_reqs[ev.request_id] = url

        tab.add_handler(cdp.network.ResponseReceived, _on_resp)

        try:
            await tab.get(STUDIO_CONTENT_URL)
            deadline = time.monotonic() + 20.0
            last_update_ts = None
            while time.monotonic() < deadline:
                if await _is_login_page(tab):
                    return {"ok": False, "code": "auth_expired", "error": "Sesión expirada en TikTok Studio."}
                if await _detect_captcha(tab):
                    return {"ok": False, "code": "captcha_required", "error": "TikTok mostró verificación/CAPTCHA al auditar Studio."}
                await _dismiss_benign_modals(tab)

                for req_id in list(pending_reqs.keys()):
                    try:
                        body, is_b64 = await tab.send(cdp.network.get_response_body(request_id=req_id))
                        pending_reqs.pop(req_id, None)
                        req_attempts.pop(req_id, None)
                        raw_str = base64.b64decode(body).decode("utf-8", errors="ignore") if is_b64 else str(body or "")
                        data = json.loads(raw_str)
                        items = data.get("item_list") or data.get("items") or []
                        if isinstance(items, list) and items:
                            batch_len = len(items)
                            added_or_upgraded = False
                            for raw in items:
                                if not isinstance(raw, dict):
                                    continue
                                item_id = str(raw.get("item_id") or raw.get("id") or "").strip()
                                if not item_id:
                                    continue
                                prev_len = captured_src_len.get(item_id, 0)
                                if item_id not in captured_by_id or batch_len >= prev_len:
                                    if item_id not in captured_by_id:
                                        added_or_upgraded = True
                                    captured_by_id[item_id] = raw
                                    captured_src_len[item_id] = max(prev_len, batch_len)
                            if added_or_upgraded or last_update_ts is None:
                                last_update_ts = time.monotonic()
                    except Exception:
                        tries = req_attempts.get(req_id, 0) + 1
                        if tries >= 4:
                            pending_reqs.pop(req_id, None)
                            req_attempts.pop(req_id, None)
                        else:
                            req_attempts[req_id] = tries

                if captured_by_id and not pending_reqs:
                    if len(captured_by_id) >= 10:
                        break
                    if last_update_ts is not None and (time.monotonic() - last_update_ts) >= 3.5:
                        break
                await asyncio.sleep(0.5)

            captured_items = list(captured_by_id.values())

            posts = []
            for raw in captured_items:
                if not isinstance(raw, dict):
                    continue
                item_id = str(raw.get("item_id") or raw.get("id") or "").strip()
                if not item_id:
                    continue
                metrics = raw.get("metrics") or raw.get("stats") or {}
                play_cnt = int(metrics.get("play_count") or metrics.get("view_count") or raw.get("play_count") or 0)
                like_cnt = int(metrics.get("digg_count") or metrics.get("like_count") or raw.get("like_count") or 0)
                comment_cnt = int(metrics.get("comment_count") or raw.get("comment_count") or 0)
                share_cnt = int(metrics.get("share_count") or raw.get("share_count") or 0)
                create_ts = int(raw.get("create_time") or 0)
                dur_val = raw.get("duration") or (raw.get("video") or {}).get("duration") or 0
                try:
                    dur_sec = round(float(dur_val) / 1000.0, 1) if float(dur_val) > 600 else round(float(dur_val), 1)
                except Exception:
                    dur_sec = 0
                # Detectar posibles señales de restricción/FYP en la respuesta de Studio
                fyp_eligible = True
                fyp_reason = ""
                if raw.get("fyp_eligible") is False or raw.get("is_fyp_eligible") is False:
                    fyp_eligible = False
                    fyp_reason = str(raw.get("fyp_reason") or raw.get("not_recommended_reason") or "not_fyp_eligible")[:120]
                elif raw.get("not_recommended_reason"):
                    fyp_eligible = False
                    fyp_reason = str(raw.get("not_recommended_reason"))[:120]
                elif str(raw.get("status_msg") or "").strip():
                    msg_low = str(raw.get("status_msg")).lower()
                    if any(k in msg_low for k in ("not eligible", "no elegible", "for you", "para ti", "removed", "eliminado", "muted", "silenciado")):
                        fyp_eligible = False
                        fyp_reason = str(raw.get("status_msg")).strip()[:120]

                posts.append({
                    "item_id": item_id,
                    "desc": str(raw.get("desc") or raw.get("title") or "").strip()[:180],
                    "play_count": play_cnt,
                    "like_count": like_cnt,
                    "comment_count": comment_cnt,
                    "share_count": share_cnt,
                    "create_time": create_ts,
                    "duration_sec": dur_sec,
                    "fyp_eligible": fyp_eligible,
                    "fyp_reason": fyp_reason,
                })

            posts.sort(key=lambda x: x.get("create_time", 0), reverse=True)
            posts = posts[:10]
            total_posts = len(posts)
            avg_views = round(sum(p.get("play_count", 0) for p in posts) / total_posts) if total_posts else 0
            now_ts = int(time.time())
            zero_view_streak = 0
            for p in posts:
                ct = int(p.get("create_time") or 0)
                # Ignorar videos recién subidos (<15 min) al calcular racha de 0 vistas
                if ct > 0 and (now_ts - ct) < 900 and p.get("play_count", 0) == 0:
                    continue
                if p.get("play_count", 0) == 0:
                    zero_view_streak += 1
                else:
                    break
            fyp_blocked_count = sum(1 for p in posts if not p.get("fyp_eligible", True))
            checked_at = time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime())
            return {
                "ok": True,
                "engine": "zendriver",
                "handle": handle,
                "checked_at": checked_at,
                "total_inspected": total_posts,
                "total_posts": total_posts,
                "avg_views": avg_views,
                "zero_view_streak": zero_view_streak,
                "fyp_checked": total_posts,
                "fyp_blocked_count": fyp_blocked_count,
                "posts": posts,
            }
        except Exception as exc:
            return {"ok": False, "code": "inspect_exception", "error": str(exc)[:500]}


def inspect_studio_posts(cookies_path: str, handle: str = "") -> dict:
    """Inspecciona los últimos posts en TikTok Studio vía Zendriver CDP Network."""
    try:
        return asyncio.run(_inspect_studio_posts_async(cookies_path=cookies_path, handle=handle))
    except Exception as exc:
        return {"ok": False, "code": "browser_error", "error": str(exc)[:500]}


def _install_sigterm_handler():
    def _on_term(_signum, _frame):
        sys.exit(143)
    try:
        signal.signal(signal.SIGTERM, _on_term)
    except Exception:
        pass


def main():
    _install_sigterm_handler()
    parser = argparse.ArgumentParser(description="TikTok Studio Uploader (Zendriver Stealth)")
    parser.add_argument("--check", action="store_true")
    parser.add_argument("--inspect", action="store_true")
    parser.add_argument("--upload", action="store_true")
    parser.add_argument("--cookies", required=True)
    parser.add_argument("--handle", default="")
    parser.add_argument("--video", default="")
    parser.add_argument("--caption", default="")
    parser.add_argument("--visibility", default="public")
    parser.add_argument("--playlist", default="")
    parser.add_argument("--dry-run", action="store_true")
    args = parser.parse_args()

    if args.check:
        res = check_upload_session(cookies_path=args.cookies, handle=args.handle)
    elif args.inspect:
        res = inspect_studio_posts(cookies_path=args.cookies, handle=args.handle)
    elif args.upload:
        res = upload_video_to_tiktok(
            video_path=args.video,
            cookies_path=args.cookies,
            caption=args.caption,
            visibility=args.visibility,
            playlist=args.playlist,
            dry_run=args.dry_run,
            handle=args.handle,
        )
    else:
        res = {"ok": False, "error": "Indica --check, --inspect o --upload."}
    print(json.dumps(res, ensure_ascii=False))


if __name__ == "__main__":
    main()
