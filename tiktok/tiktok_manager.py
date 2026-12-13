#!/usr/bin/env python3
"""
tiktok_manager.py — Gestor Headless Multi-Cuenta y Multi-Puerto de TikTok Live (Proxy SEI)
Ecosistema: Projecto 9x (/home/hades/Proyectos/Projecto-9x)
"""
import os
import sys
import json
import time
import argparse
import subprocess
import signal
from pathlib import Path

BASE_DIR = Path(__file__).resolve().parent
PROJECT_ROOT = BASE_DIR.parent
LIBS_SUBDIR = BASE_DIR / "Libs"

if str(BASE_DIR) not in sys.path:
    sys.path.insert(0, str(BASE_DIR))
if str(LIBS_SUBDIR) not in sys.path:
    sys.path.insert(0, str(LIBS_SUBDIR))

ENV_FILE = BASE_DIR / ".env"
if ENV_FILE.exists():
    with open(ENV_FILE, "r", encoding="utf-8") as f:
        for line in f:
            line = line.strip()
            if line and not line.startswith("#") and "=" in line:
                k, v = line.split("=", 1)
                os.environ[k.strip()] = v.strip()

DEFAULT_COOKIES_PATH = BASE_DIR / "cookies" / "tiktok_cookies.json"
QUEUE_ROOT = BASE_DIR / "queue"
LOGS_ROOT = BASE_DIR / "logs"

QUEUE_ROOT.mkdir(parents=True, exist_ok=True)
LOGS_ROOT.mkdir(parents=True, exist_ok=True)

PYTHON_BIN = PROJECT_ROOT / "venv" / "bin" / "python3"
if not PYTHON_BIN.exists():
    PYTHON_BIN = Path(sys.executable)


def _safe_id(session_id: str) -> str:
    cleaned = "".join(c for c in (session_id or "default") if c.isalnum() or c in ("-", "_"))
    return cleaned or "default"


def _paths_for(session_id: str):
    sid = _safe_id(session_id)
    sdir = QUEUE_ROOT / sid
    sdir.mkdir(parents=True, exist_ok=True)
    return {
        "session_file": sdir / "tiktok_live_session.json",
        "proxy_pid": sdir / "tiktok_proxy.pid",
        "heartbeat_pid": sdir / "tiktok_heartbeat.pid",
        "proxy_log": LOGS_ROOT / f"{sid}_proxy.log",
        "heartbeat_log": LOGS_ROOT / f"{sid}_heartbeat.log",
    }


def get_stream_client(cookies_path=None):
    from tiktok_headless import Stream
    cpath = Path(cookies_path) if cookies_path else DEFAULT_COOKIES_PATH
    if not cpath.exists():
        raise FileNotFoundError(f"No se encontró el archivo de cookies en: {cpath}")
    return Stream(cookies_path=str(cpath))


def _load_cookies_dict_for_profile(cookies_path) -> dict:
    if not cookies_path:
        return {}
    try:
        p = Path(cookies_path)
        if not p.exists():
            return {}
        raw = json.loads(p.read_text(encoding="utf-8"))
        out = {}
        if isinstance(raw, list):
            for c in raw:
                if isinstance(c, dict) and c.get("name") and c.get("value") is not None:
                    out[str(c["name"])] = str(c["value"])
        elif isinstance(raw, dict):
            for k, v in raw.items():
                if v is not None:
                    out[str(k)] = str(v)
        return out
    except Exception:
        return {}


def fetch_public_profile_stats(handle: str, cookies_path=None):
    """Consulta métricas de perfil (seguidores, likes, videos) de un @usuario de TikTok sin gastar RapidAPI."""
    import re
    clean = str(handle or "").strip().lstrip("@").split("/")[0].split("?")[0]
    if not clean or "@" in clean or not re.match(r"^[a-zA-Z0-9._-]{2,64}$", clean):
        return None
    cookies_dict = _load_cookies_dict_for_profile(cookies_path)
    headers = {
        "Accept": "text/html,application/xhtml+xml,application/xml;q=0.9,*/*;q=0.8",
        "Accept-Language": "en-US,en;q=0.9",
        "Referer": "https://www.tiktok.com/",
    }
    try:
        from curl_cffi import requests as cffi_requests
        attempts = [
            ("chrome124", None),
            ("chrome131", None),
        ]
        if cookies_dict:
            attempts.append(("chrome124", cookies_dict))
        for imp, attempt_cookies in attempts:
            try:
                resp = cffi_requests.get(
                    f"https://www.tiktok.com/@{clean}",
                    impersonate=imp,
                    cookies=attempt_cookies or None,
                    headers=headers,
                    timeout=12,
                )
                if resp.status_code == 200 and resp.text:
                    html = resp.text
                    m_f = re.search(r'"followerCount"\s*:\s*(\d+)', html)
                    if not m_f:
                        continue
                    out = {"followers_count": int(m_f.group(1))}
                    m_fg = re.search(r'"followingCount"\s*:\s*(\d+)', html)
                    if m_fg:
                        out["following_count"] = int(m_fg.group(1))
                    m_h = re.search(r'"heartCount"\s*:\s*(\d+)', html) or re.search(r'"heart"\s*:\s*(\d+)', html)
                    if m_h:
                        out["likes_count"] = int(m_h.group(1))
                    m_v = re.search(r'"videoCount"\s*:\s*(\d+)', html)
                    if m_v:
                        out["videos_count"] = int(m_v.group(1))
                    return out
            except Exception:
                continue
    except Exception:
        pass
    return None


def fetch_public_followers_count(handle: str, cookies_path=None):
    """Consulta el conteo de seguidores de un @usuario de TikTok sin RapidAPI."""
    stats = fetch_public_profile_stats(handle, cookies_path=cookies_path)
    return stats["followers_count"] if stats else None


def verify_session(cookies_path=None, handle=None, auth_mode="cookies", token_file=None):
    """Verifica credenciales (cookies LIVE Studio o Streamlabs API) y permisos de transmisión."""
    mode = (auth_mode or ("streamlabs" if token_file and not cookies_path else "cookies")).strip().lower()
    if mode == "streamlabs":
        try:
            from streamlabs_client import StreamlabsClient, load_token_from_file

            if not token_file:
                return {
                    "valid": False,
                    "authenticated": False,
                    "auth_mode": "streamlabs",
                    "can_stream": False,
                    "status_text": "Falta el archivo de token Streamlabs",
                    "error": "No se especificó token_file de Streamlabs.",
                }
            token = load_token_from_file(token_file)
            info = StreamlabsClient(token).verify_account()
            username = (info.get("username") or (handle or "")).strip().lstrip("@")
            followers_count = fetch_public_followers_count(username) if username else None
            return {
                "valid": bool(info.get("valid", True)),
                "authenticated": True,
                "auth_mode": "streamlabs",
                "can_stream": bool(info.get("can_stream", False)),
                "status_text": info.get("status_text") or "",
                "application_status": info.get("application_status") or "unknown",
                "account": username,
                "categories": info.get("categories") or [],
                **({"followers_count": followers_count} if followers_count is not None else {}),
            }
        except Exception as e:
            return {
                "valid": False,
                "authenticated": False,
                "auth_mode": "streamlabs",
                "can_stream": False,
                "status_text": "Token Streamlabs inválido o sin conexión",
                "error": str(e),
            }

    try:
        if not cookies_path and handle:
            clean_h = str(handle).strip().lstrip("@")
            stats = fetch_public_profile_stats(clean_h)
            if not stats:
                return {
                    "valid": False,
                    "authenticated": False,
                    "can_stream": False,
                    "account": clean_h,
                    "status_text": "No se pudo leer el perfil público de TikTok",
                    "error": "No se encontró el conteo público de seguidores para @" + clean_h,
                }
            fcount = stats["followers_count"]
            return {
                "valid": True,
                "authenticated": False,
                "can_stream": False,
                "account": clean_h,
                **stats,
                "status_text": f"Perfil público verificado ({fcount} seguidores)",
            }

        with get_stream_client(cookies_path) as stream:
            dev_id, inst_id = _get_or_register_device_identity(cookies_path or DEFAULT_COOKIES_PATH, session=stream.s)
            # Skip dual-layout / threshold endpoints during account verification (-40% RapidAPI calls)
            info = stream.getAccountInfo(device_id=dev_id, install_id=inst_id, include_dual=False) or {}
        acct = info.get("account") or {}
        create_info = info.get("create_info") or {}
        username = acct.get("username") or acct.get("screen_name") or acct.get("email") or ""
        uid = str(acct.get("user_id_str") or acct.get("user_id") or "")
        follow_info = acct.get("follow_info") or create_info.get("follow_info") or {}
        raw_followers = (
            follow_info.get("follower_count")
            if isinstance(follow_info, dict) and follow_info.get("follower_count") is not None
            else acct.get("followers_count", acct.get("follower_count"))
        )
        followers_count = None
        if raw_followers is not None:
            try:
                followers_count = int(raw_followers)
            except (ValueError, TypeError):
                followers_count = None
        if followers_count is None:
            lookup_handle = acct.get("username") or handle or ""
            if lookup_handle:
                followers_count = fetch_public_followers_count(lookup_handle)
        if not (username or uid):
            # Si passport falló por IDC pero Webcast confirmó permiso LIVE activo, no invalidar falsamente la sesión
            if bool(info.get("can_go_live", False)):
                fallback_user = str(handle or "").strip().lstrip("@")
                if followers_count is None and fallback_user:
                    followers_count = fetch_public_followers_count(fallback_user)
                return {
                    "valid": True,
                    "authenticated": True,
                    "can_stream": True,
                    "status_text": info.get("status", "Ready"),
                    "account": fallback_user,
                    "owner_user_id": "",
                    **({"followers_count": followers_count} if followers_count is not None else {}),
                }
            return {
                "valid": False,
                "authenticated": False,
                "can_stream": False,
                "status_text": "Sesión expirada o inválida",
                "error": "TikTok no reconoció la sesión (cookies expiradas, revocadas o sin login activo).",
            }
        return {
            "valid": True,
            "authenticated": True,
            "can_stream": bool(info.get("can_go_live", False)),
            "status_text": info.get("status", ""),
            "account": username,
            "owner_user_id": uid,
            **({"followers_count": followers_count} if followers_count is not None else {}),
        }
    except Exception as e:
        return {"valid": False, "authenticated": False, "can_stream": False, "error": str(e)}


