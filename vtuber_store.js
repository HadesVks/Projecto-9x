import { execFile } from 'child_process';
import fs from 'fs';
import path from 'path';
import { fileURLToPath } from 'url';
import { promisify } from 'util';

const execFileAsync = promisify(execFile);
const __filename = fileURLToPath(import.meta.url);
const __dirname = path.dirname(__filename);

export const VTUBER_PROFILES_DIR = path.join(__dirname, 'dance_party', 'vtuber_profiles');
export const VTUBER_FLOW_PLAN_PATH = path.join(__dirname, 'data', 'vtuber_flow_plan.json');
export const VTUBER_CORE_CLIP_STATES = ['idle', 'wave', 'talk', 'happy', 'hype'];
export const VTUBER_CLIP_STATES = ['idle', 'wave', 'talk', 'happy', 'hype', 'listen'];

const CLIP_STATE_VARIANT_RE = /^(idle|wave|talk|happy|hype|listen)(?:_([1-9]\d?))?$/;

fs.mkdirSync(VTUBER_PROFILES_DIR, { recursive: true });

export function sanitizeVtuberProfileId(raw) {
  const clean = String(raw || 'default')
    .trim()
    .toLowerCase()
    .replace(/[^a-z0-9_-]/g, '_')
    .replace(/_+/g, '_')
    .replace(/^_+|_+$/g, '')
    .slice(0, 32);
  return clean || 'default';
}

function readFlowPlanPersona() {
  try {
    if (!fs.existsSync(VTUBER_FLOW_PLAN_PATH)) return null;
    const stat = fs.statSync(VTUBER_FLOW_PLAN_PATH);
    const raw = JSON.parse(fs.readFileSync(VTUBER_FLOW_PLAN_PATH, 'utf-8'));
    const sp = raw?.suggested_persona || raw?.suggestedPersona || raw?.persona_config || null;
    if (!sp || typeof sp !== 'object') return null;
    const persona = String(sp.persona || '').trim().slice(0, 500);
    if (!persona) return null;
    return {
      name: String(sp.name || 'Bambi').trim().slice(0, 28) || 'Bambi',
      lang: sp.lang === 'en' ? 'en' : 'es',
      persona,
      mtimeMs: Math.floor(stat.mtimeMs)
    };
  } catch {
    return null;
  }
}

function defaultProfileData(id = 'default') {
  const plan = id === 'default' ? readFlowPlanPersona() : null;
  return {
    id,
    name: plan ? plan.name : (id === 'default' ? 'Streamer IA' : id),
    persona: plan
      ? plan.persona
      : 'Eres una streamer joven carismática, cercana, simpática y energética transmitiendo en vivo en TikTok. Respondes con naturalidad como una persona real, saludas con cariño y haces conversación amena.',
    voice: '',
    lang: plan ? plan.lang : 'es',
    showChat: true,
    showSubtitles: true,
    ...(plan ? { planSyncedMs: plan.mtimeMs } : {}),
    updatedAt: new Date().toISOString()
  };
}

export function ensureDefaultVtuberProfile() {
  const dir = path.join(VTUBER_PROFILES_DIR, 'default');
  const metaPath = path.join(dir, 'profile.json');
  if (!fs.existsSync(metaPath)) {
    fs.mkdirSync(dir, { recursive: true });
    fs.writeFileSync(metaPath, JSON.stringify(defaultProfileData('default'), null, 2), 'utf-8');
    return;
  }
  const plan = readFlowPlanPersona();
  if (!plan) return;
  try {
    const existing = JSON.parse(fs.readFileSync(metaPath, 'utf-8'));
    const prevSynced = Number(existing.planSyncedMs || 0);
    if (plan.mtimeMs > prevSynced) {
      const updatedMs = existing.updatedAt ? Date.parse(existing.updatedAt) : 0;
      const isDefaultPlaceholder = existing.name === 'Streamer IA' || !prevSynced;
      if (isDefaultPlaceholder || !updatedMs || plan.mtimeMs >= updatedMs) {
        const synced = {
          ...existing,
          id: 'default',
          name: plan.name,
          lang: plan.lang,
          persona: plan.persona,
          planSyncedMs: plan.mtimeMs,
          updatedAt: new Date().toISOString()
        };
        fs.writeFileSync(metaPath, JSON.stringify(synced, null, 2), 'utf-8');
      }
    }
  } catch {}
}

