import crypto from 'crypto';
import dns from 'dns/promises';
import { execFile } from 'child_process';
import { EventEmitter } from 'events';
import fs from 'fs';
import net from 'net';
import path from 'path';
import { fileURLToPath } from 'url';
import util from 'util';
import { TikTokLiveConnection, WebcastEvent, ControlEvent, SignConfig } from 'tiktok-live-connector';
import { atomicWriteFileSync, cleanHandle } from './utils.js';

const execFileAsync = util.promisify(execFile);
const __filename = fileURLToPath(import.meta.url);
const __dirname = path.dirname(__filename);

const ALERTS_DIR = path.join(__dirname, 'alerts');
const GIFS_DIR = path.join(ALERTS_DIR, 'gifs');
const CACHE_DIR = path.join(ALERTS_DIR, 'cache');
const SOUNDS_DIR = path.join(ALERTS_DIR, 'sounds');
const FONT_PATH = '/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf';
const OVERLAY_FPS = 8;
const MAX_BURN_IN_SIZE_PX = 220;
const MAX_GIF_BYTES = 8 * 1024 * 1024;
const SEARCH_UA = 'Projecto9x/2.5 (+https://github.com/hades)';

function isPrivateOrReservedIp(ip) {
  const clean = String(ip || '').toLowerCase();
  if (clean.startsWith('::ffff:')) {
    return isPrivateOrReservedIp(clean.slice(7));
  }
  const v = net.isIP(clean);
  if (v === 4) {
    const parts = clean.split('.').map(Number);
    const [a, b] = parts;
    if (a === 0 || a === 10 || a === 127) return true;
    if (a === 169 && b === 254) return true;
    if (a === 172 && b >= 16 && b <= 31) return true;
    if (a === 192 && b === 168) return true;
    if (a === 100 && b >= 64 && b <= 127) return true;
    if (a >= 224) return true;
    return false;
  }
  if (v === 6) {
    return clean === '::' || clean === '::1' || clean.startsWith('fc') || clean.startsWith('fd') || clean.startsWith('fe8') || clean.startsWith('fe9') || clean.startsWith('fea') || clean.startsWith('feb');
  }
  return true;
}

async function assertSafePublicHttpUrl(rawUrl) {
  let parsed;
  try {
    parsed = new URL(String(rawUrl || '').trim());
  } catch {
    throw new Error('URL de GIF inválida.');
  }
  if (!['http:', 'https:'].includes(parsed.protocol)) {
    throw new Error('Solo se permiten URLs http:// o https://.');
  }
  const host = parsed.hostname.toLowerCase().replace(/^\[|\]$/g, '');
  if (!host || host === 'localhost' || host.endsWith('.local') || host.endsWith('.internal')) {
    throw new Error('Host no permitido.');
  }
  if (net.isIP(host)) {
    if (isPrivateOrReservedIp(host)) throw new Error('IP privada/reservada no permitida.');
    return parsed.toString();
  }
  const addrs = await dns.lookup(host, { all: true });
  if (!addrs || addrs.length === 0 || addrs.some((a) => isPrivateOrReservedIp(a.address))) {
    throw new Error('El destino resuelve a una red privada o no válida.');
  }
  return parsed.toString();
}