def _get_or_create_device_id(cookies_path=None) -> str:
    """Persiste un device_id numérico estable por cuenta para alinear Webcast API y Proxy SEI."""
    import random
    if not cookies_path:
        return ""
    try:
        cpath = Path(cookies_path).resolve()
        ident_file = cpath.parent / "device_identity.json"
        if ident_file.exists():
            try:
                data = json.loads(ident_file.read_text(encoding="utf-8", errors="ignore"))
                val = str(data.get("device_id") or "").strip()
                if val.isdigit() and len(val) >= 15:
                    return val
            except Exception:
                pass
        dev_file = cpath.parent / "device_id.txt"
        if dev_file.exists():
            val = dev_file.read_text(encoding="utf-8", errors="ignore").strip()
            if val.isdigit() and len(val) >= 15:
                return val
        new_id = str(random.randint(7100000000000000000, 7499999999999999999))
        dev_file.write_text(new_id + "\n", encoding="utf-8")
        try:
            os.chmod(dev_file, 0o600)
        except OSError:
            pass
        return new_id
    except Exception:
        return ""


def _get_or_register_device_identity(cookies_path=None, session=None) -> tuple[str, str]:
    """Obtiene o registra un par oficial (device_id, install_id) de TikTok LIVE Studio por cuenta."""
    if not cookies_path:
        return "", ""
    try:
        cpath = Path(cookies_path).resolve()
        ident_file = cpath.parent / "device_identity.json"
        if ident_file.exists():
            try:
                data = json.loads(ident_file.read_text(encoding="utf-8", errors="ignore"))
                did = str(data.get("device_id") or "").strip()
                iid = str(data.get("install_id") or "").strip()
                if did.isdigit() and len(did) >= 15 and iid.isdigit() and len(iid) >= 15:
                    return did, iid
            except Exception:
                pass

        # Intentar registro oficial en /service/2/desktop/device_register/ (una sola vez por cuenta)
        # IMPORTANTE: usar sesión efímera (session=None) para no contaminar el jar de cookies autenticadas con install_id/ttreq
        try:
            from Libs.device_gen import register_desktop_device_identifiers
            did, iid = register_desktop_device_identifiers(session=None, timeout=15)
            if did and iid and did.isdigit() and iid.isdigit():
                payload = {
                    "device_id": did,
                    "install_id": iid,
                    "registered": True,
                    "created_at": time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime()),
                }
                tmp = ident_file.with_name(f".device_identity.{os.getpid()}.tmp")
                try:
                    tmp.write_text(json.dumps(payload, indent=2) + "\n", encoding="utf-8")
                    try:
                        os.chmod(tmp, 0o600)
                    except OSError:
                        pass
                    os.replace(tmp, ident_file)
                except Exception:
                    tmp.unlink(missing_ok=True)
                    raise
                return did, iid
        except Exception:
            pass

        # Respaldo local estable si el endpoint de registro no responde
        fallback_did = _get_or_create_device_id(cookies_path)
        return fallback_did, ""
    except Exception:
        return _get_or_create_device_id(cookies_path), ""


def start_sei_proxy(
    stream_url,
    session_id="default",
    listen_port=19350,
    listen_host="127.0.0.1",
    room_id="0",
    uid="",
    device_id="",
    fps=30,
    resolution="1080x1920",
):
    """
    Inicia el proxy SEI de TikTok en un puerto local dedicado escuchando en:
    rtmp://<listen_host>:<listen_port>/live/obs
    """
    paths = _paths_for(session_id)
    proxy_script = LIBS_SUBDIR / "ffmpeg_sei_proxy.py"
    host = str(listen_host or "127.0.0.1").strip() or "127.0.0.1"
    listen_url = f"rtmp://{host}:{int(listen_port)}/live/obs"
    cmd = [
        str(PYTHON_BIN),
        str(proxy_script),
        "--ffmpeg", "/usr/bin/ffmpeg",
        "--input-flv", "listen",
        "--listen-url", listen_url,
        "--output-url", stream_url,
        "--room-id", str(room_id),
        "--uid", str(uid),
        "--fps", str(int(fps)),
        "--resolution", str(resolution),
        "--timeout", "300",
        "--log", str(paths["proxy_log"]),
    ]
    if device_id:
        cmd.extend(["--device-id", str(device_id)])

    proc = subprocess.Popen(
        cmd,
        env=os.environ.copy(),
        stdout=subprocess.DEVNULL,
        stderr=subprocess.DEVNULL,
        preexec_fn=os.setsid,
    )

    paths["proxy_pid"].write_text(str(proc.pid), encoding="utf-8")
    return proc.pid, listen_url


def start_passthrough_proxy(
    stream_url,
    session_id="default",
    listen_port=19350,
    listen_host="127.0.0.1",
):
    """Puente RTMP ligero dentro de p9x-vpn sin inyección SEI ni llamadas a RapidAPI."""
    paths = _paths_for(session_id)
    host = str(listen_host or "127.0.0.1").strip() or "127.0.0.1"
    listen_url = f"rtmp://{host}:{int(listen_port)}/live/obs"
    cmd = [
        "/usr/bin/ffmpeg",
        "-hide_banner",
        "-loglevel", "info",
        "-stats_period", "5",
        "-rw_timeout", "15000000",
        "-listen", "1",
        "-timeout", "300",
        "-i", listen_url,
        "-map", "0:v:0",
        "-map", "0:a:0?",
        "-c", "copy",
        "-f", "flv",
        str(stream_url),
    ]

    log_fh = open(paths["proxy_log"], "a", encoding="utf-8")
    try:
        proc = subprocess.Popen(
            cmd,
            env=os.environ.copy(),
            stdout=log_fh,
            stderr=subprocess.STDOUT,
            preexec_fn=os.setsid,
        )
    finally:
        log_fh.close()

    paths["proxy_pid"].write_text(str(proc.pid), encoding="utf-8")
    return proc.pid, listen_url


def _is_pid_alive(pid: int) -> bool:
    stat_path = Path(f"/proc/{int(pid)}/stat")
    if not stat_path.exists():
        return False
    try:
        raw = stat_path.read_text(encoding="utf-8", errors="ignore")
        rparen = raw.rfind(")")
        if rparen != -1:
            state = raw[rparen + 2 :].split(" ", 1)[0]
            if state in ("Z", "X"):
                return False
    except Exception:
        pass
    try:
        os.kill(int(pid), 0)
        return True
    except OSError:
        return False


def _is_tcp_listening(port: int) -> bool:
    port_suffix = f":{int(port):04X}"
    for proc_file in (Path("/proc/net/tcp"), Path("/proc/net/tcp6")):
        if not proc_file.exists():
            continue
        try:
            lines = proc_file.read_text(encoding="utf-8", errors="ignore").splitlines()[1:]
        except Exception:
            continue
        for line in lines:
            parts = line.split()
            if len(parts) >= 4 and parts[3] == "0A" and parts[1].upper().endswith(port_suffix):
                return True
    return False


def _wait_for_proxy_listen(proxy_pid: int, listen_port: int, log_path: Path, timeout: float = 12.0):
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        if not _is_pid_alive(proxy_pid):
            tail = ""
            if log_path.exists():
                lines = [l.strip() for l in log_path.read_text(encoding="utf-8", errors="replace").splitlines() if l.strip()]
                tail = " | ".join(lines[-3:])
            raise RuntimeError(f"Proxy SEI se cerró al iniciar ({tail or 'sin detalle'}).")
        if _is_tcp_listening(listen_port):
            return
        time.sleep(0.1)
    raise RuntimeError(f"Proxy SEI no abrió el puerto RTMP {listen_port} en {timeout:.1f}s.")


