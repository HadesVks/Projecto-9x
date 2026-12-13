#!/usr/bin/env node
/**
 * Render Suspense & Epic Moments transparent alpha overlays (Remotion 4)
 *
 * CLI Contract:
 *   node /home/hades/Proyectos/Projecto-9x/remotion_studio/render_suspense_pack.mjs \
 *     --spec <spec.json> --out-dir <dir> [--concurrency 2] [--codec vp9|prores] [--rebuild-bundle]
 *
 * Output (last line of stdout, valid JSON):
 *   {"ok": true, "hook_overlay": "...", "outro_overlay": "...", "codec": "vp9_alpha",
 *    "intro_sec": 3.2, "outro_sec": 2.4, "render_sec": 18.4}
 */

import crypto from "node:crypto";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { bundle } from "@remotion/bundler";
import { openBrowser, renderMedia, selectComposition } from "@remotion/renderer";

const __filename = fileURLToPath(import.meta.url);
const __dirname = path.dirname(__filename);
const STUDIO_DIR = __dirname;
const ENTRY_POINT = path.join(STUDIO_DIR, "src", "index.ts");
const BUNDLE_CACHE_DIR = path.join(STUDIO_DIR, ".bundle_suspense_cache");
const FINGERPRINT_FILE = path.join(BUNDLE_CACHE_DIR, ".fingerprint");

const DEFAULT_CHROME_CANDIDATES = [
  process.env.REMOTION_CHROME_BIN || "",
  "/home/hades/.cache/ms-playwright/chromium-1255/chrome-linux64/chrome",
  "/usr/bin/chromium",
  "/usr/bin/chromium-browser",
  "/usr/bin/google-chrome",
];

function parseArgs(argv) {
  const opts = {
    spec: "",
    outDir: "",
    concurrency: 4,
    codec: "vp9",
    rebuildBundle: false,
  };
  for (let i = 0; i < argv.length; i++) {
    const arg = argv[i];
    if (arg === "--spec" && argv[i + 1]) {
      opts.spec = argv[++i];
    } else if (arg.startsWith("--spec=")) {
      opts.spec = arg.slice("--spec=".length);
    } else if (arg === "--out-dir" && argv[i + 1]) {
      opts.outDir = argv[++i];
    } else if (arg.startsWith("--out-dir=")) {
      opts.outDir = arg.slice("--out-dir=".length);
    } else if (arg === "--concurrency" && argv[i + 1]) {
      opts.concurrency = Math.max(1, Math.min(6, parseInt(argv[++i], 10) || 2));
    } else if (arg.startsWith("--concurrency=")) {
      opts.concurrency = Math.max(1, Math.min(6, parseInt(arg.slice("--concurrency=".length), 10) || 2));
    } else if (arg === "--codec" && argv[i + 1]) {
      opts.codec = String(argv[++i]).trim().toLowerCase();
    } else if (arg.startsWith("--codec=")) {
      opts.codec = arg.slice("--codec=".length).trim().toLowerCase();
    } else if (arg === "--rebuild-bundle") {
      opts.rebuildBundle = true;
    }
  }
  return opts;
}

function findChromeExecutable() {
  for (const candidate of DEFAULT_CHROME_CANDIDATES) {
    if (candidate && fs.existsSync(candidate)) {
      return candidate;
    }
  }
  const pwDir = "/home/hades/.cache/ms-playwright";
  try {
    if (fs.existsSync(pwDir)) {
      for (const entry of fs.readdirSync(pwDir)) {
        if (!entry.startsWith("chromium-")) continue;
        for (const sub of ["chrome-linux64/chrome", "chrome-linux/chrome"]) {
          const full = path.join(pwDir, entry, sub);
          if (fs.existsSync(full)) return full;
        }
      }
    }
  } catch {
    // ignore scan errors
  }
  return null;
}

function computeSourceFingerprint() {
  const hash = crypto.createHash("sha256");
  const files = [
    path.join(STUDIO_DIR, "package.json"),
    path.join(STUDIO_DIR, "src", "index.ts"),
    path.join(STUDIO_DIR, "src", "Root.tsx"),
    path.join(STUDIO_DIR, "src", "SuspensePack.tsx"),
    path.join(STUDIO_DIR, "src", "DynamicShort.tsx"),
    path.join(STUDIO_DIR, "src", "components", "RemocnKit.tsx"),
  ];
  for (const f of files) {
    hash.update(path.basename(f));
    if (fs.existsSync(f)) {
      hash.update(fs.readFileSync(f));
    }
  }
  return hash.digest("hex");
}

