import crypto from 'crypto';
import { spawn, execFile } from 'child_process';
import { EventEmitter } from 'events';
import fs from 'fs';
import path from 'path';
import { fileURLToPath } from 'url';
import util from 'util';
import { atomicWriteFileSync } from './utils.js';

const execFileAsync = util.promisify(execFile);
const PROJECT_ROOT = path.dirname(fileURLToPath(import.meta.url));
const YT_AUTH_COOKIE_NAMES = new Set([
  'SID', 'HSID', 'SSID', 'APISID', 'SAPISID', '__Secure-1PSID', '__Secure-3PSID'
]);

export const KIDS_SHORTS_DEFAULT_BASE_DIR = '/home/hades/youtube_shorts_basura';

export const KIDS_SHORTS_CHANNELS = [
  { id: 'hades', name: 'Hades', niche: 'Terror & Lore (FNAF · Doors · Poppy · Banban)', voice: 'qwen3:ryan:fear', accent: '#ef4444' },
  { id: 'angel', name: 'Angel', niche: 'Retos & Speedrun (Minecraft · Brawl · Fortnite · Roblox)', voice: 'qwen3:aiden:joy', accent: '#38bdf8' },
  { id: 'itskacks', name: 'Itskacks', niche: 'Misterio & Cartoon (Digital Circus · Rainbow · Among Us)', voice: 'qwen3:vivian:joy', accent: '#c084fc' }
];

export const KIDS_SHORTS_TEMPLATES = [
  { id: 'mystery_doors', label: 'Puertas Misteriosas', desc: 'Puerta ganadora 1/2/3 + 2 monstruos trampa' },
  { id: 'who_is_impostor', label: '¿Quién es el Impostor?', desc: '4 celdas numeradas + pista visual' },
  { id: 'would_you_rather', label: '¿Qué Prefieres?', desc: 'Dilema gamer con barras de porcentaje' },
  { id: 'pause_challenge', label: 'Reto de Pausa', desc: 'Ruleta multi-velocidad con personaje objetivo' },
  { id: 'trivia_quiz', label: 'Trivia Gamer A/B/C', desc: 'Pregunta por dificultad + reloj y revelación' },
  { id: 'memory_challenge', label: 'Test de Memoria', desc: '3 fases: Memoriza → Puertas → Revelación' },
  { id: 'shadow_guess', label: '¿Quién es la Sombra?', desc: 'Silueta neón + escáner láser + opciones A/B/C' },
  { id: 'power_battle', label: 'Batalla de Poder 1v1', desc: 'Escudos hexagonales + barras de poder animadas' },
  { id: 'odd_one_out', label: 'Encuentra al Intruso 3x3', desc: 'Cuadrícula 3x3 con escáner + zoom al intruso' }
];

export const KIDS_SHORTS_CHARACTERS = [
  { id: 'roblox_seek', label: 'Seek (Doors)', group: 'hades' },
  { id: 'roblox_figure', label: 'Figure (Doors)', group: 'hades' },
  { id: 'roblox_screech', label: 'Screech (Doors)', group: 'hades' },
  { id: 'poppy_huggy', label: 'Huggy Wuggy (Poppy)', group: 'hades' },
  { id: 'poppy_catnap', label: 'CatNap (Poppy)', group: 'hades' },
  { id: 'fnaf_freddy', label: 'Freddy Fazbear (FNAF)', group: 'hades' },
  { id: 'fnaf_foxy', label: 'Foxy (FNAF)', group: 'hades' },
  { id: 'fnaf_springtrap', label: 'Springtrap (FNAF)', group: 'hades' },
  { id: 'banban_red', label: 'Banban (Garten of Banban)', group: 'hades' },
  { id: 'minecraft_creeper', label: 'Creeper (Minecraft)', group: 'angel' },
  { id: 'minecraft_enderman', label: 'Enderman (Minecraft)', group: 'angel' },
  { id: 'minecraft_warden', label: 'Warden (Minecraft)', group: 'angel' },
  { id: 'minecraft_steve', label: 'Steve (Minecraft)', group: 'angel' },
  { id: 'brawl_spike', label: 'Spike (Brawl Stars)', group: 'angel' },
  { id: 'brawl_leon', label: 'Leon (Brawl Stars)', group: 'angel' },
  { id: 'fortnite_peely', label: 'Peely (Fortnite)', group: 'angel' },
  { id: 'roblox_noob', label: 'Roblox Noob (Roblox)', group: 'angel' },
  { id: 'digital_pomni', label: 'Pomni (Digital Circus)', group: 'itskacks' },
  { id: 'digital_jax', label: 'Jax (Digital Circus)', group: 'itskacks' },
  { id: 'digital_caine', label: 'Caine (Digital Circus)', group: 'itskacks' },
  { id: 'digital_ragatha', label: 'Ragatha (Digital Circus)', group: 'itskacks' },
  { id: 'rainbow_blue', label: 'Blue (Rainbow Friends)', group: 'itskacks' },
  { id: 'rainbow_green', label: 'Green (Rainbow Friends)', group: 'itskacks' },
  { id: 'rainbow_orange', label: 'Orange (Rainbow Friends)', group: 'itskacks' },
  { id: 'among_impostor', label: 'Impostor (Among Us)', group: 'itskacks' }
];

const DEFAULT_SCHEDULE = [
  { time: '09:10', account: 'hades', template: '', enabled: true },
  { time: '10:45', account: 'angel', template: '', enabled: true },
  { time: '12:20', account: 'itskacks', template: '', enabled: true },
  { time: '14:05', account: 'hades', template: '', enabled: true },
  { time: '15:50', account: 'angel', template: '', enabled: true },
  { time: '17:35', account: 'itskacks', template: '', enabled: true },
  { time: '19:20', account: 'hades', template: '', enabled: true },
  { time: '21:05', account: 'angel', template: '', enabled: true },
  { time: '22:40', account: 'itskacks', template: '', enabled: true }
];

const VALID_CHANNELS = new Set(KIDS_SHORTS_CHANNELS.map((c) => c.id));
const VALID_TEMPLATES = new Set(KIDS_SHORTS_TEMPLATES.map((t) => t.id));

function maskSecret(val) {
  const s = String(val || '').trim();
  if (!s) return '';
  if (s.length <= 8) return '****';
  return `${s.slice(0, 4)}****${s.slice(-4)}`;
}

function localDateKey(d = new Date()) {
  const y = d.getFullYear();
  const m = String(d.getMonth() + 1).padStart(2, '0');
  const day = String(d.getDate()).padStart(2, '0');
  return `${y}-${m}-${day}`;
}

function localHHMM(d = new Date()) {
  return `${String(d.getHours()).padStart(2, '0')}:${String(d.getMinutes()).padStart(2, '0')}`;
}

export class KidsShortsBridge extends EventEmitter {
  constructor({
    baseDir = KIDS_SHORTS_DEFAULT_BASE_DIR,
    zendriverDataDir = path.join(PROJECT_ROOT, 'data'),
    enableScheduler = true,
    cleanupOnStart = true,
    fetchImpl = fetch
  } = {}) {
    super();
    this.baseDir = baseDir;
    this.zendriverDataDir = zendriverDataDir;
    this.scriptsDir = path.join(baseDir, 'scripts');
    this.configDir = path.join(baseDir, 'config');
    this.dataDir = path.join(baseDir, 'data');
    this.outputDir = path.join(baseDir, 'output');
    this.tempDir = path.join(baseDir, 'temp');
    this.historyFile = path.join(baseDir, 'historial_basura.md');
    this.oauthFile = path.join(this.configDir, 'youtube_accounts.json');
    this.settingsFile = path.join(this.configDir, 'engine_settings.json');
    this.trendingFile = path.join(this.dataDir, 'trending_characters.json');
    this.dynamicCharsFile = path.join(this.dataDir, 'dynamic_characters.json');
    this.fetchImpl = fetchImpl;

    this.available = fs.existsSync(path.join(this.scriptsDir, 'ai_viral_director.py'));
    this.isProducing = false;
    this._isSyncingTrends = false;
    this.currentJob = null;
    this.activeChild = null;
    this.lastResult = null;
    this.logs = [];
    this._lastTriggeredKey = '';
    this._triggeredSlotsToday = new Set();
    this._triggeredSlotsDate = '';
    this._lastScheduledRunMs = 0;
    this._pendingOAuth = new Map();
    this._schedTimer = null;
    this._isDestroyed = false;

    this.settings = this._loadSettings();

    if (this.available && cleanupOnStart) {
      this.cleanupDisk();
    }

    if (enableScheduler && this.available) {
      this._schedTimer = setInterval(() => this._schedulerTick(), 20000);
      this._schedTimer.unref();
    }
  }

  _normalizeSchedule(rawList) {
    if (!Array.isArray(rawList)) return DEFAULT_SCHEDULE.map((s) => ({ ...s }));
    const out = [];
    for (const item of rawList) {
      if (!item || typeof item !== 'object') continue;
      const time = String(item.time || '').trim();
      if (!/^\d{2}:\d{2}$/.test(time)) continue;
      const [hh, mm] = time.split(':').map(Number);
      if (hh < 0 || hh > 23 || mm < 0 || mm > 59) continue;
      const account = VALID_CHANNELS.has(String(item.account || '').toLowerCase())
        ? String(item.account).toLowerCase()
        : 'hades';
      const tplRaw = String(item.template || '').trim();
      const template = VALID_TEMPLATES.has(tplRaw) ? tplRaw : '';
      out.push({ time, account, template, enabled: item.enabled !== false });
      if (out.length >= 24) break;
    }
    out.sort((a, b) => a.time.localeCompare(b.time));
    return out.length > 0 ? out : DEFAULT_SCHEDULE.map((s) => ({ ...s }));
  }

