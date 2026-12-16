#!/usr/bin/env python3
"""Google Flow (flow.google.com) VTuber clip generator via Playwright.

Generates a policy-safe 9:16 studio anchor image in-project (0 credits via Nano Banana 2.1)
if needed, then generates 9:16 vertical Frames-to-Video clips locked to that Start/End
anchor and normalizes every clip to 720x1280 @ 24fps H.264 silent for Projecto-9x.
"""

import argparse
import json
import os
import subprocess
import sys
import time
from pathlib import Path
from playwright.sync_api import sync_playwright

DEFAULT_FFMPEG_BIN = "/usr/bin/ffmpeg"
DEFAULT_CHROME_BIN = "/home/hades/.cache/ms-playwright/chromium-1255/chrome-linux64/chrome"


def resolve_ffmpeg_bin() -> str:
    env_bin = os.environ.get("P9X_FFMPEG_BIN", "").strip()
    if env_bin:
        if Path(env_bin).is_file() and os.access(env_bin, os.X_OK):
            return env_bin
        raise FileNotFoundError(f"P9X_FFMPEG_BIN no existe o no es ejecutable: {env_bin}")
    for candidate in (DEFAULT_FFMPEG_BIN, "/usr/local/bin/ffmpeg"):
        if Path(candidate).is_file() and os.access(candidate, os.X_OK):
            return candidate
    raise FileNotFoundError(f"FFmpeg no encontrado en {DEFAULT_FFMPEG_BIN} ni /usr/local/bin/ffmpeg")


def resolve_chrome_bin() -> str:
    env_bin = os.environ.get("P9X_CHROME_BIN", "").strip()
    if env_bin:
        if Path(env_bin).is_file() and os.access(env_bin, os.X_OK):
            return env_bin
        raise FileNotFoundError(f"P9X_CHROME_BIN no existe o no es ejecutable: {env_bin}")
    for candidate in (DEFAULT_CHROME_BIN, "/usr/bin/google-chrome-stable", "/usr/bin/chromium"):
        if Path(candidate).is_file() and os.access(candidate, os.X_OK):
            return candidate
    raise FileNotFoundError(f"Chrome/Chromium no encontrado en {DEFAULT_CHROME_BIN}")


def _launch_chromium(p):
    return p.chromium.launch(
        headless=True,
        executable_path=resolve_chrome_bin(),
        args=["--disable-blink-features=AutomationControlled", "--no-sandbox"],
    )

DEFAULT_COOKIES = "/home/hades/Proyectos/Projecto-9x/data/google_flow_cookies.json"
DEFAULT_PLAN = "/home/hades/Proyectos/Projecto-9x/data/vtuber_flow_plan.json"
DEFAULT_ANCHOR = "/home/hades/Proyectos/Projecto-9x/data/vtuber_anchor.png"
DEFAULT_OUT_DIR = "/home/hades/Proyectos/Projecto-9x/dance_party/vtuber_profiles/default"
DEFAULT_PROJECT_URL = "https://flow.google.com/project/2c449ee0-a68e-4ef2-a669-4a946e2df7e2"
FLOW_HOME_URL = "https://flow.google.com/"
USER_AGENT = (
    "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 "
    "(KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36"
)


def load_playwright_cookies(cookies_path: str) -> list[dict]:
    with open(cookies_path, "r", encoding="utf-8") as f:
        raw = json.load(f)
    pw_cookies = []
    same_site_map = {
        "no_restriction": "None",
        "lax": "Lax",
        "strict": "Strict",
    }
    for c in raw:
        name = c.get("name")
        value = c.get("value")
        domain = c.get("domain")
        if not name or value is None or not domain:
            continue
        item = {
            "name": name,
            "value": str(value),
            "domain": domain,
            "path": c.get("path", "/"),
            "httpOnly": bool(c.get("httpOnly", False)),
            "secure": bool(c.get("secure", False)),
        }
        raw_ss = c.get("sameSite")
        if isinstance(raw_ss, str) and raw_ss.lower() in same_site_map:
            mapped_ss = same_site_map[raw_ss.lower()]
            if mapped_ss == "None" and not item["secure"]:
                item["sameSite"] = "Lax"
            else:
                item["sameSite"] = mapped_ss
        if not c.get("session") and c.get("expirationDate"):
            item["expires"] = float(c["expirationDate"])
        pw_cookies.append(item)
    return pw_cookies


