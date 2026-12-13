import crypto from 'crypto';
import { EventEmitter } from 'events';
import fs from 'fs';
import path from 'path';
import { fileURLToPath } from 'url';
import { atomicWriteFileSync, cleanHandle } from './utils.js';

const __filename = fileURLToPath(import.meta.url);
const __dirname = path.dirname(__filename);

const DEFAULT_STATE_PATH = path.join(__dirname, 'data', 'warmup_state.json');
const MAX_LOGS = 50;
const SCHEDULER_TICK_MS = 60 * 1000;
const BOOT_DELAY_MS = 45 * 1000;

const COOLDOWN_CAPTCHA_MS = 12 * 60 * 60 * 1000;
const COOLDOWN_AUTH_EXPIRED_MS = 24 * 60 * 60 * 1000;
const COOLDOWN_ERROR_MS = 60 * 60 * 1000;

const VALID_INTENSITIES = new Set(['light', 'normal', 'revive']);
const VALID_NICHES = new Set(['cdrama', 'gaming', 'general']);

function getLocalDateKey(date = new Date()) {
  const y = date.getFullYear();
  const m = String(date.getMonth() + 1).padStart(2, '0');
  const d = String(date.getDate()).padStart(2, '0');
  return `${y}-${m}-${d}`;
}

function isWithinActiveHours(startHour = 8, endHour = 23, now = new Date()) {
  const s = Math.max(0, Math.min(23, Number(startHour) || 0));
  const e = Math.max(0, Math.min(23, Number(endHour) || 23));
  const h = now.getHours();
  if (s <= e) return h >= s && h <= e;
  return h >= s || h <= e;
}

function clampInt(val, min, max, fallback) {
  const n = Number(val);
  if (!Number.isFinite(n)) return fallback;
  return Math.max(min, Math.min(max, Math.floor(n)));
}

function normalizeNiche(rawNiche = '', sourceMode = '') {
  const sm = String(sourceMode || '').trim().toLowerCase();
  const n = String(rawNiche || '').trim().toLowerCase();
  if (sm === 'cdrama_narrated' || /cdrama|novela|drama|serie/i.test(n)) return 'cdrama';
  if (/gaming|game|roblox|gta|minecraft|freefire|valorant|fortnite/i.test(n)) return 'gaming';
  if (VALID_NICHES.has(n)) return n;
  return 'general';
}

function parseLastJsonLine(stdout = '') {
  const lines = String(stdout || '')
    .split(/\r?\n/)
    .map((l) => l.trim())
    .filter(Boolean);
  for (let i = lines.length - 1; i >= 0; i--) {
    const line = lines[i];
    if (!line.startsWith('{') || !line.endsWith('}')) continue;
    try {
      const parsed = JSON.parse(line);
      if (parsed && typeof parsed === 'object') return parsed;
    } catch {}
  }
  return null;
}

const INTENSITY_PRESETS = {
  revive: {
    enabled: true,
    intensity: 'revive',
    sessionsPerDay: 3,
    durationSec: 420,
    maxLikes: 6,
    maxComments: 2,
    maxSearches: 2,
    maxBookmarks: 2,
    maxFollows: 1
  },
  normal: {
    enabled: true,
    intensity: 'normal',
    sessionsPerDay: 2,
    durationSec: 300,
    maxLikes: 4,
    maxComments: 1,
    maxSearches: 2,
    maxBookmarks: 1,
    maxFollows: 1
  },
  light: {
    enabled: true,
    intensity: 'light',
    sessionsPerDay: 2,
    durationSec: 210,
    maxLikes: 3,
    maxComments: 1,
    maxSearches: 1,
    maxBookmarks: 1,
    maxFollows: 0
  }
};

function defaultProfileForAccount(isNewOrZeroView) {
  return { ...(isNewOrZeroView ? INTENSITY_PRESETS.revive : INTENSITY_PRESETS.light) };
}

function jitterCount(base, min, max) {
  const b = clampInt(base, min, max, min);
  const delta = Math.floor(Math.random() * 3) - 1; // -1, 0, +1
  const low = b > 0 ? Math.max(min, 1) : min;
  return clampInt(b + delta, low, max, b);
}

function randomizeDurationSec(baseSec) {
  const b = clampInt(baseSec, 15, 1200, 300);
  const factor = 0.75 + Math.random() * 0.5; // ±25%
  const raw = Math.round(b * factor);
  const minBound = b < 120 ? Math.max(15, Math.round(b * 0.75)) : 120;
  const maxBound = b > 900 ? Math.min(1200, Math.round(b * 1.25)) : 900;
  return clampInt(raw, minBound, maxBound, b);
}

export class WarmupEngine extends EventEmitter {
  constructor({
    store,
    manager = null,
    growth = null,
    vpnWarmupRunner = null,
    directWarmupRunner = null,
    statePath = DEFAULT_STATE_PATH,
    enableScheduler = true
  } = {}) {
    super();
    this.store = store;
    this.manager = manager;
    this.growth = growth;
    this.vpnWarmupRunner = vpnWarmupRunner;
    this.directWarmupRunner = directWarmupRunner;
    this.statePath = statePath || DEFAULT_STATE_PATH;
    this._activeSession = null;
    this._tickTimer = null;
    this._bootTimer = null;
    this._ticking = false;
    this._isDestroyed = false;

    fs.mkdirSync(path.dirname(this.statePath), { recursive: true });
    this.state = this._loadState();
    this._syncAccounts({ saveIfChanged: true });

    if (enableScheduler) {
      this._startScheduler();
    }
  }

