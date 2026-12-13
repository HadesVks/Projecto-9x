#!/usr/bin/env python3
"""
dailymotion_scraper.py — Buscador y verificador rápido de series/novelas en Dailymotion (Projecto 9x)

Combina:
1. API pública REST `https://api.dailymotion.com/videos` para descubrimiento rápido sin API key.
2. Verificación paralela contra `https://www.dailymotion.com/player/metadata/video/<id>` para:
   - Descartar videos eliminados (DM002 / 410), privados o bloqueados antes de mostrarlos.
   - Detectar la resolución real máxima disponible (1080p, 720p, 480p, 380p).
   - Confirmar idioma detectado en audio (`detected_language`), formato 9:16 vertical y subtítulos.
"""
import argparse
from concurrent.futures import ThreadPoolExecutor
import json
import re
import urllib.parse
import urllib.request

DM_API_URL = "https://api.dailymotion.com/videos"
DM_META_URL = "https://www.dailymotion.com/player/metadata/video/{vid}"
UA = "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/126.0.0.0 Safari/537.36"

DM_URL_RE = re.compile(
    r"^https?://(?:www\.|m\.)?(?:dailymotion\.com/(?:video|embed/video)/|dai\.ly/)([a-zA-Z0-9]+)",
    re.IGNORECASE,
)


def extract_dailymotion_id(url_or_id: str) -> str:
    s = str(url_or_id or "").strip()
    if not s:
        return ""
    m = DM_URL_RE.match(s)
    if m:
        return m.group(1)
    if re.fullmatch(r"x[a-zA-Z0-9]{4,14}", s):
        return s
    return ""


def _http_get_json(url: str, timeout: float = 8.0) -> dict:
    req = urllib.request.Request(url, headers={"User-Agent": UA, "Accept": "application/json"})
    with urllib.request.urlopen(req, timeout=timeout) as resp:
        return json.loads(resp.read().decode("utf-8", errors="ignore"))


def probe_video_metadata(vid: str, base_item: dict | None = None) -> dict | None:
    """Verifica disponibilidad real y extrae calidades HLS, idioma de audio y relación de aspecto."""
    clean_id = extract_dailymotion_id(vid) or str(vid or "").strip()
    if not clean_id:
        return None
    try:
        meta = _http_get_json(DM_META_URL.format(vid=urllib.parse.quote(clean_id)), timeout=6.5)
    except Exception:
        return None

    if not isinstance(meta, dict) or meta.get("error"):
        return None
    if meta.get("private") or meta.get("is_password_protected"):
        return None

    sformats = meta.get("stream_formats") or {}
    heights = sorted([int(k) for k in sformats.keys() if str(k).isdigit()])
    qualities = meta.get("qualities") or {}
    if not heights and not qualities:
        return None
    max_q = heights[-1] if heights else 480

    base = base_item or {}
    ar = float(meta.get("aspect_ratio") or base.get("aspect_ratio") or 1.7778)
    is_vertical = ar <= 0.85
    dur = int(meta.get("duration") or base.get("duration") or 0)
    if dur <= 0:
        return None

    thumbs = meta.get("thumbnails") or {}
    thumb_url = (
        base.get("thumbnail_480_url")
        or thumbs.get("480")
        or thumbs.get("360")
        or thumbs.get("240")
        or ""
    )
    owner_obj = meta.get("owner") or {}
    owner_name = (
        base.get("owner.screenname")
        or owner_obj.get("screenname")
        or owner_obj.get("username")
        or "Dailymotion"
    )
    subs_data = ((meta.get("subtitles") or {}).get("data")) or {}
    sub_langs = list(subs_data.keys()) if isinstance(subs_data, dict) else []
    lang = str(meta.get("detected_language") or meta.get("language") or base.get("language") or "").lower()

    title = str(meta.get("title") or base.get("title") or f"Video {clean_id}").strip()
    clean_title = re.sub(r"\s+", " ", title)

    return {
        "id": clean_id,
        "platform": "dailymotion",
        "title": clean_title,
        "url": f"https://www.dailymotion.com/video/{clean_id}",
        "duration_sec": dur,
        "views_total": int(base.get("views_total") or 0),
        "owner": str(owner_name),
        "thumbnail_url": str(thumb_url),
        "aspect_ratio": round(ar, 4),
        "is_vertical": is_vertical,
        "max_quality": max_q,
        "available_qualities": heights,
        "language": lang,
        "has_subs": len(sub_langs) > 0,
        "sub_langs": sub_langs,
    }