def start_heartbeat_daemon(room_id, stream_id, session_id="default", cookies_path=None, device_id="", install_id=""):
    """Inicia el demonio de latidos periódicos aislado para una sala/cuenta."""
    paths = _paths_for(session_id)
    cmd = [
        str(PYTHON_BIN),
        str(Path(__file__).resolve()),
        "--daemon-heartbeat",
        "--room-id", str(room_id),
        "--stream-id", str(stream_id),
        "--session-id", _safe_id(session_id),
    ]
    if cookies_path:
        cmd.extend(["--cookies", str(cookies_path)])
    if device_id:
        cmd.extend(["--device-id", str(device_id)])
    if install_id:
        cmd.extend(["--install-id", str(install_id)])

    with open(paths["heartbeat_log"], "a", encoding="utf-8") as log_file:
        proc = subprocess.Popen(
            cmd,
            stdout=log_file,
            stderr=log_file,
            preexec_fn=os.setsid,
        )
    paths["heartbeat_pid"].write_text(str(proc.pid), encoding="utf-8")
    return proc.pid


DEFAULT_LIVE_GOAL_SUBGOALS = [
    {"id": 5655, "type": 1, "target": 50},
    {"id": 5487, "type": 1, "target": 15},
    {"id": 5879, "type": 1, "target": 5},
]


def _normalize_subgoals(raw_subgoals):
    if not isinstance(raw_subgoals, list) or not raw_subgoals:
        return [dict(x) for x in DEFAULT_LIVE_GOAL_SUBGOALS]
    cleaned = []
    # TikTok webcast/goal/commit/ rechaza >3 subgoals con status_code=10014
    for item in raw_subgoals[:3]:
        if not isinstance(item, dict):
            continue
        try:
            gid = int(item.get("id"))
            gtype = int(item.get("type", 1))
            gtarget = max(1, min(999999, int(item.get("target", 10))))
        except (TypeError, ValueError):
            continue
        if gid > 0:
            cleaned.append({"id": gid, "type": gtype, "target": gtarget})
    return cleaned or [dict(x) for x in DEFAULT_LIVE_GOAL_SUBGOALS]


def _atomic_write_json(target_file: Path, payload: dict, mode: int = 0o600):
    tmp = target_file.with_name(f"{target_file.stem}.{os.getpid()}.tmp")
    try:
        tmp.write_text(json.dumps(payload, indent=2, ensure_ascii=False), encoding="utf-8")
        try:
            os.chmod(tmp, mode)
        except OSError:
            pass
        os.replace(tmp, target_file)
    except Exception:
        tmp.unlink(missing_ok=True)
        raise


def _atomic_update_session_json(session_file: Path, updates: dict):
    try:
        cur = {}
        if session_file.exists():
            cur = json.loads(session_file.read_text(encoding="utf-8"))
        if not isinstance(cur, dict):
            cur = {}
        cur.update(updates)
        _atomic_write_json(session_file, cur, mode=0o600)
        return cur
    except Exception:
        return None


def apply_or_refresh_live_goal(
    stream,
    *,
    room_id=0,
    owner_user_id="",
    owner_sec_uid="",
    description="",
    subgoals=None,
    device_id="",
    install_id="",
    pin_index=0,
    cancel=False,
):
    """Activa (status=2 ONGOING), actualiza, fija (pin sub_goal_id) o cancela (status=4) el LIVE Goal nativo."""
    rid_str = str(room_id or getattr(stream, "roomId", "") or "0").strip()
    rid_int = int(rid_str) if rid_str.isdigit() else 0
    uid_str = str(owner_user_id or getattr(stream, "ownerUserId", "") or "").strip()
    sec_str = str(owner_sec_uid or getattr(stream, "ownerSecUid", "") or "").strip()

    existing_gid = None
    ongoing_obj = {}
    try:
        cur_g = stream.getLiveGoal(
            room_id=rid_int,
            owner_id=uid_str,
            sec_owner_id=sec_str,
            device_id=device_id,
            install_id=install_id,
        )
        g_data = (cur_g or {}).get("data") if isinstance(cur_g, dict) else {}
        if isinstance(g_data, dict):
            og = g_data.get("ongoing_goal")
            if isinstance(og, dict) and (og.get("id_str") or og.get("id")):
                ongoing_obj = og
                raw_gid = str(og.get("id_str") or og.get("id") or "").strip()
                if raw_gid.isdigit():
                    existing_gid = int(raw_gid)
    except Exception:
        pass

    if cancel:
        if not existing_gid:
            return {
                "live_goal_ok": False,
                "live_goal_cancelled": True,
                "live_goal_id": "",
                "live_goal_pinned": False,
                "live_goal_subgoal_ids": [],
                "live_goal_error": "",
            }
        try:
            c_resp = stream.setLiveGoal(
                description=str(ongoing_obj.get("description") or description or "Meta LIVE")[:80],
                subgoals=[],
                room_id=rid_int,
                status=4,
                goal_id=existing_gid,
                device_id=device_id,
                install_id=install_id,
            )
            c_ok = bool(isinstance(c_resp, dict) and c_resp.get("status_code") == 0)
            c_err = "" if c_ok else str(((c_resp or {}).get("data") or {}).get("message") or (c_resp or {}).get("status_code") or "cancel_failed")
            return {
                "live_goal_ok": False,
                "live_goal_cancelled": c_ok,
                "live_goal_id": "",
                "live_goal_pinned": False,
                "live_goal_subgoal_ids": [],
                "live_goal_error": c_err,
            }
        except Exception as exc:
            return {
                "live_goal_ok": False,
                "live_goal_cancelled": False,
                "live_goal_id": str(existing_gid),
                "live_goal_pinned": False,
                "live_goal_subgoal_ids": [],
                "live_goal_error": str(exc)[:220],
            }

    clean_desc = str(description or "").strip()[:80]
    if not clean_desc:
        return {
            "live_goal_ok": False,
            "live_goal_id": "",
            "live_goal_pinned": False,
            "live_goal_subgoal_ids": [],
            "live_goal_error": "",
        }

    sg = _normalize_subgoals(subgoals)
    live_goal_error = ""
    g_resp = None
    try:
        g_resp = stream.setLiveGoal(
            description=clean_desc,
            subgoals=sg,
            room_id=rid_int,
            status=2,
            goal_id=existing_gid,
            device_id=device_id,
            install_id=install_id,
        )
        if existing_gid and (not isinstance(g_resp, dict) or g_resp.get("status_code") != 0):
            g_resp = stream.setLiveGoal(
                description=clean_desc,
                subgoals=sg,
                room_id=rid_int,
                status=2,
                goal_id=None,
                device_id=device_id,
                install_id=install_id,
            )
    except Exception as exc:
        return {
            "live_goal_ok": False,
            "live_goal_id": "",
            "live_goal_pinned": False,
            "live_goal_subgoal_ids": [x["id"] for x in sg],
            "live_goal_error": str(exc)[:220],
        }

    if not isinstance(g_resp, dict) or g_resp.get("status_code") != 0:
        err_data = (g_resp or {}).get("data") if isinstance(g_resp, dict) else {}
        err_msg = (err_data.get("message") or err_data.get("prompts")) if isinstance(err_data, dict) else ""
        sc = g_resp.get("status_code") if isinstance(g_resp, dict) else "invalid"
        return {
            "live_goal_ok": False,
            "live_goal_id": "",
            "live_goal_pinned": False,
            "live_goal_subgoal_ids": [x["id"] for x in sg],
            "live_goal_error": f"commit status_code={sc} {err_msg}".strip()[:220],
        }

    g_obj = ((g_resp.get("data") or {}).get("goal")) or {}
    live_goal_id = str(g_obj.get("id_str") or g_obj.get("id") or existing_gid or "").strip()
    resp_sgs = g_obj.get("sub_goals") if isinstance(g_obj, dict) else None
    sub_ids = []
    ready_sub_id = None
    now_sec = int(time.time())
    if isinstance(resp_sgs, list) and resp_sgs:
        for item in resp_sgs:
            if not isinstance(item, dict):
                continue
            sid_raw = str(item.get("id_str") or item.get("id") or "").strip()
            if sid_raw.isdigit():
                sid_val = int(sid_raw)
                sub_ids.append(sid_val)
                pinfo = item.get("pin_info") or {}
                ready_at = int(pinfo.get("pin_ready_time") or 0) if isinstance(pinfo, dict) else 0
                if ready_sub_id is None and ready_at <= now_sec:
                    ready_sub_id = sid_val
    if not sub_ids:
        sub_ids = [int(x["id"]) for x in sg]

    chosen_sub_id = ready_sub_id if ready_sub_id is not None else sub_ids[int(pin_index) % len(sub_ids)]
    live_goal_pinned = False
    if live_goal_id.isdigit() and rid_int > 0 and chosen_sub_id:
        try:
            p_resp = stream.pinLiveGoal(
                room_id=rid_int,
                goal_id=int(live_goal_id),
                sub_goal_id=int(chosen_sub_id),
                device_id=device_id,
                install_id=install_id,
            )
            live_goal_pinned = bool(isinstance(p_resp, dict) and p_resp.get("status_code") == 0)
            if not live_goal_pinned and isinstance(p_resp, dict):
                p_msg = ((p_resp.get("data") or {}).get("message")) or p_resp.get("status_code")
                live_goal_error = f"pin={p_msg}"[:160]
        except Exception as p_exc:
            live_goal_error = f"pin_err={str(p_exc)[:160]}"

    return {
        "live_goal_ok": True,
        "live_goal_id": live_goal_id,
        "live_goal_pinned": live_goal_pinned,
        "live_goal_pinned_subgoal": chosen_sub_id,
        "live_goal_subgoal_ids": sub_ids,
        "live_goal_error": live_goal_error,
    }