  _defaultState() {
    return {
      enabled: true,
      activeHoursStart: 8,
      activeHoursEnd: 23,
      minIntervalMin: 180,
      jitterMin: 45,
      accounts: {},
      logs: []
    };
  }

  _loadState() {
    const base = this._defaultState();
    try {
      if (!fs.existsSync(this.statePath)) return base;
      const parsed = JSON.parse(fs.readFileSync(this.statePath, 'utf-8'));
      if (!parsed || typeof parsed !== 'object') return base;
      return {
        enabled: parsed.enabled !== undefined ? Boolean(parsed.enabled) : true,
        activeHoursStart: clampInt(parsed.activeHoursStart, 0, 23, 8),
        activeHoursEnd: clampInt(parsed.activeHoursEnd, 0, 23, 23),
        minIntervalMin: clampInt(parsed.minIntervalMin, 30, 720, 180),
        jitterMin: clampInt(parsed.jitterMin, 0, 120, 45),
        accounts: parsed.accounts && typeof parsed.accounts === 'object' ? parsed.accounts : {},
        logs: Array.isArray(parsed.logs) ? parsed.logs.slice(0, MAX_LOGS) : []
      };
    } catch (err) {
      console.warn('[WarmupEngine] Error leyendo warmup_state.json, usando estado inicial:', err?.message || err);
      return base;
    }
  }

  _saveState() {
    try {
      fs.mkdirSync(path.dirname(this.statePath), { recursive: true });
      atomicWriteFileSync(this.statePath, JSON.stringify(this.state, null, 2), { mode: 0o600 });
    } catch (err) {
      console.error('[WarmupEngine] Error guardando warmup_state.json:', err?.message || err);
    }
  }

  _log(level, accountId, handle, message, extra = {}) {
    const entry = {
      id: `wu_${Date.now().toString(36)}_${crypto.randomBytes(2).toString('hex')}`,
      ts: new Date().toISOString(),
      level: level || 'info',
      accountId: String(accountId || ''),
      handle: cleanHandle(handle || ''),
      message: String(message || '').slice(0, 320),
      ...extra
    };
    this.state.logs.unshift(entry);
    if (this.state.logs.length > MAX_LOGS) {
      this.state.logs.length = MAX_LOGS;
    }
    this._saveState();
    if (!this._isDestroyed) {
      this.emit('warmup_activity', entry);
    }
    return entry;
  }

  _listStoreAccounts() {
    if (!this.store) return [];
    if (typeof this.store.listAccounts === 'function') {
      return this.store.listAccounts();
    }
    if (typeof this.store.listAccountsSafe === 'function') {
      return this.store.listAccountsSafe();
    }
    return [];
  }

  _findGrowthTargetForAccount(acc, targets = []) {
    const accHandle = cleanHandle(acc?.username || '').toLowerCase();
    return targets.find((gt) => {
      if (gt.accountId && acc?.id && gt.accountId === acc.id) return true;
      if (accHandle && cleanHandle(gt.handle || '').toLowerCase() === accHandle) return true;
      return false;
    }) || null;
  }

  _isNewOrZeroViewAccount(acc, target) {
    const accFollowers = Number.isFinite(Number(acc?.followersCount)) ? Number(acc.followersCount) : null;
    const targetFollowers = Number.isFinite(Number(target?.currentFollowers)) ? Number(target.currentFollowers) : null;
    const followers = accFollowers !== null ? accFollowers : targetFollowers;
    if (followers !== null && followers < 20) return true;
    if (target?.autopilot?.enabled === false) {
      const zeroStreak = Number(target?.studioAudit?.zeroViewStreak) || 0;
      const recentMax = target?.studioAudit?.recentMaxViews;
      if (zeroStreak > 0 || recentMax === 0) return true;
    }
    return false;
  }

  _ensureDailyCounters(rec, todayKey = getLocalDateKey()) {
    if (rec.todayDate !== todayKey) {
      rec.todayDate = todayKey;
      rec.sessionsToday = 0;
      rec.videosWatched = 0;
      rec.likesGiven = 0;
      rec.commentsPosted = 0;
      rec.searchesDone = 0;
      rec.profilesVisited = 0;
      rec.bookmarksGiven = 0;
      rec.followsGiven = 0;
      rec.commentsRead = 0;
    } else {
      if (rec.bookmarksGiven === undefined) rec.bookmarksGiven = 0;
      if (rec.followsGiven === undefined) rec.followsGiven = 0;
      if (rec.commentsRead === undefined) rec.commentsRead = 0;
    }
  }

