#!/usr/bin/env python3
"""
stealth_engine.py — Motor Anti-Detect Universal para Projecto 9x (Capa 1: curl_cffi + Capa 2: Zendriver CDP).

Reemplaza a Playwright estándar en todo el proyecto (TikTok, YouTube, Dailymotion, Facebook,
Instagram, X y scraping general):
  - Capa 1 (HTTP rápido, ~15 MB RAM): curl_cffi con TLS/JA4 impersonate="chrome".
  - Capa 2 (Navegador stealth, ~120-200 MB RAM): Zendriver (CDP directo sobre Chrome/Chromium,
    sin WebDriver ni fugas Runtime.enable de Playwright).
"""

import asyncio
import glob
import os
import shutil
import tempfile
from contextlib import asynccontextmanager
from pathlib import Path
from typing import Any, Optional


# ─────────────────────────────────────────────────────────────────────────────
# CAPA 1 — HTTP ANTI-DETECT (curl_cffi, TLS/JA4 Chrome real)
# ─────────────────────────────────────────────────────────────────────────────

def http_session(impersonate: str = "chrome", timeout: int = 25, headers: Optional[dict] = None):
    """Devuelve una sesión curl_cffi con fingerprint TLS/JA4 de Chrome real."""
    from curl_cffi import requests as cffi_requests
    sess = cffi_requests.Session(impersonate=impersonate, timeout=timeout)
    if headers:
        sess.headers.update(headers)
    return sess


def http_get(url: str, *, params: Optional[dict] = None, headers: Optional[dict] = None,
             cookies: Optional[dict] = None, timeout: int = 25, impersonate: str = "chrome"):
    from curl_cffi import requests as cffi_requests
    return cffi_requests.get(
        url,
        params=params,
        headers=headers,
        cookies=cookies,
        timeout=timeout,
        impersonate=impersonate,
    )


def http_post(url: str, *, data: Any = None, json_body: Any = None, headers: Optional[dict] = None,
              cookies: Optional[dict] = None, timeout: int = 25, impersonate: str = "chrome"):
    from curl_cffi import requests as cffi_requests
    return cffi_requests.post(
        url,
        data=data,
        json=json_body,
        headers=headers,
        cookies=cookies,
        timeout=timeout,
        impersonate=impersonate,
    )


# ─────────────────────────────────────────────────────────────────────────────
# CAPA 2 — NAVEGADOR STEALTH (Zendriver CDP directo, cero Playwright)
# ─────────────────────────────────────────────────────────────────────────────

DEFAULT_CHROME_BIN = "/home/hades/.cache/ms-playwright/chromium-1255/chrome-linux64/chrome"
DEFAULT_FFMPEG_BIN = "/usr/bin/ffmpeg"
DEFAULT_FFPROBE_BIN = "/usr/bin/ffprobe"


def resolve_toolchain_bin(name: str, env_var: str, candidates: tuple[str, ...]) -> str:
    """Resuelve un binario de forma determinista con override explícito por variable de entorno."""
    env_bin = os.environ.get(env_var, "").strip()
    if env_bin:
        p = Path(env_bin)
        if p.is_file() and os.access(p, os.X_OK):
            return str(p)
        raise FileNotFoundError(
            f"Binario '{name}' configurado en {env_var} no existe o no es ejecutable: {env_bin}"
        )

    for candidate in candidates:
        p = Path(candidate)
        if p.is_file() and os.access(p, os.X_OK):
            return str(p)

    found = shutil.which(name)
    if found:
        return found
    raise FileNotFoundError(
        f"Binario requerido '{name}' no encontrado (override: {env_var}; rutas: {', '.join(candidates)})"
    )


def find_chrome_binary() -> str:
    """Encuentra el mejor binario Chrome/Chromium instalado en HADES sin depender del PATH ambiental."""
    env_bin = os.environ.get("P9X_CHROME_BIN", "").strip()
    if env_bin:
        p = Path(env_bin)
        if p.is_file() and os.access(p, os.X_OK):
            return str(p)
        raise FileNotFoundError(
            f"Binario Chrome configurado en P9X_CHROME_BIN no existe o no es ejecutable: {env_bin}"
        )

    if Path(DEFAULT_CHROME_BIN).is_file() and os.access(DEFAULT_CHROME_BIN, os.X_OK):
        return DEFAULT_CHROME_BIN

    for abs_path in (
        "/usr/bin/google-chrome-stable",
        "/usr/bin/google-chrome",
        "/usr/bin/chromium",
        "/usr/bin/chromium-browser",
        "/opt/google/chrome/chrome",
    ):
        if Path(abs_path).is_file() and os.access(abs_path, os.X_OK):
            return abs_path

    for name in ("google-chrome-stable", "google-chrome", "chromium", "chromium-browser"):
        found = shutil.which(name)
        if found:
            return found

    search_globs = [
        "/home/hades/.cache/ms-playwright/chromium-*/chrome-linux64/chrome",
        "/home/hades/.cache/ms-playwright/chromium-*/chrome-linux/chrome",
        "/root/.cache/ms-playwright/chromium-*/chrome-linux64/chrome",
    ]
    for pattern in search_globs:
        matches = sorted(glob.glob(pattern))
        if matches:
            return matches[-1]
    return ""