def update_session_live_goal(
    session_id="default",
    cookies_path=None,
    description="",
    subgoals=None,
    cancel=False,
):
    """Actualiza, fija en pantalla o cancela en caliente el LIVE Goal nativo de una sesión activa."""
    paths = _paths_for(session_id)
    if not paths["session_file"].exists():
        return {"ok": False, "error": f"No existe sesión activa en {session_id}."}
    sdata = json.loads(paths["session_file"].read_text(encoding="utf-8"))
    if (sdata.get("auth_mode") or "cookies") != "cookies":
        return {"ok": False, "error": "El widget nativo TikTok LIVE Goal requiere conexión por Cookies JSON."}

    room_id = str(sdata.get("room_id") or "0").strip()
    cpath = cookies_path or sdata.get("cookies_path") or DEFAULT_COOKIES_PATH
    did = str(sdata.get("device_id") or "")
    iid = str(sdata.get("install_id") or "")
    uid = str(sdata.get("owner_user_id") or "")
    sec_uid = str(sdata.get("owner_sec_uid") or "")
    norm_sg = _normalize_subgoals(subgoals or sdata.get("live_goal_subgoals"))
    clean_desc = str(description or sdata.get("live_goal_desc") or "").strip()[:80]
    pin_idx = int(sdata.get("live_goal_pin_idx") or 0)

    with get_stream_client(cpath) as stream:
        if not did or not iid:
            did, iid = _get_or_register_device_identity(cpath, session=stream.s)
        g_res = apply_or_refresh_live_goal(
            stream,
            room_id=room_id,
            owner_user_id=uid,
            owner_sec_uid=sec_uid,
            description=clean_desc,
            subgoals=norm_sg,
            device_id=did,
            install_id=iid,
            pin_index=pin_idx,
            cancel=cancel,
        )

    updates = {
        "live_goal_enabled": False if cancel else True,
        "live_goal_desc": "" if cancel else clean_desc,
        "live_goal_subgoals": norm_sg,
        "live_goal_ok": bool(g_res.get("live_goal_ok")),
        "live_goal_id": str(g_res.get("live_goal_id") or ""),
        "live_goal_pinned": bool(g_res.get("live_goal_pinned")),
        "live_goal_subgoal_ids": g_res.get("live_goal_subgoal_ids") or [x["id"] for x in norm_sg],
        "live_goal_pin_idx": (pin_idx + 1) if g_res.get("live_goal_pinned") else pin_idx,
        "live_goal_error": str(g_res.get("live_goal_error") or ""),
        "live_goal_updated_at": int(time.time()),
    }
    _atomic_update_session_json(paths["session_file"], updates)
    return {
        "ok": True if cancel else bool(g_res.get("live_goal_ok")),
        "room_id": room_id,
        **g_res,
    }


def create_live_room(
    title=None,
    topic_id="42",
    cookies_path=None,
    session_id="default",
    listen_port=19350,
    listen_host="127.0.0.1",
    fps=30,
    resolution="1080x1920",
    auth_mode="cookies",
    token_file=None,
    category="",
    audience_type="0",
    live_goal_desc="",
    live_goal_subgoals=None,
):
    """Crea una sala LIVE en TikTok (cookies + SEI o Streamlabs sin RapidAPI) y levanta el puente RTMP."""
    if not title:
        title = "En Vivo ahora | Gaming y Comunidad"

    mode = (auth_mode or "cookies").strip().lower()
    end_live_room(session_id=session_id, cookies_path=cookies_path, token_file=token_file)

    paths = _paths_for(session_id)
    host = str(listen_host or "127.0.0.1").strip() or "127.0.0.1"
    listen_url = f"rtmp://{host}:{int(listen_port)}/live/obs"

    if mode == "streamlabs":
        from streamlabs_client import StreamlabsClient, load_token_from_file

        if not token_file:
            raise ValueError("Se requiere --token-file para crear sala vía Streamlabs.")
        token = load_token_from_file(token_file)
        sl_res = StreamlabsClient(token).start_stream(
            title=title,
            category=category or "",
            audience_type=audience_type or "0",
        )
        session_data = {
            "session_id": _safe_id(session_id),
            "auth_mode": "streamlabs",
            "token_file": str(token_file),
            "room_id": "",
            "stream_id": sl_res["stream_id"],
            "stream_url": sl_res["stream_url"],
            "base_stream_url": sl_res["rtmp"],
            "stream_key": sl_res["key"],
            "share_url": "",
            "owner_user_id": "",
            "category": str(category or ""),
            "local_proxy_url": listen_url,
            "listen_port": int(listen_port),
            "created_at": time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime()),
            "status": "active",
        }
        _atomic_write_json(paths["session_file"], session_data, mode=0o600)

        try:
            proxy_pid, _ = start_passthrough_proxy(
                sl_res["stream_url"],
                session_id=session_id,
                listen_port=listen_port,
                listen_host=host,
            )
            session_data["proxy_pid"] = proxy_pid
            session_data["heartbeat_pid"] = None
            _wait_for_proxy_listen(proxy_pid, int(listen_port), paths["proxy_log"], timeout=12.0)
        except Exception:
            end_live_room(session_id=session_id, cookies_path=cookies_path, token_file=token_file)
            raise
        return session_data

    resolved_game_tag = str(category or "").strip()
    if not resolved_game_tag.isdigit():
        resolved_game_tag = "110" if (str(topic_id) == "5" and "roblox" in str(title or "").lower()) else "0"

    live_goal_id = ""
    live_goal_ok = False
    live_goal_pinned = False
    live_goal_error = ""
    norm_subgoals = _normalize_subgoals(live_goal_subgoals) if live_goal_desc else []
    live_goal_subgoal_ids = [x["id"] for x in norm_subgoals]
    with get_stream_client(cookies_path) as stream:
        device_id, install_id = _get_or_register_device_identity(cookies_path or DEFAULT_COOKIES_PATH, session=stream.s)
        stream.createStream(
            title=title,
            hashtag_id=str(topic_id),
            game_tag_id=resolved_game_tag,
            gen_replay=False,
            age_restricted=False,
            multi_stream_scene=False,
            device_id=device_id,
            install_id=install_id,
        )
        if live_goal_desc:
            g_state = apply_or_refresh_live_goal(
                stream,
                room_id=stream.roomId,
                owner_user_id=stream.ownerUserId,
                owner_sec_uid=getattr(stream, "ownerSecUid", ""),
                description=live_goal_desc,
                subgoals=norm_subgoals,
                device_id=device_id,
                install_id=install_id,
                pin_index=0,
            )
            live_goal_ok = bool(g_state.get("live_goal_ok"))
            live_goal_id = str(g_state.get("live_goal_id") or "")
            live_goal_pinned = bool(g_state.get("live_goal_pinned"))
            live_goal_error = str(g_state.get("live_goal_error") or "")
            if g_state.get("live_goal_subgoal_ids"):
                live_goal_subgoal_ids = list(g_state["live_goal_subgoal_ids"])

    session_data = {
        "session_id": _safe_id(session_id),
        "auth_mode": "cookies",
        "cookies_path": str(cookies_path or DEFAULT_COOKIES_PATH),
        "device_id": device_id,
        "install_id": install_id,
        "room_id": stream.roomId,
        "stream_id": stream.streamId,
        "stream_url": stream.streamUrl,
        "base_stream_url": stream.baseStreamUrl,
        "stream_key": stream.streamKey,
        "share_url": stream.streamShareUrl,
        "owner_user_id": stream.ownerUserId,
        "owner_sec_uid": getattr(stream, "ownerSecUid", ""),
        "live_goal_enabled": bool(live_goal_desc),
        "live_goal_desc": str(live_goal_desc or "").strip()[:80],
        "live_goal_subgoals": norm_subgoals,
        "live_goal_subgoal_ids": live_goal_subgoal_ids,
        "live_goal_pin_idx": 1 if live_goal_pinned else 0,
        "live_goal_ok": live_goal_ok,
        "live_goal_id": live_goal_id,
        "live_goal_pinned": live_goal_pinned,
        "live_goal_error": live_goal_error,
        "local_proxy_url": listen_url,
        "listen_port": int(listen_port),
        "created_at": time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime()),
        "status": "active",
    }

    _atomic_write_json(paths["session_file"], session_data, mode=0o600)

    try:
        proxy_pid, _ = start_sei_proxy(
            stream.streamUrl,
            session_id=session_id,
            listen_port=listen_port,
            listen_host=host,
            room_id=stream.roomId,
            uid=stream.ownerUserId,
            device_id=device_id,
            fps=fps,
            resolution=resolution,
        )
        session_data["proxy_pid"] = proxy_pid

        hb_pid = start_heartbeat_daemon(
            stream.roomId,
            stream.streamId,
            session_id=session_id,
            cookies_path=cookies_path,
            device_id=device_id,
            install_id=install_id,
        )
        session_data["heartbeat_pid"] = hb_pid
        _atomic_update_session_json(paths["session_file"], {
            "proxy_pid": proxy_pid,
            "heartbeat_pid": hb_pid,
        })

        _wait_for_proxy_listen(proxy_pid, int(listen_port), paths["proxy_log"], timeout=12.0)
    except Exception:
        end_live_room(session_id=session_id, cookies_path=cookies_path, token_file=token_file)
        raise
    return session_data


