import { spawn } from 'child_process';
import fs from 'fs';
import path from 'path';
import { fileURLToPath } from 'url';

const __filename = fileURLToPath(import.meta.url);
const __dirname = path.dirname(__filename);
const WAR_SFX_DIR = path.join(__dirname, 'dance_party', 'assets', 'sfx');

const SAMPLE_RATE = 44100;
const CHANNELS = 2;
const BYTES_PER_SAMPLE = 2;
const TICK_MS = 20;
const BYTES_PER_TICK = (SAMPLE_RATE * CHANNELS * BYTES_PER_SAMPLE * TICK_MS) / 1000; // 3528 bytes
const HIGH_WATER_BYTES = 176400; // 1.0s PCM
const LOW_WATER_BYTES = 44100;   // 0.25s PCM
const SILENCE_FRAME = Buffer.alloc(BYTES_PER_TICK);
const SFX_VARIANTS_CACHE = new Map();
const SFX_LAST_VARIANT = new Map();

const SFX_PAN_ENABLED = new Set([
  'cannon', 'explosion', 'laser', 'missile', 'clash', 'ring_out', 'like_boost',
]);

const SFX_DUCK_PROFILE = {
  nuke_boom: 0.50,
  victory: 0.52,
  nova_blast: 0.58,
  nuke_siren: 0.64,
  titan: 0.66,
  explosion: 0.76,
  ring_out: 0.74,
  heli_deploy: 0.78,
  shield_up: 0.84,
  cannon: 0.86,
  laser: 0.86,
  missile: 0.84,
  clash: 0.86,
  like_boost: 0.92,
  member_join: 0.94,
  bey_launch: 0.80,
  x_dash: 0.78,
  burst_finish: 0.62,
  countdown_tick: 0.92,
  combo_chime: 0.86,
  alarm_comeback: 0.70,
};

function readWavPcm16(filePath) {
  try {
    if (!fs.existsSync(filePath)) return null;
    const raw = fs.readFileSync(filePath);
    let dataStart = 44;
    let dataLen = raw.length - 44;
    if (raw.length >= 44 && raw.toString('ascii', 0, 4) === 'RIFF') {
      let pos = 12;
      while (pos + 8 <= raw.length) {
        const tag = raw.toString('ascii', pos, pos + 4);
        const sz = raw.readUInt32LE(pos + 4);
        if (tag === 'data') {
          dataStart = pos + 8;
          dataLen = Math.min(sz, raw.length - dataStart);
          break;
        }
        pos += 8 + sz + (sz % 2);
      }
    }
    const pcm = raw.subarray(dataStart, dataStart + (dataLen & ~3));
    return pcm.length >= 4 ? pcm : null;
  } catch {
    return null;
  }
}

function loadWarSfxVariants(name) {
  const safe = String(name || '').replace(/[^a-z0-9_]/gi, '').toLowerCase();
  if (!safe) return [];
  if (SFX_VARIANTS_CACHE.has(safe)) return SFX_VARIANTS_CACHE.get(safe);
  const list = [];
  const basePcm = readWavPcm16(path.join(WAR_SFX_DIR, `${safe}.wav`));
  if (basePcm) list.push(basePcm);
  for (let idx = 1; idx <= 4; idx++) {
    const varPcm = readWavPcm16(path.join(WAR_SFX_DIR, `${safe}_${idx}.wav`));
    if (varPcm) list.push(varPcm);
    else break;
  }
  SFX_VARIANTS_CACHE.set(safe, list);
  return list;
}

function pickWarSfxPcm(name) {
  const safe = String(name || '').replace(/[^a-z0-9_]/gi, '').toLowerCase();
  const variants = loadWarSfxVariants(safe);
  if (!variants.length) return null;
  if (variants.length === 1) return variants[0];
  const prev = SFX_LAST_VARIANT.get(safe) ?? -1;
  let idx = Math.floor(Math.random() * variants.length);
  if (idx === prev) idx = (idx + 1) % variants.length;
  SFX_LAST_VARIANT.set(safe, idx);
  return variants[idx];
}

