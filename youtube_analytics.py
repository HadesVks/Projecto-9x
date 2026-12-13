#!/usr/bin/env python3
"""
youtube_analytics.py — Analítica real de canales y Shorts de YouTube (Hades, Angel, Itskacks).

Obtiene suscriptores, vistas totales, likes, comentarios, promedio por Short y ranking de videos:
  1. Vía YouTube Data API v3 si el token OAuth está vigente.
  2. Fallback automático sin OAuth vía `yt-dlp` + `curl_cffi` sobre el canal público (`/shorts`),
     permitiendo ver métricas reales incluso si el token OAuth Testing caducó.
"""

import argparse
import concurrent.futures
import json
import re
import subprocess
import sys
import time
from pathlib import Path

ROOT_DIR = Path(__file__).resolve().parent
if str(ROOT_DIR) not in sys.path:
    sys.path.insert(0, str(ROOT_DIR))

CREDS_FILE = Path("/home/hades/youtube_shorts_basura/config/youtube_accounts.json")
AUTO_TUNE_FILE = Path("/home/hades/youtube_shorts_basura/data/auto_tune_state.json")
CACHE_FILE = ROOT_DIR / "data" / "youtube_analytics_cache.json"
CHANNELS = ("hades", "angel", "itskacks")

FRANCHISE_PATTERNS = {
    "brawl": re.compile(r"#?brawlstars|\b(spike|crow|edgar|leon|shelly|el primo|brawl)\b", re.I),
    "fortnite": re.compile(r"#?fortnite|\b(peely|jonesy|fishstick|midas|fortnite)\b", re.I),
    "minecraft": re.compile(r"#?minecraft|\b(creeper|enderman|warden|steve|skeleton|zombie|minecraft)\b", re.I),
    "roblox": re.compile(r"#?roblox(?:doors)?|\b(screech|figure|seek|roblox noob|doors|roblox)\b", re.I),
    "poppy": re.compile(r"#?poppyplaytime|\b(catnap|huggy|mommy long legs|dogday|poppy)\b", re.I),
    "fnaf": re.compile(r"#?fnaf|\b(foxy|freddy|springtrap|chica|bonnie|fnaf)\b", re.I),
    "banban": re.compile(r"#?banban|\b(banban|jumbo josh|nabnab)\b", re.I),
    "digital": re.compile(r"#?digitalcircus|\b(pomni|jax|caine|ragatha|digital circus)\b", re.I),
    "rainbow": re.compile(r"#?rainbowfriends|\b(rainbow friends|equipo blue|atrapa a green|secreto de green|orange impostor|blue impostor)\b", re.I),
    "among": re.compile(r"#?amongus|\b(among us|among)\b", re.I),
}


def _detect_franchise(title: str) -> str:
    t = str(title or "")
    # Rainbow Friends before generic colors, Poppy before generic words
    for key in ("brawl", "fortnite", "fnaf", "poppy", "digital", "rainbow", "among", "banban", "roblox", "minecraft"):
        if FRANCHISE_PATTERNS[key].search(t):
            return key
    return "other"


def _detect_template(title: str) -> str:
    t = str(title or "").lower()
    if any(k in t for k in ("sombra", "silueta")):
        return "shadow_guess"
    if any(k in t for k in ("batalla 1v1", "duelo de poder", "duelo épico", " vs ")):
        return "power_battle"
    if any(k in t for k in ("reto visual 3x3", "escondido en 3 segundos", "entre los ")):
        return "odd_one_out"
    if "impostor" in t and ("oculto" in t or "detecta" in t):
        return "who_is_impostor"
    if any(k in t for k in ("pausa", "pausar", "atrapas", "atrapan", "frena justo", "dedos rápidos", "reflejos")):
        return "pause_challenge"
    if any(k in t for k in ("recuerdas", "recuerdan", "no parpadees", "dónde se escondió", "qué puerta estaba", "qué puerta quedó")):
        return "memory_challenge"
    if any(k in t for k in ("puerta 1", "2 puertas", "cuál puerta", "cuál abres", "encuentra a")):
        return "mystery_doors"
    if any(k in t for k in ("poder oculto", "qué poder", "secreto de", "cómo frenar", "sabe esta")):
        return "trivia_quiz"
    if " o " in t and "?" in t:
        return "would_you_rather"
    return "unknown"