def _pid_alive(pid_file: Path) -> bool:
    if not pid_file.exists():
        return False
    try:
        pid = int(pid_file.read_text(encoding="utf-8").strip())
        return _is_pid_alive(pid)
    except Exception:
        return False


def compute_heartbeat_interval_sec(snapshot=None, env_base=None):
    """Calcula el intervalo seguro (15-45s) adaptándose a la cuota RapidAPI disponible."""
    raw_base = env_base if env_base is not None else os.environ.get("P9X_HEARTBEAT_INTERVAL_SEC", "20")
    try:
        base = int(str(raw_base).strip())
    except (TypeError, ValueError):
        base = 20
    base = max(15, min(45, base))

    snap = snapshot if isinstance(snapshot, dict) else {}
    try:
        remaining = int(str(snap["remaining"]).strip()) if snap.get("remaining") not in (None, "") else None
    except (TypeError, ValueError):
        remaining = None
    try:
        limit = int(str(snap["limit"]).strip()) if snap.get("limit") not in (None, "") else None
    except (TypeError, ValueError):
        limit = None

    if remaining is not None:
        if remaining <= 200:
            return max(base, 40)
        low_pct = bool(limit and limit > 0 and (remaining / limit) < 0.15)
        if remaining <= 1000 or low_pct:
            return max(base, 30)
    return base


def _sleep_interruptible(seconds, stop_check, session_file, proxy_pid_file):
    total = max(1, int(round(seconds)))
    for _ in range(total):
        if stop_check() or not session_file.exists() or not _pid_alive(proxy_pid_file):
            return False
        time.sleep(1)
    return True


def run_heartbeat_loop(room_id, stream_id, session_id="default", cookies_path=None, device_id="", install_id=""):
    """Ciclo continuo de latidos adaptativo a cuota RapidAPI y salud del proxy."""
    from rapidapi_quota import rate_limit_wait_seconds, read_quota

    stop_requested = False

    def _hb_log(msg: str):
        try:
            print(f"{time.strftime('%Y-%m-%dT%H:%M:%S')} [heartbeat:{session_id}] {msg}", flush=True)
        except Exception:
            pass

    def _on_term(_signum, _frame):
        nonlocal stop_requested
        stop_requested = True

    signal.signal(signal.SIGTERM, _on_term)
    signal.signal(signal.SIGINT, _on_term)

    paths = _paths_for(session_id)
    stream = get_stream_client(cookies_path)
    consecutive_errors = 0
    dead_proxy_checks = 0
    sent_prepare = False
    synced_living_goal = False
    live_goal_sync_attempts = 0
    live_goal_id = ""
    live_goal_enabled = False
    live_goal_desc = ""
    live_goal_subgoals = []
    live_goal_subgoal_ids = []
    owner_user_id = ""
    owner_sec_uid = ""
    pin_rotate_idx = 0

    def _reload_goal_from_session():
        nonlocal live_goal_id, live_goal_enabled, live_goal_desc, live_goal_subgoals, live_goal_subgoal_ids, owner_user_id, owner_sec_uid, pin_rotate_idx
        try:
            if paths["session_file"].exists():
                sdata = json.loads(paths["session_file"].read_text(encoding="utf-8"))
                live_goal_id = str(sdata.get("live_goal_id") or "").strip()
                live_goal_desc = str(sdata.get("live_goal_desc") or "").strip()
                live_goal_enabled = bool(sdata.get("live_goal_enabled", bool(live_goal_desc)))
                live_goal_subgoals = sdata.get("live_goal_subgoals") or []
                raw_ids = sdata.get("live_goal_subgoal_ids") or []
                live_goal_subgoal_ids = [int(x) for x in raw_ids if str(x).isdigit()]
                owner_user_id = str(sdata.get("owner_user_id") or "").strip()
                owner_sec_uid = str(sdata.get("owner_sec_uid") or "").strip()
                pin_rotate_idx = int(sdata.get("live_goal_pin_idx") or pin_rotate_idx or 0)
        except Exception:
            pass

    _reload_goal_from_session()
    _hb_log(f"started room_id={room_id} stream_id={stream_id} did_set={bool(device_id)} iid_set={bool(install_id)} goal_id={live_goal_id or '-'} goal_on={live_goal_enabled}")

    try:
        while not stop_requested:
            # Si la sesión fue eliminada externamente, detener este daemon inmediatamente
            if not paths["session_file"].exists():
                _hb_log("stopping: session file removed")
                break

            # Si el proxy SEI dejó de existir por más de 2 ciclos seguidos, no quemar RapidAPI
            if not _pid_alive(paths["proxy_pid"]):
                dead_proxy_checks += 1
                if dead_proxy_checks >= 2:
                    _hb_log("stopping: SEI proxy process no longer alive")
                    break
            else:
                dead_proxy_checks = 0

            cooldown = rate_limit_wait_seconds()
            if cooldown > 0:
                _hb_log(f"rapidapi rate-limit cooldown {int(cooldown) + 1}s")
                if not _sleep_interruptible(
                    min(cooldown + 1, 60),
                    lambda: stop_requested,
                    paths["session_file"],
                    paths["proxy_pid"],
                ):
                    break
                continue

            try:
                if not sent_prepare:
                    # Protocolo oficial TikTok LIVE Studio: primer ping en estado prepare (1) antes de pasar a living (2)
                    stream.prepareStream(
                        room_id=str(room_id),
                        stream_id=str(stream_id),
                        device_id=str(device_id or ""),
                        install_id=str(install_id or ""),
                    )
                    sent_prepare = True
                    _hb_log("prepare ping OK (status=1); switching to living heartbeat")
                else:
                    stream.liveHeartbeat(
                        room_id=str(room_id),
                        stream_id=str(stream_id),
                        device_id=str(device_id or ""),
                        install_id=str(install_id or ""),
                    )
                    _reload_goal_from_session()
                    # 1. Al entrar en estado LIVING (status=2), garantizar que el LIVE Goal esté ONGOING (máx 3 intentos para no drenar RapidAPI)
                    if live_goal_enabled and live_goal_desc and live_goal_sync_attempts < 3 and (not synced_living_goal or not live_goal_id.isdigit()):
                        live_goal_sync_attempts += 1
                        try:
                            g_sync = apply_or_refresh_live_goal(
                                stream,
                                room_id=room_id,
                                owner_user_id=owner_user_id,
                                owner_sec_uid=owner_sec_uid,
                                description=live_goal_desc,
                                subgoals=live_goal_subgoals,
                                device_id=str(device_id or ""),
                                install_id=str(install_id or ""),
                                pin_index=pin_rotate_idx,
                            )
                            synced_living_goal = bool(g_sync.get("live_goal_ok"))
                            if g_sync.get("live_goal_id"):
                                live_goal_id = str(g_sync["live_goal_id"])
                            if g_sync.get("live_goal_subgoal_ids"):
                                live_goal_subgoal_ids = [int(x) for x in g_sync["live_goal_subgoal_ids"]]
                            if g_sync.get("live_goal_pinned"):
                                pin_rotate_idx += 1
                            _atomic_update_session_json(paths["session_file"], {
                                "live_goal_ok": bool(g_sync.get("live_goal_ok")),
                                "live_goal_id": live_goal_id,
                                "live_goal_pinned": bool(g_sync.get("live_goal_pinned")),
                                "live_goal_subgoal_ids": live_goal_subgoal_ids,
                                "live_goal_pin_idx": pin_rotate_idx,
                                "live_goal_error": str(g_sync.get("live_goal_error") or ""),
                            })
                            _hb_log(
                                f"living goal sync ok={g_sync.get('live_goal_ok')} id={live_goal_id or '-'} "
                                f"pinned={g_sync.get('live_goal_pinned')} sub={g_sync.get('live_goal_pinned_subgoal')} "
                                f"err={g_sync.get('live_goal_error') or '-'}"
                            )
                        except Exception as gs_exc:
                            _hb_log(f"living goal sync error: {str(gs_exc)[:160]}")
                    # 2. No re-fijar /webcast/goal/pin/ en bucle (evita detección anti-bot / nr_gift_ban).
                    # El LIVE Goal se fija una sola vez al entrar en estado LIVING o al editarlo manualmente.
                if consecutive_errors > 0:
                    _hb_log(f"recovered after {consecutive_errors} error(s)")
                consecutive_errors = 0
            except Exception as exc:
                consecutive_errors += 1
                msg = str(exc)
                low = msg.lower()
                _hb_log(f"error #{consecutive_errors}: {msg[:240]}")
                if any(k in low for k in ("not living", "room_close", "ended", "finished", "invalid room", "20003", "30001", "30003")):
                    _hb_log("stopping: room closed by TikTok")
                    break
                if consecutive_errors >= 8:
                    _hb_log("stopping: too many consecutive heartbeat errors (8)")
                    break
                backoff = min(15, 2 * consecutive_errors)
                if not _sleep_interruptible(
                    backoff,
                    lambda: stop_requested,
                    paths["session_file"],
                    paths["proxy_pid"],
                ):
                    break
                continue

            interval_sec = compute_heartbeat_interval_sec(read_quota())
            if not _sleep_interruptible(
                interval_sec,
                lambda: stop_requested,
                paths["session_file"],
                paths["proxy_pid"],
            ):
                break
    finally:
        try:
            stream.s.close()
        except Exception:
            pass
        _hb_log("exited cleanly")
        paths["heartbeat_pid"].unlink(missing_ok=True)


