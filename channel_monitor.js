import { execFile } from 'child_process';
import { EventEmitter } from 'events';
import util from 'util';
import { extractYouTubeTarget } from './youtube_scraper.js';

const execFileAsync = util.promisify(execFile);

export class ChannelMonitor extends EventEmitter {
  constructor(store, manager, discovery = null) {
    super();
    this.store = store;
    this.manager = manager;
    this.discovery = discovery;
    this.runtime = new Map(); // monitorId -> { state, lastCheckedAt, lastMessage, activeStreamId, lastTitle }
    this.timers = new Map();
    this.inFlight = new Set();
    this.stopped = false;

    this.manager.on('stream_status', (summary) => this._onStreamStatus(summary));
    this.manager.on('stream_removed', ({ id }) => this._onStreamRemoved(id));
  }

  _getRt(id) {
    if (!this.runtime.has(id)) {
      this.runtime.set(id, {
        state: 'idle',
        lastCheckedAt: null,
        lastMessage: 'En espera de comprobación',
        activeStreamId: null,
        lastTitle: ''
      });
    }
    return this.runtime.get(id);
  }

  _onStreamStatus(summary) {
    let changed = false;
    for (const [monId, rt] of this.runtime.entries()) {
      if (rt.activeStreamId === summary.id) {
        if (['idle', 'stopped', 'finished', 'error'].includes(summary.status)) {
          rt.activeStreamId = null;
          rt.state = 'idle';
          rt.lastMessage = summary.status === 'finished'
            ? 'Directo finalizado; esperando próximo en vivo'
            : `Transmisión cerrada (${summary.status})`;
          changed = true;
        }
      }
    }
    if (changed) this.emitUpdate();
  }

  _onStreamRemoved(streamId) {
    let changed = false;
    for (const rt of this.runtime.values()) {
      if (rt.activeStreamId === streamId) {
        rt.activeStreamId = null;
        rt.state = 'idle';
        rt.lastMessage = 'En espera';
        changed = true;
      }
    }
    if (changed) this.emitUpdate();
  }

  listWithStatus() {
    const monitors = this.store.listMonitors();
    const validIds = new Set(monitors.map((m) => m.id));
    for (const rtId of this.runtime.keys()) {
      if (!validIds.has(rtId)) this.runtime.delete(rtId);
    }
    return monitors.map((m) => {
      const rt = this._getRt(m.id);
      return {
        ...m,
        runtime: {
          ...rt,
          state: m.enabled ? rt.state : 'paused'
        }
      };
    });
  }

  emitUpdate() {
    this.emit('monitors_updated', this.listWithStatus());
  }

  startAll() {
    this.stopped = false;
    const monitors = this.store.listMonitors();
    monitors.forEach((mon, idx) => {
      const baseMs = Math.max(30, Number(mon.checkIntervalSec) || 60) * 1000;
      const staggerMs = Math.min(6000, idx * 750);
      this._scheduleMonitor(mon, baseMs + staggerMs);
    });
  }

  stop() {
    this.stopped = true;
    for (const t of this.timers.values()) {
      clearTimeout(t);
    }
    this.timers.clear();
  }

  refreshMonitor(id) {
    if (this.timers.has(id)) {
      clearTimeout(this.timers.get(id));
      this.timers.delete(id);
    }
    const mon = this.store.listMonitors().find((m) => m.id === id);
    if (!mon) {
      this.runtime.delete(id);
      this.emitUpdate();
      return;
    }
    if (!mon.enabled) {
      const rt = this._getRt(id);
      rt.state = 'paused';
      rt.lastMessage = 'Monitor pausado';
      this.emitUpdate();
      return;
    }
    this._scheduleMonitor(mon, 2000);
    this.emitUpdate();
  }

