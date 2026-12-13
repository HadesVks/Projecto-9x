import crypto from 'crypto';
import { EventEmitter } from 'events';
import fs from 'fs';
import path from 'path';
import { fileURLToPath } from 'url';
import { atomicWriteFileSync } from './utils.js';

const __filename = fileURLToPath(import.meta.url);
const __dirname = path.dirname(__filename);

const ANALYTICS_PATH = path.join(__dirname, 'live_analytics.json');
const MAX_SESSIONS = 200;

function localDateKey(ts) {
  const d = ts ? new Date(ts) : new Date();
  if (Number.isNaN(d.getTime())) return '';
  return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, '0')}-${String(d.getDate()).padStart(2, '0')}`;
}

export class LiveAnalyticsStore extends EventEmitter {
  constructor({ manager, filePath = ANALYTICS_PATH, enableAutoFlush = true } = {}) {
    super();
    this.manager = manager;
    this.filePath = filePath;
    this._dirty = false;
    this.sessions = this._load();
    this.activeByStreamId = new Map();
    this._flushTimer = null;
    this._isDestroyed = false;

    this._wireManager();
    if (enableAutoFlush) {
      this._flushTimer = setInterval(() => {
        if (this._dirty) this._save();
      }, 45 * 1000);
      this._flushTimer.unref?.();
    }
  }

  _load() {
    try {
      if (!fs.existsSync(this.filePath)) return [];
      const raw = JSON.parse(fs.readFileSync(this.filePath, 'utf-8'));
      const list = Array.isArray(raw) ? raw : (Array.isArray(raw?.sessions) ? raw.sessions : []);
      let reconciled = false;
      const cleaned = list
        .filter((s) => s && s.id && s.startedAt)
        .slice(0, MAX_SESSIONS)
        .map((s) => {
          if (s.active) {
            reconciled = true;
            const startMs = Date.parse(s.startedAt) || Date.now();
            const dur = Math.max(0, Math.floor(Number(s.durationSec) || 0));
            return {
              ...s,
              active: false,
              finalStatus: s.finalStatus === 'running' ? 'interrupted' : (s.finalStatus || 'interrupted'),
              endedAt: s.endedAt || new Date(startMs + dur * 1000).toISOString()
            };
          }
          return s;
        });
      if (reconciled) {
        this._dirty = true;
      }
      return cleaned;
    } catch {
      return [];
    }
  }

  _save() {
    this._dirty = false;
    try {
      atomicWriteFileSync(
        this.filePath,
        JSON.stringify({ updatedAt: new Date().toISOString(), sessions: this.sessions.slice(0, MAX_SESSIONS) }, null, 2),
        { mode: 0o600 }
      );
    } catch {}
  }

  _applyMonetizationToSession(sess, mon = {}) {
    if (!sess || !mon || typeof mon !== 'object') return false;
    const prevCoins = sess.totalCoins;
    const prevFollows = sess.totalFollows;
    const prevPeak = sess.peakViewers;
    const prevLikes = sess.totalLikes;

    sess.totalCoins = Math.max(sess.totalCoins, Math.floor(Number(mon.totalCoins) || 0));
    sess.estimatedUsd = Number((sess.totalCoins * 0.005).toFixed(2));
    sess.totalGifts = Math.max(sess.totalGifts, Math.floor(Number(mon.totalGifts) || 0));
    sess.totalLikes = Math.max(sess.totalLikes, Math.floor(Number(mon.totalLikes) || 0));
    sess.totalFollows = Math.max(sess.totalFollows, Math.floor(Number(mon.totalFollows) || 0));
    sess.peakViewers = Math.max(sess.peakViewers, Math.floor(Number(mon.peakViewers) || 0));
    if (Array.isArray(mon.topGifters) && mon.topGifters.length > 0) {
      sess.topGifters = mon.topGifters.slice(0, 8).map((g) => ({
        user: String(g.user || 'viewer').slice(0, 40),
        coins: Math.floor(Number(g.coins) || 0)
      }));
    }
    return (
      sess.totalCoins !== prevCoins ||
      sess.totalFollows !== prevFollows ||
      sess.peakViewers !== prevPeak ||
      sess.totalLikes !== prevLikes
    );
  }

  _wireManager() {
    if (!this.manager) return;
    this._onStreamStatus = (summary) => {
      if (this._isDestroyed || !summary?.id) return;
      this.onStreamSnapshot(summary);
    };
    this._onStreamStats = (payload) => {
      if (this._isDestroyed || !payload?.id) return;
      const active = this.activeByStreamId.get(payload.id);
      if (!active) return;
      const up = Number(payload.stats?.uptimeSeconds) || 0;
      if (up > active.durationSec) {
        active.durationSec = Math.floor(up);
        this._dirty = true;
      }
      if (payload.monetization) {
        const importantChanged = this._applyMonetizationToSession(active, payload.monetization);
        if (importantChanged) {
          this._save();
          this.emit('analytics_updated', this.getSummary());
        }
      }
    };
    this._onStreamRemoved = ({ id }) => {
      if (this._isDestroyed || !id) return;
      this.finalizeStream(id, 'removed');
    };
    this.manager.on('stream_status', this._onStreamStatus);
    this.manager.on('stream_stats', this._onStreamStats);
    this.manager.on('stream_removed', this._onStreamRemoved);
  }

  onStreamSnapshot(summary) {
    const id = summary.id;
    const status = String(summary.status || '');
    const mon = summary.monetization || {};

    if (status === 'running') {
      let sess = this.activeByStreamId.get(id);
      if (!sess) {
        sess = {
          id: `ls_${Date.now().toString(36)}_${crypto.randomBytes(2).toString('hex')}`,
          streamId: id,
          accountId: summary.account?.id || summary.config?.accountId || '',
          accountName: summary.account?.name || summary.config?.accountName || 'Cuenta',
          platform: summary.account?.platform || summary.config?.platform || 'tiktok',
          handle: summary.account?.username || summary.config?.accountUsername || '',
          mode: summary.config?.mode || 'vertical_blur',
          style: summary.config?.danceParty?.style || '',
          lang: summary.config?.danceParty?.lang || '',
          quality: summary.config?.quality || '',
          encoder: summary.stats?.encoder || '',
          title: summary.config?.tiktokTitle || summary.config?.sourceUrl || 'Directo',
          simulcastCount: Array.isArray(summary.config?.extraAccountIds)
            ? summary.config.extraAccountIds.length
            : (Array.isArray(summary.simulcastTargets) ? summary.simulcastTargets.length : 0),
          startedAt: new Date().toISOString(),
          endedAt: null,
          durationSec: 0,
          active: true,
          finalStatus: 'running',
          totalCoins: 0,
          estimatedUsd: 0,
          totalGifts: 0,
          totalLikes: 0,
          totalFollows: 0,
          peakViewers: 0,
          topGifters: []
        };
        this.activeByStreamId.set(id, sess);
        this.sessions.unshift(sess);
        if (this.sessions.length > MAX_SESSIONS) this.sessions.length = MAX_SESSIONS;
        this._save();
        this.emit('analytics_updated', this.getSummary());
      }

      const importantChanged = this._applyMonetizationToSession(sess, mon);
      if (summary.stats?.encoder && !sess.encoder) {
        sess.encoder = summary.stats.encoder;
      }
      const upSec = Math.floor(Number(summary.stats?.uptimeSeconds) || ((Date.now() - Date.parse(sess.startedAt)) / 1000));
      if (upSec > sess.durationSec) sess.durationSec = upSec;
      this._dirty = true;

      if (importantChanged) {
        this._save();
        this.emit('analytics_updated', this.getSummary());
      }
      return;
    }

    if (['stopped', 'ended', 'error', 'finished', 'idle'].includes(status)) {
      const active = this.activeByStreamId.get(id);
      if (active && summary.monetization) {
        this._applyMonetizationToSession(active, summary.monetization);
      }
      const endReason = String(summary.lastError || summary.endReason || '').trim().slice(0, 180);
      this.finalizeStream(id, status === 'idle' ? 'stopped' : status, endReason);
    }
  }

  finalizeStream(streamId, finalStatus = 'stopped', endReason = '') {
    const sess = this.activeByStreamId.get(streamId);
    if (!sess) return null;
    this.activeByStreamId.delete(streamId);
    sess.active = false;
    sess.finalStatus = finalStatus;
    if (endReason) {
      sess.endReason = String(endReason).slice(0, 180);
    }
    sess.endedAt = new Date().toISOString();
    const wallSec = Math.max(0, Math.floor((Date.parse(sess.endedAt) - Date.parse(sess.startedAt)) / 1000));
    sess.durationSec = Math.max(sess.durationSec || 0, wallSec);
    this._save();
    this.emit('analytics_updated', this.getSummary());
    return sess;
  }

  _aggregateBucket(list) {
    let coins = 0;
    let gifts = 0;
    let likes = 0;
    let follows = 0;
    let durationSec = 0;
    let peakViewers = 0;
    for (const s of list) {
      coins += Number(s.totalCoins) || 0;
      gifts += Number(s.totalGifts) || 0;
      likes += Number(s.totalLikes) || 0;
      follows += Number(s.totalFollows) || 0;
      durationSec += Number(s.durationSec) || 0;
      if ((Number(s.peakViewers) || 0) > peakViewers) peakViewers = Number(s.peakViewers) || 0;
    }
    return {
      sessions: list.length,
      coins,
      usd: Number((coins * 0.005).toFixed(2)),
      gifts,
      likes,
      follows,
      hours: Number((durationSec / 3600).toFixed(2)),
      peakViewers
    };
  }

  getSummary() {
    const now = Date.now();
    const todayKey = localDateKey(now);
    const cutoff7 = now - 7 * 86400000;
    const cutoff30 = now - 30 * 86400000;

    const todayList = this.sessions.filter((s) => localDateKey(s.startedAt) === todayKey);
    const list7 = this.sessions.filter((s) => Date.parse(s.startedAt || 0) >= cutoff7);
    const list30 = this.sessions.filter((s) => Date.parse(s.startedAt || 0) >= cutoff30);

    // Serie diaria últimos 14 días
    const dayMap = new Map();
    for (let i = 13; i >= 0; i--) {
      const key = localDateKey(now - i * 86400000);
      dayMap.set(key, { date: key, coins: 0, usd: 0, sessions: 0, _durationSec: 0, hours: 0, follows: 0 });
    }
    for (const s of this.sessions) {
      const k = localDateKey(s.startedAt);
      const slot = dayMap.get(k);
      if (!slot) continue;
      slot.coins += Number(s.totalCoins) || 0;
      slot.usd = Number((slot.coins * 0.005).toFixed(2));
      slot.sessions += 1;
      slot._durationSec += Number(s.durationSec) || 0;
      slot.follows += Number(s.totalFollows) || 0;
    }
    const dailySeries = Array.from(dayMap.values()).map(({ _durationSec, ...slot }) => ({
      ...slot,
      hours: Number((_durationSec / 3600).toFixed(2))
    }));

    // Por cuenta + Hall of Fame gifters
    const accMap = new Map();
    const donorMap = new Map();
    for (const s of this.sessions) {
      const ak = s.accountId || s.handle || s.accountName || 'desconocida';
      if (!accMap.has(ak)) {
        accMap.set(ak, {
          accountId: s.accountId || '',
          accountName: s.accountName || ak,
          handle: s.handle || '',
          platform: s.platform || 'tiktok',
          sessions: 0,
          coins: 0,
          usd: 0,
          follows: 0,
          _durationSec: 0,
          hours: 0
        });
      }
      const a = accMap.get(ak);
      a.sessions += 1;
      a.coins += Number(s.totalCoins) || 0;
      a.usd = Number((a.coins * 0.005).toFixed(2));
      a.follows += Number(s.totalFollows) || 0;
      a._durationSec += Number(s.durationSec) || 0;

      for (const g of (Array.isArray(s.topGifters) ? s.topGifters : [])) {
        if (!g?.user) continue;
        donorMap.set(g.user, (donorMap.get(g.user) || 0) + (Number(g.coins) || 0));
      }
    }

    const byAccount = Array.from(accMap.values())
      .map(({ _durationSec, ...a }) => ({ ...a, hours: Number((_durationSec / 3600).toFixed(2)) }))
      .sort((a, b) => b.coins - a.coins || b.sessions - a.sessions);
    const hallOfFame = Array.from(donorMap.entries())
      .sort((a, b) => b[1] - a[1])
      .slice(0, 10)
      .map(([user, coins]) => ({ user, coins, usd: Number((coins * 0.005).toFixed(2)) }));

    return {
      today: this._aggregateBucket(todayList),
      last7d: this._aggregateBucket(list7),
      last30d: this._aggregateBucket(list30),
      allTime: this._aggregateBucket(this.sessions),
      dailySeries,
      byAccount,
      hallOfFame,
      recentSessions: this.sessions.slice(0, 35)
    };
  }

  clearHistory() {
    const actives = Array.from(this.activeByStreamId.values());
    this.sessions = actives;
    this._save();
    this.emit('analytics_updated', this.getSummary());
    return { cleared: true, keptActive: actives.length };
  }

  exportCsv() {
    const header = 'id,startedAt,endedAt,account,handle,platform,mode,durationSec,peakViewers,totalCoins,estimatedUsd,totalGifts,totalLikes,totalFollows,status';
    const escCsv = (v) => `"${String(v ?? '').replace(/"/g, '""')}"`;
    const rows = this.sessions.map((s) => [
      s.id, s.startedAt, s.endedAt || '', s.accountName, s.handle, s.platform, s.mode,
      s.durationSec, s.peakViewers, s.totalCoins, s.estimatedUsd, s.totalGifts, s.totalLikes, s.totalFollows, s.finalStatus
    ].map(escCsv).join(','));
    return [header, ...rows].join('\n');
  }

  destroy() {
    this._isDestroyed = true;
    if (this.manager) {
      if (this._onStreamStatus) this.manager.off('stream_status', this._onStreamStatus);
      if (this._onStreamStats) this.manager.off('stream_stats', this._onStreamStats);
      if (this._onStreamRemoved) this.manager.off('stream_removed', this._onStreamRemoved);
    }
    if (this._flushTimer) {
      clearInterval(this._flushTimer);
      this._flushTimer = null;
    }
    if (this._dirty) this._save();
    this.removeAllListeners();
  }
}