  _computeNextRunAt(rec, nowMs = Date.now(), { initialStaggerIdx = -1 } = {}) {
    if (!this.state.enabled || !rec.enabled) return null;

    const now = new Date(nowMs);
    const todayKey = getLocalDateKey(now);
    const sessionsToday = rec.todayDate === todayKey ? (Number(rec.sessionsToday) || 0) : 0;
    const sessionsPerDay = clampInt(rec.sessionsPerDay, 1, 8, 2);
    const startH = clampInt(this.state.activeHoursStart, 0, 23, 8);
    const endH = clampInt(this.state.activeHoursEnd, 0, 23, 23);
    const baseMin = clampInt(this.state.minIntervalMin, 30, 720, 180);
    const jitter = clampInt(this.state.jitterMin, 0, 120, 45);

    let candidateMs = nowMs;

    const cooldownMs = Date.parse(rec.cooldownUntil || 0) || 0;
    if (cooldownMs > candidateMs) {
      candidateMs = cooldownMs;
    }

    if (initialStaggerIdx >= 0) {
      const baseOffsetMin = 12 + initialStaggerIdx * 35;
      const randOffsetMin = Math.floor(Math.random() * 25);
      candidateMs = Math.max(candidateMs, nowMs + (baseOffsetMin + randOffsetMin) * 60 * 1000);
    } else if (sessionsToday >= sessionsPerDay) {
      const tomorrow = new Date(now);
      tomorrow.setDate(tomorrow.getDate() + 1);
      const randMin = Math.floor(Math.random() * 40) + 5;
      tomorrow.setHours(startH, randMin, 0, 0);
      candidateMs = Math.max(candidateMs, tomorrow.getTime());
    } else {
      const lastTs = Date.parse(rec.lastRunAt || 0) || 0;
      if (lastTs > 0) {
        const jitterOffsetMin = jitter > 0 ? Math.round((Math.random() * 2 - 1) * jitter) : 0;
        const intervalMs = Math.max(30, baseMin + jitterOffsetMin) * 60 * 1000;
        candidateMs = Math.max(candidateMs, lastTs + intervalMs);
      } else {
        const randDelayMin = 8 + Math.floor(Math.random() * 25);
        candidateMs = Math.max(candidateMs, nowMs + randDelayMin * 60 * 1000);
      }
    }

    const candDate = new Date(candidateMs);
    if (!isWithinActiveHours(startH, endH, candDate)) {
      const nextWindow = new Date(candDate);
      const randMin = 5 + Math.floor(Math.random() * 35);
      if (startH <= endH) {
        if (candDate.getHours() > endH) {
          nextWindow.setDate(nextWindow.getDate() + 1);
        }
        nextWindow.setHours(startH, randMin, 0, 0);
      } else {
        nextWindow.setHours(startH, randMin, 0, 0);
      }
      candidateMs = Math.max(candidateMs, nextWindow.getTime());
    }

    return new Date(candidateMs).toISOString();
  }

  _discoverTikTokAccounts() {
    const allAccounts = this._listStoreAccounts();
    const targets = typeof this.store?.listGrowthTargets === 'function' ? this.store.listGrowthTargets() : [];
    const discovered = [];

    for (const acc of allAccounts) {
      if (!acc || acc.platform !== 'tiktok') continue;
      const raw = typeof this.store?.getAccountRaw === 'function' ? this.store.getAccountRaw(acc.id) : acc;
      const cookiesAbsPath = raw?.cookiesAbsPath || (raw?.cookiesFile ? path.resolve(__dirname, raw.cookiesFile) : null);
      if (!cookiesAbsPath || !fs.existsSync(cookiesAbsPath)) continue;

      const target = this._findGrowthTargetForAccount(acc, targets);
      const handle = cleanHandle(acc.username || target?.handle || acc.name || '');
      if (!handle) continue;

      discovered.push({
        accountId: acc.id,
        name: acc.name || `@${handle}`,
        handle,
        cookiesAbsPath,
        followersCount: acc.followersCount ?? target?.currentFollowers ?? null,
        sessionValid: acc.sessionValid !== false,
        cookiesHealth: acc.cookiesMeta?.health || 'ok',
        target
      });
    }
    return discovered;
  }