function softClipInt16(sample) {
  // Linear up to ~80% headroom (26214), then smooth rational saturation into [-32767, 32767]
  const abs = Math.abs(sample);
  if (abs <= 26214) return Math.round(sample);
  const excess = (abs - 26214) / 6553;
  const shaped = 26214 + 6553 * (excess / (1 + excess));
  const out = Math.min(32767, Math.round(shaped));
  return sample < 0 ? -out : out;
}

function scalePcm16Le(buf, gain) {
  if (gain >= 0.995) return buf;
  if (gain <= 0.001) return SILENCE_FRAME;
  const out = Buffer.allocUnsafe(buf.length);
  for (let i = 0; i < buf.length; i += 2) {
    const sample = Math.round(buf.readInt16LE(i) * gain);
    out.writeInt16LE(Math.max(-32768, Math.min(32767, sample)), i);
  }
  return out;
}

function mixPcm16Le(baseBuf, baseGain, overlayBuf, overlayGain) {
  const len = Math.min(baseBuf.length, overlayBuf.length);
  const out = Buffer.allocUnsafe(len);
  for (let i = 0; i < len; i += 2) {
    const a = baseGain > 0.001 ? baseBuf.readInt16LE(i) * baseGain : 0;
    const b = overlayGain > 0.001 ? overlayBuf.readInt16LE(i) * overlayGain : 0;
    out.writeInt16LE(softClipInt16(a + b), i);
  }
  return out;
}

/**
 * Feeds continuous 44.1kHz stereo s16le PCM to an FFmpeg pipe (pipe:3),
 * allowing live track changes, pause/resume, mode switches and 0-100% volume
 * changes without restarting the TikTok stream.
 */
export class LiveAudioMixer {
  constructor({ mode = 'web_dj', trackPath = '', volumePct = 65, paused = false } = {}) {
    this.mode = ['web_dj', 'roblox_game', 'silent'].includes(mode) ? mode : 'web_dj';
    this.trackPath = String(trackPath || '');
    const rawVol = Number(volumePct);
    this.volumePct = Number.isFinite(rawVol) ? Math.max(0, Math.min(100, Math.round(rawVol))) : 65;
    this.paused = Boolean(paused);

    this.pipe = null;
    this.decoderProc = null;
    this.decoderSeq = 0;
    this.chunks = [];
    this.queuedBytes = 0;
    this.overlayQueue = [];
    this.overlayProc = null;
    this.overlayChunks = [];
    this.overlayQueuedBytes = 0;
    this.overlayGain = 0.95;
    this.overlayDuckGain = 0.35;
    this.activeSfx = [];
    this.musicIntensity = 1.0;
    this.targetMusicIntensity = 1.0;
    this.tickTimer = null;
    this.nextTickAt = 0;
    this.fadeTicksLeft = 0;
    this.stopped = false;
  }

  _shouldDecodeAudio() {
    return !this.stopped && this.mode === 'web_dj' && !this.paused && Boolean(this.trackPath);
  }

  _clearQueue() {
    this.chunks = [];
    this.queuedBytes = 0;
  }

  _killDecoder() {
    this.decoderSeq += 1;
    const proc = this.decoderProc;
    this.decoderProc = null;
    if (proc) {
      try { proc.stdout?.removeAllListeners(); } catch {}
      try { proc.stderr?.removeAllListeners(); } catch {}
      try { proc.kill('SIGKILL'); } catch {}
    }
    this._clearQueue();
  }

  _ensureDecoder() {
    if (!this.pipe || this.pipe.destroyed || !this._shouldDecodeAudio()) {
      this._killDecoder();
      return;
    }
    if (this.decoderProc) return;

    const seq = ++this.decoderSeq;
    this.fadeTicksLeft = 3;
    const proc = spawn('ffmpeg', [
      '-hide_banner',
      '-loglevel', 'error',
      '-stream_loop', '-1',
      '-i', this.trackPath,
      '-vn',
      '-f', 's16le',
      '-ar', String(SAMPLE_RATE),
      '-ac', String(CHANNELS),
      'pipe:1'
    ], {
      stdio: ['ignore', 'pipe', 'ignore']
    });
    this.decoderProc = proc;

    proc.stdout.on('data', (chunk) => {
      if (this.stopped || seq !== this.decoderSeq || !chunk?.length) return;
      this.chunks.push(chunk);
      this.queuedBytes += chunk.length;
      if (this.queuedBytes >= HIGH_WATER_BYTES) {
        try { proc.stdout.pause(); } catch {}
      }
    });

    proc.on('close', () => {
      if (this.decoderProc === proc) {
        this.decoderProc = null;
      }
    });
    proc.on('error', () => {
      if (this.decoderProc === proc) {
        this.decoderProc = null;
      }
    });
  }

