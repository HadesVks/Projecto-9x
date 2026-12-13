import { spawn, execFile, execFileSync } from 'child_process';
import { EventEmitter } from 'events';
import fs from 'fs';
import net from 'net';
import os from 'os';
import path from 'path';
import { fileURLToPath } from 'url';
import util from 'util';
import { LiveAudioMixer } from './live_audio_mixer.js';
import { atomicWriteFileSync, cleanHandle, wrapText } from './utils.js';

const execFileAsync = util.promisify(execFile);
const __filename = fileURLToPath(import.meta.url);
const __dirname = path.dirname(__filename);

const QUOTA_FILE = path.join(__dirname, 'tiktok', 'logs', 'rapidapi_quota.json');
const DONATIONS_DIR = path.join(__dirname, 'donations');
const ALERTS_CACHE_DIR = path.join(__dirname, 'alerts', 'cache');
const DANCE_PARTY_DIR = path.join(__dirname, 'dance_party');
const DANCE_WORKER_SCRIPT = path.join(DANCE_PARTY_DIR, 'dance_worker.py');
const DANCE_MUSIC_DIR = path.join(DANCE_PARTY_DIR, 'music');
const DANCE_DEFAULT_MUSIC = 'default_club_128bpm.wav';
const DANCE_FEATURED_MUSIC = 'DEMBOW_Turbo_Club.mp3';
const DANCE_FPS = 24;
const SYSTEM_PYTHON = '/usr/bin/python3';
const FONT_PATH = '/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf';
const VAAPI_DEVICE = '/dev/dri/renderD128';

fs.mkdirSync(DONATIONS_DIR, { recursive: true });
fs.mkdirSync(ALERTS_CACHE_DIR, { recursive: true });
fs.mkdirSync(DANCE_MUSIC_DIR, { recursive: true });

function getPreferredDanceMusicName() {
  return fs.existsSync(path.join(DANCE_MUSIC_DIR, DANCE_FEATURED_MUSIC))
    ? DANCE_FEATURED_MUSIC
    : DANCE_DEFAULT_MUSIC;
}

export function resolveDanceMusicPath(trackName = '') {
  const safe = path.basename(String(trackName || '').trim());
  if (safe && /\.(wav|mp3|m4a|ogg|aac)$/i.test(safe)) {
    const candidate = path.join(DANCE_MUSIC_DIR, safe);
    if (fs.existsSync(candidate)) return candidate;
  }
  return path.join(DANCE_MUSIC_DIR, getPreferredDanceMusicName());
}

export function listDanceMusicTracks() {
  try {
    const preferred = getPreferredDanceMusicName();
    return fs.readdirSync(DANCE_MUSIC_DIR)
      .filter((f) => /\.(wav|mp3|m4a|ogg|aac)$/i.test(f))
      .sort((a, b) => {
        if (a === preferred) return -1;
        if (b === preferred) return 1;
        if (a === DANCE_DEFAULT_MUSIC) return -1;
        if (b === DANCE_DEFAULT_MUSIC) return 1;
        return a.localeCompare(b);
      })
      .map((f) => ({
        filename: f,
        isDefault: f === DANCE_DEFAULT_MUSIC,
        sizeBytes: fs.statSync(path.join(DANCE_MUSIC_DIR, f)).size
      }));
  } catch {
    return [];
  }
}

export async function ensureDancePartyAssets() {
  if (!fs.existsSync(DANCE_WORKER_SCRIPT)) return false;
  const defMusic = path.join(DANCE_MUSIC_DIR, DANCE_DEFAULT_MUSIC);
  const stageCheck = path.join(DANCE_PARTY_DIR, 'assets', 'cache', 'stage_v2_wide_0.png');
  const battleStageCheck = path.join(DANCE_PARTY_DIR, 'assets', 'cache', 'stages_v4_arena_royale_raw.bin');
  const spriteCache = path.join(DANCE_PARTY_DIR, 'assets', 'cache', 'sprites_v4_cache.bin');
  const sfxCheck = path.join(DANCE_PARTY_DIR, 'assets', 'sfx', 'nuke_boom.wav');
  if (fs.existsSync(defMusic) && fs.existsSync(stageCheck) && fs.existsSync(battleStageCheck) && fs.existsSync(spriteCache) && fs.existsSync(sfxCheck)) return true;
  await execFileAsync(SYSTEM_PYTHON, [DANCE_WORKER_SCRIPT, '--ensure-assets'], { timeout: 60000 });
  return true;
}

export function addDanceMusicTrack({ filename, dataBase64 } = {}) {
  const cleanB64 = String(dataBase64 || '').replace(/^data:[^;]+;base64,/, '');
  if (!cleanB64) throw new Error('Archivo de música vacío.');
  const buf = Buffer.from(cleanB64, 'base64');
  if (buf.length < 128) throw new Error('Archivo de audio inválido.');
  if (buf.length > 12 * 1024 * 1024) throw new Error('La pista de música excede el límite de 12 MB.');
  const extMatch = String(filename || '').match(/\.(mp3|wav|m4a|ogg|aac)$/i);
  if (!extMatch) throw new Error('Formato no soportado. Usa .mp3, .wav, .m4a u .ogg.');
  const ext = `.${extMatch[1].toLowerCase()}`;
  const base = path.basename(String(filename || 'track').replace(/\.[^.]+$/, ''), ext)
    .replace(/[^a-zA-Z0-9._-]+/g, '_')
    .slice(0, 48) || 'track';
  const safeFile = `${Date.now().toString(36)}_${base}${ext}`;
  const dest = path.join(DANCE_MUSIC_DIR, safeFile);
  fs.writeFileSync(dest, buf);
  return { filename: safeFile, isDefault: false, sizeBytes: buf.length };
}

export function deleteDanceMusicTrack(filename) {
  const safe = path.basename(String(filename || '').trim());
  if (!safe || !/\.(mp3|wav|m4a|ogg|aac)$/i.test(safe)) {
    throw new Error('Nombre de archivo inválido.');
  }
  if (safe === DANCE_DEFAULT_MUSIC) {
    throw new Error('No se puede eliminar la pista base del sistema.');
  }
  const target = path.join(DANCE_MUSIC_DIR, safe);
  if (!fs.existsSync(target)) throw new Error('Pista no encontrada.');
  fs.unlinkSync(target);
  return { deleted: safe };
}

function classifyFatalYtDlpMessage(msg) {
  const lower = String(msg || '').toLowerCase();
  if (!lower) return null;
  if (
    lower.includes('live event has ended') ||
    lower.includes('was_live') ||
    lower.includes('is offline') ||
    lower.includes('not currently live') ||
    lower.includes('no live')
  ) {
    return { status: 'finished', reason: 'El directo origen ya terminó o está offline.' };
  }
  if (lower.includes('premieres in') || lower.includes('live event will begin')) {
    return { status: 'finished', reason: 'El directo origen aún no ha comenzado (programado).' };
  }
  if (
    lower.includes('private video') ||
    lower.includes('video is unavailable') ||
    lower.includes('has been removed') ||
    lower.includes('join this channel')
  ) {
    return { status: 'error', reason: 'El directo origen es privado, fue eliminado o requiere membresía.' };
  }
  return null;
}

export const DANCE_PARTY_STYLES = [
  { id: 'faction_war', label: 'Teatro de Guerra 3D: Búnkeres, Jets & Contadores (GPU 3D)', badge: 'Táctico Top' },
  { id: 'arena_royale', label: 'Batalla Campal 3D: Tanques & Colosos PvP (GPU 3D)', badge: 'PvP 3D' },
  { id: 'king_duel', label: 'Asedio a la Fortaleza 3D: Rey vs Oleadas (1vN)', badge: 'Duelos Racha' },
  { id: 'spinner_clash', label: 'Beyblade Xtreme 3D: 5 Estadios + Burst Finish (GPU 3D)', badge: 'Beyblade X' },
  { id: 'club_plaza', label: 'Pista 3D VIP & Trono del Rey (Escudo 30s + DJ)', badge: 'VIP Club' },
  { id: 'goku_live', label: 'Goku Interactivo Anime: Saluda al Entrar & Habla con el Chat IA', badge: 'Goku IA' },
  { id: 'vtuber_flow', label: 'VTuber IA Realista (Google Flow / Veo 3): Video-Estados + Chat IA', badge: 'VTuber IA' }
];

export const DANCE_STYLE_ALIASES = {
  boss_raid: 'arena_royale',
  team_battle: 'faction_war',
  base_war: 'faction_war',
  war: 'faction_war',
  vip_race: 'spinner_clash',
  goku: 'goku_live',
  goku_chat: 'goku_live',
  vtuber: 'vtuber_flow',
  flow: 'vtuber_flow'
};

export function resolveDanceStyle(rawStyle, fallback = 'faction_war') {
  const key = String(rawStyle || '').trim().toLowerCase();
  const mapped = DANCE_STYLE_ALIASES[key] || key;
  return DANCE_PARTY_STYLES.some((s) => s.id === mapped) ? mapped : fallback;
}

export const DANCE_GIFT_HUD_POSITIONS = ['top_left', 'top_right', 'bottom_left', 'bottom_right'];
export const DANCE_GIFT_KEYS = ['rose', 'finger_heart', 'headphones', 'doughnut', 'hand_hearts'];

export function resolveDanceGiftHudMode(rawMode, fallback = 'floating') {
  const key = String(rawMode || '').trim().toLowerCase();
  if (key === 'hidden') return 'hidden';
  if (key === 'floating' || key === 'top_cards') return 'floating';
  return fallback === 'hidden' ? 'hidden' : 'floating';
}

export function resolveDanceGiftHudPos(rawPos, fallback = 'bottom_right') {
  const key = String(rawPos || '').trim().toLowerCase();
  return DANCE_GIFT_HUD_POSITIONS.includes(key) ? key : fallback;
}

export function sanitizeDanceGiftLabels(raw) {
  if (!raw || typeof raw !== 'object') return {};
  const out = {};
  for (const k of DANCE_GIFT_KEYS) {
    const val = String(raw[k] || '').trim().slice(0, 20);
    if (val) out[k] = val;
  }
  return out;
}

export const ROBLOX_NATIVE_GOAL_GIFTS = Object.freeze({
  bravo: 19443,      // Bravo! (15 monedas) -> Priority Plus
  doughnut: 5879,    // Doughnut (30 monedas) -> Meteor
  hand_hearts: 5660, // Hand Heart (100 monedas) -> Fatality
  corgi: 6267        // Corgi (299 monedas) -> Statue
});

export function sanitizeNativeGoalTargets(raw, mode = '') {
  const clamp = (v, def) => {
    const n = Number(v);
    return Number.isFinite(n) && n >= 1 ? Math.max(1, Math.min(9999, Math.round(n))) : def;
  };
  const tier3Gift = String(raw?.tier3Gift || '').trim().toLowerCase() === 'corgi' ? 'corgi' : 'hand_hearts';
  return {
    rose: clamp(raw?.rose, 50),
    finger_heart: clamp(raw?.finger_heart, 15),
    doughnut: clamp(raw?.doughnut, mode === 'roblox_live' ? 10 : 5),
    bravo: clamp(raw?.bravo, 20),
    hand_hearts: clamp(raw?.hand_hearts, 5),
    corgi: clamp(raw?.corgi, 3),
    tier3Gift
  };
}

export function buildNativeGoalSubgoals(mode, rawTargets) {
  const tg = sanitizeNativeGoalTargets(rawTargets, mode);
  if (mode === 'roblox_live') {
    const thirdId = tg.tier3Gift === 'corgi' ? ROBLOX_NATIVE_GOAL_GIFTS.corgi : ROBLOX_NATIVE_GOAL_GIFTS.hand_hearts;
    const thirdTarget = tg.tier3Gift === 'corgi' ? tg.corgi : tg.hand_hearts;
    return [
      { id: ROBLOX_NATIVE_GOAL_GIFTS.bravo, type: 1, target: tg.bravo },
      { id: ROBLOX_NATIVE_GOAL_GIFTS.doughnut, type: 1, target: tg.doughnut },
      { id: thirdId, type: 1, target: thirdTarget }
    ];
  }
  return [
    { id: 5655, type: 1, target: tg.rose },
    { id: 5487, type: 1, target: tg.finger_heart },
    { id: 5879, type: 1, target: tg.doughnut }
  ];
}

export function buildDefaultNativeGoalDesc({ mode = 'vertical_blur', style = 'faction_war', lang = 'es' } = {}) {
  if (mode === 'dance_party') {
    return lang === 'en'
      ? 'Thanks for supporting the LIVE!'
      : '¡Gracias por apoyar el LIVE!';
  }
  if (mode === 'roblox_live') {
    return '¡Gracias por jugar y apoyar el LIVE!';
  }
  return '¡Gracias por apoyar el LIVE!';
}

export function resolveStreamLiveGoalConfig(config = {}) {
  const mode = String(config.mode || 'vertical_blur');
  const dp = config.danceParty || {};
  const lg = config.liveGoal || {};
  let enabled;
  if (lg.enabled !== undefined) {
    enabled = Boolean(lg.enabled);
  } else if (mode === 'dance_party') {
    enabled = Boolean(dp.nativeGiftGoal);
  } else if (mode === 'roblox_live') {
    enabled = Boolean(config.robloxLive?.nativeGiftGoal);
  } else {
    enabled = false;
  }
  const rawDesc = String(
    lg.description !== undefined
      ? lg.description
      : (mode === 'dance_party' ? (dp.nativeGoalDesc || '') : (config.robloxLive?.nativeGoalDesc || ''))
  ).trim().slice(0, 80);
  const targets = sanitizeNativeGoalTargets(
    lg.targets || (mode === 'dance_party' ? dp.nativeGoalTargets : config.robloxLive?.nativeGoalTargets),
    mode
  );
  const fallbackDesc = buildDefaultNativeGoalDesc({
    mode,
    style: dp.style || 'faction_war',
    lang: dp.lang === 'en' ? 'en' : 'es'
  });
  return {
    enabled,
    description: rawDesc || fallbackDesc,
    targets
  };
}

const PREVIEW_CACHE = new Map();
let previewInFlight = null;

export async function renderDancePreviewPng({
  style = 'faction_war',
  lang = 'es',
  teamA = '',
  teamB = '',
  giftHudMode = 'floating',
  giftHudPos = 'bottom_right',
  giftHudTitle = '',
  giftLabels = null,
  vtuberProfile = 'default'
} = {}) {
  if (!fs.existsSync(DANCE_WORKER_SCRIPT)) {
    throw new Error('Motor 3D dance_worker.py no encontrado.');
  }
  const safeStyle = resolveDanceStyle(style, 'faction_war');
  const safeLang = lang === 'en' ? 'en' : 'es';
  const safeA = String(teamA || '').replace(/[^a-zA-Z0-9 _.-]/g, '').trim().slice(0, 12);
  const safeB = String(teamB || '').replace(/[^a-zA-Z0-9 _.-]/g, '').trim().slice(0, 12);
  const safeHud = resolveDanceGiftHudMode(giftHudMode, 'floating');
  const safePos = resolveDanceGiftHudPos(giftHudPos, 'bottom_right');
  const safeTitle = String(giftHudTitle || '').trim().slice(0, 24);
  const safeLabels = sanitizeDanceGiftLabels(giftLabels);
  const labelsJson = Object.keys(safeLabels).length > 0 ? JSON.stringify(safeLabels) : '';
  const safeVtuber = String(vtuberProfile || 'default').replace(/[^a-zA-Z0-9_-]/g, '').trim().slice(0, 32) || 'default';
  const cacheKey = `${safeStyle}|${safeLang}|${safeA}|${safeB}|${safeHud}|${safePos}|${safeTitle}|${labelsJson}|${safeVtuber}`;
  const hit = PREVIEW_CACHE.get(cacheKey);
  if (hit && (Date.now() - hit.ts) < 12000) {
    return hit.buf;
  }
  if (previewInFlight) {
    try { await previewInFlight; } catch {}
    const afterHit = PREVIEW_CACHE.get(cacheKey);
    if (afterHit && (Date.now() - afterHit.ts) < 12000) return afterHit.buf;
  }
  const tmpOut = path.join(os.tmpdir(), `p9x_war3d_prev_${process.pid}_${Date.now()}.png`);
  const args = [
    DANCE_WORKER_SCRIPT,
    '--style', safeStyle,
    '--lang', safeLang,
    '--gift-hud', safeHud,
    '--gift-hud-pos', safePos,
    '--preview-out', tmpOut
  ];
  if (safeTitle) args.push('--gift-hud-title', safeTitle);
  if (labelsJson) args.push('--gift-labels', labelsJson);
  if (safeVtuber && safeStyle === 'vtuber_flow') args.push('--vtuber-profile', safeVtuber);
  if (safeA) args.push('--team-a', safeA);
  if (safeB) args.push('--team-b', safeB);

  const runPromise = (async () => {
    try {
      await execFileAsync(SYSTEM_PYTHON, args, { timeout: 25000 });
      const buf = fs.readFileSync(tmpOut);
      PREVIEW_CACHE.set(cacheKey, { ts: Date.now(), buf });
      while (PREVIEW_CACHE.size > 12) {
        const firstKey = PREVIEW_CACHE.keys().next().value;
        PREVIEW_CACHE.delete(firstKey);
      }
      return buf;
    } finally {
      try { fs.unlinkSync(tmpOut); } catch {}
      previewInFlight = null;
    }
  })();
  previewInFlight = runPromise;
  return runPromise;
}