  _syncAccounts({ saveIfChanged = true } = {}) {
    const discovered = this._discoverTikTokAccounts();
    const todayKey = getLocalDateKey();
    let changed = false;
    let newIdx = 0;

    for (const item of discovered) {
      const existing = this.state.accounts[item.accountId];
      const targetNiche = normalizeNiche(item.target?.niche, item.target?.autopilot?.sourceMode);
      const targetUseVpn = Boolean(item.target?.autopilot?.useVpn);

      if (!existing) {
        const isNew = this._isNewOrZeroViewAccount(item, item.target);
        const defaults = defaultProfileForAccount(isNew);
        const rec = {
          accountId: item.accountId,
          handle: item.handle,
          name: item.name,
          profileType: isNew ? 'revive_new' : 'aged_maintenance',
          ...defaults,
          niche: targetNiche,
          nicheOverride: false,
          useVpn: targetUseVpn,
          useVpnOverride: false,
          todayDate: todayKey,
          sessionsToday: 0,
          videosWatched: 0,
          likesGiven: 0,
          commentsPosted: 0,
          searchesDone: 0,
          profilesVisited: 0,
          bookmarksGiven: 0,
          followsGiven: 0,
          commentsRead: 0,
          avgWatchSec: 0,
          totalSessions: 0,
          totalVideosWatched: 0,
          totalLikesGiven: 0,
          totalCommentsPosted: 0,
          totalSearchesDone: 0,
          totalBookmarksGiven: 0,
          totalFollowsGiven: 0,
          totalCommentsRead: 0,
          lastRunAt: null,
          lastDurationSec: 0,
          lastStatus: 'idle',
          lastError: '',
          cooldownUntil: null,
          cooldownReason: '',
          consecutiveErrors: 0,
          nextRunAt: null
        };
        rec.nextRunAt = this._computeNextRunAt(rec, Date.now(), { initialStaggerIdx: newIdx });
        newIdx += 1;
        this.state.accounts[item.accountId] = rec;
        changed = true;
      } else {
        if (existing.handle !== item.handle) {
          existing.handle = item.handle;
          changed = true;
        }
        if (existing.name !== item.name) {
          existing.name = item.name;
          changed = true;
        }
        if (!existing.nicheOverride && existing.niche !== targetNiche) {
          existing.niche = targetNiche;
          changed = true;
        }
        if (!existing.useVpnOverride && Boolean(existing.useVpn) !== targetUseVpn) {
          existing.useVpn = targetUseVpn;
          changed = true;
        }
        const preset = INTENSITY_PRESETS[existing.intensity] || INTENSITY_PRESETS.light;
        if (existing.maxBookmarks === undefined) {
          existing.maxBookmarks = preset.maxBookmarks;
          changed = true;
        }
        if (existing.maxFollows === undefined) {
          existing.maxFollows = preset.maxFollows;
          changed = true;
        }
        if (existing.bookmarksGiven === undefined) {
          existing.bookmarksGiven = 0;
          changed = true;
        }
        if (existing.followsGiven === undefined) {
          existing.followsGiven = 0;
          changed = true;
        }
        if (existing.commentsRead === undefined) {
          existing.commentsRead = 0;
          changed = true;
        }
        if (existing.avgWatchSec === undefined) {
          existing.avgWatchSec = 0;
          changed = true;
        }
        if (existing.todayDate !== todayKey) {
          this._ensureDailyCounters(existing, todayKey);
          changed = true;
        }
        if (this.state.enabled && existing.enabled && !existing.nextRunAt) {
          existing.nextRunAt = this._computeNextRunAt(existing, Date.now());
          changed = true;
        }
      }
    }

    if (changed && saveIfChanged) {
      this._saveState();
    }
    return discovered;
  }

  _checkGrowthBusy() {
    if (!this.growth) return { busy: false, reason: '' };
    if (this.growth._activeUpload) return { busy: true, reason: 'growth_upload_active' };
    if (this.growth._activeRender) return { busy: true, reason: 'growth_render_active' };
    if (this.growth._activeStudioAudit) return { busy: true, reason: 'growth_studio_audit_active' };
    if (this.growth._activeAutopilotTargetId) return { busy: true, reason: 'growth_autopilot_active' };
    return { busy: false, reason: '' };
  }

  _isAccountStreamingLive(accountId) {
    if (!this.manager || typeof this.manager.listStreams !== 'function') return false;
    const streams = this.manager.listStreams();
    return streams.some(
      (s) => s?.config?.accountId === accountId && ['starting', 'running', 'reconnecting'].includes(s.status)
    );
  }

  _startScheduler() {
    this._bootTimer = setTimeout(() => {
      if (!this._isDestroyed) {
        this._tick().catch(() => {});
      }
    }, BOOT_DELAY_MS);
    this._bootTimer.unref?.();

    this._tickTimer = setInterval(() => {
      this._tick().catch(() => {});
    }, SCHEDULER_TICK_MS);
    this._tickTimer.unref?.();
  }

  destroy() {
    this._isDestroyed = true;
    if (this._bootTimer) {
      clearTimeout(this._bootTimer);
      this._bootTimer = null;
    }
    if (this._tickTimer) {
      clearInterval(this._tickTimer);
      this._tickTimer = null;
    }
  }

  async _tick() {
    if (this._isDestroyed || this._ticking || this._activeSession) return;
    if (!this.state.enabled) return;

    this._ticking = true;
    try {
      const discovered = this._syncAccounts({ saveIfChanged: true });
      const now = new Date();
      const nowMs = now.getTime();
      if (!isWithinActiveHours(this.state.activeHoursStart, this.state.activeHoursEnd, now)) {
        return;
      }

      const growthBusy = this._checkGrowthBusy();
      if (growthBusy.busy) return;

      const todayKey = getLocalDateKey(now);
      const dueCandidates = [];

      for (const item of discovered) {
        const rec = this.state.accounts[item.accountId];
        if (!rec || !rec.enabled) continue;
        this._ensureDailyCounters(rec, todayKey);
        if (rec.sessionsToday >= clampInt(rec.sessionsPerDay, 1, 8, 2)) continue;
        if (item.cookiesHealth === 'expired') continue;

        const cooldownMs = Date.parse(rec.cooldownUntil || 0) || 0;
        if (cooldownMs > nowMs) continue;
        if (this._isAccountStreamingLive(item.accountId)) continue;

        const nextMs = Date.parse(rec.nextRunAt || 0) || 0;
        if (nextMs > nowMs) continue;

        dueCandidates.push({ item, rec, nextMs });
      }

      if (dueCandidates.length === 0) return;

      // Pick the most overdue account; run at most ONE per tick
      dueCandidates.sort((a, b) => a.nextMs - b.nextMs);
      const chosen = dueCandidates[0];
      await this._executeSession(chosen.item, chosen.rec, { dryRun: false, manual: false });
    } catch (err) {
      console.error('[WarmupEngine] Error en tick scheduler:', err?.message || err);
    } finally {
      this._ticking = false;
    }
  }

