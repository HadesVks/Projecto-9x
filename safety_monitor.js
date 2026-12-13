import { EventEmitter } from 'events';
import fs from 'fs';
import path from 'path';
import { fileURLToPath } from 'url';
import { atomicWriteFileSync } from './utils.js';

const __filename = fileURLToPath(import.meta.url);
const __dirname = path.dirname(__filename);

const STATE_FILE = path.join(__dirname, 'data', 'safety_state.json');
const LIVE_POLL_INTERVAL_MS = 180 * 1000;
// En reposo (sin LIVE) el Standing Score casi no cambia: 6h ahorra ~95% de firmas RapidAPI
const IDLE_POLL_INTERVAL_MS = 6 * 60 * 60 * 1000;
const ERROR_BACKOFF_MS = 10 * 60 * 1000;
const MIN_MANUAL_COOLDOWN_MS = 8 * 1000;

function toFiniteScore(val) {
  if (val === null || val === undefined || val === '' || typeof val === 'boolean') return null;
  const n = Number(val);
  return Number.isFinite(n) ? n : null;
}

export class SafetyMonitor extends EventEmitter {
  constructor({ store, manager, vpn, tiktokRunner, requireVpn = false, stateFile = STATE_FILE }) {
    super();
    this.store = store;
    this.manager = manager;
    this.vpn = vpn;
    this.requireVpn = Boolean(requireVpn);
    this.tiktokRunner = tiktokRunner;
    this.stateFile = stateFile || STATE_FILE;
    this.byAccount = new Map();
    this.inFlight = new Set();
    this.alertsLog = [];
    this.pollTimer = null;
    this._bootTimer = null;
    this._followupTimers = new Set();
    this._polling = false;
    this._stopped = false;
    this._loadState();
  }

  _loadState() {
    try {
      if (!fs.existsSync(this.stateFile)) return;
      const raw = JSON.parse(fs.readFileSync(this.stateFile, 'utf-8'));
      if (raw && typeof raw.byAccount === 'object') {
        for (const [accId, entry] of Object.entries(raw.byAccount)) {
          if (entry && typeof entry === 'object') {
            this.byAccount.set(accId, entry);
          }
        }
      }
      if (Array.isArray(raw?.alertsLog)) {
        this.alertsLog = raw.alertsLog.slice(0, 30);
      }
    } catch {}
  }

  _saveState() {
    try {
      fs.mkdirSync(path.dirname(this.stateFile), { recursive: true });
      const payload = {
        updatedAt: new Date().toISOString(),
        byAccount: Object.fromEntries(this.byAccount.entries()),
        alertsLog: this.alertsLog.slice(0, 30)
      };
      atomicWriteFileSync(this.stateFile, JSON.stringify(payload, null, 2));
    } catch {}
  }

  _listEligibleAccounts() {
    const all = this.store?.listAccountsSafe?.() || [];
    return all
      .filter((a) => a.platform === 'tiktok' && a.authType === 'cookies' && a.hasCookies)
      .map((a) => this.store.getAccountRaw(a.id))
      .filter((raw) => raw && raw.cookiesAbsPath && fs.existsSync(raw.cookiesAbsPath));
  }

  _getActiveRoomIdForAccount(accountId) {
    const streams = this.manager?.listStreams?.() || [];
    const live = streams.find((s) =>
      s.config?.accountId === accountId &&
      ['starting', 'running', 'reconnecting'].includes(s.status) &&
      s.tiktokSession?.roomId
    );
    return live ? String(live.tiktokSession.roomId) : '';
  }

