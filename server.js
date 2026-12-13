import { execFile } from 'child_process';
import crypto from 'crypto';
import express from 'express';
import fs from 'fs';
import os from 'os';
import path from 'path';
import { fileURLToPath } from 'url';
import { AccountStore } from './account_store.js';
import { ChannelMonitor } from './channel_monitor.js';
import { YouTubeDiscoveryService } from './youtube_scraper.js';
import { VpnManager } from './vpn_manager.js';
import { AlertEngine } from './alert_engine.js';
import { GrowthStudio, generateTikTokClipPackAI, scrubBotTells } from './growth_studio.js';
import { LiveTtsCoHost } from './tts_cohost.js';
import {
  listVtuberProfiles,
  getVtuberProfile,
  saveVtuberProfile,
  deleteVtuberProfile,
  saveVtuberClipBuffer,
  deleteVtuberClip,
  buildGoogleFlowPrompts
} from './vtuber_store.js';
import { LiveAnalyticsStore } from './live_analytics.js';
import { LiveScheduler } from './live_scheduler.js';
import { RobloxBridge } from './roblox_bridge.js';
import { KidsShortsBridge, KIDS_SHORTS_DEFAULT_BASE_DIR } from './kids_shorts_bridge.js';
import { RemotionStudioBridge, REMOTION_STUDIO_DIR } from './remotion_studio_bridge.js';
import { FacebookReelsStudio } from './facebook_reels.js';
import { SafetyMonitor } from './safety_monitor.js';
import { WarmupEngine } from './warmup_engine.js';
import { buildWindowsLauncherBat } from './windows_launcher.js';
import { cleanHandle } from './utils.js';
import {
  StreamManager,
  QUALITY_PROFILES,
  DONATION_STYLES,
  TIKTOK_TOPICS,
  DANCE_PARTY_STYLES,
  validateTikTokPolicyCompliance,
  listDanceMusicTracks,
  addDanceMusicTrack,
  deleteDanceMusicTrack,
  ensureDancePartyAssets,
  renderDancePreviewPng
} from './stream_engine.js';

const __filename = fileURLToPath(import.meta.url);
const __dirname = path.dirname(__filename);

const app = express();
app.use((req, res, next) => {
  const remote = req.socket?.remoteAddress || '';
  if (remote === '10.200.9.2' || remote === '::ffff:10.200.9.2') {
    return res.status(403).json({ success: false, error: 'Acceso denegado desde el namespace VPN aislado.' });
  }
  return next();
});
const jsonParserDefault = express.json({ limit: '2mb' });
const jsonParserMedia = express.json({ limit: '30mb' });
app.use((req, res, next) => {
  if (req.path === '/api/alerts/gifs' || req.path === '/api/alerts/sounds' || req.path === '/api/dance-party/music' || req.path === '/api/voice-studio/clone') {
    return jsonParserMedia(req, res, next);
  }
  return jsonParserDefault(req, res, next);
});
app.use((err, req, res, next) => {
  if (err && err.type === 'entity.parse.failed') {
    return res.status(400).json({ success: false, error: 'JSON inválido en la petición.' });
  }
  if (err && err.type === 'entity.too.large') {
    return res.status(413).json({ success: false, error: 'El archivo excede el tamaño máximo permitido.' });
  }
  return next(err);
});
app.use(express.static(path.join(__dirname, 'public'), {
  setHeaders: (res, filePath) => {
    if (/\.(html|js|css)$/i.test(filePath)) {
      res.setHeader('Cache-Control', 'no-cache, no-store, must-revalidate');
    }
  }
}));
app.use('/alerts-assets/gifs', express.static(path.join(__dirname, 'alerts', 'gifs')));
app.use('/alerts-assets/sounds', express.static(path.join(__dirname, 'alerts', 'sounds')));
app.use('/alerts-assets/tts', express.static(path.join(__dirname, 'alerts', 'tts_cache')));
app.use('/dance-music', requireAuth, express.static(path.join(__dirname, 'dance_party', 'music')));
app.use('/dance-gifts', express.static(path.join(__dirname, 'dance_party', 'assets', 'gifts'), {
  setHeaders: (res) => { res.setHeader('Cache-Control', 'public, max-age=86400'); }
}));
app.use('/clips-assets', requireAuth, express.static(path.join(__dirname, 'growth_clips'), {
  setHeaders: (res, filePath) => {
    if (filePath.endsWith('.mp4')) {
      res.setHeader('Content-Type', 'video/mp4');
    }
  }
}));
app.use('/kids-shorts-videos', requireAuth, express.static(path.join(KIDS_SHORTS_DEFAULT_BASE_DIR, 'output'), {
  setHeaders: (res, filePath) => {
    if (filePath.endsWith('.mp4')) {
      res.setHeader('Content-Type', 'video/mp4');
    }
  }
}));
app.use('/remotion-qa-stills', requireAuth, express.static(path.join(REMOTION_STUDIO_DIR, 'qa_stills'), {
  setHeaders: (res) => { res.setHeader('Cache-Control', 'no-store'); }
}));

// Modern local vendor libraries (Chart.js v4, GSAP v3, Lucide SVG Icons)
const VENDOR_ASSETS = {
  'chart.umd.min.js': path.join(__dirname, 'node_modules', 'chart.js', 'dist', 'chart.umd.min.js'),
  'gsap.min.js': path.join(__dirname, 'node_modules', 'gsap', 'dist', 'gsap.min.js'),
  'lucide.min.js': path.join(__dirname, 'node_modules', 'lucide', 'dist', 'umd', 'lucide.min.js')
};
app.get('/vendor/:asset', (req, res) => {
  const file = VENDOR_ASSETS[String(req.params.asset || '')];
  if (!file) return res.status(404).end();
  res.setHeader('Cache-Control', 'public, max-age=86400');
  return res.sendFile(file);
});

