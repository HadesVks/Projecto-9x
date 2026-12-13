import { spawn } from 'child_process';
import dns from 'dns/promises';
import { EventEmitter } from 'events';
import fs from 'fs';
import net from 'net';
import path from 'path';
import { fileURLToPath } from 'url';
import WebSocket from 'ws';
import { atomicWriteFileSync, cleanHandle } from './utils.js';

const __filename = fileURLToPath(import.meta.url);
const __dirname = path.dirname(__filename);

const DEFAULT_CONFIG_PATH = path.join(__dirname, 'roblox_bridge_config.json');
const DEFAULT_LINKS_PATH = path.join(__dirname, 'roblox_links.json');
const SYSTEM_PYTHON = '/usr/bin/python3';

export const LIKE_MILESTONE_STEP = 100;

export const EXPULSION_EFFECTS = [
  'priority_vip',
  'meteor_dash',
  'fatality_slam',
  'statue_summon',
  'lightning',
  'yeet_explosion',
  'black_hole',
  'ufo_abduction',
  'golden_hammer',
  'freeze_shatter',
  'trapdoor_spin'
];

export const DANCE_MUSIC_STYLES = {
  edm: { id: 'edm', label: 'Electrónica / Club / House', bpm: 128 },
  urban: { id: 'urban', label: 'Urbano / Hip-Hop / Phonk-Funk', bpm: 100 },
  dembow: { id: 'dembow', label: 'Latino / Dembow / Reggaetón', bpm: 96 },
  pop: { id: 'pop', label: 'Pop / Show Sync', bpm: 118 }
};

export const TRACK_AUDIO_META = Object.freeze({
  'DEMBOW_Alerta_Viral.mp3': { bpm: 120, phaseSec: 0.0, durationSec: 144.013 },
  'DEMBOW_Turbo_Club.mp3': { bpm: 140, phaseSec: 0.3, durationSec: 97.672 },
  'DEMBOW_Vendetta_Club.mp3': { bpm: 120, phaseSec: 0.04, durationSec: 175.177 },
  'EDM_Crab_Rave_Party.mp3': { bpm: 125, phaseSec: 0.08, durationSec: 179.775 },
  'EDM_Freakshow_Bounce.mp3': { bpm: 128, phaseSec: 0.125, durationSec: 167.053 },
  'EDM_Monster_Shuffle.mp3': { bpm: 128, phaseSec: 0.385, durationSec: 201.273 },
  'POP_Ignition_Disco.mp3': { bpm: 116, phaseSec: 0.075, durationSec: 133.538 },
  'POP_Party_Started_Dance.mp3': { bpm: 124, phaseSec: 0.4, durationSec: 162.038 },
  'POP_See_Me_Disco.mp3': { bpm: 116, phaseSec: 0.035, durationSec: 107.18 },
  'URBAN_Fired_Up_Phonk.mp3': { bpm: 120, phaseSec: 0.18, durationSec: 95.713 },
  'URBAN_Phonk_Gundi.mp3': { bpm: 135, phaseSec: 0.04, durationSec: 172.173 },
  'URBAN_Rush_Club_Bounce.mp3': { bpm: 128, phaseSec: 0.005, durationSec: 162.612 }
});

export const CAMERA_PRESETS = new Set(['auto', 'focus_cycle', 'crane_sweep', 'king', 'orbit', 'stage', 'low_drop', 'static']);

export function normalizeCameraPreset(raw) {
  const key = String(raw || '').trim().toLowerCase();
  return CAMERA_PRESETS.has(key) ? key : 'auto';
}

export function normalizeMusicStyle(raw) {
  const key = String(raw || '').trim().toLowerCase();
  return DANCE_MUSIC_STYLES[key] ? key : 'edm';
}

export function normalizeRobloxSoundId(raw) {
  const clean = String(raw || '').trim();
  if (!clean) return '';
  const match = clean.match(/(\d{4,18})/);
  return match ? `rbxassetid://${match[1]}` : '';
}

export const STAGE_MODES = new Set(['auto', 'cyber_street', 'subway', 'sunny_beach', 'concert_runway', 'park_lake']);

export function normalizeStageMode(raw) {
  const key = String(raw || '').trim().toLowerCase();
  return STAGE_MODES.has(key) ? key : 'auto';
}

export function normalizeChatTriggerMode(raw) {
  const key = String(raw || '').trim().toLowerCase();
  return key === 'command_only' ? 'command_only' : 'smart';
}

const ROBLOX_USERNAME_RE = /^[a-zA-Z0-9_]{3,20}$/;

const CHAT_STOPWORDS = new Set([
  // Saludos, cortesía y relleno (ES/EN)
  'hola', 'holaa', 'holaaa', 'holis', 'buenas', 'buenos', 'bueno', 'buena', 'dias', 'noches', 'tardes',
  'hello', 'hey', 'heyy', 'hi', 'hii', 'sup', 'yo', 'wenas', 'ola', 'saludos', 'saluda', 'saludame',
  'como', 'estas', 'esta', 'esto', 'eso', 'esa', 'ese', 'bien', 'mal', 'muy', 'mas', 'menos', 'todo',
  'todos', 'todas', 'nada', 'algo', 'aqui', 'alla', 'aca', 'donde', 'cuando', 'quien', 'cual', 'porque',
  'gracias', 'porfa', 'porfavor', 'favor', 'please', 'pls', 'plz', 'thx', 'thanks', 'ty', 'tysm',
  'adios', 'chao', 'chau', 'bye', 'cya', 'nos', 'vemos', 'hasta', 'luego', 'pronto',
  'sip', 'nop', 'nope', 'yes', 'yeah', 'yep', 'nah', 'claro', 'obvio', 'seguro', 'creo', 'igual',
  'okay', 'okey', 'okis', 'vale', 'dale', 'va', 'listo', 'hecho', 'espera', 'wait', 'stop', 'para',
  // Risas y reacciones
  'jaja', 'jajaja', 'jajajaja', 'jeje', 'jejeje', 'jiji', 'jojo', 'haha', 'hahaha', 'lmao', 'lmfao',
  'rofl', 'omg', 'wtf', 'wth', 'bruh', 'bro', 'sis', 'dude', 'man', 'men', 'broo', 'pana', 'compa',
  'amigo', 'amigos', 'amiga', 'hermano', 'hermana', 'crack', 'capo', 'jefe', 'fiera', 'maquina', 'rey', 'reina',
  'wow', 'woo', 'woow', 'uff', 'oof', 'sheesh', 'nice', 'cool', 'good', 'great', 'best', 'goat', 'god',
  'fire', 'lit', 'sick', 'epic', 'epico', 'epica', 'brutal', 'genial', 'increible', 'hermoso', 'hermosa',
  'bonito', 'bonita', 'lindo', 'linda', 'guapo', 'guapa', 'facha', 'fachero', 'duro', 'dura', 'rico', 'rica',
  'feo', 'fea', 'malo', 'mala', 'horrible', 'basura', 'trash', 'mid', 'bad', 'worst', 'noob', 'pro', 'bot',
  'w', 'l', 'gg', 'ez', 'rip', 'lol', 'xd', 'xdd', 'xddd', 'uwu', 'owo',
  // Interacción de live / chat común
  'love', 'like', 'likes', 'follow', 'seguime', 'sigueme', 'sigues', 'share', 'compartir', 'gift', 'gifts',
  'regalo', 'regalos', 'donar', 'dono', 'dona', 'send', 'enviar', 'manda', 'mando', 'quiero', 'puedo', 'puedes',
  'ponme', 'pon', 'pone', 'poner', 'sale', 'salgo', 'salir', 'entra', 'entro', 'entrar', 'cambia', 'cambio',
  'cambiame', 'califica', 'calificame', 'rate', 'rating', 'score', 'puntos', 'nota', 'precio', 'robux', 'gratis',
  'free', 'vip', 'top', 'uno', 'dos', 'tres', 'cuatro', 'cinco', 'seis', 'siete', 'ocho', 'nueve', 'diez',
  'look', 'mira', 'miren', 'oye', 'oigan', 'anda', 'vamos', 'venga', 'fuego', 'king', 'queen',
  'music', 'musica', 'song', 'cancion', 'tema', 'rolon', 'rolita', 'temazo', 'baile', 'baila', 'bailar',
  'bailando', 'dance', 'dancing', 'roblox', 'skin', 'skins', 'avatar', 'ropa', 'outfit', 'fit', 'drip',
  'juego', 'game', 'mapa', 'map', 'play', 'jugar', 'server', 'live', 'directo', 'stream', 'chat', 'user',
  'usuario', 'nombre', 'name', 'cuenta', 'perfil', 'foto', 'camara', 'camera', 'fondo', 'playa', 'metro',
  'parque', 'concierto', 'calle', 'meteoro', 'meteor', 'fatality', 'statue', 'estatua', 'priority', 'prioridad',
  'perro', 'gato', 'casa', 'agua', 'sol', 'luna', 'rojo', 'azul', 'verde', 'negro', 'blanco', 'oro', 'plata',
  'que', 'tal', 'soy', 'eres', 'somos', 'son', 'tengo', 'tiene', 'tienes', 'hace', 'hacer', 'haciendo',
  'ver', 'veo', 'visto', 'dime', 'dice', 'dijo', 'digo', 'creo', 'sabe', 'sabes', 'nada', 'nunca', 'siempre',
  'ahora', 'hoy', 'ayer', 'manana', 'despues', 'antes', 'solo', 'sola', 'otro', 'otra', 'otros', 'nuevo', 'nueva',
  'viejo', 'grande', 'chico', 'poco', 'mucho', 'demasiado', 'casi', 'mas', 'tan', 'muy', 'pero', 'sino', 'aunque',
  'real', 'fake', 'falso', 'verdad', 'mentira', 'enserio', 'serio', 'neta', 'literal', 'same', 'true', 'false',
  'who', 'what', 'when', 'where', 'why', 'how', 'you', 'your', 'mine', 'my', 'me', 'him', 'her', 'they', 'them',
  'this', 'that', 'here', 'there', 'from', 'with', 'for', 'and', 'the', 'not', 'but', 'all', 'one', 'two', 'three'
]);