  getSnapshot() {
    const eligible = this._listEligibleAccounts();
    const eligibleIds = new Set(eligible.map((a) => a.id));
    const accounts = eligible.map((acc) => {
      const saved = this.byAccount.get(acc.id) || null;
      const liveRoomId = this._getActiveRoomIdForAccount(acc.id);
      return {
        accountId: acc.id,
        name: acc.name,
        username: acc.username || '',
        liveRoomId,
        checking: this.inFlight.has(acc.id),
        ...(saved || {
          ok: null,
          checkedAt: null,
          status: 'unknown',
          score: null,
          scoreMax: 100,
          scoreAvailable: false,
          scoreTier: 'Sin revisar',
          activeCount: 0,
          historyCount: 0,
          activeViolations: [],
          historyViolations: [],
          scoreTransactions: [],
          revokedPermissions: [],
          alarmType: 0,
          alarmEndTime: 0,
          roomFlags: {},
          error: ''
        })
      };
    });

    // Prune deleted accounts from cache
    for (const key of Array.from(this.byAccount.keys())) {
      if (!eligibleIds.has(key)) this.byAccount.delete(key);
    }

    const totalActive = accounts.reduce((acc, a) => acc + (Number(a.activeCount) || 0), 0);
    const totalHistory = accounts.reduce((acc, a) => acc + (Number(a.historyCount) || 0), 0);
    const scored = accounts.filter((a) => a.scoreAvailable && toFiniteScore(a.score) !== null);
    const lowestScore = scored.length > 0 ? Math.min(...scored.map((a) => Number(a.score))) : null;
    const primaryScored = scored[0] || null;

    return {
      totalAccounts: accounts.length,
      totalActiveViolations: totalActive,
      totalHistoryViolations: totalHistory,
      lowestScore,
      primaryScore: primaryScored ? Number(primaryScored.score) : null,
      primaryAccountName: primaryScored ? (primaryScored.username ? `@${primaryScored.username}` : primaryScored.name) : '',
      hasActiveViolation: totalActive > 0,
      accounts,
      recentAlerts: this.alertsLog.slice(0, 12)
    };
  }

