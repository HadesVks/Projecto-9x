import crypto from 'crypto';
import fs from 'fs';
import path from 'path';
import { fileURLToPath } from 'url';
import './public/cookie_parser.js';
import { atomicWriteFileSync, cleanHandle } from './utils.js';

const { parseTikTokCookiesInput, summarizeCookiesMeta } = globalThis.TikTokCookieParser;

const __filename = fileURLToPath(import.meta.url);
const __dirname = path.dirname(__filename);

const CONFIG_PATH = path.join(__dirname, 'config.json');
const ACCOUNTS_DIR = path.join(__dirname, 'tiktok', 'accounts');
const LEGACY_COOKIES = path.join(__dirname, 'tiktok', 'cookies', 'tiktok_cookies.json');

const DEFAULT_PRESETS = {
  tiktok: { name: 'TikTok Live', rtmpServer: 'rtmp://push-rtmp-l9.tiktokcdn.com/stage/' },
  kick: { name: 'Kick', rtmpServer: 'rtmps://fa723794b6f2.global-contribute.live-video.net:443/app/' },
  youtube: { name: 'YouTube Live', rtmpServer: 'rtmp://a.rtmp.youtube.com/live2/' },
  twitch: { name: 'Twitch', rtmpServer: 'rtmp://live.twitch.tv/app/' },
  facebook: { name: 'Facebook Live', rtmpServer: 'rtmps://live-api-s.facebook.com:443/rtmp/' },
  custom: { name: 'Personalizado (RTMP/RTMPS)', rtmpServer: '' }
};

const DEFAULT_DONATION = {
  enabled: true,
  text: 'Apoya el directo ★ Donaciones: paypal.me/tuusuario | ¡Dale Tap Tap y Síguenos!',
  position: 'bottom',       // 'bottom' | 'center_bottom' | 'top'
  displayMode: 'periodic',  // 'always' | 'periodic'
  style: 'dark',            // 'dark' | 'tiktok' | 'gold' | 'alert'
  intervalSec: 180,
  durationSec: 25,
  rotateSec: 25
};

export const DEFAULT_GROWTH_FUNNEL = {
  enabled: false,
  template: '🎮 ¡Únete a @{handle}! Nuevos clips gaming todos los días ({current}/{goal})',
  includeExistingDonation: true,
  celebrateFollows: true,
  autoRotateSec: 20,
  lastSyncedAt: null
};

export const DEFAULT_GROWTH_AUTOPILOT = {
  enabled: false,
  sourceMode: 'cdrama_narrated', // 'cdrama_narrated' | 'epic_moments' | 'tiktok_stories' | 'original_v5' | 'hybrid' | 'youtube_clips'
  suspenseLevel: 'high',         // 'normal' | 'high' | 'extreme'
  renderEngine: 'hybrid_remotion', // 'hybrid_remotion' | 'ffmpeg_fast'
  topics: [],
  sourceChannels: [],
  excludeKeywords: [],
  minViews: 25000,
  manualQueue: [],
  videosPerDay: 2,
  minIntervalMin: 240,
  jitterMin: 15,
  activeHoursStart: 8,
  activeHoursEnd: 23,
  activeDays: [0, 1, 2, 3, 4, 5, 6],
  pauseWhileLive: true,
  clipDurationSec: 22,
  shortOnly: false,
  mode: 'vertical_blur',
  quality: '1080p30',
  style: 'tiktok',
  burnHook: true,
  hookDurationSec: 5,
  burnBadge: false,
  progressBar: true,
  antiDuplicate: true,
  mirror: false,
  loudnorm: true,
  aiLanguage: 'es',
  aiTone: 'viral',
  visibility: 'public',
  allowComments: true,
  allowDuet: true,
  allowStitch: true,
  autoUpload: true,
  reviewOnly: false,
  preventCrossAccountDupes: true,
  pauseOnGoal: true,
  autoPauseOnFypBlock: true,
  deleteAfterUpload: false,
  useVpn: true,
  cooldownUntil: null,
  autoDubEs: true,
  dubVoice: 'qwen3:ryan',
  enableSfx: true,
  burnSubtitles: true,
  dynamicZoom: true,
  customHashtags: '',
  customBadge: '',
  pollIntervalMin: 15,
  status: 'idle',
  lastRunAt: null,
  lastUploadAt: null,
  nextRunAt: null,
  uploadsToday: 0,
  uploadsTodayDate: '',
  consecutiveErrors: 0,
  lastError: '',
  usedSourceIds: []
};

export const DEFAULT_TTS_CONFIG = {
  enabled: false,
  voice: 'qwen3:ryan',
  rate: '+4%',
  volumePct: 90,
  duckMusicPct: 35,
  speakGifts: true,
  minGiftCoins: 1,
  speakFollows: true,
  speakChatCommand: '!di',
  speakAllChat: false,
  aiCoHostEnabled: false,
  aiPersona: 'Animador gamer latino energético, breve y divertido en directo de TikTok',
  cooldownSec: 5,
  maxQueue: 8,
  blockedWords: [],
  giftTemplate: 'Gracias {user} por enviar {gift}!',
  followTemplate: 'Bienvenido {user}, gracias por seguir el canal!',
  chatTemplate: '{user} dice: {text}'
};

export const DEFAULT_VPN_WATCHDOG = {
  enabled: true,
  checkIntervalSec: 45,
  failThreshold: 2,
  cooldownSec: 120
};

export const DEFAULT_ALERTS_CONFIG = {
  enabled: true,
  burnIn: true,
  position: 'top_center',       // 'top_left' | 'top_center' | 'top_right' | 'center' | 'bottom_center'
  sizePx: 200,
  durationSec: 4,
  cooldownSec: 4,
  perUserCooldownSec: 6,
  maxQueueSize: 12,
  poolMode: 'shuffle_no_repeat', // 'shuffle_no_repeat' | 'round_robin' | 'random'
  fallbackOnNoMatch: true,
  showText: true,
  soundEnabled: true,
  defaultSoundUrl: '',
  eulerSignApiKey: '',
  gifs: [],
  rules: []
};

function normalizeMonitorAlertsEnabled(src = {}) {
  if (src.alertsEnabled !== undefined) return Boolean(src.alertsEnabled);
  if (src.alerts && src.alerts.enabled !== undefined) return Boolean(src.alerts.enabled);
  return true;
}

function assertValidRtmpUrl(url) {
  if (!/^rtmps?:\/\/[^\s]+$/i.test(String(url || '').trim())) {
    throw new Error('Servidor RTMP inválido (debe iniciar con rtmp:// o rtmps://).');
  }
}

function assertValidHttpUrl(url, label = 'URL') {
  if (!/^https?:\/\/[^\s]+$/i.test(String(url || '').trim())) {
    throw new Error(`${label} inválida (debe iniciar con http:// o https://).`);
  }
}

function hashPin(pin, salt) {
  return crypto.scryptSync(String(pin), salt, 32).toString('hex');
}

function maskKey(key) {
  if (!key) return '';
  if (key.length <= 8) return '****';
  return `${key.slice(0, 4)}****${key.slice(-4)}`;
}

function toFiniteNonNegInt(val) {
  if (val === null || val === undefined || val === '' || typeof val === 'boolean') return null;
  const n = Number(val);
  return Number.isFinite(n) && n >= 0 ? Math.floor(n) : null;
}

export class AccountStore {
  constructor(options = {}) {
    this.configPath = options.configPath || CONFIG_PATH;
    this.accountsDir = path.resolve(options.accountsDir || ACCOUNTS_DIR);
    this.disableLegacyMigration = Boolean(options.disableLegacyMigration);
    fs.mkdirSync(this.accountsDir, { recursive: true });
    this.tiktokRunner = options.tiktokRunner || null;
    this.data = this._load();
    this._migrateLegacyTikTok();
  }

  _load() {
    let parsed = {};
    try {
      if (fs.existsSync(this.configPath)) {
        parsed = JSON.parse(fs.readFileSync(this.configPath, 'utf-8'));
      }
    } catch (err) {
      console.error('Error leyendo config.json:', err.message);
    }

    return {
      port: parsed.port || 9090,
      savedPresets: parsed.savedPresets || DEFAULT_PRESETS,
      accounts: Array.isArray(parsed.accounts) ? parsed.accounts : [],
      autoMonitors: Array.isArray(parsed.autoMonitors)
        ? parsed.autoMonitors.map((m) => {
            const alertsEnabled = normalizeMonitorAlertsEnabled(m);
            return { ...m, alertsEnabled, alerts: { enabled: alertsEnabled } };
          })
        : [],
      radarCreators: Array.isArray(parsed.radarCreators) ? parsed.radarCreators : [],
      legacyMigrated: Boolean(parsed.legacyMigrated),
      security: {
        pinSalt: parsed.security?.pinSalt || '',
        pinHash: parsed.security?.pinHash || '',
        sessionSecret: parsed.security?.sessionSecret || crypto.randomBytes(32).toString('hex')
      },
      donationDefaults: { ...DEFAULT_DONATION, ...(parsed.donationDefaults || {}) },
      alertsConfig: {
        ...DEFAULT_ALERTS_CONFIG,
        ...(parsed.alertsConfig || {}),
        gifs: Array.isArray(parsed.alertsConfig?.gifs) ? parsed.alertsConfig.gifs : [],
        rules: Array.isArray(parsed.alertsConfig?.rules) ? parsed.alertsConfig.rules : []
      },
      growthTargets: Array.isArray(parsed.growthTargets) ? parsed.growthTargets : [],
      growthFunnel: { ...DEFAULT_GROWTH_FUNNEL, ...(parsed.growthFunnel || {}) },
      ttsConfig: {
        ...DEFAULT_TTS_CONFIG,
        ...(parsed.ttsConfig || {}),
        blockedWords: Array.isArray(parsed.ttsConfig?.blockedWords) ? parsed.ttsConfig.blockedWords : []
      },
      vpnWatchdog: { ...DEFAULT_VPN_WATCHDOG, ...(parsed.vpnWatchdog || {}) },
      liveSchedules: Array.isArray(parsed.liveSchedules) ? parsed.liveSchedules : [],
      lastConfig: parsed.lastConfig || {}
    };
  }

  _save() {
    atomicWriteFileSync(this.configPath, JSON.stringify(this.data, null, 2), { mode: 0o600 });
  }

  _migrateLegacyTikTok() {
    if (fs.existsSync(this.configPath)) {
      try { fs.chmodSync(this.configPath, 0o600); } catch {}
    }
    if (!this.disableLegacyMigration && !this.data.legacyMigrated && this.data.accounts.length === 0 && fs.existsSync(LEGACY_COOKIES)) {
      const id = 'acc-tiktok-principal';
      const accDir = path.join(this.accountsDir, id);
      fs.mkdirSync(accDir, { recursive: true, mode: 0o700 });
      try { fs.chmodSync(accDir, 0o700); } catch {}
      const destCookies = path.join(accDir, 'cookies.json');
      fs.copyFileSync(LEGACY_COOKIES, destCookies);
      try { fs.chmodSync(destCookies, 0o600); } catch {}

      this.data.accounts.push({
        id,
        name: 'TikTok Principal',
        platform: 'tiktok',
        authType: 'cookies',
        cookiesFile: path.relative(__dirname, destCookies),
        rtmpServer: DEFAULT_PRESETS.tiktok.rtmpServer,
        streamKey: '',
        verified: true,
        username: 'hadess888',
        statusText: 'Ready',
        createdAt: new Date().toISOString()
      });
      this.data.legacyMigrated = true;
      this._save();
    }
  }

  getPresets() {
    return this.data.savedPresets;
  }

  getPort() {
    return this.data.port;
  }

  getDonationDefaults() {
    return this.data.donationDefaults;
  }

