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

function buildKidsShortsFixtureServer() {
  const recorded = [];
  const sseClients = new Set();

  let angelConnected = false;
  let angelExpired = true;
  let itskacksZdCookies = 14;
  let itskacksQuotaBlocked = true;
  let isProducing = false;
  let currentJob = null;
  let lastResult = null;
  let analyticsRefreshCount = 0;

  let remotionState = {
    ok: true,
    running: false,
    job: null,
    lastResult: null,
    logs: ['[Remotion] Listo para renderizar.']
  };

  let videos = [
    {
      filename: 'hades_shadow_001.mp4',
      title: '¿Quién se esconde en la sombra? #shorts',
      account: 'hades',
      template: 'shadow_guess',
      game: 'Poppy Playtime',
      vlmScore: 9.2,
      hookText: 'Adivina quién aparece en 3 segundos',
      revealText: 'Era Huggy Wuggy versión pesadilla',
      description: 'Reto rápido de sombras gaming con audio remasterizado y ritmo vertical.',
      aiUsed: true,
      qaNote: 'Subtítulos y contraste verificados',
      sizeMb: 4.8,
      createdAt: '2026-12-14T02:10:00.000Z',
      url: '/kids-shorts-media/hades_shadow_001.mp4',
      videoUrl: '/kids-shorts-media/hades_shadow_001.mp4',
      thumbUrl: '',
      status: 'local_only',
      uploadStatus: 'local_only',
      youtubeVideoId: ''
    },
    {
      filename: 'angel_battle_002.mp4',
      title: 'Batalla de poder extremo #shorts',
      account: 'angel',
      template: 'power_battle',
      game: 'Sonic',
      vlmScore: 8.7,
      hookText: 'Shadow contra Sonic en modo turbo',
      revealText: 'Empate técnico en el último segundo',
      description: 'Comparativa rápida de velocidad en Sonic.',
      aiUsed: false,
      qaNote: 'Curado local OK',
      sizeMb: 3.9,
      createdAt: '2026-12-14T01:40:00.000Z',
      url: '/kids-shorts-media/angel_battle_002.mp4',
      videoUrl: '/kids-shorts-media/angel_battle_002.mp4',
      thumbUrl: '/kids-shorts-media/angel_battle_002.thumb.jpg',
      status: 'success',
      uploadStatus: 'success',
      youtubeVideoId: 'dQw4w9WgXcQ'
    }
  ];

  const logs = [
    { ts: '2026-12-14T02:15:00.000Z', level: 'info', message: 'Motor V5 inicializado correctamente.' }
  ];

  function buildChannels() {
    return [
      {
        id: 'hades',
        channelName: 'Hades VKS',
        niche: 'Terror & Lore',
        voice: 'qwen3:eric:trailer',
        connected: true,
        oauthExpired: false,
        lastOAuthError: '',
        quotaBlocked: false,
        quotaBlockedUntil: null,
        lastQuotaError: '',
        hasZendriverCookies: false,
        zendriverCookieCount: 0,
        zendriverUpdatedAt: null,
        canUpload: true,
        mode: 'oauth2',
        youtubeTitle: 'Hades VKS',
        youtubeHandle: '@hadesvks',
        subscriberCount: 120,
        clientIdMasked: '1234...apps.googleusercontent.com',
        hasClientSecret: true,
        hasRefreshToken: true
      },
      {
        id: 'angel',
        channelName: 'Angel VKS',
        niche: 'Speedrun & Retos',
        voice: 'qwen3:ryan',
        connected: angelConnected,
        oauthExpired: angelExpired,
        lastOAuthError: angelExpired
          ? 'Google_invalid_grant_token_expirado_testing_7d_reconecta_el_canal_inmediatamente'
          : '',
        quotaBlocked: false,
        quotaBlockedUntil: null,
        lastQuotaError: '',
        hasZendriverCookies: false,
        zendriverCookieCount: 0,
        zendriverUpdatedAt: null,
        canUpload: angelConnected && !angelExpired,
        mode: angelConnected && !angelExpired ? 'oauth2' : 'simulated',
        youtubeTitle: 'Angel VKS',
        youtubeHandle: '@angelvks7328',
        subscriberCount: 42,
        clientIdMasked: '1234...apps.googleusercontent.com',
        hasClientSecret: true,
        hasRefreshToken: angelConnected
      },
      {
        id: 'itskacks',
        channelName: 'Itskacks',
        niche: 'Glitches & Circus',
        voice: 'qwen3:aiden:joy',
        connected: true,
        oauthExpired: false,
        lastOAuthError: '',
        quotaBlocked: itskacksQuotaBlocked,
        quotaBlockedUntil: itskacksQuotaBlocked ? '2026-12-14T23:59:00.000Z' : null,
        lastQuotaError: itskacksQuotaBlocked ? 'quotaExceeded_daily_limit_youtube_api_v3' : '',
        hasZendriverCookies: itskacksZdCookies > 0,
        zendriverCookieCount: itskacksZdCookies,
        zendriverUpdatedAt: itskacksZdCookies > 0 ? '2026-12-14T00:30:00.000Z' : null,
        canUpload: !itskacksQuotaBlocked || itskacksZdCookies > 0,
        mode: itskacksZdCookies > 0 ? 'zendriver_fallback' : 'oauth2',
        youtubeTitle: 'Itskacks Gaming',
        youtubeHandle: '@itskacks4297',
        subscriberCount: 57,
        clientIdMasked: '1234...apps.googleusercontent.com',
        hasClientSecret: true,
        hasRefreshToken: true
      },
      {
        id: 'nova',
        channelName: 'Nova Shorts',
        niche: 'Roblox & Mods',
        voice: 'qwen3:vivian:joy',
        connected: true,
        oauthExpired: false,
        lastOAuthError: '',
        quotaBlocked: false,
        quotaBlockedUntil: null,
        lastQuotaError: '',
        hasZendriverCookies: false,
        zendriverCookieCount: 0,
        zendriverUpdatedAt: null,
        canUpload: true,
        mode: 'oauth2',
        youtubeTitle: 'Nova Shorts',
        youtubeHandle: '@novashorts',
        subscriberCount: 310,
        clientIdMasked: '1234...apps.googleusercontent.com',
        hasClientSecret: true,
        hasRefreshToken: true
      }
    ];
  }

  function buildAccounts() {
    const base = [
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
        id: 'acc_yt_rtmp_1',
        name: 'YouTube Live RTMP',
        platform: 'youtube',
        authType: 'manual',
        rtmpServer: 'rtmp://a.rtmp.youtube.com/live2',
        streamKeyMasked: '****yt1',
        hasStreamKey: true,
        verified: true,
        useVpn: false
      }
    ];
    const projected = buildChannels().map((ch) => ({
      id: `yt-ks-${ch.id}`,
      name: ch.youtubeTitle || ch.channelName,
      platform: 'youtube',
      authType: ch.mode === 'zendriver_fallback' ? 'zendriver' : 'oauth2',
      username: ch.youtubeHandle,
      verified: ch.canUpload,
      canStream: false,
      source: 'kids_shorts_oauth',
      readOnly: true,
      ytChannelKey: ch.id,
      channelName: ch.channelName,
      youtubeTitle: ch.youtubeTitle,
      youtubeHandle: ch.youtubeHandle,
      subscriberCount: ch.subscriberCount,
      niche: ch.niche,
      connected: ch.connected,
      oauthExpired: ch.oauthExpired,
      lastOAuthError: ch.lastOAuthError,
      quotaBlocked: ch.quotaBlocked,
      quotaBlockedUntil: ch.quotaBlockedUntil,
      lastQuotaError: ch.lastQuotaError,
      hasZendriverCookies: ch.hasZendriverCookies,
      zendriverCookieCount: ch.zendriverCookieCount,
      zendriverUpdatedAt: ch.zendriverUpdatedAt,
      canUpload: ch.canUpload,
      mode: ch.mode
    }));
    return [...base, ...projected];
  }

  function buildKidsSnapshot() {
    const chs = buildChannels();
    const expiredCount = chs.filter((c) => c.oauthExpired && !c.hasZendriverCookies).length;
    const quotaCount = chs.filter((c) => c.quotaBlocked).length;
    const pendingCount = videos.filter((v) => v.status !== 'success').length;
    return {
      ok: true,
      isProducing,
      currentJob,
      lastResult,
      totalProduced: 18,
      producedToday: 2,
      pendingUploadCount: pendingCount,
      oauthExpiredCount: expiredCount,
      quotaBlockedCount: quotaCount,
      nextRotationAccount: 'nova',
      nextSlotInfo: {
        time: '14:00',
        effectiveTime: '14:09',
        account: 'hades',
        tomorrow: false
      },
      accountStats: { hades: 7, angel: 5, itskacks: 4, nova: 2 },
      templateStats: { shadow_guess: 6, power_battle: 7, odd_one_out: 5 },
      antiBot: {
        structuredHistoryCount: 18,
        structuredHistoryMax: 600,
        quotaBlockedCount: quotaCount,
        delayedCommentSec: '45-135'
      },
      googleApp: {
        configured: true,
        clientType: 'installed',
        clientIdMasked: '1234...apps.googleusercontent.com',
        hasClientSecret: true
      },
      settings: {
        enabled: true,
        autoUpload: true,
        maxOutputVideos: 27,
        jitterMin: 14,
        minGlobalGapMin: 25,
        schedule: [
          { enabled: true, time: '14:00', effectiveTime: '14:09', account: 'hades', template: 'shadow_guess' },
          { enabled: true, time: '18:30', effectiveTime: '18:22', account: 'nova', template: '' }
        ]
      },
      templates: [
        { id: 'shadow_guess', label: 'Adivina la Sombra', desc: 'Reto visual rápido' },
        { id: 'power_battle', label: 'Batalla de Poder', desc: 'Versus 1v1' },
        { id: 'odd_one_out', label: 'Encuentra al Intruso', desc: 'Agudeza visual' }
      ],
      characters: [
        { id: 'huggy', label: 'Huggy Wuggy', group: 'hades', dynamic: false },
        { id: 'shadow_dyn', label: 'Shadow Neon', group: 'nova', dynamic: true }
      ],
      channels: chs,
      videos,
      logs
    };
  }

  function emitSse(event, data) {
    const chunk = `event: ${event}\ndata: ${JSON.stringify(data)}\n\n`;
    for (const res of sseClients) {
      try { res.write(chunk); } catch {}
    }
  }

  const server = http.createServer(async (req, res) => {
    const url = new URL(req.url, 'http://127.0.0.1');
    const p = url.pathname;
    const method = req.method || 'GET';

    if (p === '/vendor/chart.umd.min.js') {
      const realChart = path.join(ROOT, 'node_modules/chart.js/dist/chart.umd.min.js');
      res.writeHead(200, { 'Content-Type': 'application/javascript; charset=utf-8' });
      if (fs.existsSync(realChart)) {
        fs.createReadStream(realChart).pipe(res);
      } else {
        res.end('window.Chart = class { constructor(ctx, cfg){ this.data = cfg.data; } update(){} resize(){} destroy(){} };');
      }
      return;
    }
    if (p === '/vendor/lucide.min.js' || p === '/vendor/gsap.min.js') {
      res.writeHead(200, { 'Content-Type': 'application/javascript; charset=utf-8' });
      res.end('');
      return;
    }
    if (p.startsWith('/dance-gifts/')) {
      res.writeHead(200, { 'Content-Type': 'image/svg+xml' });
      res.end('<svg xmlns="http://www.w3.org/2000/svg" width="32" height="32"></svg>');
      return;
    }
    if (p === '/overlay' || p === '/overlay/' || p === '/overlay.html') {
      const html = fs.readFileSync(path.join(PUBLIC_DIR, 'overlay.html'), 'utf8');
      res.writeHead(200, { 'Content-Type': 'text/html; charset=utf-8', 'Cache-Control': 'no-cache, must-revalidate' });
      res.end(html);
      return;
    }
    if (p === '/api/overlay/events') {
      res.writeHead(200, {
        'Content-Type': 'text/event-stream; charset=utf-8',
        'Cache-Control': 'no-cache, must-revalidate',
        Connection: 'keep-alive'
      });
      res.write(`event: overlay_init\ndata: ${JSON.stringify({ config: { enabled: true }, status: { connected: true } })}\n\n`);
      req.on('close', () => { try { res.end(); } catch {} });
      return;
    }

    if (p === '/api/stream/events' || p === '/api/events') {
      res.writeHead(200, {
        'Content-Type': 'text/event-stream',
        'Cache-Control': 'no-cache',
        Connection: 'keep-alive'
      });
      res.write(': ok\n\n');
      sseClients.add(res);
      req.on('close', () => sseClients.delete(res));
      return;
    }

    if (p.startsWith('/api/')) {
      const body = ['POST', 'PUT', 'PATCH', 'DELETE'].includes(method) ? await readJsonBody(req) : {};
      recorded.push({ method, path: p, search: url.search, body });

      if (p === '/api/auth/status') {
        res.writeHead(200, { 'Content-Type': 'application/json' });
        res.end(JSON.stringify({ pinEnabled: false, authenticated: true }));
        return;
      }
      if (p === '/api/bootstrap') {
        res.writeHead(200, { 'Content-Type': 'application/json' });
        res.end(JSON.stringify({
          backend: 'rust',
          accounts: buildAccounts(),
          streams: [],
          monitors: [],
          presets: {
            tiktok: { name: 'TikTok' },
            youtube: { name: 'YouTube' },
            facebook: { name: 'Facebook' }
          },
          system: { cpuPct: 12, memPct: 44, uptimeSec: 3600 },
          vpn: { tunUp: true, country: 'US', exitIp: '198.51.100.7' },
          kidsShorts: buildKidsSnapshot(),
          growth: { targets: [], clips: [], publishHistory: [] },
          facebook: { campaigns: [], summary: {} },
          analytics: { today: { usd: 0, coins: 0 } }
        }));
        return;
      }
      if (p === '/api/accounts' && method === 'GET') {
        res.writeHead(200, { 'Content-Type': 'application/json' });
        res.end(JSON.stringify({ ok: true, accounts: buildAccounts() }));
        return;
      }
      if (p === '/api/kids-shorts/state' && method === 'GET') {
        res.writeHead(200, { 'Content-Type': 'application/json' });
        res.end(JSON.stringify(buildKidsSnapshot()));
        return;
      }
      if (p === '/api/kids-shorts/produce' && method === 'POST') {
        isProducing = true;
        currentJob = {
          account: body.account || 'hades',
          template: body.template || 'shadow_guess',
          character: body.character || 'huggy',
          queue: [body.account || 'hades']
        };
        lastResult = null;
        res.writeHead(200, { 'Content-Type': 'application/json' });
        res.end(JSON.stringify({ ...buildKidsSnapshot(), job: currentJob }));
        return;
      }
      if (p === '/api/kids-shorts/cancel' && method === 'POST') {
        isProducing = false;
        currentJob = null;
        lastResult = { status: 'cancelled', message: 'Render detenido por operador.' };
        res.writeHead(200, { 'Content-Type': 'application/json' });
        res.end(JSON.stringify({ ...buildKidsSnapshot(), result: { cancelled: true, message: 'Render detenido por operador.' } }));
        return;
      }
      if (p === '/api/kids-shorts/analytics' && method === 'GET') {
        const isRefresh = url.searchParams.get('refresh') === '1';
        if (isRefresh) analyticsRefreshCount += 1;
        res.writeHead(200, { 'Content-Type': 'application/json' });
        res.end(JSON.stringify({
          ok: true,
          fromCache: !isRefresh,
          fetchedAt: '2026-12-14T03:00:00.000Z',
          totals: { subscribers: 529, views: 12450 + analyticsRefreshCount * 500, likes: 890, comments: 64, videos: 18 },
          channels: [
            {
              id: 'hades',
              name: 'Hades VKS',
              handle: '@hadesvks',
              subscribers: 120,
              avgViews: 900,
              totalViews: 6300 + analyticsRefreshCount * 500,
              totalLikes: 420,
              totalComments: 30,
              topVideo: { title: 'Top Hades Short', views: 2100 },
              videos: [
                { id: 'v1', title: 'Top Hades Short', views: 2100, likes: 180, comments: 14, url: 'https://www.youtube.com/shorts/v1', publishedAt: '2026-12-14' }
              ]
            }
          ]
        }));
        return;
      }
      const oauthStartMatch = p.match(/^\/api\/kids-shorts\/oauth\/([^/]+)\/start$/);
      if (oauthStartMatch && method === 'POST') {
        res.writeHead(200, { 'Content-Type': 'application/json' });
        res.end(JSON.stringify({
          ok: true,
          authUrl: `https://accounts.google.com/o/oauth2/v2/auth?channel=${oauthStartMatch[1]}`
        }));
        return;
      }
      const zdMatch = p.match(/^\/api\/kids-shorts\/zendriver\/([^/]+)\/(cookies|verify)$/);
      if (zdMatch) {
        const action = zdMatch[2];
        if (action === 'cookies' && method === 'POST') {
          itskacksZdCookies = 19;
          res.writeHead(200, { 'Content-Type': 'application/json' });
          res.end(JSON.stringify({ ...buildKidsSnapshot(), result: { ok: true, count: 19 } }));
          return;
        }
        if (action === 'verify' && method === 'POST') {
          res.writeHead(200, { 'Content-Type': 'application/json' });
          res.end(JSON.stringify({ ...buildKidsSnapshot(), result: { ok: true, count: itskacksZdCookies } }));
          return;
        }
        if (action === 'cookies' && method === 'DELETE') {
          itskacksZdCookies = 0;
          res.writeHead(200, { 'Content-Type': 'application/json' });
          res.end(JSON.stringify({ ...buildKidsSnapshot(), deleted: { ok: true }, result: { ok: true } }));
          return;
        }
      }
      const uploadMatch = p.match(/^\/api\/kids-shorts\/videos\/([^/]+)\/upload$/);
      if (uploadMatch && method === 'POST') {
        const fn = decodeURIComponent(uploadMatch[1]);
        videos = videos.map((v) => (v.filename === fn ? { ...v, status: 'success', uploadStatus: 'success', youtubeVideoId: 'abc123XYZ99' } : v));
        res.writeHead(200, { 'Content-Type': 'application/json' });
        res.end(JSON.stringify({ ...buildKidsSnapshot(), result: { status: 'success', video_id: 'abc123XYZ99' } }));
        return;
      }
      const delVidMatch = p.match(/^\/api\/kids-shorts\/videos\/([^/]+)$/);
      if (delVidMatch && method === 'DELETE') {
        const fn = decodeURIComponent(delVidMatch[1]);
        videos = videos.filter((v) => v.filename !== fn);
        res.writeHead(200, { 'Content-Type': 'application/json' });
        res.end(JSON.stringify({ ...buildKidsSnapshot(), deleted: { filename: fn }, result: { filename: fn } }));
        return;
      }
      if (p === '/api/kids-shorts/remotion/state' && method === 'GET') {
        res.writeHead(200, { 'Content-Type': 'application/json' });
        res.end(JSON.stringify(remotionState));
        return;
      }
      if (p === '/api/kids-shorts/remotion/produce' && method === 'POST') {
        remotionState = {
          ok: true,
          running: true,
          job: { stage: 'script', pct: 25, message: 'Generando guion Remotion...' },
          lastResult: null,
          logs: ['[Remotion] Inicio de render', '[Remotion] Guion generado']
        };
        res.writeHead(200, { 'Content-Type': 'application/json' });
        res.end(JSON.stringify(remotionState));
        return;
      }
      if (p === '/api/kids-shorts/remotion/cancel' && method === 'POST') {
        remotionState = {
          ok: true,
          running: false,
          cancelled: true,
          message: 'Render Remotion detenido.',
          job: null,
          lastResult: null,
          logs: ['[Remotion] Cancelado por usuario']
        };
        res.writeHead(200, { 'Content-Type': 'application/json' });
        res.end(JSON.stringify(remotionState));
        return;
      }
      if (p === '/api/kids-shorts/trending-characters' && method === 'GET') {
        res.writeHead(200, { 'Content-Type': 'application/json' });
        res.end(JSON.stringify({ ok: true, available: true, updatedAt: '2026-12-14T00:00:00.000Z', scrapedVideosCount: 12, installedCount: 2, totalCatalogCount: 2, characters: [] }));
        return;
      }

      // Generic OK fallback for unrelated background polls (warmup, vtuber, etc.)
      res.writeHead(200, { 'Content-Type': 'application/json' });
      res.end(JSON.stringify({ ok: true, accounts: [], profiles: [], items: [], clips: [], targets: [] }));
      return;
    }

    // Synthetic media placeholders so <video> / poster never trigger 404
    if (p.startsWith('/kids-shorts-media/')) {
      if (p.endsWith('.jpg')) {
        const tinyPng = Buffer.from('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==', 'base64');
        res.writeHead(200, { 'Content-Type': 'image/png' });
        res.end(tinyPng);
        return;
      }
      res.writeHead(200, { 'Content-Type': 'video/mp4' });
      res.end(Buffer.alloc(0));
      return;
    }

    const rel = p === '/' ? 'index.html' : p.replace(/^\/+/, '');
    const filePath = path.join(PUBLIC_DIR, rel);
    if (filePath.startsWith(PUBLIC_DIR) && fs.existsSync(filePath) && fs.statSync(filePath).isFile()) {
      const ext = path.extname(filePath).toLowerCase();
      const mime = {
        '.html': 'text/html; charset=utf-8',
        '.js': 'application/javascript; charset=utf-8',
        '.css': 'text/css; charset=utf-8',
        '.svg': 'image/svg+xml',
        '.png': 'image/png',
        '.json': 'application/json'
      }[ext] || 'application/octet-stream';
      res.writeHead(200, { 'Content-Type': mime, 'Cache-Control': 'no-cache, must-revalidate' });
      fs.createReadStream(filePath).pipe(res);
      return;
    }
    res.writeHead(404);
    res.end('Not found');
  });

  return {
    server,
    recorded,
    emitSse,
    markAngelConnected() {
      angelConnected = true;
      angelExpired = false;
    }
  };
}