  async _executeSession(item, rec, { dryRun = false, manual = false } = {}) {
    if (this._activeSession) {
      throw new Error(`Ya hay una sesión de warm-up activa (@${this._activeSession.handle}).`);
    }

    const useVpn = Boolean(rec.useVpn);
    const runner = useVpn ? this.vpnWarmupRunner : this.directWarmupRunner;
    if (typeof runner !== 'function') {
      throw new Error(useVpn ? 'Runner VPN de warm-up no configurado.' : 'Runner directo de warm-up no configurado.');
    }

    const intensity = VALID_INTENSITIES.has(rec.intensity) ? rec.intensity : 'light';
    const preset = INTENSITY_PRESETS[intensity] || INTENSITY_PRESETS.light;
    const niche = VALID_NICHES.has(rec.niche) ? rec.niche : 'general';
    const baseDurationSec = clampInt(rec.durationSec, 15, 1200, preset.durationSec);
    const baseMaxLikes = clampInt(rec.maxLikes, 0, 20, preset.maxLikes);
    const maxComments = clampInt(rec.maxComments, 0, 10, preset.maxComments);
    const maxSearches = clampInt(rec.maxSearches, 0, 10, preset.maxSearches);
    const baseMaxBookmarks = clampInt(rec.maxBookmarks, 0, 10, preset.maxBookmarks);
    const maxFollows = clampInt(rec.maxFollows, 0, 5, preset.maxFollows);

    const effectiveDurationSec = dryRun ? baseDurationSec : randomizeDurationSec(baseDurationSec);
    const effectiveMaxLikes = dryRun ? baseMaxLikes : jitterCount(baseMaxLikes, 0, 20);
    const effectiveMaxBookmarks = dryRun ? baseMaxBookmarks : jitterCount(baseMaxBookmarks, 0, 10);

    const cliArgs = [
      '--cookies', item.cookiesAbsPath,
      '--handle', item.handle,
      '--niche', niche,
      '--intensity', intensity,
      '--duration-sec', String(effectiveDurationSec),
      '--max-likes', String(effectiveMaxLikes),
      '--max-comments', String(maxComments),
      '--max-searches', String(maxSearches),
      '--max-bookmarks', String(effectiveMaxBookmarks),
      '--max-follows', String(maxFollows)
    ];
    if (dryRun) {
      cliArgs.push('--dry-run');
    }

    const timeoutMs = Math.max(960000, (effectiveDurationSec + 180) * 1000);
    const startedAt = new Date().toISOString();

    this._activeSession = {
      accountId: item.accountId,
      handle: item.handle,
      intensity,
      niche,
      useVpn,
      durationSec: effectiveDurationSec,
      maxLikes: effectiveMaxLikes,
      maxBookmarks: effectiveMaxBookmarks,
      maxFollows,
      dryRun: Boolean(dryRun),
      manual: Boolean(manual),
      startedAt
    };
    rec.lastStatus = dryRun ? 'running_dry' : 'running';
    this._saveState();
    this.emit('warmup_state', this.getStatus());

    let parsed = null;
    let rawStdout = '';
    let rawStderr = '';
    let execErr = null;

    try {
      const out = await runner(cliArgs, timeoutMs);
      rawStdout = out?.stdout || '';
      rawStderr = out?.stderr || '';
      parsed = parseLastJsonLine(rawStdout);
      if (!parsed) {
        execErr = new Error('tiktok_warmup.py no devolvió JSON estructurado válido.');
      }
    } catch (err) {
      execErr = err;
      rawStdout = err?.stdout || '';
      rawStderr = err?.stderr || '';
      parsed = parseLastJsonLine(rawStdout);
    } finally {
      this._activeSession = null;
    }

    const nowMs = Date.now();
    const nowIso = new Date(nowMs).toISOString();
    const todayKey = getLocalDateKey(new Date(nowMs));
    this._ensureDailyCounters(rec, todayKey);

    const captchaHit = Boolean(parsed?.captcha_hit) || /captcha_required|captcha/i.test(`${parsed?.error || ''} ${execErr?.message || ''}`);
    const authExpired = Boolean(parsed?.auth_expired) || /auth_expired|login_required|session_expired/i.test(`${parsed?.error || ''} ${execErr?.message || ''}`);
    const ok = Boolean(parsed?.ok) && !execErr && !captchaHit && !authExpired;

    const resultSummary = {
      ok,
      code: String(parsed?.code || (ok ? 'ok' : (captchaHit ? 'captcha_required' : (authExpired ? 'auth_expired' : 'runtime_error')))),
      handle: item.handle,
      intensity,
      niche,
      useVpn,
      dryRun: Boolean(dryRun),
      planned_duration_sec: effectiveDurationSec,
      duration_sec: Number(parsed?.duration_sec) || 0,
      videos_watched: Number(parsed?.videos_watched) || 0,
      likes_given: Number(parsed?.likes_given) || 0,
      comments_posted: Number(parsed?.comments_posted) || 0,
      searches_done: Number(parsed?.searches_done) || 0,
      profiles_visited: Number(parsed?.profiles_visited) || 0,
      bookmarks_given: Number(parsed?.bookmarks_given) || 0,
      follows_given: Number(parsed?.follows_given) || 0,
      comments_read: Number(parsed?.comments_read) || 0,
      avg_watch_sec: Number(parsed?.avg_watch_sec) || 0,
      phases_completed: Array.isArray(parsed?.phases_completed) ? parsed.phases_completed : [],
      warnings: Array.isArray(parsed?.warnings) ? parsed.warnings.slice(-15) : [],
      captcha_hit: captchaHit,
      auth_expired: authExpired,
      actions_log: Array.isArray(parsed?.actions_log) ? parsed.actions_log.slice(-25) : [],
      error: String(parsed?.error || execErr?.message || '').trim().slice(0, 320)
    };

    if (dryRun) {
      rec.lastStatus = ok ? 'dry_run_ok' : 'dry_run_error';
      if (!ok) rec.lastError = resultSummary.error;
      this._log(
        ok ? 'info' : 'warn',
        item.accountId,
        item.handle,
        ok
          ? `Dry-run OK (${useVpn ? 'VPN' : 'Directo'}, ${intensity}, ${resultSummary.duration_sec}s)`
          : `Dry-run falló: ${resultSummary.error || 'error desconocido'}`,
        { dryRun: true, useVpn, intensity }
      );
      this.emit('warmup_state', this.getStatus());
      return resultSummary;
    }

    rec.lastRunAt = nowIso;
    rec.lastDurationSec = resultSummary.duration_sec;

    if (ok) {
      rec.sessionsToday += 1;
      rec.videosWatched += resultSummary.videos_watched;
      rec.likesGiven += resultSummary.likes_given;
      rec.commentsPosted += resultSummary.comments_posted;
      rec.searchesDone += resultSummary.searches_done;
      rec.profilesVisited += resultSummary.profiles_visited;
      rec.bookmarksGiven += resultSummary.bookmarks_given;
      rec.followsGiven += resultSummary.follows_given;
      rec.commentsRead += resultSummary.comments_read;
      rec.avgWatchSec = resultSummary.avg_watch_sec;

      rec.totalSessions = (Number(rec.totalSessions) || 0) + 1;
      rec.totalVideosWatched = (Number(rec.totalVideosWatched) || 0) + resultSummary.videos_watched;
      rec.totalLikesGiven = (Number(rec.totalLikesGiven) || 0) + resultSummary.likes_given;
      rec.totalCommentsPosted = (Number(rec.totalCommentsPosted) || 0) + resultSummary.comments_posted;
      rec.totalSearchesDone = (Number(rec.totalSearchesDone) || 0) + resultSummary.searches_done;
      rec.totalBookmarksGiven = (Number(rec.totalBookmarksGiven) || 0) + resultSummary.bookmarks_given;
      rec.totalFollowsGiven = (Number(rec.totalFollowsGiven) || 0) + resultSummary.follows_given;
      rec.totalCommentsRead = (Number(rec.totalCommentsRead) || 0) + resultSummary.comments_read;

      rec.consecutiveErrors = 0;
      rec.lastStatus = 'ok';
      rec.lastError = '';
      rec.cooldownUntil = null;
      rec.cooldownReason = '';
      rec.nextRunAt = this._computeNextRunAt(rec, nowMs);

      this._log(
        'success',
        item.accountId,
        item.handle,
        `Warm-up OK (${useVpn ? 'VPN' : 'Directo'}, ${intensity}): ${resultSummary.videos_watched} videos (avg ${resultSummary.avg_watch_sec}s), ${resultSummary.likes_given} likes, ${resultSummary.bookmarks_given} favs, ${resultSummary.comments_posted} coms, ${resultSummary.comments_read} leídos, ${resultSummary.searches_done} búsquedas, ${resultSummary.follows_given} follows (${resultSummary.duration_sec}s).`,
        {
          useVpn,
          intensity,
          videosWatched: resultSummary.videos_watched,
          likesGiven: resultSummary.likes_given,
          bookmarksGiven: resultSummary.bookmarks_given,
          followsGiven: resultSummary.follows_given,
          commentsPosted: resultSummary.comments_posted,
          commentsRead: resultSummary.comments_read,
          searchesDone: resultSummary.searches_done,
          avgWatchSec: resultSummary.avg_watch_sec,
          durationSec: resultSummary.duration_sec
        }
      );
    } else if (captchaHit) {
      rec.consecutiveErrors = (Number(rec.consecutiveErrors) || 0) + 1;
      rec.lastStatus = 'captcha_cooldown';
      rec.lastError = resultSummary.error || 'captcha_required';
      rec.cooldownUntil = new Date(nowMs + COOLDOWN_CAPTCHA_MS).toISOString();
      rec.cooldownReason = 'captcha_required';
      rec.nextRunAt = this._computeNextRunAt(rec, nowMs);

      this._log(
        'warn',
        item.accountId,
        item.handle,
        `CAPTCHA detectado (${useVpn ? 'VPN' : 'Directo'}): pausa automática de 12h hasta ${rec.cooldownUntil}.`,
        { useVpn, cooldownReason: 'captcha_required', cooldownUntil: rec.cooldownUntil }
      );
    } else if (authExpired) {
      rec.consecutiveErrors = (Number(rec.consecutiveErrors) || 0) + 1;
      rec.lastStatus = 'auth_expired';
      rec.lastError = resultSummary.error || 'auth_expired';
      rec.cooldownUntil = new Date(nowMs + COOLDOWN_AUTH_EXPIRED_MS).toISOString();
      rec.cooldownReason = 'auth_expired';
      rec.nextRunAt = this._computeNextRunAt(rec, nowMs);

      this._log(
        'error',
        item.accountId,
        item.handle,
        `Sesión/cookies expiradas (${useVpn ? 'VPN' : 'Directo'}): pausa automática de 24h hasta ${rec.cooldownUntil}. Renueva cookies.`,
        { useVpn, cooldownReason: 'auth_expired', cooldownUntil: rec.cooldownUntil }
      );
    } else {
      rec.consecutiveErrors = (Number(rec.consecutiveErrors) || 0) + 1;
      rec.lastStatus = 'error';
      rec.lastError = resultSummary.error || 'Error ejecutando warm-up';
      rec.cooldownUntil = new Date(nowMs + COOLDOWN_ERROR_MS).toISOString();
      rec.cooldownReason = 'error_backoff';
      rec.nextRunAt = this._computeNextRunAt(rec, nowMs);

      this._log(
        'error',
        item.accountId,
        item.handle,
        `Error en warm-up (${useVpn ? 'VPN' : 'Directo'}): ${rec.lastError}. Backoff 1h.`,
        { useVpn, cooldownReason: 'error_backoff', cooldownUntil: rec.cooldownUntil }
      );
    }

    this._saveState();
    this.emit('warmup_state', this.getStatus());
    return resultSummary;
  }

