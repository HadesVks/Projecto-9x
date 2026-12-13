"""Headless Streamlabs TikTok API client for Projecto 9x.

Implements PKCE OAuth exchange and TikTok RTMP start/end/info calls inside the
p9x-vpn namespace without requiring RapidAPI signatures or SEI proxy injection.
"""

from __future__ import annotations

import base64
import hashlib
import json
import os
import random
import re
from pathlib import Path
from urllib.parse import parse_qs, quote, urlparse

import requests

SLOBS_BASE_URL = "https://streamlabs.com"
SLOBS_LOGIN_URL = f"{SLOBS_BASE_URL}/slobs/login"
SLOBS_AUTH_DATA_URL = f"{SLOBS_BASE_URL}/api/v5/slobs/auth/data"
SLOBS_TIKTOK_INFO_URL = f"{SLOBS_BASE_URL}/api/v5/slobs/tiktok/info"
SLOBS_TIKTOK_START_URL = f"{SLOBS_BASE_URL}/api/v5/slobs/tiktok/stream/start"

AUTH_HEADERS = {
    "User-Agent": (
        "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 "
        "(KHTML, like Gecko) StreamlabsDesktop/1.20.4 Chrome/122.0.6261.156 "
        "Electron/29.3.1 Safari/537.36"
    ),
    "Accept": "*/*",
    "Accept-Language": "en-US",
    "Sec-Fetch-Site": "cross-site",
    "Sec-Fetch-Mode": "cors",
    "Sec-Fetch-Dest": "empty",
}

API_USER_AGENT = (
    "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 "
    "(KHTML, like Gecko) StreamlabsDesktop/1.17.0 Chrome/122.0.6261.156 "
    "Electron/29.3.1 Safari/537.36"
)


class StreamlabsApiError(RuntimeError):
    """Base error for Streamlabs TikTok API failures."""


class StreamlabsAuthError(StreamlabsApiError):
    """Raised when the Streamlabs Bearer token is missing, invalid or expired."""


class StreamlabsRateLimitError(StreamlabsApiError):
    """Raised when Streamlabs responds with HTTP 429."""


def generate_pkce_pair(port: int | None = None) -> dict:
    """Create a PKCE code_verifier, code_challenge and localhost redirect port."""
    verifier = os.urandom(64).hex()
    digest = hashlib.sha256(verifier.encode("utf-8")).digest()
    challenge = base64.urlsafe_b64encode(digest).decode("utf-8").rstrip("=")
    chosen_port = int(port) if port else random.randint(49152, 65535)
    return {
        "code_verifier": verifier,
        "code_challenge": challenge,
        "port": chosen_port,
        "auth_url": build_auth_url(challenge, chosen_port),
    }


def build_auth_url(code_challenge: str, port: int) -> str:
    """Build the Electron/SLOBS OAuth URL targeting TikTok login on Streamlabs."""
    return (
        f"{SLOBS_LOGIN_URL}?skip_splash=true&external=electron&tiktok"
        f"&force_verify&origin=slobs&port={int(port)}"
        f"&code_challenge={quote(str(code_challenge), safe='')}&code_flow=true"
    )


def extract_code_from_input(raw_input: str) -> str:
    """Extract the OAuth authorization code from a pasted callback URL or raw code."""
    text = str(raw_input or "").strip()
    if not text:
        raise StreamlabsApiError("Pega la URL de redirección (?code=...) o el código OAuth de Streamlabs.")

    if text.startswith(("http://", "https://")) or "?" in text or "code=" in text:
        if not text.startswith(("http://", "https://")) and text.startswith("?"):
            query_part = text[1:]
        elif not text.startswith(("http://", "https://")) and "code=" in text:
            query_part = text.lstrip("?")
        else:
            query_part = urlparse(text).query
        qs = parse_qs(query_part)
        err = (qs.get("error") or [""])[0].strip()
        if err:
            raise StreamlabsApiError(f"Streamlabs devolvió error OAuth: {err}")
        success_val = (qs.get("success") or [""])[0].strip().lower()
        if success_val == "false":
            raise StreamlabsApiError("El inicio de sesión en Streamlabs no se completó (success=false).")
        code = (qs.get("code") or [""])[0].strip()
        if not code:
            raise StreamlabsApiError("La URL pegada no contiene el parámetro 'code='.")
        return code

    return text


