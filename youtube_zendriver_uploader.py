#!/usr/bin/env python3
"""
youtube_zendriver_uploader.py — Subida de Shorts/Videos a YouTube Studio vía Zendriver CDP (cero Playwright).

Usa `stealth_engine.open_stealth_browser` + cookies.json de Google/YouTube para:
  - Verificar sesión en studio.youtube.com (`--check`)
  - Subir MP4 vertical con título, descripción, audiencia "No es contenido creado para niños" y privacidad (`--upload`)
Sirve como respaldo automático en `youtube_publisher.py` cuando los tokens OAuth de Google Testing caducan a los 7 días.
"""

import argparse
import asyncio
import json
import re
import sys
import time
from pathlib import Path

ROOT_DIR = Path(__file__).resolve().parent
if str(ROOT_DIR) not in sys.path:
    sys.path.insert(0, str(ROOT_DIR))

from stealth_engine import open_stealth_browser

YT_STUDIO_URL = "https://studio.youtube.com/"
YT_AUTH_COOKIES = {"SID", "HSID", "SSID", "APISID", "SAPISID", "__Secure-1PSID", "__Secure-3PSID"}


def load_youtube_cookies(cookies_path: str) -> tuple[list[dict], bool]:
    p = Path(cookies_path)
    if not p.exists():
        raise FileNotFoundError(f"Cookies YouTube no encontradas: {p}")
    raw = json.loads(p.read_text(encoding="utf-8-sig"))
    items = raw.get("cookies", []) if isinstance(raw, dict) else (raw if isinstance(raw, list) else [])
    out = []
    has_auth = False
    for it in items:
        if not isinstance(it, dict):
            continue
        name = str(it.get("name") or "").strip()
        val = str(it.get("value") or "")
        dom = str(it.get("domain") or ".youtube.com").strip()
        if not name:
            continue
        if name in YT_AUTH_COOKIES and val:
            has_auth = True
        ck = {
            "name": name,
            "value": val,
            "domain": dom,
            "path": str(it.get("path") or "/"),
            "secure": bool(it.get("secure", True)),
            "httpOnly": bool(it.get("httpOnly", False)),
        }
        if it.get("sameSite"):
            ck["sameSite"] = it["sameSite"]
        exp = it.get("expires", it.get("expirationDate"))
        if exp:
            try:
                if float(exp) > 0:
                    ck["expires"] = float(exp)
            except Exception:
                pass
        out.append(ck)
    return out, has_auth


async def _find_file_input_node_id(tab) -> int | None:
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
            f = _walk(child)
            if f:
                return f
        for sr in (getattr(node, "shadow_roots", None) or []):
            f = _walk(sr)
            if f:
                return f
        return None

    return _walk(doc)


async def _check_async(cookies_path: str) -> dict:
    cookies, has_auth = load_youtube_cookies(cookies_path)
    if not has_auth:
        return {"ok": False, "authenticated": False, "error": "Cookies sin SID/SAPISID de Google/YouTube."}
    async with open_stealth_browser(cookies=cookies, headless=True, locale="es-ES") as (_b, tab):
        await tab.get(YT_STUDIO_URL)
        await asyncio.sleep(4.0)
        url = str(await tab.evaluate("window.location.href") or "")
        logged_in = "studio.youtube.com/channel/" in url or ("studio.youtube.com" in url and "accounts.google.com" not in url)
        return {
            "ok": logged_in,
            "authenticated": logged_in,
            "engine": "zendriver",
            "url": url,
            "error": "" if logged_in else "Sesión Google/YouTube Studio expirada.",
        }


