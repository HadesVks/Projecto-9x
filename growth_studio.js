import crypto from 'crypto';
import dns from 'dns/promises';
import { execFile } from 'child_process';
import { EventEmitter } from 'events';
import fs from 'fs';
import net from 'net';
import path from 'path';
import { fileURLToPath } from 'url';
import util from 'util';
import { DONATION_STYLES } from './stream_engine.js';
import { atomicWriteFileSync, cleanHandle, wrapText } from './utils.js';

const execFileAsync = util.promisify(execFile);
const __filename = fileURLToPath(import.meta.url);
const __dirname = path.dirname(__filename);

const CLIPS_DIR = path.join(__dirname, 'growth_clips');
const CLIPS_INDEX_PATH = path.join(CLIPS_DIR, 'clips_index.json');
const PUBLISH_HISTORY_PATH = path.join(CLIPS_DIR, 'publish_history.json');
const ACTIVITY_LOG_PATH = path.join(CLIPS_DIR, 'activity_log.json');
const FONT_PATH = '/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf';
const VAAPI_DEVICE = '/dev/dri/renderD128';
const LLM_ENDPOINT = process.env.P9X_LLM_ENDPOINT || 'http://127.0.0.1:11434/v1/chat/completions';
const V5_BASE_DIR = '/home/hades/youtube_shorts_basura';
const V5_SCRIPTS_DIR = path.join(V5_BASE_DIR, 'scripts');
const V5_DIRECTOR_SCRIPT = path.join(V5_SCRIPTS_DIR, 'ai_viral_director.py');
const TIKTOK_STORY_SCRIPT = path.join(__dirname, 'tiktok_story_engine.py');
const TIKTOK_CDRAMA_SCRIPT = path.join(__dirname, 'tiktok_cdrama_engine.py');
const CLIP_DUB_SFX_SCRIPT = path.join(__dirname, 'clip_dub_sfx_engine.py');
const V5_PROFILES = ['hades', 'angel', 'itskacks'];
const MAX_SAVED_CLIPS = 30;
const MAX_PUBLISH_HISTORY = 120;
const MAX_ACTIVITY_LOGS = 60;
const STUDIO_AUDIT_INTERVAL_MS = 4 * 60 * 60 * 1000;
const STUDIO_AUDIT_RETRY_BACKOFF_MS = 30 * 60 * 1000;

export const NICHE_DEFAULT_TOPICS = {
  gaming: ['gta 5 insane stunts fails compilation', 'minecraft hardcore clutch moments', 'roblox doors scary gameplay moments', 'free fire highlights epicos'],
  humor: ['instant karma funny fails compilation', 'unexpected plot twist comedy moments', 'comedia viral momentos graciosos'],
  curiosidades: ['curiosidades sorprendentes ciencia espacio', 'datos curiosos historia que no sabias', 'secretos ocultos videojuegos'],
  entretenimiento: ['momentos epicos increibles compilacion', 'top momentos inesperados virales', 'videos satisfactorios increibles'],
  deportes: ['goles imposibles futbol compilacion', 'jugadas epicas deportes momentos', 'atajadas imposibles futbol'],
  tecnologia: ['gadgets futuristas tecnologia increible', 'inteligencia artificial experimentos sorprendentes'],
  misterio: ['misterios sin resolver datos reales', 'historias reales inexplicables misterio', 'lugares prohibidos secretos'],
  motivacion: ['frases disciplina mentalidad ganadora', 'historias superacion exito'],
  musica: ['drops musicales epicos en vivo', 'musicos callejeros talento increible']
};

export function stripNonBmpForDrawtext(text = '') {
  return String(text || '')
    .replace(/[\uD800-\uDBFF][\uDC00-\uDFFF]/g, '')
    .replace(/[\uFE0E\uFE0F\u200D]/g, '')
    .replace(/\s+/g, ' ')
    .trim();
}

export function extractYouTubeVideoId(rawUrl = '') {
  const s = String(rawUrl || '').trim();
  if (!s) return '';
  try {
    const u = new URL(s);
    const host = u.hostname.toLowerCase();
    if (host === 'youtu.be') {
      const id = u.pathname.replace(/^\/+/, '').split('/')[0] || '';
      return /^[a-zA-Z0-9_-]{11}$/.test(id) ? id : s;
    }
    const v = u.searchParams.get('v');
    if (v && /^[a-zA-Z0-9_-]{11}$/.test(v)) return v;
    const parts = u.pathname.split('/').filter(Boolean);
    if ((parts[0] === 'shorts' || parts[0] === 'live' || parts[0] === 'embed') && /^[a-zA-Z0-9_-]{11}$/.test(parts[1] || '')) {
      return parts[1];
    }
  } catch {}
  return s;
}

export function getLocalDateKey(date = new Date()) {
  const y = date.getFullYear();
  const m = String(date.getMonth() + 1).padStart(2, '0');
  const d = String(date.getDate()).padStart(2, '0');
  return `${y}-${m}-${d}`;
}

export function isWithinActiveHours(startHour = 8, endHour = 23, now = new Date()) {
  const s = Math.max(0, Math.min(23, Number(startHour) || 0));
  const e = Math.max(0, Math.min(23, Number(endHour) || 23));
  const h = now.getHours();
  if (s <= e) return h >= s && h <= e;
  // Ventana nocturna que cruza medianoche (ej. 20 -> 4)
  return h >= s || h <= e;
}

export function computeNextRunAt(autopilot = {}, nowMs = Date.now(), { applyJitter = false } = {}) {
  if (!autopilot || !autopilot.enabled) return null;
  const now = new Date(nowMs);
  const todayKey = getLocalDateKey(now);
  const baseMin = Math.max(15, Number(autopilot.minIntervalMin) || 180);
  const jitter = applyJitter ? Math.max(0, Math.min(60, Number(autopilot.jitterMin) || 0)) : 0;
  const jitterOffsetMin = jitter > 0 ? Math.round((Math.random() * 2 - 1) * jitter) : 0;
  const minIntervalMs = Math.max(15, baseMin + jitterOffsetMin) * 60 * 1000;
  const videosPerDay = Math.max(1, Number(autopilot.videosPerDay) || 3);
  const uploadsToday = autopilot.uploadsTodayDate === todayKey ? (Number(autopilot.uploadsToday) || 0) : 0;
  const activeDays = Array.isArray(autopilot.activeDays) && autopilot.activeDays.length
    ? autopilot.activeDays.map(Number)
    : [0, 1, 2, 3, 4, 5, 6];

  const startH = Math.max(0, Math.min(23, Number(autopilot.activeHoursStart) || 8));
  const endH = Math.max(0, Math.min(23, Number(autopilot.activeHoursEnd) || 23));

  let candidateMs = nowMs;
  if (uploadsToday >= videosPerDay) {
    const tomorrow = new Date(now);
    tomorrow.setDate(tomorrow.getDate() + 1);
    tomorrow.setHours(startH, 5 + (jitter > 0 ? Math.floor(Math.random() * Math.min(20, jitter)) : 0), 0, 0);
    candidateMs = tomorrow.getTime();
  } else {
    const lastTs = Math.max(
      Date.parse(autopilot.lastUploadAt || 0) || 0,
      Date.parse(autopilot.lastRunAt || 0) || 0
    );
    if (lastTs > 0) {
      candidateMs = Math.max(nowMs, lastTs + minIntervalMs);
    }
  }

  let candDate = new Date(candidateMs);
  if (!isWithinActiveHours(startH, endH, candDate)) {
    const nextWindow = new Date(candDate);
    if (startH <= endH) {
      if (candDate.getHours() > endH) {
        nextWindow.setDate(nextWindow.getDate() + 1);
      }
      nextWindow.setHours(startH, 5, 0, 0);
    } else {
      nextWindow.setHours(startH, 5, 0, 0);
    }
    candidateMs = Math.max(candidateMs, nextWindow.getTime());
    candDate = new Date(candidateMs);
  }

  for (let i = 0; i < 7; i++) {
    if (activeDays.includes(candDate.getDay())) break;
    candDate.setDate(candDate.getDate() + 1);
    candDate.setHours(startH, 5, 0, 0);
    candidateMs = candDate.getTime();
  }
  return new Date(candidateMs).toISOString();
}

export function computeGrowthAnalytics(target, publishHistory = []) {
  const cur = Math.max(0, Number(target?.currentFollowers) || 0);
  const start = Math.max(0, Number(target?.startFollowers) || 0);
  const goal = Math.max(100, Number(target?.goalFollowers) || 1000);
  const remaining = Math.max(0, goal - cur);
  const history = Array.isArray(target?.followerHistory) ? target.followerHistory : [];

  let followersPerDay = 0;
  if (history.length >= 2) {
    const first = history[0];
    const last = history[history.length - 1];
    const dtDays = (Date.parse(last.ts) - Date.parse(first.ts)) / 86400000;
    const gained = (Number(last.followers) || 0) - (Number(first.followers) || 0);
    if (dtDays >= 0.04 && gained > 0) {
      followersPerDay = Number((gained / Math.max(dtDays, 0.25)).toFixed(1));
    }
  }
  if (followersPerDay <= 0 && cur > start && target?.createdAt) {
    const ageDays = Math.max(1, (Date.now() - Date.parse(target.createdAt)) / 86400000);
    followersPerDay = Number(((cur - start) / ageDays).toFixed(1));
  }

  const etaDays = (remaining > 0 && followersPerDay > 0)
    ? Math.ceil(remaining / followersPerDay)
    : (remaining === 0 ? 0 : null);
  const etaDate = etaDays !== null
    ? new Date(Date.now() + etaDays * 86400000).toISOString()
    : null;

  const weekCutoff = Date.now() - 7 * 86400000;
  const targetPosts = publishHistory.filter((p) => p.targetId === target?.id || (target?.handle && p.targetHandle === target.handle));
  const uploadsLast7d = targetPosts.filter((p) => Date.parse(p.publishedAt || 0) >= weekCutoff).length;
  const topicCounts = new Map();
  for (const p of targetPosts) {
    const t = String(p.topic || '').trim();
    if (!t) continue;
    topicCounts.set(t, (topicCounts.get(t) || 0) + 1);
  }
  const topTopics = Array.from(topicCounts.entries())
    .sort((a, b) => b[1] - a[1])
    .slice(0, 4)
    .map(([topic, count]) => ({ topic, count }));

  return {
    gainedTotal: cur - start,
    remaining,
    followersPerDay,
    etaDays,
    etaDate,
    uploadsLast7d,
    totalRecordedUploads: targetPosts.length,
    topTopics
  };
}

fs.mkdirSync(CLIPS_DIR, { recursive: true });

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
    return clean === '::' || clean === '::1' || clean.startsWith('fc') || clean.startsWith('fd') || /^fe[89ab]/.test(clean);
  }
  return true;
}

export async function assertSafeMediaSourceUrl(rawUrl) {
  const trimmed = String(rawUrl || '').trim();
  if (!trimmed || trimmed.startsWith('-')) {
    throw new Error('URL de video origen inválida.');
  }
  let parsed;
  try {
    parsed = new URL(trimmed);
  } catch {
    throw new Error('URL inválida (usa https://www.youtube.com/watch?v=... o similar).');
  }
  if (!['http:', 'https:'].includes(parsed.protocol)) {
    throw new Error('Solo se permiten URLs http:// o https://.');
  }
  const host = parsed.hostname.toLowerCase();
  if (!host || host === 'localhost' || host.endsWith('.local') || host.endsWith('.internal')) {
    throw new Error('Host no permitido por seguridad.');
  }
  if (net.isIP(host)) {
    if (isPrivateIp(host)) throw new Error('IP privada/interna bloqueada.');
    return parsed.toString();
  }
  const addrs = await dns.lookup(host, { all: true });
  if (!addrs?.length || addrs.some((a) => isPrivateIp(a.address))) {
    throw new Error('El dominio resuelve a una red privada o inválida.');
  }
  return parsed.toString();
}

function cleanAiText(raw = '') {
  let out = String(raw || '');
  const endTag = out.indexOf('</think>');
  if (endTag !== -1 && !out.slice(0, endTag).includes('<think>')) {
    out = out.slice(endTag + 8);
  }
  out = out.replace(/<think>[\s\S]*?<\/think>/gi, '').replace(/<think>[\s\S]*$/gi, '');
  return out.trim();
}

const FYP_BAIT_RE = /(?:s[ií]gue(?:me|nos|lo)?\s+(?:a\s+@[\w.-]+\s+)?para\s+(?:llegar\s+a\s+1k|activar\s+live|desbloquear\s+live|la\s+parte\s*2)[^.!?\n]*[.!?]?|llegar\s+a\s+1k\s+y\s+activar\s+live[^.!?\n]*[.!?]?|parte\s*2\s+en\s+(?:live|vivo)[^.!?\n]*[.!?]?|follow\s+(?:to\s+)?unlock\s+live[^.!?\n]*[.!?]?|suscr[ií]bete\s+y\s+activa\s+la\s+campanita[^.!?\n]*[.!?]?|suscr[ií]bete\s+para\s+m[aá]s[^.!?\n]*[.!?]?)/gi;

const SPANGLISH_CORRUPTION_RE = /\b(el\s+car|se\s+ca[ií]o|te\s+inscrib[ií]s|the\s+game|what\s+happened|subscribe\s+now|click\s+here|watch\s+until)\b/i;

const BOT_TELL_PATTERNS = [
  /tensi[oó]n(?:\s+(?:cr[ií]tica|m[aá]xima|extrema|alta|al))?\s*[:=]?\s*\d{0,3}\s*%?/gi,
  /(?<![\p{L}\p{N}_])#?(?:suspense|suspenso)(?:[\s_-]*(?:score|level|nivel))(?:\s*[:=]\s*\d{1,3}\s*%?)?(?![\p{L}\p{N}_])/giu,
  /(?<![\p{L}\p{N}_])#?(?:suspense|suspenso)\s*[:=]\s*\d{1,3}\s*%?(?![\p{L}\p{N}_])/giu,
  /(?<![\p{L}\p{N}_])#?(?:suspense|suspenso)\s+\d{1,3}\s*%/giu,
  /(?<![\p{L}\p{N}_])#?tension[_]?tag(?![\p{L}\p{N}_])/giu,
  /momento\s+[eé]pico\s*#\s*\d*/gi,
  /punto\s+de\s+quiebre/gi,
  /momento\s+decisivo/gi,
  /\bantes\s*:\s*[^.!?\n]*[.!?]?/gi,
  /contin[uú]a\s+en\s+la\s+parte(?:\s+\d+)?[.!?]?/gi,
  /historia\s+completa\s+en\s+el\s+perfil[.!?]?/gi,
  /(?<![\p{L}\p{N}_])#?(?:hybrid_)?remotion(?![\p{L}\p{N}_])/giu,
  /(?<![\p{L}\p{N}_])#?ffmpeg_fast(?![\p{L}\p{N}_])/giu,
  /(?<![\p{L}\p{N}_])(?:generad[oa]\s+(?:con|por)\s+(?:ia|ai)|inteligencia\s+artificial)(?![\p{L}\p{N}_])/giu,
  /(?<![\p{L}\p{N}_])#?(?:ai|ia)(?![\p{L}\p{N}_])/giu,
  /(?<![\p{L}\p{N}_])#?piloto(?:\s+autom[aá]tico)?(?![\p{L}\p{N}_])/giu,
  /(?<![\p{L}\p{N}_])#?autopilot(?![\p{L}\p{N}_])/giu,
  /\b\d{1,3}\s*%/g,
  /%/g
];

const FORBIDDEN_HASHTAG_RE = /^#(?:shorts|youtubeshorts|ai|ia|remotion|hybrid_remotion|ffmpeg_fast|piloto|pilotoautomatico|autopilot|bot|tension|suspensescore|tensiontag)$/i;

// Garantiza que ningún rastro de metadatos internos (score, motor, badges robóticos) llegue a TikTok.
export function scrubBotTells(rawText = '') {
  let out = String(rawText || '');
  for (const re of BOT_TELL_PATTERNS) out = out.replace(re, ' ');
  out = out.replace(/\b(parte|part|pt\.?|ep\.?|cap\.?)\s*(\d+)\s*\/\s*\d+/gi, (_, lbl, num) => {
    const norm = lbl.toLowerCase() === 'parte' ? 'Parte' : lbl;
    return `${norm} ${num}`;
  });
  return out
    .replace(/\(\s*\)|\[\s*\]/g, ' ')
    .replace(/(?:^|\s)[|•·—–-](?:\s*[|•·—–-])+(?=\s|$)/g, ' ')
    .replace(/\s+([,.;:!?])/g, '$1')
    .replace(/\s{2,}/g, ' ')
    .replace(/^[\s\-—–•|:·,;.]+|[\s\-—–•|:·]+$/g, '')
    .trim();
}

