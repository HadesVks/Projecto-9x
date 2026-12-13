import { spawn } from 'child_process';
import { EventEmitter } from 'events';
import fs from 'fs';
import path from 'path';
import { fileURLToPath } from 'url';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
export const REMOTION_STUDIO_DIR = path.join(__dirname, 'remotion_studio');
const ENGINE_PY = path.join(REMOTION_STUDIO_DIR, 'remotion_ai_engine.py');
const SKILL_MD = path.join(REMOTION_STUDIO_DIR, 'skills', 'remotion-local-4b.md');
const VALID_STYLES = new Set(['tech_proxmox', 'imperial_gold', 'cyber_neon', 'clean_science']);
const VALID_ACCOUNTS = new Set(['hades', 'angel', 'itskacks']);

export class RemotionStudioBridge extends EventEmitter {
  constructor() {
    super();
    this._proc = null;
    this._killTimer = null;
    this._job = null;
    this._lastResult = null;
    this._logs = [];
  }

  cancelProduction(reason = 'Cancelado por el usuario') {
    if (!this._proc) return { cancelled: false, message: 'No hay ningún render activo.' };
    const proc = this._proc;
    this._proc = null;
    if (this._killTimer) {
      clearTimeout(this._killTimer);
      this._killTimer = null;
    }
    try { proc.kill('SIGTERM'); } catch {}
    const hardKill = setTimeout(() => {
      if (proc.exitCode === null && proc.signalCode === null) {
        try { proc.kill('SIGKILL'); } catch {}
      }
    }, 3000);
    hardKill.unref?.();
    if (this._job) {
      this._job.status = 'cancelled';
      this._job.message = reason;
    }
    this._pushLog(`🛑 Render detenido: ${reason}`);
    return { cancelled: true, message: reason };
  }

  getSkillInfo() {
    let content = '';
    try {
      content = fs.readFileSync(SKILL_MD, 'utf8');
    } catch {}
    return {
      path: SKILL_MD,
      name: 'remotion-local-4b',
      ready: Boolean(content),
      chars: content.length,
      preview: content.slice(0, 1200)
    };
  }

  getState() {
    return {
      running: Boolean(this._proc),
      job: this._job,
      lastResult: this._lastResult,
      logs: this._logs.slice(-40),
      skill: {
        name: 'remotion-local-4b',
        ready: fs.existsSync(SKILL_MD)
      }
    };
  }

  _pushLog(msg) {
    const line = `[${new Date().toLocaleTimeString('es-DO', { hour12: false })}] ${msg}`;
    this._logs.push(line);
    if (this._logs.length > 80) this._logs.shift();
    this.emit('state', this.getState());
  }

  startProduction({ topic, account = 'hades', voice = 'qwen3:ryan', durationSec = 40, stylePreset = 'tech_proxmox' } = {}) {
    if (this._proc) {
      throw new Error('Ya hay un video de Remotion AI Studio renderizándose. Espera a que termine.');
    }
    const cleanTopic = String(topic || '').trim();
    if (cleanTopic.length < 4) {
      throw new Error('Escribe un tema de al menos 4 caracteres.');
    }
    const acc = VALID_ACCOUNTS.has(account) ? account : 'hades';
    const style = VALID_STYLES.has(stylePreset) ? stylePreset : 'tech_proxmox';
    const dur = Math.max(25, Math.min(55, Number(durationSec) || 40));
    const vox = String(voice || 'qwen3:eric:trailer').trim();

    this._logs = [];
    this._job = {
      topic: cleanTopic,
      account: acc,
      voice: vox,
      durationSec: dur,
      stylePreset: style,
      status: 'running',
      stage: 'init',
      pct: 2,
      message: 'Iniciando Remotion AI Studio...',
      qa: null,
      startedAt: new Date().toISOString()
    };
    this._pushLog(`Iniciando Short Remotion+Remocn | tema="${cleanTopic}" | canal=${acc} | ${dur}s | ${style}`);

    const pythonBin = fs.existsSync(path.join(__dirname, 'venv', 'bin', 'python'))
      ? path.join(__dirname, 'venv', 'bin', 'python')
      : 'python3';

    const args = [
      ENGINE_PY,
      '--topic', cleanTopic,
      '--account', acc,
      '--voice', vox,
      '--duration', String(dur),
      '--style', style
    ];

    const proc = spawn(pythonBin, args, { cwd: REMOTION_STUDIO_DIR, stdio: ['ignore', 'pipe', 'pipe'] });
    this._proc = proc;
    // Timeout de seguridad de 45 minutos (Modo Máxima Calidad)
    this._killTimer = setTimeout(() => {
      if (this._proc === proc) {
        this.cancelProduction('Timeout de seguridad (45 min) alcanzado.');
      }
    }, 45 * 60 * 1000);
    this._killTimer.unref?.();

    let buf = '';
    const processLine = (rawLine) => {
      const line = rawLine.trim();
      if (!line) return;
      if (line.startsWith('__PROGRESS__ ')) {
        try {
          const p = JSON.parse(line.slice('__PROGRESS__ '.length));
          if (this._job) {
            this._job.pct = p.pct ?? this._job.pct;
            this._job.stage = p.stage || this._job.stage;
            this._job.message = p.message || this._job.message;
            if (p.qa) this._job.qa = p.qa;
            if (p.stage === 'done') {
              this._job.status = 'done';
              this._lastResult = {
                filename: p.filename,
                videoUrl: p.videoUrl,
                thumbUrl: p.thumbUrl,
                title: p.title,
                duration: p.duration,
                account: acc,
                qa: p.qa || this._job.qa,
                finishedAt: new Date().toISOString()
              };
            }
          }
          this._pushLog(`[${p.pct}%] ${p.message}`);
        } catch {}
      } else {
        this._pushLog(line.slice(0, 180));
      }
    };

    proc.stdout.on('data', (chunk) => {
      buf += chunk.toString('utf8');
      const lines = buf.split('\n');
      buf = lines.pop() || '';
      for (const rawLine of lines) processLine(rawLine);
    });

    proc.stderr.on('data', (chunk) => {
      const txt = chunk.toString('utf8').trim();
      if (txt && !txt.includes('Bundling code') && !txt.includes('Rendering frames')) {
        this._pushLog(txt.slice(-180));
      }
    });

    proc.on('error', (err) => {
      if (this._killTimer) {
        clearTimeout(this._killTimer);
        this._killTimer = null;
      }
      if (this._proc === proc) this._proc = null;
      if (this._job && this._job.status !== 'cancelled') {
        this._job.status = 'error';
        this._job.message = `Error lanzando proceso: ${err.message}`;
      }
      this._pushLog(`Error lanzando Remotion AI Studio: ${err.message}`);
      this.emit('state', this.getState());
    });

    proc.on('close', (code) => {
      if (buf.trim()) {
        processLine(buf);
        buf = '';
      }
      if (this._killTimer) {
        clearTimeout(this._killTimer);
        this._killTimer = null;
      }
      if (this._proc === proc) this._proc = null;
      if (this._job?.status === 'cancelled') {
        this.emit('state', this.getState());
        return;
      }
      if (code === 0) {
        if (this._job) {
          this._job.status = 'done';
          this._job.pct = 100;
        }
        this._pushLog('Render Remotion AI Studio finalizado correctamente.');
        this.emit('completed', this._lastResult);
      } else {
        if (this._job) {
          this._job.status = 'error';
          this._job.message = `Proceso terminó con código ${code}`;
        }
        this._pushLog(`Error en render (exit code ${code}).`);
      }
      this.emit('state', this.getState());
    });

    return this._job;
  }
}