  getStatus() {
    const discovered = this._syncAccounts({ saveIfChanged: true });
    const discoveredMap = new Map(discovered.map((d) => [d.accountId, d]));
    const growthBusy = this._checkGrowthBusy();
    const now = new Date();
    const todayKey = getLocalDateKey(now);

    const accounts = discovered.map((item) => {
      const rec = this.state.accounts[item.accountId];
      this._ensureDailyCounters(rec, todayKey);
      const cooldownMs = Date.parse(rec.cooldownUntil || 0) || 0;
      const inCooldown = cooldownMs > now.getTime();
      return {
        ...rec,
        followersCount: item.followersCount,
        cookiesHealth: item.cookiesHealth,
        sessionValid: item.sessionValid,
        isStreamingLive: this._isAccountStreamingLive(item.accountId),
        inCooldown,
        hasGrowthTarget: Boolean(item.target),
        growthTargetId: item.target?.id || null
      };
    });

    // Also include any persisted accounts no longer present in store? Keep clean: only active discovered TikTok accounts.
    return {
      enabled: Boolean(this.state.enabled),
      activeHoursStart: this.state.activeHoursStart,
      activeHoursEnd: this.state.activeHoursEnd,
      withinActiveHours: isWithinActiveHours(this.state.activeHoursStart, this.state.activeHoursEnd, now),
      minIntervalMin: this.state.minIntervalMin,
      jitterMin: this.state.jitterMin,
      activeSession: this._activeSession ? { ...this._activeSession } : null,
      growthBusy: growthBusy.busy,
      growthBusyReason: growthBusy.reason,
      discoveredCount: discoveredMap.size,
      accounts,
      logs: this.state.logs.slice(0, MAX_LOGS)
    };
  }

