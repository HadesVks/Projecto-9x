import crypto from 'crypto';
import { EventEmitter } from 'events';
import fs from 'fs';
import path from 'path';
import { fileURLToPath } from 'url';
import { getVtuberProfile } from './vtuber_store.js';

const __filename = fileURLToPath(import.meta.url);
const __dirname = path.dirname(__filename);

const TTS_CACHE_DIR = path.join(__dirname, 'alerts', 'tts_cache');
const VOICE_SERVER_URL = process.env.P9X_VOICE_SERVER_URL || 'http://127.0.0.1:5002';
const LLM_ENDPOINT = process.env.P9X_LLM_ENDPOINT || 'http://127.0.0.1:11434/v1/chat/completions';
const MAX_TTS_FILES = 24;
const MAX_RECENT_SPEAKS = 25;

fs.mkdirSync(TTS_CACHE_DIR, { recursive: true });

function cleanSpokenText(raw = '') {
  return String(raw || '')
    .replace(/https?:\/\/\S+/gi, '')
    .replace(/[\uD800-\uDBFF][\uDC00-\uDFFF]/g, '')
    .replace(/[#*_`~<>|\\]/g, ' ')
    .replace(/\s+/g, ' ')
    .trim()
    .slice(0, 220);
}

function cleanAiOutput(raw = '') {
  let out = String(raw || '');
  const endTag = out.indexOf('</think>');
  if (endTag !== -1 && !out.slice(0, endTag).includes('<think>')) {
    out = out.slice(endTag + 8);
  }
  out = out.replace(/<think>[\s\S]*?<\/think>/gi, '').replace(/<think>[\s\S]*$/gi, '');
  return cleanSpokenText(out.replace(/^["'«]+|["'»]+$/g, ''));
}

export function renderTtsTemplate(template, vars = {}) {
  const userStr = String(vars.user || 'amigo').slice(0, 28);
  const giftStr = String(vars.gift || 'un regalo').slice(0, 40);
  const coinsStr = String(vars.coins || 1);
  const textStr = String(vars.text || '').slice(0, 140);
  return cleanSpokenText(
    String(template || '')
      .replace(/\{user\}/gi, () => userStr)
      .replace(/\{gift\}/gi, () => giftStr)
      .replace(/\{coins\}/gi, () => coinsStr)
      .replace(/\{text\}/gi, () => textStr)
  );
}

export class LiveTtsCoHost extends EventEmitter {
  constructor({ store, manager, alerts, voiceServerUrl = VOICE_SERVER_URL } = {}) {
    super();
    this.store = store;
    this.manager = manager;
    this.alerts = alerts;
    this.voiceServerUrl = voiceServerUrl;
    this.queue = [];
    this.recentSpeaks = [];
    this.voicesCache = [];
    this.healthCache = { ok: false, qwen3_tts: false, checkedAt: null };
    this.mutedGiftsByStream = new Map();
    this._recentGokuGreets = new Map();
    this._processing = false;
    this._lastSpokeAt = 0;
    this._cooldownTimer = null;
    this._cooldownResolve = null;
    this._isDestroyed = false;

    this._wireAlertEvents();
  }

  _wireAlertEvents() {
    if (!this.alerts) return;
    this._onTikTokLiveEvent = (ev) => {
      if (this._isDestroyed || !ev) return;
      this._handleLiveEvent(ev);
    };
    this._onChatMessage = (msg) => {
      if (this._isDestroyed || !msg) return;
      this._handleChatMessage(msg);
    };
    this.alerts.on('tiktok_live_event', this._onTikTokLiveEvent);
    this.alerts.on('chat_message', this._onChatMessage);
  }

  _hasBlockedWord(text, blockedWords = []) {
    if (!Array.isArray(blockedWords) || blockedWords.length === 0) return false;
    const low = String(text || '').toLowerCase();
    return blockedWords.some((w) => w && low.includes(String(w).toLowerCase()));
  }

  muteGiftsForStream(streamId, durationMs = 10 * 60 * 1000) {
    const key = String(streamId || 'all');
    const ms = Math.max(60 * 1000, Number(durationMs) || (10 * 60 * 1000));
    this.mutedGiftsByStream.set(key, Date.now() + ms);
  }

  isGiftSpeechMuted(streamId) {
    const now = Date.now();
    const keys = [String(streamId || 'all'), 'all'];
    for (const k of keys) {
      const until = this.mutedGiftsByStream.get(k);
      if (!until) continue;
      if (until > now) return true;
      this.mutedGiftsByStream.delete(k);
    }
    return false;
  }

  _resolveStreamLang(streamId, cfg = {}) {
    if (this.manager?.listStreams) {
      const streams = this.manager.listStreams();
      const target = streamId && streamId !== 'all'
        ? streams.find((s) => s.id === streamId)
        : streams.find((s) => ['running', 'starting'].includes(s.status));
      const dpLang = String(target?.config?.danceParty?.lang || '').trim().toLowerCase();
      if (dpLang === 'en' || dpLang === 'es') return dpLang;
    }
    const cfgLang = String(cfg?.language || '').trim().toLowerCase();
    return cfgLang === 'en' ? 'en' : 'es';
  }

  _isGokuLiveStream(streamId) {
    if (!this.manager?.listStreams) return false;
    const streams = this.manager.listStreams();
    const target = streamId && streamId !== 'all'
      ? streams.find((s) => s.id === streamId)
      : streams.find((s) => ['running', 'starting'].includes(s.status) && s.config?.mode === 'dance_party' && s.config?.danceParty?.style === 'goku_live');
    return Boolean(
      target &&
      target.config?.mode === 'dance_party' &&
      target.config?.danceParty?.style === 'goku_live'
    );
  }

  _getVtuberFlowProfile(streamId) {
    if (!this.manager?.listStreams) return null;
    const streams = this.manager.listStreams();
    const target = streamId && streamId !== 'all'
      ? streams.find((s) => s.id === streamId)
      : streams.find((s) => ['running', 'starting'].includes(s.status) && s.config?.mode === 'dance_party' && s.config?.danceParty?.style === 'vtuber_flow');
    if (
      target &&
      target.config?.mode === 'dance_party' &&
      target.config?.danceParty?.style === 'vtuber_flow'
    ) {
      return getVtuberProfile(target.config?.danceParty?.vtuberProfile || 'default');
    }
    return null;
  }

  _handleLiveEvent(ev) {
    const cfg = this.store?.getTtsConfig?.();
    if (!cfg || !cfg.enabled) return;
    const user = String(ev.user || ev.nickname || 'amigo').replace(/^@+/, '').trim();
    const streamId = ev.streamId || 'all';
    const isGoku = this._isGokuLiveStream(streamId);
    const vtuberProfile = isGoku ? null : this._getVtuberFlowProfile(streamId);

    if (ev.type === 'member' && (isGoku || vtuberProfile)) {
      const now = Date.now();
      const key = `${streamId}:${user.toLowerCase()}`;
      const last = this._recentGokuGreets.get(key) || 0;
      if ((now - last) < 60000) return;
      this._recentGokuGreets.set(key, now);
      if (this._recentGokuGreets.size > 400) {
        const firstKey = this._recentGokuGreets.keys().next().value;
        if (firstKey) this._recentGokuGreets.delete(firstKey);
      }
      const lang = vtuberProfile?.lang || this._resolveStreamLang(streamId, cfg);
      const greetsEs = isGoku
        ? [
          `Hola ${user}, qué gusto verte por aquí en el entrenamiento.`,
          `Hey ${user}, bienvenido al directo, siente este Ki.`,
          `Qué tal ${user}, quédate a platicar conmigo en el chat.`
        ]
        : [
          `Hola ${user}, qué alegría verte por aquí, bienvenido al directo.`,
          `Hey ${user}, gracias por pasar, ponte cómodo y escríbeme en el chat.`,
          `Qué tal ${user}, qué bueno que llegaste, cuéntame desde dónde nos ves.`
        ];
      const greetsEn = isGoku
        ? [
          `Hey ${user}, awesome to see you in the live training.`,
          `Hi ${user}, welcome to the stream, let's power up together.`,
          `Yo ${user}, come hang out and chat with me.`
        ]
        : [
          `Hey ${user}, so happy you joined the live, welcome!`,
          `Hi ${user}, glad you're here, drop a message in the chat!`,
          `Welcome ${user}, where are you watching from today?`
        ];
      const pool = lang === 'en' ? greetsEn : greetsEs;
      const line = pool[Math.floor(Math.random() * pool.length)];
      this.enqueueSpeak({
        streamId,
        type: 'member',
        user,
        text: line,
        voiceOverride: vtuberProfile?.voice || '',
        personaOverride: isGoku ? 'goku' : (vtuberProfile?.persona || ''),
        useAi: false,
        priority: 1
      });
      return;
    }

    if (ev.type === 'gift' && cfg.speakGifts) {
      if (this.isGiftSpeechMuted(streamId)) return;
      const coins = Math.max(1, Number(ev.coins) || 1) * Math.max(1, Number(ev.repeatCount) || 1);
      if (coins < (Number(cfg.minGiftCoins) || 1)) return;
      const giftName = String(ev.giftName || 'un regalo').trim();
      const baseText = renderTtsTemplate(cfg.giftTemplate, { user, gift: giftName, coins });
      this.enqueueSpeak({
        streamId,
        type: 'gift',
        user,
        text: baseText,
        contextHint: `${user} acaba de enviar el regalo "${giftName}" (${coins} monedas) en el LIVE.`,
        priority: coins >= 50 ? 2 : 1
      });
    } else if (ev.type === 'follow' && cfg.speakFollows) {
      const baseText = renderTtsTemplate(cfg.followTemplate, { user });
      this.enqueueSpeak({
        streamId,
        type: 'follow',
        user,
        text: baseText,
        contextHint: `${user} acaba de seguir la cuenta durante el LIVE.`,
        priority: 0
      });
    }
  }

  _handleChatMessage(msg) {
    const cfg = this.store?.getTtsConfig?.();
    if (!cfg || !cfg.enabled) return;
    const rawText = String(msg.text || msg.comment || '').trim();
    if (!rawText) return;
    const user = String(msg.user || msg.nickname || 'viewer').replace(/^@+/, '').trim();
    const streamId = msg.streamId || 'all';
    const isGoku = this._isGokuLiveStream(streamId);
    const vtuberProfile = isGoku ? null : this._getVtuberFlowProfile(streamId);
    const cmd = String(cfg.speakChatCommand || '').trim();

    let spokenPart = '';
    if (isGoku || vtuberProfile) {
      spokenPart = rawText;
    } else if (cmd && rawText.toLowerCase().startsWith(cmd.toLowerCase())) {
      spokenPart = rawText.slice(cmd.length).trim();
    } else if (cfg.speakAllChat) {
      spokenPart = rawText;
    } else {
      return;
    }
    if (!spokenPart || spokenPart.length < 2) return;
    if (this._hasBlockedWord(spokenPart, cfg.blockedWords)) return;

    const baseText = isGoku
      ? `Oye ${user}, qué buena onda verte en el chat.`
      : (vtuberProfile
        ? `Hola ${user}, qué gusto leerte en el chat.`
        : renderTtsTemplate(cfg.chatTemplate, { user, text: spokenPart }));
    this.enqueueSpeak({
      streamId,
      type: 'chat',
      user,
      text: baseText,
      contextHint: `${user} escribió en el chat del LIVE: "${spokenPart}"`,
      voiceOverride: vtuberProfile?.voice || '',
      personaOverride: isGoku ? 'goku' : (vtuberProfile?.persona || ''),
      useAi: (isGoku || vtuberProfile) ? true : undefined,
      priority: 1
    });
  }

  enqueueSpeak(item) {
    const cleanedText = cleanSpokenText(item?.text);
    if (this._isDestroyed || !cleanedText) return false;
    const cfg = this.store?.getTtsConfig?.() || {};
    const maxQ = Math.max(1, Number(cfg.maxQueue) || 8);
    const incomingPri = Number(item.priority) || 0;
    if (this.queue.length >= maxQ) {
      if (incomingPri > 0) {
        let lowestIdx = 0;
        for (let i = 1; i < this.queue.length; i += 1) {
          if ((Number(this.queue[i].priority) || 0) < (Number(this.queue[lowestIdx].priority) || 0)) {
            lowestIdx = i;
          }
        }
        if ((Number(this.queue[lowestIdx].priority) || 0) < incomingPri) {
          this.queue.splice(lowestIdx, 1);
        } else {
          return false;
        }
      } else {
        return false;
      }
    }
    this.queue.push({
      id: `tts_${Date.now().toString(36)}_${crypto.randomBytes(2).toString('hex')}`,
      streamId: item.streamId || 'all',
      type: item.type || 'manual',
      user: item.user || 'Host',
      text: cleanedText,
      contextHint: item.contextHint || '',
      voiceOverride: item.voiceOverride || '',
      personaOverride: item.personaOverride || '',
      useAi: item.useAi !== undefined ? Boolean(item.useAi) : Boolean(cfg.aiCoHostEnabled),
      bypassCooldown: Boolean(item.bypassCooldown),
      priority: incomingPri,
      createdAt: new Date().toISOString()
    });
    this.queue.sort((a, b) => (Number(b.priority) || 0) - (Number(a.priority) || 0));
    this._pumpQueue().catch(() => {});
    return true;
  }

  async _generateAiReply(contextHint, fallbackText, persona, lang = 'es', personaOverride = '') {
    const isEn = String(lang || '').toLowerCase() === 'en';
    const isGoku = personaOverride === 'goku';
    const customPersona = (!isGoku && personaOverride) ? personaOverride : '';
    const systemPrompt = isGoku
      ? (isEn
        ? 'You are Son Goku from Dragon Ball hosting a live stream. You are cheerful, energetic, friendly, love training, fighting strong opponents, and eating lots of food. Reply directly to the viewer in 1 short natural English sentence (max 18 words, no emojis, no hashtags). Never ask for gifts.'
        : 'Eres Son Goku de Dragon Ball presentando un directo en vivo. Eres alegre, entusiasta, amigable, te encanta entrenar, comer mucho y saludar a tus amigos del chat. Responde directamente al espectador en 1 sola frase corta y natural en español (máximo 18 palabras, sin emojis ni hashtags). Nunca pidas regalos.')
      : (isEn
        ? `You are a live stream voice co-host: ${customPersona || persona || 'energetic and concise gaming host'}. Reply in 1 short natural English sentence (max 18 words, no emojis, no hashtags). Never ask viewers to send gifts or make promises in exchange for gifts.`
        : `Eres un co-host de voz en vivo: ${customPersona || persona || 'animador gamer energético y breve'}. Responde en 1 sola frase corta natural en español (máximo 18 palabras, sin emojis ni hashtags). Nunca pidas regalos ni hagas promesas a cambio de regalos.`);
    try {
      const controller = new AbortController();
      const timer = setTimeout(() => controller.abort(), 7500);
      timer.unref?.();
      try {
        const resp = await fetch(LLM_ENDPOINT, {
          method: 'POST',
          headers: { 'Content-Type': 'application/json' },
          signal: controller.signal,
          body: JSON.stringify({
            model: 'local-model',
            messages: [
              {
                role: 'system',
                content: systemPrompt
              },
              { role: 'user', content: contextHint }
            ],
            temperature: 0.82,
            max_tokens: 48
          })
        });
        if (!resp.ok) return fallbackText;
        const json = await resp.json();
        const aiText = cleanAiOutput(json?.choices?.[0]?.message?.content || '');
        return aiText.length >= 4 ? aiText : fallbackText;
      } finally {
        clearTimeout(timer);
      }
    } catch {
      return fallbackText;
    }
  }

  _pruneTtsCache() {
    try {
      const files = fs.readdirSync(TTS_CACHE_DIR)
        .filter((f) => f.endsWith('.wav') || f.endsWith('.mp3'))
        .map((f) => ({ f, mtime: fs.statSync(path.join(TTS_CACHE_DIR, f)).mtimeMs }))
        .sort((a, b) => b.mtime - a.mtime);
      for (const old of files.slice(MAX_TTS_FILES)) {
        try { fs.unlinkSync(path.join(TTS_CACHE_DIR, old.f)); } catch {}
        try { fs.unlinkSync(path.join(TTS_CACHE_DIR, `${old.f}.json`)); } catch {}
      }
    } catch {}
  }

  async synthesizeToFile({ text, voice, rate = '+4%' } = {}) {
    const clean = cleanSpokenText(text);
    if (!clean) throw new Error('Texto vacío para TTS.');
    const filename = `tts_${Date.now().toString(36)}_${crypto.randomBytes(2).toString('hex')}.wav`;
    const outPath = path.join(TTS_CACHE_DIR, filename);

    const controller = new AbortController();
    const timer = setTimeout(() => controller.abort(), 20000);
    timer.unref?.();
    try {
      const resp = await fetch(`${this.voiceServerUrl}/synthesize`, {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        signal: controller.signal,
        body: JSON.stringify({
          text: clean,
          voice: voice || 'qwen3:ryan',
          rate: rate || '+4%',
          split_segments: false,
          output_path: outPath
        })
      });
      const json = await resp.json().catch(() => ({}));
      if (!resp.ok || json.status !== 'ok' || !fs.existsSync(outPath)) {
        throw new Error(json.message || `Error HTTP ${resp.status} en Voice Server (:5002)`);
      }
      this._pruneTtsCache();
      return {
        filename,
        filePath: outPath,
        audioUrl: `/alerts-assets/tts/${encodeURIComponent(filename)}`,
        engine: json.engine || 'tts',
        voice: json.voice || voice,
        duration: Number(json.duration) || 2.5
      };
    } finally {
      clearTimeout(timer);
    }
  }

  async _deliverSpeak(job) {
    const cfg = this.store?.getTtsConfig?.() || {};
    let finalText = job.text;
    let aiUsed = false;
    if (job.useAi && job.contextHint) {
      const lang = this._resolveStreamLang(job.streamId, cfg);
      const aiText = await this._generateAiReply(job.contextHint, job.text, cfg.aiPersona, lang, job.personaOverride);
      if (aiText && aiText !== job.text) {
        finalText = aiText;
        aiUsed = true;
      }
    }

    const synth = await this.synthesizeToFile({
      text: finalText,
      voice: job.voiceOverride || cfg.voice || 'qwen3:ryan',
      rate: cfg.rate || '+4%'
    });

    const rawVol = Number(cfg.volumePct);
    const volumePct = Number.isFinite(rawVol) ? Math.max(5, Math.min(150, Math.round(rawVol))) : 90;
    const rawDuck = Number(cfg.duckMusicPct);
    const duckMusicPct = Number.isFinite(rawDuck) ? Math.max(0, Math.min(100, Math.round(rawDuck))) : 35;
    let mixedCount = 0;
    if (this.manager?.playTtsOnStream) {
      mixedCount = this.manager.playTtsOnStream(job.streamId, synth.filePath, { volumePct, duckMusicPct });
    }

    const record = {
      id: job.id,
      streamId: job.streamId,
      type: job.type,
      user: job.user,
      text: finalText,
      aiUsed,
      audioUrl: synth.audioUrl,
      voice: synth.voice,
      engine: synth.engine,
      duration: Number(synth.duration.toFixed(2)),
      volumePct,
      mixedCount,
      ts: new Date().toISOString()
    };

    this.recentSpeaks.unshift(record);
    if (this.recentSpeaks.length > MAX_RECENT_SPEAKS) {
      this.recentSpeaks.length = MAX_RECENT_SPEAKS;
    }
    this._lastSpokeAt = Date.now();
    if (!this._isDestroyed) {
      this.emit('tts_speak', record);
    }
    return record;
  }

  async _pumpQueue() {
    if (this._processing || this._isDestroyed) return;
    this._processing = true;
    try {
      while (!this._isDestroyed && this.queue.length > 0) {
        const job = this.queue.shift();
        const cfg = this.store?.getTtsConfig?.() || {};
        if (!job.bypassCooldown) {
          const cdMs = Math.max(1, Number(cfg.cooldownSec) || 5) * 1000;
          const elapsed = Date.now() - this._lastSpokeAt;
          if (elapsed < cdMs) {
            await new Promise((resolve) => {
              this._cooldownResolve = resolve;
              this._cooldownTimer = setTimeout(() => {
                this._cooldownTimer = null;
                this._cooldownResolve = null;
                resolve();
              }, cdMs - elapsed);
              this._cooldownTimer.unref?.();
            });
            if (this._isDestroyed) break;
          }
        }
        try {
          await this._deliverSpeak(job);
        } catch (err) {
          this.recentSpeaks.unshift({
            id: job.id,
            streamId: job.streamId,
            type: 'error',
            user: job.user,
            text: `Error TTS: ${err.message}`,
            ts: new Date().toISOString()
          });
          if (this.recentSpeaks.length > MAX_RECENT_SPEAKS) {
            this.recentSpeaks.length = MAX_RECENT_SPEAKS;
          }
        }
      }
    } finally {
      this._processing = false;
    }
  }

  async speakManual({ text, streamId = 'all', voice = '', useAi = false } = {}) {
    const clean = cleanSpokenText(text);
    if (!clean) throw new Error('Escribe un mensaje para que lo lea la voz TTS.');
    return this._deliverSpeak({
      id: `tts_${Date.now().toString(36)}_${crypto.randomBytes(2).toString('hex')}`,
      streamId: streamId || 'all',
      type: 'manual',
      user: 'Panel',
      text: clean,
      contextHint: useAi ? `Reformula y anuncia con energía en el directo: "${clean}"` : '',
      voiceOverride: voice || '',
      useAi: Boolean(useAi),
      bypassCooldown: true
    });
  }

  async refreshHealthAndVoices() {
    try {
      const [hResp, vResp] = await Promise.all([
        fetch(`${this.voiceServerUrl}/health`, { signal: AbortSignal.timeout(4000) }),
        fetch(`${this.voiceServerUrl}/voices`, { signal: AbortSignal.timeout(4000) })
      ]);
      const hJson = hResp.ok ? await hResp.json() : {};
      const vJson = vResp.ok ? await vResp.json() : {};
      this.healthCache = {
        ok: hJson.status === 'ok',
        qwen3_tts: Boolean(hJson.qwen3_tts),
        checkedAt: new Date().toISOString()
      };
      if (Array.isArray(vJson.voices) && vJson.voices.length > 0) {
        this.voicesCache = vJson.voices;
      }
    } catch {
      this.healthCache = { ok: false, qwen3_tts: false, checkedAt: new Date().toISOString() };
    }
    return { health: this.healthCache, voices: this.voicesCache };
  }

  getStateSnapshot() {
    return {
      config: this.store?.getTtsConfig?.() || {},
      health: this.healthCache,
      voices: this.voicesCache,
      queueSize: this.queue.length,
      recentSpeaks: this.recentSpeaks.slice(0, 15)
    };
  }

  destroy() {
    this._isDestroyed = true;
    if (this.alerts) {
      if (this._onTikTokLiveEvent) this.alerts.off('tiktok_live_event', this._onTikTokLiveEvent);
      if (this._onChatMessage) this.alerts.off('chat_message', this._onChatMessage);
    }
    if (this._cooldownTimer) {
      clearTimeout(this._cooldownTimer);
      this._cooldownTimer = null;
    }
    if (this._cooldownResolve) {
      const resolve = this._cooldownResolve;
      this._cooldownResolve = null;
      resolve();
    }
    this.mutedGiftsByStream.clear();
    this.queue = [];
    this.removeAllListeners();
  }
}