describe('Phase 2 Kids Shorts & YouTube Accounts UI', () => {
  it('mantiene contratos estáticos de cancelación, OAuth postMessage, Remotion SSE, chart theme y overlay.html intacto', () => {
    const html = fs.readFileSync(path.join(PUBLIC_DIR, 'index.html'), 'utf8');
    const ksJs = fs.readFileSync(path.join(PUBLIC_DIR, 'kids_shorts_ui.js'), 'utf8');
    const appJs = fs.readFileSync(path.join(PUBLIC_DIR, 'app.js'), 'utf8');
    const overlayHtml = fs.readFileSync(path.join(PUBLIC_DIR, 'overlay.html'), 'utf8');

    assert.match(html, /id="ksCancelProduceBtn"/);
    assert.match(ksJs, /\/api\/kids-shorts\/cancel/);
    assert.match(ksJs, /renderChart\(\)/);
    assert.doesNotMatch(ksJs, /renderChannelChart\(/);
    assert.doesNotMatch(ksJs, /window\.open\(res\.authUrl,\s*'_blank',\s*'noopener'\)/);
    assert.match(appJs, /remotion_studio_state/);
    assert.match(appJs, /kids_shorts_oauth/);
    assert.match(appJs, /p9x_youtube_oauth_done/);
    assert.match(overlayHtml, /overlay_init/);
    assert.doesNotMatch(overlayHtml, /anime\.min\.js/);
  });

  it('valida cuentas YouTube readOnly en #tab-accounts, Hub, cancelación, SSE logs, analytics?refresh=1, Remotion y 0 overflow en 1440x900 y 390x844 (oscuro/claro)', async () => {
    assert.equal(fs.existsSync(CHROME_BIN), true, `Chromium local requerido en ${CHROME_BIN}`);

    const fixture = buildKidsShortsFixtureServer();
    await new Promise((resolve) => fixture.server.listen(0, '127.0.0.1', resolve));
    const port = fixture.server.address().port;
    const baseUrl = `http://127.0.0.1:${port}`;

    const tmpProfile = await fs.promises.mkdtemp(path.join(os.tmpdir(), 'p9x-ks-ui-'));
    const debugPort = 20000 + Math.floor(Math.random() * 15000);
    const chrome = spawn(CHROME_BIN, [
      '--headless=new',
      '--disable-gpu',
      '--no-first-run',
      '--no-default-browser-check',
      `--user-data-dir=${tmpProfile}`,
      `--remote-debugging-port=${debugPort}`,
      ...(process.getuid?.() === 0 ? ['--no-sandbox'] : []),
      'about:blank'
    ], { detached: true, stdio: 'ignore' });

    let cdp = null;
    const consoleErrors = [];
    const networkErrors = [];

    try {
      const wsUrl = await waitForDevToolsWs(debugPort);
      cdp = await createCdpClient(wsUrl);
      await cdp.send('Page.enable');
      await cdp.send('Runtime.enable');
      await cdp.send('Network.enable');

      cdp.on('Runtime.exceptionThrown', (ev) => {
        const text = ev?.exceptionDetails?.exception?.description || ev?.exceptionDetails?.text || 'pageerror';
        consoleErrors.push(text);
      });
      cdp.on('Runtime.consoleAPICalled', (ev) => {
        if (ev.type === 'error') {
          consoleErrors.push((ev.args || []).map((a) => a.value || a.description || '').join(' '));
        }
      });
      cdp.on('Network.responseReceived', (ev) => {
        if (ev.response.url.startsWith(baseUrl) && ev.response.status >= 400) {
          networkErrors.push(`${ev.response.status} ${ev.response.url}`);
        }
      });

      await cdp.send('Emulation.setDeviceMetricsOverride', {
        width: 1440, height: 900, deviceScaleFactor: 1, mobile: false
      });

      const evalJs = async (expression) => {
        const res = await cdp.send('Runtime.evaluate', { expression, awaitPromise: true, returnByValue: true });
        if (res.exceptionDetails) {
          throw new Error(res.exceptionDetails.exception?.description || res.exceptionDetails.text || 'eval error');
        }
        return res.result?.value;
      };

      await cdp.send('Page.navigate', { url: baseUrl });
      // Wait for bootstrap + Kids Shorts snapshot hydration
      await evalJs(`new Promise((resolve, reject) => {
        const deadline = Date.now() + 8000;
        const tick = () => {
          if (window.Projecto9xKidsShorts?.getState?.()?.channels?.length === 4 && window.Projecto9xHub) {
            resolve(true);
            return;
          }
          if (Date.now() > deadline) { reject(new Error('Timeout esperando hidratación')); return; }
          setTimeout(tick, 60);
        };
        tick();
      })`);

      // Mock window.open to capture popup options without spawning new tabs
      await evalJs(`(() => {
        window.__p9xOpened = [];
        window.open = (url, target, features) => {
          window.__p9xOpened.push({ url, target, features: features || '' });
          return { closed: false };
        };
        window.confirm = () => true;
      })()`);

      // 1) Verify Hub YouTube summary KPIs
      const hubInfo = await evalJs(`({
        status: document.getElementById('hubYtStatus')?.textContent?.trim(),
        shorts: document.getElementById('hubYtShortsTotal')?.textContent?.trim(),
        schedule: document.getElementById('hubYtSchedule')?.textContent?.trim(),
        accounts: document.getElementById('hubYtAccounts')?.textContent?.trim()
      })`);
      assert.match(hubInfo.status, /OAuth exp/i);
      assert.match(hubInfo.shorts, /18/);
      assert.match(hubInfo.shorts, /2 hoy/);
      assert.match(hubInfo.shorts, /1 pend/);
      assert.match(hubInfo.schedule, /14:09/);
      assert.match(hubInfo.accounts, /1 RTMP/);

      // 2) Verify #tab-accounts projected YouTube accounts (readOnly, no PUT/DELETE, OAuth start + postMessage)
      await evalJs(`window.Projecto9xHub.openPlatform('youtube', 'accounts')`);
      const accCheck = await evalJs(`(() => {
        const cards = Array.from(document.querySelectorAll('#accountsContainer .account-card'));
        const projected = cards.filter((c) => c.dataset.source === 'kids_shorts_oauth');
        const rtmp = cards.filter((c) => c.dataset.source !== 'kids_shorts_oauth');
        const badButtons = projected.reduce((acc, c) => acc + c.querySelectorAll('.btn-edit-acc, .btn-delete-acc').length, 0);
        const angelCard = document.querySelector('#accountsContainer .account-card[data-acc-id="yt-ks-angel"]');
        const itsCard = document.querySelector('#accountsContainer .account-card[data-acc-id="yt-ks-itskacks"]');
        const streamOpts = Array.from(document.querySelectorAll('#accountSelect option')).map((o) => o.value);
        return {
          projectedCount: projected.length,
          rtmpCount: rtmp.length,
          badButtons,
          angelText: angelCard?.textContent || '',
          itsText: itsCard?.textContent || '',
          streamOpts
        };
      })()`);
      assert.equal(accCheck.projectedCount, 4);
      assert.equal(accCheck.rtmpCount, 1);
      assert.equal(accCheck.badButtons, 0);
      assert.match(accCheck.angelText, /YouTube \/ Kids Shorts/);
      assert.match(accCheck.angelText, /OAuth expirado/);
      assert.match(accCheck.angelText, /Google_invalid_grant/);
      assert.match(accCheck.itsText, /Cuota pausada/);
      assert.match(accCheck.itsText, /14 cookies/);
      assert.ok(!accCheck.streamOpts.some((v) => v.startsWith('yt-ks-')), 'Las cuentas readOnly no deben aparecer en #accountSelect');

      // Click Renovar OAuth on angel from #tab-accounts
      await evalJs(`document.querySelector('#accountsContainer .account-card[data-acc-id="yt-ks-angel"] .btn-acc-yt-oauth').click()`);
      await new Promise((r) => setTimeout(r, 150));
      const opened = await evalJs(`window.__p9xOpened`);
      assert.equal(opened.length, 1);
      assert.match(opened[0].url, /channel=angel/);
      assert.ok(!opened[0].features.includes('noopener'), 'Popup OAuth no debe usar noopener para permitir postMessage');

      // Simulate OAuth callback postMessage
      fixture.markAngelConnected();
      await evalJs(`window.postMessage({ type: 'p9x_youtube_oauth_done', ok: true, channelId: 'angel', youtubeTitle: 'Angel VKS' }, '*')`);
      await new Promise((r) => setTimeout(r, 250));
      const angelAfter = await evalJs(`document.querySelector('#accountsContainer .account-card[data-acc-id="yt-ks-angel"]')?.textContent || ''`);
      assert.match(angelAfter, /OAuth2 Activo/);

      // Click Abrir Kids Shorts from #tab-accounts -> jumps to youtube/kids-shorts channels subview
      await evalJs(`document.querySelector('#accountsContainer .account-card[data-acc-id="yt-ks-hades"] .btn-acc-open-ks').click()`);
      await new Promise((r) => setTimeout(r, 120));
      const activeSubAfterJump = await evalJs(`document.querySelector('#ksSubNav .ks-subtab.active')?.dataset?.ksView`);
      assert.equal(activeSubAfterJump, 'channels');

      // 3) Kids Shorts Overview: dynamic channels/characters, produce + live SSE log + cancel + analytics?refresh=1
      await evalJs(`window.Projecto9xKidsShorts.openSubView('overview')`);
      const ovChecks = await evalJs(`({
        accountOpts: Array.from(document.querySelectorAll('#ksProduceAccount option')).map((o) => o.value),
        charOpts: Array.from(document.querySelectorAll('#ksProduceCharacter option')).map((o) => o.textContent)
      })`);
      assert.ok(ovChecks.accountOpts.includes('nova'), 'Selector de canal debe incluir canales dinámicos');
      assert.ok(ovChecks.charOpts.some((t) => t.includes('Shadow Neon')), 'Selector de personaje debe incluir dinámicos');

      // Start production -> cancel button appears
      await evalJs(`document.getElementById('ksProduceNowBtn').click()`);
      await new Promise((r) => setTimeout(r, 150));
      const prodUi = await evalJs(`({
        cancelDisplay: getComputedStyle(document.getElementById('ksCancelProduceBtn')).display,
        bannerText: document.getElementById('ksLiveJobBanner')?.textContent || ''
      })`);
      assert.notEqual(prodUi.cancelDisplay, 'none');
      assert.match(prodUi.bannerText, /Producción en curso/);

      // Emit real-time SSE kids_shorts_log
      fixture.emitSse('kids_shorts_log', { ts: '2026-12-14T03:05:00.000Z', level: 'error', message: 'Fallo simulado de prueba en pipeline TTS' });
      await new Promise((r) => setTimeout(r, 150));
      const topLog = await evalJs(`({
        firstText: document.querySelector('#ksLogsFeed .activity-row')?.textContent || '',
        firstClass: document.querySelector('#ksLogsFeed .activity-row')?.className || ''
      })`);
      assert.match(topLog.firstText, /Fallo simulado de prueba en pipeline TTS/);
      assert.match(topLog.firstClass, /lvl-error/);

      // Cancel production -> POST /api/kids-shorts/cancel
      await evalJs(`document.getElementById('ksCancelProduceBtn').click()`);
      await new Promise((r) => setTimeout(r, 150));
      const afterCancel = await evalJs(`({
        cancelDisplay: getComputedStyle(document.getElementById('ksCancelProduceBtn')).display,
        bannerText: document.getElementById('ksLiveJobBanner')?.textContent || ''
      })`);
      assert.equal(afterCancel.cancelDisplay, 'none');
      assert.match(afterCancel.bannerText, /Producción cancelada/);

      // Refresh analytics (?refresh=1)
      await evalJs(`document.getElementById('ksRefreshAnalyticsBtn').click()`);
      await new Promise((r) => setTimeout(r, 200));
      const analyticsTotals = await evalJs(`document.getElementById('ksAnalyticsTotals')?.textContent || ''`);
      assert.match(analyticsTotals, /en vivo/i);
      assert.ok(fixture.recorded.some((r) => r.path === '/api/kids-shorts/analytics' && r.search === '?refresh=1'));

      // 4) Schedule subview: effectiveTime jitter + dynamic channels
      await evalJs(`window.Projecto9xKidsShorts.openSubView('schedule')`);
      const schedText = await evalJs(`document.getElementById('ksScheduleList')?.textContent || ''`);
      assert.match(schedText, /Hoy ~14:09/);
      assert.match(schedText, /Nova Shorts/);

      // 5) Videos subview: full KidsVideoItem metadata, placeholder for empty thumbUrl, upload with metadata drawer, delete
      await evalJs(`window.Projecto9xKidsShorts.openSubView('videos')`);
      const vidCheck = await evalJs(`(() => {
        const card = document.querySelector('#ksVideosGrid .ks-video-card[data-file="hades_shadow_001.mp4"]');
        return {
          text: card?.textContent || '',
          hasPlaceholder: Boolean(card?.querySelector('.ks-video-poster-placeholder')),
          brokenImgs: Array.from(document.querySelectorAll('#ksVideosGrid img')).filter((i) => !i.getAttribute('src')).length
        };
      })()`);
      assert.match(vidCheck.text, /Poppy Playtime/);
      assert.match(vidCheck.text, /QA 9\.2/);
      assert.match(vidCheck.text, /Reveal:/);
      assert.match(vidCheck.text, /Subtítulos y contraste verificados/);
      assert.equal(vidCheck.hasPlaceholder, true);
      assert.equal(vidCheck.brokenImgs, 0);

      await evalJs(`(() => {
        const card = document.querySelector('#ksVideosGrid .ks-video-card[data-file="hades_shadow_001.mp4"]');
        card.querySelector('.ks-vid-privacy-sel').value = 'unlisted';
        card.querySelector('.ks-vid-tags-inp').value = 'shorts,horror';
        card.querySelector('.ks-vid-comment-inp').value = 'Comenta tu favorito';
        card.querySelector('.ks-vid-upload-btn').click();
      })()`);
      await new Promise((r) => setTimeout(r, 200));
      const upReq = fixture.recorded.find((r) => r.path === '/api/kids-shorts/videos/hades_shadow_001.mp4/upload');
      assert.ok(upReq, 'Debe invocar upload de video');
      assert.equal(upReq.body.privacy, 'unlisted');
      assert.equal(upReq.body.tags, 'shorts,horror');
      assert.equal(upReq.body.pinnedComment, 'Comenta tu favorito');

      await evalJs(`document.querySelector('#ksVideosGrid .ks-video-card[data-file="angel_battle_002.mp4"] .ks-vid-del-btn').click()`);
      await new Promise((r) => setTimeout(r, 200));
      const remCardCount = await evalJs(`document.querySelectorAll('#ksVideosGrid .ks-video-card').length`);
      assert.equal(remCardCount, 1);

      // 6) Remotion Studio: produce + SSE remotion_studio_state + cancel
      await evalJs(`window.Projecto9xKidsShorts.openSubView('remotion')`);
      await evalJs(`(() => {
        document.getElementById('ksRemTopic').value = '3 errores críticos al configurar Proxmox';
        document.getElementById('ksRemProduceBtn').click();
      })()`);
      await new Promise((r) => setTimeout(r, 150));
      fixture.emitSse('remotion_studio_state', {
        ok: true,
        running: true,
        job: { stage: 'render', pct: 70, message: 'Renderizando escenas 9:16...' },
        logs: ['[Remotion] Escena 5/7 lista']
      });
      await new Promise((r) => setTimeout(r, 150));
      const remMid = await evalJs(`({
        pct: document.getElementById('ksRemPctText')?.textContent?.trim(),
        stage: document.getElementById('ksRemStageText')?.textContent?.trim()
      })`);
      assert.equal(remMid.pct, '70%');
      assert.match(remMid.stage, /Renderizando escenas/);

      await evalJs(`document.getElementById('ksRemCancelBtn').click()`);
      await new Promise((r) => setTimeout(r, 150));
      const remAfterCancel = await evalJs(`({
        cancelDisplay: getComputedStyle(document.getElementById('ksRemCancelBtn')).display,
        stage: document.getElementById('ksRemStageText')?.textContent?.trim()
      })`);
      assert.equal(remAfterCancel.cancelDisplay, 'none');
      assert.match(remAfterCancel.stage, /detenido/i);

      // 7) Channels Zendriver save/verify/delete
      await evalJs(`window.Projecto9xKidsShorts.openSubView('channels')`);
      await evalJs(`(() => {
        const form = document.querySelector('#ksOAuthChannelsBox .ks-zd-form[data-channel="itskacks"]');
        form.querySelector('.ks-zd-cookies-inp').value = 'SID=demo1; SAPISID=demo2';
        form.querySelector('.ks-zd-save').click();
      })()`);
      await new Promise((r) => setTimeout(r, 150));
      assert.ok(fixture.recorded.some((r) => r.method === 'POST' && r.path === '/api/kids-shorts/zendriver/itskacks/cookies'));

      // 8) Dual theme (dark & light) + responsive 1440x900 & 390x844 overflow audit across Hub, Accounts & all 6 Kids Shorts subviews
      for (const [width, height, mobile] of [[1440, 900, false], [390, 844, true]]) {
        await cdp.send('Emulation.setDeviceMetricsOverride', {
          width, height, deviceScaleFactor: 1, mobile
        });
        for (const theme of ['dark', 'light']) {
          await evalJs(`window.Projecto9xHub.setTheme('${theme}')`);
          await new Promise((r) => setTimeout(r, 60));

          const views = [
            { label: 'hub', run: `window.Projecto9xHub.openHome()` },
            { label: 'accounts', run: `window.Projecto9xHub.openPlatform('youtube', 'accounts')` },
            { label: 'ks/overview', run: `window.Projecto9xHub.openPlatform('youtube', 'kids-shorts'); window.Projecto9xKidsShorts.openSubView('overview');` },
            { label: 'ks/remotion', run: `window.Projecto9xKidsShorts.openSubView('remotion')` },
            { label: 'ks/schedule', run: `window.Projecto9xKidsShorts.openSubView('schedule')` },
            { label: 'ks/videos', run: `window.Projecto9xKidsShorts.openSubView('videos')` },
            { label: 'ks/channels', run: `window.Projecto9xKidsShorts.openSubView('channels')` },
            { label: 'ks/radar', run: `window.Projecto9xKidsShorts.openSubView('radar')` }
          ];

          for (const v of views) {
            await evalJs(v.run);
            await new Promise((r) => setTimeout(r, 40));
            const overflow = await evalJs(`Math.max(document.documentElement.scrollWidth, document.body.scrollWidth) - window.innerWidth`);
            assert.ok(overflow <= 1, `${v.label} @ ${width}x${height} (${theme}): overflow horizontal de ${overflow}px`);
          }
        }
      }

      // Ensure zero forbidden PUT/DELETE calls against projected accounts
      const forbiddenAccWrites = fixture.recorded.filter((r) =>
        ['PUT', 'DELETE'].includes(r.method) && r.path.startsWith('/api/accounts/yt-ks-')
      );
      assert.deepEqual(forbiddenAccWrites, [], 'Nunca debe enviarse PUT/DELETE /api/accounts para cuentas readOnly');
      assert.deepEqual(consoleErrors, [], `Errores de consola/JS: ${consoleErrors.join('; ')}`);
      assert.deepEqual(networkErrors, [], `Errores HTTP >= 400: ${networkErrors.join('; ')}`);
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
      fixture.server.close();
      await fs.promises.rm(tmpProfile, { recursive: true, force: true, maxRetries: 10, retryDelay: 100 });
    }
  });
});