const TIKTOK_POLICY_RULES = [
  {
    code: 'gambling',
    re: /\b(casino|bet365|1xbet|apuesta[s]?|gambl(?:ing|e)|roulette|slots?|tragaperras)\b/gi,
    replacement: 'arcade',
    message: 'Término asociado a apuestas/casino (restringido en TikTok LIVE).'
  },
  {
    code: 'cash_bait',
    re: /\b(cashapp|paypal\s*giveaway|sorteo\s*de\s*dinero|free\s*money|gana\s*dinero\s*ya|regala\s*para\s*ganar\s*dinero)\b/gi,
    replacement: 'show VIP',
    message: 'Promesa de dinero o sorteo financiero (penalizado por TikTok LIVE).'
  },
  {
    code: 'engagement_bait',
    re: /\b(follow\s*(?:x|for|por)\s*follow|sub4sub|f4f|sigueme\s*y\s*te\s*sigo)\b/gi,
    replacement: 'comunidad activa',
    message: 'Patrón de spam/engagement artificial (follow-for-follow).'
  },
  {
    code: 'gift_solicitation',
    re: /\b(d[oó]name|reg[aá]lame|m[aá]ndame|env[ií]ame)\s+(?:una?\s+)?(rosa|flor|regalo|regalos|monedas?|le[oó]n|galaxia|universo)\b|\b(send\s+(?:me\s+)?(?:roses?|gifts?|coins?)|gift\s+me|donate\s+(?:a\s+)?(?:rose|flower|gift))\b/gi,
    replacement: 'participa en el chat',
    message: 'Solicitud directa de regalos/donaciones (causa suspensión de gifting en TikTok LIVE).'
  },
  {
    code: 'follow_live_bait',
    re: /\b(s[ií]gue(?:me|nos)?\s+para\s+(?:llegar\s+a\s+1k(?:\s+y\s+(?:activar|desbloquear)\s+live)?|(?:activar|desbloquear)\s+live)|llegar\s+a\s+1k(?:\s+y\s+(?:activar|desbloquear)\s+live)?|parte\s*2\s+en\s+(?:live|vivo))\b/gi,
    replacement: 'únete a la comunidad',
    message: 'Engagement bait de 1K/LIVE (reduce visibilidad en algoritmo TikTok).'
  },
  {
    code: 'reproduced_247',
    re: /\b(all\s+missions?\s+24\s*\/\s*7|24\s*\/\s*7\s*(?:live|en\s*vivo)?)\b/gi,
    replacement: 'en directo',
    message: 'Etiqueta 24/7 asociada a contenido reproducido/bucle en TikTok LIVE.'
  }
];

export function validateTikTokPolicyCompliance({ title = '', bannerText = '' } = {}) {
  const warnings = [];
  const cleanText = (raw, fieldLabel) => {
    let out = String(raw || '');
    for (const rule of TIKTOK_POLICY_RULES) {
      rule.re.lastIndex = 0;
      if (rule.re.test(out)) {
        warnings.push(`${fieldLabel}: ${rule.message}`);
        rule.re.lastIndex = 0;
        out = out.replace(rule.re, rule.replacement);
      }
    }
    return out.replace(/\s{2,}/g, ' ').trim();
  };

  const sanitizedTitle = cleanText(title, 'Título TikTok');
  const sanitizedBanner = cleanText(bannerText, 'Banner');
  return {
    compliant: warnings.length === 0,
    warnings,
    sanitizedTitle,
    sanitizedBanner
  };
}

export const DONATION_STYLES = {
  dark: { label: 'Oscuro Clásico', fontcolor: 'white', boxcolor: 'black@0.76', borderw: 0, bordercolor: 'black@0' },
  tiktok: { label: 'Neón TikTok', fontcolor: '0x00f2fe', boxcolor: '0x0f172a@0.86', borderw: 2, bordercolor: '0xff0050@0.88' },
  gold: { label: 'Dorado VIP', fontcolor: '0xffd54f', boxcolor: '0x1e1400@0.86', borderw: 2, bordercolor: '0xd97706@0.88' },
  alert: { label: 'Alerta Roja', fontcolor: 'white', boxcolor: '0x7f1d1d@0.88', borderw: 2, bordercolor: '0xff3366@0.9' }
};

export const TIKTOK_TOPICS = [
  { id: '5', label: 'Gaming (5)' },
  { id: '42', label: 'Charla / Entretenimiento (42)' },
  { id: '6', label: 'Música (6)' },
  { id: '3', label: 'Baile / Dance (3)' },
  { id: '13', label: 'Deportes / Fitness (13)' },
  { id: '4', label: 'Comida / Food (4)' },
  { id: '45', label: 'Educación (45)' }
];

export const QUALITY_PROFILES = {
  '480p30': {
    label: '480p 30fps (Máxima Fluidez / Bajo Ancho)',
    width: 480,
    height: 854,
    w16: 854,
    h16: 480,
    fps: 30,
    gop: 60,
    bitrate: '1500k',
    bufsize: '3000k',
    fontSize: 18,
    fontSize16: 18,
    boxPad: 10,
    wrapChars: 30,
    wrapChars16: 54
  },
  '720p30': {
    label: '720p 30fps (Ideal Multi-Stream)',
    width: 720,
    height: 1280,
    w16: 1280,
    h16: 720,
    fps: 30,
    gop: 60,
    bitrate: '2800k',
    bufsize: '5600k',
    fontSize: 24,
    fontSize16: 22,
    boxPad: 14,
    wrapChars: 34,
    wrapChars16: 62
  },
  '1080p30': {
    label: '1080p 30fps (Alta Calidad)',
    width: 1080,
    height: 1920,
    w16: 1920,
    h16: 1080,
    fps: 30,
    gop: 60,
    bitrate: '4500k',
    bufsize: '9000k',
    fontSize: 32,
    fontSize16: 30,
    boxPad: 18,
    wrapChars: 36,
    wrapChars16: 68
  },
  '1080p60': {
    label: '1080p 60fps (Fluidez Máxima)',
    width: 1080,
    height: 1920,
    w16: 1920,
    h16: 1080,
    fps: 60,
    gop: 120,
    bitrate: '6000k',
    bufsize: '12000k',
    fontSize: 32,
    fontSize16: 30,
    boxPad: 18,
    wrapChars: 36,
    wrapChars16: 68
  }
};

function splitDonationMessages(rawText) {
  return String(rawText || '')
    .split('|')
    .map((m) => m.trim())
    .filter(Boolean);
}

function checkVaapiAvailable() {
  try {
    fs.accessSync(VAAPI_DEVICE, fs.constants.R_OK | fs.constants.W_OK);
  } catch {
    return false;
  }
  for (let attempt = 1; attempt <= 2; attempt++) {
    try {
      execFileSync('ffmpeg', [
        '-hide_banner', '-loglevel', 'error',
        '-f', 'lavfi', '-i', 'nullsrc=s=128x128:d=0.1',
        '-vaapi_device', VAAPI_DEVICE,
        '-vf', 'format=nv12,hwupload',
        '-c:v', 'h264_vaapi', '-f', 'null', '-'
      ], { timeout: 8000 });
      return true;
    } catch {
      if (attempt === 2) return false;
    }
  }
  return false;
}

export class StreamInstance extends EventEmitter {
  constructor({ id, listenPort, vaapiSupported, tiktokRunner = null, tiktokProxyHost = '127.0.0.1', alertProvider = null, ingestProvider = null, ensureVpnReady = null }) {
    super();
    this.id = id;
    this.listenPort = listenPort;
    this.vaapiSupported = vaapiSupported;
    this.tiktokRunner = tiktokRunner;
    this.tiktokProxyHost = String(tiktokProxyHost || '127.0.0.1').trim() || '127.0.0.1';
    this.alertProvider = alertProvider;
    this.ingestProvider = ingestProvider;
    this.ensureVpnReady = typeof ensureVpnReady === 'function' ? ensureVpnReady : null;

    this.status = 'idle'; // 'idle' | 'checking' | 'starting' | 'running' | 'stopping' | 'finished' | 'error'
    this.config = null;
    this.accountInfo = null;
    this.ytdlpProc = null;
    this.danceProc = null;
    this.ffmpegProc = null;
    this.tiktokSession = null;
    this.activeAlertFeeder = null;
    this.activeAudioMixer = null;
    this.startedAt = null;
    this.reconnectTimeout = null;
    this.isManualStop = false;
    this.isDestroyed = false;
    this.ytdlpFinishedCleanly = false;
    this.forceSoftwareFallback = false;
    this.hasDrawtextFilter = false;
    this.lastError = '';
    this.fatalSourceReason = '';
    this.fatalSourceStatus = '';
    this.ffmpegStderrBuffer = [];
    this.logs = [];
    this.maxLogs = 150;
    this.donationFilePath = path.join(DONATIONS_DIR, `${this.id}.txt`);
    this.alertTextFilePath = path.join(ALERTS_CACHE_DIR, `${this.id}_alert.txt`);
    this.donationIndex = 0;
    this.donationRotateTimer = null;
    this.watchdogTimer = null;
    this.startupTimer = null;
    this._stopPromise = null;
    this._exitNotifyResolvers = [];
    this._pipelineSeq = 0;
    this.consecutiveEarlyFailures = 0;
    this.maxEarlyRetries = 5;
    this.lastProgressAt = 0;
    this.lastProgressFrames = 0;
    this.stats = {
      fps: 0,
      bitrate: '0kbits/s',
      speed: '0x',
      frames: 0,
      uptimeSeconds: 0,
      encoder: 'idle'
    };
    this.monetization = this._createEmptyMonetization();
  }

  _createEmptyMonetization() {
    return {
      totalCoins: 0,
      estimatedUsd: 0,
      totalGifts: 0,
      totalLikes: 0,
      totalFollows: 0,
      peakViewers: 0,
      donorMap: new Map(),
      topGifters: []
    };
  }

  _getMonetizationSummary() {
    const m = this.monetization || this._createEmptyMonetization();
    return {
      totalCoins: m.totalCoins,
      estimatedUsd: m.estimatedUsd,
      totalGifts: m.totalGifts,
      totalLikes: m.totalLikes,
      totalFollows: m.totalFollows,
      peakViewers: m.peakViewers,
      topGifters: Array.isArray(m.topGifters) ? m.topGifters : []
    };
  }

  _emitStatus() {
    if (!this.isDestroyed) {
      this.emit('status', this.getSummary());
    }
  }

  addLog(type, message) {
    if (this.isDestroyed) return;
    const cleanMsg = String(message || '').trim();
    const entry = {
      streamId: this.id,
      time: new Date().toLocaleTimeString('es-DO', { hour12: false }),
      type,
      message: cleanMsg
    };
    this.logs.push(entry);
    if (this.logs.length > this.maxLogs) {
      this.logs.shift();
    }
    if (type === 'error') {
      this.lastError = cleanMsg;
      console.error(`[Stream:${this.id}] ${cleanMsg}`);
    } else if (type === 'warn') {
      console.warn(`[Stream:${this.id}] ${cleanMsg}`);
    }
    this.emit('log', entry);
  }

  _readProxyErrorSummary() {
    if (this.accountInfo?.platform !== 'tiktok') return '';
    const logPath = path.join(__dirname, 'tiktok', 'logs', `${this.id}_proxy.log`);
    try {
      const stat = fs.statSync(logPath);
      const readLen = Math.min(stat.size, 8192);
      if (readLen <= 0) return '';
      const fd = fs.openSync(logPath, 'r');
      const buf = Buffer.alloc(readLen);
      try {
        fs.readSync(fd, buf, 0, readLen, Math.max(0, stat.size - readLen));
      } finally {
        fs.closeSync(fd);
      }
      const lines = buf
        .toString('utf8')
        .replace(/\r/g, '\n')
        .split('\n')
        .map((l) => l.trim())
        .filter((l) => l && !l.includes('frame=') && (
          l.includes('Error submitting') ||
          l.includes('Connection reset') ||
          l.includes('Broken pipe') ||
          l.includes('Conversion failed') ||
          l.includes('push recovery aborted') ||
          l.includes('session error') ||
          l.includes('refused') ||
          /code=(?!0\b)-?\d+/.test(l)
        ));
      if (lines.length === 0) return '';
      return lines
        .slice(-2)
        .map((l) => l.replace(/rtmp:\/\/\S+/g, 'rtmp://[redacted]'))
        .join(' | ');
    } catch {
      return '';
    }
  }

  getSummary() {
    return {
      id: this.id,
      status: this.status,
      startedAt: this.startedAt,
      listenPort: this.listenPort,
      hasDrawtextFilter: this.hasDrawtextFilter,
      alertsBurnIn: Boolean(this.activeAlertFeeder),
      simulcastTargets: Array.isArray(this.config?.extraDestinations)
        ? this.config.extraDestinations.map((d) => ({ id: d.id || '', name: d.name || '', platform: d.platform || '' }))
        : [],
      lastError: this.lastError || '',
      account: this.accountInfo ? {
        id: this.accountInfo.id || '',
        name: this.accountInfo.name || 'Manual',
        platform: this.accountInfo.platform || 'custom',
        username: this.accountInfo.username || ''
      } : null,
      stats: {
        ...this.stats,
        uptimeSeconds: this.startedAt ? Math.floor((Date.now() - this.startedAt) / 1000) : 0
      },
      monetization: this._getMonetizationSummary(),
      tiktokSession: this.tiktokSession ? {
        roomId: this.tiktokSession.room_id,
        shareUrl: this.tiktokSession.share_url,
        liveGoalOk: Boolean(this.tiktokSession.live_goal_ok),
        liveGoalId: String(this.tiktokSession.live_goal_id || ''),
        liveGoalPinned: Boolean(this.tiktokSession.live_goal_pinned),
        liveGoalError: String(this.tiktokSession.live_goal_error || '')
      } : null,
      config: this.config ? {
        sourceUrl: this.config.sourceUrl,
        accountId: this.config.accountId,
        extraAccountIds: Array.isArray(this.config.extraAccountIds) ? this.config.extraAccountIds : [],
        accountName: this.accountInfo?.name || 'Manual',
        accountUsername: this.accountInfo?.username || '',
        accountAuthType: this.accountInfo?.authType || '',
        platform: this.accountInfo?.platform || 'custom',
        mode: this.config.mode,
        quality: this.config.quality,
        encoder: this.config.encoder,
        tiktokTitle: this.config.tiktokTitle,
        topicId: this.config.topicId,
        autoReconnect: this.config.autoReconnect,
        reconnectDelay: this.config.reconnectDelay,
        antiRestriction: Boolean(this.config.antiRestriction),
        donation: this.config.donation,
        danceParty: this.config.danceParty || null,
        liveGoal: this.config.liveGoal || null,
        alertsTarget: this.config.alertsTarget || '',
        alerts: this.config.alerts || { enabled: true }
      } : null
    };
  }

  recordLiveInteraction(ev) {
    if (this.isDestroyed || !ev || typeof ev !== 'object') return false;
    const etype = String(ev.type || '').toLowerCase();
    const m = this.monetization || (this.monetization = this._createEmptyMonetization());
    let touched = false;

    if (etype === 'gift') {
      const coins = Math.max(1, Number(ev.coins) || 1);
      const repeat = Math.max(1, Number(ev.repeatCount) || 1);
      const total = coins * repeat;
      const uname = cleanHandle(ev.user || ev.nickname || 'viewer') || 'viewer';
      m.totalCoins += total;
      m.totalGifts += repeat;
      m.estimatedUsd = Number((m.totalCoins * 0.005).toFixed(2));
      m.donorMap.set(uname, (m.donorMap.get(uname) || 0) + total);
      if (m.donorMap.size > 500) {
        const sorted = Array.from(m.donorMap.entries()).sort((a, b) => b[1] - a[1]).slice(0, 250);
        m.donorMap = new Map(sorted);
      }
      m.topGifters = Array.from(m.donorMap.entries())
        .sort((a, b) => b[1] - a[1])
        .slice(0, 5)
        .map(([user, c]) => ({ user, coins: c }));
      touched = true;
    } else if (etype === 'like') {
      m.totalLikes += Math.max(1, Number(ev.count) || 1);
      touched = true;
    } else if (etype === 'follow') {
      m.totalFollows += 1;
      touched = true;
    } else if (etype === 'viewers') {
      const cnt = Number(ev.count);
      if (Number.isFinite(cnt) && cnt > m.peakViewers) {
        m.peakViewers = cnt;
        touched = true;
      }
    }

    if (this.config?.mode === 'dance_party' && !ev._alreadySentToDance) {
      this.sendDanceEvent(ev);
    }
    if (touched) {
      this.emit('stats', {
        id: this.id,
        stats: this.getSummary().stats,
        monetization: this._getMonetizationSummary()
      });
    }
    return touched;
  }

  updateDanceConfigLive(patch = {}) {
    if (!this.config || this.isDestroyed || this.config.mode !== 'dance_party') {
      throw new Error('Este slot no está ejecutando una Pista 3D Interactiva.');
    }
    const dp = this.config.danceParty || {};
    if (patch.style !== undefined) {
      const reqStyle = String(patch.style || '').trim().toLowerCase();
      const mappedStyle = DANCE_STYLE_ALIASES[reqStyle] || reqStyle;
      const validStyle = DANCE_PARTY_STYLES.find((s) => s.id === mappedStyle)?.id;
      if (!validStyle) throw new Error('Estilo de show 3D inválido.');
      dp.style = validStyle;
      this.sendDanceEvent({ type: 'style', style: validStyle });
      this.addLog('info', `🎭 Estilo 3D cambiado en vivo a "${validStyle}" sin reiniciar transmisión.`);
    }
    if (patch.vtuberProfile !== undefined) {
      dp.vtuberProfile = String(patch.vtuberProfile || 'default').replace(/[^a-zA-Z0-9_-]/g, '').trim().slice(0, 32) || 'default';
      this.sendDanceEvent({ type: 'vtuber_profile', profile: dp.vtuberProfile });
      this.addLog('info', `🎬 Perfil VTuber cambiado en vivo a "${dp.vtuberProfile}".`);
    }
    if (patch.goalCoins !== undefined && Number.isFinite(Number(patch.goalCoins))) {
      dp.goalCoins = Math.max(100, Math.min(50000, Math.round(Number(patch.goalCoins))));
      this.sendDanceEvent({ type: 'goal', target: dp.goalCoins, reset: Boolean(patch.resetGoal) });
      this.addLog('info', `🎯 Meta comunitaria actualizada en vivo a ${dp.goalCoins} monedas.`);
    }
    if (patch.teamA !== undefined || patch.teamB !== undefined) {
      if (patch.teamA !== undefined) dp.teamA = String(patch.teamA || '').trim().slice(0, 12);
      if (patch.teamB !== undefined) dp.teamB = String(patch.teamB || '').trim().slice(0, 12);
      this.sendDanceEvent({ type: 'teams', teamA: dp.teamA || '', teamB: dp.teamB || '' });
      this.addLog('info', `⚔️ Facciones actualizadas en vivo: ${dp.teamA || 'ROJO'} vs ${dp.teamB || 'AZUL'}.`);
    }
    if (
      patch.giftHudMode !== undefined ||
      patch.giftHudPos !== undefined ||
      patch.giftHudTitle !== undefined ||
      patch.giftLabels !== undefined
    ) {
      const hudPayload = { type: 'hud' };
      if (patch.giftHudMode !== undefined) {
        dp.giftHudMode = resolveDanceGiftHudMode(patch.giftHudMode, 'floating');
        hudPayload.giftHudMode = dp.giftHudMode;
      }
      if (patch.giftHudPos !== undefined) {
        dp.giftHudPos = resolveDanceGiftHudPos(patch.giftHudPos, 'top_left');
        hudPayload.giftHudPos = dp.giftHudPos;
      }
      if (patch.giftHudTitle !== undefined) {
        dp.giftHudTitle = String(patch.giftHudTitle || '').trim().slice(0, 24);
        hudPayload.giftHudTitle = dp.giftHudTitle;
      }
      if (patch.giftLabels !== undefined) {
        dp.giftLabels = sanitizeDanceGiftLabels(patch.giftLabels);
        hudPayload.giftLabels = dp.giftLabels;
      }
      this.sendDanceEvent(hudPayload);
      this.addLog('info', `🎁 Ventana de regalos actualizada en vivo (${dp.giftHudMode || 'floating'} · ${dp.giftHudPos || 'top_left'}).`);
    }
    if (patch.ticker !== undefined) {
      this.config.donation = { ...(this.config.donation || {}), text: String(patch.ticker || '').trim() };
      this.sendDanceEvent({ type: 'ticker', text: this.config.donation.text });
    }
    this.config.danceParty = dp;
    this._emitStatus();
    return dp;
  }

