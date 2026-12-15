import { describe, it } from 'node:test';
import assert from 'node:assert/strict';
import crypto from 'node:crypto';
import fs from 'node:fs';
import http from 'node:http';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { spawn } from 'node:child_process';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const ROOT = path.resolve(__dirname, '..');
const PUBLIC_DIR = path.join(ROOT, 'public');
const CHROME_BIN =
  process.env.P9X_CHROMIUM ||
  '/home/hades/.cache/ms-playwright/chromium-1255/chrome-linux64/chrome';

function sha256(filePath) {
  return crypto.createHash('sha256').update(fs.readFileSync(filePath)).digest('hex');
}

async function waitForDevToolsWs(port, timeoutMs = 8000) {
  const deadline = Date.now() + timeoutMs;
  while (Date.now() < deadline) {
    try {
      const res = await fetch(`http://127.0.0.1:${port}/json/list`);
      if (res.ok) {
        const list = await res.json();
        const target = list.find((t) => t.type === 'page' && t.webSocketDebuggerUrl);
        if (target) return target.webSocketDebuggerUrl;
      }
    } catch {}
    await new Promise((r) => setTimeout(r, 80));
  }
  throw new Error(`DevTools WebSocket no respondió en puerto ${port}`);
}

async function createCdpClient(wsUrl) {
  const ws = new WebSocket(wsUrl);
  await new Promise((resolve, reject) => {
    ws.addEventListener('open', resolve, { once: true });
    ws.addEventListener('error', reject, { once: true });
  });
  let seq = 1;
  const pending = new Map();
  const listeners = new Map();
  ws.addEventListener('message', (ev) => {
    const msg = JSON.parse(String(ev.data));
    if (msg.id && pending.has(msg.id)) {
      const { resolve, reject } = pending.get(msg.id);
      pending.delete(msg.id);
      if (msg.error) reject(new Error(msg.error.message || 'CDP error'));
      else resolve(msg.result);
    } else if (msg.method && listeners.has(msg.method)) {
      for (const fn of listeners.get(msg.method)) fn(msg.params);
    }
  });
  return {
    send(method, params = {}) {
      const id = seq++;
      ws.send(JSON.stringify({ id, method, params }));
      return new Promise((resolve, reject) => pending.set(id, { resolve, reject }));
    },
    on(method, fn) {
      if (!listeners.has(method)) listeners.set(method, []);
      listeners.get(method).push(fn);
    },
    close() {
      try { ws.close(); } catch {}
    }
  };
}

function buildFixtureServer() {
  const mime = {
    '.html': 'text/html; charset=utf-8',
    '.css': 'text/css; charset=utf-8',
    '.js': 'text/javascript; charset=utf-8',
    '.ico': 'image/x-icon',
    '.svg': 'image/svg+xml'
  };

  return http.createServer((req, res) => {
    const url = new URL(req.url, 'http://127.0.0.1');
    const p = url.pathname;

    if (p === '/favicon.ico') {
      res.writeHead(204);
      res.end();
      return;
    }

    if (p === '/vendor/chart.umd.min.js' || p === '/vendor/lucide.min.js') {
      res.writeHead(200, { 'content-type': 'text/javascript; charset=utf-8' });
      res.end('');
      return;
    }

    if (p === '/test-harness') {
      const indexHtml = fs.readFileSync(path.join(PUBLIC_DIR, 'index.html'), 'utf8');
      const startIdx = indexHtml.indexOf('<header class="header">');
      const endIdx = indexHtml.indexOf('<!-- Studio Shell:');
      assert(startIdx > 0 && endIdx > startIdx, 'No se pudo extraer header + #view-hub desde public/index.html');
      const hubBlock = indexHtml.slice(startIdx, endIdx);
      const spriteMatch = indexHtml.match(/<svg xmlns="http:\/\/www\.w3\.org\/2000\/svg" class="svg-sprite"[\s\S]*?<\/svg>/);
      const html = `<!DOCTYPE html>
<html lang="es" data-backend="rust">
<head>
  <meta charset="UTF-8">
  <meta name="viewport" content="width=device-width, initial-scale=1.0">
  <title>Command Center Harness</title>
  <link rel="stylesheet" href="/style.css">
  <link rel="stylesheet" href="/studio.css">
</head>
<body>
  ${spriteMatch ? spriteMatch[0] : ''}
  <div class="app-container">
    ${hubBlock}
    <div id="studioShell" class="studio-shell" style="display:none;">
      <nav id="studioSidebar" class="nav-tabs"></nav>
      <main class="studio-main">
        <div id="toolGuideBanner" class="workspace-intro" style="display:none;"></div>
        <section id="tab-platform-home" class="tab-panel"><div id="platformHomeContainer"></div></section>
        <section id="tab-streams" class="tab-panel"><div class="card"><h3>Directos</h3></div></section>
        <section id="tab-warmup" class="tab-panel"><div class="card"><h3>Warmup</h3></div></section>
      </main>
    </div>
  </div>
  <script src="/lib/anime.min.js"></script>
  <script src="/motion.js"></script>
  <script src="/hub_ui.js"></script>
</body>
</html>`;
      res.writeHead(200, { 'content-type': 'text/html; charset=utf-8', 'cache-control': 'no-cache, must-revalidate' });
      res.end(html);
      return;
    }

    const safeRel = path.normalize(p).replace(/^(\.\.(\/|\\|$))+/, '').replace(/^\/+/, '');
    const filePath = path.join(PUBLIC_DIR, safeRel);
    if (filePath.startsWith(PUBLIC_DIR) && fs.existsSync(filePath) && fs.statSync(filePath).isFile()) {
      const ext = path.extname(filePath);
      res.writeHead(200, { 'content-type': mime[ext] || 'application/octet-stream' });
      fs.createReadStream(filePath).pipe(res);
      return;
    }

    res.writeHead(404, { 'content-type': 'application/json' });
    res.end(JSON.stringify({ ok: false, error: 'not_found' }));
  });
}