  _pullFromQueue(chunksArr, byteLen, isOverlay = false) {
    const queued = isOverlay ? this.overlayQueuedBytes : this.queuedBytes;
    if (queued < byteLen) return null;
    const first = chunksArr[0];
    let result;
    if (first.length === byteLen) {
      chunksArr.shift();
      result = first;
    } else if (first.length > byteLen) {
      result = first.subarray(0, byteLen);
      chunksArr[0] = first.subarray(byteLen);
    } else {
      const out = Buffer.allocUnsafe(byteLen);
      let offset = 0;
      while (offset < byteLen && chunksArr.length > 0) {
        const head = chunksArr[0];
        const need = byteLen - offset;
        if (head.length <= need) {
          head.copy(out, offset);
          offset += head.length;
          chunksArr.shift();
        } else {
          head.copy(out, offset, 0, need);
          chunksArr[0] = head.subarray(need);
          offset += need;
        }
      }
      result = out;
    }
    if (isOverlay) this.overlayQueuedBytes -= byteLen;
    else this.queuedBytes -= byteLen;
    return result;
  }

  _pullFrame(byteLen) {
    return this._pullFromQueue(this.chunks, byteLen, false);
  }

  _pullOverlayFrame(byteLen) {
    if (this.overlayQueuedBytes >= byteLen) {
      return this._pullFromQueue(this.overlayChunks, byteLen, true);
    }
    if (!this.overlayProc && this.overlayQueuedBytes > 0) {
      const tail = Buffer.alloc(byteLen);
      let offset = 0;
      while (this.overlayChunks.length > 0 && offset < byteLen) {
        const head = this.overlayChunks.shift();
        const copyLen = Math.min(head.length, byteLen - offset);
        head.copy(tail, offset, 0, copyLen);
        offset += copyLen;
      }
      this.overlayQueuedBytes = 0;
      this._pumpOverlayQueue();
      return tail;
    }
    if (!this.overlayProc && this.overlayQueue.length > 0) {
      this._pumpOverlayQueue();
    }
    return null;
  }

  _killOverlay() {
    const proc = this.overlayProc;
    this.overlayProc = null;
    if (proc) {
      try { proc.stdout?.removeAllListeners(); } catch {}
      try { proc.kill('SIGKILL'); } catch {}
    }
    this.overlayChunks = [];
    this.overlayQueuedBytes = 0;
    this.overlayQueue = [];
  }

  _pumpOverlayQueue() {
    if (this.stopped || this.overlayProc || this.overlayQueue.length === 0) return;
    const item = this.overlayQueue.shift();
    if (!item?.filePath) return;
    this.overlayGain = item.gain;
    this.overlayDuckGain = item.duckGain;
    const proc = spawn('ffmpeg', [
      '-hide_banner',
      '-loglevel', 'error',
      '-i', item.filePath,
      '-vn',
      '-f', 's16le',
      '-ar', String(SAMPLE_RATE),
      '-ac', String(CHANNELS),
      'pipe:1'
    ], { stdio: ['ignore', 'pipe', 'ignore'] });
    this.overlayProc = proc;
    proc.stdout.on('data', (chunk) => {
      if (this.stopped || this.overlayProc !== proc || !chunk?.length) return;
      this.overlayChunks.push(chunk);
      this.overlayQueuedBytes += chunk.length;
      if (this.overlayQueuedBytes >= HIGH_WATER_BYTES * 2) {
        try { proc.stdout.pause(); } catch {}
      }
    });
    const finish = () => {
      if (this.overlayProc === proc) {
        this.overlayProc = null;
        if (this.overlayQueuedBytes === 0 && this.overlayQueue.length > 0) {
          this._pumpOverlayQueue();
        }
      }
    };
    proc.on('close', finish);
    proc.on('error', finish);
  }