  _loadSettings() {
    const defaults = {
      enabled: true,
      autoUpload: true,
      maxOutputVideos: 35,
      jitterMin: 14,
      minGlobalGapMin: 25,
      schedule: DEFAULT_SCHEDULE.map((s) => ({ ...s }))
    };
    try {
      if (fs.existsSync(this.settingsFile)) {
        const parsed = JSON.parse(fs.readFileSync(this.settingsFile, 'utf-8'));
        return {
          enabled: parsed.enabled !== false,
          autoUpload: parsed.autoUpload !== false,
          maxOutputVideos: Math.max(5, Math.min(100, Number(parsed.maxOutputVideos) || 35)),
          jitterMin: Math.max(0, Math.min(30, Number.isFinite(Number(parsed.jitterMin)) ? Number(parsed.jitterMin) : 14)),
          minGlobalGapMin: Math.max(0, Math.min(120, Number.isFinite(Number(parsed.minGlobalGapMin)) ? Number(parsed.minGlobalGapMin) : 25)),
          schedule: this._normalizeSchedule(parsed.schedule)
        };
      }
    } catch {}
    return defaults;
  }

  _saveSettings() {
    if (!fs.existsSync(this.configDir)) {
      fs.mkdirSync(this.configDir, { recursive: true });
    }
    atomicWriteFileSync(this.settingsFile, JSON.stringify(this.settings, null, 2));
  }

  updateSettings(patch = {}) {
    if (patch.enabled !== undefined) this.settings.enabled = Boolean(patch.enabled);
    if (patch.autoUpload !== undefined) this.settings.autoUpload = Boolean(patch.autoUpload);
    if (patch.maxOutputVideos !== undefined) {
      this.settings.maxOutputVideos = Math.max(5, Math.min(100, Number(patch.maxOutputVideos) || 35));
    }
    if (patch.jitterMin !== undefined && Number.isFinite(Number(patch.jitterMin))) {
      this.settings.jitterMin = Math.max(0, Math.min(30, Math.round(Number(patch.jitterMin))));
    }
    if (patch.minGlobalGapMin !== undefined && Number.isFinite(Number(patch.minGlobalGapMin))) {
      this.settings.minGlobalGapMin = Math.max(0, Math.min(120, Math.round(Number(patch.minGlobalGapMin))));
    }
    if (Array.isArray(patch.schedule)) {
      this.settings.schedule = this._normalizeSchedule(patch.schedule);
    }
    this._saveSettings();
    this._pushLog('info', `Configuración Kids Shorts guardada (auto=${this.settings.enabled ? 'ON' : 'PAUSA'}, slots=${this.settings.schedule.length}, jitter=±${this.settings.jitterMin}m, pausa=${this.settings.minGlobalGapMin}m).`);
    this.emitState();
    return { ...this.settings };
  }

  _readOAuthRaw() {
    const fallback = {
      hades: { channel_name: 'Hades', client_id: '', client_secret: '', refresh_token: '', access_token: '' },
      angel: { channel_name: 'Angel', client_id: '', client_secret: '', refresh_token: '', access_token: '' },
      itskacks: { channel_name: 'Itskacks', client_id: '', client_secret: '', refresh_token: '', access_token: '' }
    };
    try {
      if (fs.existsSync(this.oauthFile)) {
        const parsed = JSON.parse(fs.readFileSync(this.oauthFile, 'utf-8'));
        return { ...fallback, ...parsed };
      }
    } catch {}
    return fallback;
  }

  _writeOAuthRaw(raw) {
    if (!fs.existsSync(this.configDir)) fs.mkdirSync(this.configDir, { recursive: true });
    atomicWriteFileSync(this.oauthFile, JSON.stringify(raw, null, 2));
    try { fs.chmodSync(this.oauthFile, 0o600); } catch {}
  }

  getGoogleAppSummary() {
    const raw = this._readOAuthRaw();
    let appCfg = raw._google_app && typeof raw._google_app === 'object' ? raw._google_app : null;
    if (!appCfg?.client_id || !appCfg?.client_secret) {
      for (const ch of KIDS_SHORTS_CHANNELS) {
        const c = raw[ch.id];
        if (c?.client_id && c?.client_secret) {
          appCfg = { client_id: c.client_id, client_secret: c.client_secret, client_type: 'installed' };
          break;
        }
      }
    }
    const cid = String(appCfg?.client_id || '').trim();
    const csec = String(appCfg?.client_secret || '').trim();
    return {
      configured: Boolean(cid && csec),
      clientIdMasked: maskSecret(cid),
      hasClientSecret: Boolean(csec),
      clientType: String(appCfg?.client_type || 'installed')
    };
  }

  saveGoogleAppCredentials({ rawJson = '', clientId = '', clientSecret = '', clear = false } = {}) {
    const raw = this._readOAuthRaw();
    if (clear) {
      delete raw._google_app;
      this._writeOAuthRaw(raw);
      this._pushLog('info', 'Credenciales de Google App limpiadas.');
      this.emitState();
      return this.getGoogleAppSummary();
    }

    let nextCid = String(clientId || '').trim();
    let nextCsec = String(clientSecret || '').trim();
    let nextType = raw._google_app?.client_type || 'installed';

    if (rawJson && String(rawJson).trim()) {
      let parsed;
      try {
        parsed = JSON.parse(String(rawJson).trim());
      } catch {
        throw new Error('El archivo client_secret.json no es un JSON válido.');
      }
      const root = parsed?.installed || parsed?.web || parsed;
      nextCid = String(root?.client_id || '').trim();
      nextCsec = String(root?.client_secret || '').trim();
      nextType = parsed?.web ? 'web' : 'installed';
    }

    const prevApp = raw._google_app || {};
    if ((!nextCid || nextCid.includes('****')) && prevApp.client_id) nextCid = prevApp.client_id;
    if ((!nextCsec || nextCsec.includes('****')) && prevApp.client_secret) nextCsec = prevApp.client_secret;

    if (!nextCid || !nextCsec) {
      throw new Error('Debes indicar Client ID y Client Secret (o subir client_secret.json de Google Cloud).');
    }

    raw._google_app = {
      client_id: nextCid,
      client_secret: nextCsec,
      client_type: nextType
    };
    this._writeOAuthRaw(raw);
    this._pushLog('info', 'App de Google YouTube configurada y lista para conectar canales en 1 clic.');
    this.emitState();
    return this.getGoogleAppSummary();
  }

  _getZendriverCookiesPath(channelId) {
    const cid = String(channelId || '').toLowerCase().trim();
    if (!VALID_CHANNELS.has(cid)) {
      throw new Error('Canal YouTube inválido (usa hades, angel o itskacks).');
    }
    return path.join(this.zendriverDataDir, `youtube_cookies_${cid}.json`);
  }

  _parseRawYouTubeCookies(rawInput) {
    let items = [];
    if (Array.isArray(rawInput)) {
      items = rawInput;
    } else if (rawInput && typeof rawInput === 'object' && Array.isArray(rawInput.cookies)) {
      items = rawInput.cookies;
    } else if (typeof rawInput === 'string') {
      const trimmed = rawInput.trim();
      if (!trimmed) throw new Error('Pega las cookies JSON o Header de Google/YouTube Studio.');
      if (trimmed.startsWith('[') || trimmed.startsWith('{')) {
        let parsed;
        try {
          parsed = JSON.parse(trimmed);
        } catch {
          throw new Error('JSON de cookies inválido.');
        }
        items = Array.isArray(parsed) ? parsed : (Array.isArray(parsed?.cookies) ? parsed.cookies : []);
      } else {
        // Formato Cookie header: SID=...; HSID=...; SAPISID=...
        for (const pair of trimmed.split(';')) {
          const eq = pair.indexOf('=');
          if (eq <= 0) continue;
          const name = pair.slice(0, eq).trim();
          const value = pair.slice(eq + 1).trim();
          if (name && value) {
            items.push({ name, value, domain: '.youtube.com', path: '/', secure: true });
          }
        }
      }
    }

    const normalized = [];
    let hasAuth = false;
    for (const it of items) {
      if (!it || typeof it !== 'object') continue;
      const name = String(it.name || '').trim();
      const value = String(it.value || '');
      if (!name) continue;
      if (YT_AUTH_COOKIE_NAMES.has(name) && value) hasAuth = true;
      const ck = {
        name,
        value,
        domain: String(it.domain || '.youtube.com').trim(),
        path: String(it.path || '/'),
        secure: it.secure !== false,
        httpOnly: Boolean(it.httpOnly)
      };
      if (it.sameSite) ck.sameSite = it.sameSite;
      const exp = it.expires ?? it.expirationDate;
      if (exp !== undefined && Number.isFinite(Number(exp)) && Number(exp) > 0) {
        ck.expires = Number(exp);
      }
      normalized.push(ck);
    }

    if (!normalized.length || !hasAuth) {
      throw new Error('Las cookies deben incluir sesión activa de Google/YouTube (SID, SAPISID o __Secure-3PSID).');
    }
    return normalized;
  }