def _compute_and_save_auto_tune(channels: list) -> dict:
    """
    Analiza el rendimiento real de cada canal de YouTube y genera pesos/filtros automáticos
    en auto_tune_state.json para que ai_viral_director.py ajuste nichos, plantillas y anti-duplicados.
    """
    by_channel = {}
    for ch in channels:
        cid = str(ch.get("id") or "").lower().strip()
        if not cid:
            continue
        videos = ch.get("videos") or []
        if not videos:
            continue

        avg_views = float(ch.get("avgViews") or 0)
        if avg_views <= 0:
            avg_views = sum(int(v.get("views") or 0) for v in videos) / max(1, len(videos))

        fr_stats = {}
        tpl_stats = {}
        published_titles = []

        for v in videos:
            title = str(v.get("title") or "").strip()
            if title:
                published_titles.append(title)
            views = int(v.get("views") or 0)
            likes = int(v.get("likes") or 0)
            comments = int(v.get("comments") or 0)
            perf = views + likes * 18.0 + comments * 35.0

            fr = _detect_franchise(title)
            if fr != "other":
                st = fr_stats.setdefault(fr, {"count": 0, "views": 0, "likes": 0, "comments": 0, "perf": 0.0})
                st["count"] += 1
                st["views"] += views
                st["likes"] += likes
                st["comments"] += comments
                st["perf"] += perf

            tpl = _detect_template(title)
            if tpl != "unknown":
                st = tpl_stats.setdefault(tpl, {"count": 0, "views": 0, "likes": 0, "comments": 0, "perf": 0.0})
                st["count"] += 1
                st["views"] += views
                st["likes"] += likes
                st["comments"] += comments
                st["perf"] += perf

        penalized_franchises = []
        franchise_boosts = {}
        actions = []

        for fr, st in fr_stats.items():
            c = st["count"]
            fr_avg_v = st["views"] / c
            # Penalizar fuerte si >=2 videos y promedio < 400 vistas o < 45% del promedio del canal
            if c >= 2 and (fr_avg_v < 400 or (avg_views > 0 and fr_avg_v < avg_views * 0.45)):
                penalized_franchises.append(fr)
                franchise_boosts[fr] = 18.0  # penalización fuerte (menor score = mejor)
                actions.append(f"Pausada franquicia '{fr}' (avg {round(fr_avg_v)} vistas en {c} videos vs {round(avg_views)} del canal)")
            elif c == 1 and fr_avg_v < 150:
                franchise_boosts[fr] = 8.0
                actions.append(f"Penalizada suavemente '{fr}' ({round(fr_avg_v)} vistas en 1 video)")
            elif avg_views > 0 and fr_avg_v >= avg_views * 1.15:
                franchise_boosts[fr] = -5.0
                actions.append(f"Impulsada franquicia ganadora '{fr}' (avg {round(fr_avg_v)} vistas)")
            else:
                franchise_boosts[fr] = 0.0

        template_boosts = {}
        if tpl_stats:
            avg_perf_all = sum(st["perf"] / st["count"] for st in tpl_stats.values()) / len(tpl_stats)
            ranked_tpls = sorted(tpl_stats.items(), key=lambda kv: kv[1]["perf"] / kv[1]["count"], reverse=True)
            for tpl, st in ranked_tpls:
                t_perf = st["perf"] / st["count"]
                ratio = (t_perf / avg_perf_all) if avg_perf_all > 0 else 1.0
                # Menor score = más prioridad en ai_viral_director.py (rango -8.0 a +6.0)
                boost = round(max(-8.0, min(6.0, (1.0 - ratio) * 14.0)), 2)
                template_boosts[tpl] = boost
            top_tpls = [k for k, _ in ranked_tpls[:2]]
            actions.append(f"Priorizadas plantillas top: {', '.join(top_tpls)}")

        by_channel[cid] = {
            "channelName": ch.get("name") or cid,
            "avgViews": round(avg_views),
            "engagementRate": ch.get("engagementRate") or 0.0,
            "penalizedFranchises": penalized_franchises,
            "franchiseBoosts": franchise_boosts,
            "templateBoosts": template_boosts,
            "publishedTitles": published_titles[:40],
            "actions": actions,
        }

    state = {
        "ok": True,
        "updatedAt": time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime()),
        "updatedAtEpoch": time.time(),
        "channels": by_channel,
    }
    try:
        AUTO_TUNE_FILE.parent.mkdir(parents=True, exist_ok=True)
        tmp = AUTO_TUNE_FILE.with_suffix(".json.tmp")
        tmp.write_text(json.dumps(state, ensure_ascii=False, indent=2), encoding="utf-8")
        tmp.replace(AUTO_TUNE_FILE)
    except Exception:
        pass
    return state


