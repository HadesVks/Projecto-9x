import { describe, it } from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import http from 'node:http';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import vm from 'node:vm';
import { spawn } from 'node:child_process';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const ROOT = path.resolve(__dirname, '..');
const WARMUP_UI_PATH = path.join(ROOT, 'public', 'warmup_ui.js');
const STYLE_CSS_PATH = path.join(ROOT, 'public', 'style.css');
const STUDIO_CSS_PATH = path.join(ROOT, 'public', 'studio.css');
const CHROME_BIN =
  process.env.P9X_CHROMIUM ||
  '/home/hades/.cache/ms-playwright/chromium-1255/chrome-linux64/chrome';

function buildFixtureSnapshot(nowMs = Date.now()) {
  const future3h = new Date(nowMs + 3 * 60 * 60 * 1000).toISOString();
  const past5s = new Date(nowMs - 5 * 1000).toISOString();
  const future45m = new Date(nowMs + 45 * 60 * 1000).toISOString();

  return {
    enabled: true,
    activeHoursStart: 8,
    activeHoursEnd: 23,
    withinActiveHours: true,
    activeSession: null,
    growthBusy: false,
    accounts: [
      {
        accountId: 'acc-captcha-active',
        handle: 'cuenta_captcha',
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
        lastError:
          'captcha_required: modal visible [role="dialog"] verify-captcha-container-long-token-diagnostic-segment-without-spaces-0123456789',
        lastRunMetrics: {
          requestedRoute: 'vpn',
          effectiveRoute: 'vpn',
          durationSec: 18,
          found: 3,
          attempted: 2,
          confirmed: 1,
          code: 'captcha_required'
        }
      },
      {
        accountId: 'acc-captcha-expired',
        handle: 'cuenta_vencida',
        enabled: true,
        useVpn: false,
        intensity: 'light',
        sessionsToday: 0,
        sessionsPerDay: 2,
        durationSec: 210,
        followersCount: 150,
        inCooldown: false,
        cooldownReason: 'captcha_required',
        cooldownUntil: past5s,
        lastError: 'captcha_required: desafío previo ya expirado',
        lastRunMetrics: {
          requestedRoute: 'direct',
          effectiveRoute: 'direct',
          durationSec: 12,
          found: 1,
          attempted: 1,
          confirmed: 0,
          code: 'captcha_required'
        }
      },
      {
        accountId: 'acc-backoff-nocode',
        handle: 'cuenta_backoff',
        enabled: true,
        useVpn: true,
        intensity: 'light',
        sessionsToday: 0,
        sessionsPerDay: 2,
        durationSec: 210,
        followersCount: 85,
        inCooldown: true,
        cooldownReason: 'error_backoff',
        cooldownUntil: future45m,
        lastError: 'browser_error: launch_persistent falló al abrir perfil temporal',
        lastRunMetrics: {
          requestedRoute: 'vpn',
          effectiveRoute: null,
          durationSec: 2,
          found: 0,
          attempted: 0,
          confirmed: 0,
          code: null
        }
      }
    ],
    logs: []
  };
}

function loadWarmupUiInVm() {
  const elements = new Map();
  const makeEl = (id) => ({
    id,
    innerHTML: '',
    textContent: '',
    className: '',
    checked: false,
    value: '',
    disabled: false,
    listeners: {},
    classList: {
      toggle() {}
    },
    addEventListener(type, fn) {
      this.listeners[type] = fn;
    }
  });

  const ids = [
    'warmupCount',
    'warmupGlobalToggle',
    'warmupGlobalLabel',
    'warmupHoursStart',
    'warmupHoursEnd',
    'warmupHoursPill',
    'warmupActiveSessionPill',
    'warmupGlobalMeta',
    'warmupAccountsGrid',
    'warmupLogsList',
    'warmupSaveHoursBtn',
    'warmupRefreshBtn',
    'warmupStatusFeedback'
  ];
  for (const id of ids) elements.set(id, makeEl(id));

  const sandbox = {
    window: {},
    document: {
      activeElement: null,
      getElementById: (id) => elements.get(id) || null
    },
    Date,
    Number,
    String,
    Boolean,
    Array,
    Math,
    encodeURIComponent,
    console
  };
  sandbox.globalThis = sandbox;
  const code = fs.readFileSync(WARMUP_UI_PATH, 'utf8');
  vm.runInNewContext(code, sandbox, { filename: WARMUP_UI_PATH });
  return { api: sandbox.window.Projecto9xWarmup, elements };
}