function discoverStateClipVariants(dir, state) {
  if (!fs.existsSync(dir)) return [];
  const pat = new RegExp(`^${state}(?:_(\\d+))?\\.mp4$`, 'i');
  const found = [];
  let entries = [];
  try {
    entries = fs.readdirSync(dir, { withFileTypes: true });
  } catch {
    return [];
  }
  for (const ent of entries) {
    if (!ent.isFile()) continue;
    const m = pat.exec(ent.name);
    if (!m) continue;
    const fp = path.join(dir, ent.name);
    try {
      const stat = fs.statSync(fp);
      if (stat.size > 1024) {
        found.push({
          filename: ent.name,
          order: m[1] ? Number(m[1]) : 0,
          sizeKb: Math.round(stat.size / 1024),
          mtimeMs: stat.mtimeMs,
          mtime: stat.mtime.toISOString()
        });
      }
    } catch {}
  }
  found.sort((a, b) => (a.order - b.order) || a.filename.localeCompare(b.filename));
  return found;
}

export function getVtuberProfile(rawId = 'default') {
  ensureDefaultVtuberProfile();
  const id = sanitizeVtuberProfileId(rawId);
  const dir = path.join(VTUBER_PROFILES_DIR, id);
  const metaPath = path.join(dir, 'profile.json');
  let meta = defaultProfileData(id);
  if (fs.existsSync(metaPath)) {
    try {
      const parsed = JSON.parse(fs.readFileSync(metaPath, 'utf-8'));
      meta = { ...meta, ...parsed, id };
    } catch {}
  }
  const clips = {};
  let readyCount = 0;
  let readyStatesCount = 0;
  let totalClipFiles = 0;
  for (const st of VTUBER_CLIP_STATES) {
    const variants = discoverStateClipVariants(dir, st);
    if (variants.length > 0) {
      const latestMs = Math.max(...variants.map((v) => v.mtimeMs));
      const sizeKb = variants.reduce((sum, v) => sum + v.sizeKb, 0);
      clips[st] = {
        ready: true,
        sizeKb,
        mtime: new Date(latestMs).toISOString(),
        variants: variants.map((v) => v.filename),
        variantCount: variants.length
      };
      readyStatesCount += 1;
      totalClipFiles += variants.length;
      if (VTUBER_CORE_CLIP_STATES.includes(st)) {
        readyCount += 1;
      }
    } else {
      clips[st] = { ready: false, sizeKb: 0, mtime: null, variants: [], variantCount: 0 };
    }
  }
  return {
    ...meta,
    clips,
    readyCount,
    readyStatesCount,
    totalClipFiles,
    hasIdle: Boolean(clips.idle?.ready)
  };
}

export function listVtuberProfiles() {
  ensureDefaultVtuberProfile();
  const entries = fs.readdirSync(VTUBER_PROFILES_DIR, { withFileTypes: true });
  const profiles = [];
  for (const ent of entries) {
    if (!ent.isDirectory()) continue;
    const id = sanitizeVtuberProfileId(ent.name);
    if (id !== ent.name) continue;
    profiles.push(getVtuberProfile(id));
  }
  profiles.sort((a, b) => (a.id === 'default' ? -1 : b.id === 'default' ? 1 : a.name.localeCompare(b.name)));
  return profiles;
}

export function saveVtuberProfile(input = {}) {
  const id = sanitizeVtuberProfileId(input.id || input.name || 'default');
  const dir = path.join(VTUBER_PROFILES_DIR, id);
  fs.mkdirSync(dir, { recursive: true });
  const existing = getVtuberProfile(id);
  const next = {
    id,
    name: String(input.name ?? existing.name ?? id).trim().slice(0, 28) || id,
    persona: String(input.persona ?? existing.persona ?? '').trim().slice(0, 500),
    voice: String(input.voice ?? existing.voice ?? '').trim().slice(0, 80),
    lang: input.lang === 'en' ? 'en' : 'es',
    showChat: input.showChat !== undefined ? Boolean(input.showChat) : existing.showChat !== false,
    showSubtitles: input.showSubtitles !== undefined ? Boolean(input.showSubtitles) : existing.showSubtitles !== false,
    ...(existing.planSyncedMs ? { planSyncedMs: existing.planSyncedMs } : {}),
    updatedAt: new Date().toISOString()
  };
  fs.writeFileSync(path.join(dir, 'profile.json'), JSON.stringify(next, null, 2), 'utf-8');
  return getVtuberProfile(id);
}

export function deleteVtuberProfile(rawId) {
  const id = sanitizeVtuberProfileId(rawId);
  if (id === 'default') {
    throw new Error('No se puede eliminar el perfil default.');
  }
  const dir = path.join(VTUBER_PROFILES_DIR, id);
  if (!fs.existsSync(dir)) {
    throw new Error('Perfil VTuber no encontrado.');
  }
  fs.rmSync(dir, { recursive: true, force: true });
  return { deleted: id };
}