  _inspectZendriverCookies(channelId) {
    try {
      const p = this._getZendriverCookiesPath(channelId);
      if (!fs.existsSync(p)) {
        return { hasZendriverCookies: false, zendriverCookieCount: 0, zendriverUpdatedAt: '' };
      }
      const stat = fs.statSync(p);
      const parsed = JSON.parse(fs.readFileSync(p, 'utf-8'));
      const list = Array.isArray(parsed) ? parsed : (Array.isArray(parsed?.cookies) ? parsed.cookies : []);
      const hasAuth = list.some((c) => c && YT_AUTH_COOKIE_NAMES.has(String(c.name || '').trim()) && String(c.value || ''));
      return {
        hasZendriverCookies: hasAuth,
        zendriverCookieCount: list.length,
        zendriverUpdatedAt: stat.mtime.toISOString()
      };
    } catch {
      return { hasZendriverCookies: false, zendriverCookieCount: 0, zendriverUpdatedAt: '' };
    }
  }

  saveZendriverCookies(channelId, rawInput) {
    const cid = String(channelId || '').toLowerCase().trim();
    const cookiesPath = this._getZendriverCookiesPath(cid);
    const normalized = this._parseRawYouTubeCookies(rawInput);
    fs.mkdirSync(path.dirname(cookiesPath), { recursive: true });
    atomicWriteFileSync(cookiesPath, JSON.stringify({ cookies: normalized, updatedAt: new Date().toISOString() }, null, 2), { mode: 0o600 });
    this._pushLog('ok', `Cookies Zendriver guardadas para '${cid}' (${normalized.length} cookies).`);
    this.emitState();
    return { ok: true, channelId: cid, count: normalized.length };
  }

  deleteZendriverCookies(channelId) {
    const cid = String(channelId || '').toLowerCase().trim();
    const cookiesPath = this._getZendriverCookiesPath(cid);
    if (fs.existsSync(cookiesPath)) {
      fs.unlinkSync(cookiesPath);
      this._pushLog('info', `Cookies Zendriver eliminadas para '${cid}'.`);
    }
    this.emitState();
    return { ok: true, channelId: cid };
  }

  async verifyZendriverCookies(channelId) {
    const cid = String(channelId || '').toLowerCase().trim();
    const cookiesPath = this._getZendriverCookiesPath(cid);
    if (!fs.existsSync(cookiesPath)) {
      throw new Error(`No hay cookies Zendriver guardadas para '${cid}'.`);
    }
    const zdScript = path.join(PROJECT_ROOT, 'youtube_zendriver_uploader.py');
    const venvPy = path.join(PROJECT_ROOT, 'venv', 'bin', 'python3');
    const pyBin = fs.existsSync(venvPy) ? venvPy : '/usr/bin/python3';
    const { stdout } = await execFileAsync(pyBin, [zdScript, '--check', '--cookies', cookiesPath], {
      cwd: PROJECT_ROOT,
      timeout: 55000,
      maxBuffer: 2 * 1024 * 1024
    });
    const lastLine = String(stdout || '').trim().split('\n').filter(Boolean).pop() || '{}';
    let parsed;
    try {
      parsed = JSON.parse(lastLine);
    } catch {
      throw new Error(`Respuesta inválida de youtube_zendriver_uploader.py: ${lastLine.slice(0, 180)}`);
    }
    this._pushLog(
      parsed.ok ? 'ok' : 'warn',
      parsed.ok
        ? `Sesión Zendriver YouTube Studio verificada para '${cid}'.`
        : `Sesión Zendriver expirada/inválida para '${cid}': ${parsed.error || 'revisa las cookies'}`
    );
    this.emitState();
    return parsed;
  }

  getOAuthSummary() {
    const raw = this._readOAuthRaw();
    return KIDS_SHORTS_CHANNELS.map((ch) => {
      const entry = raw[ch.id] || {};
      const hasClientId = Boolean(String(entry.client_id || '').trim());
      const hasClientSecret = Boolean(String(entry.client_secret || '').trim());
      const hasRefreshToken = Boolean(String(entry.refresh_token || '').trim());
      const connected = hasClientId && hasClientSecret && hasRefreshToken;
      const zd = this._inspectZendriverCookies(ch.id);
      const oauthLive = connected && !entry.oauth_expired;
      const mode = oauthLive
        ? 'live_oauth'
        : (zd.hasZendriverCookies ? 'zendriver_fallback' : (entry.oauth_expired ? 'oauth_expired' : 'simulated'));
      const quotaBlockedUntil = String(entry.quota_blocked_until || '').trim();
      const quotaBlockedMs = quotaBlockedUntil ? Date.parse(quotaBlockedUntil) : NaN;
      const quotaBlocked = Number.isFinite(quotaBlockedMs) && quotaBlockedMs > Date.now();
      return {
        id: ch.id,
        channelName: entry.channel_name || ch.name,
        niche: ch.niche,
        voice: ch.voice,
        accent: ch.accent,
        connected,
        oauthExpired: Boolean(entry.oauth_expired),
        lastOAuthError: String(entry.last_oauth_error || ''),
        quotaBlocked,
        quotaBlockedUntil: quotaBlocked ? quotaBlockedUntil : '',
        lastQuotaError: String(entry.last_quota_error || ''),
        tokenRefreshedAt: String(entry.token_refreshed_at || ''),
        hasZendriverCookies: zd.hasZendriverCookies,
        zendriverCookieCount: zd.zendriverCookieCount,
        zendriverUpdatedAt: zd.zendriverUpdatedAt,
        canUpload: oauthLive || zd.hasZendriverCookies,
        mode,
        clientIdMasked: maskSecret(entry.client_id),
        hasClientSecret,
        hasRefreshToken,
        youtubeChannelId: String(entry.youtube_channel_id || ''),
        youtubeTitle: String(entry.youtube_title || ''),
        youtubeHandle: String(entry.youtube_handle || ''),
        subscriberCount: Number.isFinite(Number(entry.subscriber_count)) ? Number(entry.subscriber_count) : null,
        verifiedAt: entry.verified_at || ''
      };
    });
  }

  resetQuotaBreaker(channelId) {
    const cid = String(channelId || '').trim().toLowerCase();
    if (!VALID_CHANNELS.has(cid)) throw new Error('Canal inválido (usa hades, angel o itskacks).');
    const raw = this._readOAuthRaw();
    if (!raw[cid]) raw[cid] = { channel_name: cid };
    delete raw[cid].quota_blocked_until;
    raw[cid].last_quota_error = '';
    this._writeOAuthRaw(raw);
    this._pushLog('info', `Circuit Breaker de cuota reiniciado manualmente para '${cid}'.`);
    this.emitState();
    return { ok: true, channel: cid };
  }

  _pruneExpiredOAuthFlows() {
    const cutoff = Date.now() - 15 * 60 * 1000;
    for (const [k, v] of this._pendingOAuth.entries()) {
      if (!v || v.createdAt < cutoff) {
        this._pendingOAuth.delete(k);
      }
    }
  }

  startYouTubeOAuth(channelId, { redirectUri = 'http://127.0.0.1:9090/oauth/youtube/callback' } = {}) {
    const cid = String(channelId || '').toLowerCase().trim();
    if (!VALID_CHANNELS.has(cid)) {
      throw new Error('Canal YouTube Kids Shorts inválido (usa hades, angel o itskacks).');
    }
    const raw = this._readOAuthRaw();
    const chEntry = raw[cid] || {};
    const appCfg = raw._google_app || {};
    const clientId = String(chEntry.client_id || appCfg.client_id || '').trim();
    const clientSecret = String(chEntry.client_secret || appCfg.client_secret || '').trim();
    if (!clientId || !clientSecret) {
      throw new Error('Primero completa el Paso 1 guardando tu App de Google (client_secret.json o Client ID + Secret).');
    }

    const cleanRedirect = String(redirectUri || 'http://127.0.0.1:9090/oauth/youtube/callback').trim();
    if (!/^https?:\/\/[^\s]+$/i.test(cleanRedirect)) {
      throw new Error('redirectUri OAuth inválido.');
    }

    this._pruneExpiredOAuthFlows();
    const codeVerifier = crypto.randomBytes(32).toString('base64url');
    const codeChallenge = crypto.createHash('sha256').update(codeVerifier).digest('base64url');
    const state = crypto.randomBytes(16).toString('hex');

    this._pendingOAuth.set(state, {
      channelId: cid,
      codeVerifier,
      redirectUri: cleanRedirect,
      clientId,
      clientSecret,
      createdAt: Date.now()
    });

    const params = new URLSearchParams({
      client_id: clientId,
      redirect_uri: cleanRedirect,
      response_type: 'code',
      scope: [
        'https://www.googleapis.com/auth/youtube.upload',
        'https://www.googleapis.com/auth/youtube.force-ssl',
        'https://www.googleapis.com/auth/youtube.readonly'
      ].join(' '),
      access_type: 'offline',
      prompt: 'consent select_account',
      include_granted_scopes: 'true',
      code_challenge: codeChallenge,
      code_challenge_method: 'S256',
      state
    });

    return {
      ok: true,
      channelId: cid,
      state,
      redirectUri: cleanRedirect,
      authUrl: `https://accounts.google.com/o/oauth2/v2/auth?${params.toString()}`
    };
  }