def search_dailymotion(
    query: str,
    sort: str = "visited",
    min_minutes: int = 25,
    limit: int = 12,
    vertical_only: bool = False,
) -> dict:
    q = str(query or "").strip() or "drama chino doblado español completo"
    valid_sort = sort if sort in ("visited", "trending", "recent", "relevance") else "visited"
    limit = max(1, min(25, int(limit or 12)))
    min_minutes = max(0, min(180, int(min_minutes or 0)))
    fetch_limit = min(40, max(limit * 2 + 4, 18))

    params = {
        "search": q,
        "sort": valid_sort,
        "limit": str(fetch_limit),
        "private": "0",
        "password_protected": "0",
        "fields": "id,title,duration,views_total,aspect_ratio,language,url,owner.screenname,thumbnail_480_url",
    }
    if min_minutes > 0:
        params["longer_than"] = str(min_minutes)

    api_url = f"{DM_API_URL}?{urllib.parse.urlencode(params)}"
    try:
        raw = _http_get_json(api_url, timeout=10.0)
    except Exception as exc:
        return {"ok": False, "items": [], "error": f"Error consultando API de Dailymotion: {exc}"}

    candidates = raw.get("list") or []
    if not candidates:
        return {"ok": True, "query": q, "items": [], "total_candidates": 0}

    with ThreadPoolExecutor(max_workers=8) as pool:
        probed = list(pool.map(lambda it: probe_video_metadata(it.get("id"), it), candidates))

    items = []
    for item in probed:
        if not item:
            continue
        if min_minutes > 0 and item["duration_sec"] < min_minutes * 60:
            continue
        if vertical_only and not item["is_vertical"]:
            continue
        items.append(item)
        if len(items) >= limit:
            break

    return {
        "ok": True,
        "query": q,
        "sort": valid_sort,
        "min_minutes": min_minutes,
        "vertical_only": bool(vertical_only),
        "total_candidates": len(candidates),
        "items": items,
    }


def main():
    parser = argparse.ArgumentParser(description="Buscador verificado de series en Dailymotion")
    parser.add_argument("--search", default="", help="Texto a buscar en Dailymotion")
    parser.add_argument("--sort", default="visited", choices=["visited", "trending", "recent", "relevance"])
    parser.add_argument("--min-minutes", type=int, default=25, help="Duración mínima en minutos")
    parser.add_argument("--limit", type=int, default=12, help="Máximo de resultados verificados")
    parser.add_argument("--vertical-only", action="store_true", help="Filtrar solo videos 9:16 verticales")
    parser.add_argument("--probe", default="", help="Verificar una URL o ID puntual de Dailymotion")
    args = parser.parse_args()

    if args.probe:
        info = probe_video_metadata(args.probe)
        if not info:
            print(json.dumps({"ok": False, "error": "Video de Dailymotion no disponible, eliminado o privado."}, ensure_ascii=False))
        else:
            print(json.dumps({"ok": True, "item": info}, ensure_ascii=False))
        return

    res = search_dailymotion(
        query=args.search,
        sort=args.sort,
        min_minutes=args.min_minutes,
        limit=args.limit,
        vertical_only=args.vertical_only,
    )
    print(json.dumps(res, ensure_ascii=False))


if __name__ == "__main__":
    main()