const vpn = new VpnManager();
const USE_TIKTOK_VPN = process.env.P9X_USE_VPN === '1';
const vpnTikTokRunner = (args, timeoutMs) => vpn.runTikTokManager(args, timeoutMs);
const TIKTOK_VENV_PY = path.join(__dirname, 'venv', 'bin', 'python');
const TIKTOK_MANAGER_PY = path.join(__dirname, 'tiktok', 'tiktok_manager.py');
const TIKTOK_WARMUP_PY = path.join(__dirname, 'tiktok', 'tiktok_warmup.py');
const vpnWarmupRunner = (args, timeoutMs) => vpn.runTikTokWarmup(args, timeoutMs);
const directWarmupRunner = (args, timeoutMs = 960000) => new Promise((resolve, reject) => {
  execFile(
    TIKTOK_VENV_PY,
    [TIKTOK_WARMUP_PY, ...(Array.isArray(args) ? args : [])],
    {
      cwd: __dirname,
      env: { ...process.env, P9X_DIRECT_MODE: '1' },
      timeout: Math.max(960000, Number(timeoutMs || 960000)),
      maxBuffer: 8 * 1024 * 1024
    },
    (err, stdout, stderr) => {
      if (err) {
        const wrapped = new Error((stderr || stdout || err.message || 'Error ejecutando tiktok_warmup directo').trim().slice(0, 400));
        wrapped.stdout = stdout || '';
        wrapped.stderr = stderr || '';
        wrapped.exitCode = typeof err.code === 'number' ? err.code : 1;
        return reject(wrapped);
      }
      resolve({ stdout: stdout || '', stderr: stderr || '', exitCode: 0 });
    }
  );
});
const tiktokDirectRunner = (args, timeoutMs = 120000) => new Promise((resolve, reject) => {
  execFile(
    TIKTOK_VENV_PY,
    [TIKTOK_MANAGER_PY, ...(Array.isArray(args) ? args : [])],
    {
      cwd: __dirname,
      env: { ...process.env, P9X_DIRECT_MODE: '1' },
      timeout: Math.max(10000, Number(timeoutMs || 120000)),
      maxBuffer: 8 * 1024 * 1024
    },
    (err, stdout, stderr) => {
      if (err) {
        const wrapped = new Error((stderr || stdout || err.message || 'Error ejecutando tiktok_manager directo').trim().slice(0, 400));
        wrapped.stdout = stdout || '';
        wrapped.stderr = stderr || '';
        wrapped.exitCode = typeof err.code === 'number' ? err.code : 1;
        return reject(wrapped);
      }
      resolve({ stdout: stdout || '', stderr: stderr || '', exitCode: 0 });
    }
  );
});
const tiktokRunner = USE_TIKTOK_VPN ? vpnTikTokRunner : tiktokDirectRunner;
const tiktokProxyHost = USE_TIKTOK_VPN ? '10.200.9.2' : '127.0.0.1';
const store = new AccountStore({ tiktokRunner });
let lastStreamVpnRecoveryAt = 0;
const ensureVpnReady = async (reason = 'stream_reconnect') => {
  const st = await vpn.refreshStatus(true);
  if (st?.tunUp) return { ok: true, recovered: false };
  if (vpn._manualOff) return { ok: false, reason: 'manual_off' };
  const now = Date.now();
  if (now - lastStreamVpnRecoveryAt < 60_000) {
    return { ok: false, reason: 'cooldown' };
  }
  lastStreamVpnRecoveryAt = now;
  const res = await vpn.triggerFailover(reason);
  broadcast('vpn_watchdog', vpn.getWatchdogSnapshot());
  const after = await vpn.refreshStatus(true);
  return { ok: Boolean(after?.tunUp), recovered: Boolean(after?.tunUp), action: res?.action || '' };
};
const manager = new StreamManager({
  tiktokRunner,
  tiktokProxyHost,
  ensureVpnReady: USE_TIKTOK_VPN ? ensureVpnReady : null
});
const discovery = new YouTubeDiscoveryService(store);
const monitor = new ChannelMonitor(store, manager, discovery);
const alerts = new AlertEngine({ store, manager });
manager.setAlertProvider(alerts);
function resolveSimulcastDestinations(extraAccountIds = [], primaryAccountId = '') {
  if (!Array.isArray(extraAccountIds) || extraAccountIds.length === 0) return [];
  const seen = new Set([String(primaryAccountId || '')]);
  const out = [];
  for (const rawId of extraAccountIds) {
    const id = String(rawId || '').trim();
    if (!id || seen.has(id)) continue;
    seen.add(id);
    const acc = store.getAccountRaw(id);
    if (!acc || acc.platform === 'tiktok') continue; // TikTok usa sala/proxy propio; Simulcast soporta RTMP directo (YouTube/Kick/Twitch/FB/Custom)
    const serverBase = String(acc.rtmpServer || '').trim();
    const key = String(acc.streamKey || '').trim();
    if (!/^rtmps?:\/\//i.test(serverBase) || !key) continue;
    const url = serverBase.endsWith('/') ? `${serverBase}${key}` : `${serverBase}/${key}`;
    out.push({ id: acc.id, name: acc.name, platform: acc.platform, url });
    if (out.length >= 4) break;
  }
  return out;
}

const growth = new GrowthStudio({
  store,
  manager,
  alerts,
  discovery,
  tiktokRunner,
  vpnTikTokRunner,
  tiktokDirectRunner,
  vaapiSupported: Boolean(manager.getSystemMetrics().vaapiSupported),
  enableSchedulers: true
});
const ttsCoHost = new LiveTtsCoHost({ store, manager, alerts });
manager.on('game_tts', (ev) => {
  const cfg = store.getTtsConfig?.();
  if (!cfg?.enabled || !ev?.text) return;
  ttsCoHost.enqueueSpeak({
    streamId: ev.streamId || 'all',
    type: 'game',
    user: 'Arena',
    text: ev.text,
    priority: Number(ev.priority) || 1,
    useAi: false
  });
});
const liveAnalytics = new LiveAnalyticsStore({ manager });
const liveScheduler = new LiveScheduler({
  store,
  manager,
  resolveExtraDestinations: resolveSimulcastDestinations,
  enableLoop: true
});
vpn.startWatchdog(() => store.getVpnWatchdogConfig());
const robloxBridge = new RobloxBridge();
robloxBridge.start();
const kidsShorts = new KidsShortsBridge({ enableScheduler: true });
const facebookReels = new FacebookReelsStudio({ store, growth, enableScheduler: true });
const safetyMonitor = new SafetyMonitor({ store, manager, vpn, tiktokRunner, requireVpn: USE_TIKTOK_VPN });
const warmup = new WarmupEngine({
  store,
  manager,
  growth,
  vpnWarmupRunner,
  directWarmupRunner,
  enableScheduler: true
});

const sseClients = new Set();
const overlaySseClients = new Set();

function getActiveStreamsKbps() {
  let total = 0;
  for (const s of manager.listStreams()) {
    if (s.status === 'running' || s.status === 'starting') {
      const n = parseFloat(s.stats?.bitrate);
      if (Number.isFinite(n) && n > 0) total += n;
    }
  }
  return total;
}

function buildSystemPayload(sampleNetwork = true) {
  const kbps = getActiveStreamsKbps();
  return {
    ...manager.getSystemMetrics(),
    network: sampleNetwork ? vpn.sampleNetworkStats(kbps) : vpn.getNetworkSnapshot(kbps),
    vpn: vpn.getCachedSummary(),
  };
}

function broadcast(eventName, payload) {
  const frame = `event: ${eventName}\ndata: ${JSON.stringify(payload)}\n\n`;
  for (const client of sseClients) {
    try {
      client.write(frame);
    } catch {
      sseClients.delete(client);
    }
  }
}

function broadcastOverlay(eventName, payload) {
  const frame = `event: ${eventName}\ndata: ${JSON.stringify(payload)}\n\n`;
  for (const client of overlaySseClients) {
    try {
      client.write(frame);
    } catch {
      overlaySseClients.delete(client);
    }
  }
}

const lastStreamStatus = new Map();
manager.on('stream_status', (s) => {
  broadcast('stream_status', s);
  const prevStatus = s?.id ? lastStreamStatus.get(s.id) : undefined;
  if (s?.id) lastStreamStatus.set(s.id, s.status);
  if (prevStatus !== 'running' && s?.status === 'running' && store.getGrowthFunnelConfig().enabled) {
    setTimeout(() => {
      try {
        growth.syncFunnelToActiveStreams();
      } catch {}
    }, 1500).unref?.();
  }
});
manager.on('stream_stats', (p) => broadcast('stream_stats', p));
manager.on('stream_log', (l) => broadcast('stream_log', l));
manager.on('stream_removed', (r) => {
  if (r?.id) lastStreamStatus.delete(r.id);
  broadcast('stream_removed', r);
});
monitor.on('monitors_updated', (m) => broadcast('monitors', m));
growth.on('growth_state', (g) => broadcast('growth_state', g));
growth.on('growth_clip_job', (j) => broadcast('growth_clip_job', j));
growth.on('growth_activity', (a) => broadcast('growth_activity', a));
ttsCoHost.on('tts_speak', (rec) => {
  broadcast('tts_speak', rec);
  broadcastOverlay('tts_speak', rec);
  if (rec?.text) {
    const streams = manager.listStreams();
    for (const s of streams) {
      if (s.status !== 'running') continue;
      if (s.config?.mode !== 'dance_party') continue;
      const st = s.config?.danceParty?.style;
      if (st !== 'goku_live' && st !== 'vtuber_flow') continue;
      if (rec.streamId && rec.streamId !== 'all' && rec.streamId !== s.id) continue;
      manager.sendDanceEvent(s.id, {
        type: st === 'vtuber_flow' ? 'vtuber_speech' : 'goku_speech',
        user: rec.user || '',
        text: rec.text,
        duration: Number(rec.duration) || 3.6,
        mood: rec.type || 'chat'
      });
    }
  }
});
liveAnalytics.on('analytics_updated', (s) => broadcast('analytics_updated', s));
liveScheduler.on('schedules_updated', (s) => broadcast('schedules_updated', s));
alerts.on('alert_trigger', (a) => {
  broadcast('alert_trigger', a);
  broadcastOverlay('alert_trigger', a);
});
alerts.on('alert_clear', (p) => {
  broadcast('alert_clear', p);
  broadcastOverlay('alert_clear', p);
});
alerts.on('alerts_config', (c) => {
  broadcast('alerts_config', c);
  broadcastOverlay('alerts_overlay_config', alerts.getOverlayPublicConfig());
});
alerts.on('alerts_status', (st) => broadcast('alerts_status', st));
alerts.on('chat_message', (msg) => broadcast('alerts_chat', msg));
alerts.on('tiktok_live_event', (ev) => {
  if (ev && ev.streamId) {
    manager.recordStreamInteraction(ev.streamId, ev);
  }
  if (ev) {
    const rbxListener = alerts.listeners?.get?.('roblox');
    const isDuplicateStream =
      ev.streamId !== 'roblox' &&
      ev.target &&
      rbxListener &&
      !rbxListener.stopped &&
      rbxListener.state === 'connected' &&
      String(rbxListener.target || '').toLowerCase() === String(ev.target || '').toLowerCase();
    if (!isDuplicateStream) {
      robloxBridge.handleTikTokEvent(ev);
    }
  }
});
robloxBridge.on('roblox_state', (r) => broadcast('roblox_state', r));
manager.on('roblox_ingest', (st) => broadcast('roblox_ingest', st));
kidsShorts.on('kids_shorts_state', (ks) => broadcast('kids_shorts_state', ks));
kidsShorts.on('kids_shorts_log', (kl) => broadcast('kids_shorts_log', kl));
const remotionStudio = new RemotionStudioBridge();
remotionStudio.on('state', (st) => broadcast('remotion_studio_state', st));
remotionStudio.on('completed', () => {
  broadcast('kids_shorts_state', kidsShorts.getStateSnapshot());
});
facebookReels.on('facebook_state', (fb) => broadcast('facebook_state', fb));
warmup.on('warmup_state', (wu) => broadcast('warmup_state', wu));
warmup.on('warmup_activity', (wa) => broadcast('warmup_activity', wa));
safetyMonitor.on('safety_updated', (sf) => broadcast('safety_updated', sf));
safetyMonitor.on('safety_alert', (al) => {
  if (al?.type === 'active_violation' && al.accountId) {
    const activeStreams = manager.listStreams().filter(
      (st) => st.config?.accountId === al.accountId && ['starting', 'running', 'reconnecting'].includes(st.status)
    );
    for (const st of activeStreams) {
      const inst = manager.getStream?.(st.id);
      if (al.violationType === 'all_nr' || al.isPermanent) {
        if (st.config?.antiRestriction !== false) {
          inst?.addLog?.('warn', `🛡️ Auto-protección LIVE: deteniendo stream automáticamente por restricción activa (${al.violationType || 'violation'}: ${al.reason || al.title}).`);
          if (inst) inst.lastError = `safety_restricted:${al.violationType || 'violation'}`;
          Promise.resolve(manager.stopStream(st.id)).catch(() => {});
        }
      } else if (al.violationType === 'nr_gift_ban') {
        const remainingMs = al.endTime && (al.endTime * 1000) > Date.now()
          ? ((al.endTime * 1000) - Date.now())
          : (12 * 60 * 1000);
        ttsCoHost.muteGiftsForStream(st.id, remainingMs);
        inst?.addLog?.('warn', `🛡️ Auto-protección LIVE: anuncios de regalos TTS silenciados temporalmente por nr_gift_ban (${al.reason || al.title}).`);
      }
    }
  }
  broadcast('safety_alert', al);
});

let systemTickRunning = false;
const systemTickTimer = setInterval(async () => {
  if (systemTickRunning || shuttingDown) return;
  if (sseClients.size === 0 && manager.getActiveStreamCount() === 0) return;
  systemTickRunning = true;
  try {
    await vpn.refreshNetworkFromDaemon(getActiveStreamsKbps());
    if (sseClients.size > 0) {
      broadcast('system', buildSystemPayload(false));
    }
  } catch (err) {
    console.warn('[Server] Error refrescando telemetría VPN:', err?.message || err);
  } finally {
    systemTickRunning = false;
  }
}, 4000);
systemTickTimer.unref?.();

// --- Autenticación Opcional por PIN (Cookie HttpOnly firmada) ---
function parseCookies(req) {
  const header = req.headers.cookie || '';
  const out = {};
  for (const pair of header.split(';')) {
    const idx = pair.indexOf('=');
    if (idx === -1) continue;
    const k = pair.slice(0, idx).trim();
    const v = pair.slice(idx + 1).trim();
    if (k) {
      try {
        out[k] = decodeURIComponent(v);
      } catch {
        out[k] = v;
      }
    }
  }
  return out;
}

function signAuthToken() {
  const ts = String(Date.now());
  const sig = crypto.createHmac('sha256', store.getSessionSecret()).update(ts).digest('hex');
  return `${ts}.${sig}`;
}

function isTokenValid(token) {
  if (!token || typeof token !== 'string') return false;
  const parts = token.split('.');
  if (parts.length !== 2) return false;
  const [ts, sig] = parts;
  if (!/^\d+$/.test(ts) || !sig) return false;
  const expected = crypto.createHmac('sha256', store.getSessionSecret()).update(ts).digest('hex');
  const a = Buffer.from(sig, 'utf-8');
  const b = Buffer.from(expected, 'utf-8');
  if (a.length !== b.length || !crypto.timingSafeEqual(a, b)) return false;
  const ageMs = Date.now() - Number(ts);
  return Number.isFinite(ageMs) && ageMs >= 0 && ageMs < 7 * 24 * 3600 * 1000;
}

function isAuthenticated(req) {
  if (!store.hasAdminPin()) return true;
  const cookies = parseCookies(req);
  return isTokenValid(cookies.p9x_token);
}

function getOverlayKey() {
  return crypto
    .createHmac('sha256', store.getSessionSecret())
    .update('p9x-overlay-readonly')
    .digest('hex')
    .slice(0, 24);
}

function isOverlayAuthorized(req) {
  if (isAuthenticated(req)) return true;
  const provided = String(req.query?.key || '');
  const expected = getOverlayKey();
  if (!provided || provided.length !== expected.length) return false;
  return crypto.timingSafeEqual(Buffer.from(provided, 'utf8'), Buffer.from(expected, 'utf8'));
}

function getRobloxBridgeKey() {
  return crypto
    .createHmac('sha256', store.getSessionSecret())
    .update('p9x-roblox-bridge')
    .digest('hex')
    .slice(0, 28);
}

function isRobloxAuthorized(req) {
  if (isAuthenticated(req)) return true;
  const provided = String(req.headers['x-roblox-key'] || req.query?.key || '');
  const expected = getRobloxBridgeKey();
  if (!provided || provided.length !== expected.length) return false;
  return crypto.timingSafeEqual(Buffer.from(provided, 'utf8'), Buffer.from(expected, 'utf8'));
}

function requireAuth(req, res, next) {
  if (isAuthenticated(req)) return next();
  res.status(401).json({ success: false, authRequired: true, error: 'PIN requerido.' });
}

app.get('/api/auth/status', (req, res) => {
  res.json({
    pinEnabled: store.hasAdminPin(),
    authenticated: isAuthenticated(req),
    envLocked: Boolean(process.env.ADMIN_PIN && process.env.ADMIN_PIN.trim())
  });
});

const loginAttempts = new Map();
const LOGIN_MAX_FAILS = 8;
const LOGIN_WINDOW_MS = 5 * 60 * 1000;

function getClientIp(req) {
  return String(req.socket?.remoteAddress || 'unknown').replace(/^::ffff:/, '');
}

app.post('/api/auth/login', (req, res) => {
  if (!store.hasAdminPin()) {
    return res.json({ success: true, authenticated: true });
  }
  const ip = getClientIp(req);
  const now = Date.now();
  const entry = loginAttempts.get(ip);
  if (entry && entry.blockedUntil > now) {
    const retrySec = Math.max(1, Math.ceil((entry.blockedUntil - now) / 1000));
    return res.status(429).json({
      success: false,
      error: `Demasiados intentos de PIN. Espera ${retrySec}s antes de volver a intentar.`
    });
  }
  if (!store.verifyAdminPin(req.body?.pin)) {
    const rec = (!entry || now - entry.firstFailAt > LOGIN_WINDOW_MS)
      ? { count: 1, firstFailAt: now, blockedUntil: 0 }
      : { ...entry, count: entry.count + 1 };
    if (rec.count >= LOGIN_MAX_FAILS) {
      rec.blockedUntil = now + LOGIN_WINDOW_MS;
    }
    if (loginAttempts.size >= 256) {
      for (const [k, v] of loginAttempts) {
        if (now > v.blockedUntil && (now - v.firstFailAt > LOGIN_WINDOW_MS)) {
          loginAttempts.delete(k);
        }
      }
      if (loginAttempts.size >= 256) {
        const oldestKey = loginAttempts.keys().next().value;
        if (oldestKey !== undefined) loginAttempts.delete(oldestKey);
      }
    }
    loginAttempts.set(ip, rec);
    return res.status(401).json({ success: false, error: 'PIN incorrecto.' });
  }
  loginAttempts.delete(ip);
  const token = signAuthToken();
  res.setHeader('Set-Cookie', `p9x_token=${encodeURIComponent(token)}; Path=/; HttpOnly; SameSite=Lax; Max-Age=${7 * 86400}`);
  res.json({ success: true, authenticated: true });
});

app.post('/api/auth/logout', (req, res) => {
  res.setHeader('Set-Cookie', 'p9x_token=; Path=/; HttpOnly; SameSite=Lax; Max-Age=0');
  res.json({ success: true });
});

app.post('/api/auth/pin', requireAuth, (req, res) => {
  try {
    const result = store.setAdminPin(req.body?.pin || '');
    if (result.enabled) {
      const token = signAuthToken();
      res.setHeader('Set-Cookie', `p9x_token=${encodeURIComponent(token)}; Path=/; HttpOnly; SameSite=Lax; Max-Age=${7 * 86400}`);
    } else {
      res.setHeader('Set-Cookie', 'p9x_token=; Path=/; HttpOnly; SameSite=Lax; Max-Age=0');
    }
    res.json({ success: true, pinEnabled: result.enabled });
  } catch (err) {
    res.status(400).json({ success: false, error: err.message });
  }
});

// Página OBS Browser Source (/overlay) y su SSE de solo lectura
app.get(['/overlay', '/overlay/:streamId'], (req, res) => {
  res.sendFile(path.join(__dirname, 'public', 'overlay.html'));
});

app.get('/api/overlay/events', (req, res) => {
  if (!isOverlayAuthorized(req)) {
    return res.status(401).json({ success: false, error: 'Token de overlay inválido.' });
  }
  res.setHeader('Content-Type', 'text/event-stream');
  res.setHeader('Cache-Control', 'no-cache');
  res.setHeader('Connection', 'keep-alive');
  res.flushHeaders();

  overlaySseClients.add(res);
  res.write(`event: overlay_init\ndata: ${JSON.stringify({
    config: alerts.getOverlayPublicConfig(),
    active: alerts.getStatusSnapshot().active
  })}\n\n`);

  const cleanupOverlaySse = () => {
    clearInterval(keepAlive);
    overlaySseClients.delete(res);
  };

  const keepAlive = setInterval(() => {
    try {
      res.write(': keepalive\n\n');
    } catch {
      cleanupOverlaySse();
    }
  }, 15000);
  keepAlive.unref?.();

  req.on('close', cleanupOverlaySse);
  res.on('error', cleanupOverlaySse);
});

// Endpoints para Roblox HttpService (protegidos con x-roblox-key / ?key= o sesión PIN)
app.get('/api/roblox/poll', async (req, res) => {
  if (!isRobloxAuthorized(req)) {
    return res.status(401).json({ ok: false, error: 'Token Roblox Bridge inválido.' });
  }
  try {
    const waitMs = Math.max(0, Math.min(4500, Number(req.query?.waitMs) || 0));
    if (waitMs > 0) {
      const ac = new AbortController();
      res.once('close', () => {
        if (!res.writableFinished) ac.abort();
      });
      const payload = await robloxBridge.waitForPollChange(req.query?.since, waitMs, ac.signal);
      if (res.writableEnded || res.destroyed) return;
      return res.json(payload);
    }
    return res.json(robloxBridge.getPollPayload(req.query?.since));
  } catch (err) {
    if (res.writableEnded || res.destroyed) return;
    return res.status(500).json({ ok: false, error: err.message });
  }
});

app.get('/api/roblox/avatar', async (req, res) => {
  if (!isRobloxAuthorized(req)) {
    return res.status(401).json({ ok: false, error: 'Token Roblox Bridge inválido.' });
  }
  try {
    const data = await robloxBridge.getAvatarRgbaBase64(req.query?.user);
    if (!data) {
      return res.json({ ok: false });
    }
    return res.json({ ok: true, ...data });
  } catch (err) {
    return res.status(500).json({ ok: false, error: err.message });
  }
});

function escapeHtmlPage(s) {
  return String(s ?? '')
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;')
    .replace(/"/g, '&quot;')
    .replace(/'/g, '&#39;');
}

// Callback oficial OAuth2 PKCE para YouTube (validado por state criptográfico de un solo uso)
app.get('/oauth/youtube/callback', async (req, res) => {
  const errParam = String(req.query?.error || '').trim();
  const stateParam = String(req.query?.state || '').trim();
  const codeParam = String(req.query?.code || '').trim();

  let ok = false;
  let message = '';
  let payload = { type: 'p9x_youtube_oauth_done', ok: false, channelId: '', youtubeTitle: '' };

  try {
    if (errParam) {
      throw new Error(`Google canceló o rechazó la autorización (${errParam}).`);
    }
    if (!codeParam || !stateParam) {
      throw new Error('Faltan parámetros code/state de Google en el retorno.');
    }
    const result = await kidsShorts.completeYouTubeOAuth({
      codeOrUrl: req.originalUrl,
      state: stateParam
    });
    ok = true;
    payload = {
      type: 'p9x_youtube_oauth_done',
      ok: true,
      channelId: result.channelId || '',
      youtubeTitle: result.youtubeTitle || ''
    };
    const chLabel = result.youtubeTitle
      ? `${result.youtubeTitle}${result.youtubeHandle ? ` (${result.youtubeHandle})` : ''}`
      : (result.channelId || '').toUpperCase();
    message = `Canal ${chLabel} conectado correctamente a Projecto 9x.`;
  } catch (err) {
    message = err.message || 'No se pudo completar la conexión con Google.';
  }

  const safeMsg = escapeHtmlPage(message);
  const jsonPayload = JSON.stringify(payload).replace(/</g, '\\u003c');
  res.status(ok ? 200 : 400).type('html').send(`<!DOCTYPE html>
<html lang="es">
<head><meta charset="utf-8"><title>Projecto 9x — Conexión YouTube</title></head>
<body style="margin:0;min-height:100vh;display:flex;align-items:center;justify-content:center;background:#0f172a;color:#f8fafc;font-family:system-ui,-apple-system,sans-serif;padding:24px;">
  <div style="max-width:460px;width:100%;background:#1e293b;border:1px solid ${ok ? '#22c55e' : '#ef4444'};border-radius:14px;padding:24px;text-align:center;">
    <h2 style="margin:0 0 10px;color:${ok ? '#4ade80' : '#fca5a5'};">${ok ? '✓ YouTube Conectado' : '✕ Error de Conexión'}</h2>
    <p style="margin:0 0 18px;color:#cbd5e1;line-height:1.45;">${safeMsg}</p>
    <button type="button" onclick="window.close()" style="background:#2563eb;color:#fff;border:none;border-radius:8px;padding:10px 18px;font-weight:600;cursor:pointer;">Volver al Panel</button>
  </div>
  <script>
    try {
      if (window.opener && typeof window.opener.postMessage === 'function') {
        window.opener.postMessage(${jsonPayload}, '*');
      }
    } catch {}
    ${ok ? 'setTimeout(function(){ try { window.close(); } catch {} }, 1300);' : ''}
  </script>
</body>
</html>`);
});

// Proteger todas las demás rutas /api/* cuando hay PIN activo
app.use('/api', (req, res, next) => {
  if (req.path.startsWith('/auth/')) return next();
  return requireAuth(req, res, next);
});

// SSE Stream
app.get('/api/stream/events', (req, res) => {
  res.setHeader('Content-Type', 'text/event-stream');
  res.setHeader('Cache-Control', 'no-cache');
  res.setHeader('Connection', 'keep-alive');
  res.flushHeaders();

  sseClients.add(res);
  res.write(`event: init\ndata: ${JSON.stringify({
    streams: manager.listStreams(),
    monitors: monitor.listWithStatus(),
    system: buildSystemPayload(false),
    alertsStatus: alerts.getStatusSnapshot(),
    growth: growth.getStateSnapshot(),
    tts: ttsCoHost.getStateSnapshot(),
    analytics: liveAnalytics.getSummary(),
    liveSchedules: store.listLiveSchedules(),
    cookieHealth: store.getCookieHealthSummary(),
    vpnWatchdog: vpn.getWatchdogSnapshot(),
    robloxState: robloxBridge.getStateSnapshot(),
    robloxIngest: manager.getRobloxIngestStatus(),
    kidsShorts: kidsShorts.getStateSnapshot(),
    facebook: facebookReels.getStateSnapshot(),
    safety: safetyMonitor.getSnapshot()
  })}\n\n`);

  const cleanupSse = () => {
    clearInterval(keepAlive);
    sseClients.delete(res);
  };

  const keepAlive = setInterval(() => {
    try {
      res.write(': keepalive\n\n');
    } catch {
      cleanupSse();
    }
  }, 15000);
  keepAlive.unref?.();

  req.on('close', cleanupSse);
  res.on('error', cleanupSse);
});

// Bootstrap inicial para el Dashboard
app.get('/api/bootstrap', async (req, res) => {
  const vpnState = await vpn.getFullState({
    forceStatus: false,
    checkIp: false,
    activeStreamKbps: getActiveStreamsKbps(),
  }).catch(() => null);

  res.json({
    presets: store.getPresets(),
    qualityProfiles: QUALITY_PROFILES,
    donationStyles: DONATION_STYLES,
    tiktokTopics: TIKTOK_TOPICS,
    danceStyles: DANCE_PARTY_STYLES,
    accounts: store.listAccountsSafe(),
    streams: manager.listStreams(),
    monitors: monitor.listWithStatus(),
    radar: store.listRadar(),
    donationDefaults: store.getDonationDefaults(),
    alertsConfig: store.getAlertsConfigSafe(),
    alertsStatus: alerts.getStatusSnapshot(),
    alertSounds: alerts.listSounds(),
    danceMusic: listDanceMusicTracks(),
    growth: growth.getStateSnapshot(),
    tts: ttsCoHost.getStateSnapshot(),
    analytics: liveAnalytics.getSummary(),
    liveSchedules: store.listLiveSchedules(),
    cookieHealth: store.getCookieHealthSummary(),
    vpnWatchdog: vpn.getWatchdogSnapshot(),
    robloxState: robloxBridge.getStateSnapshot(),
    robloxIngest: manager.getRobloxIngestStatus(),
    kidsShorts: kidsShorts.getStateSnapshot(),
    facebook: facebookReels.getStateSnapshot(),
    safety: safetyMonitor.getSnapshot(),
    robloxKey: getRobloxBridgeKey(),
    overlayKey: getOverlayKey(),
    lastConfig: store.getLastConfig(),
    system: buildSystemPayload(false),
    vpn: vpnState,
    useTikTokVpn: USE_TIKTOK_VPN,
    pinEnabled: store.hasAdminPin()
  });
});

// --- Detector de Infracciones & Standing Score (TikTok LIVE) ---
app.get('/api/safety', (_req, res) => {
  res.json({ success: true, safety: safetyMonitor.getSnapshot() });
});

app.post('/api/safety/check', async (_req, res) => {
  try {
    const safety = await safetyMonitor.checkAllAccounts({ light: false, force: true });
    res.json({ success: true, safety });
  } catch (err) {
    res.status(400).json({ success: false, error: err.message, safety: safetyMonitor.getSnapshot() });
  }
});

app.post('/api/safety/:accountId/check', async (req, res) => {
  try {
    const safety = await safetyMonitor.checkAccount(req.params.accountId, { light: false, force: true });
    res.json({ success: true, safety });
  } catch (err) {
    res.status(400).json({ success: false, error: err.message, safety: safetyMonitor.getSnapshot() });
  }
});

// --- Cuentas (Multi-Cuenta) ---
app.get('/api/accounts', (req, res) => {
  res.json({ accounts: store.listAccountsSafe() });
});

app.post('/api/accounts/inspect-cookies', (req, res) => {
  try {
    const raw = req.body?.cookiesRaw ?? req.body?.cookiesJson ?? '';
    const report = store.inspectTikTokCookies(raw);
    res.json({ success: true, ...report });
  } catch (err) {
    res.status(400).json({ success: false, error: err.message });
  }
});

app.post('/api/accounts/streamlabs/auth-start', async (_req, res) => {
  try {
    const { stdout } = await tiktokRunner(['--streamlabs-auth-start'], 12000);
    const data = JSON.parse(String(stdout || '{}').trim() || '{}');
    if (!data.ok || !data.auth_url || !data.code_verifier) {
      throw new Error(data.error || 'No se pudo generar la URL de acceso Streamlabs.');
    }
    res.json({
      success: true,
      authUrl: data.auth_url,
      codeVerifier: data.code_verifier,
      port: data.port
    });
  } catch (err) {
    res.status(400).json({ success: false, error: err.message });
  }
});

app.post('/api/accounts/streamlabs/auth-exchange', async (req, res) => {
  try {
    const codeOrUrl = String(req.body?.codeOrUrl || req.body?.code || '').trim();
    const codeVerifier = String(req.body?.codeVerifier || '').trim();
    if (!codeOrUrl) throw new Error('Pega la URL de redirección (?code=...) o código OAuth.');
    if (!/^[a-fA-F0-9]{64,256}$/.test(codeVerifier)) {
      throw new Error('Verificador PKCE inválido o expirado. Genera un enlace nuevo.');
    }
    const { stdout } = await tiktokRunner([
      '--streamlabs-auth-exchange',
      '--code', codeOrUrl,
      '--verifier', codeVerifier
    ], 25000);
    const data = JSON.parse(String(stdout || '{}').trim() || '{}');
    if (!data.ok || !data.oauth_token) {
      throw new Error(data.error || 'Streamlabs no devolvió un oauth_token válido.');
    }
    res.json({ success: true, oauthToken: data.oauth_token });
  } catch (err) {
    res.status(400).json({ success: false, error: err.message });
  }
});

app.get('/api/accounts/:id/streamlabs/categories', async (req, res) => {
  try {
    const categories = await store.searchStreamlabsCategories(req.params.id, req.query?.q || '');
    res.json({ success: true, categories });
  } catch (err) {
    res.status(400).json({ success: false, error: err.message });
  }
});

app.post('/api/accounts', async (req, res) => {
  try {
    const acc = store.createAccount(req.body || {});
    let verification = null;
    let warning = null;
    if (acc.platform === 'tiktok' && (acc.authType === 'cookies' || acc.authType === 'streamlabs')) {
      const label = acc.authType === 'streamlabs' ? 'Token Streamlabs' : 'Cookies';
      try {
        verification = await store.verifyTikTokAccount(acc.id);
        if (!verification.valid) {
          warning = verification.error || `${label} guardado, pero fue rechazado al verificar.`;
        } else if (!verification.can_stream) {
          warning = `Sesión válida (${verification.account ? `@${verification.account}` : 'TikTok'}), pero aún sin permiso LIVE (${verification.status_text || 'Restricted'}).`;
        }
      } catch (verifyErr) {
        warning = `${label} guardado, pero no se pudo verificar ahora: ${verifyErr.message}`;
      }
    }
    res.json({
      success: true,
      account: store.listAccountsSafe().find((a) => a.id === acc.id),
      verification,
      warning
    });
  } catch (err) {
    res.status(400).json({ success: false, error: err.message });
  }
});

app.put('/api/accounts/:id', async (req, res) => {
  try {
    if (manager.isAccountInUse(req.params.id)) {
      return res.status(409).json({
        success: false,
        error: 'Detén el stream activo de esta cuenta antes de editarla.'
      });
    }
    const updated = store.updateAccount(req.params.id, req.body || {});
    let verification = null;
    let warning = null;
    const shouldVerify =
      updated.platform === 'tiktok' &&
      ((updated.authType === 'cookies' && req.body?.cookiesJson) ||
       (updated.authType === 'streamlabs' && req.body?.streamlabsToken));
    if (shouldVerify) {
      const label = updated.authType === 'streamlabs' ? 'Token Streamlabs actualizado' : 'Cookies actualizadas';
      try {
        verification = await store.verifyTikTokAccount(updated.id);
        if (!verification.valid) {
          warning = verification.error || `${label}, pero fue rechazado al verificar.`;
        } else if (!verification.can_stream) {
          warning = `Sesión válida (${verification.account ? `@${verification.account}` : 'TikTok'}), pero aún sin permiso LIVE (${verification.status_text || 'Restricted'}).`;
        }
      } catch (verifyErr) {
        warning = `${label}, pero no se pudo verificar ahora: ${verifyErr.message}`;
      }
    }
    res.json({
      success: true,
      account: store.listAccountsSafe().find((a) => a.id === updated.id),
      verification,
      warning
    });
  } catch (err) {
    res.status(400).json({ success: false, error: err.message });
  }
});

app.post('/api/accounts/:id/verify', async (req, res) => {
  try {
    const rawAcc = store.getAccountRaw(req.params.id);
    if (!rawAcc) return res.status(404).json({ success: false, error: 'Cuenta no encontrada.' });
    if (rawAcc.platform === 'facebook' && rawAcc.fbPageId && rawAcc.fbAccessToken) {
      const inspected = await facebookReels.inspectStoredAccount(rawAcc.id);
      return res.json({
        success: true,
        result: {
          valid: true,
          can_stream: Boolean(rawAcc.streamKey),
          account: inspected.pageInfo.pageName || rawAcc.name,
          followersCount: inspected.pageInfo.followersCount,
          neverExpires: inspected.tokenInfo?.neverExpires ?? null,
          status_text: inspected.statusText
        },
        account: inspected.account
      });
    }
    const result = await store.verifyTikTokAccount(req.params.id);
    growth.emitState();
    res.json({
      success: true,
      result,
      account: store.listAccountsSafe().find((a) => a.id === req.params.id),
      accounts: store.listAccountsSafe()
    });
  } catch (err) {
    res.status(400).json({
      success: false,
      error: err.message,
      account: store.listAccountsSafe().find((a) => a.id === req.params.id)
    });
  }
});

app.delete('/api/accounts/:id', (req, res) => {
  try {
    if (manager.isAccountInUse(req.params.id)) {
      return res.status(409).json({
        success: false,
        error: 'Esta cuenta está transmitiendo en vivo actualmente. Detén el stream primero.'
      });
    }
    const affectedMonitorIds = store
      .listMonitors()
      .filter((mon) => mon.accountId === req.params.id)
      .map((mon) => mon.id);
    const result = store.deleteAccount(req.params.id);
    for (const monId of affectedMonitorIds) {
      monitor.refreshMonitor(monId);
    }
    const removedFacebookCampaigns = facebookReels.deleteCampaignsByAccount(req.params.id);
    if (result.removedGrowthTargets?.length > 0) {
      growth.emitState();
    }
    res.json({ success: true, ...result, removedFacebookCampaigns });
  } catch (err) {
    res.status(400).json({ success: false, error: err.message });
  }
});

// --- Donaciones ---
app.patch('/api/donations/defaults', (req, res) => {
  const updated = store.updateDonationDefaults(req.body || {});
  res.json({ success: true, donationDefaults: updated });
});

app.patch('/api/streams/:id/donation', (req, res) => {
  try {
    const updated = manager.updateDonation(req.params.id, req.body || {});
    res.json({ success: true, donation: updated });
  } catch (err) {
    res.status(400).json({ success: false, error: err.message });
  }
});

// --- Transmisiones (Multi-Stream Simultáneo) ---
app.get('/api/streams', (req, res) => {
  res.json({ streams: manager.listStreams() });
});

app.get('/api/streams/:id/logs', (req, res) => {
  res.json({ logs: manager.getStreamLogs(req.params.id) });
});

app.post('/api/streams', async (req, res) => {
  try {
    const {
      sourceUrl,
      accountId,
      extraAccountIds,
      mode,
      quality,
      encoder,
      tiktokTitle,
      topicId,
      autoReconnect,
      reconnectDelay,
      antiRestriction,
      donation,
      danceParty,
      liveGoal,
      alertsTarget,
      alerts: alertsOpts
    } = req.body || {};

    const account = store.getAccountRaw(accountId);
    if (!account) {
      return res.status(400).json({ success: false, error: 'Cuenta destino inválida o no encontrada.' });
    }

    const extraDestinations = resolveSimulcastDestinations(extraAccountIds, account.id);

    const summary = await manager.createAndStartStream({
      sourceUrl,
      mode,
      quality,
      encoder,
      tiktokTitle,
      topicId,
      autoReconnect,
      reconnectDelay,
      antiRestriction: Boolean(antiRestriction),
      donation,
      danceParty,
      liveGoal,
      alertsTarget,
      alerts: alertsOpts,
      extraAccountIds: Array.isArray(extraAccountIds) ? extraAccountIds : [],
      extraDestinations
    }, account);

    store.saveLastConfig({
      sourceUrl,
      accountId,
      mode,
      quality,
      encoder,
      tiktokTitle,
      topicId,
      autoReconnect,
      reconnectDelay,
      antiRestriction: Boolean(antiRestriction),
      ...(danceParty && typeof danceParty === 'object' ? { danceParty } : {}),
      ...(liveGoal && typeof liveGoal === 'object' ? { liveGoal } : {}),
      ...(alertsTarget !== undefined ? { alertsTarget: String(alertsTarget || '').trim() } : {}),
      ...(alertsOpts && typeof alertsOpts === 'object' ? { alerts: { enabled: alertsOpts.enabled !== false } } : {})
    });
    if (donation) {
      store.updateDonationDefaults(donation);
    }

    res.json({ success: true, stream: summary });
  } catch (err) {
    res.status(400).json({ success: false, error: err.message });
  }
});

app.post('/api/streams/:id/stop', async (req, res) => {
  try {
    const result = await manager.stopStream(req.params.id);
    res.json({ success: true, ...result });
  } catch (err) {
    res.status(404).json({ success: false, error: err.message });
  }
});

app.delete('/api/streams/:id', async (req, res) => {
  try {
    const result = await manager.removeStream(req.params.id);
    res.json({ success: true, ...result });
  } catch (err) {
    res.status(404).json({ success: false, error: err.message });
  }
});

// --- Pista 3D Interactiva (Música & Simulador en Vivo) ---
app.get('/api/dance-party/music', (req, res) => {
  res.json({ tracks: listDanceMusicTracks() });
});

app.post('/api/dance-party/music', (req, res) => {
  try {
    const track = addDanceMusicTrack(req.body || {});
    res.status(201).json({ success: true, track, tracks: listDanceMusicTracks() });
  } catch (err) {
    res.status(400).json({ success: false, error: err.message });
  }
});

app.delete('/api/dance-party/music/:filename', (req, res) => {
  try {
    const out = deleteDanceMusicTrack(req.params.filename);
    res.json({ success: true, ...out, tracks: listDanceMusicTracks() });
  } catch (err) {
    const code = err.message.includes('encontrada') ? 404 : 400;
    res.status(code).json({ success: false, error: err.message });
  }
});

app.get('/api/vtuber/profiles', (_req, res) => {
  res.json({ success: true, profiles: listVtuberProfiles() });
});

app.post('/api/vtuber/profiles', (req, res) => {
  try {
    const profile = saveVtuberProfile(req.body || {});
    res.json({ success: true, profile, profiles: listVtuberProfiles() });
  } catch (err) {
    res.status(400).json({ success: false, error: err.message });
  }
});

app.delete('/api/vtuber/profiles/:id', (req, res) => {
  try {
    const out = deleteVtuberProfile(req.params.id);
    res.json({ success: true, ...out, profiles: listVtuberProfiles() });
  } catch (err) {
    res.status(400).json({ success: false, error: err.message });
  }
});

app.post('/api/vtuber/profiles/:id/clip/:state', express.raw({ type: '*/*', limit: '60mb' }), async (req, res) => {
  try {
    const buf = Buffer.isBuffer(req.body) ? req.body : Buffer.from(req.body || '');
    const profile = await saveVtuberClipBuffer(req.params.id, req.params.state, buf);
    res.json({ success: true, profile, profiles: listVtuberProfiles() });
  } catch (err) {
    res.status(400).json({ success: false, error: err.message });
  }
});

app.delete('/api/vtuber/profiles/:id/clip/:state', (req, res) => {
  try {
    const profile = deleteVtuberClip(req.params.id, req.params.state);
    res.json({ success: true, profile, profiles: listVtuberProfiles() });
  } catch (err) {
    res.status(400).json({ success: false, error: err.message });
  }
});

app.post('/api/vtuber/flow-prompts', (req, res) => {
  const { subject = '', setting = '' } = req.body || {};
  res.json({ success: true, prompts: buildGoogleFlowPrompts({ subject, setting }) });
});

app.get('/api/dance-party/preview', async (req, res) => {
  try {
    let giftLabels = null;
    if (req.query.giftLabels) {
      try { giftLabels = JSON.parse(String(req.query.giftLabels)); } catch {}
    }
    const pngBuf = await renderDancePreviewPng({
      style: String(req.query.style || 'faction_war'),
      lang: String(req.query.lang || 'es'),
      teamA: String(req.query.teamA || ''),
      teamB: String(req.query.teamB || ''),
      giftHudMode: String(req.query.giftHudMode || 'floating'),
      giftHudPos: String(req.query.giftHudPos || 'bottom_right'),
      giftHudTitle: String(req.query.giftHudTitle || ''),
      giftLabels,
      vtuberProfile: String(req.query.vtuberProfile || 'default')
    });
    res.setHeader('Content-Type', 'image/png');
    res.setHeader('Cache-Control', 'no-store');
    return res.send(pngBuf);
  } catch (err) {
    return res.status(500).json({ success: false, error: err.message });
  }
});

app.patch('/api/streams/:id/dance-config', (req, res) => {
  try {
    const updated = manager.updateDanceConfig(req.params.id, req.body || {});
    res.json({ success: true, danceParty: updated });
  } catch (err) {
    res.status(400).json({ success: false, error: err.message });
  }
});

app.post('/api/streams/:id/live-goal', async (req, res) => {
  try {
    const result = await manager.updateLiveGoal(req.params.id, req.body || {});
    res.json({ success: true, ...result });
  } catch (err) {
    res.status(400).json({ success: false, error: err.message });
  }
});

app.post('/api/policy/check', (req, res) => {
  const { title = '', bannerText = '' } = req.body || {};
  res.json({ success: true, ...validateTikTokPolicyCompliance({ title, bannerText }) });
});

app.post('/api/streams/:id/dance-test', (req, res) => {
  const body = req.body || {};
  const allowed = ['member', 'chat', 'like', 'gift', 'follow', 'viewers', 'ticker', 'style', 'goal', 'teams', 'hud', 'goku_speech', 'vtuber_speech', 'vtuber_profile'];
  const type = allowed.includes(body.type) ? body.type : 'gift';
  const payload = {
    type,
    user: String(body.user || '@test_viewer').trim(),
    text: String(body.text || 'Awesome 3D stream!').trim(),
    count: Math.max(0, Number(body.count ?? (type === 'like' ? 5 : 1450))),
    coins: Math.max(1, Number(body.coins || 1)),
    repeatCount: Math.max(1, Number(body.repeatCount || 1)),
    giftName: String(body.giftName || 'Gift').trim(),
    ...(body.style ? { style: String(body.style).trim() } : {}),
    ...(body.giftHudMode ? { giftHudMode: String(body.giftHudMode).trim() } : {}),
    ...(body.teamA !== undefined ? { teamA: String(body.teamA || '').trim().slice(0, 12) } : {}),
    ...(body.teamB !== undefined ? { teamB: String(body.teamB || '').trim().slice(0, 12) } : {}),
    ...(body.target !== undefined ? { target: Number(body.target) } : {})
  };
  const streamExists = Boolean(manager.streams.get(req.params.id));
  const sent = manager.sendDanceEvent(req.params.id, payload);
  if (!streamExists || !sent) {
    return res.status(400).json({ success: false, error: 'El slot no está ejecutando Pista 3D activa.' });
  }
  manager.recordStreamInteraction(req.params.id, { ...payload, _alreadySentToDance: true });
  return res.json({ success: true, sent: payload });
});

// --- Auto-Restreamer 24/7 (Monitores) ---
app.get('/api/monitors', (req, res) => {
  res.json({ monitors: monitor.listWithStatus() });
});

app.post('/api/monitors', (req, res) => {
  try {
    const mon = store.createMonitor(req.body || {});
    monitor.refreshMonitor(mon.id);
    res.json({
      success: true,
      monitor: monitor.listWithStatus().find((m) => m.id === mon.id)
    });
  } catch (err) {
    res.status(400).json({ success: false, error: err.message });
  }
});

app.put('/api/monitors/:id', (req, res) => {
  try {
    const mon = store.updateMonitor(req.params.id, req.body || {});
    monitor.refreshMonitor(mon.id);
    res.json({
      success: true,
      monitor: monitor.listWithStatus().find((m) => m.id === mon.id)
    });
  } catch (err) {
    res.status(400).json({ success: false, error: err.message });
  }
});

app.patch('/api/monitors/:id/toggle', (req, res) => {
  try {
    const cur = store.listMonitors().find((m) => m.id === req.params.id);
    if (!cur) return res.status(404).json({ success: false, error: 'Monitor no encontrado.' });
    const nextEnabled = req.body?.enabled !== undefined ? Boolean(req.body.enabled) : !cur.enabled;
    store.updateMonitor(cur.id, { enabled: nextEnabled });
    monitor.refreshMonitor(cur.id);
    res.json({
      success: true,
      monitor: monitor.listWithStatus().find((m) => m.id === cur.id)
    });
  } catch (err) {
    res.status(400).json({ success: false, error: err.message });
  }
});

app.post('/api/monitors/:id/check', async (req, res) => {
  try {
    const rt = await monitor.checkNow(req.params.id, true);
    res.json({ success: true, runtime: rt });
  } catch (err) {
    res.status(400).json({ success: false, error: err.message });
  }
});

app.delete('/api/monitors/:id', (req, res) => {
  try {
    const resDel = store.deleteMonitor(req.params.id);
    monitor.refreshMonitor(req.params.id);
    res.json({ success: true, ...resDel });
  } catch (err) {
    res.status(404).json({ success: false, error: err.message });
  }
});

const PORT = process.env.PORT || store.getPort() || 9090;
// ==========================================
// 5. TIKTOK DISCOVERY & RADAR SCRAPER
// ==========================================
app.get('/api/discovery/search', async (req, res) => {
  const keyword = String(req.query.q || '').trim();
  if (!keyword) {
    return res.status(400).json({ error: 'El parámetro q (palabra clave) es obligatorio.' });
  }
  try {
    const forceRefresh = req.query.refresh === '1' || req.query.refresh === 'true';
    const result = await discovery.searchLives({
      keyword,
      limit: req.query.limit,
      minViewers: req.query.minViewers,
      forceRefresh
    });
    res.json(result);
  } catch (err) {
    res.status(500).json({ success: false, error: err.message });
  }
});

app.get('/api/discovery/lookup', async (req, res) => {
  const target = String(req.query.target || '').trim();
  if (!target) {
    return res.status(400).json({ error: 'El parámetro target (@usuario o URL) es obligatorio.' });
  }
  try {
    const forceRefresh = req.query.refresh === '1' || req.query.refresh === 'true';
    const result = await discovery.lookupChannel(target, { forceRefresh });
    res.json(result);
  } catch (err) {
    res.status(500).json({ success: false, error: err.message });
  }
});

app.get('/api/discovery/radar', async (req, res) => {
  try {
    const forceRefresh = req.query.refresh === '1' || req.query.refresh === 'true';
    const result = await discovery.checkRadar({ forceRefresh });
    res.json({
      ...result,
      savedCount: store.listRadar().length
    });
  } catch (err) {
    res.status(500).json({ success: false, error: err.message });
  }
});

app.post('/api/discovery/radar', (req, res) => {
  try {
    const entry = store.addRadarCreator({
      handle: req.body?.handle,
      note: req.body?.note
    });
    discovery.invalidateRadarCache();
    res.status(201).json({ entry, radar: store.listRadar() });
  } catch (err) {
    res.status(400).json({ error: err.message });
  }
});

app.patch('/api/discovery/radar/:handle', (req, res) => {
  try {
    const entry = store.updateRadarNote(req.params.handle, req.body?.note);
    discovery.invalidateRadarCache();
    res.json({ entry, radar: store.listRadar() });
  } catch (err) {
    const code = err.message.includes('no encontrado') ? 404 : 400;
    res.status(code).json({ error: err.message });
  }
});

app.delete('/api/discovery/radar/:handle', (req, res) => {
  try {
    const result = store.removeRadarCreator(req.params.handle);
    discovery.invalidateRadarCache();
    res.json({ ...result, radar: store.listRadar() });
  } catch (err) {
    const code = err.message.includes('no encontrado') ? 404 : 400;
    res.status(code).json({ error: err.message });
  }
});

// --- Control VPN (ProtonVPN aislado) y Consumo de Red ---
app.get('/api/vpn/status', async (req, res) => {
  try {
    const checkIp = req.query.checkIp === '1' || req.query.checkIp === 'true';
    const state = await vpn.getFullState({
      forceStatus: true,
      checkIp,
      activeStreamKbps: getActiveStreamsKbps(),
    });
    res.json(state);
  } catch (err) {
    res.status(err.statusCode || 500).json({ error: err.message });
  }
});

app.post('/api/vpn/toggle', async (req, res) => {
  try {
    const { action } = req.body || {};
    const state = await vpn.toggle(action, getActiveStreamsKbps());
    broadcast('vpn_status', state);
    broadcast('system', buildSystemPayload(false));
    res.json(state);
  } catch (err) {
    res.status(err.statusCode || 500).json({ error: err.message });
  }
});

app.post('/api/vpn/profiles', async (req, res) => {
  try {
    const body = req.body || {};
    const files = Array.isArray(body.files)
      ? body.files
      : (body.content ? [{ name: body.name || 'perfil.ovpn', content: body.content }] : []);
    const activateLast = Boolean(body.activateLast ?? body.activate);
    const state = await vpn.importProfiles(files, activateLast, getActiveStreamsKbps());
    broadcast('vpn_status', state);
    broadcast('system', buildSystemPayload(false));
    res.status(201).json(state);
  } catch (err) {
    res.status(err.statusCode || 400).json({ error: err.message });
  }
});

app.post('/api/vpn/profiles/:id/activate', async (req, res) => {
  try {
    const state = await vpn.activateProfile(req.params.id, getActiveStreamsKbps());
    broadcast('vpn_status', state);
    broadcast('system', buildSystemPayload(false));
    res.json(state);
  } catch (err) {
    res.status(err.statusCode || 500).json({ error: err.message });
  }
});

app.delete('/api/vpn/profiles/:id', async (req, res) => {
  try {
    const state = await vpn.deleteProfile(req.params.id, getActiveStreamsKbps());
    broadcast('vpn_status', state);
    broadcast('system', buildSystemPayload(false));
    res.json(state);
  } catch (err) {
    res.status(err.statusCode || 500).json({ error: err.message });
  }
});

app.post('/api/vpn/credentials', async (req, res) => {
  try {
    const { username, password } = req.body || {};
    const state = await vpn.setCredentials(username, password, getActiveStreamsKbps());
    broadcast('vpn_status', state);
    broadcast('system', buildSystemPayload(false));
    res.json(state);
  } catch (err) {
    res.status(err.statusCode || 400).json({ error: err.message });
  }
});

app.post('/api/vpn/reset-traffic', async (req, res) => {
  try {
    const network = await vpn.resetTrafficStats(getActiveStreamsKbps());
    const sys = buildSystemPayload(false);
    broadcast('system', sys);
    res.json({ success: true, network });
  } catch (err) {
    res.status(err.statusCode || 500).json({ success: false, error: err.message });
  }
});

app.get('/api/vpn/logs', async (req, res) => {
  try {
    const data = await vpn.getLogs();
    res.json(data);
  } catch (err) {
    res.status(err.statusCode || 500).json({ success: false, error: err.message });
  }
});

// ==========================================
// 6. SISTEMA DE ALERTAS CON GIFS ANIMADOS
// ==========================================
app.get('/api/alerts', (req, res) => {
  res.json({
    config: store.getAlertsConfigSafe(),
    status: alerts.getStatusSnapshot(),
    sounds: alerts.listSounds(),
    overlayKey: getOverlayKey()
  });
});

app.patch('/api/alerts/config', (req, res) => {
  try {
    const config = alerts.updateConfig(req.body || {});
    res.json({ success: true, config });
  } catch (err) {
    res.status(400).json({ success: false, error: err.message });
  }
});

app.get('/api/alerts/search', async (req, res) => {
  try {
    const query = String(req.query.q || '').trim();
    const source = String(req.query.source || 'all').trim();
    const limit = Math.max(4, Math.min(30, Number(req.query.limit) || 18));
    const items = await alerts.searchOnlineGifs({ query, source, limit });
    res.json({ success: true, query, source, items });
  } catch (err) {
    res.status(400).json({ success: false, error: err.message });
  }
});

app.post('/api/alerts/gifs/import-url', async (req, res) => {
  try {
    const gif = await alerts.importGifFromUrl(req.body || {});
    res.status(201).json({ success: true, gif, config: store.getAlertsConfigSafe() });
  } catch (err) {
    res.status(400).json({ success: false, error: err.message });
  }
});

app.post('/api/alerts/gifs', async (req, res) => {
  try {
    const gif = await alerts.addGif(req.body || {});
    res.status(201).json({ success: true, gif, config: store.getAlertsConfigSafe() });
  } catch (err) {
    res.status(400).json({ success: false, error: err.message });
  }
});

app.patch('/api/alerts/gifs/:id', (req, res) => {
  try {
    const gif = alerts.updateGif(req.params.id, req.body || {});
    res.json({ success: true, gif, config: store.getAlertsConfigSafe() });
  } catch (err) {
    res.status(404).json({ success: false, error: err.message });
  }
});

app.delete('/api/alerts/gifs/:id', (req, res) => {
  try {
    const out = alerts.deleteGif(req.params.id);
    res.json({ success: true, ...out, config: store.getAlertsConfigSafe() });
  } catch (err) {
    res.status(404).json({ success: false, error: err.message });
  }
});

app.post('/api/alerts/sounds', async (req, res) => {
  try {
    const sound = await alerts.addSound(req.body || {});
    res.status(201).json({ success: true, sound, sounds: alerts.listSounds(), config: store.getAlertsConfigSafe() });
  } catch (err) {
    res.status(400).json({ success: false, error: err.message });
  }
});

app.delete('/api/alerts/sounds/:filename', (req, res) => {
  try {
    const out = alerts.deleteSound(req.params.filename);
    res.json({ success: true, ...out, sounds: alerts.listSounds(), config: store.getAlertsConfigSafe() });
  } catch (err) {
    const code = err.message.includes('inválido') ? 400 : 404;
    res.status(code).json({ success: false, error: err.message });
  }
});

app.post('/api/alerts/rules', (req, res) => {
  try {
    const rule = alerts.upsertRule(req.body || {});
    res.status(201).json({ success: true, rule, config: store.getAlertsConfigSafe() });
  } catch (err) {
    res.status(400).json({ success: false, error: err.message });
  }
});

app.put('/api/alerts/rules/:id', (req, res) => {
  try {
    const rule = alerts.upsertRule(req.body || {}, req.params.id);
    res.json({ success: true, rule, config: store.getAlertsConfigSafe() });
  } catch (err) {
    res.status(400).json({ success: false, error: err.message });
  }
});

app.delete('/api/alerts/rules/:id', (req, res) => {
  try {
    const out = alerts.deleteRule(req.params.id);
    res.json({ success: true, ...out, config: store.getAlertsConfigSafe() });
  } catch (err) {
    res.status(404).json({ success: false, error: err.message });
  }
});

app.post('/api/alerts/test', (req, res) => {
  try {
    const result = alerts.triggerTestAlert(req.body || {});
    res.json({ success: true, result });
  } catch (err) {
    res.status(400).json({ success: false, error: err.message });
  }
});

app.post('/api/alerts/connect', (req, res) => {
  try {
    const listener = alerts.connectChat({
      key: req.body?.key || 'manual',
      target: req.body?.target,
      roomId: req.body?.roomId
    });
    res.json({ success: true, listener, status: alerts.getStatusSnapshot() });
  } catch (err) {
    res.status(400).json({ success: false, error: err.message });
  }
});

app.post('/api/alerts/disconnect', (req, res) => {
  const disconnected = alerts.disconnectChat(req.body?.key || 'manual');
  res.json({ success: true, disconnected, status: alerts.getStatusSnapshot() });
});

app.post('/api/alerts/clear', (req, res) => {
  alerts.clearTargetAlerts(req.body?.streamId || 'preview');
  res.json({ success: true });
});

// --- Puente Roblox Dance Live (TikTok + Streamlabs -> Roblox Studio) ---
app.get('/api/roblox/state', (req, res) => {
  res.json({
    success: true,
    robloxKey: getRobloxBridgeKey(),
    danceMusic: listDanceMusicTracks(),
    robloxIngest: manager.getRobloxIngestStatus(),
    ...robloxBridge.getStateSnapshot()
  });
});

app.get('/api/roblox/ingest', (_req, res) => {
  res.json({ success: true, ...manager.getRobloxIngestStatus() });
});

app.post('/api/roblox/go-live', async (req, res) => {
  try {
    const body = req.body || {};
    const account = store.getAccountRaw(body.accountId);
    if (!account) {
      return res.status(400).json({ success: false, error: 'Selecciona una cuenta de destino válida.' });
    }
    const pubCfg = robloxBridge.getPublicConfig();
    const layout = ['vertical_letterbox', 'vertical_crop', 'vertical_blur', 'horizontal'].includes(body.layout)
      ? body.layout
      : 'vertical_letterbox';
    const audioMode = ['web_dj', 'roblox_game', 'silent'].includes(body.audioMode)
      ? body.audioMode
      : (body.mixMusic === false ? 'roblox_game' : 'web_dj');
    const mixMusic = audioMode === 'web_dj';
    const musicTrack = String(body.musicTrack || pubCfg.webMusicTrack || '').trim();
    const bridgeUpdates = { audioMode };
    if (musicTrack && musicTrack !== pubCfg.webMusicTrack) {
      bridgeUpdates.webMusicTrack = musicTrack;
    }
    if (body.webMusicVolume !== undefined && Number.isFinite(Number(body.webMusicVolume))) {
      bridgeUpdates.webMusicVolume = Math.max(0, Math.min(100, Math.round(Number(body.webMusicVolume))));
    }
    if (body.webMusicPaused !== undefined) {
      bridgeUpdates.webMusicPaused = Boolean(body.webMusicPaused);
    }
    const updatedCfg = robloxBridge.updateConfig(bridgeUpdates);
    const extraAccountIds = Array.isArray(body.extraAccountIds) ? body.extraAccountIds : [];
    const extraDestinations = resolveSimulcastDestinations(extraAccountIds, account.id);
    const summary = await manager.createAndStartStream({
      mode: 'roblox_live',
      quality: body.quality || '720p30',
      encoder: body.encoder || 'auto',
      topicId: '5',
      autoReconnect: true,
      tiktokTitle: String(body.tiktokTitle || 'Roblox Club Live').trim(),
      extraAccountIds,
      extraDestinations,
      liveGoal: body.liveGoal && typeof body.liveGoal === 'object'
        ? body.liveGoal
        : { enabled: account.platform === 'tiktok' },
      robloxLive: {
        layout,
        giftWidget: body.giftWidget === true,
        audioMode: updatedCfg.audioMode,
        mixMusic,
        musicTrack: updatedCfg.webMusicTrack || musicTrack,
        volumePct: updatedCfg.webMusicVolume,
        paused: Boolean(updatedCfg.webMusicPaused)
      }
    }, account);
    robloxBridge.syncMusicClockNow();

    const accountHandle = account.platform === 'tiktok' ? cleanHandle(account.username || '') : '';
    const explicitTikTokTarget = cleanHandle(body.tiktokTarget || '');
    const chatTarget = account.platform === 'tiktok'
      ? cleanHandle(explicitTikTokTarget || accountHandle || pubCfg.tiktokTarget || '')
      : explicitTikTokTarget;
    if (chatTarget) {
      robloxBridge.updateConfig({ tiktokTarget: chatTarget });
      if (account.platform === 'tiktok' && chatTarget === accountHandle) {
        alerts.disconnectChat('roblox');
      } else {
        try {
          alerts.connectChat({ key: 'roblox', target: chatTarget });
        } catch {}
      }
    }

    res.status(201).json({
      success: true,
      stream: summary,
      status: alerts.getStatusSnapshot(),
      state: robloxBridge.getStateSnapshot()
    });
  } catch (err) {
    res.status(400).json({ success: false, error: err.message });
  }
});

app.post('/api/roblox/stop-live', async (_req, res) => {
  try {
    const active = manager.listStreams().filter((s) =>
      s.config?.mode === 'roblox_live' && ['checking', 'starting', 'running', 'reconnecting'].includes(s.status)
    );
    await Promise.allSettled(active.map((s) => manager.stopStream(s.id)));
    res.json({ success: true, stopped: active.map((s) => s.id), streams: manager.listStreams() });
  } catch (err) {
    res.status(400).json({ success: false, error: err.message });
  }
});

app.get('/api/roblox/launcher.bat', (req, res) => {
  const reqHost = String(req.headers.host || '').split(':')[0];
  const hostIp = reqHost && !['localhost', '127.0.0.1'].includes(reqHost) ? reqHost : '10.0.0.3';
  const bat = buildWindowsLauncherBat(hostIp, 19550, '109216433193290', {
    layout: req.query?.layout,
    quality: req.query?.quality
  });
  res.setHeader('Content-Type', 'application/octet-stream');
  res.setHeader('Content-Disposition', 'attachment; filename="Iniciar_Roblox_Live.bat"');
  res.send(bat);
});

app.patch('/api/roblox/config', (req, res) => {
  try {
    const body = req.body || {};
    const cfg = robloxBridge.updateConfig(body);
    const audioPatch = {};
    if (body.audioMode !== undefined) audioPatch.audioMode = cfg.audioMode;
    if (body.webMusicTrack !== undefined) audioPatch.musicTrack = cfg.webMusicTrack;
    if (body.webMusicVolume !== undefined) audioPatch.volumePct = cfg.webMusicVolume;
    if (body.webMusicPaused !== undefined) audioPatch.paused = cfg.webMusicPaused;
    if (Object.keys(audioPatch).length > 0) {
      manager.syncRobloxAudioToActiveStreams?.(audioPatch);
    }
    res.json({ success: true, config: cfg, state: robloxBridge.getStateSnapshot() });
  } catch (err) {
    res.status(400).json({ success: false, error: err.message });
  }
});

app.post('/api/roblox/clear-shield', (_req, res) => {
  res.json({ success: true, state: robloxBridge.clearCurrentShield() });
});

app.post('/api/roblox/camera-focus', (req, res) => {
  try {
    const slot = String(req.body?.slot || 'MainDonor');
    const durationSec = req.body?.durationSec;
    const ev = robloxBridge.triggerCameraFocus(slot, durationSec);
    res.json({ success: true, event: ev, state: robloxBridge.getStateSnapshot() });
  } catch (err) {
    res.status(400).json({ success: false, error: err.message });
  }
});

app.post('/api/roblox/stage', (req, res) => {
  try {
    const stageId = String(req.body?.stageId || 'next');
    const ev = robloxBridge.triggerStageChange(stageId);
    res.json({ success: true, event: ev, state: robloxBridge.getStateSnapshot() });
  } catch (err) {
    res.status(400).json({ success: false, error: err.message });
  }
});

app.post('/api/roblox/connect', (req, res) => {
  try {
    const target = String(req.body?.target || '').trim();
    const roomId = String(req.body?.roomId || '').trim();
    if (target) robloxBridge.updateConfig({ tiktokTarget: target });
    const listener = alerts.connectChat({
      key: 'roblox',
      target: target || robloxBridge.getPublicConfig().tiktokTarget,
      roomId
    });
    res.json({ success: true, listener, status: alerts.getStatusSnapshot(), state: robloxBridge.getStateSnapshot() });
  } catch (err) {
    res.status(400).json({ success: false, error: err.message });
  }
});

app.post('/api/roblox/disconnect', (_req, res) => {
  const disconnected = alerts.disconnectChat('roblox');
  res.json({ success: true, disconnected, status: alerts.getStatusSnapshot() });
});

app.post('/api/roblox/test', (req, res) => {
  const body = req.body || {};
  const type = String(body.type || 'gift').toLowerCase();
  const tiktokUser = String(body.tiktokUser || body.user || 'viewer_demo').trim();
  const robloxUsername = String(body.robloxUsername || body.robloxUser || '').trim();

  if (type === 'reset') {
    robloxBridge.resetLeaderboard();
    return res.json({ success: true, state: robloxBridge.getStateSnapshot() });
  }
  if (type === 'link') {
    const ev = robloxBridge.linkViewerAccount(tiktokUser, robloxUsername || 'Roblox');
    if (!ev) return res.status(400).json({ success: false, error: 'Usuario de Roblox inválido (3-20 caracteres alfanuméricos o _).' });
    return res.json({ success: true, event: ev, state: robloxBridge.getStateSnapshot() });
  }
  if (type === 'chat') {
    const ev = robloxBridge.switchMainFromChat({
      tiktokUser,
      nickname: body.nickname || tiktokUser,
      robloxUsername: robloxUsername || tiktokUser
    });
    return res.json({ success: true, event: ev, state: robloxBridge.getStateSnapshot() });
  }
  if (type === 'like') {
    const ev = robloxBridge.recordLikes({
      tiktokUser,
      nickname: body.nickname || tiktokUser,
      count: Math.max(1, Number(body.count || 25))
    });
    return res.json({ success: true, event: ev, state: robloxBridge.getStateSnapshot() });
  }
  const ev = robloxBridge.recordGiftDonation({
    source: body.source || 'test',
    tiktokUser,
    nickname: body.nickname || tiktokUser,
    giftName: body.giftName || 'Galaxy',
    coins: Math.max(1, Number(body.coins || 100)),
    repeatCount: Math.max(1, Number(body.repeatCount || 1)),
    amountText: body.amountText || `${Math.max(1, Number(body.coins || 100))} coins`,
    explicitRobloxUser: robloxUsername,
    effectType: body.effectType || ''
  });
  return res.json({ success: true, event: ev, state: robloxBridge.getStateSnapshot() });
});

// --- Growth 0→1K LIVE Unlocker & Fábrica de Clips ---
const CDRAMA_VENV_PY = path.join(__dirname, 'venv', 'bin', 'python3');
const CDRAMA_PY_BIN = fs.existsSync(CDRAMA_VENV_PY) ? CDRAMA_VENV_PY : '/usr/bin/python3';
const CDRAMA_ENGINE_PY = path.join(__dirname, 'tiktok_cdrama_engine.py');
const DAILYMOTION_SCRAPER_PY = path.join(__dirname, 'dailymotion_scraper.py');
const VALID_SERIES_URL_RE = /^https?:\/\/(?:www\.|m\.)?(?:youtube\.com\/(?:watch\?.*v=|shorts\/|live\/)[a-zA-Z0-9_-]{6,20}|youtu\.be\/[a-zA-Z0-9_-]{6,20}|dailymotion\.com\/(?:video|embed\/video)\/[a-zA-Z0-9]+|dai\.ly\/[a-zA-Z0-9]+)/i;
const VALID_CDRAMA_MODES = ['story_arc', 'epic_moments'];
const VALID_SUSPENSE_LEVELS = ['normal', 'high', 'extreme'];
const VALID_RENDER_ENGINES = ['hybrid_remotion', 'ffmpeg_fast'];
let cdramaIngestState = {
  running: false,
  url: '',
  title: '',
  mode: '',
  suspenseLevel: '',
  renderEngine: '',
  startedAt: null,
  lastError: ''
};

function parseLastJsonFromStdout(stdout = '') {
  const trimmed = String(stdout || '').trim();
  if (!trimmed) return null;
  try {
    return JSON.parse(trimmed);
  } catch {}
  const lines = trimmed.split('\n').map((l) => l.trim()).filter(Boolean);
  for (let i = lines.length - 1; i >= 0; i--) {
    try {
      return JSON.parse(lines[i]);
    } catch {}
  }
  return null;
}

function validateEnumParam(rawVal, allowed, defaultVal = null, label = 'parámetro') {
  if (rawVal === undefined || rawVal === null || rawVal === '') return defaultVal;
  const clean = String(rawVal).trim();
  if (!allowed.includes(clean)) {
    throw new Error(`${label} inválido (permitidos: ${allowed.join(', ')}).`);
  }
  return clean;
}

function runCDramaCli(args, timeoutMs = 45000, scriptPath = CDRAMA_ENGINE_PY) {
  return new Promise((resolve, reject) => {
    execFile(
      CDRAMA_PY_BIN,
      [scriptPath, ...args],
      { cwd: __dirname, env: { ...process.env }, timeout: timeoutMs, maxBuffer: 8 * 1024 * 1024 },
      (err, stdout, stderr) => {
        if (err) {
          const parsedErr = parseLastJsonFromStdout(stdout);
          const msg = parsedErr?.error || (stderr || stdout || err.message || 'Error en gestor de series').trim().slice(0, 320);
          return reject(new Error(msg));
        }
        const parsed = parseLastJsonFromStdout(stdout);
        if (!parsed) {
          return reject(new Error('Respuesta JSON inválida del gestor de series.'));
        }
        return resolve(parsed);
      }
    );
  });
}

app.get('/api/growth/cdrama/dailymotion/search', async (req, res) => {
  try {
    const q = String(req.query?.q || 'drama chino doblado español').trim().slice(0, 100);
    const sortRaw = String(req.query?.sort || 'visited').trim();
    const sort = ['visited', 'trending', 'recent', 'relevance'].includes(sortRaw) ? sortRaw : 'visited';
    const rawMin = Number(req.query?.minMinutes);
    const minMinutes = Number.isFinite(rawMin) ? Math.max(0, Math.min(180, Math.floor(rawMin))) : 25;
    const rawLimit = Number(req.query?.limit);
    const limit = Number.isFinite(rawLimit) ? Math.max(1, Math.min(20, Math.floor(rawLimit))) : 10;
    const verticalOnly = String(req.query?.verticalOnly || '') === 'true' || String(req.query?.verticalOnly || '') === '1';

    const cliArgs = ['--search', q, '--sort', sort, '--min-minutes', String(minMinutes), '--limit', String(limit)];
    if (verticalOnly) cliArgs.push('--vertical-only');
    const data = await runCDramaCli(cliArgs, 25000, DAILYMOTION_SCRAPER_PY);
    if (!data.ok) {
      return res.status(502).json({ success: false, error: data.error || 'Error buscando en Dailymotion.' });
    }
    return res.json({ success: true, ...data });
  } catch (err) {
    return res.status(500).json({ success: false, error: err.message || 'Error consultando Dailymotion.' });
  }
});

app.get('/api/growth/cdrama/series', async (req, res) => {
  try {
    const data = await runCDramaCli(['--list-series'], 15000);
    res.json({ success: true, series: data.series || [], ingesting: cdramaIngestState });
  } catch (err) {
    res.status(500).json({ success: false, error: err.message, ingesting: cdramaIngestState });
  }
});

app.post('/api/growth/cdrama/series', (req, res) => {
  const url = String(req.body?.url || '').trim();
  const title = String(req.body?.title || '').trim().slice(0, 62);
  const clipSec = Math.max(35, Math.min(115, Number(req.body?.clipSec) || 66));
  const targetHandle = String(req.body?.targetHandle || '').trim().replace(/^@+/, '').toLowerCase().replace(/[^a-z0-9._]/g, '');
  let mode;
  let suspenseLevel;
  let renderEngine;
  try {
    mode = validateEnumParam(req.body?.mode, VALID_CDRAMA_MODES, 'story_arc', 'mode');
    suspenseLevel = validateEnumParam(req.body?.suspenseLevel, VALID_SUSPENSE_LEVELS, 'high', 'suspenseLevel');
    renderEngine = validateEnumParam(req.body?.renderEngine, VALID_RENDER_ENGINES, 'hybrid_remotion', 'renderEngine');
  } catch (err) {
    return res.status(400).json({ success: false, error: err.message });
  }
  const rawMaxMoments = Number(req.body?.maxMoments);
  const maxMoments = Number.isFinite(rawMaxMoments) && rawMaxMoments > 0
    ? Math.max(3, Math.min(40, Math.floor(rawMaxMoments)))
    : 12;

  if (!VALID_SERIES_URL_RE.test(url)) {
    return res.status(400).json({ success: false, error: 'Pega una URL válida de YouTube o Dailymotion (youtube.com, youtu.be, dailymotion.com/video/..., dai.ly/...).' });
  }
  if (cdramaIngestState.running) {
    return res.status(409).json({ success: false, error: 'Ya hay una serie descargándose. Espera a que termine.' });
  }
  cdramaIngestState = {
    running: true,
    url,
    title: title || (mode === 'epic_moments' ? 'Analizando momentos épicos...' : 'Descargando serie...'),
    mode,
    suspenseLevel,
    renderEngine,
    startedAt: new Date().toISOString(),
    lastError: ''
  };
  const cliArgs = [
    '--ingest-series',
    '--url', url,
    '--clip-sec', String(clipSec),
    '--mode', mode,
    '--suspense-level', suspenseLevel,
    '--render-engine', renderEngine,
    '--max-moments', String(maxMoments)
  ];
  if (title) cliArgs.push('--title', title);
  if (targetHandle) cliArgs.push('--target-handle', targetHandle);
  runCDramaCli(cliArgs, 1600000)
    .then((data) => {
      if (data && data.ok === false) {
        cdramaIngestState = {
          running: false,
          url: '',
          title: '',
          mode: '',
          suspenseLevel: '',
          renderEngine: '',
          startedAt: null,
          lastError: String(data.error || 'Error ingiriendo serie')
        };
        return;
      }
      cdramaIngestState = {
        running: false,
        url: '',
        title: '',
        mode: '',
        suspenseLevel: '',
        renderEngine: '',
        startedAt: null,
        lastError: ''
      };
    })
    .catch((err) => {
      cdramaIngestState = {
        running: false,
        url: '',
        title: '',
        mode: '',
        suspenseLevel: '',
        renderEngine: '',
        startedAt: null,
        lastError: err.message
      };
    });
  return res.json({ success: true, started: true, ingesting: cdramaIngestState });
});

app.get('/api/growth/cdrama/series/:id/parts', async (req, res) => {
  try {
    const seriesId = String(req.params.id || '').trim();
    if (!seriesId) {
      return res.status(400).json({ success: false, error: 'ID de serie requerido.' });
    }
    const data = await runCDramaCli(['--list-parts', seriesId], 20000);
    if (data.ok === false) {
      return res.status(404).json({ success: false, error: data.error || 'Serie no encontrada.' });
    }
    return res.json({ success: true, ...data });
  } catch (err) {
    return res.status(400).json({ success: false, error: err.message });
  }
});

app.post('/api/growth/cdrama/series/:id/reanalyze', async (req, res) => {
  req.setTimeout(195000);
  res.setTimeout(195000);
  try {
    const seriesId = String(req.params.id || '').trim();
    if (!seriesId) {
      return res.status(400).json({ success: false, error: 'ID de serie requerido.' });
    }
    const mode = validateEnumParam(req.body?.mode, VALID_CDRAMA_MODES, null, 'mode');
    const suspenseLevel = validateEnumParam(req.body?.suspenseLevel, VALID_SUSPENSE_LEVELS, null, 'suspenseLevel');
    const renderEngine = validateEnumParam(req.body?.renderEngine, VALID_RENDER_ENGINES, null, 'renderEngine');

    const cliArgs = ['--reanalyze-series', seriesId];
    if (mode) cliArgs.push('--mode', mode);
    if (suspenseLevel) cliArgs.push('--suspense-level', suspenseLevel);
    if (renderEngine) cliArgs.push('--render-engine', renderEngine);
    if (req.body?.clipSec !== undefined && req.body?.clipSec !== null && req.body?.clipSec !== '') {
      const clipSec = Math.max(35, Math.min(115, Number(req.body.clipSec) || 66));
      cliArgs.push('--clip-sec', String(clipSec));
    }
    if (req.body?.maxMoments !== undefined && req.body?.maxMoments !== null && req.body?.maxMoments !== '') {
      const maxMoments = Math.max(3, Math.min(40, Math.floor(Number(req.body.maxMoments) || 12)));
      cliArgs.push('--max-moments', String(maxMoments));
    }

    const data = await runCDramaCli(cliArgs, 180000);
    if (data.ok === false) {
      return res.status(400).json({ success: false, error: data.error || 'Error re-analizando serie.' });
    }
    let seriesList = Array.isArray(data.series) ? data.series : null;
    const updatedItem = data.updated ?? (data.series && !Array.isArray(data.series) ? data.series : null);
    if (!seriesList) {
      const listed = await runCDramaCli(['--list-series'], 15000).catch(() => ({ series: [] }));
      seriesList = Array.isArray(listed?.series) ? listed.series : [];
    }
    return res.json({
      success: true,
      series: seriesList,
      updated: updatedItem ?? seriesList.find((s) => s.id === seriesId) ?? null,
      ingesting: cdramaIngestState
    });
  } catch (err) {
    return res.status(400).json({ success: false, error: err.message });
  }
});

app.patch('/api/growth/cdrama/series/:id/settings', async (req, res) => {
  try {
    const seriesId = String(req.params.id || '').trim();
    if (!seriesId) {
      return res.status(400).json({ success: false, error: 'ID de serie requerido.' });
    }
    const mode = validateEnumParam(req.body?.mode, VALID_CDRAMA_MODES, null, 'mode');
    const suspenseLevel = validateEnumParam(req.body?.suspenseLevel, VALID_SUSPENSE_LEVELS, null, 'suspenseLevel');
    const renderEngine = validateEnumParam(req.body?.renderEngine, VALID_RENDER_ENGINES, null, 'renderEngine');

    const cliArgs = ['--update-settings', seriesId];
    if (mode) cliArgs.push('--mode', mode);
    if (suspenseLevel) cliArgs.push('--suspense-level', suspenseLevel);
    if (renderEngine) cliArgs.push('--render-engine', renderEngine);

    const data = await runCDramaCli(cliArgs, 15000);
    if (data.ok === false) {
      return res.status(400).json({ success: false, error: data.error || 'Error actualizando configuración de la serie.' });
    }
    let seriesList = Array.isArray(data.series) ? data.series : null;
    const updatedItem = data.updated ?? (data.series && !Array.isArray(data.series) ? data.series : null);
    if (!seriesList) {
      const listed = await runCDramaCli(['--list-series'], 15000).catch(() => ({ series: [] }));
      seriesList = Array.isArray(listed?.series) ? listed.series : [];
    }
    return res.json({
      success: true,
      series: seriesList,
      updated: updatedItem ?? seriesList.find((s) => s.id === seriesId) ?? null,
      ingesting: cdramaIngestState
    });
  } catch (err) {
    return res.status(400).json({ success: false, error: err.message });
  }
});

app.patch('/api/growth/cdrama/series/:id/assign', async (req, res) => {
  try {
    const targetHandle = String(req.body?.targetHandle || '').trim().replace(/^@+/, '').toLowerCase().replace(/[^a-z0-9._]/g, '');
    const data = await runCDramaCli(['--assign-series', String(req.params.id || ''), '--target-handle', targetHandle], 15000);
    res.json({ success: true, series: data.series || [], ingesting: cdramaIngestState });
  } catch (err) {
    res.status(400).json({ success: false, error: err.message });
  }
});

app.patch('/api/growth/cdrama/series/:id/part', async (req, res) => {
  try {
    const nextPart = Math.max(1, Math.floor(Number(req.body?.nextPart) || 1));
    const data = await runCDramaCli(['--set-next-part', String(req.params.id || ''), '--part', String(nextPart)], 15000);
    res.json({ success: true, series: data.series || [], ingesting: cdramaIngestState });
  } catch (err) {
    res.status(400).json({ success: false, error: err.message });
  }
});

app.post('/api/growth/cdrama/series/:id/preview', async (req, res) => {
  req.setTimeout(435000);
  res.setTimeout(435000);
  try {
    const seriesId = String(req.params.id || '').trim();
    if (!seriesId) {
      return res.status(400).json({ success: false, error: 'ID de serie requerido.' });
    }
    const mode = validateEnumParam(req.body?.mode, VALID_CDRAMA_MODES, null, 'mode');
    const suspenseLevel = validateEnumParam(req.body?.suspenseLevel, VALID_SUSPENSE_LEVELS, null, 'suspenseLevel');
    const renderEngine = validateEnumParam(req.body?.renderEngine, VALID_RENDER_ENGINES, null, 'renderEngine');
    const rawPart = Number(req.body?.part);
    const requestedPart = Number.isFinite(rawPart) && rawPart >= 1 ? Math.floor(rawPart) : null;

    const outFilename = `preview_${seriesId.replace(/[^a-zA-Z0-9_-]/g, '')}_${Date.now().toString(36)}.mp4`;
    const outPath = path.join(__dirname, 'growth_clips', outFilename);
    const cliArgs = ['--out', outPath, '--series-id', seriesId, '--preview'];
    if (requestedPart) cliArgs.push('--part', String(requestedPart));
    if (mode) cliArgs.push('--mode', mode);
    if (suspenseLevel) cliArgs.push('--suspense-level', suspenseLevel);
    if (renderEngine) cliArgs.push('--render-engine', renderEngine);

    const data = await runCDramaCli(cliArgs, 420000);
    if (data.ok === false) {
      return res.status(400).json({ success: false, error: data.error || 'Error generando vista previa.' });
    }
    const assetUrl = `/clips-assets/${encodeURIComponent(outFilename)}`;
    const rawScore = data.suspense_score ?? data.suspenseScore;
    const suspenseScore = rawScore !== undefined && rawScore !== null && Number.isFinite(Number(rawScore))
      ? Number(rawScore)
      : null;
    return res.json({
      success: true,
      videoUrl: assetUrl,
      previewUrl: assetUrl,
      filename: outFilename,
      part: data.part || requestedPart || 1,
      totalParts: data.total_parts ?? data.totalParts ?? null,
      title: scrubBotTells(data.title || seriesId) || seriesId,
      duration: data.duration || 0,
      caption: scrubBotTells(data.caption || ''),
      hookText: scrubBotTells(data.hook_text || data.hookText || ''),
      hashtags: Array.isArray(data.hashtags) ? data.hashtags : [],
      suspenseScore,
      momentType: data.moment_type || data.momentType || '',
      storyBeat: data.story_beat || data.storyBeat || '',
      remotionUsed: Boolean(data.remotion_used ?? data.remotionUsed ?? false),
      mode: data.mode || mode || '',
      renderEngine: data.render_engine || data.renderEngine || renderEngine || ''
    });
  } catch (err) {
    return res.status(400).json({ success: false, error: err.message });
  }
});

app.post('/api/growth/global-pause', (req, res) => {
  const paused = Boolean(req.body?.paused);
  const result = growth.setGlobalPaused(paused);
  res.json({ success: true, ...result });
});

app.get('/api/growth/storage/status', (req, res) => {
  res.json({ success: true, storage: growth.getStorageStatus() });
});

app.post('/api/growth/storage/cleanup', (req, res) => {
  const olderThanDays = req.body?.olderThanDays !== undefined ? Number(req.body.olderThanDays) : 3;
  const result = growth.cleanupStorage({ olderThanDays, deleteTemp: true });
  res.json({ success: true, ...result });
});

app.post('/api/growth/cdrama/series/:id/activate', async (req, res) => {
  try {
    const data = await runCDramaCli(['--activate-series', String(req.params.id || '')], 15000);
    res.json({ success: true, series: data.series || [], ingesting: cdramaIngestState });
  } catch (err) {
    res.status(400).json({ success: false, error: err.message });
  }
});

app.delete('/api/growth/cdrama/series/:id', async (req, res) => {
  try {
    const data = await runCDramaCli(['--delete-series', String(req.params.id || '')], 20000);
    res.json({ success: true, series: data.series || [], ingesting: cdramaIngestState });
  } catch (err) {
    res.status(400).json({ success: false, error: err.message });
  }
});

app.get('/api/growth/state', (req, res) => {
  res.json({ success: true, ...growth.getStateSnapshot() });
});

app.post('/api/growth/targets', (req, res) => {
  try {
    const body = { ...(req.body || {}) };
    if (body.autopilot && typeof body.autopilot === 'object' && body.autopilot.enabled === true) {
      if (body.autopilot.autoUpload !== false) {
        growth._resolveTikTokAccountForUpload({
          accountId: body.accountId || '',
          handle: body.handle || ''
        });
      }
      body.autopilot = {
        ...body.autopilot,
        status: 'waiting',
        consecutiveErrors: 0,
        lastError: '',
        nextRunAt: body.autopilot.nextRunAt || new Date().toISOString()
      };
    }
    const target = store.upsertGrowthTarget(body);
    growth.emitState();
    // Lectura inicial no bloqueante de seguidores reales en TikTok (0 cuota RapidAPI)
    if (!body.id && target?.id) {
      growth.syncTargetFollowers(target.id, { silent: false }).catch(() => {});
    }
    res.status(201).json({ success: true, target, ...growth.getStateSnapshot() });
  } catch (err) {
    res.status(400).json({ success: false, error: err.message });
  }
});

app.patch('/api/growth/targets/:id', (req, res) => {
  try {
    const existing = store.getGrowthTarget(req.params.id);
    if (!existing) return res.status(404).json({ success: false, error: 'Campaña no encontrada.' });
    const body = req.body || {};
    const hasDeltas = (
      body.followersDelta !== undefined ||
      body.followersAbsolute !== undefined ||
      body.clipsGeneratedDelta !== undefined ||
      body.clipsPostedDelta !== undefined ||
      body.liveFollowsDelta !== undefined
    );
    const hasMeta = (
      body.handle !== undefined ||
      body.label !== undefined ||
      body.accountId !== undefined ||
      body.niche !== undefined ||
      body.goalFollowers !== undefined ||
      body.promoCta !== undefined ||
      body.promoEnabled !== undefined ||
      body.autopilot !== undefined
    );
    let target = existing;
    if (hasMeta || !hasDeltas) {
      target = store.upsertGrowthTarget(body, req.params.id);
    }
    if (hasDeltas) {
      target = store.adjustGrowthTargetStats(req.params.id, body);
    }
    growth.emitState();
    if (store.getGrowthFunnelConfig().enabled) {
      try { growth.syncFunnelToActiveStreams(); } catch {}
    }
    res.json({ success: true, target, ...growth.getStateSnapshot() });
  } catch (err) {
    res.status(400).json({ success: false, error: err.message });
  }
});

app.delete('/api/growth/targets/:id', (req, res) => {
  try {
    const out = store.deleteGrowthTarget(req.params.id);
    growth.emitState();
    res.json({ success: true, ...out, ...growth.getStateSnapshot() });
  } catch (err) {
    res.status(404).json({ success: false, error: err.message });
  }
});

app.post('/api/growth/targets/:id/verify', async (req, res) => {
  try {
    const gt = store.getGrowthTarget(req.params.id);
    if (!gt) return res.status(404).json({ success: false, error: 'Campaña no encontrada.' });
    const verifyRes = await store.verifyGrowthTarget(req.params.id);
    growth.emitState();
    res.json({ success: true, verify: verifyRes, accounts: store.listAccountsSafe(), ...growth.getStateSnapshot() });
  } catch (err) {
    res.status(400).json({ success: false, error: err.message });
  }
});

app.post('/api/growth/targets/sync-all-followers', async (req, res) => {
  try {
    const results = await growth.syncAllFollowers();
    res.json({ success: true, results, accounts: store.listAccountsSafe(), ...growth.getStateSnapshot() });
  } catch (err) {
    res.status(400).json({ success: false, error: err.message });
  }
});

app.post('/api/growth/targets/:id/sync-followers', async (req, res) => {
  try {
    const gt = store.getGrowthTarget(req.params.id);
    if (!gt) return res.status(404).json({ success: false, error: 'Campaña no encontrada.' });
    const sync = await growth.syncTargetFollowers(req.params.id, { silent: false });
    res.json({ success: Boolean(sync.ok), sync, accounts: store.listAccountsSafe(), ...growth.getStateSnapshot() });
  } catch (err) {
    res.status(400).json({ success: false, error: err.message });
  }
});

app.patch('/api/growth/targets/:id/autopilot', (req, res) => {
  try {
    const existing = store.getGrowthTarget(req.params.id);
    if (!existing) return res.status(404).json({ success: false, error: 'Campaña no encontrada.' });
    const patch = { ...(req.body || {}) };
    if (patch.enabled === true) {
      if (patch.autoUpload !== false && existing.autopilot?.autoUpload !== false) {
        growth._resolveTikTokAccountForUpload({
          accountId: existing.accountId,
          targetId: existing.id,
          handle: existing.handle
        });
      }
      patch.status = 'waiting';
      patch.consecutiveErrors = 0;
      patch.lastError = '';
      patch.nextRunAt = new Date().toISOString();
    } else if (patch.enabled === false) {
      patch.status = 'idle';
      patch.nextRunAt = null;
    }
    const target = store.updateGrowthTargetAutopilot(req.params.id, patch);
    growth.emitState();
    res.json({ success: true, target, ...growth.getStateSnapshot() });
  } catch (err) {
    res.status(400).json({ success: false, error: err.message });
  }
});

app.post('/api/growth/targets/:id/autopilot/run-now', async (req, res) => {
  try {
    const existing = store.getGrowthTarget(req.params.id);
    if (!existing) return res.status(404).json({ success: false, error: 'Campaña no encontrada.' });
    if (growth._activeAutopilotTargetId || growth._activeRender || growth._activeUpload) {
      return res.status(409).json({ success: false, error: 'Ya hay un render o subida en progreso. Espera unos segundos.' });
    }
    const dryRun = Boolean(req.body?.dryRun);
    if (existing.autopilot?.autoUpload !== false) {
      growth._resolveTikTokAccountForUpload({
        accountId: existing.accountId,
        targetId: existing.id,
        handle: existing.handle
      });
    }
    growth.runAutopilotCycle(req.params.id, { manual: true, dryRun }).catch(() => {});
    res.status(202).json({
      success: true,
      started: true,
      dryRun,
      message: dryRun ? 'Simulación de ciclo iniciada en segundo plano.' : 'Ciclo automático iniciado (buscar → render 9:16 → subir a TikTok).',
      ...growth.getStateSnapshot()
    });
  } catch (err) {
    res.status(400).json({ success: false, error: err.message });
  }
});

app.post('/api/growth/targets/:id/check-upload-session', async (req, res) => {
  req.setTimeout(100000);
  res.setTimeout(100000);
  try {
    const gt = store.getGrowthTarget(req.params.id);
    if (!gt) return res.status(404).json({ success: false, error: 'Campaña no encontrada.' });
    const session = await growth.checkUploadSession({ targetId: gt.id, accountId: req.body?.accountId || '' });
    res.json({ success: Boolean(session.ok), session, ...growth.getStateSnapshot() });
  } catch (err) {
    res.status(400).json({ success: false, error: err.message });
  }
});

app.post('/api/growth/targets/:id/audit-fyp', async (req, res) => {
  req.setTimeout(130000);
  res.setTimeout(130000);
  try {
    const gt = store.getGrowthTarget(req.params.id);
    if (!gt) return res.status(404).json({ success: false, error: 'Campaña no encontrada.' });
    const audit = await growth.auditTargetStudioHealth(gt.id, { allowAutoPause: false });
    res.json({ success: Boolean(audit.ok), audit, ...growth.getStateSnapshot() });
  } catch (err) {
    res.status(400).json({ success: false, error: err.message });
  }
});

app.post('/api/growth/targets/:id/cooldown', (req, res) => {
  try {
    const gt = store.getGrowthTarget(req.params.id);
    if (!gt) return res.status(404).json({ success: false, error: 'Campaña no encontrada.' });
    const hours = Math.max(0, Math.min(720, Number(req.body?.hours) || 0));
    const cooldownUntil = hours > 0 ? new Date(Date.now() + hours * 3600 * 1000).toISOString() : null;
    const patch = hours > 0
      ? { cooldownUntil, status: 'cooldown', nextRunAt: cooldownUntil }
      : { cooldownUntil: null, status: gt.autopilot?.enabled ? 'waiting' : 'idle', nextRunAt: null };
    const updated = store.updateGrowthTargetAutopilot(gt.id, patch);
    growth._logActivity(
      'info',
      gt.handle,
      hours > 0
        ? `Cooldown activado para @${gt.handle} por ${hours}h (hasta ${cooldownUntil.slice(0, 16).replace('T', ' ')} UTC).`
        : `Cooldown cancelado para @${gt.handle}.`
    );
    growth.emitState();
    res.json({ success: true, target: updated, ...growth.getStateSnapshot() });
  } catch (err) {
    res.status(400).json({ success: false, error: err.message });
  }
});

app.patch('/api/growth/funnel', (req, res) => {
  try {
    const funnel = store.updateGrowthFunnelConfig(req.body || {});
    let syncRes = null;
    if (req.body?.applyNow || funnel.enabled) {
      try {
        syncRes = growth.syncFunnelToActiveStreams({ forceEnable: Boolean(req.body?.applyNow) });
      } catch (syncErr) {
        if (req.body?.applyNow) throw syncErr;
      }
    }
    growth.emitState();
    res.json({ success: true, funnel, sync: syncRes, ...growth.getStateSnapshot() });
  } catch (err) {
    res.status(400).json({ success: false, error: err.message });
  }
});

app.post('/api/growth/funnel/apply-live', (req, res) => {
  try {
    const forceDisable = req.body?.enabled === false;
    if (forceDisable) {
      store.updateGrowthFunnelConfig({ enabled: false });
    }
    const syncRes = growth.syncFunnelToActiveStreams({ forceEnable: !forceDisable });
    res.json({ success: true, ...syncRes, ...growth.getStateSnapshot() });
  } catch (err) {
    res.status(400).json({ success: false, error: err.message });
  }
});

app.get('/api/growth/search-clips', async (req, res) => {
  try {
    const keyword = String(req.query.q || '').trim();
    const limit = Math.max(1, Math.min(Number(req.query.limit) || 12, 30));
    const minViews = Math.max(0, Number(req.query.minViews) || 0);
    const shortOnly = req.query.shortOnly === '1' || req.query.shortOnly === 'true';
    const force = req.query.force === '1';
    const result = await discovery.searchVideos({ keyword, limit, minViews, shortOnly, forceRefresh: force });
    if (!result.success) {
      return res.status(result.blocked ? 429 : 400).json(result);
    }
    res.json(result);
  } catch (err) {
    res.status(500).json({ success: false, items: [], error: err.message });
  }
});

app.post('/api/growth/clips/ai-suggest', async (req, res) => {
  try {
    const { sourceTitle = '', niche = 'gaming', targetHandle = '', aiLanguage = 'es', aiTone = 'viral' } = req.body || {};
    const pack = await generateTikTokClipPackAI({ sourceTitle, niche, targetHandle, aiLanguage, aiTone });
    res.json({ success: true, ...pack });
  } catch (err) {
    res.status(400).json({ success: false, error: err.message });
  }
});

app.post('/api/growth/clips/render', async (req, res) => {
  try {
    const job = await growth.startClipRenderJob(req.body || {});
    res.status(202).json({ success: true, job });
  } catch (err) {
    res.status(400).json({ success: false, error: err.message });
  }
});

app.post('/api/growth/clips/:id/upload', async (req, res) => {
  req.setTimeout(260000);
  res.setTimeout(260000);
  try {
    const body = req.body || {};
    const uploadRes = await growth.uploadClipToTikTok(req.params.id, {
      accountId: body.accountId || '',
      targetId: body.targetId || '',
      visibility: body.visibility || 'public',
      allowComments: body.allowComments !== false,
      allowDuet: body.allowDuet !== false,
      allowStitch: body.allowStitch !== false,
      dryRun: Boolean(body.dryRun)
    });
    res.json({ success: Boolean(uploadRes.ok), upload: uploadRes, ...growth.getStateSnapshot() });
  } catch (err) {
    res.status(400).json({ success: false, error: err.message });
  }
});

app.post('/api/growth/clips/:id/posted', (req, res) => {
  try {
    const clip = growth.markClipPosted(req.params.id);
    res.json({ success: true, clip, ...growth.getStateSnapshot() });
  } catch (err) {
    res.status(404).json({ success: false, error: err.message });
  }
});

app.delete('/api/growth/clips/:id', (req, res) => {
  try {
    const out = growth.deleteClip(req.params.id);
    res.json({ success: true, ...out, ...growth.getStateSnapshot() });
  } catch (err) {
    res.status(404).json({ success: false, error: err.message });
  }
});

// --- Voz TTS en Vivo (Qwen3-TTS 0.6B INT8 :5002) + Co-Host IA ---
app.get('/api/tts/state', async (_req, res) => {
  await ttsCoHost.refreshHealthAndVoices().catch(() => {});
  res.json({ success: true, ...ttsCoHost.getStateSnapshot() });
});

app.patch('/api/tts/config', (req, res) => {
  try {
    const config = store.updateTtsConfig(req.body || {});
    const snap = ttsCoHost.getStateSnapshot();
    broadcast('tts_state', snap);
    res.json({ success: true, config, ...snap });
  } catch (err) {
    res.status(400).json({ success: false, error: err.message });
  }
});

app.post('/api/tts/speak', async (req, res) => {
  try {
    const { text = '', streamId = 'all', voice = '', useAi = false } = req.body || {};
    const spoken = await ttsCoHost.speakManual({ text, streamId, voice, useAi });
    res.json({ success: true, spoken, ...ttsCoHost.getStateSnapshot() });
  } catch (err) {
    res.status(400).json({ success: false, error: err.message });
  }
});

// --- Estudio de Voz IA Independiente (Qwen3-TTS 0.6B: Probar Voces & Clonar) ---
const VOICE_STUDIO_OUT_DIR = path.join(__dirname, 'data', 'voice_studio_out');
const VOICE_SERVER_BASE_URL = 'http://127.0.0.1:5002';

function pruneVoiceStudioOutputs(maxKeep = 25) {
  try {
    if (!fs.existsSync(VOICE_STUDIO_OUT_DIR)) return;
    const wavs = fs.readdirSync(VOICE_STUDIO_OUT_DIR)
      .filter((f) => f.endsWith('.wav'))
      .map((f) => ({ f, mt: fs.statSync(path.join(VOICE_STUDIO_OUT_DIR, f)).mtimeMs }))
      .sort((a, b) => b.mt - a.mt);
    for (const item of wavs.slice(maxKeep)) {
      try { fs.unlinkSync(path.join(VOICE_STUDIO_OUT_DIR, item.f)); } catch {}
      try { fs.unlinkSync(path.join(VOICE_STUDIO_OUT_DIR, item.f + '.json')); } catch {}
    }
  } catch {}
}

app.get('/api/voice-studio/voices', async (_req, res) => {
  try {
    const [hResp, vResp] = await Promise.all([
      fetch(`${VOICE_SERVER_BASE_URL}/health`, { signal: AbortSignal.timeout(5000) }),
      fetch(`${VOICE_SERVER_BASE_URL}/voices`, { signal: AbortSignal.timeout(5000) })
    ]);
    const health = hResp.ok ? await hResp.json() : { status: 'error' };
    const vData = vResp.ok ? await vResp.json() : { voices: [] };
    res.json({
      success: true,
      online: health.status === 'ok',
      cloningReady: Boolean(health.cloning_ready ?? vData.cloning_ready),
      engine: health.local_engine || 'qwen3-tts-0.6b-int8',
      voices: Array.isArray(vData.voices) ? vData.voices : []
    });
  } catch (err) {
    res.json({ success: false, online: false, cloningReady: false, voices: [], error: err.message });
  }
});

app.post('/api/voice-studio/synthesize', async (req, res) => {
  try {
    const text = String(req.body?.text || '').trim();
    const voice = String(req.body?.voice || 'qwen3:ryan').trim();
    const rate = String(req.body?.rate || '+0%').trim();
    const language = String(req.body?.language || 'Spanish').trim();
    const instruct = String(req.body?.instruct || '').trim().slice(0, 240);
    if (!text) return res.status(400).json({ success: false, error: 'Escribe un texto para generar el audio.' });
    if (text.length > 600) return res.status(400).json({ success: false, error: 'Máximo 600 caracteres por generación.' });

    fs.mkdirSync(VOICE_STUDIO_OUT_DIR, { recursive: true });
    const fname = `vs_${Date.now()}_${Math.random().toString(36).slice(2, 7)}.wav`;
    const outPath = path.join(VOICE_STUDIO_OUT_DIR, fname);

    const resp = await fetch(`${VOICE_SERVER_BASE_URL}/synthesize`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ text, voice, rate, language, instruct, output_path: outPath }),
      signal: AbortSignal.timeout(280000)
    });
    const data = await resp.json().catch(() => ({}));
    if (!resp.ok || data.status !== 'ok') {
      return res.status(502).json({ success: false, error: data.message || `Error del servidor de voz (${resp.status})` });
    }
    pruneVoiceStudioOutputs(25);
    res.json({
      success: true,
      audioUrl: `/api/voice-studio/audio/${encodeURIComponent(fname)}`,
      filename: fname,
      duration: Number(data.duration || 0),
      engine: data.engine || 'Qwen3-TTS 1.7B INT8',
      voice: data.voice || voice
    });
  } catch (err) {
    res.status(500).json({ success: false, error: err.message });
  }
});