  updateDonationDefaults(updates) {
    this.data.donationDefaults = { ...this.data.donationDefaults, ...updates };
    this._save();
    return this.data.donationDefaults;
  }

  getLastConfig() {
    return this.data.lastConfig;
  }

  saveLastConfig(updates) {
    this.data.lastConfig = { ...this.data.lastConfig, ...updates };
    this._save();
  }

  getAlertsConfig() {
    if (!this.data.alertsConfig) {
      this.data.alertsConfig = { ...DEFAULT_ALERTS_CONFIG, gifs: [], rules: [] };
    }
    return this.data.alertsConfig;
  }

  getAlertsConfigSafe() {
    const cfg = this.getAlertsConfig();
    return {
      ...cfg,
      hasEulerKey: Boolean(cfg.eulerSignApiKey),
      eulerSignApiKey: cfg.eulerSignApiKey ? maskKey(cfg.eulerSignApiKey) : ''
    };
  }

  updateAlertsConfig(updates = {}) {
    const cur = this.getAlertsConfig();
    const next = { ...cur };
    if (updates.enabled !== undefined) next.enabled = Boolean(updates.enabled);
    if (updates.burnIn !== undefined) next.burnIn = Boolean(updates.burnIn);
    if (updates.position !== undefined && ['top_left', 'top_center', 'top_right', 'center', 'bottom_center'].includes(updates.position)) {
      next.position = updates.position;
    }
    if (updates.sizePx !== undefined) {
      const sz = Math.round(Math.max(120, Math.min(320, Number(updates.sizePx) || 200)) / 2) * 2;
      next.sizePx = sz;
    }
    if (updates.durationSec !== undefined) next.durationSec = Math.max(2, Math.min(20, Number(updates.durationSec) || 4));
    if (updates.cooldownSec !== undefined) next.cooldownSec = Math.max(0, Math.min(120, Number(updates.cooldownSec) || 0));
    if (updates.perUserCooldownSec !== undefined) next.perUserCooldownSec = Math.max(0, Math.min(300, Number(updates.perUserCooldownSec) || 0));
    if (updates.maxQueueSize !== undefined) next.maxQueueSize = Math.max(1, Math.min(50, Number(updates.maxQueueSize) || 12));
    if (updates.poolMode !== undefined && ['shuffle_no_repeat', 'round_robin', 'random'].includes(updates.poolMode)) {
      next.poolMode = updates.poolMode;
    }
    if (updates.fallbackOnNoMatch !== undefined) next.fallbackOnNoMatch = Boolean(updates.fallbackOnNoMatch);
    if (updates.showText !== undefined) next.showText = Boolean(updates.showText);
    if (updates.soundEnabled !== undefined) next.soundEnabled = Boolean(updates.soundEnabled);
    if (updates.defaultSoundUrl !== undefined) next.defaultSoundUrl = String(updates.defaultSoundUrl || '').trim();
    if (updates.eulerSignApiKey !== undefined && !String(updates.eulerSignApiKey).includes('****')) {
      next.eulerSignApiKey = String(updates.eulerSignApiKey || '').trim();
    }
    if (Array.isArray(updates.gifs)) next.gifs = updates.gifs;
    if (Array.isArray(updates.rules)) next.rules = updates.rules;
    this.data.alertsConfig = next;
    this._save();
    return next;
  }

  inspectTikTokCookies(rawInput) {
    const parsed = parseTikTokCookiesInput(rawInput);
    return {
      ok: parsed.ok,
      isForeignPlatform: Boolean(parsed.isForeignPlatform),
      foreignPlatform: parsed.foreignPlatform || null,
      format: parsed.format,
      formatLabel: parsed.formatLabel,
      meta: parsed.meta,
      warnings: parsed.warnings || [],
      error: parsed.error || null
    };
  }

  _getCookiesMetaForAccount(acc) {
    if (acc.platform !== 'tiktok' || acc.authType !== 'cookies') return null;
    if (!acc.cookiesFile) return null;
    const abs = path.resolve(__dirname, acc.cookiesFile);
    if (!fs.existsSync(abs)) return null;
    try {
      const raw = fs.readFileSync(abs, 'utf-8');
      const summary = summarizeCookiesMeta(raw);
      let nearestExpiryMs = null;
      try {
        const parsed = JSON.parse(raw);
        const list = Array.isArray(parsed) ? parsed : (Array.isArray(parsed?.cookies) ? parsed.cookies : []);
        const critical = new Set(['sessionid', 'sessionid_ss', 'sid_tt', 'sid_guard']);
        for (const ck of list) {
          if (!ck || !critical.has(String(ck.name || ''))) continue;
          const exp = Number(ck.expires ?? ck.expirationDate ?? 0);
          if (Number.isFinite(exp) && exp > 1_000_000_000) {
            const ms = exp * 1000;
            if (nearestExpiryMs === null || ms < nearestExpiryMs) nearestExpiryMs = ms;
          }
        }
      } catch {}
      const daysLeft = nearestExpiryMs !== null ? Math.floor((nearestExpiryMs - Date.now()) / 86400000) : null;
      let health = 'ok';
      if (!summary.ok || !summary.hasSessionId || (Array.isArray(summary.expiredEssential) && summary.expiredEssential.length > 0)) {
        health = 'expired';
      } else if (daysLeft !== null && daysLeft <= 0) {
        health = 'expired';
      } else if (daysLeft !== null && daysLeft <= 7) {
        health = 'expiring_soon';
      }
      return {
        ok: summary.ok,
        health,
        daysLeft,
        expiresAt: nearestExpiryMs ? new Date(nearestExpiryMs).toISOString() : null,
        format: summary.format,
        formatLabel: summary.formatLabel,
        tiktokCount: summary.tiktokCount,
        hasSessionId: summary.hasSessionId,
        presentKeys: summary.presentKeys,
        missingRecommended: summary.missingRecommended,
        expiredEssential: summary.expiredEssential,
        region: summary.region,
        idc: summary.idc
      };
    } catch {
      return null;
    }
  }

  _parseAndStoreTikTokCookies(accId, cookiesRaw) {
    const parsed = parseTikTokCookiesInput(cookiesRaw);
    if (!parsed.ok) {
      throw new Error(parsed.error || 'Formato de cookies TikTok inválido.');
    }
    const accDir = path.join(this.accountsDir, accId);
    fs.mkdirSync(accDir, { recursive: true, mode: 0o700 });
    try { fs.chmodSync(accDir, 0o700); } catch {}
    const cookiesAbs = path.join(accDir, 'cookies.json');
    atomicWriteFileSync(cookiesAbs, JSON.stringify(parsed.cookies, null, 2), { mode: 0o600 });
    return {
      cookiesRel: path.relative(__dirname, cookiesAbs),
      meta: parsed.meta,
      warnings: parsed.warnings || []
    };
  }

  _storeStreamlabsToken(accId, rawToken) {
    let token = String(rawToken || '').trim();
    if (!token) {
      throw new Error('Debes pegar el token OAuth de Streamlabs o completar el acceso.');
    }
    if (token.startsWith('{')) {
      try {
        const parsed = JSON.parse(token);
        token = String(parsed.oauth_token || parsed.token || '').trim();
      } catch {
        throw new Error('JSON de token Streamlabs inválido.');
      }
    }
    if (/^bearer\s+/i.test(token)) {
      token = token.replace(/^bearer\s+/i, '').trim();
    }
    if (!token || token.length < 16 || /[\r\n\0\s]/.test(token)) {
      throw new Error('Token OAuth de Streamlabs inválido.');
    }
    const accDir = path.join(this.accountsDir, accId);
    fs.mkdirSync(accDir, { recursive: true, mode: 0o700 });
    try { fs.chmodSync(accDir, 0o700); } catch {}
    const tokenAbs = path.join(accDir, 'streamlabs.json');
    atomicWriteFileSync(
      tokenAbs,
      JSON.stringify({ oauth_token: token, updatedAt: new Date().toISOString() }, null, 2),
      { mode: 0o600 }
    );
    return {
      streamlabsRel: path.relative(__dirname, tokenAbs),
      streamlabsAbs: tokenAbs,
      masked: maskKey(token)
    };
  }

  _getStreamlabsMasked(acc) {
    if (!acc.streamlabsFile) return '';
    try {
      const abs = path.resolve(__dirname, acc.streamlabsFile);
      if (!fs.existsSync(abs)) return '';
      const raw = JSON.parse(fs.readFileSync(abs, 'utf-8'));
      return maskKey(raw.oauth_token || raw.token || '');
    } catch {
      return '';
    }
  }

  _storeFacebookToken(accId, rawToken) {
    const token = String(rawToken || '').trim();
    if (!token || token.length < 20 || /[\r\n\0\s]/.test(token)) {
      throw new Error('Page Access Token de Facebook inválido.');
    }
    const accDir = path.join(this.accountsDir, accId);
    fs.mkdirSync(accDir, { recursive: true, mode: 0o700 });
    try { fs.chmodSync(accDir, 0o700); } catch {}
    const tokenAbs = path.join(accDir, 'facebook.json');
    atomicWriteFileSync(
      tokenAbs,
      JSON.stringify({ access_token: token, updatedAt: new Date().toISOString() }, null, 2),
      { mode: 0o600 }
    );
    return {
      fbTokenRel: path.relative(__dirname, tokenAbs),
      fbTokenAbs: tokenAbs,
      masked: maskKey(token)
    };
  }

  _readFacebookToken(acc) {
    if (!acc?.fbTokenFile) return '';
    try {
      const abs = path.resolve(__dirname, acc.fbTokenFile);
      if (!fs.existsSync(abs)) return '';
      const raw = JSON.parse(fs.readFileSync(abs, 'utf-8'));
      return String(raw.access_token || '').trim();
    } catch {
      return '';
    }
  }

  _getFacebookTokenMasked(acc) {
    const tok = this._readFacebookToken(acc);
    return tok ? maskKey(tok) : '';
  }

  updateAccountMeta(id, patch = {}) {
    const acc = this.data.accounts.find((a) => a.id === id);
    if (!acc) return null;
    const fc = toFiniteNonNegInt(patch.followersCount);
    if (fc !== null) {
      acc.followersCount = fc;
    }
    if (patch.verified !== undefined) acc.verified = Boolean(patch.verified);
    if (patch.statusText !== undefined) acc.statusText = String(patch.statusText || '').slice(0, 140);
    if (patch.fbPageName !== undefined) acc.fbPageName = String(patch.fbPageName || '').slice(0, 120);
    this._save();
    return this.listAccountsSafe().find((a) => a.id === id);
  }

  listAccountsSafe() {
    return this.data.accounts.map((acc) => {
      const hasCookies = Boolean(acc.cookiesFile && fs.existsSync(path.resolve(__dirname, acc.cookiesFile)));
      const hasStreamlabsToken = Boolean(acc.streamlabsFile && fs.existsSync(path.resolve(__dirname, acc.streamlabsFile)));
      const hasFbToken = Boolean(acc.fbTokenFile && fs.existsSync(path.resolve(__dirname, acc.fbTokenFile)));
      return {
        id: acc.id,
        name: acc.name,
        platform: acc.platform,
        authType: acc.authType,
        rtmpServer: acc.rtmpServer,
        streamKeyMasked: maskKey(acc.streamKey),
        hasStreamKey: Boolean(String(acc.streamKey || '').trim()),
        hasCookies,
        cookiesMeta: hasCookies ? this._getCookiesMetaForAccount(acc) : null,
        hasStreamlabsToken,
        streamlabsTokenMasked: hasStreamlabsToken ? this._getStreamlabsMasked(acc) : '',
        streamlabsCategory: acc.streamlabsCategory || '',
        streamlabsCategoryName: acc.streamlabsCategoryName || '',
        fbPageId: acc.fbPageId || '',
        fbPageName: acc.fbPageName || '',
        hasFbToken,
        fbTokenMasked: hasFbToken ? this._getFacebookTokenMasked(acc) : '',
        ytChannelKey: acc.ytChannelKey || '',
        applicationStatus: acc.applicationStatus || '',
        verified: Boolean(acc.verified),
        sessionValid: acc.sessionValid !== undefined ? Boolean(acc.sessionValid) : Boolean(acc.verified),
        canStream: acc.canStream !== undefined ? Boolean(acc.canStream) : Boolean(acc.verified),
        username: acc.username || '',
        followersCount: acc.followersCount ?? null,
        statusText: acc.statusText || '',
        createdAt: acc.createdAt
      };
    });
  }