  playOverlayAudio(filePath, { volumePct = 95, duckMusicPct = 35 } = {}) {
    if (this.stopped || !filePath) return false;
    const rawVol = Number(volumePct);
    const gain = Math.max(0.05, Math.min(1.5, (Number.isFinite(rawVol) ? rawVol : 95) / 100));
    const rawDuck = Number(duckMusicPct);
    const duckGain = Math.max(0, Math.min(1, (Number.isFinite(rawDuck) ? rawDuck : 35) / 100));
    if (this.overlayQueue.length >= 6) {
      this.overlayQueue.shift();
    }
    this.overlayQueue.push({ filePath: String(filePath), gain, duckGain });
    this._pumpOverlayQueue();
    return true;
  }

  playSfx(name, gain = 0.85) {
    if (this.stopped || !name) return false;
    const pcm = pickWarSfxPcm(name);
    if (!pcm || pcm.length < 4) return false;
    if (this.activeSfx.length >= 8) {
      this.activeSfx.shift();
    }
    const clean = String(name).replace(/[^a-z0-9_]/gi, '').toLowerCase();
    const g = Number.isFinite(Number(gain)) ? Math.max(0.05, Math.min(1.35, Number(gain))) : 0.85;
    const duck = SFX_DUCK_PROFILE[clean] ?? 0.86;
    // Subtle organic stereo pan jitter for rapid battle cues so the mix breathes in 3D
    const pan = SFX_PAN_ENABLED.has(clean) ? (Math.random() * 0.36 - 0.18) : 0.0;
    const gainL = g * Math.min(1.12, 1.0 - pan * 0.55);
    const gainR = g * Math.min(1.12, 1.0 + pan * 0.55);
    this.activeSfx.push({ pcm, offset: 0, gain: g, gainL, gainR, duck });
    return true;
  }

  _mixActiveSfxInto(baseBuf, baseGain) {
    if (this.activeSfx.length === 0) {
      return baseBuf ? scalePcm16Le(baseBuf, baseGain) : SILENCE_FRAME;
    }
    let minDuck = 1.0;
    for (const s of this.activeSfx) {
      if (s.duck < minDuck) minDuck = s.duck;
    }
    const effBaseGain = baseBuf ? baseGain * minDuck : 0;
    const out = Buffer.allocUnsafe(BYTES_PER_TICK);
    const active = this.activeSfx;
    for (let i = 0; i < BYTES_PER_TICK; i += 4) {
      let sumL = effBaseGain > 0.001 ? baseBuf.readInt16LE(i) * effBaseGain : 0;
      let sumR = effBaseGain > 0.001 ? baseBuf.readInt16LE(i + 2) * effBaseGain : 0;
      for (let k = 0; k < active.length; k++) {
        const s = active[k];
        const pos = s.offset + i;
        if (pos + 4 <= s.pcm.length) {
          sumL += s.pcm.readInt16LE(pos) * s.gainL;
          sumR += s.pcm.readInt16LE(pos + 2) * s.gainR;
        }
      }
      out.writeInt16LE(softClipInt16(sumL), i);
      out.writeInt16LE(softClipInt16(sumR), i + 2);
    }
    const remaining = [];
    for (let k = 0; k < active.length; k++) {
      const s = active[k];
      s.offset += BYTES_PER_TICK;
      if (s.offset < s.pcm.length) remaining.push(s);
    }
    this.activeSfx = remaining;
    return out;
  }