app.get('/api/voice-studio/audio/:filename', (req, res) => {
  const safeName = path.basename(String(req.params.filename || ''));
  if (!/^vs_[a-zA-Z0-9_-]+\.wav$/.test(safeName)) {
    return res.status(400).json({ success: false, error: 'Nombre de audio inválido.' });
  }
  const fullPath = path.join(VOICE_STUDIO_OUT_DIR, safeName);
  if (!fs.existsSync(fullPath)) {
    return res.status(404).json({ success: false, error: 'Audio no encontrado.' });
  }
  res.setHeader('Content-Type', 'audio/wav');
  res.setHeader('Cache-Control', 'no-store');
  return res.sendFile(fullPath);
});

app.post('/api/voice-studio/clone', async (req, res) => {
  let tmpRefPath = '';
  try {
    const name = String(req.body?.name || '').trim();
    const rawB64 = String(req.body?.audioBase64 || '').trim();
    const origName = String(req.body?.filename || 'ref.wav').trim();
    const refText = String(req.body?.refText || '').trim().slice(0, 400);
    if (!name || name.length < 2) {
      return res.status(400).json({ success: false, error: 'Escribe un nombre para la voz clonada (mín. 2 caracteres).' });
    }
    if (!rawB64) {
      return res.status(400).json({ success: false, error: 'Sube o graba un audio de referencia (3 a 15 segundos).' });
    }
    const cleanB64 = rawB64.includes(',') ? rawB64.split(',').pop() : rawB64;
    const buf = Buffer.from(cleanB64, 'base64');
    if (buf.length < 2048 || buf.length > 26 * 1024 * 1024) {
      return res.status(400).json({ success: false, error: 'Audio inválido o mayor a 26 MB.' });
    }
    const extMatch = path.extname(origName).toLowerCase().match(/^\.(wav|mp3|ogg|m4a|webm|flac|aac)$/);
    const ext = extMatch ? extMatch[0] : '.wav';
    fs.mkdirSync(VOICE_STUDIO_OUT_DIR, { recursive: true });
    tmpRefPath = path.join(VOICE_STUDIO_OUT_DIR, `ref_${Date.now()}_${Math.random().toString(36).slice(2, 6)}${ext}`);
    fs.writeFileSync(tmpRefPath, buf);

    const resp = await fetch(`${VOICE_SERVER_BASE_URL}/clone`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ name, audio_path: tmpRefPath, ref_text: refText }),
      signal: AbortSignal.timeout(280000)
    });
    const data = await resp.json().catch(() => ({}));
    if (!resp.ok || data.status !== 'ok') {
      return res.status(400).json({ success: false, error: data.message || `Error clonando voz (${resp.status})` });
    }
    await ttsCoHost.refreshHealthAndVoices().catch(() => {});
    res.json({ success: true, voice: data.voice, voices: data.voices || [] });
  } catch (err) {
    res.status(500).json({ success: false, error: err.message });
  } finally {
    if (tmpRefPath) {
      try { fs.unlinkSync(tmpRefPath); } catch {}
    }
  }
});