async function ensureBundle(forceRebuild = false) {
  const fingerprint = computeSourceFingerprint();
  if (
    !forceRebuild &&
    fs.existsSync(path.join(BUNDLE_CACHE_DIR, "index.html")) &&
    fs.existsSync(FINGERPRINT_FILE)
  ) {
    const cached = fs.readFileSync(FINGERPRINT_FILE, "utf8").trim();
    if (cached === fingerprint) {
      return BUNDLE_CACHE_DIR;
    }
  }

  const tmpDir = `${BUNDLE_CACHE_DIR}.tmp_${process.pid}_${Date.now()}`;
  try {
    await bundle({
      entryPoint: ENTRY_POINT,
      outDir: tmpDir,
      enableCaching: true,
      symlinkPublicDir: true,
    });
    fs.writeFileSync(path.join(tmpDir, ".fingerprint"), `${fingerprint}\n`, "utf8");
    fs.rmSync(BUNDLE_CACHE_DIR, { recursive: true, force: true });
    fs.renameSync(tmpDir, BUNDLE_CACHE_DIR);
    return BUNDLE_CACHE_DIR;
  } catch (err) {
    fs.rmSync(tmpDir, { recursive: true, force: true });
    throw err;
  }
}

function normalizeSpec(raw) {
  const mode = raw.mode === "epic_moments" ? "epic_moments" : "story_arc";
  const suspenseLevel =
    raw.suspenseLevel === "normal" || raw.suspenseLevel === "extreme"
      ? raw.suspenseLevel
      : "high";
  const fps = Math.max(15, Math.min(60, Math.round(Number(raw.fps) || 30)));
  const introSecRaw = Number(raw.introSec);
  const outroSecRaw = Number(raw.outroSec);
  const introSec = Number.isFinite(introSecRaw) && introSecRaw > 0.5 ? Math.min(15, introSecRaw) : 2.8;
  const outroSec = Number.isFinite(outroSecRaw) && outroSecRaw > 0.5 ? Math.min(15, outroSecRaw) : 2.0;
  const part = Math.max(1, Math.round(Number(raw.part) || 1));
  const totalParts = Math.max(0, Math.round(Number(raw.totalParts) || 0));
  const suspenseScore = Math.max(0, Math.min(100, Math.round(Number(raw.suspenseScore ?? 85))));

  const defaultNextLabel =
    mode === "story_arc" && !(totalParts > 0 && part >= totalParts)
      ? `Parte ${part + 1}`
      : "";

  return {
    mode,
    suspenseLevel,
    seriesTitle: String(raw.seriesTitle || "").trim(),
    part,
    totalParts,
    suspenseScore,
    hookText: String(raw.hookText || "NADIE ESPERABA LO QUE OCURRIÓ DESPUÉS").trim(),
    prevRecap: String(raw.prevRecap || "").trim(),
    cliffhangerQuestion: String(raw.cliffhangerQuestion || "Continuará...").trim(),
    nextLabel: String(raw.nextLabel || defaultNextLabel).trim(),
    introSec: Number(introSec.toFixed(3)),
    outroSec: Number(outroSec.toFixed(3)),
    fps,
  };
}

function makeFastAlphaFfmpegOverride({ targetFps, upscaleTo1080, isVp9 }) {
  return ({ type, args }) => {
    const out = [...args];
    const isEncoderPass = out.includes("libvpx-vp9") || out.includes("prores_ks");
    if (!isEncoderPass) return out;

    if (upscaleTo1080) {
      const vfIdx = out.indexOf("-vf");
      const scaleFilter = "scale=1080:1920:flags=lanczos";
      if (vfIdx !== -1 && out[vfIdx + 1]) {
        out[vfIdx + 1] = `${out[vfIdx + 1]},${scaleFilter}`;
      } else {
        out.splice(out.length - 1, 0, "-vf", scaleFilter);
      }
    }

    if (targetFps && targetFps > 0 && type === "pre-stitcher") {
      out.splice(out.length - 1, 0, "-r", String(targetFps));
    }

    if (isVp9) {
      const vIdx = out.indexOf("libvpx-vp9");
      if (vIdx !== -1) {
        const extra = [];
        if (!out.includes("-deadline")) extra.push("-deadline", "realtime");
        if (!out.includes("-cpu-used")) extra.push("-cpu-used", "8");
        if (!out.includes("-row-mt")) extra.push("-row-mt", "1");
        if (!out.includes("-threads")) extra.push("-threads", "4");
        if (extra.length > 0) {
          out.splice(vIdx + 1, 0, ...extra);
        }
      }
    }
    return out;
  };
}