  sendDanceEvent(payload) {
    if (this.isDestroyed || this.config?.mode !== 'dance_party') return false;
    if (!this.danceProc || !this.danceProc.stdin || this.danceProc.stdin.destroyed || !this.danceProc.stdin.writable) {
      return false;
    }
    try {
      this.danceProc.stdin.write(`${JSON.stringify(payload)}\n`);
      return true;
    } catch {
      return false;
    }
  }

  getLogs() {
    return this.logs;
  }

  _writeDonationFile() {
    if (this.isDestroyed || !this.config?.donation) return;
    let content = '';
    if (this.config.donation.enabled) {
      const msgs = splitDonationMessages(this.config.donation.text);
      const currentMsg = msgs.length > 0 ? msgs[this.donationIndex % msgs.length] : '';
      const prof = QUALITY_PROFILES[this.config.quality] || QUALITY_PROFILES['1080p30'];
      const isHoriz = ['copy', 'horizontal'].includes(this.config.mode);
      const maxChars = isHoriz ? prof.wrapChars16 : prof.wrapChars;
      content = wrapText(currentMsg, maxChars);
    }
    try {
      atomicWriteFileSync(this.donationFilePath, content);
    } catch (err) {
      this.addLog('warn', `Error escribiendo archivo de donaciones: ${err.message}`);
    }
  }

  _startDonationRotation() {
    this._stopDonationRotation();
    if (this.isDestroyed) return;
    const msgs = splitDonationMessages(this.config?.donation?.text);
    if (!this.config?.donation?.enabled || msgs.length <= 1) return;
    const sec = Math.max(12, Number(this.config.donation.rotateSec) || 25);
    this.donationRotateTimer = setInterval(() => {
      if (this.isDestroyed || !this.config?.donation?.enabled) return;
      this.donationIndex = (this.donationIndex + 1) % msgs.length;
      this._writeDonationFile();
    }, sec * 1000);
    this.donationRotateTimer.unref?.();
  }

  _stopDonationRotation() {
    if (this.donationRotateTimer) {
      clearInterval(this.donationRotateTimer);
      this.donationRotateTimer = null;
    }
  }

  updateDonationLive(donationUpdates) {
    if (!this.config || this.isDestroyed) throw new Error('Transmisión sin configuración activa.');
    if (this.config.mode === 'dance_party') {
      this.config.donation = { ...this.config.donation, ...donationUpdates };
      if (donationUpdates.text !== undefined) {
        this.sendDanceEvent({ type: 'ticker', text: String(donationUpdates.text || '').trim() });
        this.addLog('info', `🕺 Texto inferior de Dance Party actualizado en vivo: "${this.config.donation.text}"`);
      }
      this._emitStatus();
      return this.config.donation;
    }

    const wantsEnabled = donationUpdates.enabled !== undefined
      ? Boolean(donationUpdates.enabled)
      : this.config.donation.enabled;

    if (wantsEnabled && !this.hasDrawtextFilter && ['running', 'starting'].includes(this.status)) {
      throw new Error('El modo Copia Directa se inició sin filtro de texto. Activa Donaciones al iniciar o usa otro formato.');
    }

    this.config.donation = { ...this.config.donation, ...donationUpdates };
    this.donationIndex = 0;
    this._writeDonationFile();
    this._startDonationRotation();

    if (donationUpdates.enabled === false) {
      this.addLog('info', '💖 Banner de donaciones pausado en vivo.');
    } else if (donationUpdates.enabled === true && donationUpdates.text === undefined) {
      this.addLog('info', '💖 Banner de donaciones activado en vivo.');
    } else {
      this.addLog('info', `💖 Texto de donación actualizado en vivo: "${this.config.donation.text}"`);
    }
    this._emitStatus();
    return this.config.donation;
  }

  _buildTargetUrl(server, key) {
    const cleanServer = (server || '').trim();
    const cleanKey = (key || '').trim();
    if (!/^rtmps?:\/\/[^\s]+$/i.test(cleanServer)) {
      throw new Error('Servidor RTMP destino inválido (debe iniciar con rtmp:// o rtmps://).');
    }
    if (!cleanKey) return cleanServer;
    return cleanServer.endsWith('/') ? `${cleanServer}${cleanKey}` : `${cleanServer}/${cleanKey}`;
  }