  async checkAccount(accountId, { light = false, force = false } = {}) {
    const acc = this.store?.getAccountRaw?.(accountId);
    if (!acc || acc.platform !== 'tiktok' || acc.authType !== 'cookies' || !acc.cookiesAbsPath) {
      throw new Error('La cuenta seleccionada no es una cuenta TikTok con cookies.');
    }
    if (!fs.existsSync(acc.cookiesAbsPath)) {
      throw new Error('No se encontró el archivo cookies.json de la cuenta.');
    }
    if (!this.tiktokRunner) {
      throw new Error('Ejecutor TikTok aislado (VPN) no configurado.');
    }
    if (this.inFlight.has(accountId)) {
      return this.getSnapshot();
    }

    const prev = this.byAccount.get(accountId) || null;
    if (!force && prev?.checkedAt) {
      const age = Date.now() - Date.parse(prev.checkedAt);
      if (Number.isFinite(age) && age < MIN_MANUAL_COOLDOWN_MS) {
        return this.getSnapshot();
      }
    }

    const liveRoomId = this._getActiveRoomIdForAccount(accountId);
    this.inFlight.add(accountId);
    this.emit('safety_updated', this.getSnapshot());

    try {
      const args = ['--check-violations', '--cookies', acc.cookiesAbsPath];
      if (light) args.push('--light-mode', '1');
      if (liveRoomId) args.push('--room-id', liveRoomId);

      const { stdout } = await this.tiktokRunner(args, 28000);
      const parsed = JSON.parse(String(stdout || '').trim() || '{}');
      if (!parsed.ok) {
        throw new Error(parsed.error || 'Error consultando infracciones en TikTok.');
      }
      // Evitar falsos "ok": si TODAS las consultas Webcast fallaron no pisar el último estado válido
      const parsedErrors = Array.isArray(parsed.errors) ? parsed.errors.filter(Boolean) : [];
      const gotAnyData = Boolean(parsed.score_available) ||
        (Number(parsed.history_count) || 0) > 0 ||
        (Number(parsed.active_count) || 0) > 0 ||
        (Array.isArray(parsed.history_violations) && parsed.history_violations.length > 0);
      if (parsedErrors.length > 0 && !gotAnyData) {
        throw new Error(`TikTok no devolvió datos válidos: ${String(parsedErrors[0]).slice(0, 160)}`);
      }

      // If light poll discovered an active violation or score drop, do a full refresh for history & transactions!
      const prevScore = prev?.scoreAvailable ? toFiniteScore(prev.score) : null;
      const newScore = parsed.score_available ? toFiniteScore(parsed.score) : null;
      const scoreDropped = prevScore !== null && newScore !== null && newScore < prevScore;
      const prevActiveIds = new Set((prev?.activeViolations || []).map((v) => v.id).filter(Boolean));
      const newActiveList = Array.isArray(parsed.active_violations) ? parsed.active_violations : [];
      const newlyDetected = newActiveList.filter((v) => v.id && !prevActiveIds.has(v.id));

      const nextEntry = {
        ok: true,
        checkedAt: parsed.checked_at || new Date().toISOString(),
        status: parsed.status || 'ok',
        score: newScore,
        scoreMax: Number(parsed.score_max) || 100,
        scoreAvailable: Boolean(parsed.score_available),
        scoreTier: parsed.score_tier || 'Sin historial',
        alarmType: Number(parsed.alarm_type) || 0,
        alarmEndTime: Number(parsed.alarm_end_time) || 0,
        latestUpdatedTime: Number(parsed.latest_updated_time) || 0,
        revokedPermissions: light ? (prev?.revokedPermissions || []) : (parsed.revoked_permissions || []),
        activeCount: Number(parsed.active_count) || 0,
        historyCount: Math.max(Number(parsed.history_count) || 0, light ? (Number(prev?.historyCount) || 0) : 0),
        activeViolations: newActiveList,
        historyViolations: light && (!parsed.history_violations || parsed.history_violations.length === 0)
          ? (prev?.historyViolations || [])
          : (parsed.history_violations || []),
        transactionsTotal: light ? (Number(prev?.transactionsTotal) || 0) : (Number(parsed.transactions_total) || 0),
        scoreTransactions: light && (!parsed.score_transactions || parsed.score_transactions.length === 0)
          ? (prev?.scoreTransactions || [])
          : (parsed.score_transactions || []),
        roomFlags: parsed.room_flags || {},
        errors: Array.isArray(parsed.errors) ? parsed.errors : [],
        error: ''
      };

      this.byAccount.set(accountId, nextEntry);
      this._saveState();

      // Emit real-time alert when a NEW active violation appears or score drops!
      if (newlyDetected.length > 0 || (nextEntry.activeCount > 0 && (!prev || prev.activeCount === 0)) || scoreDropped) {
        const handleLabel = acc.username ? `@${acc.username}` : acc.name;
        const firstV = newlyDetected[0] || newActiveList[0] || null;
        const alertObj = {
          id: `sfa-${Date.now().toString(36)}`,
          at: new Date().toISOString(),
          accountId: acc.id,
          accountLabel: handleLabel,
          liveRoomId,
          type: firstV ? 'active_violation' : 'score_drop',
          violationType: firstV?.violation_type || '',
          perceptionCode: firstV?.perception_code || '',
          isPermanent: Boolean(firstV?.is_permanent),
          score: nextEntry.score,
          prevScore,
          activeCount: nextEntry.activeCount,
          title: firstV ? firstV.title : `Score bajó a ${nextEntry.score}/100`,
          reason: firstV ? firstV.reason : `Tu Standing Score bajó de ${prevScore} a ${nextEntry.score}.`,
          endTime: firstV?.end_time || 0,
          detailUrl: firstV?.detail_url || ''
        };
        this.alertsLog.unshift(alertObj);
        this.alertsLog = this.alertsLog.slice(0, 30);
        this._saveState();
        this.emit('safety_alert', alertObj);
      }

      this.inFlight.delete(accountId);
      const snap = this.getSnapshot();
      this.emit('safety_updated', snap);
      if (light && !this._stopped && (newlyDetected.length > 0 || scoreDropped)) {
        const ft = setTimeout(() => {
          this._followupTimers.delete(ft);
          if (this._stopped) return;
          this.checkAccount(accountId, { light: false, force: true }).catch(() => {});
        }, 1500);
        ft.unref?.();
        this._followupTimers.add(ft);
      }
      return snap;
    } catch (err) {
      this.inFlight.delete(accountId);
      const errMsg = String(err?.message || err || 'Error consultando infracciones').slice(0, 220);
      this.byAccount.set(accountId, {
        ...(prev || {}),
        ok: false,
        checkedAt: prev?.checkedAt || new Date().toISOString(),
        lastErrorAt: new Date().toISOString(),
        error: errMsg
      });
      this._saveState();
      const snap = this.getSnapshot();
      this.emit('safety_updated', snap);
      throw err;
    } finally {
      this.inFlight.delete(accountId);
    }
  }