def exchange_code_for_token(code_or_url: str, code_verifier: str, timeout: int = 20) -> str:
    """Exchange a Streamlabs PKCE authorization code for an oauth_token."""
    code = extract_code_from_input(code_or_url)
    verifier = str(code_verifier or "").strip()
    if not verifier:
        raise StreamlabsApiError("Falta code_verifier para canjear el código OAuth.")

    try:
        resp = requests.get(
            SLOBS_AUTH_DATA_URL,
            headers=AUTH_HEADERS,
            params={"code_verifier": verifier, "code": code},
            timeout=timeout,
        )
    except requests.RequestException as exc:
        raise StreamlabsApiError(f"Error de red al canjear código en Streamlabs: {exc}") from exc

    if resp.status_code >= 400:
        raise StreamlabsApiError(
            f"Error al canjear código en Streamlabs (HTTP {resp.status_code}): {resp.text[:200]}"
        )

    try:
        payload = resp.json()
    except ValueError as exc:
        raise StreamlabsApiError("Streamlabs devolvió una respuesta no JSON al canjear el código.") from exc

    if not payload.get("success"):
        raise StreamlabsApiError(f"Canje OAuth rechazado por Streamlabs: {json.dumps(payload)[:200]}")

    oauth_token = str(((payload.get("data") or {}).get("oauth_token")) or "").strip()
    if not oauth_token:
        raise StreamlabsApiError("Streamlabs no devolvió oauth_token en la respuesta.")
    return oauth_token


def load_token_from_file(token_file: str | Path) -> str:
    """Load the Streamlabs Bearer token stored in an account JSON file."""
    path = Path(token_file)
    if not path.exists():
        raise StreamlabsAuthError(f"No existe el archivo de token Streamlabs: {path}")
    data = json.loads(path.read_text(encoding="utf-8"))
    if isinstance(data, str):
        token = data.strip()
    elif isinstance(data, dict):
        token = str(data.get("oauth_token") or data.get("token") or "").strip()
    else:
        token = ""
    if not token:
        raise StreamlabsAuthError("El archivo de Streamlabs no contiene un oauth_token válido.")
    return token


def _extract_stream_id(payload: dict, stream_key: str) -> str:
    explicit = str(payload.get("id") or "").strip()
    if explicit:
        return explicit
    match = re.search(r"stream-(\d+)", str(stream_key or ""))
    if match:
        return match.group(1)
    head = str(stream_key or "").split("?", 1)[0].strip()
    return head


def _build_rtmp_target(rtmp_base: str, stream_key: str) -> str:
    base = str(rtmp_base or "").strip()
    key = str(stream_key or "").strip()
    if not base:
        return key
    if not key:
        return base
    return f"{base.rstrip('/')}/{key.lstrip('/')}"


def _format_status_text(can_be_live: bool, app_status: str) -> str:
    st = str(app_status or "unknown").strip()
    if can_be_live:
        return f"Ready (Streamlabs • {st})" if st else "Ready (Streamlabs)"
    if st:
        return f"Sin permiso Streamlabs LIVE ({st})"
    return "Sin permiso Streamlabs LIVE"