def detect_blocker(page) -> str | None:
    url = page.url.lower()
    if "accounts.google.com" in url or "servicelogin" in url:
        return f"Google login/auth redirect: {page.url}"
    if "sorry/index" in url or "captcha" in url:
        return f"CAPTCHA/anti-bot URL: {page.url}"
    try:
        body_text = page.inner_text("body")[:4000].lower()
    except Exception:
        body_text = ""
    for kw in (
        "unusual traffic",
        "i'm not a robot",
        "verify you are human",
        "recaptcha",
        "not enough credits",
        "out of credits",
        "insufficient credits",
    ):
        if kw in body_text:
            return f"Blocker detected in page text: {kw}"
    return None


def normalize_clip(input_path: str, output_path: str) -> None:
    Path(output_path).parent.mkdir(parents=True, exist_ok=True)
    cmd = [
        resolve_ffmpeg_bin(), "-y", "-i", input_path,
        "-vf", "scale=720:1280:force_original_aspect_ratio=increase,crop=720:1280,fps=24,format=yuv420p",
        "-an", "-c:v", "libx264", "-preset", "veryfast", "-crf", "20",
        "-movflags", "+faststart",
        output_path,
    ]
    res = subprocess.run(cmd, capture_output=True, text=True)
    if res.returncode != 0:
        raise RuntimeError(f"FFmpeg normalization failed: {res.stderr[-500:]}")


def ensure_direct_mode(page) -> None:
    close_btn = page.locator('button[aria-label="Close"]')
    if close_btn.count() > 0 and close_btn.first.is_visible():
        close_btn.first.click()
        page.wait_for_timeout(600)

    fa = page.locator('button[aria-label="Flow Agent"]')
    if fa.count() > 0 and "spark_off" not in (fa.first.inner_text() or ""):
        fa.first.click()
        page.wait_for_timeout(800)


def configure_image_mode_9_16(page) -> None:
    ensure_direct_mode(page)
    page.locator('button[aria-label="Settings trigger"]').first.click()
    page.wait_for_timeout(800)
    page.get_by_text("Image", exact=True).first.click()
    page.wait_for_timeout(500)
    # Aspect ratio dropdown in Image mode (default 16:9)
    overlay = page.locator(".cdk-overlay-container")
    ratio_btn = overlay.locator('button:has-text("16:9"), button:has-text("9:16"), button:has-text("1:1")').first
    if ratio_btn.count() > 0 and "9:16" not in (ratio_btn.inner_text() or ""):
        ratio_btn.click()
        page.wait_for_timeout(500)
        page.get_by_text("9:16", exact=True).first.click()
        page.wait_for_timeout(400)
    overlay.get_by_text("x1", exact=True).first.click()
    page.wait_for_timeout(300)
    page.keyboard.press("Escape")
    page.wait_for_timeout(500)


def configure_video_frames_mode(page, model_name: str) -> None:
    ensure_direct_mode(page)
    page.locator('button[aria-label="Settings trigger"]').first.click()
    page.wait_for_timeout(800)
    page.get_by_text("Video", exact=True).first.click()
    page.wait_for_timeout(400)
    page.get_by_text("Frames", exact=True).first.click()
    page.wait_for_timeout(400)
    page.get_by_text("9:16", exact=True).first.click()
    page.wait_for_timeout(300)
    page.get_by_text("720p", exact=True).first.click()
    page.wait_for_timeout(300)
    page.get_by_text("x1", exact=True).first.click()
    page.wait_for_timeout(300)

    if model_name:
        model_btn = page.locator('button[aria-label="Select model family"]')
        if model_btn.count() > 0 and model_name not in (model_btn.first.inner_text() or ""):
            model_btn.first.click()
            page.wait_for_timeout(500)
            page.get_by_text(model_name, exact=True).first.click()
            page.wait_for_timeout(500)

    # Print credit cost for visibility
    try:
        lines = [ln.strip() for ln in page.inner_text("body").splitlines() if "credit" in ln.lower()]
        if lines:
            print(f"[settings] {model_name}: {lines[-1]}")
    except Exception:
        pass

    page.keyboard.press("Escape")
    page.wait_for_timeout(500)