def _load_accounts() -> dict:
    if not CREDS_FILE.exists():
        return {}
    try:
        return json.loads(CREDS_FILE.read_text(encoding="utf-8"))
    except Exception:
        return {}


def _fetch_channel_via_ytdlp(channel_id: str, handle: str, max_videos: int = 12) -> dict:
    clean_handle = handle if not handle or handle.startswith("@") else f"@{handle}"
    url = f"https://www.youtube.com/channel/{channel_id}/shorts" if channel_id else f"https://www.youtube.com/{clean_handle}/shorts"
    cmd = [
        "yt-dlp",
        "--dump-single-json",
        "--playlist-end", str(max_videos),
        "--no-warnings",
        "--ignore-errors",
        "--skip-download",
        url,
    ]
    try:
        proc = subprocess.run(cmd, capture_output=True, text=True, timeout=45)
    except subprocess.TimeoutExpired:
        return {"ok": False, "error": "Timeout consultando canal YouTube con yt-dlp", "videos": []}
    except OSError as exc:
        return {"ok": False, "error": f"Error ejecutando yt-dlp: {exc}", "videos": []}
    raw = (proc.stdout or "").strip()
    if not raw:
        return {"ok": False, "error": (proc.stderr or "Sin respuesta de YouTube")[:200], "videos": []}
    try:
        data = json.loads(raw)
    except Exception as exc:
        return {"ok": False, "error": str(exc), "videos": []}

    subs = data.get("channel_follower_count")
    entries = data.get("entries") or []
    videos = []
    for e in entries:
        if not isinstance(e, dict):
            continue
        vid = str(e.get("id") or "").strip()
        if not vid:
            continue
        views = int(e.get("view_count") or 0)
        likes = int(e.get("like_count") or 0)
        comments = int(e.get("comment_count") or 0)
        up_date = str(e.get("upload_date") or "")
        if len(up_date) == 8:
            up_date = f"{up_date[:4]}-{up_date[4:6]}-{up_date[6:8]}"
        eng_rate = round(((likes + comments) / views) * 100.0, 2) if views > 0 else 0.0
        videos.append({
            "id": vid,
            "title": str(e.get("title") or "").strip()[:120],
            "url": f"https://www.youtube.com/shorts/{vid}",
            "thumbnail": str(e.get("thumbnail") or f"https://i.ytimg.com/vi/{vid}/hqdefault.jpg"),
            "views": views,
            "likes": likes,
            "comments": comments,
            "engagementRate": eng_rate,
            "durationSec": int(e.get("duration") or 0),
            "publishedAt": up_date,
        })

    return {
        "ok": True,
        "source": "public_ytdlp",
        "subscriberCount": int(subs) if subs is not None else None,
        "channelTitle": str(data.get("channel") or data.get("uploader") or ""),
        "videos": videos,
    }