app.delete('/api/voice-studio/voices/:slug', async (req, res) => {
  try {
    const slug = String(req.params.slug || '').trim();
    const resp = await fetch(`${VOICE_SERVER_BASE_URL}/delete-voice`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ slug }),
      signal: AbortSignal.timeout(10000)
    });
    const data = await resp.json().catch(() => ({}));
    if (!resp.ok || data.status !== 'ok') {
      return res.status(400).json({ success: false, error: data.message || 'No se pudo eliminar la voz.' });
    }
    await ttsCoHost.refreshHealthAndVoices().catch(() => {});
    res.json({ success: true, deleted: data.deleted, voices: data.voices || [] });
  } catch (err) {
    res.status(500).json({ success: false, error: err.message });
  }
});

// --- Analítica Histórica de LIVEs & Monetización ---
app.get('/api/analytics/live', (_req, res) => {
  res.json({ success: true, analytics: liveAnalytics.getSummary() });
});

app.get('/api/analytics/live.csv', (_req, res) => {
  res.setHeader('Content-Type', 'text/csv; charset=utf-8');
  res.setHeader('Content-Disposition', 'attachment; filename="projecto9x_live_analytics.csv"');
  res.send(liveAnalytics.exportCsv());
});

app.delete('/api/analytics/live', (_req, res) => {
  const out = liveAnalytics.clearHistory();
  res.json({ success: true, ...out, analytics: liveAnalytics.getSummary() });
});