def _prune_frame_sign_cache():
    """Elimina claves expiradas de frame_sign_cache.json para evitar crecimiento ilimitado."""
    cache_path = LOGS_ROOT / "frame_sign_cache.json"
    if not cache_path.exists():
        return
    try:
        data = json.loads(cache_path.read_text(encoding="utf-8"))
        if not isinstance(data, dict):
            return
        cutoff = int(time.time()) - 600
        pruned = {
            k: v
            for k, v in data.items()
            if isinstance(v, dict) and int(v.get("until") or 0) >= cutoff
        }
        if len(pruned) < len(data):
            tmp_path = cache_path.with_name(f"{cache_path.stem}.{os.getpid()}.tmp")
            try:
                tmp_path.write_text(json.dumps(pruned), encoding="utf-8")
                os.replace(tmp_path, cache_path)
            except Exception:
                tmp_path.unlink(missing_ok=True)
                raise
    except Exception:
        pass


def _prune_runtime_logs(max_bytes=2 * 1024 * 1024, keep_bytes=512 * 1024):
    """Recorta archivos .log grandes en tiktok/logs manteniendo la cola más reciente."""
    if not LOGS_ROOT.exists():
        return
    for log_path in LOGS_ROOT.glob("*.log"):
        try:
            size = log_path.stat().st_size
            if size <= max_bytes:
                continue
            with open(log_path, "rb") as fh:
                fh.seek(-keep_bytes, os.SEEK_END)
                tail = fh.read()
            nl = tail.find(b"\n")
            if nl != -1 and nl + 1 < len(tail):
                tail = tail[nl + 1:]
            tmp_path = log_path.with_name(f"{log_path.stem}.{os.getpid()}.tmp")
            try:
                tmp_path.write_bytes(tail)
                os.replace(tmp_path, log_path)
            except Exception:
                tmp_path.unlink(missing_ok=True)
                raise
        except Exception:
            pass


def cleanup_stale_sessions():
    """Limpia sesiones huérfanas dejadas en tiktok/queue/* y caché expirada al arranque."""
    import shutil
    cleaned = []
    if QUEUE_ROOT.exists():
        for entry in sorted(QUEUE_ROOT.iterdir()):
            if not entry.is_dir():
                continue
            sid = entry.name
            try:
                session_file = entry / "tiktok_live_session.json"
                cpath = None
                tfile = None
                if session_file.exists():
                    try:
                        data = json.loads(session_file.read_text(encoding="utf-8"))
                        cpath = data.get("cookies_path")
                        tfile = data.get("token_file")
                    except Exception:
                        pass
                end_live_room(session_id=sid, cookies_path=cpath, token_file=tfile)
                shutil.rmtree(entry, ignore_errors=True)
                for suffix in ("_proxy.log", "_heartbeat.log"):
                    (LOGS_ROOT / f"{sid}{suffix}").unlink(missing_ok=True)
                cleaned.append(sid)
            except Exception:
                pass
    _prune_frame_sign_cache()
    _prune_runtime_logs()
    return cleaned


def _kill_pid_group(pid_file: Path):
    if pid_file.exists():
        try:
            pid = int(pid_file.read_text().strip())
            cmdline_path = Path(f"/proc/{pid}/cmdline")
            if not cmdline_path.exists():
                pid_file.unlink(missing_ok=True)
                return
            cmdline = cmdline_path.read_bytes().decode("utf-8", errors="ignore").lower()
            if not any(tok in cmdline for tok in ("ffmpeg_sei_proxy", "tiktok_manager", "ffmpeg")):
                pid_file.unlink(missing_ok=True)
                return
            pgid = os.getpgid(pid)
            os.killpg(pgid, signal.SIGTERM)
            deadline = time.time() + 0.8
            while time.time() < deadline:
                try:
                    os.killpg(pgid, 0)
                    time.sleep(0.1)
                except ProcessLookupError:
                    pgid = None
                    break
            if pgid is not None:
                os.killpg(pgid, signal.SIGKILL)
        except Exception:
            pass
        pid_file.unlink(missing_ok=True)


def end_live_room(session_id="default", cookies_path=None, token_file=None):
    """Detiene el proxy/puente RTMP, el heartbeat y cierra la sala de esta sesión."""
    paths = _paths_for(session_id)
    _kill_pid_group(paths["proxy_pid"])
    _kill_pid_group(paths["heartbeat_pid"])

    if paths["session_file"].exists():
        try:
            with open(paths["session_file"], "r", encoding="utf-8") as f:
                data = json.load(f)
            mode = (data.get("auth_mode") or "cookies").strip().lower()
            stream_id = data.get("stream_id")
            if mode == "streamlabs":
                tfile = token_file or data.get("token_file")
                if stream_id and tfile:
                    try:
                        from streamlabs_client import StreamlabsClient, load_token_from_file

                        StreamlabsClient(load_token_from_file(tfile)).end_stream(str(stream_id))
                    except Exception:
                        pass
            else:
                room_id = data.get("room_id")
                cpath = cookies_path or data.get("cookies_path")
                did = str(data.get("device_id") or "")
                iid = str(data.get("install_id") or "")
                if room_id and stream_id:
                    try:
                        with get_stream_client(cpath) as stream:
                            stream.endStream(
                                room_id=str(room_id),
                                stream_id=str(stream_id),
                                device_id=did,
                                install_id=iid,
                            )
                    except Exception:
                        pass
        except Exception:
            pass
        paths["session_file"].unlink(missing_ok=True)


def _format_violation_item(record, is_active=False):
    punish = (record.get("punish_info") or {}) if isinstance(record, dict) else {}
    live_info = (record.get("live_info") or {}) if isinstance(record, dict) else {}
    vid = str(
        record.get("violation_id_str")
        or record.get("violation_id")
        or punish.get("punish_record_id_str")
        or punish.get("punish_record_id")
        or punish.get("punish_id")
        or ""
    ).strip()

    def _to_int(v):
        try:
            return int(v or 0)
        except (TypeError, ValueError):
            return 0

    start_ts = _to_int(punish.get("punish_start_time") or live_info.get("start_time"))
    end_ts = max(
        _to_int(punish.get("punish_end_time")),
        _to_int(punish.get("punish_expected_end_time")),
        _to_int(punish.get("punish_real_end_time")),
    )
    return {
        "id": vid,
        "punish_record_id": str(punish.get("punish_record_id_str") or punish.get("punish_record_id") or ""),
        "active": bool(is_active),
        "title": str(punish.get("punish_title") or "Infracción LIVE").strip(),
        "reason": str(punish.get("punish_reason") or punish.get("perception_code") or "Sin motivo especificado").strip(),
        "perception_code": str(punish.get("perception_code") or "").strip(),
        "violation_type": str(punish.get("violation_type") or "").strip(),
        "room_title": str(live_info.get("title") or "").strip(),
        "room_id": str(live_info.get("room_id") or "").strip(),
        "start_time": start_ts,
        "end_time": end_ts,
        "is_permanent": bool(punish.get("is_permanent_punish")),
        "appeal_status": _to_int(punish.get("appeal_status")),
        "detail_url": str(punish.get("detail_url") or "").strip(),
    }


def _score_tier_label(score, available=True):
    if not available or score is None:
        return "Sin historial"
    if score >= 90:
        return "Excelente"
    if score >= 80:
        return "Bueno"
    if score >= 60:
        return "Atención"
    if score >= 40:
        return "Riesgo"
    return "Crítico"