def _map_same_site_cdp(raw: Any):
    from zendriver import cdp
    key = str(raw or "").strip().lower()
    if key == "strict":
        return cdp.network.CookieSameSite.STRICT
    if key == "lax":
        return cdp.network.CookieSameSite.LAX
    if key in ("none", "no_restriction"):
        return cdp.network.CookieSameSite.NONE
    return None


async def inject_cookies(tab, cookies: list[dict]) -> int:
    """Inyecta cookies en formato estándar directamente vía CDP Network.setCookies."""
    from zendriver import cdp
    if not cookies:
        return 0
    await tab.send(cdp.network.enable())
    params = []
    for ck in cookies:
        if not isinstance(ck, dict):
            continue
        name = str(ck.get("name") or "").strip()
        value = str(ck.get("value") or "")
        domain = str(ck.get("domain") or "").strip()
        if not name or not domain:
            continue
        kwargs: dict[str, Any] = {
            "name": name,
            "value": value,
            "domain": domain,
            "path": str(ck.get("path") or "/"),
            "secure": bool(ck.get("secure", True)),
            "http_only": bool(ck.get("httpOnly", ck.get("http_only", False))),
        }
        ss = _map_same_site_cdp(ck.get("sameSite", ck.get("same_site")))
        if ss is not None:
            kwargs["same_site"] = ss
        exp = ck.get("expires", ck.get("expirationDate"))
        if exp is not None:
            try:
                exp_f = float(exp)
                if exp_f > 0:
                    kwargs["expires"] = cdp.network.TimeSinceEpoch(exp_f)
            except Exception:
                pass
        params.append(cdp.network.CookieParam(**kwargs))

    if not params:
        return 0
    await tab.send(cdp.network.set_cookies(cookies=params))
    return len(params)


@asynccontextmanager
async def open_stealth_browser(
    *,
    cookies: Optional[list[dict]] = None,
    headless: bool = True,
    timezone_id: str = "America/Santo_Domingo",
    locale: str = "es-DO",
    width: int = 1366,
    height: int = 900,
    extra_args: Optional[list[str]] = None,
):
    """Context manager async que abre una sesión Zendriver aislada y limpia todo al salir."""
    import zendriver as zd
    from zendriver import cdp

    chrome_bin = find_chrome_binary()
    if not chrome_bin:
        raise RuntimeError("No se encontró binario Chrome/Chromium para Zendriver.")

    profile_dir = tempfile.mkdtemp(prefix="p9x_zd_")
    args = [
        "--disable-dev-shm-usage",
        "--disable-gpu",
        f"--window-size={width},{height}",
        f"--lang={locale}",
        "--disable-notifications",
        "--no-first-run",
        "--no-default-browser-check",
    ]
    if extra_args:
        args.extend(extra_args)

    browser = None
    try:
        browser = await zd.start(
            headless=headless,
            sandbox=False,
            browser_executable_path=chrome_bin,
            user_data_dir=profile_dir,
            browser_args=args,
        )
        tab = browser.main_tab
        try:
            await tab.send(cdp.emulation.set_device_metrics_override(
                width=width,
                height=height,
                device_scale_factor=1.0,
                mobile=False,
            ))
        except Exception:
            pass
        if timezone_id:
            try:
                await tab.send(cdp.emulation.set_timezone_override(timezone_id=timezone_id))
            except Exception:
                pass
        if locale:
            try:
                await tab.send(cdp.emulation.set_locale_override(locale=locale))
            except Exception:
                pass
        if cookies:
            await inject_cookies(tab, cookies)
        yield browser, tab
    finally:
        if browser is not None:
            try:
                await asyncio.wait_for(browser.stop(), timeout=8.0)
            except Exception:
                pass
        shutil.rmtree(profile_dir, ignore_errors=True)