// --- Programador de Directos 24/7 (Live Scheduler) ---
app.get('/api/schedules', (_req, res) => {
  res.json({ success: true, schedules: store.listLiveSchedules() });
});

app.post('/api/schedules', (req, res) => {
  try {
    const schedule = store.upsertLiveSchedule(req.body || {});
    const schedules = store.listLiveSchedules();
    broadcast('schedules_updated', schedules);
    res.status(201).json({ success: true, schedule, schedules });
  } catch (err) {
    res.status(400).json({ success: false, error: err.message });
  }
});

app.patch('/api/schedules/:id', (req, res) => {
  try {
    const schedule = store.upsertLiveSchedule(req.body || {}, req.params.id);
    const schedules = store.listLiveSchedules();
    broadcast('schedules_updated', schedules);
    res.json({ success: true, schedule, schedules });
  } catch (err) {
    res.status(400).json({ success: false, error: err.message });
  }
});

app.delete('/api/schedules/:id', (req, res) => {
  try {
    const out = store.deleteLiveSchedule(req.params.id);
    const schedules = store.listLiveSchedules();
    broadcast('schedules_updated', schedules);
    res.json({ success: true, ...out, schedules });
  } catch (err) {
    res.status(404).json({ success: false, error: err.message });
  }
});

app.post('/api/schedules/tick', async (_req, res) => {
  try {
    await liveScheduler.tick();
    res.json({ success: true, schedules: store.listLiveSchedules() });
  } catch (err) {
    res.status(400).json({ success: false, error: err.message });
  }
});