def check_account_safety(cookies_path=None, room_id="", light=False):
    """Consulta TikTok Standing Score + infracciones activas e historial (eco/violation_list + standingscore/*)."""
    if not cookies_path:
        return {"ok": False, "error": "Falta --cookies para consultar infracciones."}
    cpath = Path(cookies_path)
    if not cpath.exists():
        return {"ok": False, "error": f"No existe el archivo de cookies: {cpath}"}

    errors = []
    active_list = {}
    history_list = {}
    standing = {}
    room_flags = {"community_flagged": False, "community_review": False, "violations_entrance": False}

    try:
        with get_stream_client(str(cpath)) as stream:
            dev_id, inst_id = _get_or_register_device_identity(str(cpath), session=stream.s)
            try:
                active_list = stream.getEcoViolationList(
                    device_id=dev_id,
                    install_id=inst_id,
                    violation_list_type=0,
                ) or {}
            except Exception as exc:
                errors.append(f"active_violations: {str(exc)[:180]}")

            try:
                standing = stream.getStandingScore(
                    device_id=dev_id,
                    install_id=inst_id,
                    include_permissions=not light,
                    include_transactions=not light,
                    page_size=10,
                ) or {}
                if standing.get("errors"):
                    errors.extend(standing["errors"])
            except Exception as exc:
                errors.append(f"standing_score: {str(exc)[:180]}")

            if not light:
                try:
                    history_list = stream.getEcoViolationList(
                        device_id=dev_id,
                        install_id=inst_id,
                        violation_list_type=1,
                    ) or {}
                except Exception as exc:
                    errors.append(f"history_violations: {str(exc)[:180]}")

            if room_id and str(room_id).strip().isdigit():
                try:
                    rinfo = stream.getRoomInfo(
                        room_id=str(room_id).strip(),
                        device_id=dev_id,
                        install_id=inst_id,
                    ) or {}
                    rauth = rinfo.get("room_auth") or {}
                    pinfo = rinfo.get("perception_info") or {}
                    room_flags["community_flagged"] = bool(rauth.get("CommunityFlagged"))
                    room_flags["community_review"] = bool(rauth.get("CommunityFlaggedReview"))
                    room_flags["violations_entrance"] = bool(pinfo.get("show_violations_entrance"))
                except Exception as exc:
                    errors.append(f"room_info: {str(exc)[:180]}")
    except Exception as exc:
        return {"ok": False, "error": str(exc)[:240]}

    active_records = active_list.get("active_records") or active_list.get("records") or []
    history_records = history_list.get("records") or history_list.get("recent_records") or []
    active_items = [_format_violation_item(r, is_active=True) for r in active_records if isinstance(r, dict)]
    history_items = [_format_violation_item(r, is_active=False) for r in history_records[:15] if isinstance(r, dict)]

    def _safe_int(val):
        try:
            return int(val or 0)
        except (TypeError, ValueError):
            return 0

    active_count = max(len(active_items), _safe_int(active_list.get("server_active_count")))
    history_count = max(
        _safe_int(active_list.get("server_history_count")),
        _safe_int(active_list.get("history_count")),
        _safe_int(history_list.get("server_history_count")),
        _safe_int(history_list.get("history_count")),
        len(history_items),
    )

    tx_items = []
    for tx in (standing.get("transactions") or [])[:10]:
        if not isinstance(tx, dict):
            continue
        gv = tx.get("guideline_violation_info") or {}
        evt_ms = _safe_int(tx.get("event_time"))
        evt_sec = evt_ms // 1000 if evt_ms > 10_000_000_000 else evt_ms
        tx_items.append({
            "id": str(tx.get("id") or ""),
            "delta": _safe_int(tx.get("effective_score")),
            "score_after": _safe_int(tx.get("user_score")),
            "event_time": evt_sec,
            "record_type": _safe_int(tx.get("record_type")),
            "punish_record_id": str(gv.get("punish_record_id") or ""),
        })

    raw_score = standing.get("user_score")
    tx_total = _safe_int(standing.get("transactions_total"))
    score_available = raw_score is not None and (
        raw_score > 0 or tx_total > 0 or history_count > 0 or active_count > 0
    )
    score_val = int(raw_score) if score_available else None
    revoked_perms = standing.get("revoked_permissions") or []

    if active_count > 0:
        status = "active_violation"
    elif revoked_perms or _safe_int(standing.get("alarm_type")) > 0:
        status = "restricted"
    elif room_flags["community_flagged"] or room_flags["community_review"] or room_flags["violations_entrance"] or (score_val is not None and score_val < 80):
        status = "warning"
    else:
        status = "ok"

    return {
        "ok": True,
        "light": bool(light),
        "checked_at": time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime()),
        "status": status,
        "score": score_val,
        "score_max": 100,
        "score_available": score_available,
        "score_tier": _score_tier_label(score_val, score_available),
        "alarm_type": _safe_int(standing.get("alarm_type")),
        "alarm_end_time": _safe_int(standing.get("alarm_end_time")),
        "latest_updated_time": _safe_int(standing.get("latest_updated_time")),
        "revoked_permissions": revoked_perms,
        "active_count": active_count,
        "history_count": history_count,
        "active_violations": active_items,
        "history_violations": history_items,
        "transactions_total": tx_total,
        "score_transactions": tx_items,
        "room_flags": room_flags,
        "errors": errors,
    }