  _scheduleMonitor(mon, delayMs) {
    if (this.stopped || !mon.enabled) return;
    if (this.timers.has(mon.id)) {
      clearTimeout(this.timers.get(mon.id));
    }
    const waitMs = typeof delayMs === 'number'
      ? delayMs
      : Math.max(30, Number(mon.checkIntervalSec) || 60) * 1000;

    const timer = setTimeout(async () => {
      if (this.stopped || this.timers.get(mon.id) !== timer) return;
      const before = this.store.listMonitors().find((m) => m.id === mon.id);
      if (!before || !before.enabled) return;
      try {
        await this.checkNow(mon.id, false);
      } catch {}
      if (this.stopped || this.timers.get(mon.id) !== timer) return;
      const after = this.store.listMonitors().find((m) => m.id === mon.id);
      if (!after || !after.enabled) return;
      this._scheduleMonitor(after);
    }, waitMs);
    timer.unref?.();

    this.timers.set(mon.id, timer);
  }

  async checkNow(id, forceResetTriggered = false) {
    const mon = this.store.listMonitors().find((m) => m.id === id);
    if (!mon) throw new Error('Monitor no encontrado.');
    if (this.inFlight.has(id)) return this._getRt(id);

    const rt = this._getRt(id);
    if (rt.activeStreamId) {
      const activeStream = typeof this.manager.listStreams === 'function'
        ? this.manager.listStreams().find((s) => s.id === rt.activeStreamId)
        : null;
      if (activeStream && ['checking', 'starting', 'running', 'reconnecting', 'stopping'].includes(activeStream.status)) {
        rt.state = 'live';
        rt.lastMessage = `Emitiendo en slot #${rt.activeStreamId}`;
        this.emitUpdate();
        return rt;
      }
      // Recovers if stream vanished without delivering a terminal event
      rt.activeStreamId = null;
    }

    if (forceResetTriggered) {
      this.store.setMonitorLastTriggeredVideoId(id, '');
    }

    const account = this.store.getAccountRaw(mon.accountId);
    if (!account) {
      rt.state = 'error';
      rt.lastCheckedAt = new Date().toISOString();
      rt.lastMessage = 'Cuenta destino no existe';
      this.emitUpdate();
      return rt;
    }

    if (
      account.platform === 'tiktok' &&
      account.verified === false &&
      /Sin permiso/i.test(String(account.statusText || ''))
    ) {
      rt.state = 'error';
      rt.lastCheckedAt = new Date().toISOString();
      rt.lastMessage = `Cuenta @${account.username || account.name} sin permiso LIVE (pausa o cambia de cuenta)`;
      this.emitUpdate();
      return rt;
    }

    if (this.manager.isAccountInUse(mon.accountId)) {
      rt.state = 'busy';
      rt.lastCheckedAt = new Date().toISOString();
      rt.lastMessage = `Cuenta "${account.name}" ocupada en otra transmisión`;
      this.emitUpdate();
      return rt;
    }

    this.inFlight.add(id);
    rt.state = 'checking';
    rt.lastMessage = 'Consultando estado del canal...';
    this.emitUpdate();

    try {
      let liveStatus = '';
      let videoId = '';
      let title = mon.name;
      let resolvedUrl = mon.channelUrl;

      // Vía rápida HTTP (curl_cffi) para canales de YouTube; evita spawnear yt-dlp cuando está offline
      let fastHandled = false;
      if (this.discovery && extractYouTubeTarget(mon.channelUrl)) {
        try {
          const probe = await this.discovery.lookupChannel(mon.channelUrl, { forceRefresh: true });
          if (probe && probe.success && !probe.blocked) {
            fastHandled = true;
            liveStatus = probe.is_live ? 'is_live' : 'not_live';
            videoId = probe.video_id || '';
            title = probe.title || mon.name;
            resolvedUrl = probe.live_url || mon.channelUrl;
          }
        } catch {}
      }

      if (!fastHandled) {
        if (!/^https?:\/\/[^\s]+$/i.test(String(mon.channelUrl || '').trim())) {
          throw new Error('URL de canal inválida.');
        }
        const { stdout } = await execFileAsync('yt-dlp', [
          '--no-playlist',
          '--js-runtimes', 'node',
          '--extractor-args', 'youtube:player_client=ios,android,tv,mweb',
          '--print', 'live_status',
          '--print', 'id',
          '--print', 'title',
          '--print', 'webpage_url',
          '--',
          mon.channelUrl
        ], { timeout: 20000 });

        const lines = stdout.trim().split('\n').map((l) => l.trim());
        liveStatus = lines[0] || '';
        videoId = lines[1] || '';
        title = lines[2] || mon.name;
        resolvedUrl = lines[3] || mon.channelUrl;
      }

      rt.lastCheckedAt = new Date().toISOString();
      rt.lastTitle = title;

      if (liveStatus !== 'is_live') {
        rt.state = 'offline';
        rt.lastMessage = `Offline (${liveStatus || 'sin directo'})`;
        if (mon.lastTriggeredVideoId && (!videoId || videoId !== mon.lastTriggeredVideoId)) {
          this.store.setMonitorLastTriggeredVideoId(id, '');
        }
        this.emitUpdate();
        return rt;
      }

      if (videoId && mon.lastTriggeredVideoId === videoId) {
        rt.state = 'offline';
        rt.lastMessage = 'Ya fue emitido manualmente o detenido en esta sesión';
        this.emitUpdate();
        return rt;
      }

      const sanitizedSourceTitle = String(title || mon.name || '')
        .replace(/\b24\s*\/\s*7\b/gi, '')
        .replace(/\b(en\s+vivo|live|directo)\b[!¡?¿]*/gi, '')
        .replace(/[!¡]{2,}/g, '!')
        .replace(/\s{2,}/g, ' ')
        .trim() || mon.name || 'Directo Gaming';

      const cleanTitle = (mon.tiktokTitle || '{title}')
        .replace(/\{title\}/g, () => sanitizedSourceTitle)
        .replace(/\s{2,}/g, ' ')
        .trim()
        .slice(0, 72);

      rt.state = 'live';
      rt.lastMessage = `En vivo detectado: "${title.slice(0, 40)}" — iniciando...`;
      this.emitUpdate();

      const summary = await this.manager.createAndStartStream({
        sourceUrl: resolvedUrl,
        mode: mon.mode,
        quality: mon.quality,
        encoder: mon.encoder || 'auto',
        topicId: mon.topicId || '5',
        tiktokTitle: cleanTitle,
        autoReconnect: true,
        reconnectDelay: 5,
        antiRestriction: account.platform === 'tiktok' ? true : Boolean(mon.antiRestriction),
        donation: mon.donation,
        alertsTarget: mon.alertsTarget || '',
        alerts: { enabled: mon.alertsEnabled !== false && mon.alerts?.enabled !== false }
      }, account);

      if (['idle', 'finished', 'error'].includes(summary.status)) {
        rt.activeStreamId = null;
        rt.state = summary.status === 'error' ? 'error' : 'offline';
        rt.lastMessage = summary.lastError || `No pudo iniciar (${summary.status})`;
        this.emitUpdate();
        return rt;
      }

      rt.activeStreamId = summary.id;
      rt.lastMessage = `Transmitiendo en slot #${summary.id}`;
      this.store.setMonitorLastTriggeredVideoId(id, videoId || resolvedUrl);
      this.emitUpdate();
      return rt;
    } catch (err) {
      rt.lastCheckedAt = new Date().toISOString();
      const msg = (err.stderr || err.message || '').toLowerCase();
      if (msg.includes('not currently live') || msg.includes('offline') || msg.includes('not_live') || msg.includes('no live')) {
        rt.state = 'offline';
        rt.lastMessage = 'Canal sin directo activo';
        if (mon.lastTriggeredVideoId) {
          this.store.setMonitorLastTriggeredVideoId(id, '');
        }
      } else {
        rt.state = 'error';
        rt.lastMessage = `Aviso: ${(err.message || 'error').slice(0, 100)}`;
      }
      this.emitUpdate();
      return rt;
    } finally {
      this.inFlight.delete(id);
    }
  }
}