def _collect_channel_stats(ch_key: str, acc: dict, max_videos: int = 12) -> dict:
    ch_id = str(acc.get("youtube_channel_id") or "").strip()
    handle = str(acc.get("youtube_handle") or "").strip()
    name = str(acc.get("channel_name") or ch_key.title()).strip()
    cached_subs = acc.get("subscriber_count")

    if not ch_id and not handle:
        return {
            "id": ch_key,
            "name": name,
            "handle": handle,
            "channelId": ch_id,
            "ok": False,
            "error": "Canal sin youtube_channel_id ni handle configurado.",
            "subscribers": cached_subs or 0,
            "totalViews": 0,
            "totalLikes": 0,
            "totalComments": 0,
            "avgViews": 0,
            "videoCount": 0,
            "topVideo": None,
            "videos": [],
        }

    fetched = _fetch_channel_via_ytdlp(ch_id, handle, max_videos=max_videos)
    videos = fetched.get("videos") or []
    total_views = sum(v["views"] for v in videos)
    total_likes = sum(v["likes"] for v in videos)
    total_comments = sum(v["comments"] for v in videos)
    avg_views = round(total_views / len(videos)) if videos else 0
    eng_rate = round(((total_likes + total_comments) / total_views) * 100.0, 2) if total_views > 0 else 0.0
    top_video = max(videos, key=lambda v: (v["views"], v["likes"]), default=None)
    subs = fetched.get("subscriberCount")
    if subs is None:
        subs = int(cached_subs or 0)

    return {
        "id": ch_key,
        "name": fetched.get("channelTitle") or name,
        "handle": handle,
        "channelId": ch_id,
        "ok": bool(fetched.get("ok")),
        "source": fetched.get("source", "public_ytdlp"),
        "error": fetched.get("error", ""),
        "subscribers": subs,
        "totalViews": total_views,
        "totalLikes": total_likes,
        "totalComments": total_comments,
        "avgViews": avg_views,
        "engagementRate": eng_rate,
        "videoCount": len(videos),
        "topVideo": top_video,
        "videos": videos,
    }


def get_youtube_analytics(force_refresh: bool = False, max_videos: int = 12) -> dict:
    if not force_refresh and CACHE_FILE.exists():
        try:
            cached = json.loads(CACHE_FILE.read_text(encoding="utf-8"))
            age = time.time() - float(cached.get("fetchedAtEpoch") or 0)
            if age < 600 and cached.get("channels"):
                cached["fromCache"] = True
                return cached
        except Exception:
            pass

    accounts = _load_accounts()
    results = {}
    with concurrent.futures.ThreadPoolExecutor(max_workers=3) as pool:
        futs = {
            pool.submit(_collect_channel_stats, ch, accounts.get(ch) or {}, max_videos): ch
            for ch in CHANNELS
        }
        for fut in concurrent.futures.as_completed(futs):
            ch = futs[fut]
            try:
                results[ch] = fut.result()
            except Exception as exc:
                results[ch] = {
                    "id": ch,
                    "name": ch.title(),
                    "ok": False,
                    "error": str(exc)[:200],
                    "subscribers": 0,
                    "totalViews": 0,
                    "totalLikes": 0,
                    "totalComments": 0,
                    "avgViews": 0,
                    "videoCount": 0,
                    "topVideo": None,
                    "videos": [],
                }

    ordered = [results[ch] for ch in CHANNELS if ch in results]
    totals = {
        "subscribers": sum(c.get("subscribers", 0) for c in ordered),
        "views": sum(c.get("totalViews", 0) for c in ordered),
        "likes": sum(c.get("totalLikes", 0) for c in ordered),
        "comments": sum(c.get("totalComments", 0) for c in ordered),
        "videos": sum(c.get("videoCount", 0) for c in ordered),
    }
    auto_tune = _compute_and_save_auto_tune(ordered)
    payload = {
        "ok": True,
        "fromCache": False,
        "fetchedAt": time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime()),
        "fetchedAtEpoch": time.time(),
        "totals": totals,
        "channels": ordered,
        "autoTune": auto_tune,
    }
    try:
        CACHE_FILE.parent.mkdir(parents=True, exist_ok=True)
        tmp_cache = CACHE_FILE.with_suffix(".json.tmp")
        tmp_cache.write_text(json.dumps(payload, ensure_ascii=False, indent=2), encoding="utf-8")
        tmp_cache.replace(CACHE_FILE)
    except Exception:
        pass
    return payload


def main():
    parser = argparse.ArgumentParser(description="Analítica real de canales YouTube Shorts")
    parser.add_argument("--refresh", action="store_true")
    parser.add_argument("--max-videos", type=int, default=12)
    args = parser.parse_args()
    print(json.dumps(get_youtube_analytics(force_refresh=args.refresh, max_videos=args.max_videos), ensure_ascii=False))


if __name__ == "__main__":
    main()