  getAccountRaw(id) {
    const acc = this.data.accounts.find((a) => a.id === id);
    if (!acc) return null;
    return {
      ...acc,
      cookiesAbsPath: acc.cookiesFile ? path.resolve(__dirname, acc.cookiesFile) : null,
      streamlabsAbsPath: acc.streamlabsFile ? path.resolve(__dirname, acc.streamlabsFile) : null,
      fbAccessToken: acc.fbTokenFile ? this._readFacebookToken(acc) : ''
    };
  }

  createAccount({
    name,
    platform,
    authType,
    rtmpServer,
    streamKey,
    cookiesJson,
    streamlabsToken,
    streamlabsCategory,
    streamlabsCategoryName,
    fbPageId,
    fbAccessToken,
    ytChannelKey,
    username
  }) {
    const cleanName = (name || '').trim();
    if (!cleanName) throw new Error('El nombre de la cuenta es obligatorio.');
    const plat = (platform || 'custom').trim();
    const mode = plat === 'tiktok' ? (authType || 'cookies') : 'manual';

    const id = `acc-${plat}-${Date.now().toString(36)}-${crypto.randomBytes(2).toString('hex')}`;
    let cookiesRel = '';
    let streamlabsRel = '';
    let fbTokenRel = '';
    const cleanFbPageId = plat === 'facebook' ? String(fbPageId || '').replace(/[^0-9]/g, '').slice(0, 30) : '';
    const cleanYtKey = plat === 'youtube' ? String(ytChannelKey || '').trim().toLowerCase().slice(0, 40) : '';
    const cleanKey = String(streamKey || '').trim();
    const srv = (rtmpServer || this.data.savedPresets[plat]?.rtmpServer || '').trim();

    if (plat === 'tiktok' && mode === 'cookies') {
      if (!cookiesJson || !String(cookiesJson).trim()) {
        throw new Error('Debes pegar o subir las cookies de TikTok (.json o .txt).');
      }
      const storedCookies = this._parseAndStoreTikTokCookies(id, cookiesJson);
      cookiesRel = storedCookies.cookiesRel;
    } else if (plat === 'tiktok' && mode === 'streamlabs') {
      const storedToken = this._storeStreamlabsToken(id, streamlabsToken);
      streamlabsRel = storedToken.streamlabsRel;
    } else if (plat === 'facebook') {
      const hasReelsCreds = Boolean(cleanFbPageId && String(fbAccessToken || '').trim());
      if (!cleanKey && !hasReelsCreds) {
        throw new Error('Para Facebook ingresa la Stream Key RTMPS (Live) y/o Page ID + Page Access Token (Reels).');
      }
      if (srv) assertValidRtmpUrl(srv);
      if (fbAccessToken && String(fbAccessToken).trim()) {
        fbTokenRel = this._storeFacebookToken(id, fbAccessToken).fbTokenRel;
      }
    } else {
      if (!srv) throw new Error('Debes especificar el servidor RTMP destino.');
      assertValidRtmpUrl(srv);
      if (!cleanKey) throw new Error('Debes especificar la Stream Key.');
    }

    const account = {
      id,
      name: cleanName,
      platform: plat,
      authType: mode,
      cookiesFile: cookiesRel,
      streamlabsFile: streamlabsRel,
      streamlabsCategory: String(streamlabsCategory || '').trim(),
      streamlabsCategoryName: String(streamlabsCategoryName || '').trim(),
      fbPageId: cleanFbPageId,
      fbPageName: '',
      fbTokenFile: fbTokenRel,
      ytChannelKey: cleanYtKey,
      applicationStatus: '',
      rtmpServer: srv,
      streamKey: cleanKey,
      verified: mode === 'manual' && (plat !== 'facebook' || Boolean(cleanKey)),
      username: cleanHandle(username),
      statusText: plat === 'facebook'
        ? (fbTokenRel && cleanKey ? 'Live RTMPS + Reels API' : (fbTokenRel ? 'Facebook Reels API' : 'Manual RTMPS'))
        : (mode === 'manual' ? 'Manual RTMP' : 'Sin verificar'),
      createdAt: new Date().toISOString()
    };

    this.data.accounts.push(account);
    this._save();
    return this.listAccountsSafe().find((a) => a.id === id);
  }

  updateAccount(id, {
    name,
    rtmpServer,
    streamKey,
    cookiesJson,
    streamlabsToken,
    streamlabsCategory,
    streamlabsCategoryName,
    fbPageId,
    fbAccessToken,
    ytChannelKey,
    username
  }) {
    const acc = this.data.accounts.find((a) => a.id === id);
    if (!acc) throw new Error('Cuenta no encontrada.');

    if (name && name.trim()) {
      acc.name = name.trim();
    }
    if (username !== undefined) {
      acc.username = cleanHandle(username);
    }

    if (acc.platform === 'tiktok' && acc.authType === 'cookies') {
      if (cookiesJson && String(cookiesJson).trim()) {
        const storedCookies = this._parseAndStoreTikTokCookies(acc.id, cookiesJson);
        acc.cookiesFile = storedCookies.cookiesRel;
        acc.verified = false;
        acc.statusText = 'Sin verificar';
      }
    } else if (acc.platform === 'tiktok' && acc.authType === 'streamlabs') {
      if (streamlabsToken && String(streamlabsToken).trim()) {
        const storedToken = this._storeStreamlabsToken(acc.id, streamlabsToken);
        acc.streamlabsFile = storedToken.streamlabsRel;
        acc.verified = false;
        acc.statusText = 'Sin verificar';
      }
      if (streamlabsCategory !== undefined) {
        acc.streamlabsCategory = String(streamlabsCategory || '').trim();
      }
      if (streamlabsCategoryName !== undefined) {
        acc.streamlabsCategoryName = String(streamlabsCategoryName || '').trim();
      }
    } else {
      if (rtmpServer !== undefined && rtmpServer.trim()) {
        assertValidRtmpUrl(rtmpServer.trim());
        acc.rtmpServer = rtmpServer.trim();
      }
      if (streamKey && streamKey.trim()) {
        acc.streamKey = streamKey.trim();
      }
      if (acc.platform === 'facebook') {
        if (fbPageId !== undefined) {
          acc.fbPageId = String(fbPageId || '').replace(/[^0-9]/g, '').slice(0, 30);
        }
        if (fbAccessToken && String(fbAccessToken).trim() && !String(fbAccessToken).includes('****')) {
          acc.fbTokenFile = this._storeFacebookToken(acc.id, fbAccessToken).fbTokenRel;
        }
        acc.verified = Boolean(acc.streamKey || (acc.fbPageId && acc.fbTokenFile));
        if (acc.verified && !acc.statusText) acc.statusText = 'Conectada';
      }
      if (acc.platform === 'youtube' && ytChannelKey !== undefined) {
        acc.ytChannelKey = String(ytChannelKey || '').trim().toLowerCase().slice(0, 40);
      }
    }

    this._save();
    return this.listAccountsSafe().find((a) => a.id === id);
  }

  deleteAccount(id) {
    const idx = this.data.accounts.findIndex((a) => a.id === id);
    if (idx === -1) throw new Error('Cuenta no encontrada.');
    const [removed] = this.data.accounts.splice(idx, 1);
    const credFile = removed.cookiesFile || removed.streamlabsFile || removed.fbTokenFile;
    if (credFile) {
      const accDir = path.dirname(path.resolve(__dirname, credFile));
      if (accDir.startsWith(`${this.accountsDir}${path.sep}`)) {
        fs.rmSync(accDir, { recursive: true, force: true });
      }
    }
    if (this.data.lastConfig?.accountId === id) {
      this.data.lastConfig.accountId = '';
    }
    // Limpiar referencias huérfanas en horarios, monitores y campañas Growth
    for (const sched of (this.data.liveSchedules || [])) {
      if (sched.accountId === id) {
        sched.enabled = false;
        sched.accountId = '';
      }
      if (Array.isArray(sched.extraAccountIds)) {
        sched.extraAccountIds = sched.extraAccountIds.filter((x) => x !== id);
      }
    }
    for (const mon of (this.data.autoMonitors || [])) {
      if (mon.accountId === id) {
        mon.enabled = false;
        mon.accountId = '';
      }
    }
    const removedHandle = removed.platform === 'tiktok'
      ? cleanHandle(removed.username || '').toLowerCase()
      : '';
    const hasAnotherSameHandle = Boolean(
      removedHandle &&
      this.data.accounts.some(
        (a) => a.platform === 'tiktok' && cleanHandle(a.username || '').toLowerCase() === removedHandle
      )
    );
    const removedGrowthTargets = [];
    if (Array.isArray(this.data.growthTargets)) {
      this.data.growthTargets = this.data.growthTargets.filter((gt) => {
        const sameId = gt.accountId === id;
        const sameOrphanHandle = Boolean(
          removedHandle &&
          !hasAnotherSameHandle &&
          !gt.accountId &&
          cleanHandle(gt.handle || '').toLowerCase() === removedHandle
        );
        if (sameId || sameOrphanHandle) {
          removedGrowthTargets.push(gt.id);
          return false;
        }
        return true;
      });
    }
    this.data.legacyMigrated = true;
    this._save();
    return { deleted: true, id, removedGrowthTargets };
  }

  // --- Seguridad PIN Opcional ---
  getSessionSecret() {
    if (!this.data.security?.sessionSecret) {
      this.data.security = {
        ...(this.data.security || {}),
        sessionSecret: crypto.randomBytes(32).toString('hex')
      };
      this._save();
    }
    return this.data.security.sessionSecret;
  }

  hasAdminPin() {
    if (process.env.ADMIN_PIN && process.env.ADMIN_PIN.trim()) return true;
    return Boolean(this.data.security?.pinHash);
  }

  verifyAdminPin(pin) {
    const candidate = String(pin ?? '').trim();
    if (!candidate) return false;
    const envPin = (process.env.ADMIN_PIN || '').trim();
    if (envPin) {
      const a = Buffer.from(candidate, 'utf-8');
      const b = Buffer.from(envPin, 'utf-8');
      return a.length === b.length && crypto.timingSafeEqual(a, b);
    }
    const { pinSalt, pinHash } = this.data.security || {};
    if (!pinSalt || !pinHash) return true;
    const a = Buffer.from(hashPin(candidate, pinSalt), 'hex');
    const b = Buffer.from(pinHash, 'hex');
    return a.length === b.length && crypto.timingSafeEqual(a, b);
  }

  setAdminPin(newPin) {
    if (process.env.ADMIN_PIN && process.env.ADMIN_PIN.trim()) {
      throw new Error('El PIN está bloqueado por variable de entorno ADMIN_PIN.');
    }
    const clean = String(newPin ?? '').trim();
    const rotateSecret = () => {
      this.data.security.sessionSecret = crypto.randomBytes(32).toString('hex');
    };
    if (!clean) {
      this.data.security.pinSalt = '';
      this.data.security.pinHash = '';
      rotateSecret();
      this._save();
      return { enabled: false };
    }
    if (clean.length < 4) {
      throw new Error('El PIN debe tener al menos 4 caracteres.');
    }
    const salt = crypto.randomBytes(16).toString('hex');
    this.data.security.pinSalt = salt;
    this.data.security.pinHash = hashPin(clean, salt);
    rotateSecret();
    this._save();
    return { enabled: true };
  }