  async _fetchYouTubeChannelMeta(accessToken, fetchImpl = this.fetchImpl) {
    try {
      const res = await fetchImpl(
        'https://www.googleapis.com/youtube/v3/channels?part=snippet,statistics&mine=true',
        {
          method: 'GET',
          headers: { Authorization: `Bearer ${accessToken}` },
          signal: AbortSignal.timeout(15000)
        }
      );
      if (!res.ok) return null;
      const data = await res.json().catch(() => ({}));
      const item = Array.isArray(data.items) ? data.items[0] : null;
      if (!item) return null;
      return {
        id: String(item.id || ''),
        title: String(item.snippet?.title || ''),
        handle: String(item.snippet?.customUrl || ''),
        subscribers: Number(item.statistics?.subscriberCount ?? 0) || 0
      };
    } catch {
      return null;
    }
  }

  async completeYouTubeOAuth({ codeOrUrl = '', state = '', channelId = '' } = {}, { fetchImpl = this.fetchImpl } = {}) {
    this._pruneExpiredOAuthFlows();
    const rawInput = String(codeOrUrl || '').trim();
    if (!rawInput) {
      throw new Error('Falta el código OAuth o la URL de retorno de Google.');
    }

    let code = rawInput;
    let parsedState = String(state || '').trim();
    let oauthErr = '';

    if (rawInput.includes('://') || rawInput.includes('?') || rawInput.includes('code=')) {
      const urlText = rawInput.startsWith('http')
        ? rawInput
        : `http://localhost/${rawInput.startsWith('?') ? rawInput : `?${rawInput}`}`;
      try {
        const u = new URL(urlText);
        if (u.searchParams.get('error')) oauthErr = u.searchParams.get('error');
        if (u.searchParams.get('code')) code = u.searchParams.get('code').trim();
        if (!parsedState && u.searchParams.get('state')) parsedState = u.searchParams.get('state').trim();
      } catch {
        const cm = rawInput.match(/[?&]code=([^&]+)/i);
        const sm = rawInput.match(/[?&]state=([^&]+)/i);
        const em = rawInput.match(/[?&]error=([^&]+)/i);
        if (em) oauthErr = decodeURIComponent(em[1]);
        if (cm) code = decodeURIComponent(cm[1]);
        if (!parsedState && sm) parsedState = decodeURIComponent(sm[1]);
      }
    }

    if (oauthErr) {
      throw new Error(`Google rechazó o canceló la autorización: ${oauthErr}`);
    }
    if (!code) {
      throw new Error('No se encontró el parámetro ?code= en la respuesta de Google.');
    }

    let flowKey = parsedState;
    let flow = flowKey ? this._pendingOAuth.get(flowKey) : null;
    const requestedChannel = String(channelId || '').toLowerCase().trim();

    if (!flow && requestedChannel) {
      let latestKey = '';
      let latest = null;
      for (const [k, v] of this._pendingOAuth.entries()) {
        if (v.channelId === requestedChannel && (!latest || v.createdAt > latest.createdAt)) {
          latest = v;
          latestKey = k;
        }
      }
      if (latest) {
        flow = latest;
        flowKey = latestKey;
      }
    }

    if (!flow) {
      throw new Error('La sesión OAuth expiró o no coincide. Pulsa "Conectar con Google" de nuevo.');
    }
    if (requestedChannel && flow.channelId !== requestedChannel) {
      throw new Error(`Este enlace pertenece al canal '${flow.channelId}', no a '${requestedChannel}'.`);
    }

    const body = new URLSearchParams({
      code,
      client_id: flow.clientId,
      client_secret: flow.clientSecret,
      redirect_uri: flow.redirectUri,
      grant_type: 'authorization_code',
      code_verifier: flow.codeVerifier
    });

    const tokenRes = await fetchImpl('https://oauth2.googleapis.com/token', {
      method: 'POST',
      headers: { 'Content-Type': 'application/x-www-form-urlencoded' },
      body: body.toString(),
      signal: AbortSignal.timeout(20000)
    });
    const tokenData = await tokenRes.json().catch(() => ({}));
    if (!tokenRes.ok || tokenData.error || !tokenData.access_token) {
      throw new Error(`Google no entregó el token: ${tokenData.error_description || tokenData.error || `HTTP ${tokenRes.status}`}`);
    }

    const raw = this._readOAuthRaw();
    const cur = raw[flow.channelId] || { channel_name: flow.channelId };
    const refreshToken = String(tokenData.refresh_token || cur.refresh_token || '').trim();
    if (!refreshToken) {
      throw new Error('Google no envió Refresh Token. Vuelve a conectar aceptando todos los permisos en la pantalla de consentimiento.');
    }

    const meta = await this._fetchYouTubeChannelMeta(tokenData.access_token, fetchImpl);
    raw[flow.channelId] = {
      ...cur,
      channel_name: cur.channel_name || flow.channelId,
      client_id: flow.clientId,
      client_secret: flow.clientSecret,
      refresh_token: refreshToken,
      access_token: String(tokenData.access_token),
      oauth_expired: false,
      last_oauth_error: '',
      youtube_channel_id: meta?.id || cur.youtube_channel_id || '',
      youtube_title: meta?.title || cur.youtube_title || '',
      youtube_handle: meta?.handle || cur.youtube_handle || '',
      subscriber_count: meta ? meta.subscribers : (cur.subscriber_count ?? null),
      verified_at: new Date().toISOString()
    };

    this._pendingOAuth.delete(flowKey);
    this._writeOAuthRaw(raw);
    this._pushLog('ok', `Canal YouTube '${flow.channelId}' conectado vía OAuth2 oficial${meta?.title ? ` (${meta.title})` : ''}.`);
    this.emitState();

    return {
      ok: true,
      channelId: flow.channelId,
      youtubeTitle: meta?.title || '',
      youtubeHandle: meta?.handle || '',
      subscriberCount: meta ? meta.subscribers : null,
      channels: this.getOAuthSummary()
    };
  }

  async verifyChannelOAuth(channelId, { fetchImpl = this.fetchImpl } = {}) {
    const cid = String(channelId || '').toLowerCase().trim();
    if (!VALID_CHANNELS.has(cid)) {
      throw new Error('Canal YouTube Kids Shorts inválido.');
    }
    const raw = this._readOAuthRaw();
    const cur = raw[cid];
    if (!cur?.client_id || !cur?.client_secret || !cur?.refresh_token) {
      throw new Error(`El canal '${cid}' aún no tiene credenciales OAuth2 configuradas.`);
    }

    const body = new URLSearchParams({
      client_id: cur.client_id,
      client_secret: cur.client_secret,
      refresh_token: cur.refresh_token,
      grant_type: 'refresh_token'
    });
    const tokenRes = await fetchImpl('https://oauth2.googleapis.com/token', {
      method: 'POST',
      headers: { 'Content-Type': 'application/x-www-form-urlencoded' },
      body: body.toString(),
      signal: AbortSignal.timeout(20000)
    });
    const tokenData = await tokenRes.json().catch(() => ({}));
    if (!tokenRes.ok || tokenData.error || !tokenData.access_token) {
      const errDesc = String(tokenData.error_description || tokenData.error || `HTTP ${tokenRes.status}`);
      if (/invalid_grant|expired|revoked/i.test(errDesc)) {
        raw[cid] = {
          ...cur,
          oauth_expired: true,
          last_oauth_error: 'Token OAuth expirado (Google Testing 7d). Reconecta el canal.'
        };
        this._writeOAuthRaw(raw);
        this.emitState();
      }
      throw new Error(`Token YouTube rechazado (${cid}): ${errDesc}`);
    }

    const meta = await this._fetchYouTubeChannelMeta(tokenData.access_token, fetchImpl);
    raw[cid] = {
      ...cur,
      access_token: String(tokenData.access_token),
      oauth_expired: false,
      last_oauth_error: '',
      youtube_channel_id: meta?.id || cur.youtube_channel_id || '',
      youtube_title: meta?.title || cur.youtube_title || '',
      youtube_handle: meta?.handle || cur.youtube_handle || '',
      subscriber_count: meta ? meta.subscribers : (cur.subscriber_count ?? null),
      verified_at: new Date().toISOString()
    };
    this._writeOAuthRaw(raw);
    this._pushLog('ok', `OAuth2 verificado para '${cid}'${meta?.title ? `: ${meta.title} (${meta.subscribers} subs)` : ''}.`);
    this.emitState();
    return {
      ok: true,
      channelId: cid,
      meta,
      channels: this.getOAuthSummary()
    };
  }