  async checkAllAccounts({ light = false, force = false } = {}) {
    const eligible = this._listEligibleAccounts();
    for (const acc of eligible) {
      try {
        await this.checkAccount(acc.id, { light, force });
      } catch {}
    }
    return this.getSnapshot();
  }

  async _pollTick() {
    if (this._polling) return;
    this._polling = true;
    try {
      const vpnSt = this.vpn?.getCachedSummary?.();
      if (this.requireVpn && vpnSt && !vpnSt.tunUp) return;
      const eligible = this._listEligibleAccounts();
      const now = Date.now();
      for (const acc of eligible) {
        const liveRoomId = this._getActiveRoomIdForAccount(acc.id);
        // Cuentas sin permiso LIVE (fase 0→1K) no tienen Standing Score: solo revisión manual
        if (!liveRoomId && acc.verified === false) continue;
        const prev = this.byAccount.get(acc.id);
        const lastErrTs = prev?.lastErrorAt ? Date.parse(prev.lastErrorAt) : 0;
        if (prev?.ok === false && Number.isFinite(lastErrTs) && (now - lastErrTs) < ERROR_BACKOFF_MS) continue;
        const lastTs = prev?.checkedAt ? Date.parse(prev.checkedAt) : 0;
        const ageMs = Number.isFinite(lastTs) && lastTs > 0 ? (now - lastTs) : Infinity;

        if (liveRoomId) {
          if (ageMs >= LIVE_POLL_INTERVAL_MS) {
            // Do full scan if never scanned before, otherwise lightweight live poll
            await this.checkAccount(acc.id, { light: Boolean(prev?.ok), force: true }).catch(() => {});
          }
        } else if (ageMs >= IDLE_POLL_INTERVAL_MS) {
          await this.checkAccount(acc.id, { light: Boolean(prev?.ok), force: true }).catch(() => {});
        }
      }
    } catch {} finally {
      this._polling = false;
    }
  }

  start() {
    if (this.pollTimer) return;
    this._stopped = false;
    // Initial gentle check 12s after server boot (only refreshes stale/unscanned accounts)
    this._bootTimer = setTimeout(() => {
      this._bootTimer = null;
      this._pollTick().catch(() => {});
    }, 12000);
    if (typeof this._bootTimer.unref === 'function') this._bootTimer.unref();
    this.pollTimer = setInterval(() => {
      this._pollTick().catch(() => {});
    }, 45000);
    if (typeof this.pollTimer.unref === 'function') this.pollTimer.unref();
  }

  stop() {
    this._stopped = true;
    if (this._bootTimer) {
      clearTimeout(this._bootTimer);
      this._bootTimer = null;
    }
    if (this.pollTimer) {
      clearInterval(this.pollTimer);
      this.pollTimer = null;
    }
    for (const ft of this._followupTimers) {
      clearTimeout(ft);
    }
    this._followupTimers.clear();
  }
}