  updateConfig(payload = {}) {
    if (!payload || typeof payload !== 'object') {
      throw new Error('Payload de configuración inválido.');
    }
    this._syncAccounts({ saveIfChanged: false });

    const isAccountUpdate = Boolean(payload.accountId);

    // Global settings (when not targeting a specific account, or when explicitly provided as global keys)
    if (!isAccountUpdate) {
      if (payload.enabled !== undefined) this.state.enabled = Boolean(payload.enabled);
      if (payload.activeHoursStart !== undefined) {
        this.state.activeHoursStart = clampInt(payload.activeHoursStart, 0, 23, this.state.activeHoursStart);
      }
      if (payload.activeHoursEnd !== undefined) {
        this.state.activeHoursEnd = clampInt(payload.activeHoursEnd, 0, 23, this.state.activeHoursEnd);
      }
      if (payload.minIntervalMin !== undefined) {
        this.state.minIntervalMin = clampInt(payload.minIntervalMin, 30, 720, this.state.minIntervalMin);
      }
      if (payload.jitterMin !== undefined) {
        this.state.jitterMin = clampInt(payload.jitterMin, 0, 120, this.state.jitterMin);
      }
      // Recalculate nextRunAt for enabled accounts if global toggle/hours changed
      for (const rec of Object.values(this.state.accounts)) {
        rec.nextRunAt = this.state.enabled && rec.enabled ? this._computeNextRunAt(rec, Date.now()) : null;
      }
    } else {
      const accountId = String(payload.accountId || '').trim();
      const rec = this.state.accounts[accountId];
      if (!rec) {
        throw new Error(`Cuenta TikTok no encontrada en Warm-Up: ${accountId}`);
      }
      if (payload.enabled !== undefined) rec.enabled = Boolean(payload.enabled);
      if (payload.intensity !== undefined) {
        const val = String(payload.intensity).trim().toLowerCase();
        if (!VALID_INTENSITIES.has(val)) {
          throw new Error('intensity inválida (usa light, normal o revive).');
        }
        rec.intensity = val;
      }
      if (payload.sessionsPerDay !== undefined) {
        rec.sessionsPerDay = clampInt(payload.sessionsPerDay, 1, 8, rec.sessionsPerDay);
      }
      if (payload.durationSec !== undefined) {
        rec.durationSec = clampInt(payload.durationSec, 15, 1200, rec.durationSec);
      }
      if (payload.maxLikes !== undefined) {
        rec.maxLikes = clampInt(payload.maxLikes, 0, 20, rec.maxLikes);
      }
      if (payload.maxComments !== undefined) {
        rec.maxComments = clampInt(payload.maxComments, 0, 10, rec.maxComments);
      }
      if (payload.maxSearches !== undefined) {
        rec.maxSearches = clampInt(payload.maxSearches, 0, 10, rec.maxSearches);
      }
      if (payload.maxBookmarks !== undefined) {
        rec.maxBookmarks = clampInt(payload.maxBookmarks, 0, 10, rec.maxBookmarks);
      }
      if (payload.maxFollows !== undefined) {
        rec.maxFollows = clampInt(payload.maxFollows, 0, 5, rec.maxFollows);
      }
      if (payload.niche !== undefined) {
        const val = String(payload.niche).trim().toLowerCase();
        if (!VALID_NICHES.has(val)) {
          throw new Error('niche inválido (usa cdrama, gaming o general).');
        }
        rec.niche = val;
        rec.nicheOverride = true;
      }
      if (payload.useVpn !== undefined) {
        rec.useVpn = Boolean(payload.useVpn);
        rec.useVpnOverride = true;
      }
      rec.nextRunAt = this.state.enabled && rec.enabled ? this._computeNextRunAt(rec, Date.now()) : null;
    }

    this._saveState();
    const snap = this.getStatus();
    this.emit('warmup_state', snap);
    return snap;
  }