  updateChannelOAuth(channelId, { channelName, clientId, clientSecret, refreshToken, clear = false } = {}) {
    const cid = String(channelId || '').toLowerCase().trim();
    if (!VALID_CHANNELS.has(cid)) {
      throw new Error('Canal YouTube Kids Shorts inválido (usa hades, angel o itskacks).');
    }
    const raw = this._readOAuthRaw();
    const cur = raw[cid] || { channel_name: cid, client_id: '', client_secret: '', refresh_token: '', access_token: '' };
    if (clear) {
      raw[cid] = {
        channel_name: cur.channel_name || cid,
        client_id: '',
        client_secret: '',
        refresh_token: '',
        access_token: ''
      };
    } else {
      if (channelName !== undefined && String(channelName).trim()) {
        cur.channel_name = String(channelName).trim().slice(0, 80);
      }
      if (clientId !== undefined && !String(clientId).includes('****')) {
        cur.client_id = String(clientId).trim();
      } else if (!cur.client_id && raw._google_app?.client_id) {
        cur.client_id = raw._google_app.client_id;
      }
      if (clientSecret !== undefined && String(clientSecret).trim() && !String(clientSecret).includes('****')) {
        cur.client_secret = String(clientSecret).trim();
      } else if (!cur.client_secret && raw._google_app?.client_secret) {
        cur.client_secret = raw._google_app.client_secret;
      }
      if (refreshToken !== undefined && String(refreshToken).trim() && !String(refreshToken).includes('****')) {
        cur.refresh_token = String(refreshToken).trim();
        cur.access_token = '';
        cur.oauth_expired = false;
        cur.last_oauth_error = '';
      }
      raw[cid] = cur;
    }
    this._writeOAuthRaw(raw);
    this._pushLog('info', clear
      ? `Credenciales OAuth de canal '${cid}' limpiadas (modo simulación).`
      : `Credenciales OAuth de canal '${cid}' actualizadas.`);
    this.emitState();
    return this.getOAuthSummary();
  }

  parseHistoryEntries() {
    if (!fs.existsSync(this.historyFile)) return [];
    try {
      const lines = fs.readFileSync(this.historyFile, 'utf-8').trim().split('\n').filter(Boolean);
      return lines.map((line) => {
        const entry = { raw: line };
        const mDate = line.match(/Fecha:\s*([^|]+)/);
        const mAcc = line.match(/Cuenta:\s*([^|]+)/);
        const mTpl = line.match(/Plantilla:\s*([^|]+)/);
        const mChar = line.match(/Personaje:\s*([^|]+)/);
        const mVid = line.match(/Video:\s*([^|]+)/);
        const mVlm = line.match(/(?:VLM|QA):\s*([^|]+)/);
        const mSt = line.match(/Status:\s*([^|]+)/);
        const mTitle = line.match(/T[ií]tulo:\s*(.+)$/);
        if (mDate) entry.date = mDate[1].trim();
        if (mAcc) entry.account = mAcc[1].trim().toLowerCase();
        if (mTpl) entry.template = mTpl[1].trim();
        if (mChar) entry.character = mChar[1].trim();
        if (mVid) entry.video = mVid[1].trim();
        if (mVlm) entry.vlmScore = mVlm[1].trim();
        if (mSt) entry.status = mSt[1].trim();
        if (mTitle) entry.title = mTitle[1].trim();
        return entry;
      });
    } catch {
      return [];
    }
  }

  getNextRotationAccount(historyEntries = null) {
    const entries = historyEntries || this.parseHistoryEntries();
    if (entries.length === 0) return 'hades';
    const lastAcc = entries[entries.length - 1].account;
    const ids = KIDS_SHORTS_CHANNELS.map((c) => c.id);
    const idx = ids.indexOf(lastAcc);
    return ids[(idx + 1) % ids.length];
  }

  resolveVideoPath(filename) {
    const safe = path.basename(String(filename || '').trim());
    if (!safe || !/^[a-zA-Z0-9._-]+\.mp4$/i.test(safe)) return null;
    const abs = path.join(this.outputDir, safe);
    if (!fs.existsSync(abs)) return null;
    return { safe, abs };
  }

  listVideos(limit = 40) {
    if (!fs.existsSync(this.outputDir)) return [];
    const historyMap = new Map();
    for (const h of this.parseHistoryEntries()) {
      if (h.video) historyMap.set(h.video, h);
    }
    try {
      const files = fs.readdirSync(this.outputDir)
        .filter((f) => f.endsWith('.mp4'))
        .map((f) => {
          const abs = path.join(this.outputDir, f);
          const stat = fs.statSync(abs);
          const hist = historyMap.get(f) || {};
          let meta = {};
          const metaPath = `${abs}.meta.json`;
          if (fs.existsSync(metaPath)) {
            try { meta = JSON.parse(fs.readFileSync(metaPath, 'utf-8')); } catch {}
          }
          const fnMatch = f.match(/^short_([a-z_]+)_(hades|angel|itskacks)_(\d+)\.mp4$/i);
          const template = meta.template || hist.template || (fnMatch ? fnMatch[1] : '');
          const account = (meta.account || hist.account || (fnMatch ? fnMatch[2] : '')).toLowerCase();
          const thumbAbs = `${abs}.thumb.jpg`;
          const thumbUrl = fs.existsSync(thumbAbs) ? `/kids-shorts-videos/${encodeURIComponent(`${f}.thumb.jpg`)}` : '';
          return {
            filename: f,
            url: `/kids-shorts-videos/${encodeURIComponent(f)}`,
            thumbUrl,
            sizeBytes: stat.size,
            sizeMb: Number((stat.size / 1024 / 1024).toFixed(2)),
            createdAt: stat.mtime.toISOString(),
            account,
            template,
            character: meta.character || hist.character || '',
            game: meta.game || '',
            title: meta.title || hist.title || `${template || 'Short'} (${account || 'yt'})`,
            description: meta.description || '',
            hookText: meta.hook_text || '',
            revealText: meta.reveal_text || '',
            aiUsed: Boolean(meta.ai_used),
            vlmScore: meta.vlm_score ? `${meta.vlm_score}/10` : (hist.vlmScore || ''),
            qaNote: meta.qa_audit?.observacion || '',
            status: meta.upload_status || hist.status || 'rendered',
            youtubeVideoId: meta.youtube_video_id || ''
          };
        })
        .sort((a, b) => Date.parse(b.createdAt) - Date.parse(a.createdAt));
      return files.slice(0, limit);
    } catch {
      return [];
    }
  }

  deleteVideo(filename) {
    const resolved = this.resolveVideoPath(filename);
    if (!resolved) throw new Error('Video no encontrado.');
    fs.unlinkSync(resolved.abs);
    const metaPath = `${resolved.abs}.meta.json`;
    if (fs.existsSync(metaPath)) {
      try { fs.unlinkSync(metaPath); } catch {}
    }
    const thumbPath = `${resolved.abs}.thumb.jpg`;
    if (fs.existsSync(thumbPath)) {
      try { fs.unlinkSync(thumbPath); } catch {}
    }
    this._pushLog('info', `Video eliminado: ${resolved.safe}`);
    this.emitState();
    return { deleted: resolved.safe };
  }

  cleanupDisk() {
    try {
      if (fs.existsSync(this.tempDir)) {
        const now = Date.now();
        for (const f of fs.readdirSync(this.tempDir)) {
          const full = path.join(this.tempDir, f);
          try {
            const st = fs.statSync(full);
            if (!st.isFile()) continue;
            if (!this.isProducing || now - st.mtimeMs > 15 * 60 * 1000) {
              fs.unlinkSync(full);
            }
          } catch {}
        }
      }
      if (fs.existsSync(this.outputDir)) {
        const now = Date.now();
        for (const f of fs.readdirSync(this.outputDir)) {
          if (!f.endsWith('.mp4.part')) continue;
          const full = path.join(this.outputDir, f);
          try {
            const st = fs.statSync(full);
            if (st.isFile() && (now - st.mtimeMs) > 15 * 60 * 1000) {
              fs.unlinkSync(full);
            }
          } catch {}
        }
        const cap = Math.max(5, Number(this.settings.maxOutputVideos) || 35);
        const mp4s = fs.readdirSync(this.outputDir)
          .filter((f) => f.endsWith('.mp4'))
          .map((f) => {
            const full = path.join(this.outputDir, f);
            return { f, full, mtime: fs.statSync(full).mtimeMs };
          })
          .sort((a, b) => b.mtime - a.mtime);
        if (mp4s.length > cap) {
          for (const old of mp4s.slice(cap)) {
            try { fs.unlinkSync(old.full); } catch {}
            const mp = `${old.full}.meta.json`;
            if (fs.existsSync(mp)) {
              try { fs.unlinkSync(mp); } catch {}
            }
            const tp = `${old.full}.thumb.jpg`;
            if (fs.existsSync(tp)) {
              try { fs.unlinkSync(tp); } catch {}
            }
          }
        }
      }
    } catch {}
  }

  _pushLog(level, message) {
    const item = {
      ts: new Date().toISOString(),
      level,
      message: String(message || '').slice(0, 320)
    };
    this.logs.unshift(item);
    if (this.logs.length > 80) this.logs.length = 80;
    this.emit('kids_shorts_log', item);
  }