class StreamlabsClient:
    """Thin client wrapping Streamlabs' TikTok Go-Live REST endpoints."""

    def __init__(self, token: str, timeout: int = 20, session: requests.Session | None = None):
        clean_token = str(token or "").strip()
        if clean_token.lower().startswith("bearer "):
            clean_token = clean_token[7:].strip()
        if not clean_token:
            raise StreamlabsAuthError("Falta el token de Streamlabs.")
        self.token = clean_token
        self.timeout = timeout
        self.session = session or requests.Session()

    def _headers(self, extra: dict | None = None) -> dict:
        hdrs = {
            "Authorization": f"Bearer {self.token}",
            "User-Agent": API_USER_AGENT,
            "Accept": "application/json",
        }
        if extra:
            hdrs.update(extra)
        return hdrs

    def _decode_json_response(self, resp: requests.Response, action: str) -> dict:
        if resp.status_code in (401, 403):
            raise StreamlabsAuthError(f"Token de Streamlabs inválido o expirado ({action}, HTTP {resp.status_code}).")
        if resp.status_code == 429:
            raise StreamlabsRateLimitError(f"Streamlabs limitó peticiones temporalmente ({action}, HTTP 429).")
        try:
            payload = resp.json()
        except ValueError:
            if resp.status_code >= 400:
                raise StreamlabsApiError(f"{action}: HTTP {resp.status_code} ({resp.text[:200]})")
            raise StreamlabsApiError(f"{action}: respuesta no JSON de Streamlabs")
        if resp.status_code >= 400:
            msg = ""
            if isinstance(payload, dict):
                msg = str(payload.get("message") or payload.get("error") or payload.get("msg") or "")
            raise StreamlabsApiError(f"{action}: HTTP {resp.status_code} {msg}".strip())
        if not isinstance(payload, dict):
            raise StreamlabsApiError(f"{action}: formato inesperado de Streamlabs")
        return payload

    def get_info(self, category: str | None = None) -> dict:
        """Query /api/v5/slobs/tiktok/info and optionally filter game categories."""
        params = {}
        if category is not None and str(category).strip():
            # Streamlabs API returns HTTP 500 when category query exceeds 25 chars.
            params["category"] = str(category).strip()[:25]
        try:
            resp = self.session.get(
                SLOBS_TIKTOK_INFO_URL,
                headers=self._headers(),
                params=params or None,
                timeout=self.timeout,
            )
        except requests.RequestException as exc:
            raise StreamlabsApiError(f"Error de red consultando info de Streamlabs: {exc}") from exc
        return self._decode_json_response(resp, "tiktok/info")

    def search_categories(self, query: str = "") -> list[dict]:
        """Return matching Streamlabs TikTok game categories plus 'Other' fallback."""
        info = self.get_info(category=query)
        raw_cats = info.get("categories") or []
        results = []
        seen_ids = set()
        for item in raw_cats:
            if not isinstance(item, dict):
                continue
            full_name = str(item.get("full_name") or item.get("name") or "").strip()
            mask_id = str(item.get("game_mask_id") or "").strip()
            if not full_name:
                continue
            seen_ids.add(mask_id)
            results.append({"full_name": full_name, "game_mask_id": mask_id})
        if "" not in seen_ids:
            results.append({"full_name": "Other", "game_mask_id": ""})
        return results

    def verify_account(self) -> dict:
        """Verify token validity, TikTok username, and Streamlabs LIVE eligibility."""
        info = self.get_info()
        user = info.get("user") or {}
        app_status_obj = info.get("application_status") or {}
        username = str(user.get("username") or user.get("display_name") or "").strip()
        app_status = str(app_status_obj.get("status") or "unknown").strip()
        can_be_live = bool(info.get("can_be_live", False))
        raw_cats = info.get("categories") or []
        categories = [
            {
                "full_name": str(c.get("full_name") or "").strip(),
                "game_mask_id": str(c.get("game_mask_id") or "").strip(),
            }
            for c in raw_cats[:25]
            if isinstance(c, dict) and c.get("full_name")
        ]
        if not any(c["game_mask_id"] == "" for c in categories):
            categories.append({"full_name": "Other", "game_mask_id": ""})
        return {
            "valid": True,
            "username": username or None,
            "can_be_live": can_be_live,
            "can_stream": can_be_live,
            "application_status": app_status,
            "status_text": _format_status_text(can_be_live, app_status),
            "categories": categories,
        }

    def start_stream(self, title: str, category: str = "", audience_type: str = "0") -> dict:
        """Request a TikTok RTMP URL and stream key through Streamlabs."""
        clean_title = str(title or "").strip() or "Live Stream"
        clean_audience = "1" if str(audience_type or "0").strip() in ("1", "true", "True") else "0"
        files = {
            "title": (None, clean_title),
            "device_platform": (None, "win32"),
            "category": (None, str(category or "").strip()),
            "audience_type": (None, clean_audience),
        }
        try:
            resp = self.session.post(
                SLOBS_TIKTOK_START_URL,
                headers=self._headers(),
                files=files,
                timeout=self.timeout,
            )
        except requests.RequestException as exc:
            raise StreamlabsApiError(f"Error de red iniciando directo en Streamlabs: {exc}") from exc

        payload = self._decode_json_response(resp, "stream/start")
        rtmp = str(payload.get("rtmp") or "").strip()
        key = str(payload.get("key") or "").strip()
        if not rtmp or not key:
            msg = str(payload.get("message") or payload.get("error") or "Streamlabs no devolvió rtmp/key.")
            raise StreamlabsApiError(msg)

        stream_id = _extract_stream_id(payload, key)
        stream_url = _build_rtmp_target(rtmp, key)
        return {
            "stream_id": stream_id,
            "rtmp": rtmp,
            "key": key,
            "stream_url": stream_url,
            "raw": payload,
        }

    def end_stream(self, stream_id: str) -> dict:
        """Close an active Streamlabs-created TikTok broadcast."""
        sid = str(stream_id or "").strip()
        if not sid:
            return {"success": False, "error": "stream_id vacío"}
        url = f"{SLOBS_BASE_URL}/api/v5/slobs/tiktok/stream/{quote(sid, safe='')}/end"
        try:
            resp = self.session.post(
                url,
                headers=self._headers(),
                timeout=self.timeout,
            )
        except requests.RequestException as exc:
            raise StreamlabsApiError(f"Error de red cerrando directo en Streamlabs: {exc}") from exc

        payload = self._decode_json_response(resp, "stream/end")
        return {
            "success": bool(payload.get("success", False)),
            "raw": payload,
        }