  async runAccountNow(accountId, { dryRun = false } = {}) {
    const id = String(accountId || '').trim();
    const discovered = this._syncAccounts({ saveIfChanged: true });
    const item = discovered.find((d) => d.accountId === id);
    if (!item) {
      throw new Error(`Cuenta TikTok con cookies válidas no encontrada: ${id}`);
    }
    const rec = this.state.accounts[id];
    if (!rec) {
      throw new Error(`Estado de warm-up no inicializado para: ${id}`);
    }
    if (this._activeSession) {
      throw new Error(`Ya hay una sesión de warm-up ejecutándose para @${this._activeSession.handle}.`);
    }
    const growthBusy = this._checkGrowthBusy();
    if (growthBusy.busy) {
      throw new Error(`Growth Studio está ocupado (${growthBusy.reason}); espera a que termine antes de lanzar warm-up.`);
    }
    if (this._isAccountStreamingLive(id)) {
      throw new Error(`La cuenta @${item.handle} está transmitiendo LIVE actualmente.`);
    }

    const result = await this._executeSession(item, rec, { dryRun: Boolean(dryRun), manual: true });
    return {
      ok: Boolean(result.ok),
      accountId: id,
      handle: item.handle,
      dryRun: Boolean(dryRun),
      result,
      status: this.getStatus()
    };
  }

  resetCooldown(accountId) {
    const id = String(accountId || '').trim();
    this._syncAccounts({ saveIfChanged: false });
    const rec = this.state.accounts[id];
    if (!rec) {
      throw new Error(`Cuenta TikTok no encontrada en Warm-Up: ${id}`);
    }
    rec.cooldownUntil = null;
    rec.cooldownReason = '';
    rec.consecutiveErrors = 0;
    if (['captcha_cooldown', 'auth_expired', 'error'].includes(rec.lastStatus)) {
      rec.lastStatus = 'idle';
    }
    rec.lastError = '';
    rec.nextRunAt = this.state.enabled && rec.enabled ? this._computeNextRunAt(rec, Date.now()) : null;
    this._log('info', id, rec.handle, 'Cooldown limpiado manualmente.');
    const snap = this.getStatus();
    this.emit('warmup_state', snap);
    return snap;
  }
}