  _runSingleProduction({ account, template = '', character = '', noUpload = false }) {
    return new Promise((resolve, reject) => {
      const safeAcc = VALID_CHANNELS.has(String(account || '').toLowerCase())
        ? String(account).toLowerCase()
        : 'hades';
      const args = [
        path.join(this.scriptsDir, 'ai_viral_director.py'),
        '--account', safeAcc
      ];
      if (template && VALID_TEMPLATES.has(template)) {
        args.push('--template', template);
      }
      const validCharIds = new Set(this.getAllCharacters().map((c) => c.id));
      if (character && validCharIds.has(character)) {
        args.push('--character', character);
      }
      if (noUpload) {
        args.push('--no-upload');
      }

      this.currentJob = {
        account: safeAcc,
        template: template || 'auto',
        character: character || 'auto',
        noUpload: Boolean(noUpload),
        startedAt: new Date().toISOString()
      };
      this._pushLog('info', `Produciendo Short para '${safeAcc}' (plantilla=${template || 'auto'}, personaje=${character || 'auto'}${noUpload ? ', solo local' : ''})...`);
      this.emitState();

      const envTimeout = Number(process.env.P9X_SHORTS_TIMEOUT_MS);
      const timeoutMs = Number.isFinite(envTimeout) && envTimeout >= 60_000
        ? Math.min(1_800_000, Math.floor(envTimeout))
        : 600_000;

      const managedPgroup = process.env.P9X_MANAGED_PGROUP === '1';
      const child = spawn('/usr/bin/python3', args, {
        cwd: this.baseDir,
        detached: !managedPgroup,
        env: {
          ...process.env,
          PYTHONPATH: this.scriptsDir,
          PYTHONUNBUFFERED: '1'
        }
      });
      this.activeChild = child;

      const terminateChildTree = (signal) => {
        if (!child || !child.pid) return;
        if (!managedPgroup) {
          try {
            process.kill(-child.pid, signal);
            return;
          } catch {}
        }
        try { child.kill(signal); } catch {}
      };

      let stdoutBuf = '';
      let stderrBuf = '';
      let timedOut = false;
      const killTimer = setTimeout(() => {
        timedOut = true;
        this._pushLog('error', `Timeout de producción (${Math.round(timeoutMs / 1000)}s) alcanzado; deteniendo motor Kids Shorts.`);
        terminateChildTree('SIGTERM');
        const hardKill = setTimeout(() => {
          if (child.exitCode === null && child.signalCode === null) {
            terminateChildTree('SIGKILL');
          }
        }, 5000);
        if (typeof hardKill.unref === 'function') hardKill.unref();
      }, timeoutMs);
      killTimer.unref();

      const inferLogLevel = (line, fallbackLvl) => {
        if (/\b(?:ERROR|CRITICAL|Traceback|KeyError|RuntimeError|ValueError|Exception)\b/i.test(line)) {
          return 'error';
        }
        if (/\bWARNING\b|⚠️/i.test(line)) {
          return 'warn';
        }
        return fallbackLvl;
      };

      const forwardLines = (chunk, lvl) => {
        const lines = String(chunk || '').split(/\r?\n/).map((l) => l.trim()).filter(Boolean);
        for (const line of lines) {
          if (line.startsWith('{') || line.startsWith('}') || line.startsWith('"')) continue;
          this._pushLog(inferLogLevel(line, lvl), line);
        }
      };

      child.stdout.on('data', (d) => {
        const s = d.toString();
        stdoutBuf += s;
        if (stdoutBuf.length > 400_000) stdoutBuf = stdoutBuf.slice(-200_000);
        forwardLines(s, 'info');
      });

      child.stderr.on('data', (d) => {
        const s = d.toString();
        stderrBuf += s;
        if (stderrBuf.length > 200_000) stderrBuf = stderrBuf.slice(-100_000);
        forwardLines(s, 'info');
      });

      child.on('error', (err) => {
        clearTimeout(killTimer);
        this.activeChild = null;
        reject(err);
      });

      child.on('close', (code, signal) => {
        clearTimeout(killTimer);
        this.activeChild = null;
        if (code !== 0) {
          const tail = (stderrBuf || stdoutBuf).trim().split('\n').slice(-4).join(' | ');
          const reason = timedOut
            ? `timeout ${Math.round(timeoutMs / 1000)}s`
            : (signal ? `signal ${signal}` : `exit ${code}`);
          return reject(new Error(`Error en motor Kids Shorts (${reason}): ${tail.slice(0, 260)}`));
        }
        let parsed = null;
        const idx = stdoutBuf.lastIndexOf('Resultado:');
        if (idx !== -1) {
          try {
            parsed = JSON.parse(stdoutBuf.slice(idx + 'Resultado:'.length).trim());
          } catch {}
        }
        resolve(parsed || { status: 'success', account: safeAcc });
      });
    });
  }

  startProduction({ account = 'rotate', template = '', character = '', noUpload = null } = {}) {
    if (!this.available) {
      throw new Error(`Motor Kids Shorts no encontrado en ${this.baseDir}`);
    }
    if (this.isProducing) {
      throw new Error('Ya hay una producción de Kids Shorts en curso. Espera a que termine.');
    }

    const skipUpload = noUpload !== null ? Boolean(noUpload) : !this.settings.autoUpload;
    const reqAcc = String(account || 'rotate').toLowerCase().trim();
    const queue = reqAcc === 'all'
      ? KIDS_SHORTS_CHANNELS.map((c) => c.id)
      : [reqAcc === 'rotate' ? this.getNextRotationAccount() : reqAcc];

    this.isProducing = true;
    this.cleanupDisk();
    this.emitState();

    // Ejecución asíncrona en background para no bloquear HTTP
    (async () => {
      const results = [];
      try {
        for (const acc of queue) {
          if (this._isDestroyed) break;
          const res = await this._runSingleProduction({
            account: acc,
            template,
            character,
            noUpload: skipUpload
          });
          results.push(res);
          this.lastResult = {
            ...res,
            finishedAt: new Date().toISOString()
          };
          this.cleanupDisk();
          this.emitState();
        }
        this._pushLog('ok', `Producción finalizada (${results.length} Short${results.length === 1 ? '' : 's'}).`);
      } catch (err) {
        this.lastResult = {
          status: 'error',
          error: err.message,
          finishedAt: new Date().toISOString()
        };
        this._pushLog('error', err.message);
      } finally {
        this.isProducing = false;
        this.currentJob = null;
        this.cleanupDisk();
        this.emitState();
        // Drenar siguiente slot programado si coincidieron varios en el mismo minuto
        if (!this._isDestroyed && Array.isArray(this._pendingSlots) && this._pendingSlots.length > 0) {
          const nextSlot = this._pendingSlots.shift();
          setTimeout(() => {
            if (this._isDestroyed || this.isProducing || !nextSlot) return;
            try {
              this.startProduction({
                account: nextSlot.account,
                template: nextSlot.template || '',
                noUpload: !this.settings.autoUpload
              });
            } catch {}
          }, 1500).unref?.();
        }
      }
    })();

    return {
      accepted: true,
      queue,
      template: template || 'auto',
      character: character || 'auto',
      noUpload: skipUpload
    };
  }

  async uploadVideo(filename, { account = 'hades', title = '', description = '', tags = '', pinnedComment = '', privacy = 'public' } = {}) {
    const resolved = this.resolveVideoPath(filename);
    if (!resolved) throw new Error('Archivo MP4 no encontrado en output/.');
    const metaPath = `${resolved.abs}.meta.json`;
    const result = await this.uploadExternalMp4ToYouTube(resolved.abs, {
      account,
      title,
      description,
      tags,
      pinnedComment,
      privacy,
      metaFile: fs.existsSync(metaPath) ? metaPath : ''
    });

    // Actualizar sidecar .meta.json con el resultado
    const safeAcc = VALID_CHANNELS.has(String(account || '').toLowerCase())
      ? String(account).toLowerCase()
      : 'hades';
    try {
      const curMeta = fs.existsSync(metaPath) ? JSON.parse(fs.readFileSync(metaPath, 'utf-8')) : {};
      if (title && String(title).trim()) curMeta.title = String(title).trim().slice(0, 100);
      if (description && String(description).trim()) curMeta.description = String(description).trim().slice(0, 4000);
      curMeta.upload_status = result?.status || curMeta.upload_status || 'error';
      curMeta.youtube_video_id = result?.video_id || curMeta.youtube_video_id || '';
      curMeta.uploaded_channel = safeAcc;
      curMeta.uploaded_at = new Date().toISOString();
      atomicWriteFileSync(metaPath, JSON.stringify(curMeta, null, 2));
    } catch {}

    this.emitState();
    return result;
  }