function extractArticle(html, accountId) {
  const marker = `data-account-id="${accountId}"`;
  const idx = html.indexOf(marker);
  assert.notEqual(idx, -1, `No se encontró tarjeta para ${accountId}`);
  const start = html.lastIndexOf('<article', idx);
  const end = html.indexOf('</article>', idx);
  assert.notEqual(start, -1);
  assert.notEqual(end, -1);
  return html.slice(start, end + '</article>'.length);
}

async function createCdpClient(wsUrl) {
  const ws = new WebSocket(wsUrl);
  await new Promise((resolve, reject) => {
    ws.addEventListener('open', resolve, { once: true });
    ws.addEventListener('error', reject, { once: true });
  });

  let nextId = 1;
  const pending = new Map();
  const listeners = new Map();

  ws.addEventListener('message', (ev) => {
    const msg = JSON.parse(String(ev.data));
    if (msg.id && pending.has(msg.id)) {
      const { resolve, reject } = pending.get(msg.id);
      pending.delete(msg.id);
      if (msg.error) reject(new Error(msg.error.message || JSON.stringify(msg.error)));
      else resolve(msg.result);
    } else if (msg.method && listeners.has(msg.method)) {
      for (const fn of listeners.get(msg.method)) fn(msg.params);
    }
  });

  return {
    send(method, params = {}) {
      const id = nextId++;
      return new Promise((resolve, reject) => {
        pending.set(id, { resolve, reject });
        ws.send(JSON.stringify({ id, method, params }));
      });
    },
    on(method, fn) {
      if (!listeners.has(method)) listeners.set(method, []);
      listeners.get(method).push(fn);
    },
    close() {
      ws.close();
    }
  };
}

async function waitForDevToolsWs(port) {
  const deadline = Date.now() + 8000;
  while (Date.now() < deadline) {
    try {
      const res = await fetch(`http://127.0.0.1:${port}/json/list`);
      if (res.ok) {
        const targets = await res.json();
        const page = targets.find((t) => t.type === 'page' && t.webSocketDebuggerUrl);
        if (page) return page.webSocketDebuggerUrl;
      }
    } catch {
      // retry until Chromium binds DevTools port
    }
    await new Promise((r) => setTimeout(r, 100));
  }
  throw new Error('Chromium DevTools no respondió a tiempo');
}