export async function saveVtuberClipBuffer(rawId, rawState, buffer) {
  const id = sanitizeVtuberProfileId(rawId);
  const stateKey = String(rawState || '').trim().toLowerCase();
  if (!CLIP_STATE_VARIANT_RE.test(stateKey)) {
    throw new Error(`Estado inválido: ${stateKey}. Usa: ${VTUBER_CLIP_STATES.join(', ')} (o variantes como idle_1, talk_2)`);
  }
  if (!Buffer.isBuffer(buffer) || buffer.length < 2048) {
    throw new Error('Archivo de video vacío o demasiado pequeño.');
  }
  const dir = path.join(VTUBER_PROFILES_DIR, id);
  fs.mkdirSync(dir, { recursive: true });
  if (!fs.existsSync(path.join(dir, 'profile.json'))) {
    saveVtuberProfile({ id, name: id });
  }

  const tmpIn = path.join(dir, `.__raw_${stateKey}_${Date.now()}.bin`);
  const tmpOut = path.join(dir, `.__norm_${stateKey}_${Date.now()}.mp4`);
  const finalOut = path.join(dir, `${stateKey}.mp4`);

  fs.writeFileSync(tmpIn, buffer);
  try {
    // Normalize Google Flow / Veo clip to exact 720x1280 @ 24fps H.264 silent for zero-hitch live switching
    await execFileAsync('ffmpeg', [
      '-y',
      '-hide_banner',
      '-loglevel', 'error',
      '-i', tmpIn,
      '-t', '10',
      '-vf', 'scale=720:1280:force_original_aspect_ratio=increase,crop=720:1280,fps=24,format=yuv420p',
      '-an',
      '-c:v', 'libx264',
      '-preset', 'veryfast',
      '-crf', '21',
      '-movflags', '+faststart',
      tmpOut
    ], { timeout: 60000 });

    if (!fs.existsSync(tmpOut) || fs.statSync(tmpOut).size < 1024) {
      throw new Error('FFmpeg no pudo generar el clip normalizado.');
    }
    fs.renameSync(tmpOut, finalOut);
  } finally {
    try { fs.unlinkSync(tmpIn); } catch {}
    try { if (fs.existsSync(tmpOut)) fs.unlinkSync(tmpOut); } catch {}
  }

  return getVtuberProfile(id);
}

export function deleteVtuberClip(rawId, rawState) {
  const id = sanitizeVtuberProfileId(rawId);
  const stateKey = String(rawState || '').trim().toLowerCase();
  if (!CLIP_STATE_VARIANT_RE.test(stateKey)) {
    throw new Error('Estado inválido.');
  }
  const fp = path.join(VTUBER_PROFILES_DIR, id, `${stateKey}.mp4`);
  if (fs.existsSync(fp)) {
    fs.unlinkSync(fp);
  }
  return getVtuberProfile(id);
}

export function buildGoogleFlowPrompts({ subject = '', setting = '' } = {}) {
  const subj = String(subject || '').trim() || 'a charismatic 24-year-old Latina woman with warm eyes, dark wavy hair, wearing a stylish casual streetwear jacket and sleek headphones';
  const env = String(setting || '').trim() || 'a cozy modern streaming bedroom studio with soft purple and cyan LED ambient lights, a professional broadcast microphone on a boom arm, shallow depth of field';
  const base = `Vertical 9:16 portrait shot, static locked tripod webcam framing from chest up, photorealistic 4K live stream footage of ${subj}, sitting in ${env}. Natural skin texture, realistic studio key light, steady eye contact with the camera, zero camera movement, seamless loop friendly.`;

  return {
    idle: `${base} She is relaxed and attentive, breathing gently, blinking naturally, giving a subtle warm smile while waiting for live chat messages.`,
    listen: `${base} She leans in subtly with attentive curiosity while reading live chat messages, nodding gently with a warm interested expression before replying.`,
    wave: `${base} She lights up with a joyful genuine smile, raises her right hand and waves warmly at the camera to greet a viewer who just joined the live stream, then lowers her hand gently.`,
    talk: `${base} She is speaking naturally and expressively directly to the camera as if chatting with viewers in a live stream, subtle head nods, natural mouth movement and light hand gestures.`,
    happy: `${base} She laughs warmly, smiles brightly, tilts her head playfully and makes a quick thumbs up or heart gesture with her hands to thank a new follower.`,
    hype: `${base} She reacts with huge genuine excitement and amazed joy to a big live stream gift, clapping her hands enthusiastically with a big radiant smile and celebratory energy.`
  };
}
