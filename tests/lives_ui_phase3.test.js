import { describe, it } from 'node:test';
import assert from 'node:assert/strict';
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

function readJsonBody(req) {
  return new Promise((resolve) => {
    let raw = '';
    req.on('data', (chunk) => { raw += chunk; });
    req.on('end', () => {
      try { resolve(raw ? JSON.parse(raw) : {}); } catch { resolve({}); }
    });
  });
}

function buildLivesFixtureServer() {
  const recorded = [];
  let vpnUp = false; // starts down to verify 503 vpnDown UX before toggling to direct/up

  const accounts = [
    {
      id: 'acc_tt_1',
      name: 'TikTok Principal',
      platform: 'tiktok',
      authType: 'cookies',
      username: 'hades_live',
      verified: true,
      canStream: true,
      hasCookies: true,
      useVpn: true
    },
    {
      id: 'acc_yt_1',
      name: 'YouTube Secundaria',
      platform: 'youtube',
      authType: 'manual',
      rtmpServer: 'rtmp://a.rtmp.youtube.com/live2',
      streamKeyMasked: '****yt1',
      hasStreamKey: true,
      verified: true,
      useVpn: false
    }
  ];

  const streams = [
    {
      id: 'live_active_1',
      status: 'running',
      accountId: 'acc_tt_1',
      accountName: 'TikTok Principal',
      platform: 'tiktok',
      mode: 'vertical_blur',
      quality: '720p30',
      title: 'Directo VPN Activo',
      sourceUrl: 'https://www.youtube.com/watch?v=dQw4w9WgXcQ',
      startedAt: new Date().toISOString(),
      donationPaused: false,
      stats: { fps: 30, bitrateKbps: 2550, speed: '1.0x', uptimeSec: 120, reconnects: 0, encoder: 'h264_vaapi' },
      lastError: '',
      seiPort: 19350,
      listenPort: 19350,
      requestedRoute: 'p9x-vpn',
      effectiveRoute: 'p9x-vpn',
      hasDrawtextFilter: true,
      extraRoutes: [
        { accountId: 'acc_yt_1', accountName: 'YouTube Secundaria', platform: 'youtube', effectiveRoute: 'direct', requestedRoute: 'direct' }
      ],
      tiktokSession: { roomId: '777123', authMode: 'cookies', liveGoalOk: true, liveGoalPinned: true, liveGoalId: 'goal_1' },
      monetization: { totalCoins: 420, estimatedUsd: 2.1, totalLikes: 950, totalFollows: 14, topGifters: [{ user: 'vip_rd', coins: 200 }] },
      config: {
        accountId: 'acc_tt_1',
        extraAccountIds: ['acc_yt_1'],
        sourceUrl: 'https://www.youtube.com/watch?v=dQw4w9WgXcQ',
        tiktokTitle: 'Directo VPN Activo',
        mode: 'vertical_blur',
        quality: '720p30',
        encoder: 'auto',
        useVpn: true,
        donation: { enabled: true, text: 'Apoya el canal' }
      }
    },
    // Legacy pre-Phase-4 minimal shape (missing effectiveRoute/config) to verify zero TypeError fallback
    {
      id: 'live_legacy_2',
      status: 'stopped',
      accountId: 'acc_yt_1',
      accountName: 'YouTube Secundaria',
      platform: 'youtube',
      mode: 'copy',
      quality: '1080p30',
      title: 'Legacy Stream',
      sourceUrl: 'https://www.youtube.com/watch?v=legacy',
      donationPaused: true,
      stats: { fps: 0, bitrateKbps: 0, speed: '0x', uptimeSec: 0 }
    }
  ];

  const monitors = [
    {
      id: 'mon_1',
      name: 'Canal Vigilado',
      enabled: true,
      accountId: 'acc_tt_1',
      channelUrl: 'https://www.youtube.com/@ibai/live',
      titleTemplate: 'Plantilla Rust {title}',
      mode: 'vertical_blur',
      quality: '720p30',
      encoder: 'auto',
      useVpn: true,
      checkIntervalSec: 60,
      donation: { enabled: false, text: '' }
    }, {
      id: 'mon_orphan', name: 'Monitor huérfano', enabled: true, accountId: 'missing',
      runtime: { state: 'missing_target_account', lastMessage: 'Cuenta destino inexistente. Reasigna la cuenta.' }
    }
  ];

  const schedules = [
    {
      id: 'sched_1',
      name: 'Show Nocturno',
      enabled: true,
      accountId: 'acc_tt_1',
      extraAccountIds: ['acc_yt_1'],
      mode: 'dance_party',
      danceStyle: 'arena_royale',
      quality: '720p30',
      tiktokTitle: 'Noche 3D',
      startTime: '20:00',
      endTime: '23:00',
      daysOfWeek: [1, 2, 3, 4, 5],
      useVpn: true
    }
  ];

  const radar = [
    {
      handle: 'creator_demo',
      notes: 'Nota guardada en Rust',
      channel_name: 'Creator Demo',
      is_live: true,
      viewers: 1200,
      live_url: 'https://www.youtube.com/watch?v=abc123',
      channel_live_url: 'https://www.youtube.com/@creator_demo/live'
    }
  ];

  let ttsConfig = {
    enabled: false,
    aiCoHostEnabled: false,
    voice: 'qwen3:ryan',
    rate: '+4%',
    volumePct: 90,
    duckMusicPct: 35,
    speakGifts: true,
    speakFollows: true,
    speakAllChat: false,
    minGiftCoins: 1,
    speakChatCommand: '!di',
    aiPersona: '',
    giftTemplate: '',
    followTemplate: '',
    cooldownSec: 5,
    blockedWords: ['spam']
  };

  let robloxIngest = {
    ok: true,
    connected: true,
    tcpConnected: true,
    videoReady: true,
    streaming: false,
    kbps: 3200,
    remoteIp: '10.0.0.42',
    port: 19550,
    live: false,
    accountName: '',
    lastError: '',
    requestedRoute: '',
    effectiveRoute: '',
    proxyPort: null,
    encoder: '',
    extraRoutes: []
  };

  const mime = {
    '.html': 'text/html; charset=utf-8',
    '.css': 'text/css; charset=utf-8',
    '.js': 'text/javascript; charset=utf-8',
    '.ico': 'image/x-icon',
    '.svg': 'image/svg+xml',
    '.png': 'image/png'
  };

  const server = http.createServer(async (req, res) => {
    const url = new URL(req.url, 'http://127.0.0.1');
    const p = url.pathname;
    const method = req.method || 'GET';

    const sendJson = (code, obj) => {
      res.writeHead(code, { 'content-type': 'application/json; charset=utf-8' });
      res.end(JSON.stringify(obj));
    };

    if (p === '/favicon.ico') { res.writeHead(204); res.end(); return; }
    if (p === '/vendor/chart.umd.min.js' || p === '/vendor/gsap.min.js' || p === '/vendor/lucide.min.js') {
      res.writeHead(200, { 'content-type': 'text/javascript; charset=utf-8' });
      res.end('');
      return;
    }
    if (p.startsWith('/dance-gifts/')) {
      res.writeHead(200, { 'content-type': 'image/svg+xml' });
      res.end('<svg xmlns="http://www.w3.org/2000/svg" width="32" height="32"></svg>');
      return;
    }

    if (p === '/api/stream/events' || p === '/api/overlay/events') {
      res.writeHead(200, {
        'content-type': 'text/event-stream; charset=utf-8',
        'cache-control': 'no-cache, must-revalidate',
        connection: 'keep-alive'
      });
      if (p === '/api/overlay/events') {
        res.write(`event: overlay_init\ndata: ${JSON.stringify({ config: { enabled: true }, status: { connected: true } })}\n\n`);
      } else {
        res.write(': connected\n\n');
      }
      req.on('close', () => { try { res.end(); } catch {} });
      return;
    }

    if (p === '/api/auth/status') {
      return sendJson(200, { ok: true, pinEnabled: true, authenticated: true });
    }
    if (p === '/api/auth/logout' && method === 'POST') {
      return sendJson(200, { ok: true });
    }
    if (p === '/api/auth/login' && method === 'POST') {
      await readJsonBody(req);
      return sendJson(200, { success: true });
    }
    if (p === '/api/bootstrap') {
      return sendJson(200, {
        ok: true,
        version: '3.0.0-rust',
        presets: {
          tiktok: { name: 'TikTok LIVE' },
          youtube: { name: 'YouTube Live' },
          kick: { name: 'Kick' },
          twitch: { name: 'Twitch' },
          facebook: { name: 'Facebook Live' },
          custom: { name: 'RTMP Personalizado' }
        },
        qualityProfiles: {
          '480p30': { label: '480p 30fps' },
          '720p30': { label: '720p 30fps' },
          '1080p30': { label: '1080p 30fps' },
          '1080p60': { label: '1080p 60fps' }
        },
        donationStyles: [{ id: 'dark', name: 'Oscuro' }],
        tiktokTopics: [{ id: '5', name: 'Gaming' }],
        danceStyles: [],
        accounts,
        monitors,
        radar,
        streams,
        robloxIngest,
        liveSchedules: schedules,
        tts: { config: ttsConfig, health: { ok: true }, voices: [{ id: 'qwen3:ryan', name: 'Ryan' }], recentSpeaks: [] },
        analytics: { today: {}, last7d: {}, last30d: {}, allTime: {}, dailySeries: [], hallOfFame: [], byAccount: [], recentSessions: [] },
        cookieHealth: { total: 1, ok: 1, expired: 0, missing: 0, expiringSoon: 0, issues: [] },
        vpnWatchdog: { config: { enabled: false, checkIntervalSec: 45, failThreshold: 2 }, events: [], failoverCount: 0 },
        alertsConfig: { enabled: true, position: 'top_center', burnIn: false },
        alertsStatus: { listeners: [], recentChats: [] },
        alertSounds: [],
        danceMusic: [{ filename: 'default_club_128bpm.wav', isDefault: true, sizeBytes: 1024 }],
        lastConfig: { accountId: 'acc_tt_1', mode: 'vertical_blur', quality: '720p30', encoder: 'auto', reconnectDelay: 5 },
        donationDefaults: { enabled: false, text: '' }
      });
    }
    if (p === '/api/vpn/status') {
      return sendJson(200, { ok: true, tunUp: vpnUp, active: vpnUp, connected: vpnUp,
        activeProfileId: 'us-ny', profiles: [{ id: 'us-ny' }], canFailover: false });
    }
    if (p === '/api/discovery/search') {
      const query = url.searchParams.get('q');
      return sendJson(200, query === 'bloqueado'
        ? { success: false, blocked: true, items: [], error: 'YouTube bloqueó temporalmente la consulta.' }
        : { success: true, items: [] });
    }
    if (p === '/api/system/telemetry' || p === '/api/system/metrics') {
      return sendJson(200, { ok: true, cpuPct: 12, ramPct: 45, vaapiAvailable: true });
    }
    if (p === '/api/vtuber/profiles') {
      return sendJson(200, { ok: true, success: true, profiles: [{ id: 'default', name: 'VTuber IA', readyCount: 0, clips: {} }] });
    }
    if (p === '/api/roblox/state') {
      return sendJson(200, {
        ok: true,
        state: {
          config: { audioMode: 'web_dj', webMusicVolume: 65, musicStyle: 'edm', cameraPreset: 'auto' },
          links: [],
          topActivity: [],
          priorityQueuePreview: [],
          chatQueuePreview: []
        },
        ingest: robloxIngest,
        status: { listeners: [] }
      });
    }
    if (p === '/api/roblox/ingest') {
      return sendJson(200, robloxIngest);
    }
    if (p === '/api/warmup/status') {
      return sendJson(200, { ok: true, enabled: false, accounts: [], logs: [] });
    }
    if (p === '/api/growth/status' || p === '/api/kids-shorts/status' || p === '/api/facebook/status' || p === '/api/safety/status' || p === '/api/quota' || p === '/api/tiktok/quota') {
      return sendJson(200, { ok: true, success: true });
    }

    if (p === '/api/streams' && method === 'POST') {
      const body = await readJsonBody(req);
      recorded.push({ method, path: p, body });
      const acc = accounts.find((a) => a.id === body.accountId);
      const wantVpn = body.useVpn !== undefined && body.useVpn !== null
        ? Boolean(body.useVpn)
        : (acc?.useVpn ?? (acc?.platform === 'tiktok'));
      if (wantVpn && !vpnUp) {
        return sendJson(503, {
          ok: false,
          success: false,
          vpnDown: true,
          error: 'VPN (tun-p9x) caída: la cuenta requiere p9x-vpn y no se permite fallback a la IP local.'
        });
      }
      const created = {
        id: `live_new_${streams.length + 1}`,
        status: 'starting',
        accountId: body.accountId,
        accountName: acc?.name || body.accountId,
        platform: acc?.platform || 'youtube',
        mode: body.mode || 'copy',
        quality: body.quality || '720p30',
        title: body.tiktokTitle || '',
        sourceUrl: body.sourceUrl || '',
        startedAt: new Date().toISOString(),
        donationPaused: !body.donation?.enabled,
        stats: { fps: 0, bitrateKbps: 0, speed: '0x', uptimeSec: 0, reconnects: 0, encoder: body.encoder === 'x264' ? 'libx264' : 'copy' },
        lastError: '',
        seiPort: wantVpn ? 19352 : null,
        listenPort: wantVpn ? 19352 : null,
        requestedRoute: wantVpn ? 'p9x-vpn' : 'direct',
        effectiveRoute: wantVpn ? 'p9x-vpn' : 'direct',
        hasDrawtextFilter: Boolean(body.donation?.enabled),
        extraRoutes: (body.extraAccountIds || []).map((id) => ({
          accountId: id,
          accountName: accounts.find((a) => a.id === id)?.name || id,
          platform: accounts.find((a) => a.id === id)?.platform || 'youtube',
          effectiveRoute: 'direct',
          requestedRoute: 'direct'
        })),
        config: body
      };
      streams.push(created);
      return sendJson(202, { ok: true, stream: created });
    }

    if (p.startsWith('/api/streams/') && p.endsWith('/donation') && method === 'PATCH') {
      const body = await readJsonBody(req);
      const id = decodeURIComponent(p.split('/')[3]);
      recorded.push({ method, path: p, body });
      const st = streams.find((s) => s.id === id);
      if (st) {
        st.config = st.config || {};
        st.config.donation = { ...(st.config.donation || {}), ...body };
        if (typeof body.enabled === 'boolean') st.donationPaused = !body.enabled;
      }
      return sendJson(200, { ok: true, donation: st?.config?.donation || body, stream: st });
    }

    if (p === '/api/accounts' && method === 'POST') {
      const body = await readJsonBody(req);
      recorded.push({ method, path: p, body });
      const acc = {
        id: `acc_new_${accounts.length + 1}`,
        name: body.name,
        platform: body.platform,
        authType: body.authType,
        username: body.username || '',
        hasStreamlabsToken: Boolean(body.streamlabsToken),
        streamlabsTokenMasked: body.streamlabsToken ? '****sl' : '',
        streamlabsCategory: body.streamlabsCategory || '',
        useVpn: body.useVpn ?? null,
        verified: true,
        canStream: true
      };
      accounts.push(acc);
      return sendJson(200, { ok: true, account: acc });
    }

    if (p === '/api/monitors' && method === 'POST') {
      const body = await readJsonBody(req);
      recorded.push({ method, path: p, body });
      const mon = { id: `mon_new_${monitors.length + 1}`, enabled: true, ...body };
      monitors.push(mon);
      return sendJson(200, { ok: true, monitor: mon });
    }

    if (p.startsWith('/api/schedules/') && method === 'PATCH') {
      const body = await readJsonBody(req);
      const id = decodeURIComponent(p.split('/')[3]);
      recorded.push({ method, path: p, body });
      const idx = schedules.findIndex((s) => s.id === id);
      if (idx !== -1) schedules[idx] = { ...schedules[idx], ...body };
      return sendJson(200, { ok: true, schedule: schedules[idx], schedules });
    }

    if (p.startsWith('/api/discovery/radar/') && method === 'PATCH') {
      const body = await readJsonBody(req);
      const handle = decodeURIComponent(p.split('/')[4]);
      recorded.push({ method, path: p, body });
      const entry = radar.find((r) => r.handle === handle);
      if (entry) entry.notes = body.note ?? body.notes ?? '';
      return sendJson(200, { ok: true, entry, radar });
    }

    if (p === '/api/tts/config' && method === 'PATCH') {
      const body = await readJsonBody(req);
      recorded.push({ method, path: p, body });
      const words = Array.isArray(body.blockedWords)
        ? body.blockedWords
        : String(body.blockedWords || '').split(',').map((s) => s.trim()).filter(Boolean);
      ttsConfig = { ...ttsConfig, ...body, blockedWords: words };
      return sendJson(200, { ok: true, config: ttsConfig, health: { ok: true }, voices: [{ id: 'qwen3:ryan', name: 'Ryan' }], recentSpeaks: [] });
    }

    if (p === '/api/roblox/go-live' && method === 'POST') {
      const body = await readJsonBody(req);
      recorded.push({ method, path: p, body });
      const acc = accounts.find((a) => a.id === body.accountId);
      const wantVpn = body.useVpn !== undefined && body.useVpn !== null
        ? Boolean(body.useVpn)
        : (acc?.useVpn ?? (acc?.platform === 'tiktok'));
      if (wantVpn && !vpnUp) {
        return sendJson(503, {
          ok: false,
          success: false,
          vpnDown: true,
          error: 'VPN (tun-p9x) caída para Roblox Live: sin fallback a IP local.'
        });
      }
      robloxIngest = {
        ...robloxIngest,
        live: true,
        accountName: acc?.name || body.accountId,
        requestedRoute: wantVpn ? 'p9x-vpn' : 'direct',
        effectiveRoute: wantVpn ? 'p9x-vpn' : 'direct',
        encoder: body.encoder === 'x264' ? 'libx264' : 'h264_vaapi',
        extraRoutes: (body.extraAccountIds || []).map((id) => ({ accountId: id, effectiveRoute: 'direct' }))
      };
      return sendJson(200, { ok: true, live: true, ingest: robloxIngest });
    }

    if (p === '/api/roblox/connect' && method === 'POST') {
      const body = await readJsonBody(req);
      recorded.push({ method, path: p, body });
      return sendJson(200, {
        ok: true,
        state: { config: { hasStreamlabsToken: true, streamlabsState: 'disconnected' } },
        status: { listeners: [{ key: 'roblox', target: body.target, state: 'connected' }] }
      });
    }
    if (p === '/api/roblox/stage' && method === 'POST') {
      const body = await readJsonBody(req);
      recorded.push({ method, path: p, body });
      return sendJson(200, { ok: true, event: { stageId: body.stageId } });
    }

    if (p === '/api/roblox/config' && method === 'PATCH') {
      const body = await readJsonBody(req);
      recorded.push({ method, path: p, body });
      return sendJson(200, { ok: true, config: body });
    }

    if (p === '/overlay' || p === '/overlay/' || p === '/overlay.html') {
      const html = fs.readFileSync(path.join(PUBLIC_DIR, 'overlay.html'), 'utf8');
      res.writeHead(200, {
        'content-type': 'text/html; charset=utf-8',
        'cache-control': 'no-cache, must-revalidate'
      });
      res.end(html);
      return;
    }

    // Serve real static files from public/
    const rel = p === '/' ? 'index.html' : p.replace(/^\/+/, '');
    const safeRel = path.normalize(rel).replace(/^(\.\.(\/|\\|$))+/, '');
    const filePath = path.join(PUBLIC_DIR, safeRel);
    if (filePath.startsWith(PUBLIC_DIR) && fs.existsSync(filePath) && fs.statSync(filePath).isFile()) {
      const ext = path.extname(filePath).toLowerCase();
      res.writeHead(200, {
        'content-type': mime[ext] || 'application/octet-stream',
        'cache-control': 'no-cache, must-revalidate'
      });
      fs.createReadStream(filePath).pipe(res);
      return;
    }

    return sendJson(200, { ok: true, success: true });
  });

  return { server, recorded, setVpnUp: (v) => { vpnUp = v; } };
}