export function sanitizeTikTokHashtags(rawTags = [], fallbackTags = [], maxCount = 5) {
  const seen = new Set();
  const out = [];
  const push = (raw) => {
    const cleaned = `#${String(raw || '').trim().replace(/^#+/, '').replace(/[^a-zA-Z0-9áéíóúñÁÉÍÓÚÑ_]/g, '')}`;
    if (cleaned.length < 3 || cleaned.length > 28) return;
    if (FORBIDDEN_HASHTAG_RE.test(cleaned)) return;
    const key = cleaned.toLowerCase();
    if (seen.has(key)) return;
    seen.add(key);
    out.push(cleaned);
  };
  for (const t of (Array.isArray(rawTags) ? rawTags : [])) push(t);
  if (out.length === 0) {
    for (const t of (Array.isArray(fallbackTags) ? fallbackTags : [])) push(t);
  }
  return out.slice(0, maxCount);
}

export function sanitizeTikTokCaptionText(rawText = '', { handle = '' } = {}) {
  let out = String(rawText || '').replace(/[\r\n]+/g, ' ').trim();
  if (!out) return '';
  const cleanH = cleanHandle(handle);
  if (cleanH) {
    out = out.replace(new RegExp(`(?<!\\w)@${cleanH.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')}\\b`, 'gi'), '');
  }
  out = out
    .replace(FYP_BAIT_RE, '')
    .replace(/(?<!\w)#(?:youtubeshorts|shorts)\b/gi, '');
  return scrubBotTells(out);
}

export function buildCleanTikTokUploadPayload(clip = {}, { handle = '' } = {}) {
  const cleanLine = (ln) => sanitizeTikTokCaptionText(ln, { handle });
  const rawPost = String(clip?.postText || '').trim();
  let finalPostText = '';
  if (rawPost) {
    finalPostText = rawPost
      .split('\n')
      .map((ln) => (ln.trim() ? cleanLine(ln) : ''))
      .join('\n')
      .replace(/\n{3,}/g, '\n\n')
      .trim();
  }
  if (!finalPostText) {
    const cleanCap = cleanLine(clip?.caption || '');
    const cleanTags = sanitizeTikTokHashtags(clip?.hashtags || [], [], 5);
    finalPostText = [cleanCap, cleanTags.join(' ')].filter(Boolean).join('\n\n').trim();
  }
  const playlistName = cleanLine(clip?.seriesTitle || '').slice(0, 60).trim();
  return { caption: finalPostText, playlistName };
}

export function looksCorruptedOrSpanglish(text = '', aiLanguage = 'es') {
  const s = String(text || '').trim();
  if (!s) return true;
  if (String(aiLanguage || 'es').toLowerCase() === 'es') {
    if (SPANGLISH_CORRUPTION_RE.test(s)) return true;
    const words = s.toLowerCase().split(/\s+/);
    const enHits = words.filter((w) => ['the', 'when', 'this', 'that', 'you', 'would', 'what', 'follow', 'watch', 'before'].includes(w)).length;
    if (words.length >= 5 && enHits >= 3) return true;
  }
  return false;
}

export function buildFallbackTikTokPack({ sourceTitle = '', niche = 'gaming', targetHandle = '', aiLanguage = 'es' } = {}) {
  const isEn = String(aiLanguage || 'es').toLowerCase() === 'en';
  const titleClean = sanitizeTikTokCaptionText(
    String(sourceTitle || '').replace(/[#*_`|\r\n]+/g, ' ').trim(),
    { handle: targetHandle }
  );
  const rawHook = titleClean
    ? titleClean.split(/\s+/).slice(0, 6).join(' ').toUpperCase()
    : (isEn ? 'WAIT FOR THAT ENDING' : 'ESPERA A VER ESE FINAL');
  const hookText = rawHook.length > 44 ? `${rawHook.slice(0, 41).trim()}...` : rawHook;

  const nicheTags = {
    gaming: ['#gaming', '#clips', '#parati', '#gamer', '#fyp'],
    humor: ['#humor', '#comedia', '#parati', '#risa', '#fyp'],
    curiosidades: ['#curiosidades', '#sabiasque', '#parati', '#datos', '#fyp'],
    entretenimiento: ['#entretenimiento', '#clips', '#parati', '#momentos', '#fyp'],
    deportes: ['#deportes', '#futbol', '#parati', '#goles', '#fyp'],
    tecnologia: ['#tecnologia', '#tech', '#parati', '#gadgets', '#fyp'],
    misterio: ['#misterio', '#datos', '#parati', '#historias', '#fyp'],
    motivacion: ['#motivacion', '#disciplina', '#parati', '#mentalidad', '#fyp'],
    musica: ['#musica', '#temazo', '#parati', '#ritmo', '#fyp']
  };
  const tags = nicheTags[String(niche || '').toLowerCase()] || nicheTags.entretenimiento;

  const questionPool = isEn
    ? [
        'Would you have pulled that off? Comment below 👇',
        'Rate this moment from 1 to 10 🔥',
        'Did you see that ending coming? 👀',
        'Pure skill or pure luck? Drop your take 💬'
      ]
    : [
        '¿Tú hubieras reaccionado igual? Comenta abajo 👇',
        'Del 1 al 10, ¿qué puntaje le das a este momento? 🔥',
        'El final nadie se lo esperaba 👀 ¿Lo viste venir?',
        '¿Pura habilidad o pura suerte? Te leo en comentarios 💬'
      ];
  const seed = Math.abs(titleClean.split('').reduce((acc, ch) => ((acc * 31) + ch.charCodeAt(0)) | 0, 7));
  const ctaLine = questionPool[seed % questionPool.length];

  const caption = titleClean
    ? `${titleClean.slice(0, 88)} — ${ctaLine}`
    : ctaLine;
  return {
    hookText,
    caption,
    hashtags: tags,
    postText: `${caption}\n\n${tags.join(' ')}`,
    aiUsed: false
  };
}

export async function generateTikTokClipPackAI({
  sourceTitle = '',
  niche = 'gaming',
  targetHandle = '',
  aiLanguage = 'es',
  aiTone = 'viral'
} = {}) {
  const fallback = buildFallbackTikTokPack({ sourceTitle, niche, targetHandle, aiLanguage });
  const isEn = String(aiLanguage || 'es').toLowerCase() === 'en';
  const toneGuide = {
    viral: isEn ? 'high curiosity and instant 3-second hook' : 'máxima curiosidad y retención en los primeros 3 segundos',
    humor: isEn ? 'funny, witty and relatable' : 'divertido, ingenioso y con humor natural',
    suspenso: isEn ? 'suspenseful build-up to the ending' : 'suspenso intrigante hasta el final del video',
    debate: isEn ? 'thought-provoking question that sparks comments' : 'pregunta que genere debate genuino en comentarios',
    informativo: isEn ? 'surprising fact, clear and punchy' : 'dato sorprendente, claro y directo'
  }[String(aiTone || 'viral').toLowerCase()] || 'máxima curiosidad y retención';

  const prompt = isEn
    ? [
        'You are a TikTok organic For You feed strategist.',
        'Reply ONLY with valid JSON with keys: "hookText", "caption", "hashtags" (array of 5 hashtags with #).',
        'Strict rules (violating these causes FYP shadowban):',
        `- Tone: ${toneGuide}.`,
        '- hookText: 4 to 6 UPPERCASE catchy English words to overlay at the top for 4 seconds. No emojis.',
        '- caption: max 120 chars, natural conversational English, ending with a genuine question for comments.',
        '- FORBIDDEN: Never ask for follows, never mention 1K or LIVE, never use @mentions, never use #shorts.',
        '- hashtags: exactly 5 relevant niche + discovery hashtags (no #shorts).',
        `Source topic: "${String(sourceTitle || 'Epic gaming moment').slice(0, 140)}"`,
        `Niche: ${niche || 'gaming'}`
      ].join('\n')
    : [
        'Eres estratega de crecimiento orgánico para el feed Para Ti (FYP) de TikTok.',
        'Responde SOLO con JSON válido con las claves: "hookText", "caption", "hashtags" (array de 5 hashtags con #).',
        'Reglas estrictas (incumplirlas bloquea el video en Para Ti):',
        `- Tono: ${toneGuide}.`,
        '- Español latino 100% natural y gramaticalmente correcto (cero spanglish, cero errores de traducción).',
        '- hookText: 4 a 6 palabras EN MAYÚSCULAS muy llamativas para el inicio del video (sin emojis).',
        '- caption: máximo 120 caracteres, natural, cerrando con una pregunta corta para generar comentarios.',
        '- PROHIBIDO: No pidas seguidores, no menciones 1K ni activar LIVE, no uses @menciones ni #shorts.',
        '- hashtags: exactamente 5 hashtags cortos y relevantes del nicho (sin #shorts).',
        `Tema del clip: "${String(sourceTitle || 'Momento épico de gaming').slice(0, 140)}"`,
        `Nicho: ${niche || 'gaming'}`
      ].join('\n');

  try {
    const controller = new AbortController();
    const timer = setTimeout(() => controller.abort(), 45000);
    try {
      const resp = await fetch(LLM_ENDPOINT, {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        signal: controller.signal,
        body: JSON.stringify({
          model: 'local-model',
          messages: [{ role: 'user', content: prompt }],
          temperature: 0.72,
          max_tokens: 160
        })
      });
      if (!resp.ok) return fallback;
      const json = await resp.json();
      const raw = cleanAiText(json?.choices?.[0]?.message?.content || '');
      const m = raw.match(/\{[\s\S]*\}/);
      if (!m) return fallback;
      const parsed = JSON.parse(m[0]);
      const rawHook = sanitizeTikTokCaptionText(
        String(parsed.hookText || '').replace(/[\r\n"]+/g, ' ').trim(),
        { handle: targetHandle }
      ).slice(0, 56);
      const rawCap = sanitizeTikTokCaptionText(
        String(parsed.caption || '').replace(/[\r\n]+/g, ' ').trim(),
        { handle: targetHandle }
      ).slice(0, 180);

      const hookText = (!rawHook || looksCorruptedOrSpanglish(rawHook, aiLanguage)) ? fallback.hookText : rawHook;
      const caption = (!rawCap || rawCap.length < 12 || looksCorruptedOrSpanglish(rawCap, aiLanguage)) ? fallback.caption : rawCap;

      const rawTags = Array.isArray(parsed.hashtags) ? parsed.hashtags : fallback.hashtags;
      const hashtags = sanitizeTikTokHashtags(rawTags, [], 5);
      const finalTags = hashtags.length >= 2 ? hashtags : fallback.hashtags;
      return {
        hookText,
        caption,
        hashtags: finalTags,
        postText: `${caption}\n\n${finalTags.join(' ')}`,
        aiUsed: hookText !== fallback.hookText || caption !== fallback.caption
      };
    } finally {
      clearTimeout(timer);
    }
  } catch {
    return fallback;
  }
}

export function formatFunnelBannerText(target, template) {
  const tpl = String(template || '').trim() ||
    '🎮 ¡Únete a @{handle}! Nuevos clips gaming todos los días ({current}/{goal})';
  const current = Math.max(0, Number(target?.currentFollowers) || 0);
  const goal = Math.max(100, Number(target?.goalFollowers) || 1000);
  const remaining = Math.max(0, goal - current);
  if (target?.promoCta && target.promoCta.trim()) {
    return target.promoCta
      .replaceAll('{handle}', target.handle)
      .replaceAll('{current}', String(current))
      .replaceAll('{goal}', String(goal))
      .replaceAll('{remaining}', String(remaining));
  }
  return tpl
    .replaceAll('{handle}', target?.handle || 'cuenta')
    .replaceAll('{current}', String(current))
    .replaceAll('{goal}', String(goal))
    .replaceAll('{remaining}', String(remaining));
}

export class GrowthStudio extends EventEmitter {
  constructor({
    store,
    manager,
    alerts,
    discovery = null,
    tiktokRunner = null,
    vpnTikTokRunner = null,
    tiktokDirectRunner = null,
    vaapiSupported = false,
    enableSchedulers = false,
    cdramaQueuePath = null
  }) {
    super();
    this.store = store;
    this.manager = manager;
    this.alerts = alerts;
    this.discovery = discovery;
    this.tiktokRunner = tiktokRunner;
    this.vpnTikTokRunner = vpnTikTokRunner || tiktokRunner;
    this.tiktokDirectRunner = tiktokDirectRunner || tiktokRunner;
    this.vaapiSupported = Boolean(vaapiSupported);
    this._cdramaQueuePath = cdramaQueuePath || path.join(__dirname, 'data', 'cdrama_series_queue.json');
    this._persistLogs = Boolean(enableSchedulers);
    this.clips = this._loadClipsIndex();
    this.publishHistory = this._loadJsonArray(PUBLISH_HISTORY_PATH, MAX_PUBLISH_HISTORY);
    this.jobs = new Map();
    this.activityLogs = this._persistLogs ? this._loadJsonArray(ACTIVITY_LOG_PATH, MAX_ACTIVITY_LOGS) : [];
    this._syncThrottleTimer = null;
    this._schedulerTimer = null;
    this._pollerTimer = null;
    this._studioAuditTimer = null;
    this._activeRender = false;
    this._activeUpload = false;
    this._activeAutopilotTargetId = null;
    this._activePoll = false;
    this._activeStudioAudit = false;
    this._studioAuditAttemptAt = new Map();
    this._topicCursor = new Map();
    this._isDestroyed = false;
    this._wireAlertEvents();
    if (enableSchedulers) {
      this._startSchedulers();
    }
  }

  _loadJsonArray(filePath, maxItems = 60) {
    try {
      if (!fs.existsSync(filePath)) return [];
      const parsed = JSON.parse(fs.readFileSync(filePath, 'utf-8'));
      return Array.isArray(parsed) ? parsed.slice(0, maxItems) : [];
    } catch {
      return [];
    }
  }

  _savePublishHistory() {
    if (!this._persistLogs) return;
    try {
      atomicWriteFileSync(PUBLISH_HISTORY_PATH, JSON.stringify(this.publishHistory.slice(0, MAX_PUBLISH_HISTORY), null, 2), { mode: 0o600 });
    } catch {}
  }

  _saveActivityLogs() {
    if (!this._persistLogs) return;
    try {
      atomicWriteFileSync(ACTIVITY_LOG_PATH, JSON.stringify(this.activityLogs.slice(0, MAX_ACTIVITY_LOGS), null, 2), { mode: 0o600 });
    } catch {}
  }

  _recordPublishedItem(clip, { handle = '', visibility = 'public', followersAtPost = null } = {}) {
    const entry = {
      id: `pub_${Date.now().toString(36)}_${crypto.randomBytes(2).toString('hex')}`,
      clipId: clip.id,
      targetId: clip.targetId || '',
      targetHandle: cleanHandle(handle || clip.targetHandle || ''),
      topic: clip.topicUsed || '',
      sourceUrl: clip.sourceUrl || '',
      sourceVideoId: clip.sourceVideoId || '',
      sourceTitle: clip.sourceTitle || '',
      hookText: clip.hookText || '',
      caption: clip.caption || '',
      durationSec: clip.durationSec || 0,
      sizeMB: clip.sizeMB || 0,
      visibility,
      autoGenerated: Boolean(clip.autoGenerated),
      followersAtPost: Number.isFinite(Number(followersAtPost)) ? Number(followersAtPost) : null,
      publishedAt: new Date().toISOString()
    };
    this.publishHistory.unshift(entry);
    if (this.publishHistory.length > MAX_PUBLISH_HISTORY) {
      this.publishHistory.length = MAX_PUBLISH_HISTORY;
    }
    this._savePublishHistory();
    return entry;
  }

  _logActivity(level, targetHandle, message, extra = {}) {
    const entry = {
      id: `log_${Date.now().toString(36)}_${crypto.randomBytes(2).toString('hex')}`,
      ts: new Date().toISOString(),
      level: level || 'info',
      targetHandle: cleanHandle(targetHandle || ''),
      message: String(message || '').slice(0, 320),
      ...extra
    };
    this.activityLogs.unshift(entry);
    if (this.activityLogs.length > MAX_ACTIVITY_LOGS) {
      this.activityLogs.length = MAX_ACTIVITY_LOGS;
    }
    this._saveActivityLogs();
    if (!this._isDestroyed) {
      this.emit('growth_activity', entry);
    }
    return entry;
  }

  _startSchedulers() {
    // Poll seguidores de TikTok automáticamente (0 cuota RapidAPI)
    this._pollerTimer = setInterval(() => {
      this._tickFollowerPoller().catch(() => {});
    }, 60 * 1000);
    if (typeof this._pollerTimer.unref === 'function') this._pollerTimer.unref();

    // Primera lectura suave 12s tras iniciar el servidor
    const bootPoll = setTimeout(() => {
      if (!this._isDestroyed) this._tickFollowerPoller().catch(() => {});
    }, 12 * 1000);
    if (typeof bootPoll.unref === 'function') bootPoll.unref();

    // Scheduler de piloto automático de campañas
    this._schedulerTimer = setInterval(() => {
      this._tickAutopilotScheduler().catch(() => {});
    }, 60 * 1000);
    if (typeof this._schedulerTimer.unref === 'function') this._schedulerTimer.unref();

    // Auditoría periódica de salud FYP / vistas en TikTok Studio (auto-pausa en shadowban/bloqueo)
    this._studioAuditTimer = setInterval(() => {
      this._tickStudioAuditor().catch(() => {});
    }, 5 * 60 * 1000);
    if (typeof this._studioAuditTimer.unref === 'function') this._studioAuditTimer.unref();

    const bootAudit = setTimeout(() => {
      if (!this._isDestroyed) this._tickStudioAuditor().catch(() => {});
    }, 90 * 1000);
    if (typeof bootAudit.unref === 'function') bootAudit.unref();
  }

  _loadClipsIndex() {
    try {
      if (!fs.existsSync(CLIPS_INDEX_PATH)) return [];
      const parsed = JSON.parse(fs.readFileSync(CLIPS_INDEX_PATH, 'utf-8'));
      if (!Array.isArray(parsed)) return [];
      return parsed.filter((c) => c && c.filename && fs.existsSync(path.join(CLIPS_DIR, path.basename(c.filename))));
    } catch {
      return [];
    }
  }

  _saveClipsIndex() {
    atomicWriteFileSync(CLIPS_INDEX_PATH, JSON.stringify(this.clips, null, 2), { mode: 0o600 });
  }

  _pruneClips() {
    while (this.clips.length > MAX_SAVED_CLIPS) {
      const oldest = this.clips.pop();
      if (oldest?.filename) {
        const p = path.join(CLIPS_DIR, path.basename(oldest.filename));
        try { if (fs.existsSync(p)) fs.unlinkSync(p); } catch {}
      }
    }
  }

  _wireAlertEvents() {
    if (!this.alerts) return;
    this._onAlertEvent = (ev) => {
      if (this._isDestroyed || !ev || !ev.target) return;
      const cleanT = cleanHandle(ev.target).toLowerCase();
      if (!cleanT) return;

      if (ev.type === 'follow') {
        const funnel = this.store.getGrowthFunnelConfig();
        const targets = this.store.listGrowthTargets();
        const matched = targets.find((gt) => gt.handle.toLowerCase() === cleanT);
        if (matched) {
          this.store.adjustGrowthTargetStats(matched.id, {
            followersDelta: 1,
            liveFollowsDelta: 1
          });
          this.emitState();
          if (funnel.enabled) {
            this._scheduleThrottledFunnelSync();
          }
        } else if (funnel.enabled) {
          // Seguidores recibidos durante una campaña de promoción cruzada hacia cuentas meta activas
          const promoTargets = this.getActivePromoTargets();
          if (promoTargets.length > 0) {
            this.store.adjustGrowthTargetStats(promoTargets[0].id, {
              liveFollowsDelta: 1
            });
            this.emitState();
          }
        }
      } else if (ev.type === 'owner_stats' && Number.isFinite(Number(ev.followerCount))) {
        const matched = this.store.listGrowthTargets().find((gt) => gt.handle.toLowerCase() === cleanT);
        if (matched) {
          this.store.adjustGrowthTargetStats(matched.id, {
            followersAbsolute: Number(ev.followerCount),
            canGoLive: true
          });
          this.emitState();
        }
      }
    };
    this.alerts.on('tiktok_live_event', this._onAlertEvent);
  }

  _scheduleThrottledFunnelSync() {
    if (this._isDestroyed || this._syncThrottleTimer) return;
    this._syncThrottleTimer = setTimeout(() => {
      this._syncThrottleTimer = null;
      if (this._isDestroyed) return;
      try {
        if (this.getActivePromoTargets().length > 0) {
          this.syncFunnelToActiveStreams();
        }
      } catch {}
    }, 12000);
    if (typeof this._syncThrottleTimer.unref === 'function') this._syncThrottleTimer.unref();
  }

  getActivePromoTargets() {
    return this.store.listGrowthTargets().filter(
      (gt) => gt.promoEnabled && !gt.canGoLive && gt.currentFollowers < gt.goalFollowers
    );
  }

  buildFunnelPromoMessages(overrideFunnel = null) {
    const funnel = overrideFunnel || this.store.getGrowthFunnelConfig();
    const activeTargets = this.getActivePromoTargets();
    const promoMsgs = activeTargets.map((gt) => formatFunnelBannerText(gt, funnel.template));
    return { activeTargets, promoMsgs, funnel };
  }

  syncFunnelToActiveStreams({ forceEnable = false } = {}) {
    const { activeTargets, promoMsgs, funnel } = this.buildFunnelPromoMessages();
    const shouldEnable = forceEnable ? true : Boolean(funnel.enabled);
    if (shouldEnable && promoMsgs.length === 0) {
      throw new Error('No hay cuentas activas en promoción (0→1K) para mostrar en los LIVEs.');
    }

    const baseDonation = (this.store.getDonationDefaults()?.text || '').trim();
    const parts = [];
    if (shouldEnable) {
      parts.push(...promoMsgs);
      if (funnel.includeExistingDonation && baseDonation) {
        parts.push(baseDonation);
      }
    } else if (baseDonation) {
      parts.push(baseDonation);
    }

    const combinedText = parts.join(' | ').trim() || baseDonation || '¡Dale Tap Tap y Síguenos!';
    const applied = [];
    const skipped = [];

    const targetRotateSec = Number(funnel.autoRotateSec) || 20;
    for (const st of this.manager.listStreams()) {
      if (!['running', 'starting'].includes(st.status)) continue;
      const curDon = st.config?.donation || {};
      if (
        curDon.enabled === true &&
        curDon.text === combinedText &&
        Number(curDon.rotateSec) === targetRotateSec
      ) {
        applied.push(st.id);
        continue;
      }
      try {
        this.manager.updateDonation(st.id, {
          enabled: true,
          text: combinedText,
          rotateSec: targetRotateSec
        });
        applied.push(st.id);
      } catch (err) {
        skipped.push({ id: st.id, reason: err.message });
      }
    }

    const saved = this.store.updateGrowthFunnelConfig({
      enabled: shouldEnable,
      lastSyncedAt: new Date().toISOString()
    });
    this.emitState();
    return {
      funnel: saved,
      activeTargetsCount: activeTargets.length,
      appliedStreamIds: applied,
      skippedStreams: skipped,
      combinedText
    };
  }

  listClips() {
    return Array.isArray(this.clips) ? this.clips.slice() : [];
  }

  _globalStatePath() {
    return path.join(__dirname, 'data', 'growth_global_state.json');
  }

  isGlobalPaused() {
    if (typeof this._globalPaused === 'boolean') return this._globalPaused;
    try {
      const p = this._globalStatePath();
      if (fs.existsSync(p)) {
        const parsed = JSON.parse(fs.readFileSync(p, 'utf8'));
        this._globalPaused = Boolean(parsed?.globalPaused);
        return this._globalPaused;
      }
    } catch {}
    this._globalPaused = false;
    return false;
  }

  setGlobalPaused(paused) {
    this._globalPaused = Boolean(paused);
    try {
      const p = this._globalStatePath();
      fs.mkdirSync(path.dirname(p), { recursive: true });
      atomicWriteFileSync(p, JSON.stringify({ globalPaused: this._globalPaused, updatedAt: new Date().toISOString() }, null, 2));
    } catch {}
    this._logActivity(
      this._globalPaused ? 'warn' : 'success',
      'sistema',
      this._globalPaused
        ? 'PAUSA GLOBAL DE EMERGENCIA activada: todos los pilotos automáticos detenidos.'
        : 'PAUSA GLOBAL desactivada: pilotos automáticos reanudados.'
    );
    this.emitState();
    return { globalPaused: this._globalPaused };
  }

  _findAssignedSeriesForHandle(handle, desiredMode = '') {
    try {
      const qPath = this._cdramaQueuePath || path.join(__dirname, 'data', 'cdrama_series_queue.json');
      if (!fs.existsSync(qPath)) return null;
      const q = JSON.parse(fs.readFileSync(qPath, 'utf8'));
      const list = Array.isArray(q?.series) ? q.series : [];
      const norm = String(handle || '').trim().replace(/^@+/, '').toLowerCase().replace(/[^a-z0-9._]/g, '');
      const wantMode = desiredMode === 'epic_moments'
        ? 'epic_moments'
        : (['cdrama_narrated', 'story_arc'].includes(desiredMode) ? 'story_arc' : '');
      const getSeriesMode = (s) => (s?.mode === 'epic_moments' ? 'epic_moments' : 'story_arc');
      const activeList = list.filter((s) => ['active', 'queued'].includes(s.status));

      const own = activeList.filter((s) =>
        String(s.target_handle || '').trim().replace(/^@+/, '').toLowerCase().replace(/[^a-z0-9._]/g, '') === norm
      );
      if (own.length > 0) {
        if (wantMode) {
          const matched = own.find((s) => getSeriesMode(s) === wantMode);
          if (matched) return matched;
        }
        return own[0];
      }

      const anyScoped = list.some((s) => String(s.target_handle || '').trim().length > 0);
      if (anyScoped) return null;
      if (wantMode) {
        const matched = activeList.find((s) => getSeriesMode(s) === wantMode);
        if (matched) return matched;
      }
      return activeList[0] || null;
    } catch {
      return null;
    }
  }

  _hasAssignedSeriesForHandle(handle, desiredMode = '') {
    return Boolean(this._findAssignedSeriesForHandle(handle, desiredMode));
  }

  _dirSizeStats(dirPath) {
    let bytes = 0;
    let files = 0;
    try {
      if (!fs.existsSync(dirPath)) return { bytes: 0, files: 0, mb: 0 };
      for (const name of fs.readdirSync(dirPath)) {
        const full = path.join(dirPath, name);
        try {
          const st = fs.statSync(full);
          if (st.isFile()) {
            bytes += st.size;
            files += 1;
          }
        } catch {}
      }
    } catch {}
    return { bytes, files, mb: Number((bytes / (1024 * 1024)).toFixed(1)) };
  }

  getStorageStatus() {
    const clips = this._dirSizeStats(CLIPS_DIR);
    const cdrama = this._dirSizeStats(path.join(__dirname, 'cdrama_inbox'));
    const kids = this._dirSizeStats(path.join(__dirname, 'data', 'kids_shorts'));
    const totalMb = Number(((clips.bytes + cdrama.bytes + kids.bytes) / (1024 * 1024)).toFixed(1));
    const postedClips = this.clips.filter((c) => c.posted || c.uploadStatus === 'published' || c.uploadStatus === 'posted').length;
    return { clips, cdrama, kids, totalMb, postedClips };
  }

  cleanupStorage({ olderThanDays = 3, deleteTemp = true } = {}) {
    const days = Math.max(0, Math.min(90, Number(olderThanDays) || 0));
    const cutoffMs = Date.now() - days * 86400000;
    let removedFiles = 0;
    let freedBytes = 0;

    // 1. Borrar temporales tmp_* en growth_clips
    if (deleteTemp && fs.existsSync(CLIPS_DIR)) {
      for (const name of fs.readdirSync(CLIPS_DIR)) {
        if (!/^tmp_|^\.tmp/i.test(name)) continue;
        const full = path.join(CLIPS_DIR, name);
        try {
          const st = fs.statSync(full);
          if (st.isFile()) {
            fs.unlinkSync(full);
            removedFiles += 1;
            freedBytes += st.size;
          }
        } catch {}
      }
    }

    // 2. Borrar MP4s de clips YA publicados más antiguos que cutoffMs
    const kept = [];
    for (const c of this.clips) {
      const isPosted = Boolean(c.posted || c.uploadStatus === 'published' || c.uploadStatus === 'posted');
      const ts = Date.parse(c.postedAt || c.createdAt || 0) || 0;
      if (isPosted && ts > 0 && ts <= cutoffMs && c.filename) {
        const full = path.join(CLIPS_DIR, path.basename(c.filename));
        try {
          if (fs.existsSync(full)) {
            const st = fs.statSync(full);
            fs.unlinkSync(full);
            removedFiles += 1;
            freedBytes += st.size;
          }
        } catch {}
        continue;
      }
      kept.push(c);
    }
    if (kept.length !== this.clips.length) {
      this.clips = kept;
      this._saveClipsIndex();
      this.emitState();
    }

    const freedMb = Number((freedBytes / (1024 * 1024)).toFixed(1));
    this._logActivity('info', 'sistema', `Limpieza SSD completada: ${removedFiles} archivo(s) eliminados (${freedMb} MB liberados).`);
    return { ok: true, removedFiles, freedMb, storage: this.getStorageStatus() };
  }

  getStateSnapshot() {
    const targets = this.store.listGrowthTargets().map((gt) => ({
      ...gt,
      analytics: computeGrowthAnalytics(gt, this.publishHistory)
    }));
    return {
      globalPaused: this.isGlobalPaused(),
      storage: this.getStorageStatus(),
      targets,
      funnel: this.store.getGrowthFunnelConfig(),
      clips: this.clips.map((c) => ({ ...c })),
      publishHistory: this.publishHistory.slice(0, 50),
      jobs: Array.from(this.jobs.values()).reverse().slice(0, 10),
      activityLogs: this.activityLogs.slice(0, 35),
      busy: {
        render: this._activeRender,
        upload: this._activeUpload,
        autopilotTargetId: this._activeAutopilotTargetId
      },
      vaapiSupported: this.vaapiSupported
    };
  }

  emitState() {
    if (this._isDestroyed) return;
    this.emit('growth_state', this.getStateSnapshot());
  }

  async _probeSourceWithYtDlp(url) {
    const { stdout } = await execFileAsync('yt-dlp', [
      '--dump-single-json',
      '--no-playlist',
      '--skip-download',
      '--js-runtimes', 'node',
      '--extractor-args', 'youtube:player_client=ios,android,tv,mweb',
      '--',
      url
    ], { timeout: 25000, maxBuffer: 4 * 1024 * 1024 });
    const info = JSON.parse(stdout || '{}');
    return {
      title: String(info.title || '').trim(),
      durationSec: Math.max(0, Number(info.duration) || 0),
      channel: String(info.uploader || info.channel || '').trim()
    };
  }

  async startClipRenderJob(opts = {}) {
    const { job, donePromise } = await this._createClipRenderJob(opts);
    donePromise.catch(() => {});
    return { ...job };
  }

  async _createClipRenderJob({
    sourceUrl,
    targetId = '',
    startSec = 0,
    durationSec = 20,
    hookText = '',
    bottomBadge = '',
    caption = '',
    hashtags = [],
    extraHashtags = '',
    mode = 'vertical_blur',
    quality = '1080p30',
    style = 'tiktok',
    niche = 'gaming',
    burnHook = true,
    hookDurationSec = 5,
    burnBadge = true,
    progressBar = true,
    antiDuplicate = true,
    mirror = false,
    loudnorm = true,
    autoDubEs = true,
    dubVoice = 'qwen3:ryan',
    enableSfx = true,
    burnSubtitles = true,
    dynamicZoom = true,
    aiLanguage = 'es',
    aiTone = 'viral',
    encoder = 'auto',
    autoGenerated = false,
    topicUsed = ''
  } = {}) {
    if (this._activeRender) {
      throw new Error('Ya hay un clip renderizándose en este momento. Espera unos segundos a que termine.');
    }

    const safeUrl = await assertSafeMediaSourceUrl(sourceUrl);
    const start = Math.max(0, Math.floor(Number(startSec) || 0));
    const dur = Math.max(8, Math.min(60, Math.floor(Number(durationSec) || 20)));
    const target = targetId ? this.store.getGrowthTarget(targetId) : null;
    const width = quality === '720p30' ? 720 : 1080;
    const height = quality === '720p30' ? 1280 : 1920;
    const fontSize = quality === '720p30' ? 30 : 44;
    const subFontSize = quality === '720p30' ? 22 : 30;
    const boxPad = quality === '720p30' ? 14 : 20;

    const jobId = `clip_${Date.now().toString(36)}_${crypto.randomBytes(2).toString('hex')}`;
    const job = {
      id: jobId,
      status: 'probing',
      progressText: 'Analizando video origen...',
      sourceUrl: safeUrl,
      targetHandle: target?.handle || '',
      autoGenerated: Boolean(autoGenerated),
      createdAt: new Date().toISOString()
    };
    this.jobs.set(jobId, job);
    while (this.jobs.size > 25) {
      const oldestKey = this.jobs.keys().next().value;
      if (!oldestKey) break;
      this.jobs.delete(oldestKey);
    }
    this._activeRender = true;
    this.emit('growth_clip_job', { ...job });

    const run = async () => {
      const tmpDownloadBase = path.join(CLIPS_DIR, `tmp_dl_${jobId}`);
      const outFilename = `${jobId}.mp4`;
      const outPath = path.join(CLIPS_DIR, outFilename);
      const hookFile = path.join(CLIPS_DIR, `tmp_hook_${jobId}.txt`);
      const badgeFile = path.join(CLIPS_DIR, `tmp_badge_${jobId}.txt`);
      const dubAudioPath = path.join(CLIPS_DIR, `tmp_dub_${jobId}.wav`);
      const dubAssPath = path.join(CLIPS_DIR, `tmp_sub_${jobId}.ass`);
      let downloadedPath = '';

      try {
        const probe = await this._probeSourceWithYtDlp(safeUrl).catch(() => ({
          title: '',
          durationSec: 0,
          channel: ''
        }));

        const effectiveStart = (probe.durationSec > 0 && start >= probe.durationSec - 4)
          ? Math.max(0, probe.durationSec - dur)
          : start;
        const effectiveDur = (probe.durationSec > 0 && probe.durationSec - effectiveStart < dur)
          ? Math.max(5, Math.floor(probe.durationSec - effectiveStart))
          : dur;

        job.status = 'ai_copy';
        job.progressText = 'Generando gancho viral y hashtags IA...';
        this.emit('growth_clip_job', { ...job });

        let resolvedHook = sanitizeTikTokCaptionText(String(hookText || '').trim(), { handle: target?.handle || '' });
        let resolvedCaption = sanitizeTikTokCaptionText(String(caption || '').trim(), { handle: target?.handle || '' });
        let resolvedTags = sanitizeTikTokHashtags(Array.isArray(hashtags) ? hashtags : [], [], 8);
        if (!resolvedHook || !resolvedCaption || resolvedTags.length === 0) {
          const aiPack = await generateTikTokClipPackAI({
            sourceTitle: probe.title || topicUsed || 'Clip viral de gaming',
            niche,
            targetHandle: target?.handle || '',
            aiLanguage,
            aiTone
          });
          if (!resolvedHook) resolvedHook = aiPack.hookText;
          if (!resolvedCaption) resolvedCaption = aiPack.caption;
          if (resolvedTags.length === 0) resolvedTags = aiPack.hashtags;
        }

        if (extraHashtags && String(extraHashtags).trim()) {
          const extras = String(extraHashtags)
            .split(/[\s,]+/)
            .map((t) => t.trim())
            .filter(Boolean);
          resolvedTags = sanitizeTikTokHashtags([...resolvedTags, ...extras], resolvedTags, 8);
        }

        const resolvedBadge = bottomBadge
          ? sanitizeTikTokCaptionText(String(bottomBadge).trim(), { handle: target?.handle || '' })
          : '';

        job.status = 'downloading';
        job.progressText = `Descargando segmento (${effectiveStart}s → ${effectiveStart + effectiveDur}s)...`;
        this.emit('growth_clip_job', { ...job });

        const ytArgs = [
          '--no-playlist',
          '--max-filesize', '250M',
          '--js-runtimes', 'node',
          '--extractor-args', 'youtube:player_client=ios,android,tv,mweb',
          '-f', 'bv*[height<=1080][ext=mp4]+ba[ext=m4a]/b[height<=1080][ext=mp4]/b[height<=1080]/best',
          '--merge-output-format', 'mp4',
          '-o', `${tmpDownloadBase}.%(ext)s`
        ];
        const useSections = !probe.durationSec || probe.durationSec > effectiveStart + effectiveDur + 8;
        if (useSections) {
          ytArgs.push('--download-sections', `*${effectiveStart}-${effectiveStart + effectiveDur}`, '--force-keyframes-at-cuts');
        }
        ytArgs.push('--', safeUrl);

        await execFileAsync('yt-dlp', ytArgs, { timeout: 150000, maxBuffer: 4 * 1024 * 1024 });

        const candidates = fs.readdirSync(CLIPS_DIR)
          .filter((f) => f.startsWith(`tmp_dl_${jobId}.`) && !f.endsWith('.part'))
          .sort();
        if (candidates.length === 0) {
          throw new Error('yt-dlp no generó archivo descargado válido.');
        }
        downloadedPath = path.join(CLIPS_DIR, candidates[0]);

        let clipHasAudio = true;
        let probedClipDur = effectiveDur;
        try {
          const { stdout: probeOut } = await execFileAsync('ffprobe', [
            '-v', 'error',
            '-show_entries', 'stream=codec_type:format=duration',
            '-of', 'json',
            downloadedPath
          ], { timeout: 10000 });
          const pInfo = JSON.parse(probeOut || '{}');
          const pStreams = Array.isArray(pInfo.streams) ? pInfo.streams : [];
          clipHasAudio = pStreams.some((s) => s.codec_type === 'audio');
          const pDur = parseFloat(pInfo?.format?.duration);
          if (Number.isFinite(pDur) && pDur > 1) {
            probedClipDur = Math.min(effectiveDur, pDur);
          }
        } catch {}

        let dubMeta = {
          ok: false,
          detected_language: '',
          dubbed: false,
          dub_voice: '',
          sfx_count: 0,
          subtitled: false,
          impact_times: []
        };
        const wantAudioEnhancement = Boolean(autoDubEs || enableSfx || burnSubtitles);
        if (wantAudioEnhancement && fs.existsSync(CLIP_DUB_SFX_SCRIPT)) {
          job.status = 'dubbing';
          job.progressText = autoDubEs
            ? 'Detectando idioma, doblando al español y mezclando SFX...'
            : 'Generando SFX y subtítulos dinámicos...';
          this.emit('growth_clip_job', { ...job });
          try {
            const venvPy = path.join(__dirname, 'venv', 'bin', 'python3');
            const pyBin = fs.existsSync(venvPy) ? venvPy : '/usr/bin/python3';
            const dubArgs = [
              CLIP_DUB_SFX_SCRIPT,
              '--in', downloadedPath,
              '--out-audio', dubAudioPath,
              '--out-ass', dubAssPath,
              '--start-sec', String(!useSections && effectiveStart > 0 ? effectiveStart : 0),
              '--duration-sec', String(effectiveDur),
              '--voice', String(dubVoice || 'qwen3:ryan'),
              '--auto-dub', autoDubEs ? '1' : '0',
              '--sfx', enableSfx ? '1' : '0',
              '--subtitles', burnSubtitles ? '1' : '0',
              '--width', String(width),
              '--height', String(height),
              '--has-audio', clipHasAudio ? '1' : '0'
            ];
            const { stdout: dubStdout } = await execFileAsync(pyBin, dubArgs, {
              cwd: __dirname,
              env: { ...process.env },
              timeout: 180000,
              maxBuffer: 4 * 1024 * 1024
            });
            const parsedDub = this._parseLastJsonLine(dubStdout);
            if (parsedDub?.ok) {
              dubMeta = parsedDub;
            }
          } catch (dubErr) {
            this._logActivity('warn', target?.handle || '', `Auto-doblaje/SFX omitido (fallback audio original): ${String(dubErr.message || dubErr).slice(0, 140)}`);
          }
        }
        const dubAudioReady = Boolean(dubMeta.ok && fs.existsSync(dubAudioPath) && fs.statSync(dubAudioPath).size > 400);
        const dubSubReady = Boolean(dubMeta.ok && dubMeta.subtitled && fs.existsSync(dubAssPath) && fs.statSync(dubAssPath).size > 50);
        const impactTimes = Array.isArray(dubMeta.impact_times) ? dubMeta.impact_times.filter((t) => Number.isFinite(Number(t))) : [];

        const drawHook = stripNonBmpForDrawtext(resolvedHook);
        const drawBadge = stripNonBmpForDrawtext(resolvedBadge);
        if (drawHook) {
          fs.writeFileSync(hookFile, wrapText(drawHook, quality === '720p30' ? 24 : 26, { preserveParagraphs: false, maxLines: 4 }), 'utf-8');
        }
        if (drawBadge) {
          fs.writeFileSync(badgeFile, wrapText(drawBadge, 32, { preserveParagraphs: false, maxLines: 4 }), 'utf-8');
        }

        job.status = 'rendering';
        job.progressText = dubMeta.dubbed
          ? `Renderizando 9:16 doblado (${String(dubMeta.detected_language || '').toUpperCase()}→ES + ${dubMeta.sfx_count || 0} SFX)...`
          : 'Renderizando 9:16 TikTok (VAAPI / FFmpeg)...';
        this.emit('growth_clip_job', { ...job });

        const styleCfg = DONATION_STYLES[style] || DONATION_STYLES.tiktok;
        const canDrawText = fs.existsSync(FONT_PATH);
        const wantVaapi = encoder !== 'x264' && this.vaapiSupported;

        const runEncode = async (useVaapi) => {
          const speedFactor = (antiDuplicate && !dubAudioReady) ? 1.035 : 1.0;
          const ptsExpr = speedFactor !== 1.0 ? `setpts=(PTS-STARTPTS)/${speedFactor}` : 'setpts=PTS-STARTPTS';
          const preFx = [];
          if (mirror) preFx.push('hflip');
          if (antiDuplicate) {
            preFx.push('eq=contrast=1.06:saturation=1.12:gamma=1.02', 'unsharp=3:3:0.5:3:3:0.0');
          }
          const preChain = preFx.length ? `,${preFx.join(',')}` : '';
          const zoomMul = antiDuplicate ? 1.07 : 1.0;

          const vfBase = mode === 'vertical_crop'
            ? `[0:v]${ptsExpr}${preChain},crop=w='min(iw,ih*9/16)':h='min(ih,iw*16/9)',scale=${Math.round(width * zoomMul)}:${Math.round(height * zoomMul)}:flags=lanczos${antiDuplicate ? `,crop=${width}:${height}` : ''}`
            : `[0:v]${ptsExpr}${preChain},split=2[bg_src][fg_src];` +
              `[bg_src]scale=180:320:force_original_aspect_ratio=increase:flags=fast_bilinear,crop=180:320:(in_w-180)/2:(in_h-320)/2,boxblur=8:2,eq=brightness=-0.08,scale=${width}:${height}:flags=fast_bilinear[bg];` +
              `[fg_src]scale=${Math.round(width * zoomMul)}:${Math.round(height * zoomMul)}:force_original_aspect_ratio=decrease:flags=lanczos[fg];` +
              `[bg][fg]overlay=(W-w)/2:(H-h)/2`;

          let vf = vfBase;
          const outDur = Math.max(4, probedClipDur / speedFactor);
          if (dynamicZoom && impactTimes.length > 0) {
            const zoomWindows = impactTimes
              .slice(0, 3)
              .map((t) => `between(t,${Number(t).toFixed(2)},${Math.min(outDur, Number(t) + 1.15).toFixed(2)})`)
              .join('+');
            vf += `[vzm_in];[vzm_in]split=2[vzm_a][vzm_b];` +
              `[vzm_b]scale=${Math.round(width * 1.06)}:${Math.round(height * 1.06)}:flags=fast_bilinear,crop=${width}:${height},eq=contrast=1.05:saturation=1.06[vzm_z];` +
              `[vzm_a][vzm_z]overlay=0:0:enable='${zoomWindows}'`;
          }
          if (canDrawText && burnHook && drawHook) {
            const hookDurVal = Math.max(0, Math.min(60, Number(hookDurationSec) || 0));
            const hookEnable = (hookDurVal > 0 && hookDurVal < outDur - 0.5)
              ? `:enable='between(t,0,${hookDurVal})'`
              : '';
            const hookColor = style === 'gold' ? '0xffd54f' : (style === 'tiktok' ? '0xffffff' : (styleCfg.fontcolor || 'white'));
            const hookBorder = style === 'tiktok' ? '0x0f172a@0.96' : 'black@0.95';
            vf +=
              `,drawtext=fontfile=${FONT_PATH}:textfile=${hookFile}:expansion=none:text_align=center:` +
              `fontcolor=${hookColor}:fontsize=${fontSize}:line_spacing=10:` +
              `borderw=4:bordercolor=${hookBorder}:shadowcolor=black@0.72:shadowx=3:shadowy=3:` +
              `box=1:boxcolor=black@0.42:boxborderw=${Math.round(boxPad * 0.7)}:x=(w-text_w)/2:y=${quality === '720p30' ? 140 : 210}` +
              hookEnable;
          }
          if (dubSubReady) {
            const assEsc = dubAssPath.replace(/\\/g, '/').replace(/:/g, '\\:');
            vf += `,ass='${assEsc}'`;
          }
          if (canDrawText && burnBadge && drawBadge) {
            vf +=
              `,drawtext=fontfile=${FONT_PATH}:textfile=${badgeFile}:expansion=none:text_align=center:` +
              `fontcolor=white:fontsize=${subFontSize}:line_spacing=6:` +
              `borderw=3:bordercolor=black@0.9:shadowcolor=black@0.65:shadowx=2:shadowy=2:` +
              `box=1:boxcolor=black@0.45:boxborderw=${Math.round(boxPad * 0.55)}:x=(w-text_w)/2:y=h-text_h-${quality === '720p30' ? 165 : 245}`;
          }
          if (progressBar) {
            const barH = quality === '720p30' ? 6 : 8;
            vf += `[vpre];color=c=0x22c55e@0.9:s=${width}x${barH}:r=30[pbar];[vpre][pbar]overlay=x='-w+w*min(1,t/${outDur.toFixed(2)})':y=H-${barH}:shortest=1`;
          }
          vf += useVaapi ? ',setsar=1,fps=30,format=nv12,hwupload[vout]' : ',setsar=1,fps=30,format=yuv420p[vout]';

          const ffArgs = ['-y', '-v', 'error'];
          if (useVaapi) ffArgs.push('-vaapi_device', VAAPI_DEVICE);
          if (!useSections && effectiveStart > 0) ffArgs.push('-ss', String(effectiveStart));
          ffArgs.push('-i', downloadedPath);
          if (dubAudioReady) {
            ffArgs.push('-i', dubAudioPath);
          } else if (!clipHasAudio) {
            ffArgs.push('-f', 'lavfi', '-i', 'anullsrc=channel_layout=stereo:sample_rate=48000');
          }
          ffArgs.push('-t', String(effectiveDur));
          const audioMap = dubAudioReady ? '1:a:0' : (clipHasAudio ? '0:a:0' : '1:a:0');
          ffArgs.push('-filter_complex', vf, '-map', '[vout]', '-map', audioMap);

          if (useVaapi) {
            ffArgs.push('-c:v', 'h264_vaapi', '-rc_mode', 'VBR', '-b:v', quality === '720p30' ? '3200k' : '5000k', '-maxrate', '6500k');
          } else {
            ffArgs.push('-c:v', 'libx264', '-preset', 'veryfast', '-crf', '21', '-profile:v', 'high');
          }

          if (!dubAudioReady && clipHasAudio) {
            const afParts = ['aresample=48000'];
            if (antiDuplicate) {
              // Micro-desplazamiento de tono (+2.2%) + tempo neto (+3.5%) + EQ sutil para romper huella de audio sin deformar voces
              afParts.push('asetrate=48000*1.022', 'aresample=48000', 'atempo=1.0127', 'bass=g=1.5:f=110', 'treble=g=1.2:f=4000');
            }
            if (loudnorm) afParts.push('loudnorm=I=-14:TP=-1.5:LRA=11');
            const fadeStart = Math.max(0.5, outDur - 0.35).toFixed(2);
            afParts.push(`afade=t=out:st=${fadeStart}:d=0.35`);
            ffArgs.push('-af', afParts.join(','));
          }
          ffArgs.push(
            '-c:a', 'aac', '-ar', '48000', '-ac', '2', '-b:a', '160k',
            '-map_metadata', '-1',
            '-map_chapters', '-1',
            '-shortest',
            '-movflags', '+faststart',
            outPath
          );
          await execFileAsync('ffmpeg', ffArgs, { timeout: 180000 });
        };

        try {
          await runEncode(wantVaapi);
        } catch (encErr) {
          if (!wantVaapi) throw encErr;
          await runEncode(false);
        }

        const st = fs.statSync(outPath);
        if (!st.size) throw new Error('Archivo de salida vacío tras render FFmpeg.');

        const clipRecord = {
          id: jobId,
          filename: outFilename,
          url: `/clips-assets/${encodeURIComponent(outFilename)}`,
          sourceUrl: safeUrl,
          sourceVideoId: extractYouTubeVideoId(safeUrl),
          sourceTitle: probe.title || 'Video origen',
          topicUsed: String(topicUsed || '').trim(),
          autoGenerated: Boolean(autoGenerated),
          targetId: target?.id || '',
          targetHandle: target?.handle || '',
          hookText: resolvedHook,
          caption: resolvedCaption,
          hashtags: resolvedTags,
          postText: `${resolvedCaption}\n\n${resolvedTags.join(' ')}`,
          durationSec: effectiveDur,
          sizeMB: Number((st.size / (1024 * 1024)).toFixed(2)),
          mode,
          quality,
          detectedLanguage: dubMeta.detected_language || '',
          dubbed: Boolean(dubMeta.dubbed),
          dubVoice: dubMeta.dub_voice || '',
          sfxCount: Number(dubMeta.sfx_count) || 0,
          subtitled: Boolean(dubSubReady),
          posted: false,
          uploadStatus: 'pending',
          uploadError: '',
          createdAt: new Date().toISOString()
        };

        this.clips.unshift(clipRecord);
        this._pruneClips();
        this._saveClipsIndex();
        if (target?.id) {
          this.store.adjustGrowthTargetStats(target.id, { clipsGeneratedDelta: 1 });
        }

        job.status = 'ready';
        job.progressText = `Clip listo (${clipRecord.sizeMB} MB)`;
        job.clip = clipRecord;
        this.emit('growth_clip_job', { ...job });
        this.emitState();
        return clipRecord;
      } catch (err) {
        try { if (fs.existsSync(outPath)) fs.unlinkSync(outPath); } catch {}
        job.status = 'error';
        job.progressText = err.message;
        job.error = err.message;
        this.emit('growth_clip_job', { ...job });
        throw err;
      } finally {
        this._activeRender = false;
        try {
          for (const f of fs.readdirSync(CLIPS_DIR)) {
            if (
              f.startsWith(`tmp_dl_${jobId}.`) ||
              f === `tmp_hook_${jobId}.txt` ||
              f === `tmp_badge_${jobId}.txt` ||
              f === `tmp_dub_${jobId}.wav` ||
              f === `tmp_sub_${jobId}.ass`
            ) {
              try { fs.unlinkSync(path.join(CLIPS_DIR, f)); } catch {}
            }
          }
        } catch {}
      }
    };

    const donePromise = run();
    return { job, donePromise };
  }

  _resolveTikTokAccountForUpload({ accountId = '', targetId = '', handle = '' } = {}) {
    let resolvedAccountId = String(accountId || '').trim();
    const target = targetId ? this.store.getGrowthTarget(targetId) : null;
    if (!resolvedAccountId && target?.accountId) {
      resolvedAccountId = target.accountId;
    }
    let acc = resolvedAccountId ? this.store.getAccountRaw?.(resolvedAccountId) : null;
    if (!acc && (handle || target?.handle)) {
      const want = cleanHandle(handle || target?.handle).toLowerCase();
      const all = this.store.listAccountsSafe?.() || [];
      const matched = all.find((a) => a.platform === 'tiktok' && a.authType === 'cookies' && a.hasCookies && cleanHandle(a.username || '').toLowerCase() === want);
      if (matched) {
        acc = this.store.getAccountRaw?.(matched.id) || null;
      }
    }
    if (!acc || acc.platform !== 'tiktok') {
      throw new Error('No hay una cuenta TikTok con cookies vinculada a esta campaña. Vincúlala en la configuración de la campaña.');
    }
    if (!acc.cookiesAbsPath || !fs.existsSync(acc.cookiesAbsPath)) {
      throw new Error(`La cuenta "${acc.name}" no tiene archivo cookies.json configurado para subir videos.`);
    }
    return {
      account: acc,
      cookiesAbsPath: acc.cookiesAbsPath,
      handle: cleanHandle(acc.username || target?.handle || handle || acc.name)
    };
  }

  _parseLastJsonLine(rawStdout = '') {
    const lines = String(rawStdout || '').trim().split('\n').map((l) => l.trim()).filter(Boolean);
    for (let i = lines.length - 1; i >= 0; i--) {
      try {
        return JSON.parse(lines[i]);
      } catch {}
    }
    return null;
  }

  _getRunnerForTarget(target = null) {
    const useVpn = target?.autopilot?.useVpn !== false;
    const runner = useVpn
      ? (this.vpnTikTokRunner || this.tiktokRunner)
      : (this.tiktokDirectRunner || this.tiktokRunner);
    return { runner, useVpn, modeLabel: useVpn ? 'VPN' : 'Directo' };
  }

  async checkUploadSession({ targetId = '', accountId = '' } = {}) {
    const target = targetId ? this.store.getGrowthTarget(targetId) : null;
    const { runner, modeLabel } = this._getRunnerForTarget(target);
    if (!runner) {
      throw new Error('Ejecutor TikTok no configurado.');
    }
    const { account, cookiesAbsPath, handle } = this._resolveTikTokAccountForUpload({ accountId, targetId });
    this._logActivity('info', handle, `Comprobando sesión de TikTok Studio para @${handle} [${modeLabel}]...`);
    const { stdout, stderr } = await runner([
      '--check-upload-session',
      '--cookies', cookiesAbsPath,
      '--handle', handle
    ], 85000);
    const parsed = this._parseLastJsonLine(stdout);
    if (!parsed) {
      throw new Error((stderr || stdout || 'Respuesta inválida comprobando TikTok Studio.').slice(0, 300));
    }
    if (parsed.ok) {
      this._logActivity('success', handle, `Sesión TikTok Studio verificada para @${handle} (lista para subir).`);
    } else {
      this._logActivity('warn', handle, `Sesión Studio @${handle}: ${parsed.error || parsed.code}`);
    }
    return { ...parsed, accountId: account.id, handle };
  }

  async auditTargetStudioHealth(targetId, { allowAutoPause = false } = {}) {
    const target = this.store.getGrowthTarget(targetId);
    if (!target) throw new Error('Campaña no encontrada.');
    const { runner, modeLabel } = this._getRunnerForTarget(target);
    if (!runner) {
      throw new Error('Ejecutor TikTok no configurado.');
    }
    const { cookiesAbsPath, handle } = this._resolveTikTokAccountForUpload({
      accountId: target.accountId,
      targetId: target.id,
      handle: target.handle
    });
    this._logActivity('info', handle, `Auditando elegibilidad FYP y vistas recientes de @${handle} en TikTok Studio [${modeLabel}]...`);
    const { stdout, stderr } = await runner([
      '--inspect-studio-posts',
      '--cookies', cookiesAbsPath,
      '--handle', handle
    ], 115000);
    const parsed = this._parseLastJsonLine(stdout);
    if (!parsed) {
      throw new Error((stderr || stdout || 'Respuesta inválida auditando TikTok Studio.').slice(0, 300));
    }

    const posts = Array.isArray(parsed.posts) ? parsed.posts.slice(0, 10) : [];
    const totalPosts = Number(parsed.total_posts ?? parsed.total_inspected ?? posts.length) || posts.length;
    const computedAvgViews = posts.length
      ? Math.round(posts.reduce((acc, p) => acc + (Number(p?.play_count) || 0), 0) / posts.length)
      : 0;
    const nowEpochSec = Math.floor(Date.now() / 1000);
    let computedZeroStreak = 0;
    for (const p of posts) {
      const ct = Number(p?.create_time) || 0;
      const views = Number(p?.play_count) || 0;
      if (ct > 0 && (nowEpochSec - ct) < 900 && views === 0) continue;
      if (views === 0) computedZeroStreak += 1;
      else break;
    }
    const computedFypBlocked = posts.filter((p) => p && p.fyp_eligible === false).length;

    const auditSummary = {
      ok: Boolean(parsed.ok),
      checkedAt: parsed.checked_at || new Date().toISOString(),
      totalPosts,
      avgViews: parsed.avg_views != null ? (Number(parsed.avg_views) || 0) : computedAvgViews,
      zeroViewStreak: parsed.zero_view_streak != null ? (Number(parsed.zero_view_streak) || 0) : computedZeroStreak,
      fypChecked: Number(parsed.fyp_checked ?? parsed.total_inspected ?? posts.length) || posts.length,
      fypBlockedCount: parsed.fyp_blocked_count != null ? (Number(parsed.fyp_blocked_count) || 0) : computedFypBlocked,
      error: parsed.ok ? '' : String(parsed.error || parsed.code || 'Error de auditoría').slice(0, 240),
      posts
    };

    if (this.store.updateGrowthTargetStudioAudit) {
      this.store.updateGrowthTargetStudioAudit(target.id, auditSummary);
    }

    if (!auditSummary.ok) {
      this._logActivity('warn', handle, `Auditoría FYP @${handle}: ${auditSummary.error}`);
    } else if (auditSummary.fypBlockedCount > 0 || auditSummary.zeroViewStreak >= 5) {
      const reasonMsg = auditSummary.fypBlockedCount > 0
        ? `${auditSummary.fypBlockedCount}/${auditSummary.fypChecked} videos recientes NO elegibles para Para Ti (promedio ${auditSummary.avgViews} vistas, racha 0 vistas: ${auditSummary.zeroViewStreak}).`
        : `Racha crítica de ${auditSummary.zeroViewStreak} videos seguidos con 0 vistas (promedio ${auditSummary.avgViews} vistas en ${auditSummary.totalPosts} posts). Posible shadowban o filtro anti-spam.`;
      this._logActivity('warn', handle, `⚠️ Auditoría FYP @${handle}: ${reasonMsg}`);
      const ap = target.autopilot || {};
      if (
        allowAutoPause &&
        ap.enabled &&
        ap.autoPauseOnFypBlock !== false &&
        (auditSummary.fypBlockedCount >= 3 || auditSummary.zeroViewStreak >= 5)
      ) {
        this.store.updateGrowthTargetAutopilot(target.id, {
          enabled: false,
          status: 'paused_fyp',
          nextRunAt: null,
          lastError: `Pausado: ${auditSummary.fypBlockedCount} videos bloqueados en FYP / racha ${auditSummary.zeroViewStreak} sin vistas.`
        });
      }
    } else {
      const eligibleCount = Math.max(0, auditSummary.fypChecked - auditSummary.fypBlockedCount);
      this._logActivity(
        'success',
        handle,
        `✅ Auditoría FYP @${handle}: ${eligibleCount}/${auditSummary.fypChecked} videos aptos para Para Ti (promedio ${auditSummary.avgViews} vistas en ${auditSummary.totalPosts} posts, racha 0 vistas: ${auditSummary.zeroViewStreak}).`
      );
    }

    this.emitState();
    return auditSummary;
  }

  async _generateCDramaClipForTarget(target, { manualUrl = '', sourceMode = '' } = {}) {
    if (!fs.existsSync(TIKTOK_CDRAMA_SCRIPT)) {
      throw new Error('Motor tiktok_cdrama_engine.py no encontrado.');
    }
    if (this._activeRender) {
      throw new Error('Ya hay un clip renderizándose en este momento.');
    }

    const ap = target?.autopilot || {};
    const effectiveSourceMode = (sourceMode || ap.sourceMode) === 'epic_moments' ? 'epic_moments' : 'cdrama_narrated';
    const isEpicMode = effectiveSourceMode === 'epic_moments';
    const contentMode = isEpicMode ? 'epic_moments' : 'story_arc';
    const suspenseLevel = ['normal', 'high', 'extreme'].includes(ap.suspenseLevel) ? ap.suspenseLevel : 'high';
    const renderEngine = ['hybrid_remotion', 'ffmpeg_fast'].includes(ap.renderEngine) ? ap.renderEngine : 'hybrid_remotion';

    const jobId = `${isEpicMode ? 'epic' : 'cdr'}_${Date.now().toString(36)}_${crypto.randomBytes(2).toString('hex')}`;
    const outFilename = `${jobId}.mp4`;
    const outPath = path.join(CLIPS_DIR, outFilename);
    const engineLabel = renderEngine === 'hybrid_remotion' ? 'Remotion' : 'FFmpeg';
    const job = {
      id: jobId,
      status: 'rendering',
      progressText: isEpicMode
        ? `Produciendo Momento Épico con suspenso (${engineLabel}) para @${target.handle}...`
        : `Produciendo episodio de Novela con Suspenso (${engineLabel}) para @${target.handle}...`,
      sourceUrl: manualUrl || '',
      targetHandle: target.handle || '',
      autoGenerated: true,
      createdAt: new Date().toISOString()
    };
    this.jobs.set(jobId, job);
    while (this.jobs.size > 25) {
      const oldestKey = this.jobs.keys().next().value;
      if (!oldestKey) break;
      this.jobs.delete(oldestKey);
    }
    this._activeRender = true;
    this.emit('growth_clip_job', { ...job });

    try {
      const args = [
        TIKTOK_CDRAMA_SCRIPT,
        '--out', outPath,
        '--mode', contentMode,
        '--suspense-level', suspenseLevel,
        '--render-engine', renderEngine
      ];
      if (target?.handle) args.push('--target-handle', String(target.handle).replace(/^@+/, '').toLowerCase());
      const desiredDur = Number(ap.clipDurationSec) || 0;
      if (desiredDur >= 15 && desiredDur <= 90) {
        args.push('--max-dur', String(desiredDur));
      }
      if (manualUrl) args.push('--url', manualUrl);
      const venvPy = path.join(__dirname, 'venv', 'bin', 'python3');
      const pyBin = fs.existsSync(venvPy) ? venvPy : '/usr/bin/python3';
      const { stdout } = await execFileAsync(
        pyBin,
        args,
        {
          cwd: __dirname,
          env: { ...process.env },
          timeout: 420000,
          maxBuffer: 8 * 1024 * 1024
        }
      );
      const res = this._parseLastJsonLine(stdout);
      if (!res?.ok || !fs.existsSync(outPath)) {
        throw new Error(res?.error || (isEpicMode ? 'El motor de Momentos Épicos no generó un MP4 válido.' : 'El motor C-Drama no generó un MP4 válido.'));
      }
      const st = fs.statSync(outPath);
      if (!st.size) throw new Error('Archivo MP4 generado vacío.');

      const defaultTitle = isEpicMode ? 'Escena Destacada' : 'Drama Chino';
      const cleanTitle = sanitizeTikTokCaptionText(String(res.title || defaultTitle), { handle: target.handle }) || defaultTitle;
      const cleanHook = sanitizeTikTokCaptionText(String(res.hook_text || cleanTitle), { handle: target.handle }) || cleanTitle;
      const defaultTags = isEpicMode
        ? ['#escenas', '#clips', '#suspenso', '#parati']
        : ['#dramachino', '#novelaschinas', '#cdrama', '#minidrama'];
      const cleanTags = sanitizeTikTokHashtags(res.hashtags, defaultTags, 4);
      const caption = sanitizeTikTokCaptionText(String(res.caption || cleanTitle), { handle: target.handle }).slice(0, 175) || cleanTitle;

      const partNum = res.part || 1;
      const rawScore = res.suspense_score ?? res.suspenseScore;
      const suspenseScore = rawScore !== undefined && rawScore !== null && Number.isFinite(Number(rawScore))
        ? Number(rawScore)
        : null;
      const momentType = String(res.moment_type || res.momentType || '').trim();
      const storyBeat = String(res.story_beat || res.storyBeat || '').trim();
      const resRenderEngine = String(res.render_engine || res.renderEngine || renderEngine).trim();
      const remotionUsed = Boolean(res.remotion_used ?? res.remotionUsed ?? false);
      const resContentMode = ['story_arc', 'epic_moments'].includes(res.mode) ? res.mode : contentMode;

      const clipRecord = {
        id: jobId,
        filename: outFilename,
        url: `/clips-assets/${encodeURIComponent(outFilename)}`,
        sourceUrl: manualUrl || '',
        sourceMode: effectiveSourceMode,
        contentMode: resContentMode,
        sourceVideoId: `${isEpicMode ? 'epic' : 'cdr'}_${res.series_id || jobId}_p${partNum}`,
        sourceTitle: isEpicMode ? `${cleanTitle} (Momento #${partNum})` : `${cleanTitle} (Ep. ${partNum})`,
        seriesTitle: cleanTitle,
        topicUsed: isEpicMode ? `Momento Épico (#${partNum})` : `Novela Suspenso (Ep. ${partNum})`,
        autoGenerated: true,
        targetId: target.id || '',
        targetHandle: target.handle || '',
        hookText: cleanHook.slice(0, 64),
        caption,
        hashtags: cleanTags,
        postText: `${caption}\n\n${cleanTags.join(' ')}`,
        durationSec: Math.round(Number(res.duration) || 35),
        sizeMB: Number((st.size / (1024 * 1024)).toFixed(2)),
        mode: effectiveSourceMode,
        quality: '1080p30',
        suspenseScore,
        momentType,
        storyBeat,
        renderEngine: resRenderEngine,
        remotionUsed,
        posted: false,
        uploadStatus: 'pending',
        uploadError: '',
        createdAt: new Date().toISOString()
      };

      this.clips.unshift(clipRecord);
      this._pruneClips();
      this._saveClipsIndex();
      if (target.id) {
        this.store.adjustGrowthTargetStats(target.id, { clipsGeneratedDelta: 1 });
      }
      job.status = 'ready';
      job.clip = clipRecord;
      job.progressText = isEpicMode
        ? `Escena destacada #${partNum} lista (${clipRecord.sizeMB} MB)`
        : `Novela Suspenso Parte ${partNum} lista (${clipRecord.sizeMB} MB)`;
      this.emit('growth_clip_job', { ...job });
      this.emitState();
      return clipRecord;
    } catch (err) {
      try { if (fs.existsSync(outPath)) fs.unlinkSync(outPath); } catch {}
      job.status = 'error';
      job.error = err.message;
      job.progressText = err.message;
      this.emit('growth_clip_job', { ...job });
      throw err;
    } finally {
      this._activeRender = false;
    }
  }

  async _generateTikTokStoryClipForTarget(target) {
    if (!fs.existsSync(TIKTOK_STORY_SCRIPT)) {
      throw new Error('Motor exclusivo tiktok_story_engine.py no encontrado.');
    }
    if (this._activeRender) {
      throw new Error('Ya hay un clip renderizándose en este momento.');
    }

    const jobId = `tts_${Date.now().toString(36)}_${crypto.randomBytes(2).toString('hex')}`;
    const outFilename = `${jobId}.mp4`;
    const outPath = path.join(CLIPS_DIR, outFilename);
    const job = {
      id: jobId,
      status: 'rendering',
      progressText: `Generando Historia/Misterio exclusivo TikTok para @${target.handle}...`,
      sourceUrl: '',
      targetHandle: target.handle || '',
      autoGenerated: true,
      createdAt: new Date().toISOString()
    };
    this.jobs.set(jobId, job);
    while (this.jobs.size > 25) {
      const oldestKey = this.jobs.keys().next().value;
      if (!oldestKey) break;
      this.jobs.delete(oldestKey);
    }
    this._activeRender = true;
    this.emit('growth_clip_job', { ...job });

    try {
      const { stdout } = await execFileAsync(
        '/usr/bin/python3',
        [TIKTOK_STORY_SCRIPT, '--out', outPath],
        {
          cwd: __dirname,
          env: { ...process.env },
          timeout: 240000,
          maxBuffer: 8 * 1024 * 1024
        }
      );
      const res = this._parseLastJsonLine(stdout);
      if (!res?.ok || !fs.existsSync(outPath)) {
        throw new Error('El motor TikTok Stories no generó un MP4 válido.');
      }
      const st = fs.statSync(outPath);
      if (!st.size) throw new Error('Archivo MP4 de historia vacío.');

      const cleanTitle = sanitizeTikTokCaptionText(String(res.title || 'Misterio gamer'), { handle: target.handle }) || 'Misterio gamer';
      const cleanTags = sanitizeTikTokHashtags(res.hashtags, ['#gaming', '#curiosidadesgamer'], 4);
      const caption = sanitizeTikTokCaptionText(
        String(res.caption || cleanTitle),
        { handle: target.handle }
      ).slice(0, 175) || cleanTitle;

      const clipRecord = {
        id: jobId,
        filename: outFilename,
        url: `/clips-assets/${encodeURIComponent(outFilename)}`,
        sourceUrl: '',
        sourceMode: 'tiktok_stories',
        sourceVideoId: `tts_${res.id || jobId}`,
        sourceTitle: cleanTitle,
        topicUsed: `TikTok Story (${res.game || 'gaming'})`,
        autoGenerated: true,
        targetId: target.id || '',
        targetHandle: target.handle || '',
        hookText: cleanTitle.slice(0, 64),
        caption,
        hashtags: cleanTags,
        postText: `${caption}\n\n${cleanTags.join(' ')}`,
        durationSec: Math.round(Number(res.duration) || 22),
        sizeMB: Number((st.size / (1024 * 1024)).toFixed(2)),
        mode: 'tiktok_stories',
        quality: '1080p30',
        posted: false,
        uploadStatus: 'pending',
        uploadError: '',
        createdAt: new Date().toISOString()
      };

      this.clips.unshift(clipRecord);
      this._pruneClips();
      this._saveClipsIndex();
      if (target.id) {
        this.store.adjustGrowthTargetStats(target.id, { clipsGeneratedDelta: 1 });
      }
      job.status = 'ready';
      job.clip = clipRecord;
      job.progressText = `Historia TikTok lista (${clipRecord.sizeMB} MB)`;
      this.emit('growth_clip_job', { ...job });
      this.emitState();
      return clipRecord;
    } catch (err) {
      try { if (fs.existsSync(outPath)) fs.unlinkSync(outPath); } catch {}
      job.status = 'error';
      job.error = err.message;
      job.progressText = err.message;
      this.emit('growth_clip_job', { ...job });
      throw err;
    } finally {
      this._activeRender = false;
    }
  }

  async _generateOriginalV5ClipForTarget(target) {
    if (!fs.existsSync(V5_DIRECTOR_SCRIPT)) {
      throw new Error('Motor de Shorts Originales V5 no disponible en HADES.');
    }
    if (this._activeRender) {
      throw new Error('Ya hay un clip renderizándose en este momento.');
    }

    const ap = target.autopilot || {};
    const cursor = this._topicCursor.get(`v5:${target.id}`) || 0;
    const profileId = V5_PROFILES[cursor % V5_PROFILES.length];
    this._topicCursor.set(`v5:${target.id}`, cursor + 1);

    const jobId = `v5_${Date.now().toString(36)}_${crypto.randomBytes(2).toString('hex')}`;
    const outFilename = `${jobId}.mp4`;
    const outPath = path.join(CLIPS_DIR, outFilename);
    const job = {
      id: jobId,
      status: 'rendering',
      progressText: `Generando video 100% original V5 (${profileId}) para @${target.handle}...`,
      sourceUrl: '',
      targetHandle: target.handle || '',
      autoGenerated: true,
      createdAt: new Date().toISOString()
    };
    this.jobs.set(jobId, job);
    while (this.jobs.size > 25) {
      const oldestKey = this.jobs.keys().next().value;
      if (!oldestKey) break;
      this.jobs.delete(oldestKey);
    }
    this._activeRender = true;
    this.emit('growth_clip_job', { ...job });

    let producedPath = '';
    try {
      const { stdout } = await execFileAsync(
        '/usr/bin/python3',
        [V5_DIRECTOR_SCRIPT, '--account', profileId, '--no-upload'],
        {
          cwd: V5_SCRIPTS_DIR,
          env: { ...process.env, PYTHONPATH: V5_SCRIPTS_DIR },
          timeout: 300000,
          maxBuffer: 8 * 1024 * 1024
        }
      );

      const resMarker = stdout.lastIndexOf('Resultado:');
      if (resMarker === -1) {
        throw new Error('El motor Original V5 no devolvió resultado JSON.');
      }
      const jsonMatch = stdout.slice(resMarker).match(/\{[\s\S]*\}/);
      if (!jsonMatch) {
        throw new Error('Salida JSON inválida del motor Original V5.');
      }
      const res = JSON.parse(jsonMatch[0]);
      producedPath = String(res.video_path || '').trim();
      if (!producedPath || !fs.existsSync(producedPath)) {
        throw new Error('El motor Original V5 no generó archivo MP4 válido.');
      }

      let meta = {};
      const metaPath = `${producedPath}.meta.json`;
      if (fs.existsSync(metaPath)) {
        try { meta = JSON.parse(fs.readFileSync(metaPath, 'utf-8')); } catch {}
      }

      // Remux limpio sin metadatos de contenedor hacia growth_clips/
      await execFileAsync('ffmpeg', [
        '-y', '-v', 'error',
        '-i', producedPath,
        '-map', '0',
        '-c', 'copy',
        '-map_metadata', '-1',
        '-map_chapters', '-1',
        '-movflags', '+faststart',
        outPath
      ], { timeout: 45000 });

      // Limpiar copia temporal en youtube_shorts_basura/output para no mezclarla con la cola de YouTube
      try { fs.unlinkSync(producedPath); } catch {}
      try { if (fs.existsSync(metaPath)) fs.unlinkSync(metaPath); } catch {}

      const st = fs.statSync(outPath);
      if (!st.size) throw new Error('Archivo MP4 original vacío tras remux.');

      const cleanTitle = sanitizeTikTokCaptionText(
        String(res.title || meta.title || 'Reto gamer interactivo').replace(/#[a-zA-Z0-9áéíóúñÁÉÍÓÚÑ_]+/g, '').trim(),
        { handle: target.handle }
      ) || 'Reto gamer interactivo';
      const rawTags = Array.isArray(meta.tags) ? meta.tags : [];
      const seenTags = new Set();
      const cleanTags = [];
      const pushTag = (raw) => {
        const cleaned = `#${String(raw || '').replace(/^#+/, '').replace(/[^a-zA-Z0-9áéíóúñÁÉÍÓÚÑ_]/g, '')}`;
        if (cleaned.length < 3 || cleaned.length > 28) return;
        if (/^#(?:shorts|youtubeshorts|kids)$/i.test(cleaned) || FORBIDDEN_HASHTAG_RE.test(cleaned)) return;
        const low = cleaned.toLowerCase();
        if (seenTags.has(low)) return;
        seenTags.add(low);
        cleanTags.push(cleaned);
      };
      for (const t of rawTags) pushTag(t);
      for (const defTag of ['#gaming', '#roblox', '#retosgamer']) pushTag(defTag);
      if (ap.customHashtags && String(ap.customHashtags).trim()) {
        for (const extra of String(ap.customHashtags).split(/[\s,]+/).filter(Boolean)) {
          pushTag(extra);
        }
      }
      const finalTags = cleanTags.slice(0, 4);
      const tplKey = String(res.template || '').trim().toLowerCase();
      const tplQuestions = {
        mystery_doors: ['¿Qué puerta elegiste? 🚪', '¿Sobreviviste o te atrapó? 🚪', '¿1, 2 o 3? 🚪'],
        who_is_impostor: ['¿Lo viste a la primera? 👀', '¿Detectaste el glitch antes del final? 👀', '¿Cuál cuadro era el impostor? 👀'],
        would_you_rather: ['¿Equipo A o equipo B? 🤔', '¿Cuál eliges sin pensarlo? 🤔', '¿A o B? 🤔'],
        pause_challenge: ['¿En cuántos intentos lo lograste? ⏸️', '¿Lo pausaste a la primera? ⏸️', '¿Cuántos intentos te tomó? ⏸️'],
        trivia_quiz: ['¿Te la sabías sin adivinar? 🧠', '¿Acertaste a la primera? 🧠', '¿Cuánto sacaste en esta? 🧠'],
        memory_challenge: ['¿Recordaste dónde quedó? 🧠', '¿Te falló la memoria o acertaste? 🧠', '¿En qué puerta estaba? 🧠']
      };
      const qPool = tplQuestions[tplKey] || ['¿Lo lograste a la primera? 🎮', '¿Cuál elegiste tú? 🎮'];
      const qLine = qPool[Math.floor(Math.random() * qPool.length)];
      const caption = sanitizeTikTokCaptionText(`${cleanTitle} ${qLine}`, { handle: target.handle }).slice(0, 165) || qLine;
      const clipRecord = {
        id: jobId,
        filename: outFilename,
        url: `/clips-assets/${encodeURIComponent(outFilename)}`,
        sourceUrl: '',
        sourceMode: 'original_v5',
        sourceVideoId: `v5_${res.template || 'short'}_${res.character || profileId}`,
        sourceTitle: cleanTitle,
        topicUsed: `Original V5 (${res.template || 'reto'})`,
        autoGenerated: true,
        targetId: target.id || '',
        targetHandle: target.handle || '',
        hookText: cleanTitle.slice(0, 64),
        caption,
        hashtags: finalTags,
        postText: `${caption}\n\n${finalTags.join(' ')}`,
        durationSec: Math.round(Number(res.duration) || 15),
        sizeMB: Number((st.size / (1024 * 1024)).toFixed(2)),
        mode: 'original_v5',
        quality: '1080p30',
        posted: false,
        uploadStatus: 'pending',
        uploadError: '',
        createdAt: new Date().toISOString()
      };

      this.clips.unshift(clipRecord);
      this._pruneClips();
      this._saveClipsIndex();
      if (target.id) {
        this.store.adjustGrowthTargetStats(target.id, { clipsGeneratedDelta: 1 });
      }

      job.status = 'ready';
      job.progressText = `Video Original V5 listo (${clipRecord.sizeMB} MB)`;
      job.clip = clipRecord;
      this.emit('growth_clip_job', { ...job });
      this.emitState();
      return clipRecord;
    } catch (err) {
      try { if (fs.existsSync(outPath)) fs.unlinkSync(outPath); } catch {}
      job.status = 'error';
      job.progressText = err.message;
      job.error = err.message;
      this.emit('growth_clip_job', { ...job });
      throw err;
    } finally {
      this._activeRender = false;
      if (producedPath) {
        try { if (fs.existsSync(producedPath)) fs.unlinkSync(producedPath); } catch {}
        try { if (fs.existsSync(`${producedPath}.meta.json`)) fs.unlinkSync(`${producedPath}.meta.json`); } catch {}
      }
    }
  }

  async uploadClipToTikTok(clipId, {
    accountId = '',
    targetId = '',
    visibility = 'public',
    allowComments = true,
    allowDuet = true,
    allowStitch = true,
    dryRun = false,
    deleteAfterUpload = false
  } = {}) {
    if (!this.tiktokRunner && !this.vpnTikTokRunner && !this.tiktokDirectRunner) {
      throw new Error('Ejecutor TikTok aislado (VPN) no configurado.');
    }
    if (this._activeUpload) {
      throw new Error('Ya hay una subida a TikTok en progreso. Espera a que finalice.');
    }
    const clip = this.clips.find((c) => c.id === clipId);
    if (!clip) throw new Error('Clip no encontrado.');
    const mp4Path = path.join(CLIPS_DIR, path.basename(clip.filename));
    if (!fs.existsSync(mp4Path)) {
      throw new Error('El archivo MP4 del clip ya no existe en disco.');
    }

    const resolvedTargetId = targetId || clip.targetId || '';
    const uploadTarget = resolvedTargetId ? this.store.getGrowthTarget(resolvedTargetId) : null;
    const { runner: uploadRunner, modeLabel: uploadNetMode } = this._getRunnerForTarget(uploadTarget);
    if (!uploadRunner) {
      throw new Error('Ejecutor TikTok no configurado.');
    }
    const { account, cookiesAbsPath, handle } = this._resolveTikTokAccountForUpload({
      accountId,
      targetId: resolvedTargetId,
      handle: clip.targetHandle
    });
    const safeVis = ['public', 'friends', 'private'].includes(visibility) ? visibility : 'public';
    const capPath = path.join(CLIPS_DIR, `tmp_cap_${clip.id}_${Date.now().toString(36)}.txt`);

    this._activeUpload = true;
    clip.uploadStatus = 'uploading';
    clip.uploadError = '';
    this._saveClipsIndex();
    this.emitState();

    const uploadJob = {
      id: `up_${clip.id}`,
      status: 'uploading',
      progressText: `${dryRun ? '[Simulación] ' : ''}Subiendo clip a @${handle} [${uploadNetMode}] en TikTok Studio...`,
      targetHandle: handle,
      createdAt: new Date().toISOString()
    };
    this.jobs.set(uploadJob.id, uploadJob);
    while (this.jobs.size > 25) {
      const oldestKey = this.jobs.keys().next().value;
      if (!oldestKey) break;
      this.jobs.delete(oldestKey);
    }
    this.emit('growth_clip_job', { ...uploadJob });
    this._logActivity('info', handle, `${dryRun ? '[Dry-run] ' : ''}Subiendo "${(clip.hookText || clip.sourceTitle || clip.id).slice(0, 60)}" a @${handle} [${uploadNetMode}]...`);

    try {
      const { caption: finalPostText, playlistName } = buildCleanTikTokUploadPayload(clip, { handle });
      fs.writeFileSync(capPath, finalPostText, 'utf-8');
      const uploadArgs = [
        '--upload-video',
        '--cookies', cookiesAbsPath,
        '--handle', handle,
        '--video', mp4Path,
        '--caption-file', capPath,
        '--visibility', safeVis,
        '--allow-comments', allowComments ? '1' : '0',
        '--allow-duet', allowDuet ? '1' : '0',
        '--allow-stitch', allowStitch ? '1' : '0',
        '--dry-run', dryRun ? '1' : '0'
      ];
      if (playlistName) uploadArgs.push('--title', playlistName);
      const { stdout, stderr } = await uploadRunner(uploadArgs, 230000);

      const res = this._parseLastJsonLine(stdout);
      if (!res) {
        const msg = (stderr || stdout || 'Respuesta vacía del uploader TikTok.').slice(0, 350);
        clip.uploadStatus = 'error';
        clip.uploadError = msg;
        this._saveClipsIndex();
        uploadJob.status = 'error';
        uploadJob.progressText = msg;
        uploadJob.error = msg;
        this.emit('growth_clip_job', { ...uploadJob });
        this._logActivity('error', handle, `Error subiendo a @${handle}: ${msg}`);
        this.emitState();
        return { ok: false, code: 'invalid_response', error: msg };
      }

      if (!res.ok) {
        clip.uploadStatus = res.code || 'error';
        clip.uploadError = res.error || 'Error subiendo video a TikTok.';
        this._saveClipsIndex();
        uploadJob.status = 'error';
        uploadJob.progressText = clip.uploadError;
        uploadJob.error = clip.uploadError;
        this.emit('growth_clip_job', { ...uploadJob });
        this._logActivity('error', handle, `Subida fallida (${res.code || 'error'}): ${clip.uploadError}`);
        this.emitState();
        return { ...res, clip: { ...clip } };
      }

      if (res.dry_run) {
        clip.uploadStatus = 'dry_run_ok';
        clip.uploadError = '';
        this._saveClipsIndex();
        uploadJob.status = 'ready';
        uploadJob.progressText = `Simulación OK en @${handle} (${res.elapsed_sec || '?'}s)`;
        this.emit('growth_clip_job', { ...uploadJob });
        this._logActivity('success', handle, `Simulación de subida OK en @${handle} (${res.elapsed_sec || '?'}s).`);
        this.emitState();
        return { ...res, clip: { ...clip } };
      }

      const wasPosted = Boolean(clip.posted);
      clip.posted = true;
      clip.postedAt = new Date().toISOString();
      clip.uploadedAccountId = account.id;
      clip.uploadedHandle = handle;
      clip.uploadStatus = 'published';
      clip.uploadError = '';
      this._saveClipsIndex();

      const targetObj = resolvedTargetId ? this.store.getGrowthTarget(resolvedTargetId) : null;
      this._recordPublishedItem(clip, {
        handle,
        visibility: safeVis,
        followersAtPost: targetObj?.currentFollowers ?? null
      });

      if (!wasPosted && resolvedTargetId) {
        this.store.adjustGrowthTargetStats(resolvedTargetId, { clipsPostedDelta: 1 });
      }
      if (deleteAfterUpload) {
        try { this.deleteClip(clip.id); } catch {}
      }

      uploadJob.status = 'ready';
      uploadJob.progressText = `Publicado en @${handle} (${res.elapsed_sec || '?'}s)`;
      this.emit('growth_clip_job', { ...uploadJob });
      this._logActivity('success', handle, `Video publicado en @${handle} (${res.elapsed_sec || '?'}s, visibilidad: ${safeVis}).`);
      this.emitState();
      return { ...res, clip: { ...clip } };
    } catch (err) {
      const msg = err.message || 'Error ejecutando uploader de TikTok.';
      clip.uploadStatus = 'error';
      clip.uploadError = msg;
      this._saveClipsIndex();
      uploadJob.status = 'error';
      uploadJob.progressText = msg;
      uploadJob.error = msg;
      this.emit('growth_clip_job', { ...uploadJob });
      this._logActivity('error', handle, `Fallo subiendo a @${handle}: ${msg}`);
      this.emitState();
      return { ok: false, code: 'runner_error', error: msg };
    } finally {
      this._activeUpload = false;
      try { if (fs.existsSync(capPath)) fs.unlinkSync(capPath); } catch {}
    }
  }

  async syncTargetFollowers(targetId, { silent = false } = {}) {
    if (!this.store.syncGrowthTargetFollowersPublic) {
      throw new Error('Sincronización de seguidores no soportada por el store.');
    }
    const res = await this.store.syncGrowthTargetFollowersPublic(targetId);
    const gt = res.target;
    if (res.ok && gt) {
      const deltaTxt = res.delta > 0 ? ` (+${res.delta})` : res.delta < 0 ? ` (${res.delta})` : '';
      if (!silent || res.delta !== 0) {
        this._logActivity(
          res.delta > 0 ? 'success' : 'info',
          gt.handle,
          `Meta @${gt.handle}: ${gt.currentFollowers.toLocaleString()}/${gt.goalFollowers.toLocaleString()} seg.${deltaTxt} • ${gt.videosCount || 0} videos • ${gt.likesCount || 0} likes`
        );
      }

      // Verificar si se alcanzó la meta de seguidores
      if (gt.currentFollowers >= gt.goalFollowers && gt.autopilot?.enabled && gt.autopilot?.pauseOnGoal) {
        this.store.updateGrowthTargetAutopilot(gt.id, {
          enabled: false,
          status: 'paused_goal',
          nextRunAt: null,
          lastError: ''
        });
        this._logActivity('success', gt.handle, `META ALCANZADA en @${gt.handle} (${gt.currentFollowers}/${gt.goalFollowers}). Piloto automático pausado.`);
      }

      if (res.delta !== 0 && this.store.getGrowthFunnelConfig().enabled) {
        this._scheduleThrottledFunnelSync();
      }
    } else if (!res.ok && gt && !silent) {
      this._logActivity('warn', gt.handle, `No se pudo leer seguidores de @${gt.handle}: ${res.error}`);
    }
    this.emitState();
    return res;
  }

  async syncAllFollowers() {
    const targets = this.store.listGrowthTargets();
    const results = [];
    for (const gt of targets) {
      const r = await this.syncTargetFollowers(gt.id, { silent: false });
      results.push({ id: gt.id, handle: gt.handle, ok: r.ok, followers: r.target?.currentFollowers, delta: r.delta, error: r.error || null });
    }
    return results;
  }

  async _tickFollowerPoller() {
    if (this._isDestroyed || this._activePoll || !this.tiktokRunner) return;
    const targets = this.store.listGrowthTargets();
    if (!targets.length) return;

    const nowMs = Date.now();
    // Escoger solo 1 cuenta vencida por tick para no saturar TikTok
    let dueTarget = null;
    for (const gt of targets) {
      const pollMin = Math.max(5, Math.min(180, Number(gt.autopilot?.pollIntervalMin) || 15));
      const lastMs = Date.parse(gt.lastCheckedAt || 0) || 0;
      const hasHistory = Array.isArray(gt.followerHistory) && gt.followerHistory.length > 0;
      if (!hasHistory || (nowMs - lastMs) >= pollMin * 60 * 1000) {
        dueTarget = gt;
        break;
      }
    }
    if (!dueTarget) return;

    this._activePoll = true;
    try {
      await this.syncTargetFollowers(dueTarget.id, { silent: true });
    } finally {
      this._activePoll = false;
    }
  }

  _pickTopicsForTarget(target) {
    const ap = target.autopilot || {};
    const list = (Array.isArray(ap.topics) && ap.topics.length > 0)
      ? ap.topics
      : (NICHE_DEFAULT_TOPICS[String(target.niche || 'gaming').toLowerCase()] || NICHE_DEFAULT_TOPICS.gaming);
    const cursor = this._topicCursor.get(target.id) || 0;
    const rotated = [];
    for (let i = 0; i < list.length; i++) {
      rotated.push(list[(cursor + i) % list.length]);
    }
    this._topicCursor.set(target.id, (cursor + 1) % Math.max(1, list.length));
    return rotated;
  }

  async _fetchChannelClipsWithYtDlp(channelHandle, shortOnly = true) {
    const clean = cleanHandle(channelHandle);
    if (!clean) return [];
    const chanUrl = `https://www.youtube.com/@${clean}/${shortOnly ? 'shorts' : 'videos'}`;
    try {
      const { stdout } = await execFileAsync('yt-dlp', [
        '--flat-playlist',
        '--dump-json',
        '--playlist-end', '12',
        '--js-runtimes', 'node',
        '--',
        chanUrl
      ], { timeout: 22000, maxBuffer: 4 * 1024 * 1024 });
      const items = [];
      for (const line of String(stdout || '').split('\n')) {
        const trimmed = line.trim();
        if (!trimmed) continue;
        try {
          const j = JSON.parse(trimmed);
          const id = String(j.id || '').trim();
          if (!/^[a-zA-Z0-9_-]{11}$/.test(id)) continue;
          items.push({
            watch_url: `https://www.youtube.com/watch?v=${id}`,
            title: String(j.title || '').trim(),
            duration_sec: Number(j.duration) || 0,
            views: Number(j.view_count) || 0,
            channel_name: `@${clean}`
          });
        } catch {}
      }
      return items;
    } catch {
      return [];
    }
  }

  _matchesFilters(it, { usedSet, maxSourceDur, minViews, excludeWords }) {
    const url = it.watch_url || it.live_url || '';
    if (!url) return false;
    const vid = extractYouTubeVideoId(url);
    if (!vid || usedSet.has(vid) || usedSet.has(url)) return false;
    const d = Number(it.duration_sec) || 0;
    if (d > 0 && (d < 8 || d > maxSourceDur)) return false;
    const v = Number(it.views || it.viewers) || 0;
    if (minViews > 0 && v > 0 && v < minViews) return false;
    if (excludeWords.length > 0) {
      const titleLow = String(it.title || '').toLowerCase();
      if (excludeWords.some((w) => w && titleLow.includes(w))) return false;
    }
    return true;
  }

  async _discoverFreshCandidate(target) {
    const ap = target.autopilot || {};
    const usedSet = new Set(Array.isArray(ap.usedSourceIds) ? ap.usedSourceIds : []);
    const blockCrossAccount = ap.preventCrossAccountDupes !== false;
    if (blockCrossAccount) {
      for (const other of this.store.listGrowthTargets()) {
        for (const sid of (other.autopilot?.usedSourceIds || [])) {
          if (sid) usedSet.add(sid);
        }
      }
    }
    for (const c of this.clips) {
      if ((blockCrossAccount || c.targetId === target.id) && (c.sourceVideoId || c.sourceUrl)) {
        usedSet.add(c.sourceVideoId || extractYouTubeVideoId(c.sourceUrl));
      }
    }
    for (const p of this.publishHistory) {
      if ((blockCrossAccount || p.targetId === target.id) && p.sourceVideoId) usedSet.add(p.sourceVideoId);
    }

    // 1. Cola manual de URLs (prioridad absoluta)
    const queue = Array.isArray(ap.manualQueue) ? [...ap.manualQueue] : [];
    while (queue.length > 0) {
      const nextUrl = queue.shift();
      const vid = extractYouTubeVideoId(nextUrl);
      if (!vid || usedSet.has(vid)) continue;
      this.store.updateGrowthTargetAutopilot(target.id, { manualQueue: queue });
      return {
        item: { watch_url: nextUrl, title: '', duration_sec: 0, views: 0 },
        topic: 'Cola manual'
      };
    }

    const maxSourceDur = ap.shortOnly ? 360 : 1800;
    const minViews = Math.max(0, Number(ap.minViews) || 0);
    const excludeWords = (Array.isArray(ap.excludeKeywords) ? ap.excludeKeywords : []).map((w) => String(w || '').toLowerCase()).filter(Boolean);

    // 2. Canales favoritos de YouTube (@canales) si existen (alternando con temas)
    const channels = Array.isArray(ap.sourceChannels) ? ap.sourceChannels : [];
    const preferChannel = channels.length > 0 && (Math.random() < 0.5 || !ap.topics?.length);
    if (preferChannel) {
      const ch = channels[Math.floor(Math.random() * channels.length)];
      const chItems = await this._fetchChannelClipsWithYtDlp(ch, Boolean(ap.shortOnly));
      const freshCh = chItems.filter((it) => this._matchesFilters(it, { usedSet, maxSourceDur, minViews, excludeWords }));
      if (freshCh.length > 0) {
        const pool = freshCh.slice(0, Math.min(5, freshCh.length));
        const chosen = pool[Math.floor(Math.random() * pool.length)];
        return { item: chosen, topic: `@${cleanHandle(ch)}` };
      }
    }

    if (!this.discovery) {
      throw new Error('Servicio de búsqueda YouTube no disponible.');
    }

    // 3. Búsqueda por temas/keywords con filtros anti-duplicado, vistas mínimas y exclusiones
    const topics = this._pickTopicsForTarget(target).slice(0, 3);
    for (const topic of topics) {
      const res = await this.discovery.searchVideos({
        keyword: topic,
        limit: 20,
        shortOnly: Boolean(ap.shortOnly),
        forceRefresh: true
      });
      if (!res?.success || !Array.isArray(res.items) || res.items.length === 0) {
        continue;
      }
      const fresh = res.items.filter((it) => this._matchesFilters(it, { usedSet, maxSourceDur, minViews, excludeWords }));
      if (fresh.length > 0) {
        fresh.sort((a, b) => (Number(b.views || b.viewers) || 0) - (Number(a.views || a.viewers) || 0));
        const pool = fresh.slice(0, Math.min(5, fresh.length));
        const chosen = pool[Math.floor(Math.random() * pool.length)];
        return { item: chosen, topic };
      }
    }
    throw new Error(`No se encontraron videos nuevos en YouTube para los temas/filtros configurados (${topics.join(', ')}).`);
  }

  async runAutopilotCycle(targetId, { manual = false, dryRun = false } = {}) {
    if (!manual && this.isGlobalPaused()) {
      return { ok: false, skipped: true, reason: 'global_paused' };
    }
    if (this._activeAutopilotTargetId || this._activeRender || this._activeUpload) {
      throw new Error('Hay otro proceso de render o subida en ejecución. Espera un momento.');
    }
    const target = this.store.getGrowthTarget(targetId);
    if (!target) throw new Error('Campaña no encontrada.');
    const ap = target.autopilot || {};
    const effectiveReviewOnly = Boolean(dryRun || ap.reviewOnly);

    if (!manual && ap.pauseOnGoal && (target.canGoLive || target.currentFollowers >= target.goalFollowers)) {
      this.store.updateGrowthTargetAutopilot(target.id, {
        enabled: false,
        status: 'paused_goal',
        nextRunAt: null
      });
      this.emitState();
      return { ok: false, skipped: true, reason: 'goal_reached' };
    }

    if (ap.autoUpload && !effectiveReviewOnly) {
      // Pre-validar que existe cuenta TikTok con cookies antes de gastar CPU renderizando
      this._resolveTikTokAccountForUpload({
        accountId: target.accountId,
        targetId: target.id,
        handle: target.handle
      });
    }

    const nowIso = new Date().toISOString();
    const todayKey = getLocalDateKey();
    const currentUploadsToday = ap.uploadsTodayDate === todayKey ? (ap.uploadsToday || 0) : 0;

    this._activeAutopilotTargetId = target.id;
    this.store.updateGrowthTargetAutopilot(target.id, {
      status: 'running',
      lastRunAt: nowIso,
      lastError: ''
    });
    this.emitState();
    this._logActivity('info', target.handle, `${manual ? '[Manual] ' : '[Auto] '}Iniciando ciclo para @${target.handle}...`);

    try {
      const sourceMode = ['cdrama_narrated', 'epic_moments', 'tiktok_stories', 'original_v5', 'hybrid', 'youtube_clips'].includes(ap.sourceMode) ? ap.sourceMode : 'cdrama_narrated';
      const hasManualQueue = Array.isArray(ap.manualQueue) && ap.manualQueue.length > 0;
      const cdramaAvailable = fs.existsSync(TIKTOK_CDRAMA_SCRIPT);
      const storiesAvailable = fs.existsSync(TIKTOK_STORY_SCRIPT);
      const v5Available = fs.existsSync(V5_DIRECTOR_SCRIPT);
      const useCDrama = cdramaAvailable && (sourceMode === 'cdrama_narrated' || sourceMode === 'epic_moments');
      const useTikTokStories = !hasManualQueue && !useCDrama && storiesAvailable && sourceMode === 'tiktok_stories';
      const useOriginalV5 = !hasManualQueue && !useCDrama && !useTikTokStories && v5Available && (
        sourceMode === 'original_v5' ||
        (sourceMode === 'hybrid' && ((Number(target.clipsPosted) || 0) % 2 === 0))
      );

      let clip = null;
      let topic = '';
      if (useCDrama) {
        const queuedUrl = hasManualQueue ? String(ap.manualQueue[0] || '').trim() : '';
        const suspLvl = ['normal', 'high', 'extreme'].includes(ap.suspenseLevel) ? ap.suspenseLevel : 'high';
        const eng = ['hybrid_remotion', 'ffmpeg_fast'].includes(ap.renderEngine) ? ap.renderEngine : 'hybrid_remotion';
        this._logActivity(
          'info',
          target.handle,
          sourceMode === 'epic_moments'
            ? `Modo epic_moments (suspenso: ${suspLvl}, motor: ${eng}): produciendo momento épico/viral...`
            : `Modo cdrama_narrated (suspenso: ${suspLvl}, motor: ${eng}): produciendo episodio con hilo narrativo...`
        );
        clip = await this._generateCDramaClipForTarget(target, { manualUrl: queuedUrl, sourceMode });
        if (queuedUrl) {
          this.store.updateGrowthTargetAutopilot(target.id, { manualQueue: ap.manualQueue.slice(1) });
        }
        topic = clip.topicUsed || (sourceMode === 'epic_moments' ? 'Momento Épico' : 'Novela Suspenso');
      } else if (useTikTokStories) {
        this._logActivity('info', target.handle, `Modo tiktok_stories: creando historia/misterio gamer 100% exclusivo para TikTok...`);
        clip = await this._generateTikTokStoryClipForTarget(target);
        topic = clip.topicUsed || 'TikTok Story';
      } else if (useOriginalV5) {
        this._logActivity('info', target.handle, `Modo ${sourceMode}: produciendo video 100% original V5 (cero reciclaje, FYP-safe)...`);
        clip = await this._generateOriginalV5ClipForTarget(target);
        topic = clip.topicUsed || 'Original V5';
      } else {
        const discovered = await this._discoverFreshCandidate(target);
        const item = discovered.item;
        topic = discovered.topic;
        const sourceUrl = item.watch_url || item.live_url;
        const sourceId = extractYouTubeVideoId(sourceUrl);
        const sourceDur = Number(item.duration_sec) || 0;
        const clipDur = Math.max(8, Math.min(60, Number(ap.clipDurationSec) || 22));
        const startSec = sourceDur > clipDur + 25
          ? Math.floor(sourceDur * (0.15 + Math.random() * 0.25))
          : 0;

        this._logActivity('info', target.handle, `Tema "${topic}" → video encontrado: "${(item.title || sourceId).slice(0, 65)}"`);

        const { donePromise } = await this._createClipRenderJob({
          sourceUrl,
          targetId: target.id,
          startSec,
          durationSec: clipDur,
          bottomBadge: ap.customBadge || '',
          extraHashtags: ap.customHashtags || '',
          mode: ap.mode || 'vertical_blur',
          quality: ap.quality || '1080p30',
          style: ap.style || 'tiktok',
          niche: target.niche || 'gaming',
          burnHook: ap.burnHook !== false,
          hookDurationSec: ap.hookDurationSec ?? 5,
          burnBadge: Boolean(ap.burnBadge),
          progressBar: ap.progressBar !== false,
          antiDuplicate: ap.antiDuplicate !== false,
          mirror: Boolean(ap.mirror),
          loudnorm: ap.loudnorm !== false,
          autoDubEs: ap.autoDubEs !== false,
          dubVoice: ap.dubVoice || 'qwen3:ryan',
          enableSfx: ap.enableSfx !== false,
          burnSubtitles: ap.burnSubtitles !== false,
          dynamicZoom: ap.dynamicZoom !== false,
          aiLanguage: ap.aiLanguage || 'es',
          aiTone: ap.aiTone || 'viral',
          autoGenerated: true,
          topicUsed: topic
        });
        clip = await donePromise;

        const updatedUsed = [...(ap.usedSourceIds || []), sourceId].slice(-120);
        this.store.updateGrowthTargetAutopilot(target.id, { usedSourceIds: updatedUsed });
      }

      let uploadRes = null;
      if (ap.autoUpload && !effectiveReviewOnly) {
        uploadRes = await this.uploadClipToTikTok(clip.id, {
          accountId: target.accountId,
          targetId: target.id,
          visibility: ap.visibility || 'public',
          allowComments: ap.allowComments !== false,
          allowDuet: ap.allowDuet !== false,
          allowStitch: ap.allowStitch !== false,
          dryRun,
          deleteAfterUpload: Boolean(ap.deleteAfterUpload) && !dryRun
        });

        if (!uploadRes.ok) {
          const code = uploadRes.code || 'error';
          if (code === 'captcha_required') {
            this.store.updateGrowthTargetAutopilot(target.id, {
              enabled: false,
              status: 'paused_captcha',
              lastError: uploadRes.error || 'TikTok solicitó CAPTCHA',
              nextRunAt: null
            });
          } else if (['auth_expired', 'auth_missing', 'cookies_error', 'cookies_missing'].includes(code)) {
            this.store.updateGrowthTargetAutopilot(target.id, {
              enabled: false,
              status: 'paused_auth',
              lastError: uploadRes.error || 'Sesión expirada en TikTok Studio',
              nextRunAt: null
            });
          } else {
            const nextErrs = (ap.consecutiveErrors || 0) + 1;
            const autoPause = nextErrs >= 3;
            const retryAt = autoPause ? null : new Date(Date.now() + 30 * 60 * 1000).toISOString();
            this.store.updateGrowthTargetAutopilot(target.id, {
              enabled: autoPause ? false : ap.enabled,
              status: 'error',
              consecutiveErrors: nextErrs,
              lastError: uploadRes.error || 'Error subiendo video',
              nextRunAt: retryAt
            });
          }
          this.emitState();
          return { ok: false, clip, upload: uploadRes, error: uploadRes.error };
        }
      }

      if (effectiveReviewOnly && ap.autoUpload) {
        this._logActivity('info', target.handle, `Modo Borrador activo: clip "${clip.sourceTitle || clip.id}" guardado en Clips Listos para revisión manual (no publicado).`);
      }

      const freshTarget = this.store.getGrowthTarget(target.id);
      const nextUploads = effectiveReviewOnly ? currentUploadsToday : currentUploadsToday + 1;
      const patch = {
        uploadsToday: nextUploads,
        uploadsTodayDate: todayKey,
        lastUploadAt: effectiveReviewOnly ? ap.lastUploadAt : new Date().toISOString(),
        consecutiveErrors: 0,
        lastError: '',
        status: freshTarget?.autopilot?.enabled ? 'waiting' : 'idle'
      };
      patch.nextRunAt = freshTarget?.autopilot?.enabled
        ? computeNextRunAt({ ...freshTarget.autopilot, ...patch }, Date.now(), { applyJitter: true })
        : null;
      this.store.updateGrowthTargetAutopilot(target.id, patch);
      this.emitState();

      // Refrescar conteo de videos y seguidores en segundo plano 15s después de publicar
      if (!dryRun && this.tiktokRunner) {
        const t = setTimeout(() => {
          if (!this._isDestroyed) this.syncTargetFollowers(target.id, { silent: true }).catch(() => {});
        }, 15000);
        if (typeof t.unref === 'function') t.unref();
      }

      return { ok: true, clip, upload: uploadRes, topic };
    } catch (err) {
      const fresh = this.store.getGrowthTarget(target.id);
      const curAp = fresh?.autopilot || ap;
      const nextErrs = (curAp.consecutiveErrors || 0) + 1;
      const autoPause = !manual && nextErrs >= 3;
      this.store.updateGrowthTargetAutopilot(target.id, {
        enabled: autoPause ? false : curAp.enabled,
        status: 'error',
        consecutiveErrors: nextErrs,
        lastError: err.message || 'Error en ciclo de piloto automático',
        nextRunAt: (!autoPause && curAp.enabled) ? new Date(Date.now() + 25 * 60 * 1000).toISOString() : null
      });
      this._logActivity('error', target.handle, `Ciclo fallido en @${target.handle}: ${err.message}`);
      this.emitState();
      if (manual) throw err;
      return { ok: false, error: err.message };
    } finally {
      this._activeAutopilotTargetId = null;
    }
  }

  async _tickStudioAuditor() {
    if (
      this._isDestroyed ||
      this.isGlobalPaused() ||
      this._activeStudioAudit ||
      this._activeAutopilotTargetId ||
      this._activeRender ||
      this._activeUpload
    ) {
      return;
    }
    const targets = this.store.listGrowthTargets();
    if (!targets.length) return;

    const nowMs = Date.now();
    let dueTarget = null;
    for (const gt of targets) {
      const ap = gt.autopilot || {};
      if (!ap.enabled) continue;
      const { runner } = this._getRunnerForTarget(gt);
      if (!runner) continue;
      try {
        this._resolveTikTokAccountForUpload({
          accountId: gt.accountId,
          targetId: gt.id,
          handle: gt.handle
        });
      } catch {
        continue;
      }

      const lastAuditMs = Date.parse(gt.studioAudit?.checkedAt || 0) || 0;
      const lastAuditOk = gt.studioAudit?.ok !== false;
      const requiredIntervalMs = lastAuditOk ? STUDIO_AUDIT_INTERVAL_MS : STUDIO_AUDIT_RETRY_BACKOFF_MS;
      const lastAttemptMs = this._studioAuditAttemptAt.get(gt.id) || 0;
      if (lastAuditMs > 0 && (nowMs - lastAuditMs) < requiredIntervalMs) continue;
      if (lastAttemptMs > 0 && (nowMs - lastAttemptMs) < STUDIO_AUDIT_RETRY_BACKOFF_MS) continue;

      dueTarget = gt;
      break;
    }
    if (!dueTarget) return;

    this._activeStudioAudit = true;
    this._studioAuditAttemptAt.set(dueTarget.id, nowMs);
    try {
      await this.auditTargetStudioHealth(dueTarget.id, { allowAutoPause: true });
    } catch (err) {
      this._logActivity('warn', dueTarget.handle, `Auditoría automática FYP fallida en @${dueTarget.handle}: ${err.message || err}`);
    } finally {
      this._activeStudioAudit = false;
    }
  }

  async _tickAutopilotScheduler() {
    if (this._isDestroyed || this.isGlobalPaused() || this._activeAutopilotTargetId || this._activeRender || this._activeUpload || this._activeStudioAudit) return;
    const targets = this.store.listGrowthTargets();
    const now = new Date();
    const nowMs = now.getTime();
    const todayKey = getLocalDateKey(now);

    for (const gt of targets) {
      const ap = gt.autopilot || {};
      if (!ap.enabled) continue;

      // Cooldown / enfriamiento activo: omitir sin desactivar el piloto (se reanuda solo al vencer)
      const cooldownTs = ap.cooldownUntil ? (Date.parse(ap.cooldownUntil) || 0) : 0;
      if (cooldownTs > nowMs) {
        if (ap.status !== 'cooldown' || ap.nextRunAt !== ap.cooldownUntil) {
          this.store.updateGrowthTargetAutopilot(gt.id, {
            status: 'cooldown',
            nextRunAt: ap.cooldownUntil
          });
          this.emitState();
        }
        continue;
      } else if (ap.cooldownUntil) {
        this.store.updateGrowthTargetAutopilot(gt.id, {
          cooldownUntil: null,
          status: 'waiting',
          nextRunAt: null
        });
      }

      // Pre-flight Guard: en modo cdrama_narrated o epic_moments, omitir si la cuenta no tiene serie/fuente asignada (evita errores en bucle)
      const modeCheck = ap.sourceMode || 'cdrama_narrated';
      const hasManualQ = Array.isArray(ap.manualQueue) && ap.manualQueue.length > 0;
      if ((modeCheck === 'cdrama_narrated' || modeCheck === 'epic_moments') && !hasManualQ && !this._hasAssignedSeriesForHandle(gt.handle, modeCheck)) {
        const sourceLabel = modeCheck === 'epic_moments' ? 'video/fuente de Momentos Épicos' : 'serie';
        if (ap.status !== 'waiting_series' || ap.nextRunAt) {
          this.store.updateGrowthTargetAutopilot(gt.id, {
            status: 'waiting_series',
            nextRunAt: null,
            lastError: `Sin ${sourceLabel} asignada para @${gt.handle}. Asígnale una en "Novelas y Momentos Épicos".`
          });
          this.emitState();
        }
        continue;
      }

      if (ap.pauseOnGoal && (gt.canGoLive || gt.currentFollowers >= gt.goalFollowers)) {
        this.store.updateGrowthTargetAutopilot(gt.id, {
          enabled: false,
          status: 'paused_goal',
          nextRunAt: null
        });
        this._logActivity('success', gt.handle, `Meta alcanzada en @${gt.handle} (${gt.currentFollowers}/${gt.goalFollowers}). Piloto automático pausado.`);
        this.emitState();
        continue;
      }

      const uploadsToday = ap.uploadsTodayDate === todayKey ? (ap.uploadsToday || 0) : 0;
      const activeDays = Array.isArray(ap.activeDays) && ap.activeDays.length ? ap.activeDays : [0, 1, 2, 3, 4, 5, 6];
      const nextRunAt = ap.nextRunAt && Date.parse(ap.nextRunAt) > nowMs
        ? ap.nextRunAt
        : computeNextRunAt({ ...ap, uploadsToday, uploadsTodayDate: todayKey }, nowMs);
      if (nextRunAt !== ap.nextRunAt || ((ap.status === 'idle' || ap.status === 'waiting_series') && ap.enabled)) {
        this.store.updateGrowthTargetAutopilot(gt.id, {
          uploadsToday,
          uploadsTodayDate: todayKey,
          status: 'waiting',
          lastError: ap.status === 'waiting_series' ? '' : ap.lastError,
          nextRunAt
        });
      }

      if (uploadsToday >= (ap.videosPerDay || 3)) continue;
      if (!activeDays.includes(now.getDay())) continue;
      if (!isWithinActiveHours(ap.activeHoursStart, ap.activeHoursEnd, now)) continue;

      if (ap.pauseWhileLive !== false && gt.accountId && this.manager?.listStreams) {
        const isLiveNow = this.manager.listStreams().some(
          (st) => ['running', 'starting'].includes(st.status) && (st.account?.id === gt.accountId || st.config?.accountId === gt.accountId)
        );
        if (isLiveNow) continue;
      }

      const scheduledTs = Date.parse(ap.nextRunAt || 0) || 0;
      if (scheduledTs > nowMs) continue;

      const minIntervalMs = Math.max(15, Number(ap.minIntervalMin) || 180) * 60 * 1000;
      const lastTs = Math.max(
        Date.parse(ap.lastUploadAt || 0) || 0,
        Date.parse(ap.lastRunAt || 0) || 0
      );
      if (lastTs > 0 && !scheduledTs && (nowMs - lastTs) < minIntervalMs) continue;

      // Ejecutar solo 1 campaña por tick para no saturar CPU/RAM de HADES
      await this.runAutopilotCycle(gt.id, { manual: false, dryRun: false });
      return;
    }
  }

  markClipPosted(clipId) {
    const clip = this.clips.find((c) => c.id === clipId);
    if (!clip) throw new Error('Clip no encontrado.');
    const wasPosted = Boolean(clip.posted);
    clip.posted = true;
    clip.postedAt = new Date().toISOString();
    clip.uploadStatus = 'published';
    this._saveClipsIndex();
    if (!wasPosted && clip.targetId) {
      this.store.adjustGrowthTargetStats(clip.targetId, { clipsPostedDelta: 1 });
    }
    this.emitState();
    return { ...clip };
  }

  deleteClip(clipId) {
    const idx = this.clips.findIndex((c) => c.id === clipId);
    if (idx === -1) throw new Error('Clip no encontrado.');
    const [removed] = this.clips.splice(idx, 1);
    if (removed?.filename) {
      const p = path.join(CLIPS_DIR, path.basename(removed.filename));
      try { if (fs.existsSync(p)) fs.unlinkSync(p); } catch {}
    }
    this._saveClipsIndex();
    this.emitState();
    return { deleted: true, id: clipId };
  }

  destroy() {
    this._isDestroyed = true;
    if (this.alerts && this._onAlertEvent) {
      this.alerts.off?.('tiktok_live_event', this._onAlertEvent);
      this._onAlertEvent = null;
    }
    if (this._syncThrottleTimer) {
      clearTimeout(this._syncThrottleTimer);
      this._syncThrottleTimer = null;
    }
    if (this._schedulerTimer) {
      clearInterval(this._schedulerTimer);
      this._schedulerTimer = null;
    }
    if (this._pollerTimer) {
      clearInterval(this._pollerTimer);
      this._pollerTimer = null;
    }
    if (this._studioAuditTimer) {
      clearInterval(this._studioAuditTimer);
      this._studioAuditTimer = null;
    }
    this.removeAllListeners();
  }
}