describe('Warmup UI — errores visibles y bloqueo de Quitar Cooldown', () => {
  it('muestra lastError y metrics.code durante cooldown CAPTCHA vigente y deshabilita Quitar Cooldown', () => {
    const { api, elements } = loadWarmupUiInVm();
    const apiCalls = [];
    api.init({
      apiJson: async (url, opts) => {
        apiCalls.push({ url, opts });
        return buildFixtureSnapshot();
      },
      notify: () => {}
    });

    api.applySnapshot(buildFixtureSnapshot());
    const html = elements.get('warmupAccountsGrid').innerHTML;

    // 1) Cooldown CAPTCHA vigente
    const activeCard = extractArticle(html, 'acc-captcha-active');
    assert.match(activeCard, /wu-cooldown-alert/);
    assert.match(activeCard, /wu-error-line/);
    assert.match(activeCard, /captcha_required: modal visible/);
    assert.match(activeCard, /<dd class="wu-metric-code">captcha_required<\/dd>/);
    assert.match(
      activeCard,
      /<button[^>]*data-wu-action="reset-cooldown"[^>]*disabled[^>]*aria-disabled="true"[^>]*aria-describedby="wu-cd-lock-acc-captcha-active"[^>]*title="Bloqueado por CAPTCHA[^"]*"[^>]*>↺ Quitar Cooldown<\/button>/
    );
    assert.match(
      activeCard,
      /<span class="wu-cooldown-lock-hint" id="wu-cd-lock-acc-captcha-active">Bloqueado por CAPTCHA/
    );
    assert.match(activeCard, /class="wu-in-vpn" checked/);

    // 2) Cooldown CAPTCHA expirado en el pasado inmediato -> botón habilitado
    const expiredCard = extractArticle(html, 'acc-captcha-expired');
    assert.match(expiredCard, /vencido/);
    assert.match(expiredCard, /wu-error-line/);
    const expiredBtnMatch = expiredCard.match(
      /<button[^>]*data-wu-action="reset-cooldown"[^>]*>↺ Quitar Cooldown<\/button>/
    );
    assert.ok(expiredBtnMatch, 'El botón Quitar Cooldown debe seguir visible tras vencer');
    assert.doesNotMatch(expiredBtnMatch[0], /\bdisabled\b/);
    assert.doesNotMatch(expiredBtnMatch[0], /aria-disabled="true"/);

    // 3) Cooldown no-CAPTCHA (error_backoff) sin metrics.code -> lastError visible, sin "null", botón habilitado
    const backoffCard = extractArticle(html, 'acc-backoff-nocode');
    assert.match(backoffCard, /wu-cooldown-alert/);
    assert.match(backoffCard, /browser_error: launch_persistent falló/);
    assert.doesNotMatch(backoffCard, /wu-metric-code/);
    assert.doesNotMatch(backoffCard, />null</);
    const backoffBtnMatch = backoffCard.match(
      /<button[^>]*data-wu-action="reset-cooldown"[^>]*>↺ Quitar Cooldown<\/button>/
    );
    assert.ok(backoffBtnMatch, 'El botón Quitar Cooldown debe ser visible en error_backoff');
    assert.doesNotMatch(backoffBtnMatch[0], /\bdisabled\b/);

    // 4) Guardia de click en botón deshabilitado no dispara petición
    const clickHandler = elements.get('warmupAccountsGrid').listeners.click;
    const disabledBtn = {
      disabled: true,
      dataset: { wuAction: 'reset-cooldown' },
      getAttribute: (k) => (k === 'aria-disabled' ? 'true' : null),
      closest: (sel) =>
        sel.includes('data-account-id') ? { dataset: { accountId: 'acc-captcha-active' } } : null
    };
    clickHandler({ target: { closest: () => disabledBtn } });
    assert.equal(apiCalls.length, 0);
  });

  it('valida layout, accesibilidad, 0 errores y 0 overflow en Chromium local a 1440x900 y 390x844', async () => {
    assert.ok(fs.existsSync(CHROME_BIN), `Chromium no encontrado en ${CHROME_BIN}`);

    const fixture = buildFixtureSnapshot();
    fixture.lastRouteRunAt = { vpn: new Date().toISOString() };
    fixture.accounts.push({
      ...fixture.accounts[0], accountId: 'legacy-review', handle: 'legacy-review',
      enabled: false, lastStatus: 'needs_manual_review', cooldownReason: 'needs_manual_review',
      cooldownUntil: null, lastError: 'Estado heredado reconciliado', consecutiveErrors: 8,
    });
    const server = http.createServer((req, res) => {
      if (req.url === '/style.css') {
        res.writeHead(200, { 'Content-Type': 'text/css; charset=utf-8' });
        res.end(fs.readFileSync(STYLE_CSS_PATH));
        return;
      }
      if (req.url === '/studio.css') {
        res.writeHead(200, { 'Content-Type': 'text/css; charset=utf-8' });
        res.end(fs.readFileSync(STUDIO_CSS_PATH));
        return;
      }
      if (req.url === '/warmup_ui.js') {
        res.writeHead(200, { 'Content-Type': 'application/javascript; charset=utf-8' });
        res.end(fs.readFileSync(WARMUP_UI_PATH));
        return;
      }
      if (req.url === '/favicon.ico') {
        res.writeHead(204);
        res.end();
        return;
      }
      if (req.url === '/') {
        res.writeHead(200, { 'Content-Type': 'text/html; charset=utf-8' });
        res.end(`<!doctype html>
<html lang="es">
<head>
  <meta charset="utf-8" />
  <meta name="viewport" content="width=device-width, initial-scale=1" />
  <link rel="stylesheet" href="/style.css" />
  <link rel="stylesheet" href="/studio.css" />
  <style>
    body { margin: 0; padding: 12px; background: var(--bg-primary, #0b1120); color: var(--text-primary, #e2e8f0); }
  </style>
</head>
<body>
  <main>
    <div id="warmupAccountsGrid" class="wu-accounts-grid" aria-live="polite"></div>
    <div id="warmupLogsList"></div>
  </main>
  <script src="/warmup_ui.js"></script>
  <script>
    window.__resetCalls = [];
    window.Projecto9xWarmup.init({
      apiJson: async (url, opts) => {
        window.__resetCalls.push({ url, method: opts && opts.method || 'GET' });
        return ${JSON.stringify(fixture)};
      },
      notify: () => {}
    });
    window.Projecto9xWarmup.applySnapshot(${JSON.stringify(fixture)});
  </script>
</body>
</html>`);
        return;
      }
      res.writeHead(404);
      res.end('Not found');
    });

    await new Promise((resolve) => server.listen(0, '127.0.0.1', resolve));
    const port = server.address().port;
    const tmpProfile = fs.mkdtempSync(path.join(os.tmpdir(), 'p9x-wu-ui-test-'));
    const debugPort = 20000 + Math.floor(Math.random() * 20000);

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

      for (const [width, height] of [
        [1440, 900],
        [390, 844]
      ]) {
        await cdp.send('Emulation.setDeviceMetricsOverride', {
          width,
          height,
          deviceScaleFactor: 1,
          mobile: width === 390
        });

        const loadPromise = new Promise((resolve) => cdp.on('Page.loadEventFired', resolve));
        await cdp.send('Page.navigate', { url: `http://127.0.0.1:${port}/` });
        await loadPromise;

        const evalRes = await cdp.send('Runtime.evaluate', {
          returnByValue: true,
          expression: `(() => {
            const overflow = Math.max(document.documentElement.scrollWidth, document.body.scrollWidth) - window.innerWidth;
            const inspectCard = (id) => {
              const card = document.querySelector('.wu-account-card[data-account-id="' + id + '"]');
              const errEl = card.querySelector('.wu-error-line');
              const cdEl = card.querySelector('.wu-cooldown-alert');
              const codeEl = card.querySelector('.wu-metric-code');
              const btn = card.querySelector('button[data-wu-action="reset-cooldown"]');
              const vpnLabel = card.querySelector('.wu-in-vpn')?.closest('label');
              const hintId = btn?.getAttribute('aria-describedby');
              const hintEl = hintId ? document.getElementById(hintId) : null;
              const rectOf = (n) => {
                if (!n) return null;
                const r = n.getBoundingClientRect();
                return { top: r.top, bottom: r.bottom, left: r.left, right: r.right, width: r.width, height: r.height };
              };
              const errR = rectOf(errEl);
              const vpnR = rectOf(vpnLabel);
              const overlapsVpn = Boolean(errR && vpnR && !(errR.bottom <= vpnR.top || errR.top >= vpnR.bottom || errR.right <= vpnR.left || errR.left >= vpnR.right));
              return {
                hasCooldownAlert: Boolean(cdEl && cdEl.getBoundingClientRect().height > 0),
                errorVisible: Boolean(errR && errR.height > 0),
                errorRightOk: Boolean(errR && errR.right <= window.innerWidth + 1),
                overlapsVpn,
                codeText: codeEl ? codeEl.textContent.trim() : null,
                btnVisible: Boolean(btn && btn.getBoundingClientRect().height > 0),
                btnDisabled: Boolean(btn?.disabled),
                btnAriaDisabled: btn?.getAttribute('aria-disabled'),
                btnTitle: btn?.getAttribute('title') || '',
                hintText: hintEl ? hintEl.textContent.trim() : ''
              };
            };
            const active = inspectCard('acc-captcha-active');
            const expired = inspectCard('acc-captcha-expired');
            const backoff = inspectCard('acc-backoff-nocode');

            // Verify clicking disabled button does not trigger API, enabled button does
            const activeBtn = document.querySelector('[data-account-id="acc-captcha-active"] button[data-wu-action="reset-cooldown"]');
            activeBtn.click();
            const callsAfterDisabled = window.__resetCalls.length;
            const expiredBtn = document.querySelector('[data-account-id="acc-captcha-expired"] button[data-wu-action="reset-cooldown"]');
            expiredBtn.click();
            const callsAfterEnabled = window.__resetCalls.length;

            return {
              overflow,
              review: document.querySelector('[data-account-id="legacy-review"]').innerText,
              direct: document.querySelector('[data-account-id="acc-captcha-expired"] .wu-run-summary').innerText,
              active,
              expired,
              backoff,
              callsAfterDisabled,
              callsAfterEnabled
            };
          })()`
        });

        const data = evalRes.result.value;
        assert.match(data.review, /Ruta verificada\s+VPN/);
        assert.match(data.direct, /Ruta verificada\s+Directa/);
        assert.match(data.review, /Última sesión por esta ruta/);
        assert.match(data.review, /Estado heredado reconciliado/);
        assert.match(data.review, /Desbloquear tras revisión/);
        assert.ok(data.overflow <= 1, `${width}x${height}: overflow horizontal de ${data.overflow}px`);

        // CAPTCHA activo
        assert.equal(data.active.hasCooldownAlert, true, `${width}x${height}: falta alerta cooldown`);
        assert.equal(data.active.errorVisible, true, `${width}x${height}: lastError oculto en cooldown`);
        assert.equal(data.active.errorRightOk, true, `${width}x${height}: lastError desborda`);
        assert.equal(data.active.overlapsVpn, false, `${width}x${height}: lastError tapa selector VPN`);
        assert.equal(data.active.codeText, 'captcha_required');
        assert.equal(data.active.btnVisible, true);
        assert.equal(data.active.btnDisabled, true);
        assert.equal(data.active.btnAriaDisabled, 'true');
        assert.match(data.active.btnTitle, /Bloqueado por CAPTCHA/);
        assert.match(data.active.hintText, /Bloqueado por CAPTCHA/);

        // CAPTCHA vencido
        assert.equal(data.expired.btnVisible, true);
        assert.equal(data.expired.btnDisabled, false);
        assert.equal(data.expired.btnAriaDisabled, null);
        assert.equal(data.expired.errorVisible, true);

        // Cooldown no-CAPTCHA sin metrics.code
        assert.equal(data.backoff.hasCooldownAlert, true);
        assert.equal(data.backoff.errorVisible, true);
        assert.equal(data.backoff.codeText, null);
        assert.equal(data.backoff.btnVisible, true);
        assert.equal(data.backoff.btnDisabled, false);

        // Interacción
        assert.equal(data.callsAfterDisabled, 0);
        assert.equal(data.callsAfterEnabled, 1);
      }

      assert.deepEqual(consoleErrors, [], `Errores de consola: ${consoleErrors.join('; ')}`);
      assert.deepEqual(networkErrors, [], `Errores de red: ${networkErrors.join('; ')}`);
    } finally {
      if (cdp) cdp.close();
      if (chrome.pid) {
        try {
          process.kill(-chrome.pid, 'SIGKILL');
        } catch {
          // process group already exited
        }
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
});