describe('Phase 3 Lives UI — VPN Routing, Form Contracts, 503 vpnDown & Responsive Audit', () => {
  it('incluye todos los selectores VPN, banners de error y preserva overlay.html intacto', () => {
    const html = fs.readFileSync(path.join(PUBLIC_DIR, 'index.html'), 'utf8');
    for (const id of [
      'streamUseVpn',
      'streamRouteEffectiveHint',
      'streamLaunchErrorBanner',
      'accUseVpn',
      'monUseVpn',
      'schedUseVpn',
      'rbxUseVpnSelect',
      'rbxEncoderSelect',
      'rbxLiveErrorBanner'
    ]) {
      assert.match(html, new RegExp(`id="${id}"`), `Falta #${id} en public/index.html`);
    }

    const overlayHtml = fs.readFileSync(path.join(PUBLIC_DIR, 'overlay.html'), 'utf8');
    assert.ok(!overlayHtml.includes('anime.min.js'), 'overlay.html no debe cargar anime.js');
    assert.ok(overlayHtml.includes('overlay_init'), 'overlay.html debe preservar el evento SSE overlay_init');
  });

  it('valida contratos Live (useVpn, 503 vpnDown, copy 16:9, streamlabs, schedules, radar, TTS, Roblox), 0 errores y 0 overflow en 1440x900 y 390x844 (oscuro/claro)', async () => {
    assert.ok(fs.existsSync(CHROME_BIN), `Chromium local no encontrado en ${CHROME_BIN}`);

    const { server, recorded } = buildLivesFixtureServer();
    await new Promise((resolve) => server.listen(0, '127.0.0.1', resolve));
    const { port } = server.address();
    const baseUrl = `http://127.0.0.1:${port}`;

    const userDataDir = fs.mkdtempSync(path.join(os.tmpdir(), 'p9x-phase3-chrome-'));
    const debugPort = 43000 + Math.floor(Math.random() * 15000);
    const chrome = spawn(
      CHROME_BIN,
      [
        '--headless=new',
        '--no-sandbox',
        '--disable-gpu',
        '--disable-dev-shm-usage',
        `--remote-debugging-port=${debugPort}`,
        `--user-data-dir=${userDataDir}`,
        `${baseUrl}/`
      ],
      { stdio: ['ignore', 'ignore', 'pipe'] }
    );

    let cdp;
    try {
      const wsUrl = await waitForDevToolsWs(debugPort);
      cdp = await createCdpClient(wsUrl);
      await cdp.send('Page.enable');
      await cdp.send('Runtime.enable');
      await cdp.send('Log.enable');

      const runtimeErrors = [];
      cdp.on('Runtime.exceptionThrown', (params) => {
        runtimeErrors.push(params.exceptionDetails?.text || params.exceptionDetails?.exception?.description || 'exception');
      });
      cdp.on('Runtime.consoleAPICalled', (params) => {
        if (params.type === 'error') {
          const text = (params.args || []).map((a) => a.value ?? a.description ?? '').join(' ');
          runtimeErrors.push(`console.error: ${text}`);
        }
      });

      const evalJs = async (expression) => {
        const res = await cdp.send('Runtime.evaluate', {
          expression,
          awaitPromise: true,
          returnByValue: true
        });
        if (res.exceptionDetails) {
          throw new Error(`Eval error: ${res.exceptionDetails.text} ${res.exceptionDetails.exception?.description || ''}`);
        }
        return res.result?.value;
      };

      await cdp.send('Emulation.setDeviceMetricsOverride', {
        width: 1440,
        height: 900,
        deviceScaleFactor: 1,
        mobile: false
      });

      // Wait for bootstrap to populate accounts & streams
      for (let i = 0; i < 40; i++) {
        const ready = await evalJs(`Boolean(document.querySelector('#accountSelect option[value="acc_tt_1"]'))`);
        if (ready) break;
        await new Promise((r) => setTimeout(r, 100));
      }

      // 1. Verify Hub active live feed shows effectiveRoute p9x-vpn
      const hubFeedHtml = await evalJs(`document.getElementById('cmdLiveFeedList')?.innerHTML || ''`);
      assert.match(hubFeedHtml, /p9x-vpn/, 'Hub debe mostrar effectiveRoute p9x-vpn en directos activos');

      // 2. Open Streams workspace and verify active card + legacy fallback + copy 16:9 label
      await evalJs(`window.Projecto9xHub.openPlatform('tiktok', 'streams')`);
      await new Promise((r) => setTimeout(r, 150));

      const streamsCheck = await evalJs(`(() => {
        const copyOpt = document.querySelector('#modeSelect option[value="copy"]')?.textContent || '';
        const card = document.querySelector('.stream-card[data-stream-id="live_active_1"]');
        const routePill = card?.querySelector('[data-route-effective]');
        const modeSel = document.getElementById('modeSelect');
        modeSel.value = 'copy';
        modeSel.dispatchEvent(new Event('change'));
        const ratioCls = document.getElementById('layoutPreviewCanvas')?.className || '';
        return {
          copyOpt,
          cardText: card?.textContent || '',
          effRoute: routePill?.dataset?.routeEffective || '',
          reqRoute: routePill?.dataset?.routeRequested || '',
          ratioCls,
          hasLegacyCard: Boolean(document.querySelector('.stream-card[data-stream-id="live_legacy_2"]'))
        };
      })()`);
      assert.match(streamsCheck.copyOpt, /16:9|Copia/i, 'Modo copy debe conservar etiqueta 16:9 en backend Rust');
      assert.equal(streamsCheck.effRoute, 'p9x-vpn');
      assert.equal(streamsCheck.reqRoute, 'p9x-vpn');
      assert.match(streamsCheck.cardText, /YouTube Secundaria/);
      assert.match(streamsCheck.ratioCls, /ratio-horizontal/, 'Vista previa de copy debe ser horizontal 16:9');

      // 3. Attempt stream launch with useVpn=true while VPN is down -> must render explicit 503 vpnDown banner!
      await evalJs(`(async () => {
        document.getElementById('accountSelect').value = 'acc_tt_1';
        document.getElementById('accountSelect').dispatchEvent(new Event('change'));
        document.getElementById('streamUseVpn').value = 'true';
        document.getElementById('streamUseVpn').dispatchEvent(new Event('change'));
        document.getElementById('sourceUrl').value = 'https://www.youtube.com/watch?v=test_503';
        document.getElementById('modeSelect').value = 'copy';
        document.getElementById('encoderSelect').value = 'x264';
        document.getElementById('reconnectDelay').value = '7';
        const simCb = document.querySelector('#simulcastAccountsBox input[value="acc_yt_1"]');
        if (simCb) simCb.checked = true;
        document.getElementById('launchStreamBtn').click();
      })()`);
      await new Promise((r) => setTimeout(r, 250));

      const err503 = await evalJs(`(() => {
        const b = document.getElementById('streamLaunchErrorBanner');
        return { visible: b && b.style.display !== 'none', text: b?.textContent || '' };
      })()`);
      assert.equal(err503.visible, true, 'Banner de error 503 vpnDown debe mostrarse');
      assert.match(err503.text, /503.*VPN|p9x-vpn/i);

      const firstLaunch = recorded.find((r) => r.path === '/api/streams');
      assert.ok(firstLaunch, 'Debe enviar POST /api/streams');
      assert.equal(firstLaunch.body.useVpn, true);
      assert.equal(firstLaunch.body.mode, 'copy');
      assert.equal(firstLaunch.body.encoder, 'x264');
      assert.equal(firstLaunch.body.reconnectDelay, 7);
      assert.deepEqual(firstLaunch.body.extraAccountIds, ['acc_yt_1']);

      // Click quick button "Usar Sin VPN (directo)" and retry -> succeeds with useVpn: false!
      await evalJs(`(() => {
        document.querySelector('#streamLaunchErrorBanner [data-err-act="force-direct"]').click();
        document.getElementById('launchStreamBtn').click();
      })()`);
      await new Promise((r) => setTimeout(r, 250));
      const directLaunch = recorded.filter((r) => r.path === '/api/streams')[1];
      assert.ok(directLaunch);
      assert.equal(directLaunch.body.useVpn, false);

      // 4. Live donation toggle sends enabled & paused
      await evalJs(`document.querySelector('.stream-card[data-stream-id="live_active_1"] .btn-toggle-don').click()`);
      await new Promise((r) => setTimeout(r, 200));
      const donPatch = recorded.find((r) => r.path === '/api/streams/live_active_1/donation');
      assert.ok(donPatch, 'Debe llamar PATCH /api/streams/:id/donation');
      assert.equal(donPatch.body.enabled, false);
      assert.equal(donPatch.body.paused, true);

      // 5. Accounts: create TikTok Streamlabs account with useVpn=true
      await evalJs(`window.Projecto9xHub.openPlatform('system', 'accounts')`);
      await new Promise((r) => setTimeout(r, 150));
      await evalJs(`(() => {
        document.getElementById('accName').value = 'TikTok SL Prueba';
        document.getElementById('accPlatform').value = 'tiktok';
        document.getElementById('accPlatform').dispatchEvent(new Event('change'));
        document.getElementById('accAuthType').value = 'streamlabs';
        document.getElementById('accAuthType').dispatchEvent(new Event('change'));
        document.getElementById('accStreamlabsToken').value = 'tok_fixture_sl_123';
        document.getElementById('accUseVpn').value = 'true';
        document.getElementById('saveAccountBtn').click();
      })()`);
      await new Promise((r) => setTimeout(r, 250));
      const accCall = recorded.find((r) => r.path === '/api/accounts' && r.method === 'POST');
      assert.ok(accCall);
      assert.equal(accCall.body.authType, 'streamlabs');
      assert.equal(accCall.body.useVpn, true);

      // 6. Monitors: verify titleTemplate from Rust renders + creating sends titleTemplate/tiktokTitle & useVpn=false
      await evalJs(`window.Projecto9xHub.openPlatform('tiktok', 'monitors')`);
      await new Promise((r) => setTimeout(r, 150));
      const monCardTxt = await evalJs(`document.getElementById('monitorsContainer')?.textContent || ''`);
      assert.match(monCardTxt, /Plantilla Rust \{title\}/, 'Monitor debe leer titleTemplate devuelto por Rust');

      await evalJs(`(() => {
        document.getElementById('monName').value = 'Monitor Directo';
        document.getElementById('monChannelUrl').value = 'https://www.youtube.com/@demo/live';
        document.getElementById('monAccountSelect').value = 'acc_tt_1';
        document.getElementById('monTitle').value = 'Live {title}';
        document.getElementById('monEncoder').value = 'x264';
        document.getElementById('monUseVpn').value = 'false';
        document.getElementById('saveMonitorBtn').click();
      })()`);
      await new Promise((r) => setTimeout(r, 250));
      const monCall = recorded.find((r) => r.path === '/api/monitors' && r.method === 'POST');
      assert.ok(monCall);
      assert.equal(monCall.body.titleTemplate, 'Live {title}');
      assert.equal(monCall.body.tiktokTitle, 'Live {title}');
      assert.equal(monCall.body.useVpn, false);

      // 7. Schedules: partial PATCH toggle + Edit button populates schedUseVpn & schedSimulcastBox without ReferenceError
      await evalJs(`window.Projecto9xHub.openPlatform('tiktok', 'growth')`);
      await new Promise((r) => setTimeout(r, 150));
      await evalJs(`document.querySelector('#liveSchedulesList .sc-btn[data-act="toggle"]').click()`);
      await new Promise((r) => setTimeout(r, 200));
      const schedToggle = recorded.find((r) => r.path === '/api/schedules/sched_1' && r.method === 'PATCH');
      assert.ok(schedToggle);
      assert.deepEqual(schedToggle.body, { enabled: false });

      const editState = await evalJs(`(() => {
        document.querySelector('#liveSchedulesList .sc-btn[data-act="edit"]').click();
        return {
          editId: document.getElementById('schedEditId')?.value,
          useVpn: document.getElementById('schedUseVpn')?.value,
          danceStyle: document.getElementById('schedDanceStyle')?.value,
          simChecked: Array.from(document.querySelectorAll('#schedSimulcastBox input:checked')).map((i) => i.value)
        };
      })()`);
      assert.equal(editState.editId, 'sched_1');
      assert.equal(editState.useVpn, 'true');
      assert.equal(editState.danceStyle, 'arena_royale');
      assert.deepEqual(editState.simChecked, ['acc_yt_1']);

      // 8. Radar: renders notes from Rust & PATCHes note
      await evalJs(`window.Projecto9xHub.openPlatform('tiktok', 'discover')`);
      await new Promise((r) => setTimeout(r, 150));
      const radarTxt = await evalJs(`document.getElementById('radarList')?.textContent || ''`);
      assert.match(radarTxt, /Nota guardada en Rust/);
      await evalJs(`(() => {
        document.querySelector('#radarList [data-action="edit-note"]').click();
        const inp = document.querySelector('#radarList .radar-edit-note-input');
        inp.value = 'Nota editada Fase 3';
        document.querySelector('#radarList [data-action="save-note"]').click();
      })()`);
      await new Promise((r) => setTimeout(r, 200));
      const radarPatch = recorded.find((r) => r.path === '/api/discovery/radar/creator_demo' && r.method === 'PATCH');
      assert.ok(radarPatch);
      assert.equal(radarPatch.body.note, 'Nota editada Fase 3');

      // 9. TTS config with blockedWords
      await evalJs(`window.Projecto9xHub.openPlatform('tiktok', 'alerts-tts')`);
      await new Promise((r) => setTimeout(r, 150));
      await evalJs(`(() => {
        document.getElementById('ttsBlockedWords').value = 'spam, scam, banword';
        document.getElementById('ttsSaveConfigBtn').click();
      })()`);
      await new Promise((r) => setTimeout(r, 200));
      const ttsCall = recorded.find((r) => r.path === '/api/tts/config' && r.method === 'PATCH');
      assert.ok(ttsCall);
      assert.match(String(ttsCall.body.blockedWords), /banword/);

      // 10. Roblox Go-Live: audioMode=roblox_game, useVpn=true -> 503 vpnDown -> force-direct -> succeeds with direct!
      await evalJs(`window.Projecto9xHub.openPlatform('tiktok', 'roblox')`);
      await new Promise((r) => setTimeout(r, 200));
      await evalJs(`(() => {
        document.getElementById('rbxLiveAccountSelect').value = 'acc_tt_1';
        document.getElementById('rbxUseVpnSelect').value = 'true';
        document.getElementById('rbxAudioModeSelect').value = 'roblox_game';
        const sim = document.querySelector('#rbxSimulcastBox .rbx-simulcast-chk[value="acc_yt_1"]');
        if (sim) sim.checked = true;
        document.getElementById('rbxGoLiveBtn').click();
      })()`);
      await new Promise((r) => setTimeout(r, 250));
      const rbx503 = await evalJs(`(() => {
        const b = document.getElementById('rbxLiveErrorBanner');
        return { visible: b && b.style.display !== 'none', text: b?.textContent || '' };
      })()`);
      assert.equal(rbx503.visible, true, 'Roblox debe mostrar banner explícito ante 503 vpnDown');
      assert.match(rbx503.text, /503.*VPN|p9x-vpn/i);

      await evalJs(`(() => {
        document.querySelector('#rbxLiveErrorBanner [data-rbx-err-act="force-direct"]').click();
        document.getElementById('rbxGoLiveBtn').click();
      })()`);
      await new Promise((r) => setTimeout(r, 250));
      const rbxCalls = recorded.filter((r) => r.path === '/api/roblox/go-live');
      assert.equal(rbxCalls.length, 2);
      assert.equal(rbxCalls[0].body.audioMode, 'roblox_game');
      assert.equal(rbxCalls[0].body.useVpn, true);
      assert.deepEqual(rbxCalls[0].body.extraAccountIds, ['acc_yt_1']);
      assert.equal(rbxCalls[1].body.useVpn, false);
      const rbxBadge = await evalJs(`document.getElementById('rbxLiveStreamBadge')?.textContent || ''`);
      assert.match(rbxBadge, /esperando salida de vídeo.*directo/i);

      await evalJs(`(() => {
        document.getElementById('rbxTikTokTarget').value = 'fixture_chat';
        document.getElementById('rbxConnectChatBtn').click();
        document.querySelector('[data-rbx-stage="auto"]').click();
      })()`);
      await new Promise((resolve) => setTimeout(resolve, 200));
      assert.match(await evalJs(`document.getElementById('rbxChatStatusBadge').textContent`), /@fixture_chat.*connected/);
      assert.match(await evalJs(`document.getElementById('rbxStreamlabsStatus').textContent`), /Streamlabs Socket: disconnected/);
      assert.ok(recorded.some(r => r.path === '/api/roblox/stage' && r.body.stageId === 'auto'));

      // 11. Responsive + dual theme (dark & light) 0 horizontal overflow check at 1440x900 & 390x844
      const viewports = [
        { width: 1440, height: 900, mobile: false },
        { width: 390, height: 844, mobile: true }
      ];
      const themes = ['dark', 'light'];
      const views = [
        ['tiktok', 'streams'],
        ['system', 'accounts'],
        ['tiktok', 'monitors'],
        ['tiktok', 'roblox']
      ];

      for (const vp of viewports) {
        await cdp.send('Emulation.setDeviceMetricsOverride', {
          width: vp.width,
          height: vp.height,
          deviceScaleFactor: 1,
          mobile: vp.mobile
        });
        const activeId = () => evalJs('document.activeElement.id');
        const press = async (key, modifiers = 0) => {
          const virtualKey = key === 'Tab' ? 9 : 27;
          const params = { key, code: key, windowsVirtualKeyCode: virtualKey, modifiers };
          await cdp.send('Input.dispatchKeyEvent', { ...params, type: 'rawKeyDown' });
          await cdp.send('Input.dispatchKeyEvent', { ...params, type: 'keyUp' });
        };
        await evalJs(`document.getElementById('pinBtn').click()`);
        assert.equal(await activeId(), 'pinConfigInput');
        await press('Tab', 8);
        assert.equal(await activeId(), 'pinCloseModalBtn');
        await press('Tab');
        assert.equal(await activeId(), 'pinConfigInput');
        await press('Escape');
        assert.equal(await activeId(), 'pinBtn');
        await evalJs(`document.getElementById('pinBtn').click(); document.getElementById('pinCloseModalBtn').click()`);
        assert.equal(await activeId(), 'pinBtn');
        await evalJs(`document.getElementById('pinBtn').click(); document.getElementById('pinLogoutBtn').click()`);
        for (let i = 0; i < 40 && await activeId() !== 'pinUnlockInput'; i++) {
          await new Promise((resolve) => setTimeout(resolve, 25));
        }
        assert.equal(await activeId(), 'pinUnlockInput');
        await press('Escape');
        assert.equal(await activeId(), 'pinUnlockInput');
        await press('Tab', 8);
        assert.equal(await activeId(), 'pinUnlockBtn');
        await press('Tab');
        assert.equal(await activeId(), 'pinUnlockInput');
        await evalJs(`document.getElementById('pinUnlockInput').value = 'fixture';
          document.getElementById('pinUnlockBtn').click()`);
        for (let i = 0; i < 40 && await activeId() !== 'pinBtn'; i++) {
          await new Promise((resolve) => setTimeout(resolve, 25));
        }
        assert.equal(await activeId(), 'pinBtn');

        const episode = { id: 'episode', filename: 'episode.mp4', seriesId: 'demo', seriesTitle: 'Serie de prueba',
          part: 2, fileStatus: 'present', queueStatus: 'pending', posted: false };
        await evalJs(`window.Projecto9xHub.openPlatform('tiktok', 'growth-clips');
          Projecto9xGrowth.applySnapshot(${JSON.stringify({
            clips: [episode, { id: 'loose', filename: 'solo disco.mp4', fileStatus: 'unindexed' },
              { id: 'missing', filename: 'ausente.mp4', fileStatus: 'missing' }],
            cdramaSeries: [{ id: 'demo', title: 'Serie de prueba', next_part: 2, uploaded_parts: 1, total_parts: 3 }]
          })})`);
        assert.match(await evalJs(`document.querySelector('[data-clip-id="episode"]').innerText`), /Serie de prueba · Parte 2[\s\S]*Cola: pendiente/);
        assert.match(await evalJs(`document.querySelector('[data-clip-id="loose"]').innerText`), /MP4 sin indexar/);
        assert.equal(await evalJs(`document.querySelector('[data-clip-id="loose"] a').getAttribute('href')`), '/clips-assets/solo%20disco.mp4');
        assert.match(await evalJs(`document.querySelector('[data-clip-id="missing"]').innerText`), /MP4 ausente/);
        assert.equal(await evalJs(`document.querySelector('[data-clip-id="missing"] video') === null`), true);
        await evalJs(`Projecto9xGrowth.applySnapshot(${JSON.stringify({
          clips: [{ ...episode, queueStatus: 'published', posted: true }],
          cdramaSeries: [{ id: 'demo', title: 'Serie de prueba', next_part: 3, uploaded_parts: 2, total_parts: 3 }]
        })})`);
        assert.match(await evalJs(`document.querySelector('[data-clip-id="episode"]').innerText`), /Cola: parte publicada/);
        assert.equal(await evalJs(`document.querySelector('[data-clip-id="episode"] [data-act="upload"]') === null`), true);
        assert.match(await evalJs(`document.querySelector('[data-series-id="demo"]').textContent`), /Próximo:[\s\S]*Ep. 3/);

        await evalJs(`Projecto9xGrowth.applySnapshot({ cdramaSeries: [
          { id: 'demo', title: 'Serie de prueba', status: 'completed', next_part: 4, uploaded_parts: 3, total_parts: 3 }
        ] })`);
        assert.match(await evalJs(`document.querySelector('[data-series-id="demo"]').textContent`), /Sin partes pendientes/);

        await evalJs(`window.Projecto9xHub.openPlatform('tiktok', 'roblox')`);
        for (const [tcpConnected, videoReady, live, streaming, badge] of [
          [false, false, false, false, /TCP desconectado/],
          [true, false, false, false, /sin vídeo H.264/],
          [true, true, false, false, /Vídeo listo/],
          [true, true, true, true, /Vídeo listo/]
        ]) {
          const state = { tcpConnected, videoReady, live, streaming };
          const result = await evalJs(`(() => {
            const get = id => document.getElementById(id);
            Projecto9xRoblox.applyIngestStatus(${JSON.stringify(state)});
            const start = get('rbxGoLiveBtn');
            if (!${videoReady}) start.dispatchEvent(new Event('click'));
            return {
              disabled: start.disabled,
              capture: get('rbxIngestBadge').textContent,
              hint: get('rbxStartLiveHint').textContent,
              live: get('rbxLiveStreamBadge').textContent,
              stop: get('rbxStopLiveBtn').disabled,
              music: get('rbxWebMusicSelect').getBoundingClientRect().width > 0
            };
          })()`);
          assert.equal(result.disabled, !videoReady || live);
          assert.match(result.capture, badge);
          assert.equal(result.stop, !live);
          assert.equal(result.music, true);
          if (!videoReady) assert.match(result.hint, /:19550.*OBS/);
          if (streaming) assert.match(result.live, /EN VIVO/);
        }
        assert.equal(recorded.filter(r => r.path === '/api/roblox/go-live').length, 2);
        await evalJs(`window.Projecto9xHub.openPlatform('tiktok', 'monitors')`);
        assert.match(await evalJs(`document.querySelector('[data-monitor-id="mon_orphan"]').innerText`), /Cuenta destino inexistente/);
        await evalJs(`window.Projecto9xHub.openPlatform('tiktok', 'discover')`);
        for (const [query, message] of [['bloqueado', /bloqueó/], ['sin resultados', /No se encontraron directos/]]) {
          await evalJs(`document.getElementById('discoverKeyword').value = ${JSON.stringify(query)}; document.getElementById('discoverSearchBtn').click()`);
          await new Promise((resolve) => setTimeout(resolve, 140));
          assert.match(await evalJs(`document.getElementById('discoverStatusBanner').innerText`), message);
        }
        await evalJs(`window.Projecto9xHub.openPlatform('system', 'vpn'); document.querySelector('.tab-btn[data-tab="vpn"]').click()`);
        await new Promise((resolve) => setTimeout(resolve, 140));
        for (const id of ['btnVpnRestart', 'vpnWdRotateNowBtn']) {
          assert.equal(await evalJs(`document.getElementById('${id}').disabled`), true);
          assert.match(await evalJs(`document.getElementById('${id}FailoverHint').innerText`), /Solo hay un perfil VPN/);
        }
        for (const theme of themes) {
          await evalJs(`document.documentElement.dataset.theme = ${JSON.stringify(theme)}`);
          for (const [plat, tab] of views) {
            await evalJs(`window.Projecto9xHub.openPlatform(${JSON.stringify(plat)}, ${JSON.stringify(tab)})`);
            await new Promise((r) => setTimeout(r, 60));
            const overflow = await evalJs(`document.documentElement.scrollWidth - document.documentElement.clientWidth`);
            assert.ok(
              overflow <= 0,
              `Overflow horizontal (${overflow}px) en ${plat}/${tab} a ${vp.width}x${vp.height} tema=${theme}`
            );
          }
        }
      }

      // 12. Verify /overlay.html and /overlay?embed=1 load cleanly with 0 errors
      for (const ovPath of ['/overlay.html', '/overlay?embed=1']) {
        await cdp.send('Page.navigate', { url: `${baseUrl}${ovPath}` });
        await new Promise((r) => setTimeout(r, 250));
        const hasAnime = await evalJs(`typeof window.anime !== 'undefined'`);
        assert.equal(hasAnime, false, `${ovPath} no debe cargar anime.js`);
      }

      assert.deepEqual(runtimeErrors, [], `Errores de consola/runtime inesperados: ${runtimeErrors.join(' | ')}`);
    } finally {
      cdp?.close();
      if (chrome.exitCode === null) {
        const closed = new Promise((resolve) => chrome.once('close', resolve));
        chrome.kill('SIGTERM');
        await Promise.race([closed, new Promise((r) => setTimeout(r, 1500))]);
      }
      await new Promise((resolve) => server.close(resolve));
      try { fs.rmSync(userDataDir, { recursive: true, force: true }); } catch {}
    }
  });
});