describe('Command Center Overview & anime.js Motion Engine', () => {
  it('aloja anime.js v3.2.2 localmente en ruta única public/lib/anime.min.js con integridad verificada', () => {
    const libPath = path.join(PUBLIC_DIR, 'lib', 'anime.min.js');
    const legacyVendorPath = path.join(PUBLIC_DIR, 'vendor', 'anime.min.js');
    assert.equal(fs.existsSync(libPath), true, 'public/lib/anime.min.js debe existir');
    assert.equal(fs.existsSync(legacyVendorPath), false, 'public/vendor/anime.min.js duplicado debe estar consolidado');
    const expectedHash = 'b5ce1be3c3f530f192e0f2571d1942846096d66119cbada34bfdc912c4873f35';
    assert.equal(sha256(libPath), expectedHash);
    const header = fs.readFileSync(libPath, 'utf8').slice(0, 120);
    assert.match(header, /anime\.js v3\.2\.2/);
  });

  it('valida Centro de Mando, anime.js, prefers-reduced-motion, tema oscuro/claro y 0 overflow en Chromium', async () => {
    assert.equal(fs.existsSync(CHROME_BIN), true, `Chromium local requerido en ${CHROME_BIN}`);

    const server = buildFixtureServer();
    await new Promise((resolve) => server.listen(0, '127.0.0.1', resolve));
    const port = server.address().port;
    const tmpProfile = fs.mkdtempSync(path.join(os.tmpdir(), 'p9x-cmd-ui-test-'));
    const debugPort = 22000 + Math.floor(Math.random() * 18000);

    const chromeArgs = [
      '--headless=new',
      '--no-first-run',
      '--no-default-browser-check',
      '--disable-background-networking',
      '--disable-extensions',
      `--user-data-dir=${tmpProfile}`,
      `--remote-debugging-port=${debugPort}`
    ];
    if (process.getuid && process.getuid() === 0) chromeArgs.push('--no-sandbox');
    chromeArgs.push('about:blank');

    const chrome = spawn(CHROME_BIN, chromeArgs, { stdio: 'ignore', detached: true });
    let cdp = null;

    const fixturePayload = {
      accounts: [
        { id: 'tt-1', platform: 'tiktok', handle: 'creador_tt', name: 'Creador TT' },
        { id: 'yt-1', platform: 'youtube', handle: 'canal_yt', name: 'Canal YT' },
        { id: 'fb-1', platform: 'facebook', handle: 'pagina_fb', name: 'Página FB' }
      ],
      streams: [
        { id: 'st-1', platform: 'tiktok', status: 'running', config: { accountId: 'tt-1', mode: 'dance_party' } }
      ],
      monitors: [{ id: 'm-1', enabled: true, status: 'watching' }],
      growth: { targets: [{ handle: 'creador_tt', currentFollowers: 420, goalFollowers: 1000, autopilot: { enabled: true } }], publishHistory: [1, 2] },
      kidsShorts: { totalProduced: 5, producedToday: 1, videos: [1, 2, 3], settings: { enabled: true, schedule: [{ enabled: true }] } },
      facebook: { summary: { totalFollowers: 1200, activeAutopilots: 1, totalPublished: 4 } },
      analytics: { today: { usd: 14.5, coins: 2900 } },
      vpn: { connected: true, country: 'US', exitIp: '198.51.100.10' },
      warmup: {
        enabled: true,
        accounts: [
          {
            accountId: 'tt-1',
            handle: 'creador_tt',
            enabled: true,
            useVpn: true,
            sessionsToday: 1,
            sessionsPerDay: 2,
            inCooldown: true,
            cooldownReason: 'captcha_required',
            lastError: 'captcha_required: desafío pendiente',
            lastRunMetrics: { effectiveRoute: 'vpn' }
          }
        ]
      }
    };

    try {
      const wsUrl = await waitForDevToolsWs(debugPort);
      cdp = await createCdpClient(wsUrl);
      await cdp.send('Page.enable');
      await cdp.send('Runtime.enable');
      await cdp.send('Network.enable');

      const consoleErrors = [];
      const networkErrors = [];
      cdp.on('Runtime.exceptionThrown', (ev) => {
        consoleErrors.push(ev.exceptionDetails?.text || 'exception');
      });
      cdp.on('Runtime.consoleAPICalled', (ev) => {
        if (ev.type === 'error') {
          consoleErrors.push((ev.args || []).map((a) => a.value || a.description).join(' '));
        }
      });
      cdp.on('Network.responseReceived', (ev) => {
        if (ev.response.status >= 400) {
          networkErrors.push(`${ev.response.status} ${ev.response.url}`);
        }
      });

      for (const reducedMotion of ['no-preference', 'reduce']) {
        await cdp.send('Emulation.setEmulatedMedia', {
          features: [{ name: 'prefers-reduced-motion', value: reducedMotion }]
        });

        for (const [width, height] of [[1440, 900], [390, 844]]) {
          await cdp.send('Emulation.setDeviceMetricsOverride', {
            width,
            height,
            deviceScaleFactor: 1,
            mobile: width === 390
          });

          const loadPromise = new Promise((resolve) => cdp.on('Page.loadEventFired', resolve));
          await cdp.send('Page.navigate', { url: `http://127.0.0.1:${port}/test-harness` });
          await loadPromise;

          for (const theme of ['dark', 'light']) {
            const evalRes = await cdp.send('Runtime.evaluate', {
              awaitPromise: true,
              returnByValue: true,
              expression: `(async () => {
                const data = ${JSON.stringify(fixturePayload)};
                window.Projecto9xHub.init({
                  switchTabRaw: (tab) => {
                    const map = { war3d: 'streams' };
                    const id = 'tab-' + (map[tab] || tab);
                    document.querySelectorAll('.tab-panel').forEach((p) => p.classList.toggle('active', p.id === id));
                  },
                  getState: () => ({
                    accounts: data.accounts,
                    streams: data.streams,
                    monitors: data.monitors
                  })
                });
                window.Projecto9xHub.updateData({
                  growth: data.growth,
                  kidsShorts: data.kidsShorts,
                  facebook: data.facebook,
                  analytics: data.analytics,
                  vpn: data.vpn,
                  warmup: data.warmup
                });
                window.Projecto9xHub.setTheme(${JSON.stringify(theme)});
                window.Projecto9xHub.openPlatform('tiktok', 'streams');
                window.Projecto9xHub.openPlatform('system', 'warmup');
                window.Projecto9xHub.openHome();
                await new Promise((r) => setTimeout(r, ${reducedMotion === 'reduce' ? 40 : 620}));

                const parseRgb = (str) => {
                  const m = String(str).match(/rgba?\\((\\d+),\\s*(\\d+),\\s*(\\d+)/);
                  return m ? [Number(m[1]), Number(m[2]), Number(m[3])] : [0, 0, 0];
                };
                const lum = ([r, g, b]) => {
                  const s = [r, g, b].map((v) => {
                    const c = v / 255;
                    return c <= 0.03928 ? c / 12.92 : Math.pow((c + 0.055) / 1.055, 2.4);
                  });
                  return 0.2126 * s[0] + 0.7152 * s[1] + 0.0722 * s[2];
                };
                const ratio = (fg, bg) => {
                  const l1 = lum(parseRgb(fg));
                  const l2 = lum(parseRgb(bg));
                  return (Math.max(l1, l2) + 0.05) / (Math.min(l1, l2) + 0.05);
                };

                const titleEl = document.querySelector('.cmd-hero-title');
                const subEl = document.querySelector('.cmd-hero-subtitle');
                const heroEl = document.querySelector('.cmd-hero');
                const heroBg = getComputedStyle(heroEl).backgroundColor;
                const titleContrast = ratio(getComputedStyle(titleEl).color, heroBg);
                const subContrast = ratio(getComputedStyle(subEl).color, heroBg);

                const overflow = Math.max(document.documentElement.scrollWidth, document.body.scrollWidth) - window.innerWidth;
                const hiddenByOpacity = Array.from(document.querySelectorAll('#view-hub .cmd-hero, #view-hub .cmd-kpi-card, #view-hub .cmd-platform-card, #view-hub .cmd-ops-card'))
                  .filter((el) => parseFloat(getComputedStyle(el).opacity) < 0.95).length;

                return {
                  animeVersion: window.Projecto9xMotion?.getEngineVersion?.(),
                  reduced: window.Projecto9xMotion?.isReducedMotion?.(),
                  activeChannels: window.Projecto9xMotion?.getActiveChannels?.() || [],
                  theme: document.documentElement.dataset.theme,
                  overflow,
                  hiddenByOpacity,
                  titleContrast: Number(titleContrast.toFixed(2)),
                  subContrast: Number(subContrast.toFixed(2)),
                  kpiLive: document.getElementById('hubKpiLive')?.textContent?.trim(),
                  kpiWarmup: document.getElementById('cmdKpiWarmup')?.textContent?.trim(),
                  vpnBadge: document.getElementById('cmdVpnBadge')?.textContent?.trim(),
                  liveFeedText: document.getElementById('cmdLiveFeedList')?.textContent || '',
                  warmupText: document.getElementById('cmdWarmupSummaryList')?.textContent || ''
                };
              })()`
            });

            const check = evalRes.result.value;
            assert.match(String(check.animeVersion || ''), /^3\.2\./);
            assert.equal(check.reduced, reducedMotion === 'reduce');
            if (reducedMotion === 'reduce') {
              assert.deepEqual(check.activeChannels, []);
            }
            assert.equal(check.theme, theme);
            assert.ok(check.overflow <= 1, `${width}x${height} ${theme} ${reducedMotion}: overflow ${check.overflow}px`);
            assert.equal(check.hiddenByOpacity, 0, `${width}x${height} ${theme}: elementos atascados con opacity < 0.95`);
            assert.ok(check.titleContrast >= 4.5, `${theme}: contraste título ${check.titleContrast} < 4.5`);
            assert.ok(check.subContrast >= 4.5, `${theme}: contraste subtítulo ${check.subContrast} < 4.5`);
            assert.equal(check.kpiLive, '1');
            assert.equal(check.kpiWarmup, '0 / 1');
            assert.match(check.vpnBadge, /VPN(?:\s*\(Solo TikTok\))?:\s*US/);
            assert.match(check.liveFeedText, /Creador TT/);
            assert.match(check.warmupText, /captcha_required/);
          }
        }
      }

      assert.deepEqual(consoleErrors, [], `Errores de consola: ${consoleErrors.join('; ')}`);
      assert.deepEqual(networkErrors, [], `Errores de red: ${networkErrors.join('; ')}`);
    } finally {
      if (cdp) cdp.close();
      if (chrome.pid) {
        try { process.kill(-chrome.pid, 'SIGKILL'); } catch {}
      }
      if (chrome.exitCode === null) {
        await Promise.race([
          new Promise((resolve) => chrome.once('exit', resolve)),
          new Promise((resolve) => setTimeout(resolve, 1500))
        ]);
      }
      server.close();
      await fs.promises.rm(tmpProfile, { recursive: true, force: true, maxRetries: 10, retryDelay: 100 });
    }
  });

  it('valida todas las vistas operativas en tema oscuro/claro, Dance Party 7 estilos, Shorts 6 vistas, Warmup, Escape modal y 0 overflow en Chromium', async () => {
    assert.equal(fs.existsSync(CHROME_BIN), true, `Chromium local requerido en ${CHROME_BIN}`);

    const nowMs = Date.now();
    const future3h = new Date(nowMs + 3 * 3600 * 1000).toISOString();
    const warmupSnapshot = {
      enabled: true,
      activeHoursStart: 8,
      activeHoursEnd: 23,
      withinActiveHours: true,
      activeSession: null,
      growthBusy: false,
      accounts: [
        {
          accountId: 'acc-tt-1',
          handle: 'creador_tt',
          enabled: true,
          useVpn: true,
          intensity: 'normal',
          sessionsToday: 1,
          sessionsPerDay: 2,
          durationSec: 300,
          followersCount: 420,
          inCooldown: true,
          cooldownReason: 'captcha_required',
          cooldownUntil: future3h,
          lastError: 'captcha_required: verificación activa en sesión de prueba',
          lastRunMetrics: {
            requestedRoute: 'vpn',
            effectiveRoute: 'vpn',
            durationSec: 15,
            found: 3,
            attempted: 2,
            confirmed: 1,
            code: 'captcha_required'
          }
        }
      ],
      logs: [{ ts: new Date(nowMs).toISOString(), level: 'warn', handle: 'creador_tt', msg: 'Cooldown CAPTCHA detectado' }]
    };

    const bootstrapFixture = {
      backend: 'rust',
      vaapi: { available: true, device: '/dev/dri/renderD128' },
      accounts: [
        { id: 'acc-tt-1', platform: 'tiktok', name: 'Creador TT', handle: 'creador_tt', authMethod: 'cookies', status: 'ok' },
        { id: 'acc-yt-1', platform: 'youtube', name: 'Canal YT', handle: 'canal_yt', authMethod: 'rtmp', status: 'ok' },
        { id: 'acc-fb-1', platform: 'facebook', name: 'Página FB', handle: 'pagina_fb', authMethod: 'rtmp', status: 'ok' }
      ],
      streams: [],
      monitors: [],
      radar: [],
      alerts: { rules: [], gifs: [], sounds: [], tts: { enabled: false }, targets: [] },
      growth: {
        targets: [{ id: 'gt-1', accountId: 'acc-tt-1', handle: 'creador_tt', currentFollowers: 420, goalFollowers: 1000, autopilot: { enabled: true } }],
        clips: [],
        publishHistory: []
      },
      kidsShorts: {
        totalProduced: 4,
        producedToday: 1,
        isProducing: false,
        settings: { enabled: true, schedule: [{ time: '13:30', enabled: true, channel: 'hades', template: 'auto' }] },
        channels: [
          { id: 'hades', channelName: 'Hades Kids', niche: 'Cuentos', voice: 'es', connected: false, oauthExpired: true, lastOAuthError: 'Token expirado de prueba' }
        ],
        characters: [],
        templates: ['auto'],
        videos: [],
        logs: [],
        antiBot: { structuredHistoryCount: 4, structuredHistoryMax: 600, quotaBlockedCount: 0 }
      },
      facebook: { pages: [], campaigns: [], history: [], summary: { totalFollowers: 1200, activeAutopilots: 1, totalPublished: 3 } },
      analytics: { today: { usd: 9.5, coins: 1900 }, sessions: [], schedules: [], hallOfFame: [] },
      vpn: { connected: true, active: true, country: 'US', exitIp: '198.51.100.42', profiles: [] },
      safety: { accounts: [], activeAlerts: 0 },
      roblox: { connected: false, links: [], queue: [], tracks: [] },
      voiceStudio: { voices: [], cloned: [], history: [] }
    };

    const mime = {
      '.html': 'text/html; charset=utf-8',
      '.css': 'text/css; charset=utf-8',
      '.js': 'text/javascript; charset=utf-8',
      '.ico': 'image/x-icon',
      '.png': 'image/png',
      '.svg': 'image/svg+xml'
    };

    const fullServer = http.createServer((req, res) => {
      const url = new URL(req.url, 'http://127.0.0.1');
      const p = url.pathname;

      if (p === '/favicon.ico') { res.writeHead(204); res.end(); return; }
      if (p === '/vendor/chart.umd.min.js' || p === '/vendor/lucide.min.js') {
        res.writeHead(200, { 'content-type': 'text/javascript; charset=utf-8' });
        res.end('');
        return;
      }
      if (p === '/api/overlay/events') {
        res.writeHead(200, { 'content-type': 'text/event-stream', 'cache-control': 'no-cache' });
        res.write('event: overlay_init\ndata: {"target":"all","rules":[]}\n\n');
        return;
      }
      if (p === '/overlay' || p === '/overlay/' || p === '/overlay.html') {
        res.writeHead(200, { 'content-type': 'text/html; charset=utf-8', 'cache-control': 'no-cache, must-revalidate' });
        fs.createReadStream(path.join(PUBLIC_DIR, 'overlay.html')).pipe(res);
        return;
      }
      if (p === '/api/events') {
        res.writeHead(200, { 'content-type': 'text/event-stream', 'cache-control': 'no-cache' });
        res.write('event: ping\ndata: {}\n\n');
        return;
      }
      if (p === '/api/auth/status') {
        res.writeHead(200, { 'content-type': 'application/json' });
        res.end(JSON.stringify({ pinEnabled: false, authenticated: true, envLocked: false }));
        return;
      }
      if (p === '/api/bootstrap') {
        res.writeHead(200, { 'content-type': 'application/json' });
        res.end(JSON.stringify(bootstrapFixture));
        return;
      }
      if (p === '/api/warmup/status') {
        res.writeHead(200, { 'content-type': 'application/json' });
        res.end(JSON.stringify(warmupSnapshot));
        return;
      }
      if (p === '/api/growth/cdrama/series') {
        res.writeHead(200, { 'content-type': 'application/json' });
        res.end(JSON.stringify({
          ingesting: { running: false },
          series: [{
            id: 'ser-1', title: 'Destino Oculto', status: 'active', totalParts: 10, uploadedParts: 3,
            mode: 'cdrama_narrated', suspenseLevel: 'high', renderEngine: 'remotion', suspenseScore: 84, parts: []
          }]
        }));
        return;
      }
      if (p.startsWith('/api/')) {
        res.writeHead(200, { 'content-type': 'application/json' });
        res.end(JSON.stringify({ ok: true, profiles: [], voices: [], cloned: [], history: [], tracks: [], items: [], gifs: [], results: [] }));
        return;
      }
      if (p.startsWith('/dance-gifts/')) {
        const png1x1 = Buffer.from('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNkYAAAAAYAAjCB0C8AAAAASUVORK5CYII=', 'base64');
        res.writeHead(200, { 'content-type': 'image/png' });
        res.end(png1x1);
        return;
      }

      const rel = p === '/' ? 'index.html' : path.normalize(p).replace(/^(\.\.(\/|\\|$))+/, '').replace(/^\/+/, '');
      const filePath = path.join(PUBLIC_DIR, rel);
      if (filePath.startsWith(PUBLIC_DIR) && fs.existsSync(filePath) && fs.statSync(filePath).isFile()) {
        const ext = path.extname(filePath);
        res.writeHead(200, {
          'content-type': mime[ext] || 'application/octet-stream',
          ...(ext === '.html' ? { 'cache-control': 'no-cache, must-revalidate' } : {})
        });
        fs.createReadStream(filePath).pipe(res);
        return;
      }
      res.writeHead(404);
      res.end('not found');
    });

    await new Promise((resolve) => fullServer.listen(0, '127.0.0.1', resolve));
    const port = fullServer.address().port;
    const tmpProfile = fs.mkdtempSync(path.join(os.tmpdir(), 'p9x-allviews-test-'));
    const debugPort = 26000 + Math.floor(Math.random() * 14000);
    const chromeArgs = [
      '--headless=new', '--no-first-run', '--no-default-browser-check',
      '--disable-background-networking', '--disable-extensions',
      `--user-data-dir=${tmpProfile}`, `--remote-debugging-port=${debugPort}`
    ];
    if (process.getuid && process.getuid() === 0) chromeArgs.push('--no-sandbox');
    chromeArgs.push('about:blank');

    const chrome = spawn(CHROME_BIN, chromeArgs, { stdio: 'ignore', detached: true });
    let cdp = null;

    try {
      const wsUrl = await waitForDevToolsWs(debugPort);
      cdp = await createCdpClient(wsUrl);
      await cdp.send('Page.enable');
      await cdp.send('Runtime.enable');
      await cdp.send('Network.enable');

      const consoleErrors = [];
      const networkErrors = [];
      cdp.on('Runtime.exceptionThrown', (ev) => consoleErrors.push(ev.exceptionDetails?.text || 'exception'));
      cdp.on('Runtime.consoleAPICalled', (ev) => {
        if (ev.type === 'error') consoleErrors.push((ev.args || []).map((a) => a.value || a.description).join(' '));
      });
      cdp.on('Network.responseReceived', (ev) => {
        if (ev.response.url.startsWith(`http://127.0.0.1:${port}`) && ev.response.status >= 400) {
          networkErrors.push(`${ev.response.status} ${ev.response.url}`);
        }
      });

      const routesToCheck = [
        ['tiktok', 'streams'],
        ['tiktok', 'war3d'],
        ['tiktok', 'roblox'],
        ['tiktok', 'growth-autopilot'],
        ['tiktok', 'growth-series'],
        ['tiktok', 'alerts-core'],
        ['tiktok', 'alerts-tts'],
        ['youtube', 'kids-shorts'],
        ['facebook', 'facebook-reels'],
        ['voice', 'voice-studio'],
        ['system', 'accounts'],
        ['system', 'warmup'],
        ['system', 'analytics'],
        ['system', 'vpn']
      ];

      for (const [width, height] of [[1440, 900], [390, 844]]) {
        await cdp.send('Emulation.setDeviceMetricsOverride', {
          width, height, deviceScaleFactor: 1, mobile: width === 390
        });
        const loadPromise = new Promise((resolve) => cdp.on('Page.loadEventFired', resolve));
        await cdp.send('Page.navigate', { url: `http://127.0.0.1:${port}/` });
        await loadPromise;
        await new Promise((r) => setTimeout(r, 350));

        for (const theme of ['dark', 'light']) {
          const audit = await cdp.send('Runtime.evaluate', {
            awaitPromise: true,
            returnByValue: true,
            expression: `(async () => {
              const routes = ${JSON.stringify(routesToCheck)};
              window.Projecto9xHub.setTheme(${JSON.stringify(theme)});

              const parseRgb = (str) => {
                const m = String(str).match(/rgba?\\((\\d+),\\s*(\\d+),\\s*(\\d+)/);
                return m ? [Number(m[1]), Number(m[2]), Number(m[3])] : [0, 0, 0];
              };
              const lum = ([r, g, b]) => {
                const s = [r, g, b].map((v) => {
                  const c = v / 255;
                  return c <= 0.03928 ? c / 12.92 : Math.pow((c + 0.055) / 1.055, 2.4);
                });
                return 0.2126 * s[0] + 0.7152 * s[1] + 0.0722 * s[2];
              };
              const ratio = (fg, bg) => {
                const l1 = lum(parseRgb(fg));
                const l2 = lum(parseRgb(bg));
                return (Math.max(l1, l2) + 0.05) / (Math.min(l1, l2) + 0.05);
              };

              const overflows = [];
              const stuckInvisible = [];
              const lowContrast = [];

              for (const [plat, tab] of routes) {
                window.Projecto9xHub.openPlatform(plat, tab);
                await new Promise((r) => setTimeout(r, 60));
                const excess = Math.max(document.documentElement.scrollWidth, document.body.scrollWidth) - window.innerWidth;
                if (excess > 1) overflows.push(plat + '/' + tab + ':' + excess + 'px');

                const introH1 = document.querySelector('#toolGuideBanner h1');
                const introBox = document.querySelector('#toolGuideBanner');
                if (introH1 && introBox && getComputedStyle(introBox).display !== 'none') {
                  const c = ratio(getComputedStyle(introH1).color, getComputedStyle(introBox).backgroundColor);
                  if (c < 4.5) lowContrast.push(plat + '/' + tab + ':h1=' + c.toFixed(2));
                }
              }

              // Wait for final transition to settle and verify no stuck opacity:0 cards
              await new Promise((r) => setTimeout(r, 320));
              document.querySelectorAll('.tab-panel.active .card').forEach((c) => {
                if (parseFloat(getComputedStyle(c).opacity) < 0.95) stuckInvisible.push(c.id || 'card');
              });

              // Verify Dance Party 7 styles
              window.Projecto9xHub.openPlatform('tiktok', 'war3d');
              const dpStyles = Array.from(document.querySelectorAll('#dpStyleSelect option')).map((o) => o.value).sort();
              for (const s of dpStyles) {
                document.querySelector('[data-war-style="' + s + '"]')?.click();
              }
              const dpSelected = document.getElementById('dpStyleSelect')?.value;

              // Verify Kids Shorts 6 subviews
              window.Projecto9xHub.openPlatform('youtube', 'kids-shorts');
              const ksViews = [];
              for (const btn of document.querySelectorAll('#ksSubNav .ks-subtab')) {
                btn.click();
                ksViews.push(btn.dataset.ksView);
              }
              await new Promise((r) => setTimeout(r, 260));
              const ksActivePanel = document.querySelector('#tab-kids-shorts .ks-subpanel.active');
              const ksOpacity = ksActivePanel ? parseFloat(getComputedStyle(ksActivePanel).opacity) : 0;

              // Verify Warmup CAPTCHA lock + anti-flicker re-render
              window.Projecto9xHub.openPlatform('system', 'warmup');
              await new Promise((r) => setTimeout(r, 80));
              const wuSnap = ${JSON.stringify(warmupSnapshot)};
              window.Projecto9xWarmup?.applySnapshot?.(wuSnap);
              // Second applySnapshot simulates periodic polling — should not create new list:warmup-accounts animation
              window.Projecto9xWarmup?.applySnapshot?.(wuSnap);
              const wuResetDisabled = Boolean(document.querySelector('#warmupAccountsGrid button[data-wu-action="reset-cooldown"]')?.disabled);
              const wuErrorVisible = Boolean(document.querySelector('#warmupAccountsGrid .wu-error-line')?.textContent?.includes('captcha_required'));
              const wuVpnVisible = Boolean(document.querySelector('#warmupAccountsGrid .wu-in-vpn'));

              // Verify PIN config modal opens and closes cleanly on Escape
              document.getElementById('pinBtn')?.click();
              const modalOpened = document.getElementById('pinConfigModal')?.classList.contains('open');
              document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }));
              const modalClosed = !document.getElementById('pinConfigModal')?.classList.contains('open');
              const modalChannelCleared = !(window.Projecto9xMotion?.getActiveChannels?.() || []).includes('modal');

              return {
                theme: document.documentElement.dataset.theme,
                overflows,
                stuckInvisible,
                lowContrast,
                dpStyles,
                dpSelected,
                ksViews,
                ksOpacity,
                wuResetDisabled,
                wuErrorVisible,
                wuVpnVisible,
                modalOpened,
                modalClosed,
                modalChannelCleared
              };
            })()`
          });

          const v = audit.result.value;
          assert.equal(v.theme, theme);
          assert.deepEqual(v.overflows, [], `${width}x${height} ${theme} overflows`);
          assert.deepEqual(v.stuckInvisible, [], `${width}x${height} ${theme} stuckInvisible`);
          assert.deepEqual(v.lowContrast, [], `${width}x${height} ${theme} lowContrast`);
          assert.deepEqual(v.dpStyles, ['arena_royale', 'club_plaza', 'faction_war', 'goku_live', 'king_duel', 'spinner_clash', 'vtuber_flow']);
          assert.equal(v.dpSelected, 'vtuber_flow');
          assert.equal(v.ksViews.length, 6);
          assert.ok(v.ksOpacity >= 0.95, `${width}x${height} ${theme} ksOpacity=${v.ksOpacity}`);
          assert.equal(v.wuResetDisabled, true);
          assert.equal(v.wuErrorVisible, true);
          assert.equal(v.wuVpnVisible, true);
          assert.equal(v.modalOpened, true);
          assert.equal(v.modalClosed, true);
          assert.equal(v.modalChannelCleared, true);
        }
      }

      assert.deepEqual(consoleErrors, [], `Errores de consola: ${consoleErrors.join('; ')}`);
      assert.deepEqual(networkErrors, [], `Errores de red: ${networkErrors.join('; ')}`);
    } finally {
      if (cdp) cdp.close();
      if (chrome.pid) { try { process.kill(-chrome.pid, 'SIGKILL'); } catch {} }
      if (chrome.exitCode === null) {
        await Promise.race([
          new Promise((resolve) => chrome.once('exit', resolve)),
          new Promise((resolve) => setTimeout(resolve, 1500))
        ]);
      }
      fullServer.close();
      await fs.promises.rm(tmpProfile, { recursive: true, force: true, maxRetries: 10, retryDelay: 100 });
    }
  });
});