// --- Resiliencia 24/7: VPN Watchdog, Salud de Cookies y Backup/Restore ---
app.get('/api/vpn/watchdog', (_req, res) => {
  res.json({ success: true, watchdog: vpn.getWatchdogSnapshot() });
});

app.patch('/api/vpn/watchdog', (req, res) => {
  try {
    const config = store.updateVpnWatchdogConfig(req.body || {});
    const watchdog = vpn.getWatchdogSnapshot();
    broadcast('vpn_watchdog', watchdog);
    res.json({ success: true, config, watchdog });
  } catch (err) {
    res.status(400).json({ success: false, error: err.message });
  }
});

app.post('/api/vpn/failover', async (_req, res) => {
  try {
    const out = await vpn.triggerFailover('manual');
    const watchdog = vpn.getWatchdogSnapshot();
    broadcast('vpn_watchdog', watchdog);
    res.json({ success: true, ...out, watchdog });
  } catch (err) {
    res.status(500).json({ success: false, error: err.message });
  }
});

app.post('/api/accounts/verify-all', async (_req, res) => {
  try {
    const tiktokAccounts = store.listAccountsSafe().filter((a) => a.platform === 'tiktok');
    const results = [];
    for (const acc of tiktokAccounts) {
      try {
        const vr = await store.verifyTikTokAccount(acc.id);
        results.push({ id: acc.id, name: acc.name, valid: Boolean(vr?.valid), canStream: Boolean(vr?.can_stream), statusText: vr?.status_text || vr?.error || '' });
      } catch (err) {
        results.push({ id: acc.id, name: acc.name, valid: false, canStream: false, statusText: err.message });
      }
    }
    growth.emitState();
    res.json({
      success: true,
      results,
      accounts: store.listAccountsSafe(),
      cookieHealth: store.getCookieHealthSummary()
    });
  } catch (err) {
    res.status(500).json({ success: false, error: err.message });
  }
});