  async uploadExternalMp4ToYouTube(videoPath, {
    account = 'hades',
    title = '',
    description = '',
    tags = '',
    pinnedComment = '',
    privacy = 'public',
    metaFile = ''
  } = {}) {
    if (!videoPath || !fs.existsSync(videoPath)) {
      throw new Error('Archivo MP4 de video no encontrado.');
    }
    const safeAcc = VALID_CHANNELS.has(String(account || '').toLowerCase())
      ? String(account).toLowerCase()
      : 'hades';
    const args = [
      path.join(this.scriptsDir, 'youtube_publisher.py'),
      '--video', videoPath,
      '--account', safeAcc,
      '--privacy', ['public', 'unlisted', 'private'].includes(privacy) ? privacy : 'public'
    ];
    if (title) args.push('--title', String(title).slice(0, 100));
    if (description) args.push('--description', String(description).slice(0, 4000));
    if (tags) args.push('--tags', Array.isArray(tags) ? tags.join(',') : String(tags));
    if (pinnedComment) args.push('--pinned-comment', String(pinnedComment).slice(0, 500));
    if (metaFile) args.push('--meta-file', metaFile);

    this._pushLog('info', `Subiendo MP4 a YouTube (${safeAcc}): ${path.basename(videoPath)}...`);
    let stdout = '';
    let stderr = '';
    try {
      const res = await execFileAsync('/usr/bin/python3', args, {
        cwd: this.baseDir,
        timeout: 240000,
        maxBuffer: 4 * 1024 * 1024,
        env: { ...process.env, PYTHONPATH: this.scriptsDir }
      });
      stdout = res.stdout || '';
      stderr = res.stderr || '';
    } catch (execErr) {
      stdout = execErr?.stdout || '';
      stderr = execErr?.stderr || '';
      if (!`${stdout}\n${stderr}`.includes('PUBLISH_RESULT:')) {
        throw execErr;
      }
    }
    const combined = `${stdout}\n${stderr}`;
    const idx = combined.lastIndexOf('PUBLISH_RESULT:');
    if (idx !== -1) {
      const jsonLine = combined.slice(idx + 'PUBLISH_RESULT:'.length).trim().split('\n')[0];
      let parsed;
      try {
        parsed = JSON.parse(jsonLine);
      } catch {
        throw new Error(`JSON inválido en PUBLISH_RESULT: ${jsonLine.slice(0, 180)}`);
      }
      this._pushLog(
        parsed.status === 'success' ? 'ok' : (parsed.status === 'simulated' ? 'warn' : 'error'),
        parsed.status === 'success'
          ? `Publicado en YouTube (${safeAcc}${parsed.engine === 'zendriver' ? ' vía Zendriver' : ''}) → Video ID: ${parsed.video_id}`
          : (parsed.status === 'simulated'
            ? `Simulación en '${safeAcc}': configura OAuth2 o cookies Zendriver en Kids Shorts para subir real.`
            : `Error YouTube (${safeAcc}): ${parsed.error || 'Fallo desconocido'}`)
      );
      return parsed;
    }
    throw new Error('Respuesta inesperada de youtube_publisher.py');
  }

  getAllCharacters() {
    const out = KIDS_SHORTS_CHARACTERS.map((c) => ({ ...c }));
    const seen = new Set(out.map((c) => c.id));
    try {
      if (fs.existsSync(this.dynamicCharsFile)) {
        const dyn = JSON.parse(fs.readFileSync(this.dynamicCharsFile, 'utf-8'));
        if (dyn && typeof dyn === 'object') {
          for (const [id, meta] of Object.entries(dyn)) {
            if (!id || seen.has(id) || !meta || typeof meta !== 'object') continue;
            seen.add(id);
            out.push({
              id,
              label: `${meta.name || id} (${meta.game || 'Gaming'})`,
              group: meta.channel || 'hades',
              dynamic: true
            });
          }
        }
      }
    } catch {}
    return out;
  }

  getTrendingCharactersSnapshot() {
    let data = null;
    try {
      if (fs.existsSync(this.trendingFile)) {
        data = JSON.parse(fs.readFileSync(this.trendingFile, 'utf-8'));
      }
    } catch {}
    if (!data || !Array.isArray(data.characters)) {
      return {
        available: false,
        isSyncing: this._isSyncingTrends,
        updatedAt: '',
        updatedAtEpoch: 0,
        nextWeeklyUpdateEpoch: 0,
        scrapedVideosCount: 0,
        installedCount: this.getAllCharacters().length,
        totalCatalogCount: this.getAllCharacters().length,
        characters: []
      };
    }
    return {
      available: true,
      isSyncing: this._isSyncingTrends,
      updatedAt: data.updatedAt || '',
      updatedAtEpoch: Number(data.updatedAtEpoch || 0),
      nextWeeklyUpdateEpoch: Number(data.nextWeeklyUpdateEpoch || 0),
      scrapedVideosCount: Number(data.scrapedVideosCount || 0),
      installedCount: Number(data.installedCount || 0),
      totalCatalogCount: Number(data.totalCatalogCount || data.characters.length),
      characters: data.characters
    };
  }

  async runTrendingSync({ downloadTop = 3 } = {}) {
    if (this._isSyncingTrends) {
      throw new Error('Ya hay una sincronización de personajes virales en curso.');
    }
    const scriptPath = path.join(this.scriptsDir, 'trending_characters.py');
    if (!fs.existsSync(scriptPath)) {
      throw new Error('Script trending_characters.py no encontrado.');
    }
    this._isSyncingTrends = true;
    this._pushLog('info', `Analizando tendencias semanales de personajes en YouTube (descargar top ${downloadTop})...`);
    this.emitState();
    try {
      const topN = Math.max(0, Math.min(8, Number(downloadTop) || 0));
      const { stdout } = await execFileAsync('/usr/bin/python3', [scriptPath, '--weekly-sync', '--download-top', String(topN)], {
        cwd: this.baseDir,
        timeout: 240000,
        maxBuffer: 4 * 1024 * 1024,
        env: { ...process.env, PYTHONPATH: this.scriptsDir }
      });
      const lastLine = String(stdout || '').trim().split('\n').filter(Boolean).pop() || '{}';
      let parsed;
      try {
        parsed = JSON.parse(lastLine);
      } catch {
        throw new Error(`Respuesta inválida de trending_characters.py: ${lastLine.slice(0, 180)}`);
      }
      const dlOk = (parsed.downloaded || []).filter((d) => d && d.ok).length;
      this._pushLog(
        'ok',
        `Radar YouTube actualizado: ${parsed.scrapedVideosCount || 0} Shorts analizados, ${parsed.installedCount || 0} personajes listos${dlOk ? ` (+${dlOk} nuevos descargados)` : ''}.`
      );
      return parsed;
    } finally {
      this._isSyncingTrends = false;
      this.emitState();
    }
  }

  async downloadCharacter({ id = '', url = '', name = '', game = '', channel = 'hades', role = 'hero', force = false } = {}) {
    const cleanId = String(id || '').toLowerCase().trim().replace(/[^a-z0-9_]/g, '_');
    if (!cleanId) throw new Error('Indica el ID del personaje a descargar.');
    const scriptPath = path.join(this.scriptsDir, 'trending_characters.py');
    if (!fs.existsSync(scriptPath)) throw new Error('Script trending_characters.py no encontrado.');

    const args = [scriptPath, '--download', cleanId];
    if (url) args.push('--url', String(url).trim());
    if (name) args.push('--name', String(name).trim());
    if (game) args.push('--game', String(game).trim());
    if (VALID_CHANNELS.has(String(channel || '').toLowerCase())) {
      args.push('--channel', String(channel).toLowerCase());
    }
    if (role === 'monster' || role === 'hero') args.push('--role', role);
    if (force) args.push('--force');

    this._pushLog('info', `Descargando sprite PNG transparente para '${cleanId}'...`);
    const { stdout } = await execFileAsync('/usr/bin/python3', args, {
      cwd: this.baseDir,
      timeout: 90000,
      maxBuffer: 2 * 1024 * 1024,
      env: { ...process.env, PYTHONPATH: this.scriptsDir }
    });
    const lastLine = String(stdout || '').trim().split('\n').filter(Boolean).pop() || '{}';
    let parsed;
    try {
      parsed = JSON.parse(lastLine);
    } catch {
      throw new Error(`Respuesta inválida al descargar personaje: ${lastLine.slice(0, 180)}`);
    }
    if (!parsed.ok) {
      throw new Error(parsed.error || `No se pudo descargar '${cleanId}'.`);
    }

    // Actualizar flag installed=true en trending_characters.json si existe
    try {
      if (fs.existsSync(this.trendingFile)) {
        const tr = JSON.parse(fs.readFileSync(this.trendingFile, 'utf-8'));
        if (Array.isArray(tr.characters)) {
          let changed = false;
          for (const c of tr.characters) {
            if (c.id === cleanId && !c.installed) {
              c.installed = true;
              changed = true;
            }
          }
          if (changed) {
            tr.installedCount = tr.characters.filter((c) => c.installed).length;
            atomicWriteFileSync(this.trendingFile, JSON.stringify(tr, null, 2));
          }
        }
      }
    } catch {}

    this._pushLog('ok', `Personaje '${parsed.name || cleanId}' descargado y listo en el motor de Shorts.`);
    this.emitState();
    return parsed;
  }

  _checkWeeklyTrendingAutoSync() {
    if (this._isDestroyed || !this.available || this._isSyncingTrends || this.isProducing) return;
    const snap = this.getTrendingCharactersSnapshot();
    const nowSec = Date.now() / 1000;
    const isDue = !snap.updatedAtEpoch || (nowSec - snap.updatedAtEpoch) >= (7 * 86400);
    if (!isDue) return;
    this.runTrendingSync({ downloadTop: 3 }).catch((err) => {
      this._pushLog('warn', `Auto-sync semanal de personajes YouTube falló: ${err.message}`);
    });
  }