  async start(config, account) {
    if (['checking', 'starting', 'running', 'reconnecting', 'stopping'].includes(this.status)) {
      throw new Error(`El slot ${this.id} ya está activo.`);
    }

    const isDanceParty = config.mode === 'dance_party';
    const isRobloxLive = config.mode === 'roblox_live';
    const isVirtualSource = isDanceParty || isRobloxLive;
    const rawSource = String(config.sourceUrl || '').trim();
    if (!isVirtualSource) {
      if (!rawSource) {
        throw new Error('Debes indicar la URL del en vivo de origen.');
      }
      if (!/^(https?|rtmps?):\/\/[^\s]+$/i.test(rawSource) || rawSource.startsWith('-')) {
        throw new Error('URL del directo de origen inválida (debe iniciar con http://, https:// o rtmp://).');
      }
    }
    if (!account) {
      throw new Error('Debes seleccionar una cuenta de destino válida.');
    }
    if (
      account.platform === 'tiktok' &&
      account.authType === 'cookies' &&
      account.verified === false &&
      /Sin permiso LIVE/i.test(String(account.statusText || ''))
    ) {
      const fStr = Number.isFinite(Number(account.followersCount)) ? ` (${account.followersCount} seguidores)` : '';
      throw new Error(`La cuenta TikTok @${account.username || account.name}${fStr} aún no tiene permiso LIVE Studio activado. Usa la pestaña Subir 0→1K o selecciona una cuenta con LIVE desbloqueado.`);
    }
    if (
      account.platform === 'tiktok' &&
      account.authType === 'streamlabs' &&
      account.verified === false &&
      /Sin permiso Streamlabs LIVE/i.test(String(account.statusText || ''))
    ) {
      throw new Error(`La cuenta TikTok @${account.username || account.name} aún no tiene permiso LIVE aprobado en Streamlabs (${account.applicationStatus || 'pendiente'}).`);
    }

    this.accountInfo = account;
    this.isManualStop = false;
    this.ytdlpFinishedCleanly = false;
    this.forceSoftwareFallback = false;
    this.consecutiveEarlyFailures = 0;
    this.startedAt = null;
    this.lastError = '';
    this.fatalSourceReason = '';
    this.fatalSourceStatus = '';
    this.ffmpegStderrBuffer = [];
    this.monetization = this._createEmptyMonetization();

    const antiRestriction = Boolean(config.antiRestriction);
    const rawTitle = (config.tiktokTitle || '').trim() || (isRobloxLive ? 'Roblox Club Live' : (isDanceParty ? 'Interactive 3D Stage Show' : '⚡ Transmisión en Vivo | Projecto 9x'));
    const rawDonText = (config.donation?.text || '').trim() || 'Apoya el stream ★ VIP Show';
    const policyRes = validateTikTokPolicyCompliance({ title: rawTitle, bannerText: rawDonText });

    const donationCfg = {
      enabled: isVirtualSource ? false : Boolean(config.donation?.enabled),
      text: antiRestriction && !policyRes.compliant ? policyRes.sanitizedBanner : rawDonText,
      position: config.donation?.position || 'bottom',
      displayMode: config.donation?.displayMode || 'periodic',
      style: DONATION_STYLES[config.donation?.style] ? config.donation.style : 'dark',
      intervalSec: Math.max(15, Number(config.donation?.intervalSec) || 180),
      durationSec: Math.max(5, Number(config.donation?.durationSec) || 25),
      rotateSec: Math.max(12, Number(config.donation?.rotateSec) || 25)
    };

    const validDanceStyle = resolveDanceStyle(config.danceParty?.style, 'faction_war');
    const danceCfg = isDanceParty ? {
      style: validDanceStyle,
      goalCoins: Math.max(100, Math.min(50000, Number(config.danceParty?.goalCoins) || 500)),
      lang: config.danceParty?.lang === 'en' ? 'en' : 'es',
      teamA: String(config.danceParty?.teamA || '').trim().slice(0, 12),
      teamB: String(config.danceParty?.teamB || '').trim().slice(0, 12),
      giftHudMode: resolveDanceGiftHudMode(config.danceParty?.giftHudMode, 'floating'),
      giftHudPos: resolveDanceGiftHudPos(config.danceParty?.giftHudPos, 'bottom_right'),
      giftHudTitle: String(config.danceParty?.giftHudTitle || '').trim().slice(0, 24),
      giftLabels: sanitizeDanceGiftLabels(config.danceParty?.giftLabels),
      sfxEnabled: config.danceParty?.sfxEnabled !== false,
      nativeGiftGoal: config.danceParty?.nativeGiftGoal !== false,
      nativeGoalDesc: String(config.danceParty?.nativeGoalDesc || '').trim().slice(0, 80),
      nativeGoalTargets: sanitizeNativeGoalTargets(config.danceParty?.nativeGoalTargets),
      ambientBots: config.danceParty?.ambientBots !== false,
      musicTrack: path.basename(String(config.danceParty?.musicTrack || getPreferredDanceMusicName()))
    } : null;

    const robloxLiveCfg = isRobloxLive ? {
      layout: ['vertical_letterbox', 'vertical_crop', 'vertical_blur', 'horizontal'].includes(config.robloxLive?.layout)
        ? config.robloxLive.layout
        : 'vertical_letterbox',
      giftWidget: config.robloxLive?.giftWidget === true,
      audioMode: ['web_dj', 'roblox_game', 'silent'].includes(config.robloxLive?.audioMode)
        ? config.robloxLive.audioMode
        : (config.robloxLive?.mixMusic === false ? 'silent' : 'web_dj'),
      mixMusic: config.robloxLive?.mixMusic !== false,
      musicTrack: path.basename(String(config.robloxLive?.musicTrack || getPreferredDanceMusicName())),
      volumePct: Number.isFinite(Number(config.robloxLive?.volumePct))
        ? Math.max(0, Math.min(100, Math.round(Number(config.robloxLive.volumePct))))
        : 65,
      paused: Boolean(config.robloxLive?.paused)
    } : null;

    const rawTopicId = String(config.topicId || '5').trim() || '5';
    const resolvedTopicId = (isRobloxLive || (isDanceParty && rawTopicId === '42'))
      ? '5'
      : rawTopicId;

    const liveGoalCfg = resolveStreamLiveGoalConfig({
      ...config,
      mode: config.mode || 'vertical_blur'
    });
    if (danceCfg) {
      danceCfg.nativeGiftGoal = liveGoalCfg.enabled;
      danceCfg.nativeGoalDesc = liveGoalCfg.description;
      danceCfg.nativeGoalTargets = liveGoalCfg.targets;
    }

    this.config = {
      sourceUrl: isVirtualSource ? '' : rawSource,
      accountId: account.id,
      mode: config.mode || 'vertical_blur',
      quality: QUALITY_PROFILES[config.quality] ? config.quality : '1080p30',
      encoder: config.encoder || 'auto',
      autoReconnect: config.autoReconnect !== false,
      reconnectDelay: Math.max(2, Number(config.reconnectDelay) || 5),
      antiRestriction,
      tiktokTitle: antiRestriction && !policyRes.compliant ? policyRes.sanitizedTitle : rawTitle,
      topicId: resolvedTopicId,
      alertsTarget: cleanHandle(config.alertsTarget),
      alerts: {
        enabled: config.alerts?.enabled !== undefined ? Boolean(config.alerts.enabled) : true
      },
      donation: donationCfg,
      danceParty: danceCfg,
      liveGoal: liveGoalCfg,
      robloxLive: robloxLiveCfg,
      extraAccountIds: Array.isArray(config.extraAccountIds) ? [...config.extraAccountIds] : [],
      extraDestinations: Array.isArray(config.extraDestinations)
        ? config.extraDestinations.filter((d) => d && /^rtmps?:\/\//i.test(String(d.url || '')))
        : []
    };

    if (!policyRes.compliant) {
      this.addLog('warn', `🛡️ Política TikTok LIVE: ${policyRes.warnings.join(' | ')}${antiRestriction ? ' (Texto sanitizado automáticamente)' : ''}`);
    }

    this.donationIndex = 0;
    this._writeDonationFile();

    if (isDanceParty) {
      this.addLog('info', `[${this.id}] Preparando Pista 3D Interactiva (${danceCfg.lang.toUpperCase()})...`);
      await ensureDancePartyAssets();
    } else if (isRobloxLive) {
      this.addLog('info', `[${this.id}] Preparando directo directo de Roblox (layout: ${robloxLiveCfg.layout})...`);
    } else {
      this.status = 'checking';
      this._emitStatus();
      this.addLog('info', `[${this.id}] Verificando directo: ${this.config.sourceUrl}`);

      try {
        const liveStatus = await this._probeLiveStatus(this.config.sourceUrl);
        if (liveStatus) {
          this.addLog('info', `Estado del directo en origen: ${liveStatus}`);
          if (['not_live', 'was_live', 'is_upcoming', 'post_live', 'unavailable'].includes(liveStatus)) {
            this.status = 'idle';
            throw new Error(
              liveStatus === 'unavailable'
                ? 'El directo de origen es privado, fue eliminado o no está disponible.'
                : `El enlace no está transmitiendo en vivo ahora (estado: ${liveStatus}).`
            );
          }
        }
      } catch (err) {
        if (err.message && (err.message.includes('no está transmitiendo') || err.message.includes('no está disponible'))) throw err;
        this.addLog('warn', `Aviso pre-flight: ${err.message}. Intentando ingesta...`);
      }
    }

    if (this.isManualStop || this.isDestroyed) return;

    this.status = 'starting';
    this._emitStatus();
    await this._spawnPipeline({ isReconnect: false });
  }

  async _probeLiveStatus(url) {
    try {
      const { stdout } = await execFileAsync('yt-dlp', [
        '--no-playlist',
        '--js-runtimes', 'node',
        '--extractor-args', 'youtube:player_client=ios,android,tv,mweb',
        '--print', 'live_status',
        '--',
        url
      ], { timeout: 15000 });
      return stdout.trim();
    } catch (err) {
      const fatal = classifyFatalYtDlpMessage(err?.stderr || err?.message);
      if (fatal) {
        return fatal.status === 'error' ? 'unavailable' : 'was_live';
      }
      throw err;
    }
  }

  updateRobloxAudioLive(audioPatch = {}) {
    if (this.config?.mode !== 'roblox_live' || !this.config.robloxLive) return false;
    const rl = this.config.robloxLive;
    if (audioPatch.audioMode !== undefined && ['web_dj', 'roblox_game', 'silent'].includes(audioPatch.audioMode)) {
      rl.audioMode = audioPatch.audioMode;
      rl.mixMusic = rl.audioMode === 'web_dj';
    }
    if (audioPatch.musicTrack !== undefined) {
      rl.musicTrack = path.basename(String(audioPatch.musicTrack || getPreferredDanceMusicName()));
    }
    if (audioPatch.volumePct !== undefined && Number.isFinite(Number(audioPatch.volumePct))) {
      rl.volumePct = Math.max(0, Math.min(100, Math.round(Number(audioPatch.volumePct))));
    }
    if (audioPatch.paused !== undefined) {
      rl.paused = Boolean(audioPatch.paused);
    }
    if (this.activeAudioMixer) {
      if (audioPatch.audioMode !== undefined) this.activeAudioMixer.setAudioMode(rl.audioMode);
      if (audioPatch.musicTrack !== undefined) this.activeAudioMixer.setTrack(resolveDanceMusicPath(rl.musicTrack));
      if (audioPatch.volumePct !== undefined) this.activeAudioMixer.setVolume(rl.volumePct);
      if (audioPatch.paused !== undefined) this.activeAudioMixer.setPaused(rl.paused);
      return true;
    }
    return false;
  }

  _appendRtmpOutputArgs(args, primaryDestination, { isCopy = false } = {}) {
    const extras = Array.isArray(this.config?.extraDestinations)
      ? this.config.extraDestinations.filter((d) => d && /^rtmps?:\/\//i.test(String(d.url || '')))
      : [];
    if (extras.length === 0) {
      args.push('-f', 'flv', primaryDestination);
      return args;
    }
    const escTee = (u) => String(u).replace(/([\\|[\]])/g, '\\$1');
    const primarySpec = `[f=flv:onfail=abort]${escTee(primaryDestination)}`;
    const extraSpecs = extras.map((e) => `[f=flv:onfail=ignore]${escTee(e.url)}`);
    const teeSpec = [primarySpec, ...extraSpecs].join('|');
    if (!isCopy) {
      args.push('-flags', '+global_header');
    }
    args.push(
      '-f', 'tee',
      '-use_fifo', '1',
      '-fifo_options', 'drop_pkts_on_overflow=1:attempt_recovery=1:recovery_wait_time=5',
      teeSpec
    );
    return args;
  }

  _appendEncoderAndOutputArgs(args, filterGraph, audioMapSpec, prof, useVaapi, finalRtmpDestination, options = {}) {
    args.push('-filter_complex', filterGraph, '-map', '[v_out]', '-map', audioMapSpec);
    if (useVaapi) {
      args.push(
        '-c:v', 'h264_vaapi',
        '-rc_mode', 'CBR',
        '-profile:v', 'high',
        '-bf', '0',
        '-b:v', prof.bitrate,
        '-maxrate', prof.bitrate,
        '-bufsize', prof.bufsize,
        '-r', String(prof.fps),
        '-g', String(prof.gop)
      );
    } else {
      args.push(
        '-c:v', 'libx264',
        '-preset', 'superfast',
        '-tune', 'zerolatency',
        '-profile:v', 'high',
        '-pix_fmt', 'yuv420p',
        '-b:v', prof.bitrate,
        '-minrate', prof.bitrate,
        '-maxrate', prof.bitrate,
        '-bufsize', prof.bufsize,
        '-r', String(prof.fps),
        '-g', String(prof.gop),
        '-keyint_min', String(prof.gop),
        '-sc_threshold', '0'
      );
    }
    args.push(
      '-c:a', 'aac',
      '-b:a', '128k',
      '-ar', '44100',
      '-ac', '2',
      '-max_muxing_queue_size', '1024'
    );
    if (options.shortest) {
      args.push('-shortest');
    }
    return this._appendRtmpOutputArgs(args, finalRtmpDestination, { isCopy: false });
  }

  _buildFfmpegArgs(finalRtmpDestination, alertBurnIn = null) {
    const prof = QUALITY_PROFILES[this.config.quality];
    const mode = this.config.mode;
    const donation = this.config.donation;
    const hasAlertOverlay = Boolean(alertBurnIn) && mode !== 'dance_party';
    const isPureCopy = mode === 'copy' && !donation.enabled && !hasAlertOverlay && !this.config.antiRestriction;
    this.hasDrawtextFilter = mode !== 'dance_party' && !isPureCopy && fs.existsSync(FONT_PATH);

    const useVaapi =
      !isPureCopy &&
      !this.forceSoftwareFallback &&
      this.config.encoder !== 'x264' &&
      this.vaapiSupported;

    this.stats.encoder = isPureCopy ? 'copy' : (useVaapi ? 'h264_vaapi (GPU)' : 'libx264 (CPU)');

    if (mode === 'roblox_live') {
      const rl = this.config.robloxLive || {};
      const layout = rl.layout || 'vertical_letterbox';
      const targetW = layout === 'horizontal' ? prof.w16 : prof.width;
      const targetH = layout === 'horizontal' ? prof.h16 : prof.height;
      const widgetW = targetW >= 1000 ? 1080 : 720;
      const widgetPng = path.join(__dirname, 'dance_party', 'assets', 'overlays', `roblox_gift_widget_${widgetW}.png`);
      const useGiftWidget = rl.giftWidget === true && layout !== 'horizontal' && fs.existsSync(widgetPng);
      const ingestSpec = this.ingestProvider?.getSpec?.() || null;
      const fpsDelta = ingestSpec?.fps ? Math.abs(ingestSpec.fps - prof.fps) : 0;
      const canPassthrough =
        !useGiftWidget &&
        layout === 'vertical_crop' &&
        ingestSpec &&
        ingestSpec.codec === 'h264' &&
        ingestSpec.width === targetW &&
        ingestSpec.height === targetH &&
        fpsDelta <= 5;

      if (canPassthrough) {
        this.stats.encoder = 'copy (Passthrough PC)';
        const passArgs = [
          '-fflags', '+genpts+discardcorrupt',
          '-thread_queue_size', '64',
          '-analyzeduration', '1200000',
          '-probesize', '1200000',
          '-f', 'mpegts',
          '-i', 'pipe:0',
          '-thread_queue_size', '32',
          '-f', 's16le',
          '-ar', '44100',
          '-ac', '2',
          '-i', 'pipe:3',
          '-map', '0:v:0',
          '-map', '1:a:0',
          '-c:v', 'copy',
          '-c:a', 'aac',
          '-b:a', '128k',
          '-ar', '44100',
          '-ac', '2',
          '-avoid_negative_ts', 'make_zero',
          '-max_muxing_queue_size', '1024'
        ];
        return this._appendRtmpOutputArgs(passArgs, finalRtmpDestination, { isCopy: true });
      }

      const useFullVaapi = useVaapi && !useGiftWidget && (layout === 'vertical_blur' || layout === 'horizontal');
      const args = [];
      if (useFullVaapi) {
        args.push('-hwaccel', 'vaapi', '-hwaccel_device', VAAPI_DEVICE, '-hwaccel_output_format', 'vaapi');
      } else if (useVaapi) {
        args.push('-vaapi_device', VAAPI_DEVICE);
      }
      args.push(
        '-fflags', '+genpts+discardcorrupt',
        '-thread_queue_size', '64',
        '-analyzeduration', '1200000',
        '-probesize', '1200000',
        '-f', 'mpegts',
        '-i', 'pipe:0',
        '-thread_queue_size', '32',
        '-f', 's16le',
        '-ar', '44100',
        '-ac', '2',
        '-i', 'pipe:3'
      );
      if (useGiftWidget) {
        args.push('-loop', '1', '-i', widgetPng);
      }

      let filterGraph = '';
      if (useFullVaapi) {
        const padCol = layout === 'vertical_blur' ? '0x0a0d1c' : 'black';
        filterGraph =
          `[0:v]setpts=PTS-STARTPTS,fps=${prof.fps},scale_vaapi=w=${targetW}:h=${targetH}:force_original_aspect_ratio=decrease,` +
          `pad_vaapi=w=${targetW}:h=${targetH}:x=(ow-iw)/2:y=(oh-ih)/2:color=${padCol}[v_out]`;
      } else if (useVaapi && layout === 'vertical_crop' && !useGiftWidget) {
        filterGraph =
          `[0:v]setpts=PTS-STARTPTS,fps=${prof.fps},crop=w='trunc(min(iw,ih*9/16)/2)*2':h='trunc(min(ih,iw*16/9)/2)*2',` +
          `setsar=1,format=nv12,hwupload,scale_vaapi=w=${targetW}:h=${targetH}[v_out]`;
      } else {
        if (layout === 'vertical_letterbox') {
          // Encuadre 9:16 1:1 exacto al video de referencia (1080x2316):
          // Recorta el centro 1.06:1 (casi cuadrado) del juego 16:9 -> llena TODO el ancho y 53% de alto (sin tira chiquita ni zoom 3x!),
          // dejando banda negra limpia arriba (0-24% para header TikTok + widget 4 regalos) y abajo (77-100% para chat).
          const boxH = Math.round((targetH * 0.53) / 2) * 2;
          const padY = Math.round((targetH * 0.24) / 2) * 2;
          filterGraph =
            `[0:v]setpts=PTS-STARTPTS,fps=${prof.fps},` +
            `crop=w='trunc(min(iw,ih*1.06)/2)*2':h='trunc(ih/2)*2',` +
            `scale=${targetW}:${boxH}:force_original_aspect_ratio=decrease:flags=lanczos,` +
            `pad=${targetW}:${targetH}:(ow-iw)/2:${padY}:black`;
        } else if (layout === 'vertical_blur') {
          filterGraph =
            `[0:v]setpts=PTS-STARTPTS,fps=${prof.fps},scale=${targetW}:${targetH}:force_original_aspect_ratio=decrease:flags=fast_bilinear,` +
            `pad=${targetW}:${targetH}:(ow-iw)/2:(oh-ih)/2:0x0a0d1c`;
        } else if (layout === 'vertical_crop') {
          filterGraph =
            `[0:v]setpts=PTS-STARTPTS,fps=${prof.fps},crop=w='trunc(min(iw,ih*9/16)/2)*2':h='trunc(min(ih,iw*16/9)/2)*2',scale=${targetW}:${targetH}:flags=fast_bilinear`;
        } else {
          filterGraph =
            `[0:v]setpts=PTS-STARTPTS,fps=${prof.fps},scale=${targetW}:${targetH}:force_original_aspect_ratio=decrease:flags=fast_bilinear,` +
            `pad=${targetW}:${targetH}:(ow-iw)/2:(oh-ih)/2:black`;
        }
        if (useGiftWidget) {
          const widgetY = Math.round(targetH * 0.085);
          const widgetPadR = Math.round(targetW * 0.025);
          filterGraph += `[v_base];[v_base][2:v]overlay=W-w-${widgetPadR}:${widgetY}:shortest=1`;
        }
        if (useVaapi) {
          filterGraph += ',setsar=1,format=nv12,hwupload[v_out]';
        } else {
          filterGraph += ',setsar=1[v_out]';
        }
      }
      filterGraph += ';[1:a]asetpts=PTS-STARTPTS[a_out]';
      return this._appendEncoderAndOutputArgs(args, filterGraph, '[a_out]', prof, useVaapi, finalRtmpDestination, { shortest: false });
    }

    if (mode === 'dance_party') {
      const targetW = prof.width;
      const targetH = prof.height;
      const musicPath = resolveDanceMusicPath(this.config.danceParty?.musicTrack);
      const useSfxMixer = Boolean(this.config.danceParty?.sfxEnabled);
      const args = [];
      if (useVaapi) {
        args.push('-vaapi_device', VAAPI_DEVICE);
      }
      if (useSfxMixer) {
        // Real-time polyphonic War SFX + looping background music mixed via LiveAudioMixer on pipe:3
        args.push(
          '-fflags', '+genpts+discardcorrupt',
          '-use_wallclock_as_timestamps', '1',
          '-f', 'rawvideo',
          '-pix_fmt', 'rgb24',
          '-s', '720x1280',
          '-i', 'pipe:0',
          '-thread_queue_size', '32',
          '-f', 's16le',
          '-ar', '44100',
          '-ac', '2',
          '-i', 'pipe:3'
        );
      } else {
        // Wallclock timestamps on pipe:0 + -re on looping music keeps A/V locked at 1.0x even under transient CPU spikes
        args.push(
          '-fflags', '+genpts+discardcorrupt',
          '-use_wallclock_as_timestamps', '1',
          '-f', 'rawvideo',
          '-pix_fmt', 'rgb24',
          '-s', '720x1280',
          '-i', 'pipe:0',
          '-re',
          '-stream_loop', '-1',
          '-i', musicPath
        );
      }

      let filterGraph = `[0:v]setpts=PTS-STARTPTS,fps=${prof.fps}`;
      if (useVaapi) {
        filterGraph += `,setsar=1,format=nv12,hwupload`;
        if (targetW !== 720 || targetH !== 1280) {
          filterGraph += `,scale_vaapi=w=${targetW}:h=${targetH}`;
        }
        filterGraph += '[v_out]';
      } else {
        if (targetW !== 720 || targetH !== 1280) {
          filterGraph += `,scale=${targetW}:${targetH}:flags=bilinear`;
        }
        filterGraph += ',setsar=1[v_out]';
      }
      filterGraph += ';[1:a]asetpts=PTS-STARTPTS[a_out]';

      return this._appendEncoderAndOutputArgs(args, filterGraph, '[a_out]', prof, useVaapi, finalRtmpDestination, { shortest: true });
    }

    const args = [];
    if (useVaapi) {
      args.push('-hwaccel', 'vaapi', '-hwaccel_device', VAAPI_DEVICE);
    }
    args.push(
      '-fflags', '+genpts+discardcorrupt+nobuffer',
      '-thread_queue_size', '128',
      '-start_at_zero',
      '-analyzeduration', '2500000',
      '-probesize', '3000000',
      '-i', 'pipe:0'
    );

    if (isPureCopy) {
      args.push(
        '-map', '0:v:0',
        '-map', '0:a:0?',
        '-c:v', 'copy',
        '-c:a', 'aac',
        '-b:a', '128k',
        '-ar', '44100',
        '-max_muxing_queue_size', '1024'
      );
      return this._appendRtmpOutputArgs(args, finalRtmpDestination, { isCopy: true });
    }

    if (hasAlertOverlay) {
      args.push(
        '-thread_queue_size', '64',
        '-f', 'rawvideo',
        '-pix_fmt', 'rgba',
        '-s', `${alertBurnIn.sizePx}x${alertBurnIn.sizePx}`,
        '-r', String(alertBurnIn.fps),
        '-i', 'pipe:3'
      );
    }

    // Si eligió "copy" pero activó banner de donaciones o alertas GIF, transcodificamos en 16:9
    const effectiveMode = mode === 'copy' ? 'horizontal' : mode;
    const targetW = effectiveMode === 'horizontal' ? prof.w16 : prof.width;
    const targetH = effectiveMode === 'horizontal' ? prof.h16 : prof.height;
    const fontSize = effectiveMode === 'horizontal' ? prof.fontSize16 : prof.fontSize;

    let filterGraph = '';
    if (effectiveMode === 'vertical_blur') {
      filterGraph =
        `[0:v]setpts=PTS-STARTPTS,split=2[bg_src][fg_src];` +
        `[bg_src]scale=180:320:force_original_aspect_ratio=increase:flags=fast_bilinear,` +
        `crop=180:320:(in_w-180)/2:(in_h-320)/2,boxblur=6:2,` +
        `scale=${targetW}:${targetH}:flags=fast_bilinear[bg];` +
        `[fg_src]scale=${targetW}:${targetH}:force_original_aspect_ratio=decrease:flags=bilinear[fg];` +
        `[bg][fg]overlay=(W-w)/2:(H-h)/2`;
    } else if (effectiveMode === 'vertical_crop') {
      filterGraph =
        `[0:v]setpts=PTS-STARTPTS,crop=w='min(iw,ih*9/16)':h='min(ih,iw*16/9)',scale=${targetW}:${targetH}:flags=bilinear`;
    } else {
      filterGraph =
        `[0:v]setpts=PTS-STARTPTS,scale=${targetW}:${targetH}:force_original_aspect_ratio=decrease:flags=bilinear,` +
        `pad=${targetW}:${targetH}:(ow-iw)/2:(oh-ih)/2`;
    }

    if (this.hasDrawtextFilter) {
      const styleCfg = DONATION_STYLES[donation.style] || DONATION_STYLES.dark;
      let yExpr = effectiveMode === 'horizontal' ? 'h-text_h-50' : 'h-text_h-130';
      if (donation.position === 'top') yExpr = '90';
      if (donation.position === 'center_bottom') yExpr = 'h*0.72-text_h/2';

      let draw =
        `,drawtext=fontfile=${FONT_PATH}:textfile=${this.donationFilePath}:reload=30:` +
        `expansion=none:text_align=center:fontcolor=${styleCfg.fontcolor}:fontsize=${fontSize}:line_spacing=8:` +
        `box=1:boxcolor=${styleCfg.boxcolor}:boxborderw=${prof.boxPad}:x=(w-text_w)/2:y=${yExpr}`;

      if (styleCfg.borderw > 0) {
        draw += `:borderw=${styleCfg.borderw}:bordercolor=${styleCfg.bordercolor}`;
      }

      if (donation.displayMode === 'periodic') {
        const totalPeriod = donation.intervalSec + donation.durationSec;
        draw += `:enable='lt(mod(t,${totalPeriod}),${donation.durationSec})'`;
      }
      filterGraph += draw;
    }

    if (hasAlertOverlay) {
      const alertSz = alertBurnIn.sizePx;
      const pos = alertBurnIn.position || 'top_center';
      const marginTop = 76;
      const marginBot = effectiveMode === 'horizontal' ? 90 : 190;
      let ox = '(W-w)/2';
      let oy = String(marginTop);
      let txX = '(w-text_w)/2';
      let txY = String(marginTop + alertSz + 8);

      if (pos === 'top_left') {
        ox = '24';
        txX = '24';
      } else if (pos === 'top_right') {
        ox = 'W-w-24';
        txX = 'w-text_w-24';
      } else if (pos === 'center') {
        oy = '(H-h)/2-24';
        txY = `h/2+${Math.round(alertSz / 2)}-14`;
      } else if (pos === 'bottom_center') {
        oy = `H-h-${marginBot}`;
        txY = `h-${marginBot + alertSz}-text_h-10`;
      }

      filterGraph += `[pre_al];[1:v]setpts=PTS-STARTPTS[al_pipe];[pre_al][al_pipe]overlay=${ox}:${oy}:eof_action=pass:repeatlast=1:shortest=0`;

      if (alertBurnIn.showText && fs.existsSync(FONT_PATH)) {
        const alertFontSize = Math.max(18, Math.round(fontSize * 0.92));
        const alertPad = Math.max(7, Math.round(prof.boxPad * 0.7));
        filterGraph +=
          `,drawtext=fontfile=${FONT_PATH}:textfile=${this.alertTextFilePath}:reload=12:` +
          `expansion=none:text_align=center:fontcolor=white:fontsize=${alertFontSize}:line_spacing=6:` +
          `borderw=2:bordercolor=black:box=1:boxcolor=0x0f172a@0.84:boxborderw=${alertPad}:x=${txX}:y=${txY}`;
      }
    }

    if (this.config.antiRestriction) {
      filterGraph += ',eq=contrast=1.02:saturation=1.04';
    }

    if (useVaapi) {
      filterGraph += ',setsar=1,format=nv12,hwupload[v_out]';
    } else {
      filterGraph += ',setsar=1[v_out]';
    }

    if (this.config.antiRestriction) {
      args.push('-af', 'aresample=44100,asetrate=44100*1.01,aresample=44100,atempo=0.9901');
    }

    return this._appendEncoderAndOutputArgs(args, filterGraph, '0:a?', prof, useVaapi, finalRtmpDestination);
  }

  async _refreshTikTokSessionGoalState() {
    if (this.isDestroyed || !this.tiktokRunner || !this.tiktokSession || this.accountInfo?.platform !== 'tiktok') return false;
    try {
      const { stdout } = await this.tiktokRunner([
        '--status',
        '--session-id', this.id,
        '--listen-port', String(this.listenPort || 19350)
      ], 6000);
      const st = JSON.parse(String(stdout || '').trim() || '{}');
      if (st && st.room_id && this.tiktokSession) {
        const prevPinned = Boolean(this.tiktokSession.live_goal_pinned);
        const prevOk = Boolean(this.tiktokSession.live_goal_ok);
        this.tiktokSession.live_goal_ok = Boolean(st.live_goal_ok);
        this.tiktokSession.live_goal_id = String(st.live_goal_id || this.tiktokSession.live_goal_id || '');
        this.tiktokSession.live_goal_pinned = Boolean(st.live_goal_pinned);
        this.tiktokSession.live_goal_error = String(st.live_goal_error || '');
        if ((!prevOk && this.tiktokSession.live_goal_ok) || (!prevPinned && this.tiktokSession.live_goal_pinned)) {
          this.addLog(
            'info',
            `🎯 LIVE Goal nativo ${this.tiktokSession.live_goal_pinned ? 'FIJADO en pantalla' : 'activo'} (${this.tiktokSession.live_goal_id || 'OK'})`
          );
          this._emitStatus();
        }
      }
      return true;
    } catch {
      return false;
    }
  }

  async updateLiveGoal(patch = {}) {
    if (!this.config || this.isDestroyed) {
      throw new Error('Transmisión sin configuración activa.');
    }
    const cur = this.config.liveGoal || resolveStreamLiveGoalConfig(this.config);
    const nextEnabled = patch.enabled !== undefined ? Boolean(patch.enabled) : cur.enabled;
    const nextTargets = patch.targets
      ? sanitizeNativeGoalTargets({ ...cur.targets, ...patch.targets }, this.config.mode)
      : cur.targets;
    const rawDesc = patch.description !== undefined ? String(patch.description || '').trim().slice(0, 80) : cur.description;
    const nextDesc = rawDesc || buildDefaultNativeGoalDesc({
      mode: this.config.mode,
      style: this.config.danceParty?.style || 'faction_war',
      lang: this.config.danceParty?.lang === 'en' ? 'en' : 'es'
    });

    this.config.liveGoal = {
      enabled: nextEnabled,
      description: nextDesc,
      targets: nextTargets
    };
    if (this.config.danceParty) {
      this.config.danceParty.nativeGiftGoal = nextEnabled;
      this.config.danceParty.nativeGoalDesc = nextDesc;
      this.config.danceParty.nativeGoalTargets = nextTargets;
    }

    if (
      this.accountInfo?.platform === 'tiktok' &&
      this.accountInfo?.authType === 'cookies' &&
      this.accountInfo?.cookiesAbsPath &&
      this.tiktokSession?.room_id &&
      this.tiktokRunner &&
      ['starting', 'running', 'reconnecting'].includes(this.status)
    ) {
      const args = [
        nextEnabled ? '--set-live-goal' : '--cancel-live-goal',
        '--session-id', this.id,
        '--cookies', this.accountInfo.cookiesAbsPath
      ];
      if (nextEnabled) {
        const subJson = JSON.stringify(buildNativeGoalSubgoals(this.config.mode, nextTargets));
        args.push('--live-goal-desc', nextDesc, '--live-goal-subgoals', subJson);
      }
      const { stdout } = await this.tiktokRunner(args, 20000);
      const parsed = JSON.parse(String(stdout || '').trim() || '{}');
      this.tiktokSession.live_goal_ok = Boolean(parsed.live_goal_ok);
      this.tiktokSession.live_goal_id = String(parsed.live_goal_id || '');
      this.tiktokSession.live_goal_pinned = Boolean(parsed.live_goal_pinned);
      this.tiktokSession.live_goal_error = String(parsed.live_goal_error || parsed.error || '');

      if (!nextEnabled) {
        this.addLog('info', '🎯 Widget nativo TikTok LIVE Goal ocultado/cancelado en vivo.');
      } else if (parsed.live_goal_ok) {
        this.addLog(
          'info',
          `🎯 Widget nativo TikTok LIVE Goal ${parsed.live_goal_pinned ? 'FIJADO en pantalla' : 'actualizado'} (${parsed.live_goal_id || 'OK'}): "${nextDesc}"`
        );
      } else {
        const errTxt = this.tiktokSession.live_goal_error || 'Error aplicando LIVE Goal en TikTok';
        this.addLog('warn', `⚠️ No se pudo fijar LIVE Goal nativo: ${errTxt}`);
        throw new Error(errTxt);
      }
    }

    this._emitStatus();
    return {
      liveGoal: this.config.liveGoal,
      tiktokSession: this.getSummary().tiktokSession
    };
  }

  async _isTikTokProxyHealthy() {
    if (!this.tiktokRunner || !this.tiktokSession || this.accountInfo?.platform !== 'tiktok') return false;
    try {
      const { stdout } = await this.tiktokRunner([
        '--status',
        '--session-id', this.id,
        '--listen-port', String(this.listenPort || 19350)
      ], 6000);
      const st = JSON.parse(String(stdout || '').trim() || '{}');
      if (st && st.room_id && this.tiktokSession) {
        this.tiktokSession.live_goal_ok = Boolean(st.live_goal_ok);
        if (st.live_goal_id !== undefined) this.tiktokSession.live_goal_id = String(st.live_goal_id || '');
        this.tiktokSession.live_goal_pinned = Boolean(st.live_goal_pinned);
        if (st.live_goal_error !== undefined) this.tiktokSession.live_goal_error = String(st.live_goal_error || '');
      }
      if (!st.proxy_alive || !st.listen_port_open) return false;
      if (this.accountInfo.authType === 'cookies' && st.heartbeat_alive === false) return false;
      return true;
    } catch {
      return false;
    }
  }

  async _tryRecoverVpnOnError(err, reason = 'stream_spawn') {
    if (!this.ensureVpnReady || this.accountInfo?.platform !== 'tiktok') return false;
    const msg = String(err?.message || '');
    const isVpnLike = Boolean(err?.vpnDown) || /vpn|tun-p9x|network is unreachable|resolve|timed out|10\.200\.9\.2/i.test(msg);
    if (!isVpnLike) return false;
    try {
      this.addLog('warn', '🌐 Túnel VPN degradado/caído detectado; intentando recuperación automática...');
      const res = await this.ensureVpnReady(reason);
      if (res?.ok) {
        this.addLog('info', `🌐 Túnel VPN operativo (${res.recovered ? `failover: ${res.action || 'OK'}` : 'activo'}).`);
        return true;
      }
    } catch {}
    return false;
  }

  async _spawnPipeline({ isReconnect = false, reuseTikTokSession = false } = {}) {
    if (this.isManualStop || this.isDestroyed) return;

    this._pipelineSeq += 1;
    const seq = this._pipelineSeq;
    this._stopStartupTimer();

    this.startedAt = null;
    this.fatalSourceReason = '';
    this.fatalSourceStatus = '';
    this.ytdlpFinishedCleanly = false;
    this.ffmpegStderrBuffer = [];
    const acc = this.accountInfo;
    const prof = QUALITY_PROFILES[this.config.quality];
    const isHoriz = ['copy', 'horizontal'].includes(this.config.mode);
    const resStr = isHoriz ? `${prof.w16}x${prof.h16}` : `${prof.width}x${prof.height}`;
    let finalRtmpDestination = '';

    const handleSpawnFailure = (msg) => {
      if (this.isManualStop || this.isDestroyed || seq !== this._pipelineSeq) return;
      this.addLog('error', msg);
      if (isReconnect && this.config?.autoReconnect) {
        this._scheduleReconnect({ ranStably: false });
        return;
      }
      this.status = 'error';
      this._emitStatus();
    };

    if (acc.platform === 'tiktok') {
      const proxyHost = this.tiktokProxyHost || '127.0.0.1';
      const netModeLabel = proxyHost === '10.200.9.2' ? 'vía VPN' : 'directo sin VPN';
      const canReuse = reuseTikTokSession && Boolean(this.tiktokSession) && await this._isTikTokProxyHealthy();
      if (canReuse) {
        finalRtmpDestination = this.tiktokSession.local_proxy_url || `rtmp://${proxyHost}:${this.listenPort}/live/obs`;
        this.addLog('info', `♻️ Reconexión en caliente: reutilizando sala TikTok activa (ID ${this.tiktokSession.room_id || this.tiktokSession.stream_id || 'proxy'}) sin cortar el LIVE.`);
      } else if (acc.authType === 'streamlabs' && acc.streamlabsAbsPath) {
        this.addLog('info', `Creando sala en TikTok vía Streamlabs (${acc.name}, 0 RapidAPI) con puente RTMP en ${proxyHost}:${this.listenPort} (${netModeLabel})...`);
        try {
          if (!this.tiktokRunner) {
            throw new Error('Ejecutor TikTok no configurado.');
          }
          const slArgs = [
            '--create',
            '--auth-mode', 'streamlabs',
            '--token-file', acc.streamlabsAbsPath,
            '--title', this.config.tiktokTitle,
            '--session-id', this.id,
            '--listen-port', String(this.listenPort),
            '--listen-host', proxyHost
          ];
          if (acc.streamlabsCategory) {
            slArgs.push('--category', String(acc.streamlabsCategory));
          }
          const { stdout } = await this.tiktokRunner(slArgs, 38000);

          if (this.isManualStop || this.isDestroyed || seq !== this._pipelineSeq) {
            await this._cleanupTikTokSession();
            return;
          }

          this.tiktokSession = JSON.parse(stdout.trim());
          finalRtmpDestination = this.tiktokSession.local_proxy_url || `rtmp://${proxyHost}:${this.listenPort}/live/obs`;
          this.addLog('info', `Directo Streamlabs creado: ID ${this.tiktokSession.stream_id || 'activo'} (sin Proxy SEI / 0 llamadas RapidAPI).`);
        } catch (err) {
          await this._cleanupTikTokSession().catch(() => {});
          await this._tryRecoverVpnOnError(err, 'streamlabs_create');
          handleSpawnFailure(`Error creando sala TikTok vía Streamlabs: ${err.message}`);
          return;
        }
      } else if (acc.authType === 'cookies' && acc.cookiesAbsPath) {
        this.addLog('info', `Creando sala en TikTok (${acc.name}) y Proxy SEI en ${proxyHost}:${this.listenPort} (${netModeLabel})...`);
        try {
          if (!this.tiktokRunner) {
            throw new Error('Ejecutor TikTok no configurado.');
          }
          const createArgs = [
            '--create',
            '--title', this.config.tiktokTitle,
            '--topic', this.config.topicId || '5',
            '--cookies', acc.cookiesAbsPath,
            '--session-id', this.id,
            '--listen-port', String(this.listenPort),
            '--listen-host', proxyHost,
            '--fps', String(prof.fps),
            '--resolution', resStr
          ];
          if (this.config.mode === 'roblox_live' || (this.config.topicId === '5' && /roblox/i.test(String(this.config.tiktokTitle || '')))) {
            createArgs.push('--category', '110'); // Roblox game_tag_id oficial en TikTok LIVE
          }
          const lg = this.config.liveGoal;
          if (lg?.enabled) {
            const goalDesc = String(lg.description || '').trim().slice(0, 80) || buildDefaultNativeGoalDesc({
              mode: this.config.mode,
              style: this.config.danceParty?.style || 'faction_war',
              lang: this.config.danceParty?.lang === 'en' ? 'en' : 'es'
            });
            const goalSub = JSON.stringify(buildNativeGoalSubgoals(this.config.mode, lg.targets));
            createArgs.push('--live-goal-desc', goalDesc, '--live-goal-subgoals', goalSub);
          }
          const { stdout } = await this.tiktokRunner(createArgs, 38000);

          if (this.isManualStop || this.isDestroyed || seq !== this._pipelineSeq) {
            await this._cleanupTikTokSession();
            return;
          }

          this.tiktokSession = JSON.parse(stdout.trim());
          finalRtmpDestination = this.tiktokSession.local_proxy_url || `rtmp://${proxyHost}:${this.listenPort}/live/obs`;
          const goalTag = this.tiktokSession.live_goal_ok
            ? (this.tiktokSession.live_goal_pinned
              ? ` • 🎯 LIVE Goal nativo FIJADO (${this.tiktokSession.live_goal_id || 'OK'})`
              : ` • 🎯 LIVE Goal nativo ONGOING (${this.tiktokSession.live_goal_id || 'OK'})`)
            : '';
          this.addLog('info', `Sala TikTok creada: ID ${this.tiktokSession.room_id}${goalTag}`);
          if (lg?.enabled && !this.tiktokSession.live_goal_ok) {
            this.addLog(
              'warn',
              `⚠️ LIVE Goal nativo pendiente al crear sala (${this.tiktokSession.live_goal_error || 'esperando estado LIVING'}); el heartbeat lo activará al entrar en vivo.`
            );
          }
          if (this.tiktokSession.share_url) {
            this.addLog('info', `Enlace sala: ${this.tiktokSession.share_url}`);
          }
        } catch (err) {
          await this._cleanupTikTokSession().catch(() => {});
          await this._tryRecoverVpnOnError(err, 'tiktok_create');
          handleSpawnFailure(`Error creando sala TikTok: ${err.message}`);
          return;
        }
      } else {
        let rawTarget;
        try {
          rawTarget = this._buildTargetUrl(acc.rtmpServer, acc.streamKey);
        } catch (err) {
          handleSpawnFailure(err.message);
          return;
        }
        this.addLog('info', `Activando Proxy SEI en ${proxyHost}:${this.listenPort} para ${acc.name} (${netModeLabel})...`);
        try {
          if (!this.tiktokRunner) {
            throw new Error('Ejecutor TikTok no configurado.');
          }
          const { stdout } = await this.tiktokRunner([
            '--proxy-only', rawTarget,
            '--session-id', this.id,
            '--listen-port', String(this.listenPort),
            '--listen-host', proxyHost,
            '--fps', String(prof.fps),
            '--resolution', resStr
          ], 25000);

          if (this.isManualStop || this.isDestroyed || seq !== this._pipelineSeq) {
            await this._cleanupTikTokSession();
            return;
          }

          const proxyRes = JSON.parse(stdout.trim());
          finalRtmpDestination = proxyRes.proxy_url || `rtmp://${proxyHost}:${this.listenPort}/live/obs`;
        } catch (err) {
          await this._cleanupTikTokSession().catch(() => {});
          await this._tryRecoverVpnOnError(err, 'proxy_only');
          handleSpawnFailure(`Proxy SEI no disponible para TikTok (${err.message}).`);
          return;
        }
      }
    } else {
      try {
        finalRtmpDestination = this._buildTargetUrl(acc.rtmpServer, acc.streamKey);
      } catch (err) {
        handleSpawnFailure(err.message);
        return;
      }
    }

    if (this.isManualStop || this.isDestroyed || seq !== this._pipelineSeq) {
      await this._cleanupTikTokSession();
      return;
    }

    const isDanceParty = this.config.mode === 'dance_party';
    const isRobloxLive = this.config.mode === 'roblox_live';

    if (isDanceParty) {
      const dp = this.config.danceParty || {};
      const workerArgs = [
        DANCE_WORKER_SCRIPT,
        '--fps', String(DANCE_FPS),
        '--lang', dp.lang === 'en' ? 'en' : 'es',
        '--style', dp.style || 'faction_war',
        '--goal-coins', String(dp.goalCoins || 500),
        '--gift-hud', resolveDanceGiftHudMode(dp.giftHudMode, 'floating'),
        '--gift-hud-pos', resolveDanceGiftHudPos(dp.giftHudPos, 'bottom_right'),
        '--sfx', dp.sfxEnabled ? '1' : '0',
        '--ambient-bots', dp.ambientBots === false ? '0' : '1'
      ];
      if (dp.giftHudTitle) workerArgs.push('--gift-hud-title', String(dp.giftHudTitle).slice(0, 24));
      const cleanLabels = sanitizeDanceGiftLabels(dp.giftLabels);
      if (Object.keys(cleanLabels).length > 0) workerArgs.push('--gift-labels', JSON.stringify(cleanLabels));
      if (dp.teamA) workerArgs.push('--team-a', String(dp.teamA).slice(0, 12));
      if (dp.teamB) workerArgs.push('--team-b', String(dp.teamB).slice(0, 12));
      if (dp.vtuberProfile) workerArgs.push('--vtuber-profile', String(dp.vtuberProfile).replace(/[^a-zA-Z0-9_-]/g, '').slice(0, 32) || 'default');
      try {
        this.danceProc = spawn(SYSTEM_PYTHON, workerArgs, {
          detached: true,
          stdio: ['pipe', 'pipe', 'pipe']
        });
      } catch (err) {
        await this._cleanupTikTokSession();
        handleSpawnFailure(`Fallo motor Pista 3D: ${err.message}`);
        return;
      }
    } else if (isRobloxLive) {
      if (!this.ingestProvider?.isConnected()) {
        this.addLog('info', 'Esperando captura de Roblox en puerto 19550 (ejecuta Iniciar_Roblox_Live.bat en tu PC)...');
        const waitStart = Date.now();
        while (!this.ingestProvider?.isConnected() && (Date.now() - waitStart) < 20000) {
          if (this.isManualStop || this.isDestroyed || seq !== this._pipelineSeq) {
            await this._cleanupTikTokSession();
            return;
          }
          await new Promise((r) => setTimeout(r, 350));
        }
        if (!this.ingestProvider?.isConnected()) {
          await this._cleanupTikTokSession();
          handleSpawnFailure('No llegó señal desde tu PC al puerto 19550. Abre Iniciar_Roblox_Live.bat primero.');
          return;
        }
      }
      if (this.ingestProvider?.getSpec && !this.ingestProvider.getSpec()) {
        const specWaitStart = Date.now();
        while (!this.ingestProvider.getSpec() && (Date.now() - specWaitStart) < 1200) {
          if (this.isManualStop || this.isDestroyed || seq !== this._pipelineSeq || !this.ingestProvider.isConnected()) break;
          await new Promise((r) => setTimeout(r, 100));
        }
      }
    } else {
      // 1. Spawn yt-dlp con tope de resolución (ahorra CPU decodificando 4K/AV1) en grupo aislado
      const maxH = prof.h16;
      const formatExpr = `best[height<=${maxH}][vcodec^=avc1]/bestvideo[height<=${maxH}][vcodec!*=av01]+bestaudio/best[height<=${maxH}]/best`;
      const ytdlpArgs = [
        '--no-playlist',
        '--js-runtimes', 'node',
        '--extractor-args', 'youtube:player_client=ios,android,tv,mweb',
        '--hls-use-mpegts',
        '--retries', '10',
        '--fragment-retries', '10',
        '--retry-sleep', '5',
        '-o', '-',
        '-f', formatExpr,
        '--no-part',
        '--buffer-size', '64k',
        '--',
        this.config.sourceUrl
      ];

      try {
        this.ytdlpProc = spawn('yt-dlp', ytdlpArgs, {
          detached: true,
          stdio: ['ignore', 'pipe', 'pipe']
        });
      } catch (err) {
        await this._cleanupTikTokSession();
        handleSpawnFailure(`Fallo yt-dlp: ${err.message}`);
        return;
      }
    }

    // 2. Construir y lanzar FFmpeg (stdout ignorado para evitar retener pipe innecesario)
    const alertBurnIn = (!isDanceParty && !isRobloxLive && this.alertProvider?.getBurnInSpecForStream)
      ? this.alertProvider.getBurnInSpecForStream(this)
      : null;
    const ffmpegArgs = this._buildFfmpegArgs(finalRtmpDestination, alertBurnIn);
    const usesAlertPipe = Boolean(alertBurnIn);
    const usesDanceAudioPipe = isDanceParty && Boolean(this.config.danceParty?.sfxEnabled);
    const usesAudioPipe = isRobloxLive || usesDanceAudioPipe;
    this.addLog('info', `Codificador activo: ${this.stats.encoder} (${this.config.quality})${isRobloxLive ? ' + Ingesta Directa Roblox' : (isDanceParty ? (usesDanceAudioPipe ? ' + Arena 3D + SFX Guerra' : ' + Pista 3D Interactiva') : (usesAlertPipe ? ' + Alertas GIF' : ''))}`);

    // Inicializar archivo alert_text antes de lanzar FFmpeg para garantizar que drawtext textfile exista al arranque
    if (usesAlertPipe) {
      this.activeAlertFeeder = alertBurnIn.createFeeder(this.alertTextFilePath);
    }
    const feederRef = this.activeAlertFeeder;
    if (this.activeAudioMixer) {
      try { this.activeAudioMixer.stop(); } catch {}
      this.activeAudioMixer = null;
    }

    try {
      this.ffmpegProc = spawn('ffmpeg', ffmpegArgs, {
        stdio: (usesAlertPipe || usesAudioPipe) ? ['pipe', 'ignore', 'pipe', 'pipe'] : ['pipe', 'ignore', 'pipe']
      });
    } catch (err) {
      this._cleanupProcesses();
      await this._cleanupTikTokSession();
      handleSpawnFailure(`Fallo ffmpeg: ${err.message}`);
      return;
    }

    if (usesAlertPipe && feederRef && this.ffmpegProc.stdio[3]) {
      feederRef.attachPipe(this.ffmpegProc.stdio[3]);
    }
    if (usesAudioPipe && this.ffmpegProc.stdio[3]) {
      if (usesDanceAudioPipe) {
        const dp = this.config.danceParty || {};
        this.activeAudioMixer = new LiveAudioMixer({
          mode: 'web_dj',
          trackPath: resolveDanceMusicPath(dp.musicTrack),
          volumePct: 56,
          paused: false
        });
      } else {
        const rl = this.config.robloxLive || {};
        this.activeAudioMixer = new LiveAudioMixer({
          mode: rl.audioMode || (rl.mixMusic === false ? 'silent' : 'web_dj'),
          trackPath: resolveDanceMusicPath(rl.musicTrack),
          volumePct: rl.volumePct ?? 65,
          paused: Boolean(rl.paused)
        });
      }
      this.activeAudioMixer.attachPipe(this.ffmpegProc.stdio[3]);
    }
    const mixerRef = this.activeAudioMixer;
    if (isRobloxLive && this.ingestProvider) {
      this.ingestProvider.attachPipe(this.id, this.ffmpegProc.stdin);
    }

    this._startStartupTimer(seq);

    const ytdlpProcRef = this.ytdlpProc;
    const danceProcRef = this.danceProc;
    const ffmpegProcRef = this.ffmpegProc;

    if (ytdlpProcRef) {
      ytdlpProcRef.on('error', (err) => {
        if (!this.isManualStop && !this.isDestroyed) {
          this.addLog('error', `Error proceso yt-dlp: ${err.message}`);
        }
      });
      ytdlpProcRef.stdout.pipe(ffmpegProcRef.stdin);
      ytdlpProcRef.stdout.on('error', (err) => {
        if (!this.isManualStop && !this.isDestroyed && !this.ytdlpFinishedCleanly) {
          this.addLog('warn', `yt-dlp pipe: ${err.message}`);
        }
      });
      ytdlpProcRef.stderr.on('data', (chunk) => {
        if (this.isDestroyed) return;
        const msg = chunk.toString().trim();
        const fatal = classifyFatalYtDlpMessage(msg);
        if (fatal) {
          this.fatalSourceStatus = fatal.status;
          this.fatalSourceReason = fatal.reason;
        }
        if (msg.includes('ERROR:')) this.addLog('error', `yt-dlp: ${msg}`);
        else if (msg.includes('WARNING:')) this.addLog('warn', `yt-dlp: ${msg}`);
      });
      ytdlpProcRef.on('close', (code) => {
        this._destroyProcStreams(ytdlpProcRef);
        if (this.ytdlpProc === ytdlpProcRef) this.ytdlpProc = null;
        if (this.isDestroyed || seq !== this._pipelineSeq) return;
        if (code === 0) {
          this.ytdlpFinishedCleanly = true;
          this.addLog('info', '🏁 El directo de origen ha finalizado.');
        } else if (!this.isManualStop) {
          this.addLog('warn', `yt-dlp cerró con código ${code}`);
        }
      });
    }

    if (danceProcRef) {
      danceProcRef.on('error', (err) => {
        if (!this.isManualStop && !this.isDestroyed) {
          this.addLog('error', `Error motor Pista 3D: ${err.message}`);
        }
      });
      danceProcRef.stdin.on('error', () => {});
      danceProcRef.stdout.pipe(ffmpegProcRef.stdin);
      danceProcRef.stdout.on('error', (err) => {
        if (!this.isManualStop && !this.isDestroyed) {
          this.addLog('warn', `Pista 3D pipe: ${err.message}`);
        }
      });
      let danceStderrBuf = '';
      danceProcRef.stderr.on('data', (chunk) => {
        if (this.isDestroyed) return;
        danceStderrBuf += chunk.toString();
        const lines = danceStderrBuf.split('\n');
        danceStderrBuf = lines.pop() || '';
        for (const rawLine of lines) {
          const line = rawLine.trim();
          if (!line) continue;
          if (line.startsWith('SFX:')) {
            const parts = line.split(':');
            const sfxName = parts[1] || '';
            const sfxGain = parts[2] ? parseFloat(parts[2]) : 0.85;
            if (sfxName && this.activeAudioMixer?.playSfx) {
              this.activeAudioMixer.playSfx(sfxName, sfxGain);
            }
          } else if (line.startsWith('TTS:')) {
            const firstColon = line.indexOf(':');
            const secondColon = line.indexOf(':', firstColon + 1);
            if (secondColon !== -1) {
              const prio = parseInt(line.slice(firstColon + 1, secondColon), 10);
              const text = line.slice(secondColon + 1).trim();
              if (text) {
                this.emit('game_tts', {
                  streamId: this.id,
                  priority: Number.isFinite(prio) ? prio : 1,
                  text
                });
              }
            }
          } else if (line.startsWith('MUSIC_INTENSITY:')) {
            const lvl = parseFloat(line.slice('MUSIC_INTENSITY:'.length));
            if (Number.isFinite(lvl) && this.activeAudioMixer?.setMusicIntensity) {
              this.activeAudioMixer.setMusicIntensity(lvl);
            }
          } else if (line.includes('DANCE_WORKER_READY')) {
            this.addLog('info', '🕺 Motor Arena 3D listo y generando frames.');
          } else {
            this.addLog('warn', `Arena 3D: ${line.slice(0, 200)}`);
          }
        }
      });
      danceProcRef.on('close', (code) => {
        this._destroyProcStreams(danceProcRef);
        if (this.danceProc === danceProcRef) this.danceProc = null;
        if (this.isDestroyed || seq !== this._pipelineSeq || this.isManualStop) return;
        this.addLog('warn', `Motor Pista 3D cerró inesperadamente (código ${code}).`);
      });
    }

    ffmpegProcRef.on('error', (err) => {
      if (!this.isManualStop && !this.isDestroyed) {
        this.addLog('error', `Error proceso ffmpeg: ${err.message}`);
      }
    });

    ffmpegProcRef.stdin.on('error', (err) => {
      if (!this.isManualStop && !this.isDestroyed && !this.ytdlpFinishedCleanly) {
        this.addLog('warn', `ffmpeg stdin: ${err.message}`);
      }
    });

    ffmpegProcRef.stderr.on('data', (chunk) => {
      if (this.isDestroyed) return;
      const text = chunk.toString();
      const lines = text.split('\n').map((l) => l.trim()).filter(Boolean);
      for (const line of lines) {
        this.ffmpegStderrBuffer.push(line);
        if (this.ffmpegStderrBuffer.length > 25) this.ffmpegStderrBuffer.shift();
      }

      const frameMatch = text.match(/frame=\s*(\d+)/);
      const fpsMatch = text.match(/fps=\s*([\d\.]+)/);
      const bitrateMatch = text.match(/bitrate=\s*([\d\.]+\w+\/s)/);
      const speedMatch = text.match(/speed=\s*([\d\.]+x)/);

      if (frameMatch || fpsMatch || bitrateMatch) {
        if (seq !== this._pipelineSeq) return;
        if (this.status !== 'running') {
          this._stopStartupTimer();
          this.status = 'running';
          this.startedAt = Date.now();
          this.lastProgressAt = Date.now();
          this.lastProgressFrames = 0;
          this._startDonationRotation();
          this._startWatchdog();
          this.addLog('info', `🟢 [${acc.name}] Emitiendo en vivo (${this.stats.encoder})`);
          this._emitStatus();
          if (acc.platform === 'tiktok' && acc.authType === 'cookies' && this.config.liveGoal?.enabled) {
            setTimeout(() => {
              if (!this.isDestroyed && this.status === 'running') {
                this._refreshTikTokSessionGoalState().catch(() => {});
              }
            }, 25000).unref?.();
          }
        }

        if (fpsMatch) this.stats.fps = parseFloat(fpsMatch[1]);
        if (bitrateMatch) this.stats.bitrate = bitrateMatch[1];
        if (speedMatch) this.stats.speed = speedMatch[1];
        if (frameMatch) {
          const curFrames = parseInt(frameMatch[1], 10);
          if (curFrames > this.lastProgressFrames) {
            this.lastProgressFrames = curFrames;
            this.lastProgressAt = Date.now();
          }
          this.stats.frames = curFrames;
        }

        if (!this.isDestroyed) {
          this.emit('stats', { id: this.id, stats: this.getSummary().stats });
        }
      } else {
        const clean = text.trim();
        if (clean.includes('Error') || clean.includes('failed') || clean.includes('refused')) {
          this.addLog('error', `ffmpeg: ${clean}`);
        }
      }
    });

    ffmpegProcRef.on('close', async (code) => {
      this._destroyProcStreams(ffmpegProcRef);
      if (this.ffmpegProc === ffmpegProcRef) this.ffmpegProc = null;
      if (feederRef && this.activeAlertFeeder === feederRef) {
        try { feederRef.stop(); } catch {}
        this.activeAlertFeeder = null;
      }
      if (mixerRef && this.activeAudioMixer === mixerRef) {
        try { mixerRef.stop(); } catch {}
        this.activeAudioMixer = null;
      }
      if (seq !== this._pipelineSeq) {
        this._notifyExitWaiters();
        return;
      }

      // Esperar brevemente si yt-dlp acabó su stdout antes de emitir su evento close
      if (code === 0 && !this.isManualStop && !this.ytdlpFinishedCleanly && ytdlpProcRef) {
        if (ytdlpProcRef.exitCode === 0) {
          this.ytdlpFinishedCleanly = true;
        } else if (ytdlpProcRef.exitCode === null) {
          await new Promise((resolve) => {
            const t = setTimeout(resolve, 400);
            ytdlpProcRef.once('close', () => {
              clearTimeout(t);
              resolve();
            });
          });
        }
      }

      this._handleProcessExit(code, { seq, isReconnect }).catch((err) => {
        this.addLog('error', `Error manejando cierre del pipeline: ${err?.message || err}`);
        this._notifyExitWaiters();
      });
    });
  }

  _destroyProcStreams(proc) {
    if (!proc) return;
    try { proc.stdout?.unpipe?.(); } catch {}
    try { proc.stdin?.destroy?.(); } catch {}
    try { proc.stdout?.destroy?.(); } catch {}
    try { proc.stderr?.destroy?.(); } catch {}
    try { proc.stdio?.[3]?.destroy?.(); } catch {}
  }

  _killSourceTree(proc, sig = 'SIGTERM') {
    if (!proc || !proc.pid) return;
    try {
      process.kill(-proc.pid, sig);
    } catch {
      try {
        proc.kill(sig);
      } catch {}
    }
  }

  _killYtDlpTree(sig = 'SIGTERM') {
    this._killSourceTree(this.ytdlpProc, sig);
    this._killSourceTree(this.danceProc, sig);
  }

  _cleanupProcesses() {
    this._stopStartupTimer();
    if (this.activeAlertFeeder) {
      try { this.activeAlertFeeder.stop(true); } catch {}
      this.activeAlertFeeder = null;
    }
    if (this.activeAudioMixer) {
      try { this.activeAudioMixer.stop(); } catch {}
      this.activeAudioMixer = null;
    }
    this._destroyProcStreams(this.ytdlpProc);
    this._destroyProcStreams(this.danceProc);
    this._killYtDlpTree('SIGKILL');
    this.ytdlpProc = null;
    this.danceProc = null;
    if (this.ffmpegProc) {
      this._destroyProcStreams(this.ffmpegProc);
      try { this.ffmpegProc.kill('SIGKILL'); } catch {}
      this.ffmpegProc = null;
    }
  }

  async _cleanupTikTokSession() {
    if (!this.accountInfo || this.accountInfo.platform !== 'tiktok') return;
    if (this._cleaningUpSession) return this._cleaningUpSession;

    this._cleaningUpSession = (async () => {
      try {
        if (!this.tiktokRunner) return;
        const args = ['--end', '--session-id', this.id];
        if (this.accountInfo.cookiesAbsPath) {
          args.push('--cookies', this.accountInfo.cookiesAbsPath);
        }
        if (this.accountInfo.streamlabsAbsPath) {
          args.push('--token-file', this.accountInfo.streamlabsAbsPath);
        }
        await this.tiktokRunner(args, 12000);
        this.tiktokSession = null;
      } catch {} finally {
        this._cleaningUpSession = null;
      }
    })();

    return this._cleaningUpSession;
  }

  _resetStats() {
    this.stats = {
      fps: 0,
      bitrate: '0kbits/s',
      speed: '0x',
      frames: 0,
      uptimeSeconds: 0,
      encoder: 'idle'
    };
    this.monetization = this._createEmptyMonetization();
  }

  _startWatchdog() {
    this._stopWatchdog();
    this.watchdogTimer = setInterval(() => {
      if (this.status !== 'running' || this.isManualStop) return;
      if (this.lastProgressAt > 0 && Date.now() - this.lastProgressAt > 45000) {
        this.addLog('warn', '⚠️ Stream congelado (>45s sin nuevos frames); reiniciando pipeline...');
        if (this.ffmpegProc) {
          try { this.ffmpegProc.kill('SIGKILL'); } catch {}
        }
        this._killYtDlpTree('SIGKILL');
      }
    }, 15000);
    this.watchdogTimer.unref?.();
  }

  _stopWatchdog() {
    if (this.watchdogTimer) {
      clearInterval(this.watchdogTimer);
      this.watchdogTimer = null;
    }
  }

  _startStartupTimer(seq) {
    this._stopStartupTimer();
    this.startupTimer = setTimeout(() => {
      this.startupTimer = null;
      if (this.isManualStop || this.isDestroyed || seq !== this._pipelineSeq) return;
      if (this.status === 'starting') {
        this.addLog('warn', '⚠️ Tiempo de espera excedido (>60s sin primer frame en arranque); reiniciando pipeline...');
        if (this.ffmpegProc) {
          try { this.ffmpegProc.kill('SIGKILL'); } catch {}
        }
        this._killYtDlpTree('SIGKILL');
      }
    }, 60000);
    this.startupTimer.unref?.();
  }

  _stopStartupTimer() {
    if (this.startupTimer) {
      clearTimeout(this.startupTimer);
      this.startupTimer = null;
    }
  }

  _notifyExitWaiters() {
    if (this._exitNotifyResolvers.length > 0) {
      const list = this._exitNotifyResolvers.splice(0);
      for (const resolve of list) {
        try { resolve(); } catch {}
      }
    }
  }

  _waitForExit(timeoutMs = 1200) {
    if (!this.ffmpegProc) return Promise.resolve();
    return new Promise((resolve) => {
      let timer = null;
      const done = () => {
        if (timer) {
          clearTimeout(timer);
          timer = null;
        }
        resolve();
      };
      this._exitNotifyResolvers.push(done);
      timer = setTimeout(() => {
        const idx = this._exitNotifyResolvers.indexOf(done);
        if (idx !== -1) this._exitNotifyResolvers.splice(idx, 1);
        done();
      }, timeoutMs);
    });
  }

  _scheduleReconnect({ ranStably = false, reuseTikTokSession = false } = {}) {
    if (this.isManualStop || this.isDestroyed || !this.config || !this.config.autoReconnect) {
      return false;
    }

    // Tras una sesión estable (>60s), la caída actual cuenta como intento 1
    this.consecutiveEarlyFailures = ranStably ? 1 : (this.consecutiveEarlyFailures + 1);

    if (this.consecutiveEarlyFailures > this.maxEarlyRetries) {
      this.status = 'error';
      this.startedAt = null;
      this.addLog('error', `Reconexión detenida tras ${this.maxEarlyRetries} fallos tempranos consecutivos (protege tu cuenta/cuota).`);
      this._emitStatus();
      this._resetStats();
      this._cleanupTikTokSession().catch(() => {});
      return false;
    }

    const backoffDelay = reuseTikTokSession
      ? Math.min(12, Math.max(2, this.config.reconnectDelay))
      : Math.min(
          60,
          this.config.reconnectDelay * Math.pow(2, Math.max(0, this.consecutiveEarlyFailures - 1))
        );

    if (this.reconnectTimeout) {
      clearTimeout(this.reconnectTimeout);
      this.reconnectTimeout = null;
    }

    this.status = 'starting';
    this.addLog('warn', `Reconexión ${reuseTikTokSession ? 'en caliente ' : ''}automática en ${backoffDelay}s (intento ${this.consecutiveEarlyFailures}/${this.maxEarlyRetries})...`);
    this._emitStatus();

    this.reconnectTimeout = setTimeout(async () => {
      this.reconnectTimeout = null;
      if (this.isManualStop || this.isDestroyed || !this.config) return;
      try {
        if (this.config.mode !== 'dance_party' && this.config.sourceUrl) {
          try {
            const liveStatus = await this._probeLiveStatus(this.config.sourceUrl);
            if (this.isManualStop || this.isDestroyed) return;
            if (['not_live', 'was_live', 'is_upcoming', 'post_live', 'unavailable'].includes(liveStatus)) {
              this.status = liveStatus === 'unavailable' ? 'error' : 'finished';
              this.startedAt = null;
              this.addLog(this.status === 'finished' ? 'info' : 'error', `✅ El directo origen ya no está disponible (${liveStatus}). Emisión cerrada.`);
              this._emitStatus();
              this._resetStats();
              await this._cleanupTikTokSession();
              return;
            }
          } catch {}
        }

        if (this.accountInfo?.platform === 'tiktok' && this.ensureVpnReady) {
          try {
            await this.ensureVpnReady('stream_reconnect');
          } catch {}
        }

        if (!this.isManualStop && !this.isDestroyed && this.config) {
          this.addLog('info', reuseTikTokSession ? 'Reconectando fuente en caliente...' : 'Reconectando...');
          await this._spawnPipeline({ isReconnect: true, reuseTikTokSession });
        }
      } catch (err) {
        if (!this.isManualStop && !this.isDestroyed) {
          this.addLog('error', `Error en reconexión automática: ${err?.message || err}`);
          this._scheduleReconnect({ ranStably: false });
        }
      }
    }, backoffDelay * 1000);
    this.reconnectTimeout.unref?.();
    return true;
  }

  async _handleProcessExit(code, { isReconnect = false } = {}) {
    this._stopWatchdog();
    this._stopStartupTimer();
    this._stopDonationRotation();

    if (this.isDestroyed) {
      this._cleanupProcesses();
      await this._cleanupTikTokSession();
      this._notifyExitWaiters();
      return;
    }

    if (this.isManualStop) {
      this.status = 'idle';
      this.startedAt = null;
      this._cleanupProcesses();
      await this._cleanupTikTokSession();
      this.addLog('info', 'Transmisión detenida manualmente.');
      this._emitStatus();
      this._resetStats();
      this._notifyExitWaiters();
      return;
    }

    if (this.ytdlpFinishedCleanly && code === 0) {
      this.status = 'finished';
      this.startedAt = null;
      this._cleanupProcesses();
      await this._cleanupTikTokSession();
      this.addLog('info', '✅ Directo terminado limpiamente por el creador.');
      this._emitStatus();
      this._resetStats();
      this._notifyExitWaiters();
      return;
    }

    if (this.fatalSourceReason) {
      this.status = this.fatalSourceStatus || 'finished';
      this.startedAt = null;
      this._cleanupProcesses();
      await this._cleanupTikTokSession();
      this.addLog(this.status === 'finished' ? 'info' : 'error', `✅ Reconexión omitida: ${this.fatalSourceReason}`);
      this._emitStatus();
      this._resetStats();
      this._notifyExitWaiters();
      return;
    }

    // Fallback automático a CPU si VAAPI falló antes de empezar a emitir (ignorando cierres de pipe:0 por yt-dlp)
    const isEmptyPipeError = this.ffmpegStderrBuffer.some((l) => l.includes('pipe:0'));
    const failedEarlyWithVaapi =
      code !== 0 &&
      this.stats.frames === 0 &&
      this.stats.encoder.includes('vaapi') &&
      !this.forceSoftwareFallback &&
      !isEmptyPipeError;

    if (failedEarlyWithVaapi) {
      this.forceSoftwareFallback = true;
      this.addLog('warn', 'VAAPI falló al inicializar para este stream; cambiando automáticamente a libx264 (CPU)...');
      const keepSession = this.accountInfo?.platform === 'tiktok' && Boolean(this.tiktokSession) && await this._isTikTokProxyHealthy();
      if (this.isManualStop || this.isDestroyed) {
        this._cleanupProcesses();
        await this._cleanupTikTokSession();
        this._notifyExitWaiters();
        return;
      }
      this._cleanupProcesses();
      if (!keepSession) await this._cleanupTikTokSession();
      if (this.isManualStop || this.isDestroyed) {
        this._notifyExitWaiters();
        return;
      }
      await this._spawnPipeline({ isReconnect, reuseTikTokSession: keepSession });
      return;
    }

    const ranStably = Boolean(this.startedAt && Date.now() - this.startedAt >= 60000);
    // Importante: limpiar startedAt ahora para evitar falsos "ranStably" en reintentos fallidos posteriores
    this.startedAt = null;

    if (code !== 0) {
      if (this.ffmpegStderrBuffer.length > 0) {
        const errLines = this.ffmpegStderrBuffer.filter((l) =>
          l.includes('Error') || l.includes('Invalid') || l.includes('failed') || l.includes('not found') || l.includes('Broken pipe')
        );
        if (errLines.length > 0) {
          this.addLog('error', `FFmpeg: ${errLines.slice(-2).join(' | ')}`);
        }
      }
      const proxyReason = this._readProxyErrorSummary();
      if (proxyReason) {
        this.addLog('error', `Proxy TikTok: ${proxyReason}`);
        if (
          this.accountInfo?.platform === 'tiktok' &&
          !this.fatalSourceReason &&
          /push_code=152\b|push aborted permanently/i.test(proxyReason)
        ) {
          this.fatalSourceStatus = 'error';
          this.fatalSourceReason = 'TikTok cerró o rechazó el push de la sala desde el servidor (push_code=152). Auto-reconexión detenida para evitar infracciones en cascada.';
        }
      }
    }

    this.addLog(code !== 0 ? 'error' : 'warn', `Pipeline terminado (código: ${code}).`);

    if (this.fatalSourceReason) {
      this.status = this.fatalSourceStatus || 'finished';
      this._cleanupProcesses();
      await this._cleanupTikTokSession();
      this.addLog(this.status === 'finished' ? 'info' : 'error', `✅ Reconexión omitida: ${this.fatalSourceReason}`);
      this._emitStatus();
      this._resetStats();
      this._notifyExitWaiters();
      return;
    }

    // Si la sala TikTok + Proxy SEI siguen sanos tras un fallo de fuente/FFmpeg, reconectar en caliente sin tumbar el LIVE
    const canHotReconnect = Boolean(
      this.config?.autoReconnect &&
      this.accountInfo?.platform === 'tiktok' &&
      this.tiktokSession &&
      await this._isTikTokProxyHealthy()
    );

    if (this.isManualStop || this.isDestroyed) {
      this._cleanupProcesses();
      await this._cleanupTikTokSession();
      this._notifyExitWaiters();
      return;
    }

    this.status = this.config?.autoReconnect ? 'reconnecting' : (code !== 0 ? 'error' : 'idle');
    this._emitStatus();
    this._cleanupProcesses();

    if (canHotReconnect) {
      this.stats = { fps: 0, bitrate: '0kbits/s', speed: '0x', frames: 0, uptimeSeconds: 0, encoder: 'reconnecting' };
      this._scheduleReconnect({ ranStably, reuseTikTokSession: true });
      this._notifyExitWaiters();
      return;
    }

    await this._cleanupTikTokSession();

    if (this.isManualStop || this.isDestroyed) {
      this._notifyExitWaiters();
      return;
    }

    if (this.config && this.config.autoReconnect) {
      this._resetStats();
      this._scheduleReconnect({ ranStably, reuseTikTokSession: false });
    } else {
      this.status = code !== 0 ? 'error' : 'idle';
      this.startedAt = null;
      if (code !== 0) {
        this.addLog('error', 'Transmisión finalizada por fallo (auto-reconexión desactivada).');
      }
      this._emitStatus();
      this._resetStats();
    }
    this._notifyExitWaiters();
  }

  async stop() {
    if (this._stopPromise) return this._stopPromise;

    this._stopPromise = (async () => {
      this.isManualStop = true;
      this._stopWatchdog();
      this._stopStartupTimer();
      this._stopDonationRotation();
      if (this.reconnectTimeout) {
        clearTimeout(this.reconnectTimeout);
        this.reconnectTimeout = null;
      }

      if (['idle', 'finished', 'error'].includes(this.status) && !this.ffmpegProc && !this.ytdlpProc && !this.danceProc) {
        this._cleanupProcesses();
        await this._cleanupTikTokSession();
        return { message: 'Stream inactivo.' };
      }

      if (!this.isDestroyed) {
        this.status = 'stopping';
        this.addLog('info', 'Deteniendo transmisión...');
        this._emitStatus();
      }

      if (this.activeAlertFeeder) {
        try { this.activeAlertFeeder.stop(); } catch {}
        this.activeAlertFeeder = null;
      }
      if (this.activeAudioMixer) {
        try { this.activeAudioMixer.stop(); } catch {}
        this.activeAudioMixer = null;
      }
      if (this.ffmpegProc) {
        try { this.ffmpegProc.kill('SIGTERM'); } catch {}
      }
      this._killYtDlpTree('SIGTERM');

      // Esperar a que ffmpeg cierre su FLV antes de matar el Proxy SEI (evita -104 Connection reset by peer)
      await this._waitForExit(2000);
      this._cleanupProcesses();
      await this._cleanupTikTokSession();
      if (!this.isDestroyed && this.status === 'stopping') {
        this.status = 'idle';
        this.startedAt = null;
        this._emitStatus();
        this._resetStats();
      }
      this._notifyExitWaiters();
      return { message: 'Transmisión detenida.' };
    })();

    try {
      return await this._stopPromise;
    } finally {
      this._stopPromise = null;
    }
  }

  async destroy() {
    this.isDestroyed = true;
    await this.stop();
    this._pipelineSeq += 1;
    this._stopWatchdog();
    this._stopStartupTimer();
    this._stopDonationRotation();
    if (this.reconnectTimeout) {
      clearTimeout(this.reconnectTimeout);
      this.reconnectTimeout = null;
    }
    this._cleanupProcesses();
    try { fs.unlinkSync(this.donationFilePath); } catch {}
    try { fs.unlinkSync(`${this.donationFilePath}.tmp`); } catch {}
    try { fs.unlinkSync(this.alertTextFilePath); } catch {}
    try { fs.unlinkSync(`${this.alertTextFilePath}.tmp`); } catch {}
    this.removeAllListeners();
  }
}

export class StreamManager extends EventEmitter {
  constructor(options = {}) {
    super();
    this.streams = new Map();
    this._pendingPorts = new Set();
    this._pendingAccountIds = new Set();
    this.nextIdNum = 1;
    this.tiktokRunner = options.tiktokRunner || null;
    this.tiktokProxyHost = String(options.tiktokProxyHost || (options.ensureVpnReady ? '10.200.9.2' : '127.0.0.1')).trim() || '127.0.0.1';
    this.alertProvider = options.alertProvider || null;
    this.ensureVpnReady = typeof options.ensureVpnReady === 'function' ? options.ensureVpnReady : null;
    this.vaapiSupported = checkVaapiAvailable();
    this.prevCpuSample = this._readProcStat();
    this.robloxIngestServer = null;
    this.robloxIngestSocket = null;
    this.robloxIngestPort = 19550;
    this.robloxIngestState = {
      connected: false,
      remoteIp: '',
      kbps: 0,
      totalBytes: 0,
      connectedAt: null,
      streamSpec: null
    };
    this._ingestBytesWindow = 0;
    this._ingestMeterTimer = null;
    this._ingestPipes = new Map(); // streamId -> Writable (ffmpeg stdin)
    console.log(`[StreamManager] GPU Intel VAAPI disponible: ${this.vaapiSupported}`);
  }

  _isAllowedIngestIp(rawAddr) {
    const ip = String(rawAddr || '').replace(/^::ffff:/, '');
    if (!ip || ip === '10.200.9.2') return false;
    if (ip === '127.0.0.1' || ip === '::1') return true;
    const parts = ip.split('.').map(Number);
    if (parts.length !== 4 || parts.some(Number.isNaN)) return false;
    const [a, b] = parts;
    if (a === 10) return true;
    if (a === 192 && b === 168) return true;
    if (a === 172 && b >= 16 && b <= 31) return true;
    if (a === 100 && b >= 64 && b <= 127) return true;
    return false;
  }

  getRobloxIngestStatus() {
    return {
      port: this.robloxIngestPort,
      ...this.robloxIngestState
    };
  }

  getIngestProvider() {
    return {
      isConnected: () => Boolean(this.robloxIngestState.connected && this.robloxIngestSocket && !this.robloxIngestSocket.destroyed),
      getSpec: () => this.robloxIngestState.streamSpec || null,
      attachPipe: (streamId, stdinStream) => {
        if (!streamId || !stdinStream) return;
        this._ingestPipes.set(streamId, { stream: stdinStream, synced: false, attachAt: Date.now() });
        stdinStream.once('close', () => {
          const entry = this._ingestPipes.get(streamId);
          if (entry && entry.stream === stdinStream) {
            this._ingestPipes.delete(streamId);
          }
        });
      }
    };
  }

  _findMpegTsSyncOffset(buf) {
    if (!buf || buf.length < 4) return -1;
    const limit = Math.min(buf.length - 1, 188 * 2);
    for (let i = 0; i <= limit; i++) {
      if (buf[i] === 0x47 && (i + 188 >= buf.length || buf[i + 188] === 0x47)) {
        return i;
      }
    }
    return -1;
  }

  _findMpegTsPatOffset(buf) {
    if (!buf || buf.length < 4) return -1;
    const syncOff = this._findMpegTsSyncOffset(buf);
    if (syncOff < 0) return -1;
    for (let i = syncOff; i + 188 <= buf.length; i += 188) {
      if (buf[i] !== 0x47) continue;
      const pusi = (buf[i + 1] & 0x40) !== 0;
      const pid = ((buf[i + 1] & 0x1F) << 8) | buf[i + 2];
      if (pusi && pid === 0) {
        return i;
      }
    }
    return -1;
  }

  _probeIngestSpec(probeBuf, socket) {
    if (!probeBuf?.length || this.robloxIngestSocket !== socket) return;
    try {
      const ffprobe = spawn('ffprobe', [
        '-v', 'quiet',
        '-print_format', 'json',
        '-show_streams',
        '-f', 'mpegts',
        '-i', 'pipe:0'
      ], { stdio: ['pipe', 'pipe', 'ignore'] });

      let out = '';
      const probeTimeout = setTimeout(() => {
        try { ffprobe.kill('SIGKILL'); } catch {}
      }, 8000);
      probeTimeout.unref?.();
      ffprobe.stdout.on('data', (d) => {
        if (out.length < 65536) out += d.toString();
      });
      ffprobe.on('close', () => {
        clearTimeout(probeTimeout);
        if (this.robloxIngestSocket !== socket || !out) return;
        try {
          const parsed = JSON.parse(out);
          const v = Array.isArray(parsed.streams)
            ? parsed.streams.find((s) => s.codec_type === 'video')
            : null;
          if (v && Number(v.width) > 0 && Number(v.height) > 0) {
            let fps = 30;
            const rateStr = String(v.avg_frame_rate || v.r_frame_rate || '');
            const [num, den] = rateStr.split('/').map(Number);
            if (Number.isFinite(num) && Number.isFinite(den) && den > 0) {
              fps = Math.round(num / den);
            }
            this.robloxIngestState.streamSpec = {
              codec: String(v.codec_name || ''),
              width: Number(v.width),
              height: Number(v.height),
              fps
            };
            console.log(`[RobloxIngest] Detectado stream PC: ${this.robloxIngestState.streamSpec.codec} ${this.robloxIngestState.streamSpec.width}x${this.robloxIngestState.streamSpec.height}@${fps}fps`);
            this.emit('roblox_ingest', this.getRobloxIngestStatus());
          }
        } catch {}
      });
      ffprobe.on('error', () => { clearTimeout(probeTimeout); });
      ffprobe.stdin.on('error', () => {});
      ffprobe.stdin.end(probeBuf);
    } catch {}
  }

  startRobloxIngestServer(port = 19550) {
    if (this.robloxIngestServer) return;
    this.robloxIngestPort = port;
    this.robloxIngestServer = net.createServer((socket) => {
      const remoteIp = String(socket.remoteAddress || '').replace(/^::ffff:/, '');
      if (!this._isAllowedIngestIp(remoteIp)) {
        socket.destroy();
        return;
      }
      if (this.robloxIngestSocket && !this.robloxIngestSocket.destroyed) {
        try { this.robloxIngestSocket.destroy(); } catch {}
      }
      this.robloxIngestSocket = socket;
      this._ingestBytesWindow = 0;
      const connectedAt = Date.now();
      let probeDone = false;
      let probeChunks = [];
      let probeBytes = 0;
      this.robloxIngestState = {
        connected: true,
        remoteIp,
        kbps: 0,
        totalBytes: 0,
        connectedAt,
        streamSpec: null
      };
      console.log(`[RobloxIngest] Captura PC conectada desde ${remoteIp} en :${this.robloxIngestPort}`);
      this.emit('roblox_ingest', this.getRobloxIngestStatus());

      socket.on('data', (chunk) => {
        this._ingestBytesWindow += chunk.length;
        this.robloxIngestState.totalBytes += chunk.length;
        if (!probeDone) {
          probeChunks.push(chunk);
          probeBytes += chunk.length;
          if (probeBytes >= 320 * 1024 || (Date.now() - connectedAt > 1500 && probeBytes >= 64 * 1024)) {
            probeDone = true;
            const buf = Buffer.concat(probeChunks);
            probeChunks = [];
            this._probeIngestSpec(buf, socket);
          }
        }
        for (const [sid, entry] of this._ingestPipes) {
          const pipe = entry?.stream;
          if (!pipe || pipe.destroyed || !pipe.writable) {
            this._ingestPipes.delete(sid);
            continue;
          }
          if (pipe.writableLength > 8 * 1024 * 1024) {
            entry.synced = false;
            entry.attachAt = Date.now();
            continue;
          }
          let out = chunk;
          if (!entry.synced) {
            let off = this._findMpegTsPatOffset(chunk);
            if (off < 0 && (Date.now() - (entry.attachAt || 0) > 2200)) {
              off = this._findMpegTsSyncOffset(chunk);
            }
            if (off < 0) continue;
            entry.synced = true;
            if (off > 0) out = chunk.subarray(off);
          }
          try { pipe.write(out); } catch {}
        }
      });

      const onEnd = () => {
        if (this.robloxIngestSocket !== socket) return;
        const hadData = this.robloxIngestState.totalBytes > 0;
        probeDone = true;
        probeChunks = [];
        this.robloxIngestSocket = null;
        this.robloxIngestState = {
          connected: false,
          remoteIp: '',
          kbps: 0,
          totalBytes: this.robloxIngestState.totalBytes,
          connectedAt: null,
          streamSpec: null
        };
        for (const [, entry] of this._ingestPipes) {
          try { entry?.stream?.end?.(); } catch {}
        }
        this._ingestPipes.clear();
        console.log('[RobloxIngest] Captura PC desconectada.');
        this.emit('roblox_ingest', this.getRobloxIngestStatus());
        if (hadData) {
          setTimeout(() => {
            if (this.robloxIngestState.connected) return;
            for (const inst of this.streams.values()) {
              if (inst.config?.mode === 'roblox_live' && ['checking', 'starting', 'running', 'reconnecting'].includes(inst.status)) {
                inst.addLog('info', 'Captura de Roblox cerrada; finalizando el directo automáticamente.');
                this.stopStream(inst.id).catch(() => {});
              }
            }
          }, 2500).unref?.();
        }
      };
      socket.once('close', onEnd);
      socket.once('error', onEnd);
    });

    this.robloxIngestServer.on('error', (err) => {
      console.warn(`[RobloxIngest] Error escuchando :${this.robloxIngestPort}: ${err.message}`);
    });
    this.robloxIngestServer.listen(this.robloxIngestPort, '0.0.0.0', () => {
      console.log(`[RobloxIngest] Escuchando captura directa de Roblox en 0.0.0.0:${this.robloxIngestPort}`);
    });

    this._ingestMeterTimer = setInterval(() => {
      if (!this.robloxIngestState.connected) return;
      const kbps = Math.round((this._ingestBytesWindow * 8) / 1000);
      this._ingestBytesWindow = 0;
      this.robloxIngestState.kbps = kbps;
      this.emit('roblox_ingest', this.getRobloxIngestStatus());
    }, 1000);
    this._ingestMeterTimer.unref?.();
  }

  stopRobloxIngestServer() {
    if (this._ingestMeterTimer) {
      clearInterval(this._ingestMeterTimer);
      this._ingestMeterTimer = null;
    }
    this._ingestPipes.clear();
    if (this.robloxIngestSocket) {
      try { this.robloxIngestSocket.destroy(); } catch {}
      this.robloxIngestSocket = null;
    }
    if (this.robloxIngestServer) {
      try { this.robloxIngestServer.close(); } catch {}
      this.robloxIngestServer = null;
    }
  }

  setAlertProvider(provider) {
    this.alertProvider = provider;
  }

  playTtsOnStream(streamId, audioPath, { volumePct = 90, duckMusicPct = 35 } = {}) {
    let count = 0;
    for (const s of this.streams.values()) {
      if (!['running', 'starting'].includes(s.status)) continue;
      if (streamId && streamId !== 'all' && s.id !== streamId) continue;
      if (s.activeAudioMixer?.playOverlayAudio) {
        if (s.activeAudioMixer.playOverlayAudio(audioPath, { volumePct, duckMusicPct })) {
          count += 1;
        }
      }
    }
    return count;
  }

  async cleanupStaleSessions() {
    try {
      if (this.tiktokRunner) {
        const { stdout } = await this.tiktokRunner(['--cleanup-stale'], 15000);
        const res = JSON.parse(stdout.trim() || '{}');
        if (Array.isArray(res.cleaned) && res.cleaned.length > 0) {
          console.log(`[StreamManager] Sesiones huérfanas limpiadas al arranque: ${res.cleaned.join(', ')}`);
        }
      }
    } catch {}

    // Limpiar archivos residuales en donations/ que no correspondan a slots activos
    try {
      if (fs.existsSync(DONATIONS_DIR)) {
        const cleanedFiles = [];
        for (const entry of fs.readdirSync(DONATIONS_DIR)) {
          const id = entry.replace(/\.txt(\.tmp)?$/, '');
          if (!this.streams.has(id)) {
            try {
              fs.unlinkSync(path.join(DONATIONS_DIR, entry));
              cleanedFiles.push(entry);
            } catch {}
          }
        }
        if (cleanedFiles.length > 0) {
          console.log(`[StreamManager] Archivos residuales en donations/ eliminados: ${cleanedFiles.join(', ')}`);
        }
      }
      if (fs.existsSync(ALERTS_CACHE_DIR)) {
        for (const entry of fs.readdirSync(ALERTS_CACHE_DIR)) {
          if (!/^live-\d+_alert\.txt(\.tmp)?$/.test(entry)) continue;
          const id = entry.replace(/_alert\.txt(\.tmp)?$/, '');
          if (!this.streams.has(id)) {
            try { fs.unlinkSync(path.join(ALERTS_CACHE_DIR, entry)); } catch {}
          }
        }
      }
    } catch {}
  }

  _isPortFree(port) {
    return new Promise((resolve) => {
      const sock = net.connect({ host: this.tiktokProxyHost || '127.0.0.1', port });
      const timer = setTimeout(() => {
        sock.destroy();
        resolve({ free: false, timedOut: true });
      }, 200);
      sock.once('connect', () => {
        clearTimeout(timer);
        sock.destroy();
        resolve({ free: false, timedOut: false });
      });
      sock.once('error', (err) => {
        clearTimeout(timer);
        sock.destroy();
        const free = err.code === 'ECONNREFUSED' || err.code === 'EHOSTUNREACH' || err.code === 'ENETUNREACH';
        resolve({ free, timedOut: false });
      });
    });
  }

  _allocatePort() {
    return this._allocatePortAsync();
  }

  async _allocatePortAsync() {
    const usedPorts = new Set(this._pendingPorts);
    for (const s of this.streams.values()) {
      if (s.listenPort != null && ['checking', 'starting', 'running', 'reconnecting', 'stopping'].includes(s.status)) {
        usedPorts.add(s.listenPort);
      }
    }
    let consecutiveTimeouts = 0;
    for (let port = 19350; port < 19450; port++) {
      if (usedPorts.has(port) || this._pendingPorts.has(port)) continue;
      const probe = await this._isPortFree(port);
      if (probe.free) {
        if (!this._pendingPorts.has(port)) {
          this._pendingPorts.add(port);
          return port;
        }
      }
      if (probe.timedOut) {
        consecutiveTimeouts += 1;
        if (consecutiveTimeouts >= 2) {
          throw new Error(`La red del proxy SEI (${this.tiktokProxyHost || '127.0.0.1'}) no responde para asignar puerto.`);
        }
      } else {
        consecutiveTimeouts = 0;
      }
    }
    throw new Error('No hay puertos RTMP locales disponibles.');
  }

  async createAndStartStream(config, account) {
    // Evitar duplicar exactamente la misma cuenta (primaria o Simulcast) en 2 streams activos o en arranque simultáneo
    const extraIds = Array.isArray(config?.extraAccountIds) ? config.extraAccountIds.filter(Boolean) : [];
    const requestedIds = [account.id, ...extraIds];
    for (const rid of requestedIds) {
      if (this._pendingAccountIds.has(rid)) {
        throw new Error(`La cuenta "${account.name}" (o destino Simulcast) ya está iniciando una transmisión.`);
      }
      for (const s of this.streams.values()) {
        const sExtras = Array.isArray(s.config?.extraAccountIds) ? s.config.extraAccountIds : [];
        if (
          (s.config?.accountId === rid || s.accountInfo?.id === rid || sExtras.includes(rid)) &&
          ['checking', 'starting', 'running', 'reconnecting', 'stopping'].includes(s.status)
        ) {
          throw new Error(`La cuenta "${account.name}" (o destino Simulcast) ya está transmitiendo en el slot ${s.id}.`);
        }
      }
    }

    for (const rid of requestedIds) this._pendingAccountIds.add(rid);
    const id = `live-${this.nextIdNum++}`;
    let listenPort = null;
    let instance;
    try {
      listenPort = account.platform === 'tiktok' ? await this._allocatePort() : null;
      instance = new StreamInstance({
        id,
        listenPort,
        vaapiSupported: this.vaapiSupported,
        tiktokRunner: this.tiktokRunner,
        tiktokProxyHost: this.tiktokProxyHost,
        alertProvider: this.alertProvider,
        ingestProvider: this.getIngestProvider(),
        ensureVpnReady: this.ensureVpnReady
      });
      instance.accountInfo = account;

      instance.on('status', (summary) => {
        if (!instance.isDestroyed && this.streams.has(id)) {
          this.emit('stream_status', summary);
        }
      });
      instance.on('stats', (payload) => {
        if (!instance.isDestroyed && this.streams.has(id)) {
          this.emit('stream_stats', payload);
        }
      });
      instance.on('log', (entry) => {
        if (!instance.isDestroyed && this.streams.has(id)) {
          this.emit('stream_log', entry);
        }
      });
      instance.on('game_tts', (payload) => {
        if (!instance.isDestroyed && this.streams.has(id)) {
          this.emit('game_tts', payload);
        }
      });

      this.streams.set(id, instance);
      try {
        await instance.start(config, account);
      } catch (err) {
        this.streams.delete(id);
        this.emit('stream_removed', { id });
        await instance.destroy();
        throw err;
      }
      return instance.getSummary();
    } finally {
      for (const rid of requestedIds) this._pendingAccountIds.delete(rid);
      if (listenPort !== null) {
        this._pendingPorts.delete(listenPort);
      }
    }
  }

  async stopAll() {
    await Promise.allSettled(
      Array.from(this.streams.values()).map((s) => s.stop())
    );
  }

  async stopStream(id) {
    const s = this.streams.get(id);
    if (!s) throw new Error('Transmisión no encontrada.');
    return await s.stop();
  }

  async removeStream(id) {
    const s = this.streams.get(id);
    if (!s) throw new Error('Transmisión no encontrada.');
    // Bloquear de inmediato cualquier evento futuro (evita tarjetas fantasma en SSE)
    s.isDestroyed = true;
    this.streams.delete(id);
    this.emit('stream_removed', { id });
    await s.destroy();
    return { removed: true, id };
  }

  updateDonation(id, updates) {
    const s = this.streams.get(id);
    if (!s) throw new Error('Transmisión no encontrada.');
    return s.updateDonationLive(updates);
  }

  updateDanceConfig(id, patch) {
    const s = this.streams.get(id);
    if (!s) throw new Error('Transmisión no encontrada.');
    return s.updateDanceConfigLive(patch);
  }

  async updateLiveGoal(id, patch) {
    const s = this.streams.get(id);
    if (!s) throw new Error('Transmisión no encontrada.');
    return await s.updateLiveGoal(patch);
  }

  recordStreamInteraction(id, ev) {
    const s = this.streams.get(id);
    if (!s) return false;
    return s.recordLiveInteraction(ev);
  }

  sendDanceEvent(id, payload) {
    const s = this.streams.get(id);
    if (!s) return false;
    return s.sendDanceEvent(payload);
  }

  isAccountInUse(accountId) {
    if (this._pendingAccountIds.has(accountId)) return true;
    for (const s of this.streams.values()) {
      const extras = Array.isArray(s.config?.extraAccountIds) ? s.config.extraAccountIds : [];
      if (
        (s.config?.accountId === accountId || s.accountInfo?.id === accountId || extras.includes(accountId)) &&
        ['checking', 'starting', 'running', 'reconnecting', 'stopping'].includes(s.status)
      ) {
        return true;
      }
    }
    return false;
  }

  getActiveStreamCount() {
    let n = 0;
    for (const s of this.streams.values()) {
      if (['checking', 'starting', 'running', 'reconnecting', 'stopping'].includes(s.status)) n += 1;
    }
    return n;
  }

  listStreams() {
    return Array.from(this.streams.values()).map((s) => s.getSummary());
  }

  getStream(id) {
    return this.streams.get(id) || null;
  }

  getStreamLogs(id) {
    const s = this.streams.get(id);
    return s ? s.getLogs() : [];
  }

  _readProcStat() {
    try {
      const line = fs.readFileSync('/proc/stat', 'utf-8').split('\n')[0] || '';
      const nums = line.trim().split(/\s+/).slice(1).map(Number);
      if (nums.length < 4 || nums.some(Number.isNaN)) return null;
      const idle = nums[3] + (nums[4] || 0);
      const total = nums.reduce((a, b) => a + b, 0);
      return { idle, total };
    } catch {
      return null;
    }
  }

  _sampleCpuPct() {
    const cur = this._readProcStat();
    if (!cur || !this.prevCpuSample) {
      this.prevCpuSample = cur;
      const load1 = os.loadavg()[0] || 0;
      const cpuCount = os.cpus().length || 8;
      return Math.min(100, Math.round((load1 / cpuCount) * 100));
    }
    const dTotal = cur.total - this.prevCpuSample.total;
    const dIdle = cur.idle - this.prevCpuSample.idle;
    this.prevCpuSample = cur;
    if (dTotal <= 0) return 0;
    return Math.max(0, Math.min(100, Math.round(((dTotal - dIdle) / dTotal) * 100)));
  }

  _readRapidApiQuota(quotaFile = QUOTA_FILE) {
    try {
      if (!fs.existsSync(quotaFile)) return null;
      const raw = JSON.parse(fs.readFileSync(quotaFile, 'utf-8'));
      const limit = raw.limit !== undefined && raw.limit !== '' ? Number(raw.limit) : null;
      const remaining = raw.remaining !== undefined && raw.remaining !== '' ? Number(raw.remaining) : null;
      const used = raw.used !== undefined && raw.used !== ''
        ? Number(raw.used)
        : (Number.isFinite(limit) && Number.isFinite(remaining) ? Math.max(0, limit - remaining) : null);
      const updated = raw.updated ? Number(raw.updated) : null;
      const rawReset = raw.reset !== undefined && raw.reset !== '' ? Number(raw.reset) : null;
      const resetEpoch = Number.isFinite(rawReset) && rawReset > 0
        ? (rawReset > 100000000 ? rawReset : (updated ? updated + rawReset : null))
        : null;
      const pctLeft = (Number.isFinite(limit) && limit > 0 && Number.isFinite(remaining))
        ? Math.round((remaining / limit) * 100)
        : null;
      const ecoMode = Number.isFinite(remaining)
        ? (remaining <= 1000 || (Number.isFinite(limit) && limit > 0 && (remaining / limit) < 0.15))
        : false;
      return {
        limit,
        remaining,
        used,
        updated,
        resetEpoch,
        pctLeft,
        ecoMode
      };
    } catch {
      return null;
    }
  }

  syncRobloxAudioToActiveStreams(audioPatch = {}) {
    let updated = 0;
    for (const inst of this.streams.values()) {
      if (inst.config?.mode === 'roblox_live' && ['checking', 'starting', 'running', 'reconnecting'].includes(inst.status)) {
        if (inst.updateRobloxAudioLive(audioPatch)) {
          updated += 1;
        }
      }
    }
    return updated;
  }

  getSystemMetrics() {
    const totalMem = os.totalmem();
    const freeMem = os.freemem();
    const usedMem = totalMem - freeMem;
    const load1 = os.loadavg()[0] || 0;
    const activeCount = Array.from(this.streams.values()).filter((s) =>
      ['running', 'starting', 'checking', 'reconnecting'].includes(s.status)
    ).length;

    let tempC = null;
    try {
      const files = fs.readdirSync('/sys/class/thermal').filter((f) => f.startsWith('thermal_zone'));
      let maxT = 0;
      for (const f of files) {
        const val = parseInt(fs.readFileSync(`/sys/class/thermal/${f}/temp`, 'utf-8').trim(), 10);
        if (!Number.isNaN(val) && val > maxT && val < 120000) maxT = val;
      }
      if (maxT > 0) tempC = Math.round(maxT / 1000);
    } catch {}

    return {
      vaapiSupported: this.vaapiSupported,
      activeStreams: activeCount,
      totalStreams: this.streams.size,
      load1: Number(load1.toFixed(2)),
      cpuApproxPct: this._sampleCpuPct(),
      ramUsedGb: (usedMem / 1024 ** 3).toFixed(1),
      ramTotalGb: (totalMem / 1024 ** 3).toFixed(1),
      tempC,
      rapidApiQuota: this._readRapidApiQuota()
    };
  }
}