def create_safe_anchor(args) -> int:
    with open(args.plan, "r", encoding="utf-8") as f:
        plan = json.load(f)
    prompt = plan["visual_identity_bible"]["anchor_generation_fallback_prompt"]
    cookies = load_playwright_cookies(args.cookies)

    with sync_playwright() as p:
        browser = _launch_chromium(p)
        context = browser.new_context(
            viewport={"width": 1440, "height": 900},
            user_agent=USER_AGENT,
            locale="en-US",
        )
        context.add_cookies(cookies)
        page = context.new_page()
        page.goto(args.project_url, wait_until="domcontentloaded", timeout=60000)
        page.wait_for_timeout(4000)

        blocker = detect_blocker(page)
        if blocker:
            page.screenshot(path="/tmp/flow_blocker.png")
            print(f"[BLOCKER] {blocker}", file=sys.stderr)
            browser.close()
            return 2

        configure_image_mode_9_16(page)
        box = page.locator('div[role="textbox"][aria-label="What do you want to create?"]').first
        box.click()
        page.keyboard.press("Control+A")
        page.keyboard.press("Backspace")
        box.fill(prompt)
        page.wait_for_timeout(500)
        page.locator('button[aria-label="Start generation"]').first.click()
        print("[anchor] Submitted safe 9:16 anchor generation (0 credits)...")

        # Wait up to 90s for image tile to render in project
        deadline = time.time() + 90
        while time.time() < deadline:
            page.wait_for_timeout(4000)
            imgs = page.evaluate("""() => Array.from(document.querySelectorAll('img'))
                .filter(i => i.naturalWidth >= 400 && i.naturalHeight >= 600)
                .map(i => ({src: i.src, w: i.naturalWidth, h: i.naturalHeight}))""")
            if imgs:
                print(f"[anchor] Generated anchor image ready: {imgs[0]['w']}x{imgs[0]['h']}")
                break

        page.screenshot(path="/tmp/flow_safe_anchor.png")
        print("[anchor] Saved preview screenshot to /tmp/flow_safe_anchor.png")
        browser.close()
    return 0


def attach_project_anchor(page, slot_label: str) -> None:
    """Select the generated safe anchor image from the project's Images picker."""
    btn = page.locator(f'button:has-text("{slot_label}")').first
    btn.click()
    page.wait_for_timeout(1200)

    overlay = page.locator(".cdk-overlay-container")
    # Click "Images" filter inside modal if visible
    imgs_tab = overlay.locator('button:has-text("Images")')
    if imgs_tab.count() > 0 and imgs_tab.first.is_visible():
        imgs_tab.first.click()
        page.wait_for_timeout(800)

    # Select first asset item in the list
    # In Flow's Select a frame image modal, items appear in the left list or grid with thumbnails
    picked = False
    for sel in (
        ".cdk-overlay-container img",
        '.cdk-overlay-container [role="option"]',
        '.cdk-overlay-container [role="listitem"]',
    ):
        loc = page.locator(sel)
        if loc.count() > 0 and loc.first.is_visible():
            loc.first.click()
            page.wait_for_timeout(800)
            picked = True
            break

    if not picked:
        page.screenshot(path=f"/tmp/flow_picker_empty_{slot_label.lower()}.png")
        raise RuntimeError(f"No anchor image found in project picker for {slot_label}")

    add_btn = overlay.locator('button:has-text("Add to prompt")').first
    if add_btn.count() > 0 and add_btn.is_visible():
        add_btn.click()
        page.wait_for_timeout(1000)

    backdrop = page.locator(".cdk-overlay-backdrop-showing")
    if backdrop.count() > 0:
        try:
            backdrop.first.wait_for(state="hidden", timeout=5000)
        except Exception:
            page.keyboard.press("Escape")
            page.wait_for_timeout(500)


def download_video_bytes(context, video_url: str, dest_path: str) -> None:
    resp = context.request.get(video_url, timeout=120000)
    if not resp.ok:
        raise RuntimeError(f"Failed to download {video_url}: HTTP {resp.status}")
    Path(dest_path).write_bytes(resp.body())


def list_grid_media_boxes(page) -> list[dict]:
    """Return sorted bounding boxes of finished media tiles in the grid (top-left first)."""
    return page.evaluate("""() => {
        const els = Array.from(document.querySelectorAll('img, video'));
        const seen = [];
        const boxes = [];
        for (const el of els) {
            const r = el.getBoundingClientRect();
            if (r.width < 100 || r.height < 150 || r.top < 60 || r.left < 180) continue;
            if (el.tagName === 'IMG' && (!el.complete || el.naturalWidth === 0)) continue;
            if (el.tagName === 'VIDEO' && el.readyState === 0) continue;
            const style = window.getComputedStyle(el);
            if (style && style.filter && style.filter.includes('blur')) continue;
            // Deduplicate overlapping img+video in same card
            const cx = r.left + r.width / 2;
            const cy = r.top + r.height / 2;
            if (seen.some(s => Math.abs(s.x - cx) < 30 && Math.abs(s.y - cy) < 30)) continue;
            seen.push({x: cx, y: cy});
            boxes.push({x: cx, y: cy, top: Math.round(r.top / 40) * 40, left: r.left, tag: el.tagName});
        }
        boxes.sort((a, b) => (a.top - b.top) || (a.left - b.left));
        return boxes;
    }""")