  _writeTick() {
    if (this.stopped || !this.pipe || this.pipe.destroyed || !this.pipe.writable) return;

    const now = performance.now();
    if (!this.nextTickAt) {
      this.nextTickAt = now + TICK_MS;
    } else if (now < this.nextTickAt - 2) {
      const delay = Math.max(1, Math.round(this.nextTickAt - now));
      this.tickTimer = setTimeout(() => this._writeTick(), delay);
      this.tickTimer.unref?.();
      return;
    }

    let steps = 0;
    while (this.nextTickAt <= now + 2 && steps < 4) {
      steps += 1;
      this.nextTickAt += TICK_MS;

      if (this.pipe.writableLength > 64 * 1024) {
        continue;
      }

      let musicRaw = null;
      let musicGain = 0;
      if (this._shouldDecodeAudio()) {
        const raw = this._pullFrame(BYTES_PER_TICK);
        if (raw && this.volumePct > 0) {
          this.musicIntensity += (this.targetMusicIntensity - this.musicIntensity) * 0.08;
          musicGain = (this.volumePct / 100) * this.musicIntensity;
          if (this.fadeTicksLeft > 0) {
            const step = 4 - this.fadeTicksLeft; // 0.25, 0.50, 0.75
            musicGain *= step * 0.25;
            this.fadeTicksLeft -= 1;
          }
          musicRaw = raw;
        }
        if (this.decoderProc && this.queuedBytes < LOW_WATER_BYTES) {
          try { this.decoderProc.stdout.resume(); } catch {}
        }
      }

      const ovRaw = this._pullOverlayFrame(BYTES_PER_TICK);
      if (this.overlayProc && this.overlayQueuedBytes < LOW_WATER_BYTES) {
        try { this.overlayProc.stdout.resume(); } catch {}
      }

      let outBuf = SILENCE_FRAME;
      if (ovRaw && musicRaw) {
        outBuf = mixPcm16Le(musicRaw, musicGain * this.overlayDuckGain, ovRaw, this.overlayGain);
        if (this.activeSfx.length > 0) {
          outBuf = this._mixActiveSfxInto(outBuf, 1.0);
        }
      } else if (ovRaw) {
        outBuf = this._mixActiveSfxInto(ovRaw, this.overlayGain);
      } else if (musicRaw) {
        outBuf = this._mixActiveSfxInto(musicRaw, musicGain);
      } else if (this.activeSfx.length > 0) {
        outBuf = this._mixActiveSfxInto(null, 0);
      }

      try {
        this.pipe.write(outBuf);
      } catch {
        this.stop();
        return;
      }
    }

    if (now - this.nextTickAt > 250) {
      this.nextTickAt = now + TICK_MS;
    }

    const waitMs = Math.max(1, Math.round(this.nextTickAt - performance.now()));
    this.tickTimer = setTimeout(() => this._writeTick(), waitMs);
    this.tickTimer.unref?.();
  }

  attachPipe(pipeStream) {
    if (this.stopped || !pipeStream || this.pipe) return;
    this.pipe = pipeStream;
    this.pipe.on('error', () => {});
    this.pipe.once('close', () => {
      this.stop();
    });
    this._ensureDecoder();
    this.nextTickAt = performance.now();
    this._writeTick();
  }

  setTrack(trackPath) {
    const next = String(trackPath || '');
    if (next === this.trackPath && this.decoderProc) return;
    this.trackPath = next;
    this._killDecoder();
    if (this.pipe && !this.pipe.destroyed) {
      this._ensureDecoder();
    }
  }

  setVolume(volumePct) {
    const val = Number(volumePct);
    if (!Number.isFinite(val)) return;
    this.volumePct = Math.max(0, Math.min(100, Math.round(val)));
  }

  setAudioMode(mode) {
    const next = ['web_dj', 'roblox_game', 'silent'].includes(mode) ? mode : 'web_dj';
    if (next === this.mode) return;
    this.mode = next;
    if (!this._shouldDecodeAudio()) {
      this._killDecoder();
    } else if (this.pipe && !this.pipe.destroyed) {
      this._ensureDecoder();
    }
  }

  setPaused(paused) {
    const next = Boolean(paused);
    if (next === this.paused) return;
    this.paused = next;
    if (!this._shouldDecodeAudio()) {
      this._killDecoder();
    } else if (this.pipe && !this.pipe.destroyed) {
      this._ensureDecoder();
    }
  }

  setMusicIntensity(level) {
    const val = Number(level);
    if (!Number.isFinite(val)) return;
    this.targetMusicIntensity = Math.max(0.35, Math.min(1.0, val));
  }

  stop() {
    if (this.stopped) return;
    this.stopped = true;
    if (this.tickTimer) {
      clearTimeout(this.tickTimer);
      this.tickTimer = null;
    }
    this._killDecoder();
    this._killOverlay();
    this.activeSfx = [];
    try { this.pipe?.end?.(); } catch {}
    this.pipe = null;
  }
}