  _effectiveSlotTimeForDate(slot, slotIndex, dateKey) {
    const [hh, mm] = String(slot.time || '12:00').split(':').map(Number);
    const baseMin = (hh * 60) + mm;
    const jitter = Math.max(0, Math.min(30, Number(this.settings.jitterMin) || 0));
    if (jitter <= 0) {
      return `${String(hh).padStart(2, '0')}:${String(mm).padStart(2, '0')}`;
    }
    // Hash determinístico por día + slot + cuenta para jitter humano estable (evita minutos exactos :00/:15/:30/:45)
    const seed = `${dateKey}|${slotIndex}|${slot.account}|${slot.time}`;
    let h = 2166136261;
    for (let i = 0; i < seed.length; i++) {
      h ^= seed.charCodeAt(i);
      h = Math.imul(h, 16777619);
    }
    const span = (jitter * 2) + 1;
    let offset = (Math.abs(h) % span) - jitter;
    let targetMin = Math.max(5, Math.min(23 * 60 + 54, baseMin + offset));
    if (targetMin % 15 === 0) {
      targetMin = Math.min(23 * 60 + 54, targetMin + ((Math.abs(h >> 3) % 2 === 0) ? 2 : -2));
    }
    const th = Math.floor(targetMin / 60);
    const tm = targetMin % 60;
    return `${String(th).padStart(2, '0')}:${String(tm).padStart(2, '0')}`;
  }

  _schedulerTick() {
    if (this._isDestroyed || !this.available || !this.settings.enabled || this.isProducing) return;
    this._checkWeeklyTrendingAutoSync();
    const now = new Date();
    const dateKey = localDateKey(now);
    const hhmm = localHHMM(now);
    if (this._triggeredSlotsDate !== dateKey) {
      this._triggeredSlotsDate = dateKey;
      this._triggeredSlotsToday = new Set();
    }

    const minGapMs = Math.max(0, Number(this.settings.minGlobalGapMin) || 0) * 60 * 1000;
    if (minGapMs > 0 && this._lastScheduledRunMs > 0 && (Date.now() - this._lastScheduledRunMs) < minGapMs) {
      return;
    }

    const schedule = this.settings.schedule || [];
    const matches = [];
    for (let i = 0; i < schedule.length; i++) {
      const s = schedule[i];
      if (s.enabled === false) continue;
      const slotKey = `${dateKey}_${i}_${s.account}`;
      if (this._triggeredSlotsToday.has(slotKey)) continue;
      const effectiveTime = this._effectiveSlotTimeForDate(s, i, dateKey);
      if (effectiveTime === hhmm) {
        matches.push({ slot: s, slotKey, effectiveTime });
      }
    }
    if (!matches.length) return;

    const chosen = matches[0];
    this._triggeredSlotsToday.add(chosen.slotKey);
    this._lastTriggeredKey = `${dateKey}_${hhmm}`;
    this._lastScheduledRunMs = Date.now();
    this._pushLog('info', `Horario humano activado (${hhmm} AST, base ${chosen.slot.time}) → canal '${chosen.slot.account}'.`);
    try {
      this.startProduction({
        account: chosen.slot.account,
        template: chosen.slot.template || '',
        noUpload: !this.settings.autoUpload
      });
    } catch (err) {
      this._pushLog('error', `Error en disparo programado: ${err.message}`);
    }
  }

  getStateSnapshot() {
    const history = this.parseHistoryEntries();
    const accountStats = { hades: 0, angel: 0, itskacks: 0 };
    const templateStats = {};
    const todayPrefix = localDateKey();
    let producedToday = 0;

    for (const e of history) {
      if (e.account && accountStats[e.account] !== undefined) accountStats[e.account] += 1;
      if (e.template) templateStats[e.template] = (templateStats[e.template] || 0) + 1;
      if (e.date && e.date.startsWith(todayPrefix)) producedToday += 1;
    }

    const videos = this.listVideos(40);
    const oauthChannels = this.getOAuthSummary();
    const pendingUploadCount = videos.filter((v) =>
      ['simulated', 'oauth_expired', 'local_only', 'quota_exceeded'].includes(String(v.status || '').toLowerCase()) ||
      String(v.youtubeVideoId || '').startsWith('simulated') ||
      String(v.youtubeVideoId || '').startsWith('oauth_expired')
    ).length;
    const oauthExpiredCount = oauthChannels.filter((c) => c.oauthExpired).length;
    const quotaBlockedCount = oauthChannels.filter((c) => c.quotaBlocked).length;
    let structuredHistoryCount = history.length;
    try {
      const shPath = path.join(this.dataDir, 'production_history.json');
      if (fs.existsSync(shPath)) {
        const sh = JSON.parse(fs.readFileSync(shPath, 'utf-8'));
        if (Array.isArray(sh)) structuredHistoryCount = sh.length;
      }
    } catch {}

    const nowHHMM = localHHMM();
    const enrichedSchedule = (this.settings.schedule || []).map((s, idx) => ({
      ...s,
      effectiveTime: this._effectiveSlotTimeForDate(s, idx, todayPrefix)
    }));
    const enabledSlots = enrichedSchedule
      .filter((s) => s.enabled !== false)
      .sort((a, b) => String(a.effectiveTime || a.time).localeCompare(String(b.effectiveTime || b.time)));
    const nextSlotToday = enabledSlots.find((s) => String(s.effectiveTime || s.time) > nowHHMM) || enabledSlots[0] || null;

    return {
      available: this.available,
      baseDir: this.baseDir,
      isProducing: this.isProducing,
      currentJob: this.currentJob,
      lastResult: this.lastResult,
      settings: {
        ...this.settings,
        schedule: enrichedSchedule
      },
      nextSlotInfo: nextSlotToday
        ? {
            time: nextSlotToday.time,
            effectiveTime: nextSlotToday.effectiveTime,
            account: nextSlotToday.account,
            tomorrow: String(nextSlotToday.effectiveTime || nextSlotToday.time) <= nowHHMM
          }
        : null,
      antiBot: {
        jitterMin: Number(this.settings.jitterMin) || 0,
        minGlobalGapMin: Number(this.settings.minGlobalGapMin) || 0,
        thumbnailsDisabled: true,
        delayedCommentSec: '45-135',
        structuredHistoryCount,
        structuredHistoryMax: 600,
        quotaBlockedCount
      },
      nextRotationAccount: this.getNextRotationAccount(history),
      totalProduced: history.length,
      producedToday,
      pendingUploadCount,
      oauthExpiredCount,
      quotaBlockedCount,
      accountStats,
      templateStats,
      googleApp: this.getGoogleAppSummary(),
      channels: oauthChannels,
      templates: KIDS_SHORTS_TEMPLATES,
      characters: this.getAllCharacters(),
      trendingCharacters: this.getTrendingCharactersSnapshot(),
      videos,
      recentHistory: history.slice(-20).reverse(),
      logs: this.logs.slice(0, 40)
    };
  }

  async uploadPendingSimulated({ maxCount = 6 } = {}) {
    const videos = this.listVideos(40);
    const channelMap = new Map(this.getOAuthSummary().map((c) => [c.id, c]));
    const allPending = videos.filter((v) =>
      ['simulated', 'oauth_expired', 'local_only', 'quota_exceeded'].includes(String(v.status || '').toLowerCase()) ||
      String(v.youtubeVideoId || '').startsWith('simulated') ||
      String(v.youtubeVideoId || '').startsWith('oauth_expired')
    );

    if (!allPending.length) {
      return { ok: true, uploaded: 0, failed: 0, skipped: 0, items: [], message: 'No hay Shorts pendientes por subir.' };
    }

    const ready = [];
    const skippedItems = [];
    for (const v of allPending) {
      const acc = String(v.account || 'hades').toLowerCase();
      const ch = channelMap.get(acc);
      if (ch && !ch.canUpload) {
        skippedItems.push({
          filename: v.filename,
          account: acc,
          status: 'skipped_auth',
          error: ch.oauthExpired
            ? `Canal '${acc}' con OAuth expirado y sin cookies Zendriver.`
            : `Canal '${acc}' sin OAuth ni cookies Zendriver.`
        });
      } else {
        ready.push(v);
      }
    }

    const batch = ready.slice(0, Math.max(1, Math.min(12, Number(maxCount) || 6)));
    const items = [...skippedItems];
    let uploaded = 0;
    let failed = 0;
    for (const v of batch) {
      try {
        const res = await this.uploadVideo(v.filename, {
          account: v.account || 'hades',
          title: v.title || ''
        });
        const isOk = res?.status === 'success';
        if (isOk) uploaded += 1;
        else failed += 1;
        items.push({ filename: v.filename, account: v.account, status: res?.status || 'error', videoId: res?.video_id || '', error: res?.error || '' });
      } catch (err) {
        failed += 1;
        items.push({ filename: v.filename, account: v.account, status: 'error', error: err.message });
      }
    }
    this.emitState();
    return {
      ok: uploaded > 0 || (failed === 0 && skippedItems.length === 0),
      uploaded,
      failed,
      skipped: skippedItems.length,
      items
    };
  }

  emitState() {
    if (!this._isDestroyed) {
      this.emit('kids_shorts_state', this.getStateSnapshot());
    }
  }

  destroy() {
    this._isDestroyed = true;
    this._pendingOAuth.clear();
    if (this._schedTimer) {
      clearInterval(this._schedTimer);
      this._schedTimer = null;
    }
    if (this.activeChild) {
      const pid = this.activeChild.pid;
      try {
        if (pid) process.kill(-pid, 'SIGTERM');
        else this.activeChild.kill('SIGTERM');
      } catch {
        try { this.activeChild.kill('SIGTERM'); } catch {}
      }
      this.activeChild = null;
    }
    this.removeAllListeners();
  }
}