function detectImageExtension(contentType = '', buf = null, rawUrl = '') {
  if (buf && buf.length >= 12) {
    const head = buf.subarray(0, 6).toString('ascii');
    if (head === 'GIF87a' || head === 'GIF89a') return '.gif';
    if (buf.subarray(0, 4).toString('ascii') === 'RIFF' && buf.subarray(8, 12).toString('ascii') === 'WEBP') return '.webp';
    if (buf[0] === 0x89 && buf[1] === 0x50 && buf[2] === 0x4e && buf[3] === 0x47) return '.png';
  }
  const ct = String(contentType || '').toLowerCase();
  if (ct.includes('gif')) return '.gif';
  if (ct.includes('webp')) return '.webp';
  if (ct.includes('png')) return '.png';
  const m = String(rawUrl || '').split(/[?#]/)[0].match(/\.(gif|webp|png|apng)$/i);
  return m ? `.${m[1].toLowerCase()}` : '.gif';
}

const BUILTIN_GIFS = [
  {
    id: 'builtin-hype-fire',
    name: '🔥 Hype Fuego',
    filename: 'builtin_hype_fire.gif',
    label: 'HYPE!',
    rExpr: "if(lt(hypot(X-80,Y-80),48+12*sin(2*PI*T/1.5)),255,0)",
    gExpr: "if(lt(hypot(X-80,Y-80),48+12*sin(2*PI*T/1.5)),95+70*cos(2*PI*T/1.5),0)",
    bExpr: "if(lt(hypot(X-80,Y-80),48+12*sin(2*PI*T/1.5)),20,0)"
  },
  {
    id: 'builtin-star-neon',
    name: '⭐ Estrella Neón',
    filename: 'builtin_star_neon.gif',
    label: 'TOP!',
    rExpr: "if(lt(hypot(X-80,Y-80),46+10*sin(2*PI*T/1.2)),20,0)",
    gExpr: "if(lt(hypot(X-80,Y-80),46+10*sin(2*PI*T/1.2)),215+35*sin(2*PI*T/1.2),0)",
    bExpr: "if(lt(hypot(X-80,Y-80),46+10*sin(2*PI*T/1.2)),255,0)"
  },
  {
    id: 'builtin-heart-gamer',
    name: '💖 Corazón Live',
    filename: 'builtin_heart_gamer.gif',
    label: 'LOVE!',
    rExpr: "if(lt(hypot(X-80,Y-80),48+11*cos(2*PI*T/1.3)),254,0)",
    gExpr: "if(lt(hypot(X-80,Y-80),48+11*cos(2*PI*T/1.3)),44+40*sin(2*PI*T/1.3),0)",
    bExpr: "if(lt(hypot(X-80,Y-80),48+11*cos(2*PI*T/1.3)),135,0)"
  },
  {
    id: 'builtin-wave-hola',
    name: '👋 Saludo Hola',
    filename: 'builtin_wave_hola.gif',
    label: 'HOLA!',
    rExpr: "if(lt(hypot(X-80,Y-80),46+10*cos(2*PI*T/1.4)),30+120*abs(sin(2*PI*T/1.4)),0)",
    gExpr: "if(lt(hypot(X-80,Y-80),46+10*cos(2*PI*T/1.4)),230,0)",
    bExpr: "if(lt(hypot(X-80,Y-80),46+10*cos(2*PI*T/1.4)),120,0)"
  }
];

function extractUserAvatarUrl(data) {
  const u = data?.user || {};
  const candidates = [
    data?.profilePictureUrl,
    u.profilePictureUrl,
    u.avatarThumb?.urlList?.[0],
    u.avatarMedium?.urlList?.[0],
    u.avatarLarge?.urlList?.[0],
    u.avatarThumb?.url?.[0],
    u.avatarLarge?.url?.[0]
  ];
  for (const url of candidates) {
    if (typeof url === 'string' && /^https?:\/\//i.test(url.trim())) {
      return url.trim();
    }
  }
  return '';
}

function sanitizeBasename(name, fallbackExt = '.gif') {
  const raw = String(name || 'alert').trim();
  const extMatch = raw.match(/\.[a-zA-Z0-9]{1,8}$/);
  const ext = (extMatch ? extMatch[0].toLowerCase() : fallbackExt).replace(/[^a-z0-9.]/g, '');
  const base = raw
    .replace(/\.[a-zA-Z0-9]{1,8}$/, '')
    .toLowerCase()
    .replace(/[^a-z0-9_-]+/g, '_')
    .replace(/^_+|_+$/g, '')
    .slice(0, 48) || 'asset';
  return `${base}${ext}`;
}

export function formatAlertCaption(template, user, text, maxLen = 78) {
  const safeUser = String(user || 'viewer').replace(/[\r\n\x00]/g, ' ').trim().slice(0, 28);
  const safeText = String(text || '').replace(/[\r\n\x00]/g, ' ').replace(/\s+/g, ' ').trim().slice(0, 56);
  const rendered = String(template || '@{user}: {text}')
    .replace(/\{user\}/gi, () => safeUser)
    .replace(/\{text\}/gi, () => safeText)
    .trim();
  const clipped = rendered.length > maxLen ? `${rendered.slice(0, maxLen - 1)}…` : rendered;

  // Ajuste de línea compacto para drawtext centrado
  const words = clipped.split(' ');
  const lines = [];
  let line = '';
  for (const w of words) {
    if (!line) line = w;
    else if (line.length + 1 + w.length <= 28) line += ` ${w}`;
    else {
      lines.push(line);
      line = w;
    }
  }
  if (line) lines.push(line);
  return lines.slice(0, 3).join('\n');
}

export class AlertEngine extends EventEmitter {
  constructor({ store, manager }) {
    super();
    this.store = store;
    this.manager = manager;
    this.isDestroyed = false;

    fs.mkdirSync(GIFS_DIR, { recursive: true });
    fs.mkdirSync(CACHE_DIR, { recursive: true });
    fs.mkdirSync(SOUNDS_DIR, { recursive: true });

    // Estado de alertas por targetKey ('live-1', ..., 'preview')
    this.queues = new Map();
    this.activeAlerts = new Map();
    this.activeTimers = new Map();
    this.globalCooldownAt = new Map();
    this.userCooldownAt = new Map();
    this.lastGifByTarget = new Map();
    this.roundRobinIdxByTarget = new Map();

    // Caché en memoria de frames RGBA decodificados: key = `${gifId}:${sizePx}` -> { frames, width, height, fps }
    this.rgbaMemCache = new Map();
    this.rgbaBuildInFlight = new Map();

    // Feeders activos de FFmpeg por streamId
    this.streamFeeders = new Map();

    // Listeners TikTok Live por targetKey ('live-1', ..., 'manual')
    this.listeners = new Map();
    this.recentMsgIds = new Set();
    this.recentChatFeed = [];

    this._bindManagerEvents();
    this._readyPromise = this._initializeBuiltins();
  }

  async ready() {
    return this._readyPromise;
  }

  _bindManagerEvents() {
    if (!this.manager) return;
    this._onManagerStreamStatus = (summary) => {
      if (this.isDestroyed) return;
      this._onStreamStatusChanged(summary);
    };
    this._onManagerStreamRemoved = ({ id }) => {
      if (this.isDestroyed) return;
      this.disconnectChat(id);
      this.clearTargetAlerts(id);
    };
    this.manager.on('stream_status', this._onManagerStreamStatus);
    this.manager.on('stream_removed', this._onManagerStreamRemoved);
  }

  async _initializeBuiltins() {
    const cfg = this.store.getAlertsConfig();
    const firstSeed = !cfg.gifs || cfg.gifs.length === 0;
    let changed = false;

    for (const item of BUILTIN_GIFS) {
      const filePath = path.join(GIFS_DIR, item.filename);
      if (!fs.existsSync(filePath)) {
        try {
          await this._generateBuiltinGif(filePath, item);
        } catch (err) {
          console.error(`[Alerts] No se pudo generar GIF base ${item.filename}:`, err.message);
          continue;
        }
      }
      if (firstSeed && !cfg.gifs.some((g) => g.id === item.id)) {
        const sizeBytes = fs.statSync(filePath).size;
        cfg.gifs.push({
          id: item.id,
          name: item.name,
          filename: item.filename,
          url: `/alerts-assets/gifs/${item.filename}`,
          enabled: true,
          builtin: true,
          sizeBytes,
          createdAt: new Date().toISOString()
        });
        changed = true;
      }
    }

    if (firstSeed && (!cfg.rules || cfg.rules.length === 0) && cfg.gifs.length >= 2) {
      cfg.rules = [
        {
          id: 'rule-hola',
          name: 'Saludo (!hola / hola)',
          enabled: true,
          matchType: 'contains',
          pattern: 'hola',
          gifId: 'builtin-wave-hola',
          poolMode: 'fixed',
          textTemplate: '👋 @{user}: {text}',
          durationSec: null,
          cooldownSec: null,
          priority: 20
        },
        {
          id: 'rule-hype',
          name: 'Fuego / Hype / GG',
          enabled: true,
          matchType: 'regex',
          pattern: '(hype|fuego|gg|go+|vamoo+s)',
          gifId: 'builtin-hype-fire',
          poolMode: 'fixed',
          textTemplate: '🔥 @{user}: {text}',
          durationSec: null,
          cooldownSec: null,
          priority: 15
        }
      ];
      changed = true;
    }

    if (changed) {
      this.store.updateAlertsConfig({ gifs: cfg.gifs, rules: cfg.rules });
    }
  }

  async _generateBuiltinGif(destPath, spec) {
    const fontArg = fs.existsSync(FONT_PATH)
      ? `,drawtext=fontfile=${FONT_PATH}:text='${spec.label}':fontcolor=white:fontsize=30:borderw=3:bordercolor=black:x=(w-text_w)/2:y=(h-text_h)/2`
      : '';
    const vf =
      `geq=r='${spec.rExpr}':g='${spec.gExpr}':b='${spec.bExpr}':` +
      `a='if(lt(hypot(X-80,Y-80),56+12*sin(2*PI*T/1.5)),255,0)'` +
      `${fontArg},split[s0][s1];[s0]palettegen=reserve_transparent=1:stats_mode=single[p];[s1][p]paletteuse=alpha_threshold=128`;

    const tmpPath = `${destPath}.tmp.gif`;
    await execFileAsync('ffmpeg', [
      '-y', '-hide_banner', '-loglevel', 'error',
      '-f', 'lavfi', '-i', 'color=c=black@0.0:s=160x160:r=12:d=1.5,format=rgba',
      '-vf', vf,
      tmpPath
    ], { timeout: 15000 });
    fs.renameSync(tmpPath, destPath);
  }

  getOverlayPublicConfig() {
    const cfg = this.store.getAlertsConfig();
    return {
      enabled: cfg.enabled,
      position: cfg.position,
      sizePx: cfg.sizePx,
      durationSec: cfg.durationSec,
      showText: cfg.showText,
      soundEnabled: cfg.soundEnabled,
      defaultSoundUrl: cfg.defaultSoundUrl
    };
  }

  listSounds() {
    try {
      return fs.readdirSync(SOUNDS_DIR)
        .filter((f) => /\.(mp3|wav|ogg|m4a|webm)$/i.test(f))
        .map((f) => ({ filename: f, url: `/alerts-assets/sounds/${encodeURIComponent(f)}` }));
    } catch {
      return [];
    }
  }

  getStatusSnapshot() {
    const listeners = [];
    for (const [key, entry] of this.listeners.entries()) {
      listeners.push({
        key,
        target: entry.target,
        roomId: entry.roomId || '',
        state: entry.state,
        lastError: entry.lastError || '',
        messageCount: entry.messageCount || 0,
        connectedAt: entry.connectedAt || null
      });
    }
    const active = {};
    for (const [k, a] of this.activeAlerts.entries()) {
      active[k] = a;
    }
    const queuedCounts = {};
    for (const [k, q] of this.queues.entries()) {
      queuedCounts[k] = q.length;
    }
    return {
      listeners,
      active,
      queuedCounts,
      recentChats: this.recentChatFeed.slice(-20)
    };
  }

  _emitStatus() {
    this.emit('alerts_status', this.getStatusSnapshot());
  }

  updateConfig(updates) {
    const prevSize = this.store.getAlertsConfig().sizePx;
    const saved = this.store.updateAlertsConfig(updates);
    if (saved.sizePx !== prevSize) {
      this.rgbaMemCache.clear();
    }
    if (updates.eulerSignApiKey !== undefined && !String(updates.eulerSignApiKey).includes('****')) {
      SignConfig.apiKey = saved.eulerSignApiKey || undefined;
    }
    this.emit('alerts_config', this.store.getAlertsConfigSafe());
    return this.store.getAlertsConfigSafe();
  }

  async _saveGifBuffer({ name, baseFilename, ext, buf, sourceUrl = '' }) {
    if (!buf || buf.length < 16) throw new Error('El archivo de imagen es inválido.');
    if (buf.length > MAX_GIF_BYTES) throw new Error('El archivo excede el máximo permitido (8 MB).');

    const cleanExt = /\.(gif|webp|png|apng)$/i.test(ext) ? ext.toLowerCase() : '.gif';
    const safeFile = `${Date.now().toString(36)}_${sanitizeBasename(baseFilename, cleanExt).replace(/\.[^.]+$/, '')}${cleanExt}`;
    const destPath = path.join(GIFS_DIR, safeFile);
    fs.writeFileSync(destPath, buf);

    const id = `gif-${Date.now().toString(36)}-${crypto.randomBytes(2).toString('hex')}`;
    const cfg = this.store.getAlertsConfig();
    const gifEntry = {
      id,
      name: String(name || baseFilename || 'GIF').trim().slice(0, 60) || 'GIF Animado',
      filename: safeFile,
      url: `/alerts-assets/gifs/${encodeURIComponent(safeFile)}`,
      enabled: true,
      builtin: false,
      sizeBytes: buf.length,
      ...(sourceUrl ? { sourceUrl } : {}),
      createdAt: new Date().toISOString()
    };

    try {
      // Pre-calentar caché RGBA para verificar que FFmpeg decodifica el archivo cleanly
      await this._ensureRgbaFrames(gifEntry, cfg.sizePx || 200);
    } catch (err) {
      try { fs.unlinkSync(destPath); } catch {}
      throw new Error(`No se pudo decodificar el GIF/imagen con FFmpeg: ${err.message}`);
    }

    const nextGifs = [...(cfg.gifs || []), gifEntry];
    this.store.updateAlertsConfig({ gifs: nextGifs });
    this.emit('alerts_config', this.store.getAlertsConfigSafe());
    return gifEntry;
  }

  async addGif({ name, filename, dataBase64 }) {
    const cleanB64 = String(dataBase64 || '').replace(/^data:[^;]+;base64,/, '');
    if (!cleanB64) throw new Error('Archivo de imagen/GIF vacío.');
    const buf = Buffer.from(cleanB64, 'base64');
    const extMatch = String(filename || '').match(/\.(gif|webp|png|apng)$/i);
    const ext = extMatch ? `.${extMatch[1].toLowerCase()}` : detectImageExtension('', buf, filename);
    if (!/\.(gif|webp|png|apng)$/i.test(ext)) {
      throw new Error('Formato no soportado. Usa .gif, .webp o .png.');
    }
    return this._saveGifBuffer({
      name: name || filename || 'GIF',
      baseFilename: filename || 'upload',
      ext,
      buf
    });
  }

  async importGifFromUrl({ url, name } = {}) {
    let currentUrl = await assertSafePublicHttpUrl(url);
    let resp = null;
    for (let hop = 0; hop < 4; hop++) {
      resp = await fetch(currentUrl, {
        headers: { 'User-Agent': SEARCH_UA, Accept: 'image/gif,image/webp,image/png,image/*,*/*' },
        redirect: 'manual',
        signal: AbortSignal.timeout(15000)
      });
      if (resp.status >= 300 && resp.status < 400) {
        const loc = resp.headers.get('location');
        if (!loc) throw new Error('Redirección sin destino válido.');
        currentUrl = await assertSafePublicHttpUrl(new URL(loc, currentUrl).toString());
        continue;
      }
      break;
    }
    if (!resp || !resp.ok) {
      throw new Error(`No se pudo descargar el GIF (HTTP ${resp?.status || 'error'}).`);
    }

    const cl = Number(resp.headers.get('content-length') || 0);
    if (cl > MAX_GIF_BYTES) {
      throw new Error('El GIF remoto supera los 8 MB permitidos.');
    }
    const contentType = resp.headers.get('content-type') || '';
    if (contentType && contentType.includes('text/html')) {
      throw new Error('La URL apunta a una página HTML, no directamente a un archivo .gif/.webp.');
    }

    const chunks = [];
    let total = 0;
    const reader = resp.body?.getReader?.();
    if (!reader) {
      const ab = await resp.arrayBuffer();
      total = ab.byteLength;
      if (total > MAX_GIF_BYTES) throw new Error('El GIF remoto supera los 8 MB.');
      chunks.push(Buffer.from(ab));
    } else {
      while (true) {
        const { done, value } = await reader.read();
        if (done) break;
        total += value.byteLength;
        if (total > MAX_GIF_BYTES) {
          try { await reader.cancel(); } catch {}
          throw new Error('El GIF remoto supera los 8 MB permitidos.');
        }
        chunks.push(Buffer.from(value));
      }
    }

    const buf = Buffer.concat(chunks, total);
    const ext = detectImageExtension(contentType, buf, currentUrl);
    const rawTail = currentUrl.split('/').pop() || 'online_gif';
    let urlTail = rawTail;
    try { urlTail = decodeURIComponent(rawTail); } catch {}
    urlTail = urlTail.split(/[?#]/)[0];
    return this._saveGifBuffer({
      name: name || urlTail.replace(/\.[^.]+$/, '') || 'GIF Online',
      baseFilename: urlTail || 'online_gif',
      ext,
      buf,
      sourceUrl: currentUrl
    });
  }

  async searchOnlineGifs({ query = '', source = 'all', limit = 18 } = {}) {
    const cleanQ = String(query || '').trim().slice(0, 80);
    const maxItems = Math.max(4, Math.min(30, Number(limit) || 18));
    const provider = ['all', '7tv', 'ffz', 'nekos', 'wikimedia'].includes(source) ? source : 'all';

    const fetch7tv = async (count) => {
      const gql = 'query SearchEmotes($query: String!, $limit: Int) { emotes(query: $query, limit: $limit, filter: { animated: true }) { items { id name host { url files { name width height format } } } } }';
      const resp = await fetch('https://7tv.io/v3/gql', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json', 'User-Agent': SEARCH_UA },
        body: JSON.stringify({ query: gql, variables: { query: cleanQ, limit: count } }),
        signal: AbortSignal.timeout(7000)
      });
      if (!resp.ok) throw new Error(`7TV HTTP ${resp.status}`);
      const json = await resp.json();
      const items = json?.data?.emotes?.items || [];
      return items.map((em) => {
        const base = String(em?.host?.url || '').replace(/^\/\//, 'https://');
        const files = em?.host?.files || [];
        const gif4 = files.find((f) => f.name === '4x.gif') || files.find((f) => f.name === '3x.gif') || files.find((f) => f.format === 'GIF');
        const webp4 = files.find((f) => f.name === '4x.webp') || files.find((f) => f.format === 'WEBP');
        const chosen = gif4 || webp4;
        if (!base || !chosen) return null;
        const preview = files.find((f) => f.name === '2x.gif') || files.find((f) => f.name === '2x.webp') || chosen;
        return {
          id: `7tv-${em.id}`,
          title: em.name || 'Emote 7TV',
          url: `${base}/${chosen.name}`,
          previewUrl: `${base}/${preview.name}`,
          width: chosen.width || 128,
          height: chosen.height || 128,
          source: '7TV'
        };
      }).filter(Boolean);
    };

    const fetchFfz = async (count) => {
      const q = cleanQ || 'dance';
      const resp = await fetch(`https://api.frankerfacez.com/v1/emotes?q=${encodeURIComponent(q)}&animated=true&per_page=${count}`, {
        headers: { 'User-Agent': SEARCH_UA },
        signal: AbortSignal.timeout(7000)
      });
      if (!resp.ok) throw new Error(`FFZ HTTP ${resp.status}`);
      const json = await resp.json();
      const normUrl = (u) => (String(u || '').startsWith('//') ? `https:${u}` : String(u || ''));
      return (json?.emoticons || []).map((em) => {
        const anim = em?.animated || {};
        const url = normUrl(anim['4'] || anim['2'] || anim['1']);
        if (!url) return null;
        const preview = normUrl(anim['2'] || anim['1'] || url);
        return {
          id: `ffz-${em.id}`,
          title: em.name || 'FFZ Emote',
          url,
          previewUrl: preview,
          width: (em.width || 32) * 4,
          height: (em.height || 32) * 4,
          source: 'FFZ'
        };
      }).filter(Boolean);
    };

    const fetchNekos = async (count) => {
      const endpoint = cleanQ
        ? `https://nekos.best/api/v2/search?query=${encodeURIComponent(cleanQ)}&type=2&amount=${Math.min(15, count)}`
        : `https://nekos.best/api/v2/wave?amount=${Math.min(10, count)}`;
      const resp = await fetch(endpoint, {
        headers: { 'User-Agent': SEARCH_UA },
        signal: AbortSignal.timeout(7000)
      });
      if (!resp.ok) throw new Error(`Nekos HTTP ${resp.status}`);
      const json = await resp.json();
      return (json?.results || []).map((it, idx) => ({
        id: `nekos-${idx}-${path.basename(String(it.url || '').split('?')[0])}`,
        title: it.anime_name || cleanQ || 'Anime GIF',
        url: it.url,
        previewUrl: it.url,
        width: it.dimensions?.width || 320,
        height: it.dimensions?.height || 200,
        source: 'AnimeGIF'
      })).filter((x) => x.url);
    };

    const fetchWikimedia = async (count) => {
      const term = `${cleanQ || 'fire'} filemime:image/gif`;
      const apiUrl = `https://commons.wikimedia.org/w/api.php?action=query&generator=search&gsrnamespace=6&gsrsearch=${encodeURIComponent(term)}&gsrlimit=${count}&prop=imageinfo&iiprop=url|mime|size&format=json`;
      const resp = await fetch(apiUrl, {
        headers: { 'User-Agent': SEARCH_UA },
        signal: AbortSignal.timeout(7000)
      });
      if (!resp.ok) throw new Error(`Wikimedia HTTP ${resp.status}`);
      const json = await resp.json();
      const pages = Object.values(json?.query?.pages || {});
      return pages.map((p) => {
        const info = p?.imageinfo?.[0];
        if (!info || info.mime !== 'image/gif' || !info.url || (info.size || 0) > MAX_GIF_BYTES) return null;
        const cleanTitle = String(p.title || 'Wikimedia GIF').replace(/^File:/i, '').replace(/\.gif$/i, '');
        const cleanUrl = info.url.split('?')[0];
        return {
          id: `wm-${p.pageid}`,
          title: cleanTitle.slice(0, 50),
          url: cleanUrl,
          previewUrl: cleanUrl,
          width: info.width || 240,
          height: info.height || 240,
          source: 'Wikimedia'
        };
      }).filter(Boolean);
    };

    if (provider === '7tv') return (await fetch7tv(maxItems)).slice(0, maxItems);
    if (provider === 'ffz') return (await fetchFfz(maxItems)).slice(0, maxItems);
    if (provider === 'nekos') return (await fetchNekos(maxItems)).slice(0, maxItems);
    if (provider === 'wikimedia') return (await fetchWikimedia(maxItems)).slice(0, maxItems);

    // Modo 'all': combinar resultados en paralelo sin fallar si un proveedor tarda
    const perSource = Math.max(6, Math.ceil(maxItems / 2));
    const settled = await Promise.allSettled([
      fetch7tv(perSource),
      fetchFfz(perSource),
      fetchNekos(Math.min(8, perSource))
    ]);
    const lists = settled.map((s) => (s.status === 'fulfilled' ? s.value : []));
    const merged = [];
    const seenUrls = new Set();
    let idx = 0;
    while (merged.length < maxItems) {
      let pushed = false;
      for (const list of lists) {
        if (idx < list.length) {
          const item = list[idx];
          if (!seenUrls.has(item.url)) {
            seenUrls.add(item.url);
            merged.push(item);
            if (merged.length >= maxItems) break;
          }
          pushed = true;
        }
      }
      if (!pushed) break;
      idx += 1;
    }
    return merged;
  }

  updateGif(id, updates = {}) {
    const cfg = this.store.getAlertsConfig();
    const idx = (cfg.gifs || []).findIndex((g) => g.id === id);
    if (idx === -1) throw new Error('GIF no encontrado.');
    const cur = { ...cfg.gifs[idx] };
    if (updates.name !== undefined) cur.name = String(updates.name || '').trim().slice(0, 60) || cur.name;
    if (updates.enabled !== undefined) cur.enabled = Boolean(updates.enabled);
    const nextGifs = [...cfg.gifs];
    nextGifs[idx] = cur;
    this.store.updateAlertsConfig({ gifs: nextGifs });
    this.emit('alerts_config', this.store.getAlertsConfigSafe());
    return cur;
  }

  deleteGif(id) {
    const cfg = this.store.getAlertsConfig();
    const idx = (cfg.gifs || []).findIndex((g) => g.id === id);
    if (idx === -1) throw new Error('GIF no encontrado.');
    const [removed] = cfg.gifs.splice(idx, 1);
    this.store.updateAlertsConfig({ gifs: cfg.gifs });

    try {
      const f = path.join(GIFS_DIR, removed.filename);
      if (fs.existsSync(f)) fs.unlinkSync(f);
    } catch {}
    try {
      for (const file of fs.readdirSync(CACHE_DIR)) {
        if (file.startsWith(`${id}_`)) {
          fs.unlinkSync(path.join(CACHE_DIR, file));
        }
      }
    } catch {}
    for (const k of Array.from(this.rgbaMemCache.keys())) {
      if (k.startsWith(`${id}:`)) this.rgbaMemCache.delete(k);
    }

    this.emit('alerts_config', this.store.getAlertsConfigSafe());
    return { deleted: true, id };
  }

  async addSound({ filename, dataBase64 }) {
    const cleanB64 = String(dataBase64 || '').replace(/^data:[^;]+;base64,/, '');
    if (!cleanB64) throw new Error('Archivo de audio vacío.');
    const buf = Buffer.from(cleanB64, 'base64');
    if (buf.length > 3 * 1024 * 1024) throw new Error('El audio excede 3 MB.');
    const safeFile = `${Date.now().toString(36)}_${sanitizeBasename(filename, '.mp3')}`;
    if (!/\.(mp3|wav|ogg|m4a|webm)$/i.test(safeFile)) {
      throw new Error('Formato de audio no válido (.mp3, .wav, .ogg).');
    }
    fs.writeFileSync(path.join(SOUNDS_DIR, safeFile), buf);
    const url = `/alerts-assets/sounds/${encodeURIComponent(safeFile)}`;
    this.store.updateAlertsConfig({ defaultSoundUrl: url });
    this.emit('alerts_config', this.store.getAlertsConfigSafe());
    return { filename: safeFile, url };
  }

  deleteSound(filename) {
    const raw = String(filename || '').trim();
    const safe = path.basename(raw);
    if (!safe || safe !== raw || safe.includes('..') || !/\.(mp3|wav|ogg|m4a|webm)$/i.test(safe)) {
      throw new Error('Nombre de archivo de audio inválido.');
    }
    const targetPath = path.resolve(SOUNDS_DIR, safe);
    const soundsRoot = `${path.resolve(SOUNDS_DIR)}${path.sep}`;
    if (!targetPath.startsWith(soundsRoot) || !fs.existsSync(targetPath)) {
      throw new Error('Archivo de audio no encontrado.');
    }
    fs.unlinkSync(targetPath);

    const cfg = this.store.getAlertsConfig();
    const url = `/alerts-assets/sounds/${encodeURIComponent(safe)}`;
    if (cfg.defaultSoundUrl === url || cfg.defaultSoundUrl === `/alerts-assets/sounds/${safe}`) {
      this.store.updateAlertsConfig({ defaultSoundUrl: '' });
    }
    this.emit('alerts_config', this.store.getAlertsConfigSafe());
    return { deleted: true, filename: safe };
  }

  upsertRule(payload = {}, ruleId = null) {
    const cfg = this.store.getAlertsConfig();
    const rules = [...(cfg.rules || [])];
    const matchType = ['contains', 'exact', 'startsWith', 'command', 'regex'].includes(payload.matchType)
      ? payload.matchType
      : 'contains';
    const pattern = String(payload.pattern || '').trim();
    if (!pattern) throw new Error('El patrón / palabra clave no puede estar vacío.');
    if (matchType === 'regex') {
      if (pattern.length > 120) throw new Error('Expresión regular demasiado larga (máx 120 caracteres).');
      try {
        new RegExp(pattern, 'i');
      } catch (e) {
        throw new Error(`Regex inválido: ${e.message}`);
      }
    }

    const entry = {
      id: ruleId || `rule-${Date.now().toString(36)}-${crypto.randomBytes(2).toString('hex')}`,
      name: String(payload.name || pattern).trim().slice(0, 60),
      enabled: payload.enabled !== false,
      matchType,
      pattern,
      gifId: String(payload.gifId || '').trim(),
      poolMode: payload.poolMode === 'random' ? 'random' : 'fixed',
      textTemplate: String(payload.textTemplate || '@{user}: {text}').trim().slice(0, 100),
      durationSec: payload.durationSec ? Math.max(2, Math.min(20, Number(payload.durationSec))) : null,
      cooldownSec: payload.cooldownSec !== undefined && payload.cooldownSec !== '' && payload.cooldownSec !== null
        ? Math.max(0, Math.min(120, Number(payload.cooldownSec)))
        : null,
      priority: Number.isFinite(Number(payload.priority)) ? Number(payload.priority) : 10
    };

    const idx = rules.findIndex((r) => r.id === entry.id);
    if (idx === -1) rules.unshift(entry);
    else rules[idx] = entry;

    this.store.updateAlertsConfig({ rules });
    this.emit('alerts_config', this.store.getAlertsConfigSafe());
    return entry;
  }

  deleteRule(id) {
    const cfg = this.store.getAlertsConfig();
    const rules = (cfg.rules || []).filter((r) => r.id !== id);
    if (rules.length === (cfg.rules || []).length) throw new Error('Regla no encontrada.');
    this.store.updateAlertsConfig({ rules });
    this.emit('alerts_config', this.store.getAlertsConfigSafe());
    return { deleted: true, id };
  }

  async _ensureRgbaFrames(gif, sizePx) {
    const sz = Math.round(Math.max(120, Math.min(320, Number(sizePx) || 200)) / 2) * 2;
    const memKey = `${gif.id}:${sz}`;
    if (this.rgbaMemCache.has(memKey)) {
      return this.rgbaMemCache.get(memKey);
    }
    if (this.rgbaBuildInFlight.has(memKey)) {
      return this.rgbaBuildInFlight.get(memKey);
    }

    const task = (async () => {
      let decodedName = String(gif.filename || '');
      try { decodedName = decodeURIComponent(decodedName); } catch {}
      const srcPath = path.join(GIFS_DIR, path.basename(decodedName));
      if (!fs.existsSync(srcPath)) {
        throw new Error(`Archivo fuente no encontrado: ${gif.filename}`);
      }
      const cachePath = path.join(CACHE_DIR, `${gif.id}_${sz}.rgba`);
      const frameBytes = sz * sz * 4;

      if (!fs.existsSync(cachePath) || fs.statSync(cachePath).size < frameBytes) {
        const tmpPath = `${cachePath}.tmp`;
        // Decodificar GIF/WebP a secuencia raw RGBA uniforme de tamaño fijo y 12 fps (máx 10s)
        const vf =
          `fps=${OVERLAY_FPS},` +
          `scale=${sz}:${sz}:force_original_aspect_ratio=decrease:flags=lanczos,` +
          `pad=${sz}:${sz}:(ow-iw)/2:(oh-ih)/2:color=0x00000000,` +
          `format=rgba`;
        try {
          await execFileAsync('ffmpeg', [
            '-y', '-hide_banner', '-loglevel', 'error',
            '-t', '10',
            '-i', srcPath,
            '-vf', vf,
            '-f', 'rawvideo',
            '-pix_fmt', 'rgba',
            tmpPath
          ], { timeout: 15000 });
        } catch (ffErr) {
          // FFmpeg en Linux no soporta WebP animado (ANIM/ANMF); usar Pillow como fallback
          if (!/\.webp$/i.test(srcPath)) {
            try { fs.unlinkSync(tmpPath); } catch {}
            throw ffErr;
          }
          const pyScript = [
            'import sys',
            'from PIL import Image, ImageOps, ImageSequence',
            'src, dst, sz, fps = sys.argv[1], sys.argv[2], int(sys.argv[3]), int(sys.argv[4])',
            'im = Image.open(src)',
            'out = bytearray()',
            'frame_ms = 1000.0 / fps',
            'max_bytes = sz * sz * 4 * (fps * 10)',
            'for fr in ImageSequence.Iterator(im):',
            '  rgba = fr.convert("RGBA")',
            '  c = ImageOps.contain(rgba, (sz, sz), Image.Resampling.LANCZOS)',
            '  canvas = Image.new("RGBA", (sz, sz), (0, 0, 0, 0))',
            '  canvas.paste(c, ((sz - c.width) // 2, (sz - c.height) // 2))',
            '  dur = max(20, int(fr.info.get("duration") or im.info.get("duration") or 80))',
            '  raw = canvas.tobytes()',
            '  for _ in range(max(1, round(dur / frame_ms))):',
            '    out.extend(raw)',
            '    if len(out) >= max_bytes: break',
            '  if len(out) >= max_bytes: break',
            'with open(dst, "wb") as f: f.write(out)'
          ].join('\n');
          try {
            await execFileAsync('python3', ['-c', pyScript, srcPath, tmpPath, String(sz), String(OVERLAY_FPS)], { timeout: 15000 });
          } catch (pyErr) {
            try { fs.unlinkSync(tmpPath); } catch {}
            throw pyErr;
          }
        }
        fs.renameSync(tmpPath, cachePath);
      }

      const raw = fs.readFileSync(cachePath);
      const frameCount = Math.max(1, Math.floor(raw.length / frameBytes));
      const frames = [];
      for (let i = 0; i < frameCount; i++) {
        frames.push(raw.subarray(i * frameBytes, (i + 1) * frameBytes));
      }
      const bundle = { frames, width: sz, height: sz, fps: OVERLAY_FPS };
      // Mantener LRU pequeño (hasta 12 GIFs decodificados en RAM)
      if (this.rgbaMemCache.size >= 12) {
        const oldest = this.rgbaMemCache.keys().next().value;
        if (oldest) this.rgbaMemCache.delete(oldest);
      }
      this.rgbaMemCache.set(memKey, bundle);
      return bundle;
    })();

    this.rgbaBuildInFlight.set(memKey, task);
    try {
      return await task;
    } finally {
      this.rgbaBuildInFlight.delete(memKey);
    }
  }

  _matchRule(rule, text) {
    if (!rule || rule.enabled === false) return false;
    const raw = String(text || '').trim();
    const lower = raw.toLowerCase();
    const pat = String(rule.pattern || '').trim();
    const patLower = pat.toLowerCase();
    if (!patLower) return false;

    switch (rule.matchType) {
      case 'exact':
        return lower === patLower;
      case 'startsWith':
        return lower.startsWith(patLower);
      case 'command': {
        const cmd = patLower.replace(/^[!/]+/, '');
        const clean = lower.replace(/^[!/]+/, '');
        if (!(lower.startsWith('!') || lower.startsWith('/'))) return false;
        return clean === cmd || clean.startsWith(`${cmd} `);
      }
      case 'regex':
        try {
          return new RegExp(pat, 'i').test(raw);
        } catch {
          return false;
        }
      case 'contains':
      default:
        return lower.includes(patLower);
    }
  }

  _pickFromPool(targetKey, gifs, mode) {
    const active = gifs.filter((g) => g.enabled !== false);
    const pool = active.length > 0 ? active : gifs;
    if (pool.length === 0) return null;
    if (pool.length === 1) return pool[0];

    if (mode === 'round_robin') {
      const idx = (this.roundRobinIdxByTarget.get(targetKey) || 0) % pool.length;
      this.roundRobinIdxByTarget.set(targetKey, idx + 1);
      const chosen = pool[idx];
      this.lastGifByTarget.set(targetKey, chosen.id);
      return chosen;
    }

    if (mode === 'random') {
      const chosen = pool[Math.floor(Math.random() * pool.length)];
      this.lastGifByTarget.set(targetKey, chosen.id);
      return chosen;
    }

    // Por defecto: shuffle_no_repeat -> cada mensaje muestra un GIF distinto al anterior
    const lastId = this.lastGifByTarget.get(targetKey);
    const candidates = lastId ? pool.filter((g) => g.id !== lastId) : pool;
    const chosen = candidates[Math.floor(Math.random() * candidates.length)] || pool[0];
    this.lastGifByTarget.set(targetKey, chosen.id);
    return chosen;
  }

  _selectMatchAndGif(targetKey, text, explicitGifId = null) {
    const cfg = this.store.getAlertsConfig();
    const gifs = cfg.gifs || [];
    if (gifs.length === 0) return null;

    if (explicitGifId) {
      const exact = gifs.find((g) => g.id === explicitGifId);
      if (exact) return { rule: null, gif: exact };
    }

    const sortedRules = [...(cfg.rules || [])]
      .filter((r) => r.enabled !== false)
      .sort((a, b) => (Number(b.priority) || 0) - (Number(a.priority) || 0));

    for (const rule of sortedRules) {
      if (this._matchRule(rule, text)) {
        let gif = null;
        if (rule.poolMode !== 'random' && rule.gifId) {
          gif = gifs.find((g) => g.id === rule.gifId && g.enabled !== false)
            || gifs.find((g) => g.id === rule.gifId);
        }
        if (!gif) {
          gif = this._pickFromPool(targetKey, gifs, cfg.poolMode || 'shuffle_no_repeat');
        }
        return gif ? { rule, gif } : null;
      }
    }

    if (!cfg.fallbackOnNoMatch) return null;
    const poolGif = this._pickFromPool(targetKey, gifs, cfg.poolMode || 'shuffle_no_repeat');
    return poolGif ? { rule: null, gif: poolGif } : null;
  }

  handleChatMessage(targetKey, msg, { bypassCooldown = false, explicitGifId = null } = {}) {
    const cfg = this.store.getAlertsConfig();
    if (!bypassCooldown && !cfg.enabled) return { triggered: false, reason: 'disabled' };

    const text = String(msg.text || '').trim();
    const user = String(msg.user || 'viewer').trim() || 'viewer';
    if (!text && !bypassCooldown) return { triggered: false, reason: 'empty' };

    const selection = this._selectMatchAndGif(targetKey, text, explicitGifId);
    if (!selection) return { triggered: false, reason: 'no_match_or_no_gif' };

    const now = Date.now();
    const globalCooldownSec = selection.rule?.cooldownSec !== null && selection.rule?.cooldownSec !== undefined
      ? Number(selection.rule.cooldownSec)
      : Number(cfg.cooldownSec || 0);

    if (!bypassCooldown) {
      const lastGlobal = this.globalCooldownAt.get(targetKey) || 0;
      if (globalCooldownSec > 0 && now - lastGlobal < globalCooldownSec * 1000) {
        return { triggered: false, reason: 'global_cooldown' };
      }
      const userKey = `${targetKey}:${user.toLowerCase()}`;
      const lastUser = this.userCooldownAt.get(userKey) || 0;
      const perUserSec = Number(cfg.perUserCooldownSec || 0);
      if (perUserSec > 0 && now - lastUser < perUserSec * 1000) {
        return { triggered: false, reason: 'user_cooldown' };
      }
      this.globalCooldownAt.set(targetKey, now);
      this.userCooldownAt.set(userKey, now);
      if (this.userCooldownAt.size > 500) {
        const staleCutoff = now - Math.max(60000, perUserSec * 1000 * 2);
        for (const [k, ts] of this.userCooldownAt.entries()) {
          if (ts < staleCutoff) this.userCooldownAt.delete(k);
        }
      }
    }

    const durationSec = selection.rule?.durationSec || cfg.durationSec || 4;
    const template = selection.rule?.textTemplate || '@{user}: {text}';
    const captionRaw = formatAlertCaption(template, msg.nickname || user, text);
    const alertObj = {
      alertId: `al-${Date.now().toString(36)}-${crypto.randomBytes(2).toString('hex')}`,
      streamId: targetKey,
      source: msg.source || 'tiktok',
      user,
      nickname: msg.nickname || user,
      text,
      captionText: cfg.showText ? captionRaw : '',
      singleLineCaption: cfg.showText ? captionRaw.replace(/\n+/g, ' ') : '',
      ruleName: selection.rule?.name || 'Pool Aleatorio',
      gif: {
        id: selection.gif.id,
        name: selection.gif.name,
        filename: selection.gif.filename,
        url: selection.gif.url
      },
      position: cfg.position || 'top_center',
      sizePx: cfg.sizePx || 200,
      durationSec,
      showText: Boolean(cfg.showText),
      soundEnabled: Boolean(cfg.soundEnabled),
      soundUrl: cfg.soundEnabled ? (cfg.defaultSoundUrl || '') : '',
      createdAt: now
    };

    const queue = this.queues.get(targetKey) || [];
    const maxQ = Math.max(1, Number(cfg.maxQueueSize) || 12);
    if (queue.length >= maxQ) {
      queue.shift();
    }
    queue.push(alertObj);
    this.queues.set(targetKey, queue);

    if (!this.activeAlerts.has(targetKey)) {
      this._pumpNextAlert(targetKey).catch(() => {});
    } else {
      this._emitStatus();
    }

    return { triggered: true, alert: alertObj };
  }

  async _pumpNextAlert(targetKey) {
    const queue = this.queues.get(targetKey);
    if (!queue || queue.length === 0) {
      this.activeAlerts.delete(targetKey);
      this._notifyFeederClear(targetKey);
      this.emit('alert_clear', { streamId: targetKey });
      this._emitStatus();
      return;
    }

    const alertObj = queue.shift();
    alertObj.startedAt = Date.now();
    alertObj.expiresAt = alertObj.startedAt + alertObj.durationSec * 1000;
    this.activeAlerts.set(targetKey, alertObj);

    const feeder = this.streamFeeders.get(targetKey);
    if (feeder) {
      try {
        const bundle = await this._ensureRgbaFrames(alertObj.gif, feeder.sizePx);
        // Verificar que la alerta no haya sido cancelada mientras decodificaba frames
        if (this.isDestroyed || this.activeAlerts.get(targetKey)?.alertId !== alertObj.alertId) {
          return;
        }
        feeder.setAlert(bundle, alertObj.captionText);
      } catch (err) {
        if (this.isDestroyed || this.activeAlerts.get(targetKey)?.alertId !== alertObj.alertId) {
          return;
        }
        console.error(`[Alerts] Error cargando RGBA para ${alertObj.gif?.name}:`, err.message);
      }
    }

    if (this.isDestroyed || this.activeAlerts.get(targetKey)?.alertId !== alertObj.alertId) {
      return;
    }

    this.emit('alert_trigger', alertObj);
    this._emitStatus();

    const oldTimer = this.activeTimers.get(targetKey);
    if (oldTimer) clearTimeout(oldTimer);
    const timer = setTimeout(() => {
      this.activeTimers.delete(targetKey);
      this._pumpNextAlert(targetKey).catch(() => {});
    }, alertObj.durationSec * 1000);
    timer.unref?.();
    this.activeTimers.set(targetKey, timer);
  }

  _notifyFeederClear(targetKey) {
    const feeder = this.streamFeeders.get(targetKey);
    if (feeder) feeder.clearAlert();
  }

  _clearSingleTarget(targetKey) {
    const t = this.activeTimers.get(targetKey);
    if (t) clearTimeout(t);
    this.activeTimers.delete(targetKey);
    this.queues.delete(targetKey);
    this.activeAlerts.delete(targetKey);
    this.globalCooldownAt.delete(targetKey);
    this.lastGifByTarget.delete(targetKey);
    this.roundRobinIdxByTarget.delete(targetKey);
    const userPrefix = `${targetKey}:`;
    for (const key of this.userCooldownAt.keys()) {
      if (key.startsWith(userPrefix)) this.userCooldownAt.delete(key);
    }
    this._notifyFeederClear(targetKey);
    this.emit('alert_clear', { streamId: targetKey });
  }

  clearTargetAlerts(targetKey) {
    if (targetKey === 'all') {
      const keys = new Set([
        'preview',
        ...this.activeTimers.keys(),
        ...this.queues.keys(),
        ...this.activeAlerts.keys(),
        ...this.streamFeeders.keys()
      ]);
      for (const k of keys) {
        this._clearSingleTarget(k);
      }
      this._emitStatus();
      return;
    }
    this._clearSingleTarget(targetKey);
    this._emitStatus();
  }

  triggerTestAlert({ streamId = 'preview', user = 'ViewerDemo', text = '¡Fuego en el stream!', gifId = null } = {}) {
    if (streamId === 'all') {
      const first = this.handleChatMessage('preview', {
        source: 'manual',
        user,
        nickname: user,
        text
      }, { bypassCooldown: true, explicitGifId: gifId });
      for (const activeStreamId of this.streamFeeders.keys()) {
        this.handleChatMessage(activeStreamId, {
          source: 'manual',
          user,
          nickname: user,
          text
        }, { bypassCooldown: true, explicitGifId: gifId });
      }
      return first;
    }
    return this.handleChatMessage(streamId || 'preview', {
      source: 'manual',
      user,
      nickname: user,
      text
    }, { bypassCooldown: true, explicitGifId: gifId });
  }

  // --- Integración con Streams FFmpeg (Burn-In Pipe RGBA + drawtext) ---
  getBurnInSpecForStream(streamInstance) {
    if (streamInstance?.config?.mode === 'dance_party') return null;
    const cfg = this.store.getAlertsConfig();
    const perStream = streamInstance?.config?.alerts;
    const enabled = Boolean(cfg.enabled) && perStream?.enabled !== false;
    if (!enabled || !cfg.burnIn) return null;

    const burnSize = Math.min(MAX_BURN_IN_SIZE_PX, Math.max(120, Number(cfg.sizePx) || 200));
    return {
      streamId: streamInstance.id,
      sizePx: burnSize,
      fps: OVERLAY_FPS,
      position: cfg.position || 'top_center',
      showText: Boolean(cfg.showText),
      createFeeder: (textFilePath) => this._createStreamFeeder(streamInstance.id, burnSize, textFilePath)
    };
  }

  _createStreamFeeder(streamId, sizePx, textFilePath) {
    const sz = Math.round(Math.max(120, Math.min(320, Number(sizePx) || 200)) / 2) * 2;
    const transparentFrame = Buffer.alloc(sz * sz * 4);

    const writeCaption = (captionText) => {
      try {
        atomicWriteFileSync(textFilePath, String(captionText || ''));
      } catch {}
    };
    writeCaption('');

    const feeder = {
      streamId,
      sizePx: sz,
      fps: OVERLAY_FPS,
      activeFrames: null,
      frameIdx: 0,
      timer: null,
      pipe: null,
      backpressured: false,
      stopped: false,
      setAlert(bundle, captionText) {
        if (this.stopped) return;
        this.activeFrames = bundle?.frames?.length ? bundle.frames : null;
        this.frameIdx = 0;
        writeCaption(captionText || '');
      },
      clearAlert() {
        this.activeFrames = null;
        this.frameIdx = 0;
        writeCaption('');
      },
      attachPipe: (writable) => {
        if (!writable || feeder.stopped) return;
        feeder.pipe = writable;
        writable.on('error', () => {
          feeder.stop();
        });
        writable.on('close', () => {
          feeder.stop();
        });
        writable.on('drain', () => {
          feeder.backpressured = false;
        });

        const intervalMs = Math.round(1000 / OVERLAY_FPS);
        feeder.timer = setInterval(() => {
          if (feeder.stopped || !feeder.pipe || feeder.pipe.destroyed || !feeder.pipe.writable) {
            feeder.stop();
            return;
          }
          if (feeder.backpressured) return;

          let frame = transparentFrame;
          if (feeder.activeFrames && feeder.activeFrames.length > 0) {
            frame = feeder.activeFrames[feeder.frameIdx % feeder.activeFrames.length];
            feeder.frameIdx = (feeder.frameIdx + 1) % feeder.activeFrames.length;
          }
          try {
            const ok = feeder.pipe.write(frame);
            if (!ok) feeder.backpressured = true;
          } catch {
            feeder.stop();
          }
        }, intervalMs);
        feeder.timer.unref?.();
      },
      stop: (forceDestroy = false) => {
        if (feeder.stopped) return;
        feeder.stopped = true;
        if (feeder.timer) {
          clearInterval(feeder.timer);
          feeder.timer = null;
        }
        try { feeder.pipe?.end?.(); } catch {}
        if (forceDestroy) {
          try { feeder.pipe?.destroy?.(); } catch {}
        }
        feeder.pipe = null;
        if (this.streamFeeders.get(streamId) === feeder) {
          this.streamFeeders.delete(streamId);
        }
      }
    };

    const existing = this.streamFeeders.get(streamId);
    if (existing) existing.stop();
    this.streamFeeders.set(streamId, feeder);
    return feeder;
  }

  // --- Conexión al Chat de TikTok Live ---
  _onStreamStatusChanged(summary) {
    if (this.isDestroyed || !summary || !summary.id) return;
    if (summary.status === 'running') {
      const cfg = this.store.getAlertsConfig();
      const isDanceParty = summary.config?.mode === 'dance_party';
      const isRobloxLive = summary.config?.mode === 'roblox_live';
      const regularAlertsOn = Boolean(cfg.enabled) && summary.config?.alerts?.enabled !== false;
      const isTikTok = summary.config?.platform === 'tiktok';
      const explicitTarget = cleanHandle(summary.config?.alertsTarget || '');
      // Para cualquier LIVE de TikTok, conectar siempre el Webcast listener para no perder analítica (viewers/regalos/follows), TTS ni Roblox
      const shouldConnect = isTikTok || isDanceParty || (regularAlertsOn && Boolean(explicitTarget));
      if (!shouldConnect) return;

      const acc = this.store.getAccountRaw(summary.config.accountId);
      const targetHandle = explicitTarget || (isTikTok ? cleanHandle(acc?.username || summary.account?.username || '') : '');
      const roomId = isTikTok ? String(summary.tiktokSession?.roomId || '').trim() : '';
      if (!targetHandle && !roomId) {
        this.listeners.set(summary.id, {
          key: summary.id,
          target: '',
          roomId: '',
          state: 'needs_username',
          lastError: 'Configura el @usuario de TikTok en la cuenta o slot para leer el chat.',
          messageCount: 0,
          conn: null,
          stopped: true
        });
        this._emitStatus();
        return;
      }

      const cur = this.listeners.get(summary.id);
      const roomChanged = Boolean(roomId && cur?.roomId && cur.roomId !== roomId);
      if (cur && !cur.stopped && !roomChanged && (cur.state === 'connected' || cur.state === 'connecting')) {
        cur.isDanceParty = isDanceParty;
        cur.runAlertRules = regularAlertsOn && !isDanceParty && !isRobloxLive;
        return;
      }
      // Esperar 3.5s tras iniciar sala TikTok antes de enganchar WebSocket del chat
      this.connectChat({
        key: summary.id,
        target: targetHandle,
        roomId,
        initialDelayMs: 3500,
        isDanceParty,
        runAlertRules: regularAlertsOn && !isDanceParty && !isRobloxLive
      });
    } else if (['idle', 'finished', 'error', 'stopping'].includes(summary.status)) {
      this.disconnectChat(summary.id);
      if (summary.status !== 'stopping') {
        this.clearTargetAlerts(summary.id);
      }
    }
  }

  connectChat({ key = 'manual', target = '', roomId = '', initialDelayMs = 0, isDanceParty = false, runAlertRules = true } = {}) {
    const cleanTarget = cleanHandle(target);
    const cleanRoomId = String(roomId || '').trim();
    if (!cleanTarget && !cleanRoomId) {
      throw new Error('Debes indicar un @usuario de TikTok Live o un roomId.');
    }

    this.disconnectChat(key);

    const entry = {
      key,
      target: cleanTarget || `room:${cleanRoomId}`,
      roomId: cleanRoomId,
      state: 'connecting',
      lastError: '',
      messageCount: 0,
      connectedAt: null,
      conn: null,
      retryTimer: null,
      retries: 0,
      stopped: false,
      isDanceParty: Boolean(isDanceParty),
      runAlertRules: Boolean(runAlertRules),
      comboTracker: new Map()
    };
    this.listeners.set(key, entry);
    this._emitStatus();

    const startAttempt = async () => {
      if (this.isDestroyed || entry.stopped) return;
      if (entry.conn) {
        try { entry.conn.removeAllListeners(); } catch {}
        try { entry.conn.disconnect(); } catch {}
        entry.conn = null;
      }
      const cfg = this.store.getAlertsConfig();
      if (cfg.eulerSignApiKey) {
        SignConfig.apiKey = cfg.eulerSignApiKey;
      }

      let conn;
      try {
        conn = new TikTokLiveConnection(cleanTarget || cleanRoomId, {
          processInitialData: false,
          enableExtendedGiftInfo: false,
          fetchRoomInfoOnConnect: !cleanRoomId,
          authenticateWs: false,
          ...(cfg.eulerSignApiKey ? { signApiKey: cfg.eulerSignApiKey } : {}),
          wsClientOptions: { handshakeTimeout: 12000 },
          webClientOptions: { timeout: { request: 12000 } }
        });
      } catch (err) {
        entry.state = 'error';
        entry.lastError = err.message;
        this._scheduleReconnect(entry, cleanTarget, cleanRoomId, startAttempt);
        this._emitStatus();
        return;
      }

      entry.conn = conn;
      const isCurrentConn = () => !this.isDestroyed && !entry.stopped && entry.conn === conn;

      conn.on(ControlEvent.CONNECTED, (state) => {
        if (!isCurrentConn()) {
          try { conn.disconnect(); } catch {}
          return;
        }
        entry.state = 'connected';
        entry.retries = 0;
        entry.lastError = '';
        entry.roomId = String(state?.roomId || entry.roomId || '');
        entry.connectedAt = new Date().toISOString();
        const ownerFollows = Number(
          state?.roomInfo?.owner?.followInfo?.followerCount ??
          state?.roomInfo?.owner?.follow_info?.follower_count
        );
        if (Number.isFinite(ownerFollows) && ownerFollows >= 0) {
          this.emit('tiktok_live_event', {
            streamId: key,
            target: entry.target,
            type: 'owner_stats',
            followerCount: ownerFollows
          });
        }
        console.log(`[Alerts] Chat TikTok conectado (${key}: @${entry.target}, room=${entry.roomId || 'auto'})`);
        this._emitStatus();
      });

      conn.on(ControlEvent.DISCONNECTED, () => {
        if (!isCurrentConn()) return;
        entry.state = 'reconnecting';
        this._scheduleReconnect(entry, cleanTarget, cleanRoomId, startAttempt);
        this._emitStatus();
      });

      conn.on(ControlEvent.ERROR, (err) => {
        if (!isCurrentConn()) return;
        entry.lastError = err?.info || err?.message || 'Error en WebSocket TikTok';
        console.warn(`[Alerts] Error chat (${key}: @${entry.target}): ${entry.lastError}`);
        this._emitStatus();
      });

      conn.on(WebcastEvent.STREAM_END, () => {
        if (!isCurrentConn()) return;
        entry.lastError = 'El directo de TikTok terminó.';
        this.disconnectChat(key);
      });

      conn.on(WebcastEvent.ROOM_USER, (data) => {
        if (!isCurrentConn()) return;
        const viewers = Number(data?.total ?? data?.totalUser ?? data?.viewerCount ?? 0);
        if (Number.isFinite(viewers) && viewers >= 0) {
          this.emit('tiktok_live_event', { streamId: key, target: entry.target, type: 'viewers', count: viewers });
        }
      });

      const extractFollowCounts = (data) => {
        const fi = data?.user?.followInfo || data?.followInfo || {};
        const following = Number(fi.followingCount ?? fi.following_count ?? data?.user?.followingCount ?? 0);
        const followers = Number(fi.followerCount ?? fi.follower_count ?? data?.user?.followerCount ?? 0);
        return {
          followingCount: Number.isFinite(following) && following >= 0 ? Math.floor(following) : 0,
          followerCount: Number.isFinite(followers) && followers >= 0 ? Math.floor(followers) : 0
        };
      };

      conn.on(WebcastEvent.MEMBER, (data) => {
        if (!isCurrentConn()) return;
        const user = data?.user?.displayId || data?.user?.uniqueId || data?.uniqueId || data?.user?.nickname || 'viewer';
        const nickname = data?.user?.nickname || user;
        const avatarUrl = extractUserAvatarUrl(data);
        const fc = extractFollowCounts(data);
        this.emit('tiktok_live_event', { streamId: key, target: entry.target, type: 'member', user, nickname, avatarUrl, ...fc });
      });

      conn.on(WebcastEvent.LIKE, (data) => {
        if (!isCurrentConn()) return;
        const user = data?.user?.displayId || data?.user?.uniqueId || data?.uniqueId || data?.user?.nickname || 'viewer';
        const nickname = data?.user?.nickname || user;
        const avatarUrl = extractUserAvatarUrl(data);
        const fc = extractFollowCounts(data);
        const count = Math.max(1, Number(data?.count || data?.likeCount || 1));
        this.emit('tiktok_live_event', { streamId: key, target: entry.target, type: 'like', user, nickname, avatarUrl, ...fc, count });
      });

      conn.on(WebcastEvent.FOLLOW, (data) => {
        if (!isCurrentConn()) return;
        const user = data?.user?.displayId || data?.user?.uniqueId || data?.uniqueId || data?.user?.nickname || 'follower';
        const nickname = data?.user?.nickname || user;
        const avatarUrl = extractUserAvatarUrl(data);
        const fc = extractFollowCounts(data);
        this.emit('tiktok_live_event', {
          streamId: key,
          target: entry.target,
          type: 'follow',
          user,
          nickname,
          avatarUrl,
          ...fc
        });
      });

      conn.on(WebcastEvent.GIFT, (data) => {
        if (!isCurrentConn()) return;
        const user = data?.user?.displayId || data?.user?.uniqueId || data?.uniqueId || data?.user?.nickname || 'viewer';
        const nickname = data?.user?.nickname || user;
        const avatarUrl = extractUserAvatarUrl(data);
        const fc = extractFollowCounts(data);
        const giftId = String(data?.giftId || data?.gift?.id || '');
        const giftName = String(data?.gift?.name || data?.giftName || 'Gift').trim();
        const coins = Math.max(1, Number(data?.gift?.diamondCount || data?.diamondCount || 1));
        const repeatCount = Math.max(1, Number(data?.repeatCount || 1));
        const isCombo = Boolean(data?.gift?.combo);
        const repeatEnd = Boolean(data?.repeatEnd);
        const rawGroup = String(data?.groupId || '').trim();
        const comboScope = rawGroup && rawGroup !== '0' ? rawGroup : 'streak';

        let delta = repeatCount;
        if (isCombo || repeatCount > 1 || (rawGroup && rawGroup !== '0')) {
          const comboKey = `${user}:${giftId}:${comboScope}`;
          const prev = entry.comboTracker.get(comboKey) || 0;
          delta = repeatCount >= prev ? Math.max(0, repeatCount - prev) : repeatCount;
          if (repeatEnd || !isCombo) {
            entry.comboTracker.delete(comboKey);
          } else {
            entry.comboTracker.set(comboKey, repeatCount);
            if (entry.comboTracker.size > 400) {
              const oldest = entry.comboTracker.keys().next().value;
              if (oldest !== undefined) entry.comboTracker.delete(oldest);
            }
          }
        }
        if (delta <= 0) return;

        this.emit('tiktok_live_event', {
          streamId: key,
          target: entry.target,
          type: 'gift',
          user,
          nickname,
          avatarUrl,
          ...fc,
          giftId,
          giftName,
          coins,
          repeatCount: delta
        });
      });

      conn.on(WebcastEvent.CHAT, (data) => {
        if (!isCurrentConn()) return;
        const msgId = String(data?.common?.msgId || `${Date.now()}-${Math.random()}`);
        if (this.recentMsgIds.has(msgId)) return;
        this.recentMsgIds.add(msgId);
        if (this.recentMsgIds.size > 300) {
          const oldest = this.recentMsgIds.values().next().value;
          if (oldest) this.recentMsgIds.delete(oldest);
        }

        const user = data?.user?.displayId || data?.user?.uniqueId || data?.uniqueId || data?.user?.nickname || 'viewer';
        const nickname = data?.user?.nickname || user;
        const avatarUrl = extractUserAvatarUrl(data);
        const fc = extractFollowCounts(data);
        const text = String(data?.content ?? data?.comment ?? '').trim();
        if (!text) return;

        entry.messageCount += 1;
        const chatItem = {
          streamId: key,
          user,
          nickname,
          avatarUrl,
          text,
          time: new Date().toLocaleTimeString('es-DO', { hour12: false })
        };
        this.recentChatFeed.push(chatItem);
        if (this.recentChatFeed.length > 30) this.recentChatFeed.shift();

        this.emit('chat_message', chatItem);
        this.emit('tiktok_live_event', { streamId: key, target: entry.target, type: 'chat', user, nickname, avatarUrl, ...fc, text });
        if (entry.runAlertRules !== false && !entry.isDanceParty) {
          this.handleChatMessage(key, { source: 'tiktok', user, nickname, text });
        }
      });

      try {
        entry.state = 'connecting';
        this._emitStatus();
        await conn.connect(cleanRoomId || undefined);
      } catch (err) {
        if (!isCurrentConn()) return;
        const msg = err?.message || String(err);
        entry.state = 'error';
        entry.lastError = msg.includes('offline') || msg.includes('UserOfflineError')
          ? `La cuenta @${entry.target} no está en vivo aún o es privada.`
          : msg.slice(0, 160);
        this._scheduleReconnect(entry, cleanTarget, cleanRoomId, startAttempt);
        this._emitStatus();
      }
    };

    if (initialDelayMs > 0) {
      entry.retryTimer = setTimeout(() => { startAttempt().catch(() => {}); }, initialDelayMs);
      entry.retryTimer.unref?.();
    } else {
      startAttempt().catch(() => {});
    }

    return { key, target: entry.target, roomId: entry.roomId, state: entry.state };
  }

  _scheduleReconnect(entry, target, roomId, fn) {
    if (this.isDestroyed || entry.stopped) return;
    if (entry.retryTimer) clearTimeout(entry.retryTimer);
    const isManagedLive = String(entry.key || '').startsWith('live-');
    if (!isManagedLive && entry.retries >= 8) {
      entry.state = 'error';
      return;
    }
    entry.retries += 1;
    const delayMs = Math.min(45000, 4000 * Math.min(entry.retries, 12));
    entry.state = 'reconnecting';
    entry.retryTimer = setTimeout(() => { Promise.resolve(fn()).catch(() => {}); }, delayMs);
    entry.retryTimer.unref?.();
  }

  disconnectChat(key = 'manual') {
    const entry = this.listeners.get(key);
    if (!entry) return false;
    entry.stopped = true;
    if (entry.retryTimer) {
      clearTimeout(entry.retryTimer);
      entry.retryTimer = null;
    }
    if (entry.conn) {
      try { entry.conn.removeAllListeners(); } catch {}
      try { entry.conn.disconnect(); } catch {}
      entry.conn = null;
    }
    this.listeners.delete(key);
    this._emitStatus();
    return true;
  }

  destroy() {
    this.isDestroyed = true;
    if (this.manager) {
      if (this._onManagerStreamStatus) this.manager.off('stream_status', this._onManagerStreamStatus);
      if (this._onManagerStreamRemoved) this.manager.off('stream_removed', this._onManagerStreamRemoved);
    }
    for (const key of Array.from(this.listeners.keys())) {
      this.disconnectChat(key);
    }
    for (const key of Array.from(this.activeTimers.keys())) {
      clearTimeout(this.activeTimers.get(key));
    }
    for (const feeder of Array.from(this.streamFeeders.values())) {
      feeder.stop();
    }
    this.activeTimers.clear();
    this.queues.clear();
    this.activeAlerts.clear();
    this.globalCooldownAt.clear();
    this.userCooldownAt.clear();
    this.lastGifByTarget.clear();
    this.roundRobinIdxByTarget.clear();
    this.recentMsgIds.clear();
    this.recentChatFeed = [];
    this.rgbaMemCache.clear();
    this.rgbaBuildInFlight.clear();
    this.removeAllListeners();
  }
}