def main():
    parser = argparse.ArgumentParser(description="TikTok Live Multi-Account Manager - Projecto 9x")
    parser.add_argument("--create", action="store_true", help="Crear sala TikTok Live")
    parser.add_argument("--auth-mode", default="cookies", choices=["cookies", "streamlabs"], help="Método de autenticación")
    parser.add_argument("--token-file", default="", help="Ruta al archivo streamlabs.json de la cuenta")
    parser.add_argument("--category", default="", help="game_mask_id opcional de categoría Streamlabs")
    parser.add_argument("--audience-type", default="0", help="Audiencia Streamlabs (0 normal, 1 adulto)")
    parser.add_argument("--title", default="", help="Título de la transmisión")
    parser.add_argument("--topic", default="5", help="ID del tema/categoría TikTok")
    parser.add_argument("--cookies", default="", help="Ruta al archivo cookies.json de la cuenta")
    parser.add_argument("--session-id", default="default", help="ID único de sesión/slot")
    parser.add_argument("--listen-port", type=int, default=19350, help="Puerto RTMP local del proxy/puente")
    parser.add_argument("--listen-host", default="127.0.0.1", help="Host de escucha RTMP del proxy/puente")
    parser.add_argument("--fps", type=int, default=30, help="FPS del flujo")
    parser.add_argument("--resolution", default="1080x1920", help="Resolución WxH")
    parser.add_argument("--end", action="store_true", help="Cerrar sala y detener proxy")
    parser.add_argument("--cleanup-stale", action="store_true", help="Limpiar sesiones huérfanas en queue/")
    parser.add_argument("--status", action="store_true", help="Consultar estado activo")
    parser.add_argument("--verify", action="store_true", help="Verificar credenciales y permisos LIVE")
    parser.add_argument("--handle", default="", help="Handle @usuario de TikTok para consulta pública de seguidores")
    parser.add_argument("--proxy-only", help="Iniciar proxy SEI apuntando a URL RTMP destino")
    parser.add_argument("--streamlabs-auth-start", action="store_true", help="Generar URL PKCE OAuth de Streamlabs")
    parser.add_argument("--streamlabs-auth-exchange", action="store_true", help="Canjear código OAuth de Streamlabs por token")
    parser.add_argument("--streamlabs-categories", action="store_true", help="Listar/buscar categorías Streamlabs")
    parser.add_argument("--code", default="", help="URL de redirección o código OAuth de Streamlabs")
    parser.add_argument("--verifier", default="", help="PKCE code_verifier de Streamlabs")
    parser.add_argument("--query", default="", help="Texto de búsqueda para categorías Streamlabs")
    parser.add_argument("--quota", action="store_true", help="Consultar snapshot actual de cuota RapidAPI")
    parser.add_argument("--daemon-heartbeat", action="store_true", help="Uso interno: demonio heartbeat")
    parser.add_argument("--room-id", default="", help="Room ID")
    parser.add_argument("--stream-id", default="", help="Stream ID")
    parser.add_argument("--device-id", default="", help="Device ID estable de la cuenta")
    parser.add_argument("--install-id", default="", help="Install ID estable de la cuenta")
    parser.add_argument("--upload-video", action="store_true", help="Subir video MP4 a TikTok Studio vía Zendriver")
    parser.add_argument("--check-upload-session", action="store_true", help="Verificar sesión cookies en TikTok Studio")
    parser.add_argument("--inspect-studio-posts", action="store_true", help="Auditar vistas y elegibilidad FYP en TikTok Studio")
    parser.add_argument("--video", default="", help="Ruta al archivo MP4 a subir")
    parser.add_argument("--caption-file", default="", help="Ruta al archivo UTF-8 con descripción y hashtags")
    parser.add_argument("--visibility", default="public", choices=["public", "friends", "private"], help="Privacidad del video")
    parser.add_argument("--allow-comments", default="1", help="Permitir comentarios (1|0)")
    parser.add_argument("--allow-duet", default="1", help="Permitir dúos (1|0)")
    parser.add_argument("--allow-stitch", default="1", help="Permitir stitch/pegar (1|0)")
    parser.add_argument("--playlist", default="", help="Nombre opcional de Lista de Reproducción (Playlist) en TikTok Studio")
    parser.add_argument("--dry-run", default="0", help="Simular subida sin pulsar Publicar (1=sí, 0=no)")
    parser.add_argument("--live-goal-desc", default="", help="Descripción opcional para activar LIVE Goal nativo de TikTok")
    parser.add_argument("--live-goal-subgoals", default="", help="JSON opcional de subgoals [{id,type,target}] para LIVE Goal nativo")
    parser.add_argument("--set-live-goal", action="store_true", help="Activar, actualizar o fijar en vivo el LIVE Goal nativo de una sesión activa")
    parser.add_argument("--cancel-live-goal", action="store_true", help="Cancelar/ocultar en vivo el LIVE Goal nativo de una sesión activa")
    parser.add_argument("--check-violations", action="store_true", help="Consultar infracciones activas, historial y Standing Score de la cuenta TikTok")
    parser.add_argument("--public-stats", action="store_true", help="Consultar seguidores/likes/videos de un @handle sin gastar RapidAPI (usa --cookies si se proveen)")
    parser.add_argument("--light", action="store_true", help="Modo ligero (menos peticiones) para monitoreo en vivo de infracciones y score")
    parser.add_argument("--light-mode", default="0", help="Modo ligero (1|0) compatible con p9x-vpnd")
    args = parser.parse_args()

    cpath = args.cookies.strip() or None
    tfile = args.token_file.strip() or None

    if args.daemon_heartbeat:
        if args.room_id and args.stream_id:
            run_heartbeat_loop(
                args.room_id,
                args.stream_id,
                session_id=args.session_id,
                cookies_path=cpath,
                device_id=args.device_id.strip(),
                install_id=args.install_id.strip(),
            )
        return

    if args.cleanup_stale:
        print(json.dumps({"cleaned": cleanup_stale_sessions()}, ensure_ascii=False))
        return

    if args.quota:
        from rapidapi_quota import _reset_epoch, format_quota, read_quota

        snap = read_quota()
        print(json.dumps({
            "quota": snap,
            "reset_epoch": _reset_epoch(snap),
            "formatted": format_quota(snap),
            "heartbeat_interval_sec": compute_heartbeat_interval_sec(snap),
        }, ensure_ascii=False))
        return

    if args.streamlabs_auth_start:
        from streamlabs_client import generate_pkce_pair

        print(json.dumps({"ok": True, **generate_pkce_pair()}, ensure_ascii=False))
        return

    if args.streamlabs_auth_exchange:
        from streamlabs_client import exchange_code_for_token

        token = exchange_code_for_token(args.code, args.verifier)
        print(json.dumps({"ok": True, "oauth_token": token}, ensure_ascii=False))
        return

    if args.streamlabs_categories:
        from streamlabs_client import StreamlabsClient, load_token_from_file

        if not tfile:
            raise ValueError("Falta --token-file para buscar categorías de Streamlabs.")
        token = load_token_from_file(tfile)
        cats = StreamlabsClient(token).search_categories(args.query)
        print(json.dumps({"ok": True, "categories": cats}, ensure_ascii=False))
        return

    if args.public_stats:
        clean_h = args.handle.strip().lstrip("@")
        stats = fetch_public_profile_stats(clean_h, cookies_path=cpath)
        if not stats:
            print(json.dumps({
                "valid": False,
                "authenticated": False,
                "can_stream": False,
                "account": clean_h,
                "status_text": "No se pudo leer el perfil de TikTok",
                "error": f"No se encontró el conteo de seguidores para @{clean_h}",
            }, ensure_ascii=False))
        else:
            print(json.dumps({
                "valid": True,
                "authenticated": False,
                "can_stream": False,
                "account": clean_h,
                **stats,
                "status_text": f"Perfil verificado ({stats['followers_count']} seguidores)",
            }, ensure_ascii=False))
        return

    if args.verify:
        print(json.dumps(
            verify_session(
                cookies_path=cpath,
                handle=args.handle.strip() or None,
                auth_mode=args.auth_mode,
                token_file=tfile,
            ),
            ensure_ascii=False,
        ))
        return

    if args.check_upload_session:
        from tiktok_uploader import check_upload_session

        if not cpath:
            print(json.dumps({"ok": False, "authenticated": False, "code": "cookies_missing", "error": "Falta --cookies para comprobar TikTok Studio."}, ensure_ascii=False))
            return
        print(json.dumps(
            check_upload_session(cookies_path=cpath, handle=args.handle.strip()),
            ensure_ascii=False,
        ))
        return

    if args.inspect_studio_posts:
        from tiktok_uploader import inspect_studio_posts

        if not cpath:
            print(json.dumps({"ok": False, "code": "cookies_missing", "error": "Falta --cookies para auditar TikTok Studio."}, ensure_ascii=False))
            return
        print(json.dumps(
            inspect_studio_posts(cookies_path=cpath, handle=args.handle.strip()),
            ensure_ascii=False,
        ))
        return

    if args.upload_video:
        from tiktok_uploader import upload_video_to_tiktok

        if not cpath:
            print(json.dumps({"ok": False, "code": "cookies_missing", "error": "Falta --cookies para subir video a TikTok."}, ensure_ascii=False))
            return
        if not args.video.strip():
            print(json.dumps({"ok": False, "code": "video_missing", "error": "Falta --video con la ruta del MP4."}, ensure_ascii=False))
            return
        caption_text = args.title or ""
        playlist_name = str(args.playlist or "").strip()
        if args.caption_file.strip():
            cap_path = Path(args.caption_file.strip())
            if cap_path.exists():
                caption_text = cap_path.read_text(encoding="utf-8", errors="replace").strip()
            # Compatibilidad con whitelist estricta de p9x-vpnd: si --caption-file está presente, --title puede transportar el nombre de la playlist
            if not playlist_name and args.title and str(args.title).strip():
                playlist_name = str(args.title).strip()
        is_dry = str(args.dry_run or "0").strip().lower() in ("1", "true", "yes")
        allow_c = str(args.allow_comments or "1").strip().lower() not in ("0", "false", "no")
        allow_d = str(args.allow_duet or "1").strip().lower() not in ("0", "false", "no")
        allow_s = str(args.allow_stitch or "1").strip().lower() not in ("0", "false", "no")
        res = upload_video_to_tiktok(
            video_path=args.video.strip(),
            cookies_path=cpath,
            caption=caption_text,
            visibility=args.visibility,
            allow_comments=allow_c,
            allow_duet=allow_d,
            allow_stitch=allow_s,
            playlist=playlist_name,
            dry_run=is_dry,
            handle=args.handle.strip(),
        )
        print(json.dumps(res, ensure_ascii=False))
        return

    if args.check_violations:
        is_light = bool(args.light) or str(args.light_mode or "0").strip().lower() in ("1", "true", "yes")
        print(json.dumps(
            check_account_safety(
                cookies_path=cpath,
                room_id=args.room_id.strip(),
                light=is_light,
            ),
            ensure_ascii=False,
        ))
        return

    if args.set_live_goal or args.cancel_live_goal:
        parsed_sg = None
        if args.live_goal_subgoals.strip():
            try:
                parsed_sg = json.loads(args.live_goal_subgoals.strip())
            except Exception:
                parsed_sg = None
        res = update_session_live_goal(
            session_id=args.session_id,
            cookies_path=cpath,
            description=args.live_goal_desc.strip(),
            subgoals=parsed_sg,
            cancel=bool(args.cancel_live_goal),
        )
        print(json.dumps(res, ensure_ascii=False))
        return

    if args.create:
        parsed_sg = None
        if args.live_goal_subgoals.strip():
            try:
                parsed_sg = json.loads(args.live_goal_subgoals.strip())
            except Exception:
                parsed_sg = None
        res = create_live_room(
            title=args.title or None,
            topic_id=args.topic,
            cookies_path=cpath,
            session_id=args.session_id,
            listen_port=args.listen_port,
            listen_host=args.listen_host,
            fps=args.fps,
            resolution=args.resolution,
            auth_mode=args.auth_mode,
            token_file=tfile,
            category=args.category,
            audience_type=args.audience_type,
            live_goal_desc=args.live_goal_desc.strip(),
            live_goal_subgoals=parsed_sg,
        )
        print(json.dumps(res, ensure_ascii=False))
        return

    if args.proxy_only:
        end_live_room(session_id=args.session_id, cookies_path=cpath, token_file=tfile)
        try:
            pid, listen_url = start_sei_proxy(
                args.proxy_only,
                session_id=args.session_id,
                listen_port=args.listen_port,
                listen_host=args.listen_host,
                fps=args.fps,
                resolution=args.resolution,
            )
            _wait_for_proxy_listen(pid, int(args.listen_port), _paths_for(args.session_id)["proxy_log"], timeout=12.0)
        except Exception:
            end_live_room(session_id=args.session_id, cookies_path=cpath, token_file=tfile)
            raise
        print(json.dumps({
            "status": "proxy_ready",
            "proxy_url": listen_url,
            "listen_port": args.listen_port,
            "proxy_pid": pid,
        }))
        return

    if args.end:
        end_live_room(session_id=args.session_id, cookies_path=cpath, token_file=tfile)
        print(json.dumps({"status": "ended", "session_id": _safe_id(args.session_id)}))
        return

    if args.status:
        paths = _paths_for(args.session_id)
        if paths["session_file"].exists():
            try:
                data = json.loads(paths["session_file"].read_text(encoding="utf-8"))
            except Exception:
                data = {}
            port = int(data.get("listen_port") or args.listen_port or 19350)
            data["proxy_alive"] = _pid_alive(paths["proxy_pid"])
            data["heartbeat_alive"] = _pid_alive(paths["heartbeat_pid"])
            data["listen_port_open"] = _is_tcp_listening(port)
            print(json.dumps(data, ensure_ascii=False))
        else:
            print(json.dumps({"status": "no_active_session", "proxy_alive": False, "heartbeat_alive": False, "listen_port_open": False}))
        return


if __name__ == "__main__":
    main()