  // --- Auto-Monitores 24/7 ---
  listMonitors() {
    return this.data.autoMonitors;
  }

  createMonitor(payload) {
    const name = (payload.name || '').trim();
    const channelUrl = (payload.channelUrl || '').trim();
    const accountId = (payload.accountId || '').trim();
    if (!name) throw new Error('Nombre del monitor obligatorio.');
    if (!channelUrl) throw new Error('URL del canal o /live obligatoria.');
    assertValidHttpUrl(channelUrl, 'URL del canal');
    if (!accountId || !this.getAccountRaw(accountId)) {
      throw new Error('Cuenta destino no válida.');
    }

    const alertsEnabled = normalizeMonitorAlertsEnabled(payload);
    const mon = {
      id: `mon-${Date.now().toString(36)}-${crypto.randomBytes(2).toString('hex')}`,
      name,
      channelUrl,
      accountId,
      mode: payload.mode || 'vertical_blur',
      quality: payload.quality || '720p30',
      encoder: payload.encoder || 'auto',
      topicId: String(payload.topicId || '5').trim() || '5',
      tiktokTitle: (payload.tiktokTitle || '{title}').trim(),
      checkIntervalSec: Math.max(30, Math.min(600, Number(payload.checkIntervalSec) || 60)),
      donation: { ...DEFAULT_DONATION, ...(payload.donation || {}) },
      alertsEnabled,
      alerts: { enabled: alertsEnabled },
      alertsTarget: cleanHandle(payload.alertsTarget),
      enabled: payload.enabled !== false,
      lastTriggeredVideoId: '',
      createdAt: new Date().toISOString()
    };
    this.data.autoMonitors.push(mon);
    this._save();
    return mon;
  }

  setMonitorLastTriggeredVideoId(id, videoId) {
    const mon = this.data.autoMonitors.find((m) => m.id === id);
    if (!mon) return null;
    mon.lastTriggeredVideoId = String(videoId || '');
    this._save();
    return mon;
  }

  updateMonitor(id, updates = {}) {
    const mon = this.data.autoMonitors.find((m) => m.id === id);
    if (!mon) throw new Error('Monitor no encontrado.');
    const next = {};
    if (updates.name !== undefined) {
      next.name = String(updates.name).trim();
      if (!next.name) throw new Error('Nombre del monitor obligatorio.');
    }
    if (updates.channelUrl !== undefined) {
      next.channelUrl = String(updates.channelUrl).trim();
      if (!next.channelUrl) throw new Error('URL del canal o /live obligatoria.');
      assertValidHttpUrl(next.channelUrl, 'URL del canal');
    }
    if (updates.accountId !== undefined) {
      next.accountId = String(updates.accountId).trim();
      if (!next.accountId || !this.getAccountRaw(next.accountId)) {
        throw new Error('Cuenta destino no válida.');
      }
    }
    if (updates.mode !== undefined) next.mode = String(updates.mode || 'vertical_blur').trim() || 'vertical_blur';
    if (updates.quality !== undefined) next.quality = String(updates.quality || '720p30').trim() || '720p30';
    if (updates.encoder !== undefined) next.encoder = String(updates.encoder || 'auto').trim() || 'auto';
    if (updates.topicId !== undefined) next.topicId = String(updates.topicId || '5').trim() || '5';
    if (updates.tiktokTitle !== undefined) next.tiktokTitle = String(updates.tiktokTitle || '{title}').trim();
    if (updates.enabled !== undefined) next.enabled = Boolean(updates.enabled);
    if (updates.checkIntervalSec !== undefined) {
      next.checkIntervalSec = Math.max(30, Math.min(600, Number(updates.checkIntervalSec) || 60));
    }
    if (updates.donation !== undefined && typeof updates.donation === 'object') {
      next.donation = { ...DEFAULT_DONATION, ...(mon.donation || {}), ...updates.donation };
    }
    if (updates.alertsTarget !== undefined) {
      next.alertsTarget = cleanHandle(updates.alertsTarget);
    }
    if (updates.alertsEnabled !== undefined || (updates.alerts && updates.alerts.enabled !== undefined)) {
      const enabled = normalizeMonitorAlertsEnabled(updates);
      next.alertsEnabled = enabled;
      next.alerts = { enabled };
    }
    Object.assign(mon, next);
    this._save();
    return mon;
  }

  deleteMonitor(id) {
    const idx = this.data.autoMonitors.findIndex((m) => m.id === id);
    if (idx === -1) throw new Error('Monitor no encontrado.');
    this.data.autoMonitors.splice(idx, 1);
    this._save();
    return { deleted: true, id };
  }

  _normalizeRadarTarget(raw) {
    const text = String(raw || '').trim();
    if (!text) return null;

    if (/^https?:\/\//i.test(text)) {
      try {
        const parsed = new URL(text);
        const host = parsed.hostname.toLowerCase();
        if (!['youtube.com', 'www.youtube.com', 'm.youtube.com'].includes(host)) return null;
        const parts = parsed.pathname.split('/').filter(Boolean);
        if (!parts.length) return null;

        if (parts[0].startsWith('@')) {
          const h = parts[0].slice(1);
          if (!/^[a-zA-Z0-9._-]{2,64}$/.test(h)) return null;
          return {
            handle: `@${h}`,
            channelUrl: `https://www.youtube.com/@${h}/live`
          };
        }
        if (parts[0] === 'channel' && /^UC[a-zA-Z0-9_-]{22}$/.test(parts[1] || '')) {
          return {
            handle: parts[1],
            channelUrl: `https://www.youtube.com/channel/${parts[1]}/live`
          };
        }
        if ((parts[0] === 'c' || parts[0] === 'user') && /^[a-zA-Z0-9._-]{2,64}$/.test(parts[1] || '')) {
          return {
            handle: parts[1],
            channelUrl: `https://www.youtube.com/${parts[0]}/${parts[1]}/live`
          };
        }
        return null;
      } catch {
        return null;
      }
    }

    if (/^UC[a-zA-Z0-9_-]{22}$/.test(text)) {
      return {
        handle: text,
        channelUrl: `https://www.youtube.com/channel/${text}/live`
      };
    }

    const clean = text.startsWith('@') ? text.slice(1).trim() : text.trim();
    if (!/^[a-zA-Z0-9._-]{2,64}$/.test(clean)) return null;
    return {
      handle: `@${clean}`,
      channelUrl: `https://www.youtube.com/@${clean}/live`
    };
  }

  listRadar() {
    return (this.data.radarCreators || []).map((r) => ({ ...r }));
  }

  addRadarCreator({ handle, note = '' }) {
    const norm = this._normalizeRadarTarget(handle);
    if (!norm) throw new Error('Canal de YouTube inválido (usa @canal o URL de canal de YouTube).');
    if (!Array.isArray(this.data.radarCreators)) this.data.radarCreators = [];
    const existing = this.data.radarCreators.find(
      (r) => r.handle.toLowerCase() === norm.handle.toLowerCase()
    );
    if (existing) {
      if (note && note.trim()) {
        existing.note = note.trim().slice(0, 80);
        this._save();
      }
      return { ...existing };
    }
    if (this.data.radarCreators.length >= 60) {
      throw new Error('Límite de 60 canales en Radar alcanzado.');
    }
    const entry = {
      handle: norm.handle,
      channelUrl: norm.channelUrl,
      note: String(note || '').trim().slice(0, 80),
      addedAt: new Date().toISOString()
    };
    this.data.radarCreators.push(entry);
    this._save();
    return { ...entry };
  }

  _findRadarIndex(handle) {
    const raw = String(handle || '').trim();
    const norm = this._normalizeRadarTarget(raw);
    const key = (norm?.handle || raw).toLowerCase();
    if (!key || !Array.isArray(this.data.radarCreators)) return -1;
    const bare = key.replace(/^@/, '');
    return this.data.radarCreators.findIndex(
      (r) => r.handle.toLowerCase() === key || r.handle.replace(/^@/, '').toLowerCase() === bare
    );
  }

  updateRadarNote(handle, note = '') {
    const idx = this._findRadarIndex(handle);
    if (idx === -1) throw new Error('Canal no encontrado en el Radar.');
    this.data.radarCreators[idx].note = String(note ?? '').trim().slice(0, 80);
    this._save();
    return { ...this.data.radarCreators[idx] };
  }

  removeRadarCreator(handle) {
    const raw = String(handle || '').trim();
    if (!raw) throw new Error('Canal inválido.');
    if (!Array.isArray(this.data.radarCreators)) this.data.radarCreators = [];
    const idx = this._findRadarIndex(raw);
    if (idx === -1) throw new Error('Canal no encontrado en el Radar.');
    const removed = this.data.radarCreators[idx];
    this.data.radarCreators.splice(idx, 1);
    this._save();
    return { deleted: true, handle: removed.handle };
  }

  async verifyTikTokAccount(id) {
    const acc = this.getAccountRaw(id);
    if (!acc) throw new Error('Cuenta no encontrada.');
    if (acc.platform !== 'tiktok' || acc.authType === 'manual') {
      return { valid: true, can_stream: true, status_text: 'Manual RTMP', account: acc.name };
    }

    let verifyArgs;
    if (acc.authType === 'streamlabs') {
      if (!acc.streamlabsAbsPath || !fs.existsSync(acc.streamlabsAbsPath)) {
        throw new Error('Falta el token Streamlabs de esta cuenta.');
      }
      verifyArgs = ['--verify', '--auth-mode', 'streamlabs', '--token-file', acc.streamlabsAbsPath];
      if (acc.username) verifyArgs.push('--handle', acc.username);
    } else {
      if (!acc.cookiesAbsPath) {
        return { valid: true, can_stream: true, status_text: 'Manual RTMP', account: acc.name };
      }
      verifyArgs = ['--verify', '--auth-mode', 'cookies', '--cookies', acc.cookiesAbsPath];
    }

    const stored = this.data.accounts.find((a) => a.id === id);

    if (!this.tiktokRunner) {
      if (stored) {
        stored.verified = false;
        stored.statusText = 'Sin ejecutor VPN';
        this._save();
      }
      throw new Error('Ejecutor TikTok aislado (VPN) no configurado.');
    }

    let stdout;
    try {
      const runRes = await this.tiktokRunner(verifyArgs, 25000);
      stdout = runRes.stdout;
    } catch (err) {
      const msg = String(err.message || err || '');
      let shortStatus = 'Error de verificación';
      if (/daemon p9x-vpnd|ENOENT|ECONNREFUSED|vpnd\.sock/i.test(msg)) {
        shortStatus = 'VPN apagada (pendiente verificar)';
      } else if (/bloqueada por seguridad|VPN desconectada|Kill-Switch/i.test(msg)) {
        shortStatus = 'VPN desconectada (pendiente verificar)';
      } else if (/Expiró el tiempo|timeout/i.test(msg)) {
        shortStatus = 'Timeout al verificar';
      }
      if (stored) {
        stored.verified = false;
        stored.statusText = shortStatus;
        this._save();
      }
      throw err;
    }

    let res;
    try {
      res = JSON.parse(String(stdout || '').trim());
    } catch {
      if (stored) {
        stored.verified = false;
        stored.statusText = 'Respuesta inválida';
        this._save();
      }
      throw new Error('Respuesta inválida del verificador de TikTok.');
    }

    if (stored) {
      stored.sessionValid = Boolean(res.valid);
      stored.canStream = Boolean(res.can_stream);
      stored.verified = Boolean(res.valid && res.can_stream);
      if (res.account) {
        stored.username = res.account;
      }
      if (res.application_status) {
        stored.applicationStatus = String(res.application_status);
      }
      const verifiedFollowers = toFiniteNonNegInt(res.followers_count);
      if (verifiedFollowers !== null) {
        stored.followersCount = verifiedFollowers;
      }
      if (stored.verified) {
        stored.statusText = res.status_text || 'Ready';
      } else if (res.valid && !res.can_stream) {
        stored.statusText = res.status_text || (acc.authType === 'streamlabs' ? 'Sin permiso Streamlabs LIVE' : 'Sin permiso LIVE Studio');
      } else {
        stored.statusText = res.status_text || res.error || 'Sesión inválida';
      }
      this._syncGrowthTargetsFromVerify(stored, res);
      this._save();
    }
    return res;
  }