async function renderOverlay({
  serveUrl,
  compositionId,
  inputProps,
  outputLocation,
  browser,
  concurrency,
  codecChoice,
  targetFps,
  renderScale,
}) {
  const composition = await selectComposition({
    serveUrl,
    id: compositionId,
    inputProps,
    puppeteerInstance: browser,
    logLevel: "error",
  });

  const upscaleTo1080 = renderScale < 0.999;

  if (codecChoice === "prores") {
    await renderMedia({
      composition,
      serveUrl,
      codec: "prores",
      proResProfile: "4444",
      imageFormat: "png",
      pixelFormat: "yuva444p10le",
      scale: renderScale,
      outputLocation,
      inputProps,
      puppeteerInstance: browser,
      concurrency,
      muted: true,
      overwrite: true,
      ffmpegOverride: makeFastAlphaFfmpegOverride({
        targetFps,
        upscaleTo1080,
        isVp9: false,
      }),
      logLevel: "error",
    });
    return;
  }

  await renderMedia({
    composition,
    serveUrl,
    codec: "vp9",
    imageFormat: "png",
    pixelFormat: "yuva420p",
    crf: 26,
    scale: renderScale,
    outputLocation,
    inputProps,
    puppeteerInstance: browser,
    concurrency,
    muted: true,
    overwrite: true,
    ffmpegOverride: makeFastAlphaFfmpegOverride({
      targetFps,
      upscaleTo1080,
      isVp9: true,
    }),
    logLevel: "error",
  });
}

async function main() {
  const startedAt = Date.now();
  const opts = parseArgs(process.argv.slice(2));

  if (!opts.spec || !opts.outDir) {
    throw new Error("Uso: render_suspense_pack.mjs --spec <spec.json> --out-dir <dir>");
  }

  const specPath = path.resolve(opts.spec);
  if (!fs.existsSync(specPath)) {
    throw new Error(`No existe spec.json: ${specPath}`);
  }

  const outDir = path.resolve(opts.outDir);
  fs.mkdirSync(outDir, { recursive: true });

  const rawSpec = JSON.parse(fs.readFileSync(specPath, "utf8"));
  const spec = normalizeSpec(rawSpec);
  const codecChoice = opts.codec === "prores" ? "prores" : "vp9";
  const ext = codecChoice === "prores" ? "mov" : "webm";
  const codecTag = codecChoice === "prores" ? "prores_4444_alpha" : "vp9_alpha";

  const hookPath = path.join(outDir, `hook_overlay.${ext}`);
  const outroPath = path.join(outDir, `outro_overlay.${ext}`);

  const serveUrl = await ensureBundle(opts.rebuildBundle);
  const browserExecutable = findChromeExecutable();

  // Fast HADES CPU profile: render Chromium at 720x1280 @ 20fps, stitcher Lanczos-upscales to 1080x1920 @ spec.fps
  const renderFps = Math.min(spec.fps, 20);
  const renderScale = 2 / 3;
  const renderProps = { ...spec, fps: renderFps };

  let browser = null;
  try {
    browser = await openBrowser("chrome", {
      browserExecutable,
      chromiumOptions: { gl: "angle-egl" },
      logLevel: "error",
    });

    await renderOverlay({
      serveUrl,
      compositionId: "SuspenseHookIntro",
      inputProps: renderProps,
      outputLocation: hookPath,
      browser,
      concurrency: opts.concurrency,
      codecChoice,
      targetFps: spec.fps,
      renderScale,
    });

    await renderOverlay({
      serveUrl,
      compositionId: "SuspenseCliffhangerCard",
      inputProps: renderProps,
      outputLocation: outroPath,
      browser,
      concurrency: opts.concurrency,
      codecChoice,
      targetFps: spec.fps,
      renderScale,
    });
  } finally {
    if (browser) {
      try {
        await browser.close({ silent: true });
      } catch {
        // ignore close errors
      }
    }
  }

  const renderSec = Number(((Date.now() - startedAt) / 1000).toFixed(2));
  const result = {
    ok: true,
    hook_overlay: hookPath,
    outro_overlay: outroPath,
    codec: codecTag,
    intro_sec: spec.introSec,
    outro_sec: spec.outroSec,
    render_sec: renderSec,
  };
  process.stdout.write(`${JSON.stringify(result)}\n`);
}

main().catch((err) => {
  const message = err && err.message ? String(err.message) : String(err);
  process.stderr.write(`[render_suspense_pack] ERROR: ${message}\n`);
  process.stdout.write(`${JSON.stringify({ ok: false, error: message })}\n`);
  process.exit(1);
});