def capture_video_at_index(page, context, index: int, dest_raw_path: str) -> bool:
    """Click the Videos tab and click the Nth (0=newest) video tile to capture/download its MP4."""
    captured_urls: list[str] = []

    def on_resp(resp):
        u = resp.url
        ct = (resp.headers.get("content-type") or "").lower()
        if ("video/" in ct or ".mp4" in u.lower() or "flow-content.google/video" in u.lower()) and "landing_" not in u and "banners/" not in u:
            if u not in captured_urls:
                captured_urls.append(u)

    page.on("response", on_resp)
    try:
        v_nav = page.locator('button:has-text("Videos")').first
        if v_nav.count() > 0 and v_nav.is_visible():
            v_nav.click()
            page.wait_for_timeout(1500)

        boxes = list_grid_media_boxes(page)
        print(f"[capture] Found {len(boxes)} video tiles in Videos grid; clicking index {index}")
        if index >= len(boxes):
            raise RuntimeError(f"Requested video tile index {index}, only {len(boxes)} found")
        box = boxes[index]
        page.mouse.click(box["x"], box["y"])
        page.wait_for_timeout(3500)

        dom_srcs = page.evaluate(
            "() => Array.from(document.querySelectorAll('video, video source'))"
            ".map(v => v.src || v.currentSrc || '').filter(Boolean)"
        )
        for s in dom_srcs:
            if s not in captured_urls and "landing_" not in s and "banners/" not in s:
                captured_urls.append(s)

        if captured_urls:
            print(f"[capture] Found video URL: {captured_urls[-1][:120]}")
            download_video_bytes(context, captured_urls[-1], dest_raw_path)
            page.keyboard.press("Escape")
            page.wait_for_timeout(800)
            return True

        dl_btn = page.locator('button[aria-label*="Download" i], button:has-text("Download"), button:has-text("download")').first
        if dl_btn.count() > 0 and dl_btn.is_visible():
            with page.expect_download(timeout=60000) as dl_info:
                dl_btn.click()
            dl_info.value.save_as(dest_raw_path)
            page.keyboard.press("Escape")
            page.wait_for_timeout(800)
            return True

        page.screenshot(path="/tmp/flow_detail_debug.png")
        print("[warn] Could not find video URL or Download button in detail view (/tmp/flow_detail_debug.png)")
        page.keyboard.press("Escape")
        page.wait_for_timeout(500)
        return False
    finally:
        page.remove_listener("response", on_resp)


def capture_newest_video(page, context, dest_raw_path: str) -> bool:
    return capture_video_at_index(page, context, 0, dest_raw_path)


def download_batch_cmd(args) -> int:
    """Download the newest N videos in order (comma-separated filenames, index 0 = newest)."""
    names = [x.strip() for x in args.download_batch.split(",") if x.strip()]
    cookies = load_playwright_cookies(args.cookies)
    out_dir = Path(args.out_dir)
    out_dir.mkdir(parents=True, exist_ok=True)

    with sync_playwright() as p:
        browser = _launch_chromium(p)
        context = browser.new_context(
            viewport={"width": 1440, "height": 900},
            user_agent=USER_AGENT,
            locale="en-US",
            accept_downloads=True,
        )
        context.add_cookies(cookies)
        page = context.new_page()
        page.goto(args.project_url, wait_until="domcontentloaded", timeout=60000)
        page.wait_for_timeout(4500)

        for idx, fname in enumerate(names):
            raw_path = f"/tmp/flow_raw_{Path(fname).stem}.mp4"
            out_path = out_dir / fname
            if capture_video_at_index(page, context, idx, raw_path):
                normalize_clip(raw_path, str(out_path))
                print(f"[ok] Saved & normalized {out_path} ({out_path.stat().st_size} bytes)")
            else:
                print(f"[err] Failed to capture index {idx} ({fname})", file=sys.stderr)
        browser.close()
    return 0