app.get('/api/config/export', (_req, res) => {
  const bundle = store.exportSafeBackup();
  res.setHeader('Content-Type', 'application/json; charset=utf-8');
  res.setHeader('Content-Disposition', `attachment; filename="projecto9x_backup_${new Date().toISOString().slice(0, 10)}.json"`);
  res.send(JSON.stringify(bundle, null, 2));
});

app.post('/api/config/import', (req, res) => {
  try {
    const out = store.importSafeBackup(req.body || {});
    try {
      monitor.stop();
      monitor.startAll();
    } catch {}
    growth.emitState();
    broadcast('monitors', monitor.listWithStatus());
    broadcast('alerts_config', store.getAlertsConfigSafe());
    broadcast('schedules_updated', store.listLiveSchedules());
    broadcast('tts_state', ttsCoHost.getStateSnapshot());
    broadcast('vpn_watchdog', vpn.getWatchdogSnapshot());
    res.json({
      success: true,
      ...out,
      growth: growth.getStateSnapshot(),
      liveSchedules: store.listLiveSchedules(),
      tts: ttsCoHost.getStateSnapshot(),
      vpnWatchdog: vpn.getWatchdogSnapshot()
    });
  } catch (err) {
    res.status(400).json({ success: false, error: err.message });
  }
});

// --- Kids Shorts Engine (Integrado en YouTube — Projecto 9x v3.0) ---
app.get('/api/kids-shorts/remotion/state', (_req, res) => {
  res.json({ success: true, ...remotionStudio.getState() });
});

app.get('/api/kids-shorts/remotion/skill', (_req, res) => {
  res.json({ success: true, skill: remotionStudio.getSkillInfo() });
});

app.post('/api/kids-shorts/remotion/produce', (req, res) => {
  try {
    const ksSnap = kidsShorts.getStateSnapshot();
    if (ksSnap?.isProducing) {
      return res.status(409).json({ success: false, error: 'Hay un Short V5 produciéndose ahora mismo. Espera a que termine para no saturar RAM/CPU.' });
    }
    const { topic = '', account = 'hades', voice = 'qwen3:ryan', durationSec = 40, stylePreset = 'tech_proxmox' } = req.body || {};
    const job = remotionStudio.startProduction({ topic, account, voice, durationSec, stylePreset });
    res.status(202).json({ success: true, job, ...remotionStudio.getState() });
  } catch (err) {
    res.status(400).json({ success: false, error: err.message });
  }
});

app.post('/api/kids-shorts/remotion/cancel', (_req, res) => {
  const out = remotionStudio.cancelProduction('Cancelado manualmente desde la interfaz');
  res.json({ success: true, ...out, ...remotionStudio.getState() });
});

app.get('/api/kids-shorts/state', (_req, res) => {
  res.json({ success: true, ...kidsShorts.getStateSnapshot() });
});

app.patch('/api/kids-shorts/settings', (req, res) => {
  try {
    const settings = kidsShorts.updateSettings(req.body || {});
    res.json({ success: true, settings, ...kidsShorts.getStateSnapshot() });
  } catch (err) {
    res.status(400).json({ success: false, error: err.message });
  }
});