async def _upload_async(cookies_path: str, video_path: str, title: str, description: str, privacy: str = "public") -> dict:
    from zendriver import cdp

    vpath = Path(video_path).resolve()
    if not vpath.is_file():
        return {"ok": False, "error": f"MP4 no encontrado: {vpath}"}

    cookies, has_auth = load_youtube_cookies(cookies_path)
    if not has_auth:
        return {"ok": False, "error": "Cookies sin SID/SAPISID de Google/YouTube."}

    clean_title = re.sub(r"\s+", " ", str(title or "Short Viral #Shorts")).strip()[:100]
    clean_desc = str(description or "").strip()[:4800]
    priv_upper = {"public": "PUBLIC", "unlisted": "UNLISTED", "private": "PRIVATE"}.get(str(privacy or "public").lower(), "PUBLIC")

    async with open_stealth_browser(cookies=cookies, headless=True, locale="es-ES") as (_b, tab):
        await tab.get(YT_STUDIO_URL)
        deadline = time.monotonic() + 25.0
        studio_ready = False
        while time.monotonic() < deadline:
            url = str(await tab.evaluate("window.location.href") or "")
            if "accounts.google.com" in url:
                return {"ok": False, "code": "auth_expired", "error": "Sesión Google/YouTube expirada."}
            ready = await tab.evaluate("Boolean(document.querySelector('#create-icon, ytcp-button#create-icon, #upload-icon'))")
            if ready:
                studio_ready = True
                break
            await asyncio.sleep(0.8)
        if not studio_ready:
            return {"ok": False, "code": "studio_timeout", "error": "YouTube Studio no cargó el botón de subida en 25s."}

        # Abrir diálogo de Subir videos
        await tab.evaluate("""(() => {
            const up = document.querySelector('#upload-icon');
            if (up) { up.click(); return true; }
            const cr = document.querySelector('#create-icon, ytcp-button#create-icon');
            if (cr) { cr.click(); return true; }
            return false;
        })()""")
        await asyncio.sleep(1.0)
        await tab.evaluate("""(() => {
            for (const it of document.querySelectorAll('tp-yt-paper-item, ytcp-text-menu tp-yt-paper-item')) {
                const t = (it.innerText || '').toLowerCase();
                if (t.includes('subir') || t.includes('upload')) { it.click(); return true; }
            }
            return false;
        })()""")

        file_nid = None
        for _ in range(15):
            file_nid = await _find_file_input_node_id(tab)
            if file_nid:
                break
            await asyncio.sleep(0.6)
        if not file_nid:
            return {"ok": False, "code": "input_missing", "error": "No apareció el cargador de video en YouTube Studio."}

        await tab.send(cdp.dom.set_file_input_files(files=[str(vpath)], node_id=file_nid))

        # Esperar editor de título
        has_title = False
        for _ in range(35):
            has_title = bool(await tab.evaluate("Boolean(document.querySelector('#textbox[aria-label], ytcp-social-suggestions-textbox #textbox'))"))
            if has_title:
                break
            await asyncio.sleep(0.8)
        if not has_title:
            return {"ok": False, "code": "editor_timeout", "error": "No apareció el editor de detalles tras cargar el MP4 en YouTube Studio."}

        # Rellenar título y descripción
        await tab.evaluate(f"""(() => {{
            const boxes = Array.from(document.querySelectorAll('ytcp-social-suggestions-textbox #textbox'));
            if (boxes[0]) {{
                boxes[0].focus();
                document.execCommand('selectAll', false, null);
                document.execCommand('insertText', false, {json.dumps(clean_title)});
            }}
            if (boxes[1] && {json.dumps(bool(clean_desc))}) {{
                boxes[1].focus();
                document.execCommand('selectAll', false, null);
                document.execCommand('insertText', false, {json.dumps(clean_desc)});
            }}
            const notKids = document.querySelector('tp-yt-paper-radio-button[name="VIDEO_MADE_FOR_KIDS_NOT_MFK"]');
            if (notKids) notKids.click();
            return true;
        }})()""")
        await asyncio.sleep(0.8)

        # Avanzar pasos Siguiente -> Siguiente -> Siguiente -> Visibilidad -> Publicar
        for _ in range(3):
            await tab.evaluate("document.querySelector('#next-button')?.click()")
            await asyncio.sleep(1.0)

        await tab.evaluate(f"""(() => {{
            const rad = document.querySelector('tp-yt-paper-radio-button[name="{priv_upper}"]');
            if (rad) rad.click();
            return true;
        }})()""")
        await asyncio.sleep(0.8)

        # Capturar enlace del video antes de pulsar Publicar
        vid_id = ""
        raw_link = str(await tab.evaluate("""(() => {
            const a = document.querySelector('a.style-scope.ytcp-video-info, a[href*="youtu.be/"], a[href*="/shorts/"]');
            return a ? (a.href || a.textContent || '') : '';
        })()""") or "")
        m = re.search(r"(?:youtu\.be/|/shorts/|v=)([A-Za-z0-9_-]{11})", raw_link)
        if m:
            vid_id = m.group(1)

        clicked_done = bool(await tab.evaluate("""(() => {
            const btn = document.querySelector('#done-button');
            if (!btn || btn.disabled || btn.getAttribute('aria-disabled') === 'true') return false;
            btn.click();
            return true;
        })()"""))
        if not clicked_done:
            return {"ok": False, "code": "done_button_unavailable", "error": "El botón Publicar (#done-button) no estuvo disponible en YouTube Studio."}
        await asyncio.sleep(4.0)

        return {
            "ok": True,
            "engine": "zendriver",
            "video_id": vid_id or f"zd_{int(time.time())}",
            "title": clean_title,
            "privacy": privacy,
        }


def main():
    parser = argparse.ArgumentParser(description="YouTube Studio Uploader vía Zendriver Stealth")
    parser.add_argument("--check", action="store_true")
    parser.add_argument("--upload", action="store_true")
    parser.add_argument("--cookies", required=True)
    parser.add_argument("--video", default="")
    parser.add_argument("--title", default="")
    parser.add_argument("--description", default="")
    parser.add_argument("--privacy", default="public")
    args = parser.parse_args()

    try:
        if args.check:
            res = asyncio.run(_check_async(args.cookies))
        elif args.upload:
            res = asyncio.run(_upload_async(args.cookies, args.video, args.title, args.description, args.privacy))
        else:
            res = {"ok": False, "error": "Indica --check o --upload."}
    except Exception as exc:
        res = {"ok": False, "code": "exception", "error": str(exc)[:400]}
    print(json.dumps(res, ensure_ascii=False))


if __name__ == "__main__":
    main()