def download_latest_cmd(args) -> int:
    cookies = load_playwright_cookies(args.cookies)
    out_dir = Path(args.out_dir)
    out_dir.mkdir(parents=True, exist_ok=True)
    out_path = out_dir / args.download_latest
    raw_path = f"/tmp/flow_raw_{Path(args.download_latest).stem}.mp4"

    with sync_playwright() as p:
        browser = _launch_chromium(p)
        context = browser.new_context(
            viewport={"width": 1440, "height": 900},
            user_agent=USER_AGENT,
            locale="en-US",
            accept_downloads=True,
        )
        context.add_cookies(cookies)
        page = context.new_page()
        page.goto(args.project_url, wait_until="domcontentloaded", timeout=60000)
        page.wait_for_timeout(4000)
        ok = capture_newest_video(page, context, raw_path)
        browser.close()

    if not ok:
        return 1
    normalize_clip(raw_path, str(out_path))
    print(f"[ok] Downloaded & normalized {out_path} ({out_path.stat().st_size} bytes)")
    return 0


def probe_flow(cookies_path: str, url: str, screenshot_path: str) -> None:
    cookies = load_playwright_cookies(cookies_path)
    print(f"[probe] Loaded {len(cookies)} cookies")
    with sync_playwright() as p:
        browser = _launch_chromium(p)
        context = browser.new_context(
            viewport={"width": 1440, "height": 900},
            user_agent=USER_AGENT,
            locale="en-US",
        )
        context.add_cookies(cookies)
        page = context.new_page()
        page.goto(url, wait_until="domcontentloaded", timeout=60000)
        page.wait_for_timeout(5000)
        print(f"[probe] Final URL: {page.url}")
        print(f"[probe] Title: {page.title()}")
        print(f"[probe] Blocker check: {detect_blocker(page)}")
        page.screenshot(path=screenshot_path, full_page=False)
        browser.close()


def count_loaded_media_tiles(page) -> int:
    return len(list_grid_media_boxes(page))


def generate_clips(args) -> int:
    with open(args.plan, "r", encoding="utf-8") as f:
        plan = json.load(f)

    out_dir = Path(args.out_dir or plan.get("output_dir", DEFAULT_OUT_DIR))
    out_dir.mkdir(parents=True, exist_ok=True)

    clips = sorted(plan.get("clips", []), key=lambda c: c.get("priority", 999))
    if args.only:
        allowed = {x.strip() for x in args.only.split(",") if x.strip()}
        clips = [c for c in clips if c["id"] in allowed]
    if args.max_clips > 0:
        clips = clips[: args.max_clips]

    cookies = load_playwright_cookies(args.cookies)
    generated = []
    skipped = []
    failed = []

    with sync_playwright() as p:
        browser = _launch_chromium(p)
        context = browser.new_context(
            viewport={"width": 1440, "height": 900},
            user_agent=USER_AGENT,
            locale="en-US",
            accept_downloads=True,
        )
        context.add_cookies(cookies)
        page = context.new_page()

        target_url = args.project_url or FLOW_HOME_URL
        print(f"[flow] Opening {target_url} ...")
        page.goto(target_url, wait_until="domcontentloaded", timeout=60000)
        page.wait_for_timeout(5000)

        blocker = detect_blocker(page)
        if blocker:
            page.screenshot(path="/tmp/flow_blocker.png")
            print(f"[BLOCKER] {blocker} (screenshot: /tmp/flow_blocker.png)", file=sys.stderr)
            browser.close()
            return 2

        configure_video_frames_mode(page, args.model)

        for clip in clips:
            clip_id = clip["id"]
            out_path = out_dir / clip["filename"]
            if out_path.exists() and out_path.stat().st_size > 10000 and not args.force:
                print(f"[skip] {clip_id} already exists at {out_path}")
                skipped.append(clip_id)
                continue

            # Ensure we are on All media view before submitting
            all_nav = page.locator('button:has-text("All media")').first
            if all_nav.count() > 0 and all_nav.is_visible():
                all_nav.click()
                page.wait_for_timeout(1000)

            tiles_before = count_loaded_media_tiles(page)
            failed_before = page.locator("text=Failed").count()
            print(f"\n[gen] Starting {clip_id} ({clip['state']}) -> {out_path.name} (tiles_before={tiles_before})")

            if clip.get("use_anchor", True):
                attach_project_anchor(page, "Start")
                if args.lock_end_frame:
                    attach_project_anchor(page, "End")

            prompt_text = clip["prompt"].replace("yellow strap top", "yellow scoop-neck top")
            box = page.locator('div[role="textbox"][aria-label="What do you want to create?"]').first
            box.click()
            page.keyboard.press("Control+A")
            page.keyboard.press("Backspace")
            box.fill(prompt_text)
            page.wait_for_timeout(400)

            page.locator('button[aria-label="Start generation"]').first.click()
            page.wait_for_timeout(2000)
            print(f"[gen] Submitted {clip_id}, waiting up to {args.timeout}s ...")

            start_ts = time.time()
            deadline = start_ts + args.timeout
            clip_ready = False
            clip_failed = False
            while time.time() < deadline:
                blocker = detect_blocker(page)
                if blocker:
                    page.screenshot(path="/tmp/flow_blocker.png")
                    print(f"[BLOCKER] {blocker} (screenshot: /tmp/flow_blocker.png)", file=sys.stderr)
                    browser.close()
                    return 2

                if page.locator("text=Failed").count() > failed_before:
                    page.screenshot(path=f"/tmp/flow_failed_{clip_id}.png")
                    print(f"[warn] Clip {clip_id} failed in Flow UI (screenshot saved)", file=sys.stderr)
                    clip_failed = True
                    break

                if (time.time() - start_ts) >= 25 and count_loaded_media_tiles(page) > tiles_before:
                    clip_ready = True
                    break

                page.wait_for_timeout(4000)

            if clip_failed:
                failed.append(clip_id)
                continue

            if not clip_ready:
                page.screenshot(path=f"/tmp/flow_timeout_{clip_id}.png")
                print(f"[warn] Timed out waiting for {clip_id} (screenshot saved)", file=sys.stderr)
                failed.append(clip_id)
                continue

            page.wait_for_timeout(2000)
            raw_path = f"/tmp/flow_raw_{clip_id}.mp4"
            print(f"[download] Capturing {clip_id} -> {raw_path}")
            if not capture_newest_video(page, context, raw_path):
                failed.append(clip_id)
                continue

            print(f"[ffmpeg] Normalizing {clip_id} -> {out_path}")
            normalize_clip(raw_path, str(out_path))
            generated.append(clip_id)
            print(f"[ok] {clip_id} ready ({out_path.stat().st_size} bytes)")

        browser.close()

    print(f"\n[summary] generated={generated} skipped={skipped} failed={failed}")
    return 0 if (generated or skipped) else 1