  async searchStreamlabsCategories(id, query = '') {
    const acc = this.getAccountRaw(id);
    if (!acc) throw new Error('Cuenta no encontrada.');
    if (acc.platform !== 'tiktok' || acc.authType !== 'streamlabs' || !acc.streamlabsAbsPath) {
      throw new Error('La cuenta seleccionada no usa Streamlabs TikTok API.');
    }
    if (!this.tiktokRunner) {
      throw new Error('Ejecutor TikTok aislado (VPN) no configurado.');
    }
    const args = ['--streamlabs-categories', '--token-file', acc.streamlabsAbsPath];
    const cleanQ = String(query || '').trim().slice(0, 25);
    if (cleanQ) args.push('--query', cleanQ);
    const { stdout } = await this.tiktokRunner(args, 20000);
    const parsed = JSON.parse(String(stdout || '{}').trim() || '{}');
    return Array.isArray(parsed.categories) ? parsed.categories : [];
  }

  _normalizeStringList(rawVal, fallbackList = [], { maxItems = 20, maxLen = 80, stripAt = false } = {}) {
    let list = Array.isArray(fallbackList) ? fallbackList : [];
    if (rawVal !== undefined) {
      if (Array.isArray(rawVal)) list = rawVal;
      else if (typeof rawVal === 'string') list = rawVal.split(/[\n,;]+/);
    }
    const clean = [];
    const seen = new Set();
    for (const item of list) {
      let s = String(item || '').replace(/\s+/g, ' ').trim();
      if (stripAt) s = s.replace(/^@+/, '').split(/[/?#\s]/)[0] || '';
      s = s.slice(0, maxLen);
      if (!s) continue;
      const key = s.toLowerCase();
      if (seen.has(key)) continue;
      seen.add(key);
      clean.push(s);
      if (clean.length >= maxItems) break;
    }
    return clean;
  }

  _normalizeGrowthAutopilot(raw = {}, existing = null) {
    const base = { ...DEFAULT_GROWTH_AUTOPILOT, ...(existing || {}) };
    const src = raw && typeof raw === 'object' ? raw : {};

    const cleanTopics = this._normalizeStringList(src.topics, base.topics, { maxItems: 20, maxLen: 80 });
    const sourceChannels = this._normalizeStringList(src.sourceChannels, base.sourceChannels, { maxItems: 15, maxLen: 64, stripAt: true });
    const excludeKeywords = this._normalizeStringList(src.excludeKeywords, base.excludeKeywords, { maxItems: 30, maxLen: 40 });
    const manualQueue = this._normalizeStringList(src.manualQueue, base.manualQueue, { maxItems: 30, maxLen: 260 })
      .filter((u) => /^https?:\/\//i.test(u));

    const videosPerDay = Math.max(1, Math.min(12, Math.floor(Number(src.videosPerDay ?? base.videosPerDay ?? 3)) || 3));
    const minIntervalMin = Math.max(15, Math.min(1440, Math.floor(Number(src.minIntervalMin ?? base.minIntervalMin ?? 180)) || 180));
    const jitterMin = Math.max(0, Math.min(60, Math.floor(Number(src.jitterMin ?? base.jitterMin ?? 15)) || 0));
    const activeHoursStart = Math.max(0, Math.min(23, Math.floor(Number(src.activeHoursStart ?? base.activeHoursStart ?? 8))));
    const activeHoursEnd = Math.max(0, Math.min(23, Math.floor(Number(src.activeHoursEnd ?? base.activeHoursEnd ?? 23))));
    const rawDays = Array.isArray(src.activeDays) ? src.activeDays : (Array.isArray(base.activeDays) ? base.activeDays : [0, 1, 2, 3, 4, 5, 6]);
    const activeDays = [...new Set(rawDays.map((d) => Number(d)).filter((d) => Number.isInteger(d) && d >= 0 && d <= 6))].sort((a, b) => a - b);
    const clipDurationSec = Math.max(8, Math.min(90, Math.floor(Number(src.clipDurationSec ?? base.clipDurationSec ?? 45)) || 45));
    const hookDurationSec = Math.max(0, Math.min(60, Math.floor(Number(src.hookDurationSec ?? base.hookDurationSec ?? 5))));
    const minViews = Math.max(0, Math.min(500_000_000, Math.floor(Number(src.minViews ?? base.minViews ?? 0)) || 0));
    const pollIntervalMin = Math.max(5, Math.min(180, Math.floor(Number(src.pollIntervalMin ?? base.pollIntervalMin ?? 15)) || 15));
    const sourceMode = ['cdrama_narrated', 'epic_moments', 'tiktok_stories', 'original_v5', 'hybrid', 'youtube_clips'].includes(src.sourceMode ?? base.sourceMode)
      ? (src.sourceMode ?? base.sourceMode)
      : 'cdrama_narrated';
    const suspenseLevel = ['normal', 'high', 'extreme'].includes(src.suspenseLevel ?? base.suspenseLevel)
      ? (src.suspenseLevel ?? base.suspenseLevel)
      : 'high';
    const renderEngine = ['hybrid_remotion', 'ffmpeg_fast'].includes(src.renderEngine ?? base.renderEngine)
      ? (src.renderEngine ?? base.renderEngine)
      : 'hybrid_remotion';
    const mode = ['vertical_blur', 'vertical_crop'].includes(src.mode ?? base.mode) ? (src.mode ?? base.mode) : 'vertical_blur';
    const quality = ['1080p30', '720p30'].includes(src.quality ?? base.quality) ? (src.quality ?? base.quality) : '1080p30';
    const visibility = ['public', 'friends', 'private'].includes(src.visibility ?? base.visibility) ? (src.visibility ?? base.visibility) : 'public';
    const aiLanguage = ['es', 'en'].includes(src.aiLanguage ?? base.aiLanguage) ? (src.aiLanguage ?? base.aiLanguage) : 'es';
    const aiTone = ['viral', 'humor', 'suspenso', 'debate', 'informativo'].includes(src.aiTone ?? base.aiTone) ? (src.aiTone ?? base.aiTone) : 'viral';
    const allowedStatus = new Set(['idle', 'running', 'waiting', 'waiting_series', 'cooldown', 'paused_goal', 'paused_captcha', 'paused_auth', 'paused_fyp', 'error']);
    const status = allowedStatus.has(src.status ?? base.status) ? (src.status ?? base.status) : 'idle';
    let cooldownUntil = src.cooldownUntil !== undefined ? (src.cooldownUntil ? String(src.cooldownUntil).trim().slice(0, 40) : null) : (base.cooldownUntil || null);
    if (src.cooldownHours !== undefined && src.cooldownHours !== '' && src.cooldownHours !== null) {
      const hrs = Number(src.cooldownHours);
      if (Number.isFinite(hrs)) {
        cooldownUntil = hrs > 0
          ? new Date(Date.now() + Math.min(720, hrs) * 3600 * 1000).toISOString()
          : null;
      }
    }

    const rawUsed = Array.isArray(src.usedSourceIds) ? src.usedSourceIds : (Array.isArray(base.usedSourceIds) ? base.usedSourceIds : []);
    const usedSourceIds = [];
    const seenUsed = new Set();
    for (const u of rawUsed) {
      const s = String(u || '').trim().slice(0, 120);
      if (!s || seenUsed.has(s)) continue;
      seenUsed.add(s);
      usedSourceIds.push(s);
    }

    return {
      enabled: src.enabled !== undefined ? Boolean(src.enabled) : Boolean(base.enabled),
      sourceMode,
      suspenseLevel,
      renderEngine,
      topics: cleanTopics,
      sourceChannels,
      excludeKeywords,
      minViews,
      manualQueue,
      videosPerDay,
      minIntervalMin,
      jitterMin,
      activeHoursStart: Number.isFinite(activeHoursStart) ? activeHoursStart : 8,
      activeHoursEnd: Number.isFinite(activeHoursEnd) ? activeHoursEnd : 23,
      activeDays: activeDays.length ? activeDays : [0, 1, 2, 3, 4, 5, 6],
      pauseWhileLive: src.pauseWhileLive !== undefined ? Boolean(src.pauseWhileLive) : (base.pauseWhileLive !== false),
      clipDurationSec,
      shortOnly: src.shortOnly !== undefined ? Boolean(src.shortOnly) : Boolean(base.shortOnly),
      mode,
      quality,
      style: String(src.style ?? base.style ?? 'tiktok').trim().slice(0, 32) || 'tiktok',
      burnHook: src.burnHook !== undefined ? Boolean(src.burnHook) : (base.burnHook !== false),
      hookDurationSec: Number.isFinite(hookDurationSec) ? hookDurationSec : 5,
      burnBadge: src.burnBadge !== undefined ? Boolean(src.burnBadge) : Boolean(base.burnBadge),
      progressBar: src.progressBar !== undefined ? Boolean(src.progressBar) : (base.progressBar !== false),
      antiDuplicate: src.antiDuplicate !== undefined ? Boolean(src.antiDuplicate) : (base.antiDuplicate !== false),
      mirror: src.mirror !== undefined ? Boolean(src.mirror) : Boolean(base.mirror),
      loudnorm: src.loudnorm !== undefined ? Boolean(src.loudnorm) : (base.loudnorm !== false),
      aiLanguage,
      aiTone,
      visibility,
      allowComments: src.allowComments !== undefined ? Boolean(src.allowComments) : (base.allowComments !== false),
      allowDuet: src.allowDuet !== undefined ? Boolean(src.allowDuet) : (base.allowDuet !== false),
      allowStitch: src.allowStitch !== undefined ? Boolean(src.allowStitch) : (base.allowStitch !== false),
      autoUpload: src.autoUpload !== undefined ? Boolean(src.autoUpload) : (base.autoUpload !== false),
      reviewOnly: src.reviewOnly !== undefined ? Boolean(src.reviewOnly) : Boolean(base.reviewOnly),
      preventCrossAccountDupes: src.preventCrossAccountDupes !== undefined ? Boolean(src.preventCrossAccountDupes) : (base.preventCrossAccountDupes !== false),
      pauseOnGoal: src.pauseOnGoal !== undefined ? Boolean(src.pauseOnGoal) : (base.pauseOnGoal !== false),
      autoPauseOnFypBlock: src.autoPauseOnFypBlock !== undefined ? Boolean(src.autoPauseOnFypBlock) : (base.autoPauseOnFypBlock !== false),
      deleteAfterUpload: src.deleteAfterUpload !== undefined ? Boolean(src.deleteAfterUpload) : Boolean(base.deleteAfterUpload),
      useVpn: src.useVpn !== undefined ? Boolean(src.useVpn) : (base.useVpn !== false),
      cooldownUntil,
      autoDubEs: src.autoDubEs !== undefined ? Boolean(src.autoDubEs) : (base.autoDubEs !== false),
      dubVoice: (() => {
        const raw = String(src.dubVoice ?? base.dubVoice ?? 'qwen3:ryan').trim().slice(0, 48);
        return /^qwen3:[a-z_]+(?::[a-z]+)?$/i.test(raw) ? raw.toLowerCase() : 'qwen3:ryan';
      })(),
      enableSfx: src.enableSfx !== undefined ? Boolean(src.enableSfx) : (base.enableSfx !== false),
      burnSubtitles: src.burnSubtitles !== undefined ? Boolean(src.burnSubtitles) : (base.burnSubtitles !== false),
      dynamicZoom: src.dynamicZoom !== undefined ? Boolean(src.dynamicZoom) : (base.dynamicZoom !== false),
      customHashtags: String(src.customHashtags ?? base.customHashtags ?? '').trim().slice(0, 140),
      customBadge: String(src.customBadge ?? base.customBadge ?? '').trim().slice(0, 100),
      pollIntervalMin,
      status,
      lastRunAt: src.lastRunAt !== undefined ? src.lastRunAt : (base.lastRunAt || null),
      lastUploadAt: src.lastUploadAt !== undefined ? src.lastUploadAt : (base.lastUploadAt || null),
      nextRunAt: src.nextRunAt !== undefined ? src.nextRunAt : (base.nextRunAt || null),
      uploadsToday: Math.max(0, Math.floor(Number(src.uploadsToday ?? base.uploadsToday ?? 0) || 0)),
      uploadsTodayDate: String(src.uploadsTodayDate ?? base.uploadsTodayDate ?? '').trim().slice(0, 16),
      consecutiveErrors: Math.max(0, Math.floor(Number(src.consecutiveErrors ?? base.consecutiveErrors ?? 0) || 0)),
      lastError: String(src.lastError ?? base.lastError ?? '').trim().slice(0, 300),
      usedSourceIds: usedSourceIds.slice(-120)
    };
  }

  _normalizeGrowthTargetRecord(raw, existing = null) {
    const handle = cleanHandle(raw.handle ?? existing?.handle ?? '');
    if (!handle || !/^[a-zA-Z0-9._-]{2,64}$/.test(handle)) {
      throw new Error('Handle de TikTok inválido (usa @usuario sin espacios).');
    }
    const goal = Math.max(100, Math.min(1000000, Math.floor(Number(raw.goalFollowers ?? existing?.goalFollowers ?? 1000)) || 1000));
    const curRaw = raw.currentFollowers !== undefined ? Number(raw.currentFollowers) : Number(existing?.currentFollowers ?? 0);
    const currentFollowers = Math.max(0, Math.floor(Number.isFinite(curRaw) ? curRaw : 0));
    const startRaw = raw.startFollowers !== undefined ? Number(raw.startFollowers) : Number(existing?.startFollowers ?? currentFollowers);
    const startFollowers = Math.max(0, Math.floor(Number.isFinite(startRaw) ? startRaw : currentFollowers));
    const canGoLive = raw.canGoLive !== undefined ? Boolean(raw.canGoLive) : Boolean(existing?.canGoLive);
    const unlockedAt = canGoLive
      ? (existing?.unlockedAt || new Date().toISOString())
      : (raw.canGoLive === false ? null : (existing?.unlockedAt || null));

    const historySrc = Array.isArray(raw.followerHistory)
      ? raw.followerHistory
      : (Array.isArray(existing?.followerHistory) ? existing.followerHistory : []);
    const followerHistory = historySrc
      .filter((p) => p && p.ts && Number.isFinite(Number(p.followers)))
      .slice(-60)
      .map((p) => ({
        ts: String(p.ts),
        followers: Math.max(0, Math.floor(Number(p.followers))),
        likes: Math.max(0, Math.floor(Number(p.likes) || 0)),
        videos: Math.max(0, Math.floor(Number(p.videos) || 0))
      }));

    return {
      id: existing?.id || `gt-${Date.now().toString(36)}-${crypto.randomBytes(2).toString('hex')}`,
      handle,
      label: String(raw.label ?? existing?.label ?? `@${handle}`).trim().slice(0, 60) || `@${handle}`,
      accountId: String(raw.accountId ?? existing?.accountId ?? '').trim(),
      niche: String(raw.niche ?? existing?.niche ?? 'gaming').trim().slice(0, 40) || 'gaming',
      currentFollowers,
      startFollowers,
      goalFollowers: goal,
      likesCount: Math.max(0, Math.floor(Number(raw.likesCount ?? existing?.likesCount ?? 0) || 0)),
      videosCount: Math.max(0, Math.floor(Number(raw.videosCount ?? existing?.videosCount ?? 0) || 0)),
      followingCount: Math.max(0, Math.floor(Number(raw.followingCount ?? existing?.followingCount ?? 0) || 0)),
      followerHistory,
      lastPollError: String(raw.lastPollError ?? existing?.lastPollError ?? '').trim().slice(0, 240),
      canGoLive,
      unlockedAt,
      promoEnabled: raw.promoEnabled !== undefined ? Boolean(raw.promoEnabled) : (existing ? Boolean(existing.promoEnabled) : true),
      promoCta: String(raw.promoCta ?? existing?.promoCta ?? '').trim().slice(0, 140),
      clipsGenerated: Math.max(0, Math.floor(Number(raw.clipsGenerated ?? existing?.clipsGenerated ?? 0) || 0)),
      clipsPosted: Math.max(0, Math.floor(Number(raw.clipsPosted ?? existing?.clipsPosted ?? 0) || 0)),
      liveFollowsGained: Math.max(0, Math.floor(Number(raw.liveFollowsGained ?? existing?.liveFollowsGained ?? 0) || 0)),
      studioAudit: (raw.studioAudit ?? existing?.studioAudit) && typeof (raw.studioAudit ?? existing?.studioAudit) === 'object'
        ? { ...(raw.studioAudit ?? existing?.studioAudit) }
        : null,
      autopilot: this._normalizeGrowthAutopilot(raw.autopilot, existing?.autopilot),
      lastCheckedAt: raw.lastCheckedAt || existing?.lastCheckedAt || new Date().toISOString(),
      createdAt: existing?.createdAt || new Date().toISOString()
    };
  }

  _syncGrowthTargetsFromVerify(acc, res) {
    if (!Array.isArray(this.data.growthTargets)) return;
    const accHandle = cleanHandle(acc?.username || res?.account || '').toLowerCase();
    for (const gt of this.data.growthTargets) {
      const sameId = gt.accountId && acc?.id && gt.accountId === acc.id;
      const sameHandle = accHandle && gt.handle.toLowerCase() === accHandle;
      if (!sameId && !sameHandle) continue;
      if (res?.authenticated !== false) {
        gt.canGoLive = Boolean(res?.valid && res?.can_stream);
        if (gt.canGoLive) {
          if (!gt.unlockedAt) gt.unlockedAt = new Date().toISOString();
        } else {
          gt.unlockedAt = null;
        }
      }
      const verifiedFollowers = toFiniteNonNegInt(res?.followers_count);
      if (verifiedFollowers !== null) {
        this._appendFollowerSampleToTarget(gt, {
          followers: verifiedFollowers,
          likes: toFiniteNonNegInt(res?.likes_count),
          videos: toFiniteNonNegInt(res?.videos_count),
          following: toFiniteNonNegInt(res?.following_count),
          error: ''
        });
      } else {
        gt.lastCheckedAt = new Date().toISOString();
      }
    }
  }

  async verifyGrowthTarget(targetId) {
    const gt = (this.data.growthTargets || []).find((g) => g.id === targetId);
    if (!gt) throw new Error('Campaña no encontrada.');
    if (gt.accountId && this.getAccountRaw(gt.accountId)) {
      return this.verifyTikTokAccount(gt.accountId);
    }
    const sync = await this.syncGrowthTargetFollowersPublic(targetId);
    return sync.stats || { valid: sync.ok, error: sync.error };
  }

  _syncAccountFollowersFromTarget(gt) {
    if (!gt || !Array.isArray(this.data.accounts)) return;
    if (!Number.isFinite(Number(gt.currentFollowers))) return;
    const targetHandle = cleanHandle(gt.handle || '').toLowerCase();
    for (const acc of this.data.accounts) {
      if (acc.platform !== 'tiktok') continue;
      const sameId = gt.accountId && acc.id === gt.accountId;
      const sameHandle = targetHandle && cleanHandle(acc.username || '').toLowerCase() === targetHandle;
      if (!sameId && !sameHandle) continue;
      acc.followersCount = Math.max(0, Math.floor(Number(gt.currentFollowers)));
      if (gt.canGoLive && !acc.canStream) {
        acc.canStream = true;
      }
    }
  }

  _appendFollowerSampleToTarget(gt, { followers, likes, videos, following, error = '' } = {}) {
    const nowIso = new Date().toISOString();
    const fVal = toFiniteNonNegInt(followers);
    if (fVal !== null) {
      gt.currentFollowers = fVal;
      this._syncAccountFollowersFromTarget(gt);
    }
    const lVal = toFiniteNonNegInt(likes);
    if (lVal !== null) {
      gt.likesCount = lVal;
    }
    const vVal = toFiniteNonNegInt(videos);
    if (vVal !== null) {
      gt.videosCount = vVal;
    }
    const fgVal = toFiniteNonNegInt(following);
    if (fgVal !== null) {
      gt.followingCount = fgVal;
    }
    gt.lastPollError = String(error || '').trim().slice(0, 240);
    gt.lastCheckedAt = nowIso;

    if (!error && Number.isFinite(Number(gt.currentFollowers))) {
      if (!Array.isArray(gt.followerHistory)) gt.followerHistory = [];
      const last = gt.followerHistory[gt.followerHistory.length - 1];
      const elapsedMs = last ? (Date.now() - Date.parse(last.ts || 0)) : Infinity;
      const changed = !last || last.followers !== gt.currentFollowers || last.videos !== (gt.videosCount || 0);
      if (changed || elapsedMs >= 25 * 60 * 1000) {
        gt.followerHistory.push({
          ts: nowIso,
          followers: gt.currentFollowers,
          likes: gt.likesCount || 0,
          videos: gt.videosCount || 0
        });
        if (gt.followerHistory.length > 60) {
          gt.followerHistory = gt.followerHistory.slice(-60);
        }
      }
    }
  }

  recordGrowthTargetFollowerSample(id, sample = {}) {
    if (!Array.isArray(this.data.growthTargets)) return null;
    const gt = this.data.growthTargets.find((g) => g.id === id);
    if (!gt) return null;
    const prevFollowers = gt.currentFollowers || 0;
    this._appendFollowerSampleToTarget(gt, sample);
    this._save();
    return {
      target: this._normalizeGrowthTargetRecord(gt, gt),
      prevFollowers,
      delta: (gt.currentFollowers || 0) - prevFollowers
    };
  }

  async syncGrowthTargetFollowersPublic(targetId) {
    const gt = (this.data.growthTargets || []).find((g) => g.id === targetId);
    if (!gt) throw new Error('Campaña no encontrada.');
    if (!this.tiktokRunner) {
      throw new Error('Ejecutor TikTok aislado (VPN) no configurado.');
    }
    const prevFollowers = gt.currentFollowers || 0;
    // Usar cookies de la cuenta vinculada (si existe) para evitar SlardarWAF con 0 llamadas RapidAPI
    let cookiesAbsPath = '';
    const linkedAcc = gt.accountId
      ? this.getAccountRaw(gt.accountId)
      : (this.data.accounts || [])
          .map((a) => this.getAccountRaw(a.id))
          .find((a) => a && a.platform === 'tiktok' && cleanHandle(a.username || '').toLowerCase() === cleanHandle(gt.handle || '').toLowerCase());
    if (linkedAcc?.cookiesAbsPath && fs.existsSync(linkedAcc.cookiesAbsPath)) {
      cookiesAbsPath = linkedAcc.cookiesAbsPath;
    }
    try {
      const cliArgs = ['--public-stats', '--handle', gt.handle];
      if (cookiesAbsPath) cliArgs.push('--cookies', cookiesAbsPath);
      const { stdout } = await this.tiktokRunner(cliArgs, 22000);
      const res = JSON.parse(String(stdout || '').trim() || '{}');
      const publicFollowers = toFiniteNonNegInt(res.followers_count);
      if (!res.valid || publicFollowers === null) {
        const errMsg = res.error || res.status_text || 'No se pudo leer el perfil público de TikTok.';
        this._appendFollowerSampleToTarget(gt, { error: errMsg });
        this._save();
        return {
          ok: false,
          error: errMsg,
          target: this._normalizeGrowthTargetRecord(gt, gt),
          prevFollowers,
          delta: 0
        };
      }
      this._appendFollowerSampleToTarget(gt, {
        followers: publicFollowers,
        likes: toFiniteNonNegInt(res.likes_count),
        videos: toFiniteNonNegInt(res.videos_count),
        following: toFiniteNonNegInt(res.following_count),
        error: ''
      });
      this._save();
      return {
        ok: true,
        stats: res,
        target: this._normalizeGrowthTargetRecord(gt, gt),
        prevFollowers,
        delta: (gt.currentFollowers || 0) - prevFollowers
      };
    } catch (err) {
      const errMsg = err.message || 'Error consultando perfil de TikTok';
      this._appendFollowerSampleToTarget(gt, { error: errMsg });
      this._save();
      return {
        ok: false,
        error: errMsg,
        target: this._normalizeGrowthTargetRecord(gt, gt),
        prevFollowers,
        delta: 0
      };
    }
  }

  updateGrowthTargetAutopilot(id, patch = {}) {
    if (!Array.isArray(this.data.growthTargets)) return null;
    const idx = this.data.growthTargets.findIndex((g) => g.id === id);
    if (idx === -1) throw new Error('Campaña no encontrada.');
    const cur = this.data.growthTargets[idx];
    const nextAutopilot = this._normalizeGrowthAutopilot(patch, cur.autopilot);
    const updated = this._normalizeGrowthTargetRecord(
      { ...cur, autopilot: nextAutopilot },
      cur
    );
    this.data.growthTargets[idx] = updated;
    this._save();
    return { ...updated, autopilot: { ...updated.autopilot } };
  }

  updateGrowthTargetStudioAudit(id, studioAudit = null) {
    if (!Array.isArray(this.data.growthTargets)) return null;
    const idx = this.data.growthTargets.findIndex((g) => g.id === id);
    if (idx === -1) throw new Error('Campaña no encontrada.');
    const cur = this.data.growthTargets[idx];
    const updated = this._normalizeGrowthTargetRecord(
      { ...cur, studioAudit },
      cur
    );
    this.data.growthTargets[idx] = updated;
    this._save();
    return { ...updated };
  }

  listGrowthTargets() {
    if (!Array.isArray(this.data.growthTargets)) this.data.growthTargets = [];
    return this.data.growthTargets.map((gt) => this._normalizeGrowthTargetRecord(gt, gt));
  }

  getGrowthTarget(id) {
    const gt = (this.data.growthTargets || []).find((g) => g.id === id);
    return gt ? this._normalizeGrowthTargetRecord(gt, gt) : null;
  }

  upsertGrowthTarget(payload = {}, existingId = null) {
    if (!Array.isArray(this.data.growthTargets)) this.data.growthTargets = [];
    const targetId = existingId || payload.id || null;
    const existingIdx = targetId ? this.data.growthTargets.findIndex((g) => g.id === targetId) : -1;
    if (existingIdx !== -1) {
      const updated = this._normalizeGrowthTargetRecord(payload, this.data.growthTargets[existingIdx]);
      this.data.growthTargets[existingIdx] = updated;
      this._save();
      return { ...updated };
    }

    const incomingHandle = cleanHandle(payload.handle || '').toLowerCase();
    const dupIdx = incomingHandle
      ? this.data.growthTargets.findIndex((g) => g.handle.toLowerCase() === incomingHandle)
      : -1;
    if (dupIdx !== -1) {
      const merged = this._normalizeGrowthTargetRecord(payload, this.data.growthTargets[dupIdx]);
      this.data.growthTargets[dupIdx] = merged;
      this._save();
      return { ...merged };
    }

    const created = this._normalizeGrowthTargetRecord(payload, null);
    this.data.growthTargets.unshift(created);
    this._save();
    return { ...created };
  }

  adjustGrowthTargetStats(idOrHandle, updates = {}) {
    if (!Array.isArray(this.data.growthTargets)) return null;
    const key = String(idOrHandle || '').trim();
    const clean = cleanHandle(key).toLowerCase();
    const gt = this.data.growthTargets.find((g) => g.id === key || (clean && g.handle.toLowerCase() === clean));
    if (!gt) return null;

    if (updates.followersAbsolute !== undefined && updates.followersAbsolute !== null) {
      const abs = Number(updates.followersAbsolute);
      if (Number.isFinite(abs) && abs >= 0) gt.currentFollowers = Math.floor(abs);
    }
    if (Number.isFinite(Number(updates.followersDelta)) && Number(updates.followersDelta) !== 0) {
      gt.currentFollowers = Math.max(0, gt.currentFollowers + Math.trunc(Number(updates.followersDelta)));
    }
    if (Number.isFinite(Number(updates.liveFollowsDelta)) && Number(updates.liveFollowsDelta) !== 0) {
      gt.liveFollowsGained = Math.max(0, (gt.liveFollowsGained || 0) + Math.trunc(Number(updates.liveFollowsDelta)));
    }
    if (Number.isFinite(Number(updates.clipsGeneratedDelta)) && Number(updates.clipsGeneratedDelta) !== 0) {
      gt.clipsGenerated = Math.max(0, (gt.clipsGenerated || 0) + Math.trunc(Number(updates.clipsGeneratedDelta)));
    }
    if (Number.isFinite(Number(updates.clipsPostedDelta)) && Number(updates.clipsPostedDelta) !== 0) {
      gt.clipsPosted = Math.max(0, (gt.clipsPosted || 0) + Math.trunc(Number(updates.clipsPostedDelta)));
    }
    if (updates.canGoLive !== undefined && updates.canGoLive !== null) {
      gt.canGoLive = Boolean(updates.canGoLive);
      if (gt.canGoLive) {
        if (!gt.unlockedAt) gt.unlockedAt = new Date().toISOString();
      } else {
        gt.unlockedAt = null;
      }
    }
    gt.lastCheckedAt = new Date().toISOString();
    this._save();
    return { ...gt };
  }

  deleteGrowthTarget(id) {
    if (!Array.isArray(this.data.growthTargets)) return { deleted: false, id };
    const idx = this.data.growthTargets.findIndex((g) => g.id === id);
    if (idx === -1) throw new Error('Campaña de cuenta no encontrada.');
    this.data.growthTargets.splice(idx, 1);
    this._save();
    return { deleted: true, id };
  }

  getGrowthFunnelConfig() {
    if (!this.data.growthFunnel) {
      this.data.growthFunnel = { ...DEFAULT_GROWTH_FUNNEL };
    }
    return { ...DEFAULT_GROWTH_FUNNEL, ...this.data.growthFunnel };
  }

  updateGrowthFunnelConfig(patch = {}) {
    const cur = this.getGrowthFunnelConfig();
    const next = {
      ...cur,
      ...(patch.enabled !== undefined ? { enabled: Boolean(patch.enabled) } : {}),
      ...(patch.template !== undefined ? { template: String(patch.template || '').trim().slice(0, 220) || DEFAULT_GROWTH_FUNNEL.template } : {}),
      ...(patch.includeExistingDonation !== undefined ? { includeExistingDonation: Boolean(patch.includeExistingDonation) } : {}),
      ...(patch.celebrateFollows !== undefined ? { celebrateFollows: Boolean(patch.celebrateFollows) } : {}),
      ...(patch.autoRotateSec !== undefined ? { autoRotateSec: Math.max(12, Math.min(180, Math.floor(Number(patch.autoRotateSec) || 20))) } : {}),
      ...(patch.lastSyncedAt !== undefined ? { lastSyncedAt: patch.lastSyncedAt } : {})
    };
    this.data.growthFunnel = next;
    this._save();
    return { ...next };
  }

  // --- Voz TTS en Vivo + Co-Host IA ---
  getTtsConfig() {
    if (!this.data.ttsConfig) {
      this.data.ttsConfig = { ...DEFAULT_TTS_CONFIG };
    }
    return {
      ...DEFAULT_TTS_CONFIG,
      ...this.data.ttsConfig,
      blockedWords: Array.isArray(this.data.ttsConfig.blockedWords) ? [...this.data.ttsConfig.blockedWords] : []
    };
  }

  updateTtsConfig(patch = {}) {
    const cur = this.getTtsConfig();
    const rateRaw = String(patch.rate ?? cur.rate ?? '+4%').trim();
    const rate = /^[+-]?\d{1,2}%$/.test(rateRaw) ? (rateRaw.startsWith('+') || rateRaw.startsWith('-') ? rateRaw : `+${rateRaw}`) : '+4%';
    const blockedWords = patch.blockedWords !== undefined
      ? this._normalizeStringList(patch.blockedWords, cur.blockedWords, { maxItems: 60, maxLen: 40 })
      : cur.blockedWords;
    const next = {
      ...cur,
      ...(patch.enabled !== undefined ? { enabled: Boolean(patch.enabled) } : {}),
      ...(patch.voice !== undefined ? { voice: String(patch.voice || 'qwen3:ryan').trim().slice(0, 64) || 'qwen3:ryan' } : {}),
      rate,
      ...(patch.volumePct !== undefined ? { volumePct: Math.max(10, Math.min(100, Math.round(Number.isFinite(Number(patch.volumePct)) ? Number(patch.volumePct) : 90))) } : {}),
      ...(patch.duckMusicPct !== undefined ? { duckMusicPct: Math.max(0, Math.min(100, Math.round(Number.isFinite(Number(patch.duckMusicPct)) ? Number(patch.duckMusicPct) : 35))) } : {}),
      ...(patch.speakGifts !== undefined ? { speakGifts: Boolean(patch.speakGifts) } : {}),
      ...(patch.minGiftCoins !== undefined ? { minGiftCoins: Math.max(1, Math.min(100000, Math.floor(Number(patch.minGiftCoins) || 1))) } : {}),
      ...(patch.speakFollows !== undefined ? { speakFollows: Boolean(patch.speakFollows) } : {}),
      ...(patch.speakChatCommand !== undefined ? { speakChatCommand: String(patch.speakChatCommand || '').trim().slice(0, 20) } : {}),
      ...(patch.speakAllChat !== undefined ? { speakAllChat: Boolean(patch.speakAllChat) } : {}),
      ...(patch.aiCoHostEnabled !== undefined ? { aiCoHostEnabled: Boolean(patch.aiCoHostEnabled) } : {}),
      ...(patch.aiPersona !== undefined ? { aiPersona: String(patch.aiPersona || '').trim().slice(0, 200) || DEFAULT_TTS_CONFIG.aiPersona } : {}),
      ...(patch.cooldownSec !== undefined ? { cooldownSec: Math.max(1, Math.min(120, Math.floor(Number(patch.cooldownSec) || 5))) } : {}),
      ...(patch.maxQueue !== undefined ? { maxQueue: Math.max(1, Math.min(25, Math.floor(Number(patch.maxQueue) || 8))) } : {}),
      blockedWords,
      ...(patch.giftTemplate !== undefined ? { giftTemplate: String(patch.giftTemplate || '').trim().slice(0, 140) || DEFAULT_TTS_CONFIG.giftTemplate } : {}),
      ...(patch.followTemplate !== undefined ? { followTemplate: String(patch.followTemplate || '').trim().slice(0, 140) || DEFAULT_TTS_CONFIG.followTemplate } : {}),
      ...(patch.chatTemplate !== undefined ? { chatTemplate: String(patch.chatTemplate || '').trim().slice(0, 140) || DEFAULT_TTS_CONFIG.chatTemplate } : {})
    };
    this.data.ttsConfig = next;
    this._save();
    return { ...next, blockedWords: [...next.blockedWords] };
  }

  // --- VPN Watchdog / Auto-Failover ---
  getVpnWatchdogConfig() {
    if (!this.data.vpnWatchdog) {
      this.data.vpnWatchdog = { ...DEFAULT_VPN_WATCHDOG };
    }
    return { ...DEFAULT_VPN_WATCHDOG, ...this.data.vpnWatchdog };
  }

  updateVpnWatchdogConfig(patch = {}) {
    const cur = this.getVpnWatchdogConfig();
    const next = {
      ...cur,
      ...(patch.enabled !== undefined ? { enabled: Boolean(patch.enabled) } : {}),
      ...(patch.checkIntervalSec !== undefined ? { checkIntervalSec: Math.max(20, Math.min(300, Math.floor(Number(patch.checkIntervalSec) || 45))) } : {}),
      ...(patch.failThreshold !== undefined ? { failThreshold: Math.max(1, Math.min(10, Math.floor(Number(patch.failThreshold) || 2))) } : {}),
      ...(patch.cooldownSec !== undefined ? { cooldownSec: Math.max(30, Math.min(1800, Math.floor(Number(patch.cooldownSec) || 120))) } : {})
    };
    this.data.vpnWatchdog = next;
    this._save();
    return { ...next };
  }

  // --- Programador de Directos 24/7 ---
  _normalizeLiveSchedule(raw = {}, existing = null) {
    const base = existing || {};
    const timeRe = /^([01]\d|2[0-3]):([0-5]\d)$/;
    const startTime = String(raw.startTime ?? base.startTime ?? '18:00').trim();
    const endTime = String(raw.endTime ?? base.endTime ?? '23:00').trim();
    if (!timeRe.test(startTime) || !timeRe.test(endTime)) {
      throw new Error('Horario inválido (usa formato HH:MM, ej. 18:00).');
    }
    if (startTime === endTime) {
      throw new Error('La hora de inicio y fin no pueden ser iguales.');
    }
    const accountId = String(raw.accountId ?? base.accountId ?? '').trim();
    if (!accountId) throw new Error('Selecciona una cuenta destino para el directo programado.');
    const mode = ['dance_party', 'roblox_live', 'vertical_blur', 'vertical_crop', 'horizontal', 'copy'].includes(raw.mode ?? base.mode)
      ? (raw.mode ?? base.mode)
      : 'dance_party';
    const sourceUrl = String(raw.sourceUrl ?? base.sourceUrl ?? '').trim();
    if (!['dance_party', 'roblox_live'].includes(mode) && !/^https?:\/\//i.test(sourceUrl)) {
      throw new Error('Para retransmitir URL necesitas indicar una URL válida (https://...).');
    }
    const rawDays = Array.isArray(raw.daysOfWeek) ? raw.daysOfWeek : (Array.isArray(base.daysOfWeek) ? base.daysOfWeek : [0, 1, 2, 3, 4, 5, 6]);
    const daysOfWeek = [...new Set(rawDays.map((d) => Number(d)).filter((d) => Number.isInteger(d) && d >= 0 && d <= 6))].sort((a, b) => a - b);
    const extraAccountIds = Array.isArray(raw.extraAccountIds)
      ? raw.extraAccountIds.map((x) => String(x || '').trim()).filter((x) => x && x !== accountId).slice(0, 4)
      : (Array.isArray(base.extraAccountIds) ? base.extraAccountIds : []);
    const quality = ['480p30', '720p30', '1080p30', '1080p60'].includes(raw.quality ?? base.quality) ? (raw.quality ?? base.quality) : '1080p30';

    return {
      id: base.id || `sched-${Date.now().toString(36)}-${crypto.randomBytes(2).toString('hex')}`,
      name: String(raw.name ?? base.name ?? 'Directo Programado').trim().slice(0, 60) || 'Directo Programado',
      enabled: raw.enabled !== undefined ? Boolean(raw.enabled) : (base.enabled !== undefined ? Boolean(base.enabled) : true),
      accountId,
      extraAccountIds,
      mode,
      sourceUrl,
      tiktokTitle: String(raw.tiktokTitle ?? base.tiktokTitle ?? 'En Vivo 24/7 | Projecto 9x').trim().slice(0, 120),
      topicId: String(raw.topicId ?? base.topicId ?? '5').trim(),
      quality,
      danceStyle: String(raw.danceStyle ?? base.danceStyle ?? 'arena_royale').trim().slice(0, 40),
      startTime,
      endTime,
      daysOfWeek: daysOfWeek.length ? daysOfWeek : [0, 1, 2, 3, 4, 5, 6],
      activeStreamId: raw.activeStreamId !== undefined ? (raw.activeStreamId || null) : (base.activeStreamId || null),
      lastStartedAt: raw.lastStartedAt !== undefined ? raw.lastStartedAt : (base.lastStartedAt || null),
      lastStoppedAt: raw.lastStoppedAt !== undefined ? raw.lastStoppedAt : (base.lastStoppedAt || null),
      lastError: raw.lastError !== undefined ? String(raw.lastError || '').slice(0, 240) : (base.lastError || ''),
      createdAt: base.createdAt || new Date().toISOString()
    };
  }

  listLiveSchedules() {
    if (!Array.isArray(this.data.liveSchedules)) this.data.liveSchedules = [];
    return this.data.liveSchedules.map((s) => ({ ...s, daysOfWeek: [...(s.daysOfWeek || [])], extraAccountIds: [...(s.extraAccountIds || [])] }));
  }

  upsertLiveSchedule(payload = {}, existingId = null) {
    if (!Array.isArray(this.data.liveSchedules)) this.data.liveSchedules = [];
    const targetId = existingId || payload.id || null;
    const idx = targetId ? this.data.liveSchedules.findIndex((s) => s.id === targetId) : -1;
    if (idx !== -1) {
      const updated = this._normalizeLiveSchedule(payload, this.data.liveSchedules[idx]);
      this.data.liveSchedules[idx] = updated;
      this._save();
      return { ...updated };
    }
    const created = this._normalizeLiveSchedule(payload, null);
    this.data.liveSchedules.unshift(created);
    this._save();
    return { ...created };
  }

  deleteLiveSchedule(id) {
    if (!Array.isArray(this.data.liveSchedules)) return { deleted: false, id };
    const idx = this.data.liveSchedules.findIndex((s) => s.id === id);
    if (idx === -1) throw new Error('Horario programado no encontrado.');
    this.data.liveSchedules.splice(idx, 1);
    this._save();
    return { deleted: true, id };
  }

  // --- Salud global de cookies ---
  getCookieHealthSummary() {
    const accounts = this.listAccountsSafe().filter((a) => a.platform === 'tiktok');
    let ok = 0;
    let expiringSoon = 0;
    let expired = 0;
    let missing = 0;
    const issues = [];
    for (const acc of accounts) {
      if (acc.authType === 'manual') {
        ok += 1;
        continue;
      }
      if (acc.authType === 'streamlabs') {
        if (acc.hasStreamlabsToken) ok += 1;
        else { missing += 1; issues.push({ id: acc.id, name: acc.name, status: 'missing', message: 'Sin token Streamlabs' }); }
        continue;
      }
      if (!acc.hasCookies || !acc.cookiesMeta) {
        missing += 1;
        issues.push({ id: acc.id, name: acc.name, status: 'missing', message: 'Sin cookies.json' });
      } else if (acc.cookiesMeta.health === 'expired') {
        expired += 1;
        issues.push({ id: acc.id, name: acc.name, status: 'expired', message: 'Cookies vencidas o sin sessionid' });
      } else if (acc.cookiesMeta.health === 'expiring_soon') {
        expiringSoon += 1;
        issues.push({ id: acc.id, name: acc.name, status: 'expiring_soon', message: `Caducan en ${acc.cookiesMeta.daysLeft}d` });
      } else {
        ok += 1;
      }
    }
    return { total: accounts.length, ok, expiringSoon, expired, missing, issues };
  }

  // --- Backup / Restore seguro (sin exponer PIN ni stream keys) ---
  exportSafeBackup() {
    return {
      schema: 'projecto-9x-backup-v1',
      exportedAt: new Date().toISOString(),
      donationDefaults: this.getDonationDefaults(),
      autoMonitors: this.listMonitors(),
      radarCreators: this.listRadar(),
      growthTargets: this.listGrowthTargets(),
      growthFunnel: this.getGrowthFunnelConfig(),
      liveSchedules: this.listLiveSchedules(),
      ttsConfig: this.getTtsConfig(),
      vpnWatchdog: this.getVpnWatchdogConfig(),
      alertsConfig: {
        ...this.getAlertsConfig(),
        eulerSignApiKey: ''
      }
    };
  }

  importSafeBackup(bundle = {}) {
    if (!bundle || typeof bundle !== 'object' || bundle.schema !== 'projecto-9x-backup-v1') {
      throw new Error('Archivo de respaldo inválido (se esperaba schema projecto-9x-backup-v1).');
    }
    // Pre-validar arrays estrictos antes de mutar/guardar parcialmente el estado
    const nextGrowthTargets = Array.isArray(bundle.growthTargets)
      ? bundle.growthTargets.map((gt) => this._normalizeGrowthTargetRecord(gt, null))
      : null;
    const nextLiveSchedules = Array.isArray(bundle.liveSchedules)
      ? bundle.liveSchedules.map((s) => this._normalizeLiveSchedule({ ...s, activeStreamId: null }, null))
      : null;

    const restored = [];
    if (bundle.donationDefaults && typeof bundle.donationDefaults === 'object') {
      this.updateDonationDefaults(bundle.donationDefaults);
      restored.push('donationDefaults');
    }
    if (bundle.growthFunnel && typeof bundle.growthFunnel === 'object') {
      this.updateGrowthFunnelConfig(bundle.growthFunnel);
      restored.push('growthFunnel');
    }
    if (nextGrowthTargets !== null) {
      this.data.growthTargets = nextGrowthTargets;
      restored.push(`growthTargets(${this.data.growthTargets.length})`);
    }
    if (nextLiveSchedules !== null) {
      this.data.liveSchedules = nextLiveSchedules;
      restored.push(`liveSchedules(${this.data.liveSchedules.length})`);
    }
    if (bundle.ttsConfig && typeof bundle.ttsConfig === 'object') {
      this.updateTtsConfig(bundle.ttsConfig);
      restored.push('ttsConfig');
    }
    if (bundle.vpnWatchdog && typeof bundle.vpnWatchdog === 'object') {
      this.updateVpnWatchdogConfig(bundle.vpnWatchdog);
      restored.push('vpnWatchdog');
    }
    if (bundle.alertsConfig && typeof bundle.alertsConfig === 'object') {
      const safeAlerts = { ...bundle.alertsConfig };
      delete safeAlerts.eulerSignApiKey;
      this.updateAlertsConfig(safeAlerts);
      restored.push('alertsConfig');
    }
    if (Array.isArray(bundle.radarCreators)) {
      this.data.radarCreators = bundle.radarCreators
        .filter((r) => r && typeof r === 'object' && r.handle && r.channelUrl)
        .slice(0, 60);
      restored.push(`radarCreators(${this.data.radarCreators.length})`);
    }
    if (Array.isArray(bundle.autoMonitors)) {
      this.data.autoMonitors = bundle.autoMonitors
        .filter((m) => m && typeof m === 'object' && m.id && m.channelUrl)
        .slice(0, 30)
        .map((m) => {
          const alertsEnabled = normalizeMonitorAlertsEnabled(m);
          return { ...m, alertsEnabled, alerts: { enabled: alertsEnabled } };
        });
      restored.push(`autoMonitors(${this.data.autoMonitors.length})`);
    }
    this._save();
    return { restored };
  }
}