app.post('/api/kids-shorts/produce', (req, res) => {
  try {
    const { account = 'rotate', template = '', character = '', noUpload = null } = req.body || {};
    const job = kidsShorts.startProduction({ account, template, character, noUpload });
    res.status(202).json({ success: true, job, ...kidsShorts.getStateSnapshot() });
  } catch (err) {
    res.status(400).json({ success: false, error: err.message });
  }
});

app.delete('/api/kids-shorts/videos/:filename', (req, res) => {
  try {
    const out = kidsShorts.deleteVideo(req.params.filename);
    res.json({ success: true, ...out, ...kidsShorts.getStateSnapshot() });
  } catch (err) {
    res.status(404).json({ success: false, error: err.message });
  }
});

app.post('/api/kids-shorts/videos/:filename/upload', async (req, res) => {
  try {
    const body = req.body || {};
    const result = await kidsShorts.uploadVideo(req.params.filename, {
      account: body.account || 'hades',
      title: body.title || '',
      description: body.description || '',
      tags: body.tags || '',
      pinnedComment: body.pinnedComment || '',
      privacy: body.privacy || 'public'
    });
    res.json({ success: result.status === 'success' || result.status === 'simulated', result, ...kidsShorts.getStateSnapshot() });
  } catch (err) {
    res.status(400).json({ success: false, error: err.message });
  }
});

app.get('/api/kids-shorts/oauth', (_req, res) => {
  res.json({ success: true, googleApp: kidsShorts.getGoogleAppSummary(), channels: kidsShorts.getOAuthSummary() });
});

app.put('/api/kids-shorts/oauth/app', (req, res) => {
  try {
    const googleApp = kidsShorts.saveGoogleAppCredentials(req.body || {});
    res.json({ success: true, googleApp, ...kidsShorts.getStateSnapshot() });
  } catch (err) {
    res.status(400).json({ success: false, error: err.message });
  }
});

app.post('/api/kids-shorts/oauth/:channelId/start', (req, res) => {
  try {
    const data = kidsShorts.startYouTubeOAuth(req.params.channelId, {
      redirectUri: req.body?.redirectUri
    });
    res.json({ success: true, ...data });
  } catch (err) {
    res.status(400).json({ success: false, error: err.message });
  }
});

app.post('/api/kids-shorts/oauth/:channelId/exchange', async (req, res) => {
  try {
    const result = await kidsShorts.completeYouTubeOAuth({
      ...(req.body || {}),
      channelId: req.params.channelId
    });
    res.json({ success: true, result, ...kidsShorts.getStateSnapshot() });
  } catch (err) {
    res.status(400).json({ success: false, error: err.message });
  }
});

const YOUTUBE_ANALYTICS_PY = path.join(__dirname, 'youtube_analytics.py');

app.get('/api/kids-shorts/analytics', async (req, res) => {
  try {
    const refresh = String(req.query?.refresh || '') === '1' || String(req.query?.refresh || '') === 'true';
    const cliArgs = ['--max-videos', '12'];
    if (refresh) cliArgs.push('--refresh');
    const data = await runCDramaCli(cliArgs, 65000, YOUTUBE_ANALYTICS_PY);
    res.json({ success: true, ...data });
  } catch (err) {
    res.status(500).json({ success: false, error: err.message || 'Error consultando analítica de YouTube.' });
  }
});

app.get('/api/kids-shorts/trending-characters', (_req, res) => {
  res.json({ success: true, ...kidsShorts.getTrendingCharactersSnapshot() });
});

app.post('/api/kids-shorts/trending-characters/sync', async (req, res) => {
  req.setTimeout(260000);
  res.setTimeout(260000);
  try {
    const downloadTop = Math.max(0, Math.min(8, Number(req.body?.downloadTop ?? 3)));
    const result = await kidsShorts.runTrendingSync({ downloadTop });
    res.json({ success: true, result, ...kidsShorts.getStateSnapshot() });
  } catch (err) {
    res.status(400).json({ success: false, error: err.message });
  }
});

app.post('/api/kids-shorts/characters/download', async (req, res) => {
  req.setTimeout(100000);
  res.setTimeout(100000);
  try {
    const result = await kidsShorts.downloadCharacter(req.body || {});
    res.json({ success: true, result, ...kidsShorts.getStateSnapshot() });
  } catch (err) {
    res.status(400).json({ success: false, error: err.message });
  }
});

app.post('/api/kids-shorts/upload-pending', async (req, res) => {
  req.setTimeout(320000);
  res.setTimeout(320000);
  try {
    const maxCount = Math.max(1, Math.min(12, Number(req.body?.maxCount) || 6));
    const result = await kidsShorts.uploadPendingSimulated({ maxCount });
    res.json({ success: true, result, ...kidsShorts.getStateSnapshot() });
  } catch (err) {
    res.status(400).json({ success: false, error: err.message });
  }
});

app.post('/api/kids-shorts/oauth/:channelId/verify', async (req, res) => {
  try {
    const result = await kidsShorts.verifyChannelOAuth(req.params.channelId);
    res.json({ success: true, result, ...kidsShorts.getStateSnapshot() });
  } catch (err) {
    res.status(400).json({ success: false, error: err.message });
  }
});

app.post('/api/kids-shorts/oauth/:channelId/reset-quota', (req, res) => {
  try {
    const result = kidsShorts.resetQuotaBreaker(req.params.channelId);
    res.json({ success: true, result, ...kidsShorts.getStateSnapshot() });
  } catch (err) {
    res.status(400).json({ success: false, error: err.message });
  }
});

app.put('/api/kids-shorts/oauth/:channelId', (req, res) => {
  try {
    const channels = kidsShorts.updateChannelOAuth(req.params.channelId, req.body || {});
    res.json({ success: true, channels, ...kidsShorts.getStateSnapshot() });
  } catch (err) {
    res.status(400).json({ success: false, error: err.message });
  }
});

app.post('/api/kids-shorts/zendriver/:channelId/cookies', (req, res) => {
  try {
    const rawCookies = req.body?.cookies ?? req.body?.raw ?? '';
    const result = kidsShorts.saveZendriverCookies(req.params.channelId, rawCookies);
    res.json({ success: true, result, ...kidsShorts.getStateSnapshot() });
  } catch (err) {
    res.status(400).json({ success: false, error: err.message });
  }
});

app.post('/api/kids-shorts/zendriver/:channelId/verify', async (req, res) => {
  req.setTimeout(65000);
  res.setTimeout(65000);
  try {
    const result = await kidsShorts.verifyZendriverCookies(req.params.channelId);
    res.json({ success: Boolean(result?.ok), result, ...kidsShorts.getStateSnapshot() });
  } catch (err) {
    res.status(400).json({ success: false, error: err.message });
  }
});

app.delete('/api/kids-shorts/zendriver/:channelId/cookies', (req, res) => {
  try {
    const result = kidsShorts.deleteZendriverCookies(req.params.channelId);
    res.json({ success: true, result, ...kidsShorts.getStateSnapshot() });
  } catch (err) {
    res.status(400).json({ success: false, error: err.message });
  }
});

app.post('/api/youtube/clips/:id/upload', async (req, res) => {
  req.setTimeout(260000);
  res.setTimeout(260000);
  try {
    const clips = growth.listClips();
    const clip = clips.find((c) => c.id === req.params.id);
    if (!clip) return res.status(404).json({ success: false, error: 'Clip 9:16 no encontrado.' });
    const videoPath = path.join(__dirname, 'growth_clips', clip.filename);
    const body = req.body || {};

    // Sanitizar textos originados para TikTok antes de subir a YouTube Shorts
    const stripTikTokCta = (s) => scrubBotTells(String(s || '')
      .replace(/@[a-zA-Z0-9._-]+/g, '')
      .replace(/(?:sigue|síguelo|síguenos|inscrib[ií]s?)[^.!?]*?(?:1k|live)[^.!?]*[.!?]?/gi, '')
      .replace(/#(fyp|parati|foryou|foryoupage|tiktok)\b/gi, '')
      .replace(/\s{2,}/g, ' ')
      .trim());

    let ytTitle = stripTikTokCta(body.title || clip.hookText || clip.sourceTitle || 'Momento Gamer Viral');
    if (!ytTitle || ytTitle.toLowerCase() === 'video origen') ytTitle = 'Momento Gamer Viral';
    if (!/#shorts\b/i.test(ytTitle)) ytTitle = `${ytTitle.slice(0, 88).trim()} #Shorts`;

    const bodyTags = Array.isArray(body.tags)
      ? body.tags
      : (typeof body.tags === 'string' && body.tags.trim() ? body.tags.split(/[\s,]+/) : null);
    const rawTags = bodyTags && bodyTags.length
      ? bodyTags
      : (Array.isArray(clip.hashtags)
          ? clip.hashtags
          : String(clip.hashtags || 'Shorts,Gaming,Viral').split(/[\s,]+/));
    const ytTags = Array.from(new Set(
      ['Shorts', ...rawTags.map((t) => String(t || '').replace(/^#+/, '').trim())]
        .filter((t) => t && !/^(fyp|parati|foryou|foryoupage|tiktok|kids)$/i.test(t))
    )).slice(0, 8);

    const cleanCaption = stripTikTokCta(body.description || clip.caption || '');
    const ytDesc = `${cleanCaption || '¿Qué te pareció esta jugada? Comenta abajo 👇'}\n\n${ytTags.map((t) => `#${t}`).join(' ')}`.trim();

    const result = await kidsShorts.uploadExternalMp4ToYouTube(videoPath, {
      account: body.account || 'hades',
      title: ytTitle,
      description: ytDesc,
      tags: ytTags,
      pinnedComment: body.pinnedComment || '',
      privacy: body.privacy || 'public'
    });
    res.json({ success: result.status === 'success' || result.status === 'simulated', result });
  } catch (err) {
    res.status(400).json({ success: false, error: err.message });
  }
});

// --- Facebook Reels Automator (Graph API v25.0) ---
app.get('/api/facebook/state', (_req, res) => {
  res.json({ success: true, ...facebookReels.getStateSnapshot() });
});

app.put('/api/facebook/oauth/app', (req, res) => {
  try {
    const metaApp = facebookReels.saveMetaAppConfig(req.body || {});
    res.json({ success: true, metaApp, ...facebookReels.getStateSnapshot() });
  } catch (err) {
    res.status(400).json({ success: false, error: err.message });
  }
});

app.post('/api/facebook/oauth/exchange-pages', async (req, res) => {
  try {
    const out = await facebookReels.exchangeAndDiscoverPages(req.body || {});
    res.json({ success: true, ...out, metaApp: facebookReels.getAppSummary() });
  } catch (err) {
    res.status(400).json({ success: false, error: err.message });
  }
});

app.post('/api/facebook/oauth/connect-page', (req, res) => {
  try {
    const out = facebookReels.connectDiscoveredPage(req.body || {});
    res.json({ success: true, ...out, ...facebookReels.getStateSnapshot() });
  } catch (err) {
    res.status(400).json({ success: false, error: err.message });
  }
});

app.post('/api/facebook/accounts/:id/inspect', async (req, res) => {
  try {
    const out = await facebookReels.inspectStoredAccount(req.params.id);
    res.json({ success: true, ...out, ...facebookReels.getStateSnapshot() });
  } catch (err) {
    res.status(400).json({ success: false, error: err.message });
  }
});

app.post('/api/facebook/campaigns', (req, res) => {
  try {
    const campaign = facebookReels.upsertCampaign(req.body || {});
    res.status(201).json({ success: true, campaign, ...facebookReels.getStateSnapshot() });
  } catch (err) {
    res.status(400).json({ success: false, error: err.message });
  }
});

app.patch('/api/facebook/campaigns/:id', (req, res) => {
  try {
    const campaign = facebookReels.upsertCampaign(req.body || {}, req.params.id);
    res.json({ success: true, campaign, ...facebookReels.getStateSnapshot() });
  } catch (err) {
    res.status(400).json({ success: false, error: err.message });
  }
});

app.delete('/api/facebook/campaigns/:id', (req, res) => {
  try {
    const out = facebookReels.deleteCampaign(req.params.id);
    res.json({ success: true, ...out, ...facebookReels.getStateSnapshot() });
  } catch (err) {
    res.status(404).json({ success: false, error: err.message });
  }
});

app.post('/api/facebook/campaigns/:id/run', async (req, res) => {
  req.setTimeout(320000);
  res.setTimeout(320000);
  try {
    const result = await facebookReels.runCampaignNow(req.params.id);
    res.json({ success: true, result, ...facebookReels.getStateSnapshot() });
  } catch (err) {
    res.status(400).json({ success: false, error: err.message });
  }
});

app.post('/api/facebook/campaigns/:id/sync-followers', async (req, res) => {
  try {
    const info = await facebookReels.syncPageFollowers(req.params.id);
    res.json({ success: true, info, accounts: store.listAccountsSafe(), ...facebookReels.getStateSnapshot() });
  } catch (err) {
    res.status(400).json({ success: false, error: err.message });
  }
});

app.post('/api/facebook/clips/:id/upload', async (req, res) => {
  try {
    const body = req.body || {};
    const result = await facebookReels.uploadClipToFacebook(req.params.id, {
      accountId: body.accountId || '',
      description: body.description || ''
    });
    res.json({ success: true, result, ...facebookReels.getStateSnapshot() });
  } catch (err) {
    res.status(400).json({ success: false, error: err.message });
  }
});

app.get('/api/warmup/status', (req, res) => {
  try {
    res.json({ success: true, ...warmup.getStatus() });
  } catch (err) {
    res.status(500).json({ success: false, error: err.message });
  }
});

app.post('/api/warmup/config', (req, res) => {
  try {
    const status = warmup.updateConfig(req.body || {});
    res.json({ success: true, ...status });
  } catch (err) {
    res.status(400).json({ success: false, error: err.message });
  }
});

app.post('/api/warmup/run/:accountId', async (req, res) => {
  req.setTimeout(1500000);
  res.setTimeout(1500000);
  try {
    const out = await warmup.runAccountNow(req.params.accountId, {
      dryRun: Boolean(req.body?.dryRun)
    });
    res.json({ success: Boolean(out.ok), ...out });
  } catch (err) {
    res.status(400).json({ success: false, error: err.message });
  }
});

app.post('/api/warmup/reset-cooldown/:accountId', (req, res) => {
  try {
    const status = warmup.resetCooldown(req.params.accountId);
    res.json({ success: true, ...status });
  } catch (err) {
    res.status(400).json({ success: false, error: err.message });
  }
});

let server;

async function startServer() {
  await alerts.ready();
  await ensureDancePartyAssets().catch(() => {});
  await manager.cleanupStaleSessions();
  await vpn.refreshStatus(true).catch(() => {});
  await vpn.refreshNetworkFromDaemon(0).catch(() => {});
  vpn.refreshExitIp(false).catch(() => {});
  ttsCoHost.refreshHealthAndVoices().catch(() => {});
  server = app.listen(PORT, '0.0.0.0', () => {
    const ifaces = os.networkInterfaces();
    const ips = Object.entries(ifaces)
      .filter(([name]) => !/^veth|^docker|^br-|^virbr|^tun|^tap/i.test(name) && name !== 'lo')
      .flatMap(([, list]) => (list || []).filter((a) => a.family === 'IPv4' && !a.internal))
      .map((a) => a.address);
    const lanIps = ips.filter((ip) => !ip.startsWith('100.'));
    const tsIp = ips.find((ip) => ip.startsWith('100.'));
    console.log(`====================================================`);
    console.log(` Projecto 9x v3.0 — Monetizador Multi-Plataforma :${PORT}`);
    console.log(` LAN:       http://${lanIps[0] || '127.0.0.1'}:${PORT}`);
    if (tsIp) console.log(` Tailscale: http://${tsIp}:${PORT}`);
    console.log(`====================================================`);
  });
  monitor.startAll();
  manager.startRobloxIngestServer(19550);
  safetyMonitor.start();
}

let shuttingDown = false;
async function gracefulShutdown(sig) {
  if (shuttingDown) return;
  shuttingDown = true;
  clearInterval(systemTickTimer);
  console.log(`[Server] Señal ${sig} recibida; cerrando monitores y streams activos...`);
  monitor.stop();
  discovery.destroy();
  growth.destroy();
  ttsCoHost.destroy();
  liveAnalytics.destroy();
  liveScheduler.destroy();
  vpn.stopWatchdog();
  alerts.destroy();
  robloxBridge.destroy();
  kidsShorts.destroy();
  try { remotionStudio.cancelProduction('Servidor deteniéndose'); } catch {}
  facebookReels.destroy();
  warmup.destroy();
  safetyMonitor.stop();
  manager.stopRobloxIngestServer();
  const forceExit = setTimeout(() => process.exit(0), 12000);
  forceExit.unref();
  try {
    await manager.stopAll();
  } catch {}
  clearTimeout(forceExit);
  for (const client of sseClients) {
    try { client.end(); } catch {}
  }
  sseClients.clear();
  for (const client of overlaySseClients) {
    try { client.end(); } catch {}
  }
  overlaySseClients.clear();
  if (server) {
    server.close(() => process.exit(0));
    if (typeof server.closeAllConnections === 'function') {
      server.closeAllConnections();
    }
  } else {
    process.exit(0);
  }
}

process.on('SIGTERM', () => gracefulShutdown('SIGTERM'));
process.on('SIGINT', () => gracefulShutdown('SIGINT'));

startServer().catch((err) => {
  console.error('[Server] Error fatal al iniciar:', err);
  process.exit(1);
});