def main() -> int:
    parser = argparse.ArgumentParser(description="Google Flow VTuber clip generator")
    parser.add_argument("--probe", action="store_true", help="Probe Google Flow session & UI")
    parser.add_argument("--create-safe-anchor", action="store_true", help="Generate 0-credit safe 9:16 anchor in project")
    parser.add_argument("--download-latest", default="", help="Download newest video in project as <filename>")
    parser.add_argument("--download-batch", default="", help="Download newest N videos as comma-separated filenames")
    parser.add_argument("--generate", action="store_true", help="Generate planned VTuber clips")
    parser.add_argument("--url", default=FLOW_HOME_URL, help="Probe target URL")
    parser.add_argument("--project-url", default=DEFAULT_PROJECT_URL, help="Existing Flow project URL")
    parser.add_argument("--cookies", default=DEFAULT_COOKIES, help="Path to cookies JSON")
    parser.add_argument("--plan", default=DEFAULT_PLAN, help="Path to vtuber_flow_plan.json")
    parser.add_argument("--out-dir", default=DEFAULT_OUT_DIR, help="Output directory")
    parser.add_argument("--model", default="Omni 1.2 Flash", help="Flow video model name")
    parser.add_argument("--only", default="", help="Comma-separated clip IDs to generate")
    parser.add_argument("--max-clips", type=int, default=0, help="Max clips to generate (0=all)")
    parser.add_argument("--timeout", type=int, default=240, help="Per-clip generation timeout (s)")
    parser.add_argument("--lock-end-frame", action="store_true", help="Also set End frame to anchor")
    parser.add_argument("--force", action="store_true", help="Overwrite existing normalized clips")
    parser.add_argument("--screenshot", default="/tmp/flow_probe.png", help="Probe screenshot path")
    args = parser.parse_args()

    if args.probe:
        probe_flow(args.cookies, args.url, args.screenshot)
        return 0
    if args.create_safe_anchor:
        return create_safe_anchor(args)
    if args.download_latest:
        return download_latest_cmd(args)
    if args.download_batch:
        return download_batch_cmd(args)
    if args.generate:
        return generate_clips(args)

    parser.print_help()
    return 0


if __name__ == "__main__":
    sys.exit(main())