const AVATAR_RGBA_PY = `
import io, sys
from PIL import Image, ImageOps
raw = sys.stdin.buffer.read()
im = Image.open(io.BytesIO(raw)).convert("RGBA")
im = ImageOps.fit(im, (64, 64), method=Image.Resampling.LANCZOS)
sys.stdout.buffer.write(im.tobytes())
`.trim();

function isPrivateIp(ip) {
  const clean = String(ip || '').toLowerCase();
  if (clean.startsWith('::ffff:')) return isPrivateIp(clean.slice(7));
  const v = net.isIP(clean);
  if (v === 4) {
    const [a, b] = clean.split('.').map(Number);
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

async function assertPublicHttpUrl(rawUrl) {
  const parsed = new URL(String(rawUrl || '').trim());
  if (!['http:', 'https:'].includes(parsed.protocol)) {
    throw new Error('Protocolo no permitido.');
  }
  const host = parsed.hostname.toLowerCase();
  if (!host || host === 'localhost' || host.endsWith('.local') || host.endsWith('.internal')) {
    throw new Error('Host privado no permitido.');
  }
  if (net.isIP(host)) {
    if (isPrivateIp(host)) throw new Error('IP privada no permitida.');
    return parsed.toString();
  }
  const addrs = await dns.lookup(host, { all: true });
  if (!addrs || addrs.length === 0 || addrs.some((a) => isPrivateIp(a.address))) {
    throw new Error('El destino resuelve a una IP privada.');
  }
  return parsed.toString();
}

export function normalizeRobloxUsername(raw) {
  const cleaned = String(raw || '').trim().replace(/^@+/, '');
  if (!ROBLOX_USERNAME_RE.test(cleaned)) return '';
  return cleaned;
}

export function sanitizeFallbackRobloxName(raw) {
  const stripped = String(raw || '')
    .trim()
    .replace(/^@+/, '')
    .replace(/[^a-zA-Z0-9_]/g, '_')
    .replace(/_+/g, '_')
    .slice(0, 20);
  return ROBLOX_USERNAME_RE.test(stripped) ? stripped : '';
}

export function parseSkinVote(text) {
  const raw = String(text || '').trim();
  if (!raw || raw.length > 16) return null;
  const numMatch = raw.match(/^(10(?:\.0+)?|[1-9](?:\.[0-9])?)\s*(?:\/\s*10)?$/i);
  if (numMatch) {
    const val = parseFloat(numMatch[1]);
    if (Number.isFinite(val) && val >= 1 && val <= 10) return Math.round(val * 10) / 10;
  }
  const low = raw.toLowerCase();
  if (low === 'w' || low === 'fire' || low === '🔥' || low === 'goat') return 9.5;
  if (low === 'l' || low === 'mid' || low === '💀') return 4.0;
  return null;
}

export function parseRobloxLinkCommand(text, triggerMode = 'smart') {
  const raw = String(text || '').trim();
  if (!raw) return '';
  const prefixed = raw.match(/^(?:!(?:roblox|rbx|user|skin)|\/(?:roblox|rbx)|id\s*roblox|(?:mi\s+)?(?:usuario|user|nombre|roblox)(?:\s+es)?|soy)[:\s]+@?([a-zA-Z0-9_]{3,20})\b/i);
  if (prefixed) {
    const candidate = normalizeRobloxUsername(prefixed[1]);
    if (candidate && !CHAT_STOPWORDS.has(candidate.toLowerCase())) {
      return candidate;
    }
    return '';
  }
  const atMention = raw.match(/^@([a-zA-Z0-9_]{3,20})$/);
  if (atMention) {
    const candidate = normalizeRobloxUsername(atMention[1]);
    if (candidate && !CHAT_STOPWORDS.has(candidate.toLowerCase())) {
      return candidate;
    }
    return '';
  }
  if (triggerMode === 'command_only') {
    return '';
  }
  const bare = raw.match(/^([a-zA-Z0-9_]{3,20})$/);
  if (bare) {
    const candidate = normalizeRobloxUsername(bare[1]);
    if (!candidate) return '';
    const low = candidate.toLowerCase();
    // Ignorar palabras comunes, números puros, risas repetitivas o letras repetidas (ej. "aaaaa", "jajajaj", "12345")
    if (
      CHAT_STOPWORDS.has(low) ||
      /^\d+$/.test(candidate) ||
      /^(?:[jh]+[aei]+)+[jh]*$/i.test(candidate) ||
      /^([a-z])\1{2,}$/i.test(low) ||
      /^[aeiou]+$/i.test(low)
    ) {
      return '';
    }
    return candidate;
  }
  return '';
}

const robloxUserVerifyCache = new Map(); // Map<lowerName, { valid, userId, username, at }>

export async function verifyRobloxUsername(rawUsername) {
  const candidate = normalizeRobloxUsername(rawUsername);
  if (!candidate) return { valid: false, username: '', userId: 0 };
  const key = candidate.toLowerCase();
  const cached = robloxUserVerifyCache.get(key);
  if (cached && Date.now() - cached.at < 30 * 60 * 1000) {
    return cached;
  }
  try {
    const res = await fetch('https://users.roblox.com/v1/usernames/users', {
      method: 'POST',
      signal: AbortSignal.timeout(3500),
      headers: {
        'Content-Type': 'application/json',
        'Accept': 'application/json',
        'User-Agent': 'Projecto9x/2.8'
      },
      body: JSON.stringify({
        usernames: [candidate],
        excludeBannedUsers: true
      })
    });
    if (!res.ok) {
      return { valid: false, username: '', userId: 0, transientError: true };
    }
    const json = await res.json();
    const hit = Array.isArray(json?.data)
      ? json.data.find((u) => String(u?.name || '').toLowerCase() === key && Number(u?.id) > 0)
      : null;
    const entry = hit
      ? { valid: true, userId: Number(hit.id), username: String(hit.name), at: Date.now() }
      : { valid: false, userId: 0, username: '', at: Date.now() };
    robloxUserVerifyCache.set(key, entry);
    if (robloxUserVerifyCache.size > 600) {
      const oldest = robloxUserVerifyCache.keys().next().value;
      if (oldest !== undefined) robloxUserVerifyCache.delete(oldest);
    }
    return entry;
  } catch {
    return { valid: false, username: '', userId: 0, transientError: true };
  }
}

function convertImageToRgba64(imgBuffer) {
  return new Promise((resolve, reject) => {
    let settled = false;
    const done = (err, val) => {
      if (settled) return;
      settled = true;
      clearTimeout(timer);
      if (err) reject(err);
      else resolve(val);
    };
    const proc = spawn(SYSTEM_PYTHON, ['-c', AVATAR_RGBA_PY], {
      stdio: ['pipe', 'pipe', 'pipe']
    });
    const outChunks = [];
    const errChunks = [];
    const timer = setTimeout(() => {
      try { proc.kill('SIGKILL'); } catch {}
      done(new Error('Timeout procesando avatar'));
    }, 5000);
    timer.unref?.();

    proc.stdin.on('error', () => {});
    proc.stdout.on('data', (c) => outChunks.push(c));
    proc.stderr.on('data', (c) => errChunks.push(c));
    proc.on('error', (err) => done(err));
    proc.on('close', (code) => {
      const out = Buffer.concat(outChunks);
      if (code !== 0 || out.length !== 64 * 64 * 4) {
        done(new Error(`Error convirtiendo avatar (${code}): ${Buffer.concat(errChunks).toString('utf8').slice(0, 120)}`));
        return;
      }
      done(null, out);
    });
    proc.stdin.end(imgBuffer);
  });
}

export class RobloxBridge extends EventEmitter {
  constructor(options = {}) {
    super();
    this.configPath = options.configPath || DEFAULT_CONFIG_PATH;
    this.linksPath = options.linksPath || DEFAULT_LINKS_PATH;
    this.isDestroyed = false;

    this.config = this._loadConfig();
    this.explicitLinks = this._loadLinks(); // Map<tiktokLower, { tiktokUser, robloxUsername, updatedAt }>
    this.viewerMeta = new Map(); // Map<tiktokLower, { tiktokUser, nickname, avatarUrl }>
    this.likeLeaderboard = new Map(); // Map<tiktokLower, { tiktokUser, nickname, robloxUsername, isLinked, avatarUrl, likes, lastAt }>
    this.viewerActivity = new Map(); // Contador invisible por usuario (joins, chats, likes, follows, gifts, dethrones)
    this.currentMainDonor = null;
    this.skinRating = { sum: 0, count: 0, voters: new Set() };
    this.lastChatSwitchAt = 0;
    this.chatQueue = []; // Cola normal de usuarios del chat (rotación cada 7s)
    this.priorityQueue = []; // Cola prioritaria VIP (siempre salta antes que chatQueue)
    this.priorityUntil = 0;
    this.statueOwner = null; // { tiktokUser, robloxUsername, totalCoins }
    this.queueTimer = setInterval(() => this._tickChatQueue(), 1200);
    this.queueTimer.unref?.();

    this.seq = 0;
    this.musicStartedAt = Date.now();
    this.likePromoSeq = 0;
    this.events = [];
    this.maxEvents = 120;
    this.totalViewers = 0;
    this.lastEffectIdx = -1;

    this.avatarCache = new Map(); // Map<tiktokLower, { b64, avatarUrl, fetchedAt }>
    this.avatarInFlight = new Map();

    this.slSocket = null;
    this.slPingTimer = null;
    this.slReconnectTimer = null;
    this.slState = 'disconnected'; // disconnected | connecting | connected | error
    this.slLastError = '';
    this.slStopped = false;
  }

  _loadConfig() {
    const defaults = {
      enabled: true,
      tiktokFallback: true,
      tiktokTarget: '',
      streamlabsSocketToken: '',
      musicStyle: 'edm',
      danceBpm: DANCE_MUSIC_STYLES.edm.bpm,
      audioMode: 'web_dj',
      webMusicTrack: '',
      webMusicVolume: 65,
      webMusicPaused: false,
      robloxSoundId: '',
      robloxSoundVolume: 65,
      robloxSoundPlaying: false,
      shieldEnabled: true,
      shieldIgnoreOneCoinGifts: true,
      shieldCooldownSec: 30,
      minShieldCoins: 2,
      cameraPreset: 'auto',
      cameraSpeed: 1.0,
      cameraFocusEnabled: true,
      cameraFocusSec: 4,
      stageMode: 'auto',
      stageRotateSec: 30,
      chatTriggerMode: 'smart'
    };
    try {
      if (fs.existsSync(this.configPath)) {
        const parsed = JSON.parse(fs.readFileSync(this.configPath, 'utf8'));
        if (parsed && typeof parsed === 'object') {
          if (!this.musicStartedAt) this.musicStartedAt = Date.now();
          const style = normalizeMusicStyle(parsed.musicStyle);
          const bpmRaw = Number(parsed.danceBpm);
          const bpm = Number.isFinite(bpmRaw) ? Math.max(70, Math.min(165, Math.round(bpmRaw))) : DANCE_MUSIC_STYLES[style].bpm;
          const volRaw = Number(parsed.robloxSoundVolume);
          const vol = Number.isFinite(volRaw) ? Math.max(0, Math.min(100, Math.round(volRaw))) : 65;
          const webVolRaw = Number(parsed.webMusicVolume);
          const webMusicVolume = Number.isFinite(webVolRaw) ? Math.max(0, Math.min(100, Math.round(webVolRaw))) : 65;
          const audioMode = ['web_dj', 'roblox_game', 'silent'].includes(parsed.audioMode) ? parsed.audioMode : 'web_dj';
          const shieldSecRaw = Number(parsed.shieldCooldownSec);
          const shieldCooldownSec = Number.isFinite(shieldSecRaw) ? Math.max(5, Math.min(180, Math.round(shieldSecRaw))) : 30;
          const minCoinsRaw = Number(parsed.minShieldCoins);
          const minShieldCoins = Number.isFinite(minCoinsRaw) ? Math.max(2, Math.min(10000, Math.round(minCoinsRaw))) : 2;
          const camSpdRaw = Number(parsed.cameraSpeed);
          const cameraSpeed = Number.isFinite(camSpdRaw) ? Math.max(0.4, Math.min(2.2, Math.round(camSpdRaw * 10) / 10)) : 1.0;
          const camFocusRaw = Number(parsed.cameraFocusSec);
          const cameraFocusSec = Number.isFinite(camFocusRaw) ? Math.max(2, Math.min(10, Math.round(camFocusRaw))) : 4;
          return {
            ...defaults,
            ...parsed,
            musicStyle: style,
            danceBpm: bpm,
            audioMode,
            webMusicTrack: String(parsed.webMusicTrack || '').trim(),
            webMusicVolume,
            webMusicPaused: Boolean(parsed.webMusicPaused),
            robloxSoundId: normalizeRobloxSoundId(parsed.robloxSoundId),
            robloxSoundVolume: vol,
            robloxSoundPlaying: Boolean(parsed.robloxSoundPlaying),
            shieldEnabled: parsed.shieldEnabled !== false,
            shieldIgnoreOneCoinGifts: parsed.shieldIgnoreOneCoinGifts !== false,
            shieldCooldownSec,
            minShieldCoins,
            cameraPreset: normalizeCameraPreset(parsed.cameraPreset),
            cameraSpeed,
            cameraFocusEnabled: parsed.cameraFocusEnabled !== false,
            cameraFocusSec,
            stageMode: normalizeStageMode(parsed.stageMode),
            stageRotateSec: Number.isFinite(Number(parsed.stageRotateSec))
              ? Math.max(10, Math.min(180, Math.round(Number(parsed.stageRotateSec))))
              : 30,
            chatTriggerMode: normalizeChatTriggerMode(parsed.chatTriggerMode)
          };
        }
      }
    } catch {}
    return defaults;
  }

  _saveConfig() {
    atomicWriteFileSync(this.configPath, JSON.stringify(this.config, null, 2), { mode: 0o600 });
  }

  _loadLinks() {
    const map = new Map();
    try {
      if (fs.existsSync(this.linksPath)) {
        const parsed = JSON.parse(fs.readFileSync(this.linksPath, 'utf8'));
        if (parsed && typeof parsed === 'object') {
          for (const [k, v] of Object.entries(parsed)) {
            const uname = normalizeRobloxUsername(v?.robloxUsername || v);
            if (k && uname) {
              map.set(k.toLowerCase(), {
                tiktokUser: String(v?.tiktokUser || k),
                robloxUsername: uname,
                updatedAt: Number(v?.updatedAt || Date.now())
              });
            }
          }
        }
      }
    } catch {}
    return map;
  }

  _saveLinks() {
    const obj = {};
    for (const [k, v] of this.explicitLinks) {
      obj[k] = v;
    }
    atomicWriteFileSync(this.linksPath, JSON.stringify(obj, null, 2), { mode: 0o600 });
  }

  start() {
    if (this.config.streamlabsSocketToken) {
      this.connectStreamlabs();
    }
  }

  updateConfig(updates = {}) {
    if (!updates || typeof updates !== 'object') return this.getPublicConfig();
    if (updates.enabled !== undefined) this.config.enabled = Boolean(updates.enabled);
    if (updates.tiktokFallback !== undefined) this.config.tiktokFallback = Boolean(updates.tiktokFallback);
    if (updates.tiktokTarget !== undefined) this.config.tiktokTarget = cleanHandle(updates.tiktokTarget);
    let styleChanged = false;
    if (updates.musicStyle !== undefined) {
      const nextStyle = normalizeMusicStyle(updates.musicStyle);
      if (nextStyle !== this.config.musicStyle) {
        this.config.musicStyle = nextStyle;
        styleChanged = true;
        if (updates.danceBpm === undefined) {
          this.config.danceBpm = DANCE_MUSIC_STYLES[nextStyle].bpm;
        }
      }
    }
    if (updates.danceBpm !== undefined) {
      const nextBpm = Number(updates.danceBpm);
      if (Number.isFinite(nextBpm)) {
        this.config.danceBpm = Math.max(70, Math.min(165, Math.round(nextBpm)));
        styleChanged = true;
      }
    }
    if (updates.webMusicTrack !== undefined) {
      const nextTrack = path.basename(String(updates.webMusicTrack || '').trim());
      if (nextTrack !== this.config.webMusicTrack) {
        this.musicStartedAt = Date.now();
        if (updates.danceBpm === undefined && TRACK_AUDIO_META[nextTrack]) {
          this.config.danceBpm = TRACK_AUDIO_META[nextTrack].bpm;
        }
      }
      this.config.webMusicTrack = nextTrack;
    }
    if (updates.webMusicVolume !== undefined) {
      const nextWebVol = Number(updates.webMusicVolume);
      if (Number.isFinite(nextWebVol)) {
        this.config.webMusicVolume = Math.max(0, Math.min(100, Math.round(nextWebVol)));
      }
    }
    if (updates.webMusicPaused !== undefined) {
      const nextPaused = Boolean(updates.webMusicPaused);
      if (nextPaused !== Boolean(this.config.webMusicPaused)) {
        this.config.webMusicPaused = nextPaused;
        this.musicStartedAt = Date.now();
      }
    }
    if (updates.audioMode !== undefined && ['web_dj', 'roblox_game', 'silent'].includes(updates.audioMode)) {
      if (updates.audioMode === 'web_dj' && this.config.audioMode !== 'web_dj') {
        this.musicStartedAt = Date.now();
      }
      this.config.audioMode = updates.audioMode;
    }
    if (updates.shieldEnabled !== undefined) {
      this.config.shieldEnabled = Boolean(updates.shieldEnabled);
      if (!this.config.shieldEnabled && this.currentMainDonor) {
        this.currentMainDonor.shieldUntil = 0;
        this.currentMainDonor.shieldRemainingSec = 0;
      }
    }
    if (updates.shieldIgnoreOneCoinGifts !== undefined) {
      this.config.shieldIgnoreOneCoinGifts = Boolean(updates.shieldIgnoreOneCoinGifts);
    }
    if (updates.shieldCooldownSec !== undefined) {
      const nextSec = Number(updates.shieldCooldownSec);
      if (Number.isFinite(nextSec)) {
        this.config.shieldCooldownSec = Math.max(5, Math.min(180, Math.round(nextSec)));
      }
    }
    if (updates.minShieldCoins !== undefined) {
      const nextMin = Number(updates.minShieldCoins);
      if (Number.isFinite(nextMin)) {
        this.config.minShieldCoins = Math.max(2, Math.min(10000, Math.round(nextMin)));
      }
    }
    if (updates.cameraPreset !== undefined) {
      this.config.cameraPreset = normalizeCameraPreset(updates.cameraPreset);
    }
    if (updates.cameraSpeed !== undefined) {
      const spd = Number(updates.cameraSpeed);
      if (Number.isFinite(spd)) {
        this.config.cameraSpeed = Math.max(0.4, Math.min(2.2, Math.round(spd * 10) / 10));
      }
    }
    if (updates.cameraFocusEnabled !== undefined) {
      this.config.cameraFocusEnabled = Boolean(updates.cameraFocusEnabled);
    }
    if (updates.cameraFocusSec !== undefined) {
      const sec = Number(updates.cameraFocusSec);
      if (Number.isFinite(sec)) {
        this.config.cameraFocusSec = Math.max(2, Math.min(10, Math.round(sec)));
      }
    }
    let stageChanged = false;
    if (updates.stageMode !== undefined) {
      const nextStage = normalizeStageMode(updates.stageMode);
      if (nextStage !== this.config.stageMode) {
        this.config.stageMode = nextStage;
        stageChanged = true;
      }
    }
    if (updates.stageRotateSec !== undefined) {
      const rot = Number(updates.stageRotateSec);
      if (Number.isFinite(rot)) {
        this.config.stageRotateSec = Math.max(10, Math.min(180, Math.round(rot)));
      }
    }
    if (updates.chatTriggerMode !== undefined) {
      this.config.chatTriggerMode = normalizeChatTriggerMode(updates.chatTriggerMode);
    }
    if (updates.robloxSoundId !== undefined) {
      this.config.robloxSoundId = normalizeRobloxSoundId(updates.robloxSoundId);
      if (!this.config.robloxSoundId) {
        this.config.robloxSoundPlaying = false;
      }
    }
    if (updates.robloxSoundVolume !== undefined) {
      const nextVol = Number(updates.robloxSoundVolume);
      if (Number.isFinite(nextVol)) {
        this.config.robloxSoundVolume = Math.max(0, Math.min(100, Math.round(nextVol)));
      }
    }
    if (updates.robloxSoundPlaying !== undefined) {
      this.config.robloxSoundPlaying = Boolean(updates.robloxSoundPlaying) && Boolean(this.config.robloxSoundId);
    }
    let tokenChanged = false;
    if (updates.streamlabsSocketToken !== undefined) {
      const nextToken = String(updates.streamlabsSocketToken || '').trim();
      if (nextToken !== this.config.streamlabsSocketToken) {
        this.config.streamlabsSocketToken = nextToken;
        tokenChanged = true;
      }
    }
    this._saveConfig();
    if (styleChanged) {
      this._pushEvent({
        type: 'style',
        musicStyle: this.config.musicStyle,
        danceBpm: this.config.danceBpm
      });
    }
    if (stageChanged && this.config.stageMode !== 'auto') {
      this._pushEvent({
        type: 'stage_change',
        stageId: this.config.stageMode
      });
    }
    if (tokenChanged) {
      this.disconnectStreamlabs();
      if (this.config.streamlabsSocketToken) {
        this.connectStreamlabs();
      }
    }
    this._emitState();
    return this.getPublicConfig();
  }

  syncMusicClockNow() {
    this.musicStartedAt = Date.now();
    this._emitState();
    return this.musicStartedAt;
  }

  getPublicConfig() {
    const musicStyle = normalizeMusicStyle(this.config.musicStyle);
    const webMusicTrack = String(this.config.webMusicTrack || '');
    const trackMeta = webMusicTrack ? TRACK_AUDIO_META[path.basename(webMusicTrack)] : null;
    const danceBpm = trackMeta
      ? trackMeta.bpm
      : (Number.isFinite(Number(this.config.danceBpm))
        ? Math.max(70, Math.min(165, Math.round(Number(this.config.danceBpm))))
        : DANCE_MUSIC_STYLES[musicStyle].bpm);
    return {
      enabled: Boolean(this.config.enabled),
      tiktokFallback: this.config.tiktokFallback !== false,
      tiktokTarget: this.config.tiktokTarget || '',
      musicStyle,
      danceBpm,
      musicPhaseSec: trackMeta ? trackMeta.phaseSec : 0,
      musicDurationSec: trackMeta ? trackMeta.durationSec : 0,
      audioMode: ['web_dj', 'roblox_game', 'silent'].includes(this.config.audioMode) ? this.config.audioMode : 'web_dj',
      webMusicTrack,
      webMusicVolume: Number.isFinite(Number(this.config.webMusicVolume))
        ? Math.max(0, Math.min(100, Math.round(Number(this.config.webMusicVolume))))
        : 65,
      webMusicPaused: Boolean(this.config.webMusicPaused),
      musicStartedAt: this.musicStartedAt || Date.now(),
      robloxSoundId: normalizeRobloxSoundId(this.config.robloxSoundId),
      robloxSoundVolume: Number.isFinite(Number(this.config.robloxSoundVolume))
        ? Math.max(0, Math.min(100, Math.round(Number(this.config.robloxSoundVolume))))
        : 65,
      robloxSoundPlaying: Boolean(this.config.robloxSoundPlaying && this.config.robloxSoundId),
      shieldEnabled: this.config.shieldEnabled !== false,
      shieldIgnoreOneCoinGifts: this.config.shieldIgnoreOneCoinGifts !== false,
      shieldCooldownSec: Number.isFinite(Number(this.config.shieldCooldownSec))
        ? Math.max(5, Math.min(180, Math.round(Number(this.config.shieldCooldownSec))))
        : 30,
      minShieldCoins: Number.isFinite(Number(this.config.minShieldCoins))
        ? Math.max(2, Math.min(10000, Math.round(Number(this.config.minShieldCoins))))
        : 2,
      cameraPreset: normalizeCameraPreset(this.config.cameraPreset),
      cameraSpeed: Number.isFinite(Number(this.config.cameraSpeed))
        ? Math.max(0.4, Math.min(2.2, Math.round(Number(this.config.cameraSpeed) * 10) / 10))
        : 1.0,
      cameraFocusEnabled: this.config.cameraFocusEnabled !== false,
      cameraFocusSec: Number.isFinite(Number(this.config.cameraFocusSec))
        ? Math.max(2, Math.min(10, Math.round(Number(this.config.cameraFocusSec))))
        : 4,
      stageMode: normalizeStageMode(this.config.stageMode),
      stageRotateSec: Number.isFinite(Number(this.config.stageRotateSec))
        ? Math.max(10, Math.min(180, Math.round(Number(this.config.stageRotateSec))))
        : 30,
      chatTriggerMode: normalizeChatTriggerMode(this.config.chatTriggerMode),
      hasStreamlabsToken: Boolean(this.config.streamlabsSocketToken),
      streamlabsState: this.slState,
      streamlabsError: this.slLastError || ''
    };
  }

  resolveRobloxIdentity(tiktokUser, explicitHint = '') {
    const clean = cleanHandle(tiktokUser) || 'viewer';
    const key = clean.toLowerCase();
    const linked = this.explicitLinks.get(key);
    if (linked?.robloxUsername) {
      return {
        tiktokUser: clean,
        robloxUsername: linked.robloxUsername,
        isLinked: true
      };
    }
    const hint = normalizeRobloxUsername(explicitHint);
    if (hint) {
      return {
        tiktokUser: clean,
        robloxUsername: hint,
        isLinked: true
      };
    }
    if (this.config.tiktokFallback !== false) {
      const fb = sanitizeFallbackRobloxName(clean);
      if (fb) {
        return {
          tiktokUser: clean,
          robloxUsername: fb,
          isLinked: false
        };
      }
    }
    return {
      tiktokUser: clean,
      robloxUsername: '',
      isLinked: false
    };
  }

  _rememberMeta(tiktokUser, nickname = '', avatarUrl = '', followingCount = null, followerCount = null) {
    const clean = cleanHandle(tiktokUser);
    if (!clean) return;
    const key = clean.toLowerCase();
    const prev = this.viewerMeta.get(key) || {
      tiktokUser: clean,
      nickname: clean,
      avatarUrl: '',
      followingCount: 0,
      followerCount: 0
    };
    const nextFollowing = (followingCount !== null && Number.isFinite(Number(followingCount)) && Number(followingCount) > 0)
      ? Math.floor(Number(followingCount))
      : (prev.followingCount || 0);
    const nextFollower = (followerCount !== null && Number.isFinite(Number(followerCount)) && Number(followerCount) > 0)
      ? Math.floor(Number(followerCount))
      : (prev.followerCount || 0);
    const next = {
      tiktokUser: clean,
      nickname: String(nickname || prev.nickname || clean).trim() || clean,
      avatarUrl: String(avatarUrl || prev.avatarUrl || '').trim(),
      followingCount: nextFollowing,
      followerCount: nextFollower
    };
    this.viewerMeta.delete(key);
    this.viewerMeta.set(key, next);
    while (this.viewerMeta.size > 4000) {
      const oldest = this.viewerMeta.keys().next().value;
      if (oldest === undefined) break;
      this.viewerMeta.delete(oldest);
    }
  }

  _pickExpulsionEffect(requested = '') {
    if (requested && EXPULSION_EFFECTS.includes(requested)) {
      this.lastEffectIdx = EXPULSION_EFFECTS.indexOf(requested);
      return requested;
    }
    this.lastEffectIdx = (this.lastEffectIdx + 1) % EXPULSION_EFFECTS.length;
    return EXPULSION_EFFECTS[this.lastEffectIdx];
  }

  _pushEvent(payload) {
    this.seq += 1;
    const entry = {
      seq: this.seq,
      ts: Date.now(),
      ...payload
    };
    this.events.push(entry);
    if (this.events.length > this.maxEvents) {
      this.events.shift();
    }
    this.emit('poll_wake');
    return entry;
  }

  _getTopLikes(limit = 2) {
    return Array.from(this.likeLeaderboard.values())
      .sort((a, b) => {
        const aQual = a.likes >= LIKE_MILESTONE_STEP ? 1 : 0;
        const bQual = b.likes >= LIKE_MILESTONE_STEP ? 1 : 0;
        if (bQual !== aQual) return bQual - aQual;
        if (aQual === 1 && (b.promotedSeq || 0) !== (a.promotedSeq || 0)) {
          return (b.promotedSeq || 0) - (a.promotedSeq || 0);
        }
        return (b.likes - a.likes) || (b.lastAt - a.lastAt);
      })
      .slice(0, limit)
      .map((item, index) => ({
        rank: index + 1,
        tiktokUser: item.tiktokUser,
        nickname: item.nickname,
        robloxUsername: item.robloxUsername,
        isLinked: Boolean(item.isLinked),
        avatarUrl: item.avatarUrl || '',
        hasAvatar: Boolean(item.avatarUrl),
        likes: item.likes
      }));
  }

  _syncUserIdentityEverywhere(key, resolved, meta) {
    const lb = this.likeLeaderboard.get(key);
    if (lb) {
      lb.robloxUsername = resolved.robloxUsername;
      lb.isLinked = resolved.isLinked;
      if (meta?.nickname) lb.nickname = meta.nickname;
      if (meta?.avatarUrl) lb.avatarUrl = meta.avatarUrl;
    }
    const act = this.viewerActivity.get(key);
    if (act) {
      act.robloxUsername = resolved.robloxUsername;
      act.isLinked = resolved.isLinked;
      if (meta?.nickname) act.nickname = meta.nickname;
      if (meta?.avatarUrl) act.avatarUrl = meta.avatarUrl;
    }
    if (this.currentMainDonor && this.currentMainDonor.tiktokUser.toLowerCase() === key) {
      this.currentMainDonor.robloxUsername = resolved.robloxUsername;
      this.currentMainDonor.isLinked = resolved.isLinked;
      if (meta?.nickname) this.currentMainDonor.nickname = meta.nickname;
      if (meta?.avatarUrl) this.currentMainDonor.avatarUrl = meta.avatarUrl;
    }
  }

  _touchActivity(tiktokUser, {
    nickname = '',
    avatarUrl = '',
    explicitRobloxUser = '',
    action = 'seen',
    likesDelta = 0,
    coinsDelta = 0,
    giftsDelta = 0,
    dethronesDelta = 0,
    chatsDelta = 0,
    followsDelta = 0,
    joinsDelta = 0
  } = {}) {
    const clean = cleanHandle(tiktokUser);
    if (!clean) return null;
    const key = clean.toLowerCase();
    this._rememberMeta(clean, nickname, avatarUrl);
    const meta = this.viewerMeta.get(key);
    const resolved = this.resolveRobloxIdentity(clean, explicitRobloxUser);
    const now = Date.now();

    let rec = this.viewerActivity.get(key);
    if (!rec) {
      rec = {
        tiktokUser: clean,
        nickname: meta?.nickname || clean,
        robloxUsername: resolved.robloxUsername,
        isLinked: resolved.isLinked,
        avatarUrl: meta?.avatarUrl || '',
        likes: 0,
        giftsCount: 0,
        totalCoins: 0,
        dethrones: 0,
        chats: 0,
        follows: 0,
        joins: 0,
        score: 0,
        firstSeenAt: now,
        lastActionType: action,
        lastAt: now
      };
      this.viewerActivity.set(key, rec);
    }

    rec.tiktokUser = clean;
    rec.nickname = meta?.nickname || rec.nickname || clean;
    if (meta?.avatarUrl) rec.avatarUrl = meta.avatarUrl;
    rec.robloxUsername = resolved.robloxUsername;
    rec.isLinked = resolved.isLinked;
    rec.likes += Math.max(0, Number(likesDelta) || 0);
    rec.giftsCount += Math.max(0, Number(giftsDelta) || 0);
    rec.totalCoins += Math.max(0, Number(coinsDelta) || 0);
    rec.dethrones += Math.max(0, Number(dethronesDelta) || 0);
    rec.chats += Math.max(0, Number(chatsDelta) || 0);
    rec.follows += Math.max(0, Number(followsDelta) || 0);
    rec.joins += Math.max(0, Number(joinsDelta) || 0);
    rec.score = (rec.totalCoins * 50) + (rec.dethrones * 120) + rec.likes + (rec.follows * 25) + (rec.chats * 2) + rec.joins;
    rec.lastActionType = action;
    rec.lastAt = now;

    if (this.viewerActivity.size > 2000) {
      const sorted = Array.from(this.viewerActivity.entries()).sort((a, b) => (b[1].score - a[1].score) || (b[1].lastAt - a[1].lastAt));
      this.viewerActivity = new Map(sorted.slice(0, 1400));
    }
    return rec;
  }

  _getActivitySummary(limit = 12) {
    return Array.from(this.viewerActivity.values())
      .sort((a, b) => (b.score - a.score) || (b.lastAt - a.lastAt))
      .slice(0, limit)
      .map((r) => ({ ...r }));
  }

  linkViewerAccount(tiktokUser, robloxUsername, { nickname = '', avatarUrl = '' } = {}) {
    const clean = cleanHandle(tiktokUser);
    const validRbx = normalizeRobloxUsername(robloxUsername);
    if (!clean || !validRbx) return null;
    const key = clean.toLowerCase();
    const prevLink = this.explicitLinks.get(key);
    this._rememberMeta(clean, nickname, avatarUrl);
    const meta = this.viewerMeta.get(key);

    this.explicitLinks.delete(key);
    this.explicitLinks.set(key, {
      tiktokUser: clean,
      robloxUsername: validRbx,
      updatedAt: Date.now()
    });
    while (this.explicitLinks.size > 2000) {
      const oldest = this.explicitLinks.keys().next().value;
      if (oldest === undefined) break;
      this.explicitLinks.delete(oldest);
    }
    this._saveLinks();

    const resolved = { tiktokUser: clean, robloxUsername: validRbx, isLinked: true };
    this._syncUserIdentityEverywhere(key, resolved, meta);
    this._touchActivity(clean, { nickname, avatarUrl, explicitRobloxUser: validRbx, action: 'link' });

    const changed = !prevLink || prevLink.robloxUsername.toLowerCase() !== validRbx.toLowerCase();
    const ev = this._pushEvent({
      type: 'link',
      tiktokUser: clean,
      nickname: meta?.nickname || clean,
      robloxUsername: validRbx,
      isLinked: true,
      unchanged: !changed,
      avatarUrl: meta?.avatarUrl || '',
      hasAvatar: Boolean(meta?.avatarUrl)
    });
    this._emitState();
    return ev;
  }

  recordGiftDonation({
    source = 'tiktok',
    tiktokUser,
    nickname = '',
    avatarUrl = '',
    giftName = 'Gift',
    coins = 1,
    repeatCount = 1,
    amountText = '',
    explicitRobloxUser = '',
    effectType = ''
  } = {}) {
    if (!this.config.enabled) return null;
    const clean = cleanHandle(tiktokUser) || 'donor';
    const key = clean.toLowerCase();
    this._rememberMeta(clean, nickname, avatarUrl);
    const meta = this.viewerMeta.get(key);
    const resolved = this.resolveRobloxIdentity(clean, explicitRobloxUser);
    const totalCoins = Math.max(1, Math.round(Number(coins || 1) * Number(repeatCount || 1)));
    const now = Date.now();

    const pubCfg = this.getPublicConfig();
    const prevDonor = this.currentMainDonor;
    const prevKey = prevDonor?.tiktokUser ? String(prevDonor.tiktokUser).toLowerCase() : '';
    const isSameKing = prevKey !== '' && prevKey === key;

    // 4 Regalos Épicos exactos (primero por nombre explícito, luego por monedas: 15 / 30 / 100 / 299):
    const gLow = String(giftName || '').toLowerCase();
    let giftAction = 'priority_plus';
    let autoEffect = 'priority_vip';
    let priorityTier = 1;
    let prioritySec = 30;
    if (/corgi|statue|estatua|lion|leon|universe|whale/.test(gLow)) {
      giftAction = 'statue';
      autoEffect = 'statue_summon';
      priorityTier = 4;
      prioritySec = 30;
    } else if (/hand\s*heart|fatality|galaxy|corazones|heart\s*hands/.test(gLow)) {
      giftAction = 'fatality';
      autoEffect = 'fatality_slam';
      priorityTier = 3;
      prioritySec = 20;
    } else if (/doughnut|donut|dona|meteor|meteoro/.test(gLow)) {
      giftAction = 'meteor';
      autoEffect = 'meteor_dash';
      priorityTier = 2;
      prioritySec = 15;
    } else if (totalCoins >= 299) {
      giftAction = 'statue';
      autoEffect = 'statue_summon';
      priorityTier = 4;
      prioritySec = 30;
    } else if (totalCoins >= 100) {
      giftAction = 'fatality';
      autoEffect = 'fatality_slam';
      priorityTier = 3;
      prioritySec = 20;
    } else if (totalCoins >= 30) {
      giftAction = 'meteor';
      autoEffect = 'meteor_dash';
      priorityTier = 2;
      prioritySec = 15;
    } else {
      giftAction = 'priority_plus';
      autoEffect = 'priority_vip';
      priorityTier = 1;
      prioritySec = 30;
    }
    const effect = effectType ? this._pickExpulsionEffect(effectType) : autoEffect;

    // Reglas reales de Prioridad:
    // - Meteor / Fatality / Statue (tier >= 2) SIEMPRE rompen y ejecutan su efecto épico al instante!
    // - Priority Plus (tier 1) salta delante de TODA la cola del chat; si otro VIP ya está activo,
    //   entra a priorityQueue (ordenado por tier/monedas) para salir apenas termine el temporizador.
    const vipActive = Boolean(prevDonor && now < this.priorityUntil);
    if (!isSameKing && vipActive && priorityTier === 1) {
      this._touchActivity(clean, {
        nickname,
        avatarUrl,
        explicitRobloxUser,
        action: 'priority_queued',
        coinsDelta: totalCoins,
        giftsDelta: 1,
        dethronesDelta: 0
      });
      const queuedEntry = {
        source,
        tiktokUser: clean,
        nickname: meta?.nickname || clean,
        robloxUsername: resolved.robloxUsername,
        isLinked: resolved.isLinked,
        avatarUrl: meta?.avatarUrl || '',
        hasAvatar: Boolean(meta?.avatarUrl),
        followingCount: Number(meta?.followingCount || 0),
        followerCount: Number(meta?.followerCount || 0),
        giftName: String(giftName || 'Priority Plus').trim(),
        coins: Number(coins || 1),
        repeatCount: Number(repeatCount || 1),
        totalCoins,
        amountText: String(amountText || `${totalCoins} coins`),
        effectType: effect,
        giftAction,
        priorityTier,
        prioritySec,
        queuedAt: now
      };
      this.priorityQueue.push(queuedEntry);
      this.priorityQueue.sort((a, b) => (b.priorityTier - a.priorityTier) || (b.totalCoins - a.totalCoins) || (a.queuedAt - b.queuedAt));
      if (this.priorityQueue.length > 30) this.priorityQueue.length = 30;
      const queuedEv = this._pushEvent({
        type: 'priority_queued',
        ...queuedEntry,
        position: this.priorityQueue.indexOf(queuedEntry) + 1,
        priorityQueueCount: this.priorityQueue.length
      });
      this._emitState();
      return queuedEv;
    }

    const isDethrone = prevKey !== '' && !isSameKing;
    this._touchActivity(clean, {
      nickname,
      avatarUrl,
      explicitRobloxUser,
      action: isDethrone ? 'dethrone' : 'gift',
      coinsDelta: totalCoins,
      giftsDelta: 1,
      dethronesDelta: isDethrone ? 1 : 0
    });

    const streakCoins = isSameKing
      ? (Number(prevDonor.streakCoins || prevDonor.totalCoins || 0) + totalCoins)
      : totalCoins;
    const streakGifts = isSameKing ? (Number(prevDonor.streakGifts || 1) + 1) : 1;
    const kingLevel = Math.min(10, 1 + Math.floor(Math.log2(1 + streakCoins / 15)));
    const minShield = Math.max(1, Number(pubCfg.minShieldCoins) || 2);
    const ignoreOneCoin = pubCfg.shieldIgnoreOneCoinGifts !== false;
    const eligibleForShield = pubCfg.shieldEnabled !== false &&
      totalCoins >= minShield &&
      (!ignoreOneCoin || totalCoins > 1);
    const cfgShieldSec = Number(pubCfg.shieldCooldownSec);
    const effShieldSec = (Number.isFinite(cfgShieldSec) && cfgShieldSec >= 5 && cfgShieldSec !== 30)
      ? Math.min(180, Math.round(cfgShieldSec))
      : prioritySec;
    const shieldUntil = eligibleForShield ? (now + effShieldSec * 1000) : 0;
    this.priorityUntil = shieldUntil;
    if (giftAction === 'statue') {
      this.statueOwner = {
        tiktokUser: clean,
        robloxUsername: resolved.robloxUsername || clean,
        totalCoins
      };
    }

    const donor = {
      source,
      tiktokUser: clean,
      nickname: meta?.nickname || clean,
      robloxUsername: resolved.robloxUsername,
      isLinked: resolved.isLinked,
      avatarUrl: meta?.avatarUrl || '',
      hasAvatar: Boolean(meta?.avatarUrl),
      followingCount: Number(meta?.followingCount || 0),
      followerCount: Number(meta?.followerCount || 0),
      giftName: String(giftName || 'Gift').trim(),
      coins: Number(coins || 1),
      repeatCount: Number(repeatCount || 1),
      totalCoins,
      streakCoins,
      streakGifts,
      kingLevel,
      shieldUntil,
      shieldRemainingSec: eligibleForShield ? effShieldSec : 0,
      amountText: String(amountText || `${totalCoins} coins`),
      effectType: effect,
      giftAction,
      priorityTier,
      priorityUntil: this.priorityUntil,
      priorityRemainingSec: eligibleForShield ? effShieldSec : 0,
      donatedAt: isSameKing ? (prevDonor.donatedAt || now) : now,
      lastGiftAt: now
    };

    if (!isSameKing) {
      this._resetSkinRating();
    }
    this.currentMainDonor = donor;
    // Emitir siempre 'gift' para que Meteor / Fatality / Statue / Priority Plus disparen sus VFX épicos siempre
    const ev = this._pushEvent({
      type: 'gift',
      ...donor
    });
    this._emitState();
    return ev;
  }

  recordLikes({ tiktokUser, nickname = '', avatarUrl = '', count = 1 } = {}) {
    if (!this.config.enabled) return null;
    const clean = cleanHandle(tiktokUser);
    if (!clean) return null;
    const key = clean.toLowerCase();
    const delta = Math.max(1, Math.round(Number(count) || 1));
    this._rememberMeta(clean, nickname, avatarUrl);
    const meta = this.viewerMeta.get(key);
    const resolved = this.resolveRobloxIdentity(clean);
    this._touchActivity(clean, { nickname, avatarUrl, action: 'like', likesDelta: delta });

    const existing = this.likeLeaderboard.get(key);
    let crossedMilestone = 0;
    if (existing) {
      const prevMilestone = Math.floor(existing.likes / LIKE_MILESTONE_STEP);
      existing.likes += delta;
      existing.lastAt = Date.now();
      existing.robloxUsername = resolved.robloxUsername;
      existing.isLinked = resolved.isLinked;
      if (meta?.nickname) existing.nickname = meta.nickname;
      if (meta?.avatarUrl) existing.avatarUrl = meta.avatarUrl;
      const nextMilestone = Math.floor(existing.likes / LIKE_MILESTONE_STEP);
      if (nextMilestone > prevMilestone) {
        existing.promotedSeq = ++this.likePromoSeq;
        crossedMilestone = nextMilestone * LIKE_MILESTONE_STEP;
      }
    } else {
      const nextMilestone = Math.floor(delta / LIKE_MILESTONE_STEP);
      const promotedSeq = nextMilestone > 0 ? (++this.likePromoSeq) : 0;
      if (nextMilestone > 0) crossedMilestone = nextMilestone * LIKE_MILESTONE_STEP;
      this.likeLeaderboard.set(key, {
        tiktokUser: clean,
        nickname: meta?.nickname || clean,
        robloxUsername: resolved.robloxUsername,
        isLinked: resolved.isLinked,
        avatarUrl: meta?.avatarUrl || '',
        likes: delta,
        promotedSeq,
        lastAt: Date.now()
      });
      if (this.likeLeaderboard.size > 1500) {
        const sorted = Array.from(this.likeLeaderboard.entries()).sort((a, b) => b[1].likes - a[1].likes);
        this.likeLeaderboard = new Map(sorted.slice(0, 1000));
      }
    }

    const totalLikes = this.likeLeaderboard.get(key).likes;
    const ev = this._pushEvent({
      type: 'like',
      tiktokUser: clean,
      nickname: meta?.nickname || clean,
      robloxUsername: resolved.robloxUsername,
      isLinked: resolved.isLinked,
      hasAvatar: Boolean(meta?.avatarUrl),
      count: delta,
      totalLikes
    });
    if (crossedMilestone > 0) {
      this._pushEvent({
        type: 'like_milestone',
        tiktokUser: clean,
        nickname: meta?.nickname || clean,
        robloxUsername: resolved.robloxUsername,
        isLinked: resolved.isLinked,
        hasAvatar: Boolean(meta?.avatarUrl),
        milestone: crossedMilestone,
        totalLikes
      });
    }
    this._emitState();
    return ev;
  }

  handleTikTokEvent(ev) {
    if (this.isDestroyed || !this.config.enabled || !ev || !ev.type) return;
    const type = String(ev.type).toLowerCase();

    if (type === 'viewers') {
      const c = Number(ev.count);
      if (Number.isFinite(c) && c >= 0) {
        this.totalViewers = c;
      }
      return;
    }

    const user = cleanHandle(ev.user || ev.nickname || '');
    if (!user) return;
    const nickname = String(ev.nickname || user).trim();
    const avatarUrl = String(ev.avatarUrl || '').trim();
    this._rememberMeta(user, nickname, avatarUrl, ev.followingCount ?? null, ev.followerCount ?? null);

    if (type === 'member' || type === 'join') {
      this._touchActivity(user, { nickname, avatarUrl, action: 'join', joinsDelta: 1 });
      this._emitState();
      return;
    }

    if (type === 'follow') {
      this._touchActivity(user, { nickname, avatarUrl, action: 'follow', followsDelta: 1 });
      this._emitState();
      return;
    }

    if (type === 'chat') {
      const text = String(ev.text || '').trim();
      const vote = parseSkinVote(text);
      if (vote !== null) {
        this._recordSkinVote(user, vote);
        this._touchActivity(user, { nickname, avatarUrl, action: 'chat', chatsDelta: 1 });
        this._emitState();
        return;
      }
      const triggerMode = normalizeChatTriggerMode(this.config.chatTriggerMode);
      const linkedName = parseRobloxLinkCommand(text, triggerMode);
      this._touchActivity(user, { nickname, avatarUrl, explicitRobloxUser: '', action: 'chat', chatsDelta: 1 });
      if (linkedName) {
        // Verificar SIEMPRE contra la API oficial de Roblox antes de vincular/encolar (cero skins random por comentarios normales!)
        const isExplicitCmd = /^(?:!|\/|@|(?:mi\s+)?(?:usuario|user|nombre|roblox|id\s*roblox)|soy)/i.test(text);
        verifyRobloxUsername(linkedName).then((check) => {
          if (this.isDestroyed) return;
          if (!check.valid) {
            if (check.transientError && isExplicitCmd) {
              this.linkViewerAccount(user, linkedName, { nickname, avatarUrl });
              this.switchMainFromChat({ tiktokUser: user, nickname, avatarUrl, robloxUsername: linkedName });
            }
            return;
          }
          const realName = check.username || linkedName;
          this.linkViewerAccount(user, realName, { nickname, avatarUrl });
          this.switchMainFromChat({ tiktokUser: user, nickname, avatarUrl, robloxUsername: realName });
        }).catch(() => {});
      } else {
        this._emitState();
      }
      return;
    }

    if (type === 'like') {
      this.recordLikes({ tiktokUser: user, nickname, avatarUrl, count: ev.count || 1 });
      return;
    }

    if (type === 'gift') {
      this.recordGiftDonation({
        source: ev.source || 'tiktok',
        tiktokUser: user,
        nickname,
        avatarUrl,
        giftName: ev.giftName || 'Gift',
        coins: ev.coins || 1,
        repeatCount: ev.repeatCount || 1
      });
    }
  }

  // --- Streamlabs Socket API (opcional para tips / alertas Streamlabs) ---
  connectStreamlabs() {
    const token = String(this.config.streamlabsSocketToken || '').trim();
    if (!token || this.isDestroyed) return;
    this.slStopped = false;
    this._cleanupStreamlabsSocket();

    this.slState = 'connecting';
    this.slLastError = '';
    this._emitState();

    const url = `wss://sockets.streamlabs.com/socket.io/?EIO=3&transport=websocket&token=${encodeURIComponent(token)}`;
    const ws = new WebSocket(url);
    this.slSocket = ws;

    ws.on('open', () => {
      if (this.slSocket !== ws || this.slStopped) return;
      this.slState = 'connected';
      this.slLastError = '';
      this._emitState();
    });

    ws.on('message', (raw) => {
      if (this.slSocket !== ws || this.slStopped) return;
      const str = typeof raw === 'string' ? raw : raw.toString('utf8');
      if (str.startsWith('0')) {
        try {
          const hs = JSON.parse(str.slice(1));
          const intervalMs = Math.max(5000, Math.min(30000, Number(hs.pingInterval) || 20000));
          clearInterval(this.slPingTimer);
          this.slPingTimer = setInterval(() => {
            if (ws.readyState === WebSocket.OPEN) {
              try { ws.send('2'); } catch {}
            }
          }, intervalMs);
          this.slPingTimer.unref?.();
        } catch {}
        return;
      }
      if (str.startsWith('42')) {
        try {
          const parsed = JSON.parse(str.slice(2));
          if (Array.isArray(parsed) && parsed[0] === 'event' && parsed[1]) {
            this._handleStreamlabsPayload(parsed[1]);
          }
        } catch {}
      }
    });

    ws.on('error', (err) => {
      if (this.slSocket !== ws) return;
      this.slState = 'error';
      this.slLastError = err?.message || 'Error Streamlabs Socket';
      this._emitState();
    });

    ws.on('close', () => {
      if (this.slSocket !== ws) return;
      this._cleanupStreamlabsSocket();
      if (!this.slStopped && !this.isDestroyed && this.config.streamlabsSocketToken) {
        this.slState = 'connecting';
        this._emitState();
        this.slReconnectTimer = setTimeout(() => {
          this.slReconnectTimer = null;
          this.connectStreamlabs();
        }, 6000);
        this.slReconnectTimer.unref?.();
      } else {
        this.slState = 'disconnected';
        this._emitState();
      }
    });
  }

  _handleStreamlabsPayload(payload) {
    const type = String(payload?.type || '').toLowerCase();
    const msgs = Array.isArray(payload?.message) ? payload.message : (payload?.message ? [payload.message] : []);
    if (type !== 'donation' && type !== 'superchat') return;

    for (const m of msgs) {
      const donorName = String(m?.from || m?.name || 'Donor').trim();
      const note = String(m?.message || '').trim();
      const explicitFromNote = parseRobloxLinkCommand(note);
      const amountNum = Number(m?.amount || 1);
      const coins = Math.max(1, Math.round(amountNum * 100));
      const amountText = String(m?.formatted_amount || `$${amountNum}`).trim();
      this.recordGiftDonation({
        source: 'streamlabs',
        tiktokUser: donorName,
        nickname: donorName,
        giftName: type === 'superchat' ? 'SuperChat' : 'Tip Streamlabs',
        coins,
        repeatCount: 1,
        amountText,
        explicitRobloxUser: explicitFromNote
      });
    }
  }

  _cleanupStreamlabsSocket() {
    if (this.slPingTimer) {
      clearInterval(this.slPingTimer);
      this.slPingTimer = null;
    }
    if (this.slReconnectTimer) {
      clearTimeout(this.slReconnectTimer);
      this.slReconnectTimer = null;
    }
    if (this.slSocket) {
      const ws = this.slSocket;
      this.slSocket = null;
      try { ws.removeAllListeners(); } catch {}
      try { ws.on('error', () => {}); } catch {}
      try {
        if (ws.readyState === WebSocket.CONNECTING) ws.terminate();
        else ws.close();
      } catch {}
    }
  }

  disconnectStreamlabs() {
    this.slStopped = true;
    this._cleanupStreamlabsSocket();
    this.slState = 'disconnected';
    this.slLastError = '';
    this._emitState();
  }

  async getAvatarRgbaBase64(tiktokUser) {
    const clean = cleanHandle(tiktokUser);
    if (!clean) return null;
    const key = clean.toLowerCase();
    const meta = this.viewerMeta.get(key);
    const avatarUrl = meta?.avatarUrl || '';
    if (!avatarUrl) return null;

    const cached = this.avatarCache.get(key);
    if (cached && cached.avatarUrl === avatarUrl && Date.now() - cached.fetchedAt < 30 * 60 * 1000) {
      this.avatarCache.delete(key);
      this.avatarCache.set(key, cached);
      return { width: 64, height: 64, b64: cached.b64 };
    }

    if (this.avatarInFlight.has(key)) {
      return await this.avatarInFlight.get(key);
    }

    const promise = (async () => {
      try {
        const safeUrl = await assertPublicHttpUrl(avatarUrl);
        const res = await fetch(safeUrl, {
          signal: AbortSignal.timeout(5000),
          headers: { 'User-Agent': 'Projecto9x/2.7' }
        });
        if (!res.ok) return null;
        const arrBuf = await res.arrayBuffer();
        if (arrBuf.byteLength === 0 || arrBuf.byteLength > 2 * 1024 * 1024) return null;
        const rgba = await convertImageToRgba64(Buffer.from(arrBuf));
        const b64 = rgba.toString('base64');
        this.avatarCache.delete(key);
        this.avatarCache.set(key, { b64, avatarUrl, fetchedAt: Date.now() });
        while (this.avatarCache.size > 200) {
          const oldest = this.avatarCache.keys().next().value;
          if (oldest === undefined) break;
          this.avatarCache.delete(oldest);
        }
        return { width: 64, height: 64, b64 };
      } catch {
        return null;
      } finally {
        this.avatarInFlight.delete(key);
      }
    })();

    this.avatarInFlight.set(key, promise);
    return await promise;
  }

  clearCurrentShield() {
    this.priorityUntil = 0;
    if (this.currentMainDonor) {
      this.currentMainDonor.shieldUntil = 0;
      this.currentMainDonor.shieldRemainingSec = 0;
      this.currentMainDonor.priorityUntil = 0;
      this.currentMainDonor.priorityRemainingSec = 0;
      this._emitState();
    }
    return this.getStateSnapshot();
  }

  triggerStageChange(stageId = 'next') {
    const clean = String(stageId || 'next').trim().toLowerCase();
    const target = STAGE_MODES.has(clean) ? clean : 'next';
    if (target !== 'next' && target !== 'auto') {
      this.config.stageMode = target;
      this._saveConfig();
    } else if (target === 'auto') {
      this.config.stageMode = 'auto';
      this._saveConfig();
    }
    const ev = this._pushEvent({
      type: 'stage_change',
      stageId: target
    });
    this._emitState();
    return ev;
  }

  triggerCameraFocus(slot = 'MainDonor', durationSec) {
    const cleanSlot = ['MainDonor', 'GoldenStatue', 'StageWide', 'LikeRank1', 'LikeRank2'].includes(slot) ? slot : 'MainDonor';
    const dur = Math.max(2, Math.min(10, Number(durationSec) || this.getPublicConfig().cameraFocusSec || 4));
    const ev = this._pushEvent({
      type: 'camera_focus',
      slot: cleanSlot,
      durationSec: dur
    });
    this._emitState();
    return ev;
  }

  resetLeaderboard() {
    this.likeLeaderboard.clear();
    this.viewerActivity.clear();
    this.likePromoSeq = 0;
    this.currentMainDonor = null;
    this.skinRating = { sum: 0, count: 0, voters: new Set() };
    this.lastChatSwitchAt = 0;
    this.chatQueue = []; // Cola normal de usuarios del chat (rotación cada 7s)
    this.priorityQueue = []; // Cola prioritaria VIP (siempre salta antes que chatQueue)
    this.priorityUntil = 0;
    this.statueOwner = null; // { tiktokUser, robloxUsername, totalCoins }
    if (this.queueTimer) {
      clearInterval(this.queueTimer);
      this.queueTimer = null;
    }
    if (!this.isDestroyed) {
      this.queueTimer = setInterval(() => this._tickChatQueue(), 1200);
      this.queueTimer.unref?.();
    }
    this._pushEvent({ type: 'reset' });
    this._emitState();
  }

  _resetSkinRating() {
    this.skinRating = { sum: 0, count: 0, voters: new Set() };
  }

  _recordSkinVote(tiktokUser, score) {
    const k = String(tiktokUser || '').toLowerCase();
    if (!k || this.skinRating.voters.has(k)) return;
    this.skinRating.voters.add(k);
    this.skinRating.sum += score;
    this.skinRating.count += 1;
  }

  _getSkinRatingSummary() {
    const c = this.skinRating.count;
    return {
      count: c,
      avg: c > 0 ? Math.round((this.skinRating.sum / c) * 10) / 10 : null
    };
  }

  _tickChatQueue() {
    if (this.isDestroyed || !this.config.enabled) return;
    const now = Date.now();
    if (now < this.priorityUntil) return;
    // 1. Cola prioritaria VIP siempre sale primero antes que el chat normal
    if (this.priorityQueue.length > 0) {
      const nextVip = this.priorityQueue.shift();
      if (nextVip) {
        const pSec = Number(nextVip.prioritySec || 30);
        this.priorityUntil = now + pSec * 1000;
        this._resetSkinRating();
        const donor = {
          ...nextVip,
          kingLevel: 1,
          streakCoins: nextVip.totalCoins,
          streakGifts: 1,
          shieldUntil: this.priorityUntil,
          shieldRemainingSec: pSec,
          priorityUntil: this.priorityUntil,
          priorityRemainingSec: pSec,
          donatedAt: now,
          lastGiftAt: now
        };
        this.currentMainDonor = donor;
        this._pushEvent({ type: 'gift', ...donor });
        this._emitState();
        return;
      }
    }
    // 2. Cola normal del chat (rotación cada 7s)
    if (this.chatQueue.length === 0) return;
    if (now - this.lastChatSwitchAt < 7000) return;
    const nextItem = this.chatQueue.shift();
    if (nextItem) {
      this._activateChatSwitch(nextItem);
    }
  }

  _activateChatSwitch({ tiktokUser, nickname = '', avatarUrl = '', robloxUsername = '' }) {
    const now = Date.now();
    this.lastChatSwitchAt = now;
    this._resetSkinRating();
    const meta = this.viewerMeta.get(tiktokUser.toLowerCase());
    const donor = {
      source: 'chat',
      tiktokUser,
      nickname: meta?.nickname || nickname || tiktokUser,
      robloxUsername,
      isLinked: true,
      avatarUrl: meta?.avatarUrl || avatarUrl || '',
      hasAvatar: Boolean(meta?.avatarUrl || avatarUrl),
      followingCount: Number(meta?.followingCount || 0),
      followerCount: Number(meta?.followerCount || 0),
      giftName: 'Chat Queue',
      giftAction: 'chat_queue',
      coins: 0,
      repeatCount: 1,
      totalCoins: 0,
      streakCoins: 0,
      streakGifts: 0,
      kingLevel: 1,
      shieldUntil: 0,
      shieldRemainingSec: 0,
      priorityUntil: 0,
      priorityRemainingSec: 0,
      amountText: 'Chat',
      effectType: '',
      donatedAt: now,
      lastGiftAt: now
    };
    this.currentMainDonor = donor;
    const ev = this._pushEvent({
      type: 'chat_switch',
      ...donor
    });
    this._emitState();
    return ev;
  }

  switchMainFromChat({ tiktokUser, nickname = '', avatarUrl = '', robloxUsername = '' } = {}) {
    if (!this.config.enabled) return null;
    const clean = cleanHandle(tiktokUser) || 'viewer';
    const rbx = normalizeRobloxUsername(robloxUsername);
    if (!rbx) return null;
    const now = Date.now();
    const entry = { tiktokUser: clean, nickname, avatarUrl, robloxUsername: rbx };
    // Si hay Priority Plus activo o aún no pasan 7s del avatar actual, encolar sin duplicar
    if (now < this.priorityUntil || (now - this.lastChatSwitchAt < 7000 && this.currentMainDonor)) {
      const exists = this.chatQueue.some((q) => q.robloxUsername.toLowerCase() === rbx.toLowerCase());
      if (!exists && this.chatQueue.length < 30) {
        this.chatQueue.push(entry);
        this._emitState();
      }
      return null;
    }
    return this._activateChatSwitch(entry);
  }

  _getLiveMainDonor() {
    if (!this.currentMainDonor) return null;
    const now = Date.now();
    const shieldUntil = Number(this.currentMainDonor.shieldUntil || 0);
    const remSec = shieldUntil > now ? Math.ceil((shieldUntil - now) / 1000) : 0;
    return {
      ...this.currentMainDonor,
      shieldRemainingSec: remSec,
      priorityRemainingSec: remSec
    };
  }

  getPollPayload(sinceSeq = 0) {
    const after = Math.max(0, Number(sinceSeq) || 0);
    const pub = this.getPublicConfig();
    return {
      ok: true,
      seq: this.seq,
      serverTime: Date.now(),
      totalViewers: this.totalViewers,
      musicStyle: pub.musicStyle,
      danceBpm: pub.danceBpm,
      musicPhaseSec: pub.musicPhaseSec,
      musicDurationSec: pub.musicDurationSec,
      audioMode: pub.audioMode,
      webMusicTrack: pub.webMusicTrack,
      webMusicVolume: pub.webMusicVolume,
      webMusicPaused: pub.webMusicPaused,
      musicStartedAt: pub.musicStartedAt,
      robloxSoundId: pub.robloxSoundId,
      robloxSoundVolume: pub.robloxSoundVolume,
      robloxSoundPlaying: pub.robloxSoundPlaying,
      shieldEnabled: pub.shieldEnabled,
      shieldIgnoreOneCoinGifts: pub.shieldIgnoreOneCoinGifts,
      shieldCooldownSec: pub.shieldCooldownSec,
      minShieldCoins: pub.minShieldCoins,
      cameraPreset: pub.cameraPreset,
      cameraSpeed: pub.cameraSpeed,
      cameraFocusEnabled: pub.cameraFocusEnabled,
      cameraFocusSec: pub.cameraFocusSec,
      stageMode: pub.stageMode,
      stageRotateSec: pub.stageRotateSec,
      chatTriggerMode: pub.chatTriggerMode,
      silentTrackerCount: this.viewerActivity.size,
      mainDonor: this._getLiveMainDonor(),
      skinRating: this._getSkinRatingSummary(),
      statueOwner: this.statueOwner,
      chatQueueCount: this.chatQueue.length,
      priorityQueueCount: this.priorityQueue.length,
      priorityRemainingSec: Math.max(0, Math.ceil((this.priorityUntil - Date.now()) / 1000)),
      topLikes: [],
      events: this.events.filter((e) => e.seq > after)
    };
  }

  getStateSnapshot() {
    return {
      config: this.getPublicConfig(),
      seq: this.seq,
      totalViewers: this.totalViewers,
      mainDonor: this._getLiveMainDonor(),
      skinRating: this._getSkinRatingSummary(),
      statueOwner: this.statueOwner,
      chatQueueCount: this.chatQueue.length,
      chatQueuePreview: this.chatQueue.slice(0, 8).map((q) => ({ tiktokUser: q.tiktokUser, robloxUsername: q.robloxUsername })),
      priorityQueueCount: this.priorityQueue.length,
      priorityQueuePreview: this.priorityQueue.slice(0, 8).map((q) => ({ tiktokUser: q.tiktokUser, robloxUsername: q.robloxUsername, giftName: q.giftName, totalCoins: q.totalCoins })),
      priorityRemainingSec: Math.max(0, Math.ceil((this.priorityUntil - Date.now()) / 1000)),
      topLikes: this._getTopLikes(5),
      linksCount: this.explicitLinks.size,
      recentLinks: Array.from(this.explicitLinks.values()).slice(-12).reverse(),
      activityCount: this.viewerActivity.size,
      topActivity: this._getActivitySummary(12),
      musicStyles: Object.values(DANCE_MUSIC_STYLES),
      effects: EXPULSION_EFFECTS
    };
  }

  waitForPollChange(sinceSeq = 0, waitMs = 0, signal = null) {
    const after = Math.max(0, Number(sinceSeq) || 0);
    const timeoutMs = Math.max(0, Math.min(5000, Number(waitMs) || 0));
    if (this.seq > after || timeoutMs <= 0 || this.isDestroyed || signal?.aborted) {
      return Promise.resolve(this.getPollPayload(after));
    }
    return new Promise((resolve) => {
      let settled = false;
      let timer = null;
      const cleanup = () => {
        if (timer) {
          clearTimeout(timer);
          timer = null;
        }
        this.off('poll_wake', onWake);
        signal?.removeEventListener?.('abort', onWake);
      };
      const onWake = () => {
        if (settled) return;
        settled = true;
        cleanup();
        resolve(this.getPollPayload(after));
      };
      timer = setTimeout(onWake, timeoutMs);
      timer.unref?.();
      this.on('poll_wake', onWake);
      signal?.addEventListener?.('abort', onWake, { once: true });
    });
  }

  _emitState() {
    if (!this.isDestroyed) {
      this.emit('poll_wake');
      this.emit('roblox_state', this.getStateSnapshot());
    }
  }

  destroy() {
    this.isDestroyed = true;
    if (this.queueTimer) {
      clearInterval(this.queueTimer);
      this.queueTimer = null;
    }
    this.emit('poll_wake');
    this.disconnectStreamlabs();
    this.removeAllListeners();
  }
}
