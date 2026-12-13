import { EventEmitter } from 'events';

export function parseTimeToMinutes(hhmm = '00:00') {
  const m = String(hhmm || '').trim().match(/^([01]\d|2[0-3]):([0-5]\d)$/);
  if (!m) return null;
  return Number(m[1]) * 60 + Number(m[2]);
}

export function isWithinScheduleWindow(startTime, endTime, daysOfWeek = [0, 1, 2, 3, 4, 5, 6], now = new Date()) {
  const sMin = parseTimeToMinutes(startTime);
  const eMin = parseTimeToMinutes(endTime);
  if (sMin === null || eMin === null || sMin === eMin) return false;
  const days = Array.isArray(daysOfWeek) && daysOfWeek.length ? daysOfWeek.map(Number) : [0, 1, 2, 3, 4, 5, 6];
  const curMin = now.getHours() * 60 + now.getMinutes();
  const today = now.getDay();

  if (sMin < eMin) {
    return days.includes(today) && curMin >= sMin && curMin < eMin;
  }
  // Ventana que cruza medianoche (ej. 22:00 -> 02:00)
  if (curMin >= sMin) {
    return days.includes(today);
  }
  if (curMin < eMin) {
    const yesterday = (today + 6) % 7;
    return days.includes(yesterday);
  }
  return false;
}

export class LiveScheduler extends EventEmitter {
  constructor({ store, manager, resolveExtraDestinations = null, enableLoop = false } = {}) {
    super();
    this.store = store;
    this.manager = manager;
    this.resolveExtraDestinations = resolveExtraDestinations;
    this._timer = null;
    this._ticking = false;
    this._isDestroyed = false;

    if (enableLoop) {
      this._timer = setInterval(() => {
        this.tick().catch(() => {});
      }, 30 * 1000);
      this._timer.unref?.();
    }
  }

  async tick(now = new Date()) {
    if (this._isDestroyed || this._ticking || !this.store || !this.manager) return;
    this._ticking = true;
    try {
      const schedules = this.store.listLiveSchedules();
      let activeStreams = this.manager.listStreams();
      let changed = false;

      for (const sched of schedules) {
        if (this._isDestroyed) break;
        const runningStream = sched.activeStreamId
          ? activeStreams.find((s) => s.id === sched.activeStreamId && ['checking', 'starting', 'running', 'reconnecting'].includes(s.status))
          : null;

        if (!sched.enabled) {
          if (sched.activeStreamId && !runningStream) {
            this.store.upsertLiveSchedule({ activeStreamId: null }, sched.id);
            changed = true;
          }
          continue;
        }

        const inWindow = isWithinScheduleWindow(sched.startTime, sched.endTime, sched.daysOfWeek, now);

        if (inWindow && !runningStream) {
          const extraIds = Array.isArray(sched.extraAccountIds) ? sched.extraAccountIds.filter(Boolean) : [];
          const accountBusy = typeof this.manager.isAccountInUse === 'function'
            ? [sched.accountId, ...extraIds].some((aid) => this.manager.isAccountInUse(aid))
            : activeStreams.some(
                (s) => (s.account?.id === sched.accountId || s.config?.accountId === sched.accountId) && ['checking', 'starting', 'running', 'reconnecting', 'stopping'].includes(s.status)
              );
          if (accountBusy) continue;

          const account = this.store.getAccountRaw(sched.accountId);
          if (!account) {
            this.store.upsertLiveSchedule({ lastError: 'Cuenta destino no encontrada.' }, sched.id);
            changed = true;
            continue;
          }

          const extraDestinations = this.resolveExtraDestinations
            ? this.resolveExtraDestinations(sched.extraAccountIds || [], account.id)
            : [];

          try {
            const summary = await this.manager.createAndStartStream({
              accountId: account.id,
              extraAccountIds: sched.extraAccountIds || [],
              extraDestinations,
              sourceUrl: sched.sourceUrl || '',
              tiktokTitle: sched.tiktokTitle || 'Directo Interactivo | Projecto 9x',
              topicId: sched.topicId || '5',
              mode: sched.mode || 'dance_party',
              quality: sched.quality || '1080p30',
              autoReconnect: true,
              antiRestriction: account.platform === 'tiktok',
              donation: this.store.getDonationDefaults(),
              danceParty: { style: sched.danceStyle || 'arena_royale', nativeGiftGoal: true },
              robloxLive: sched.mode === 'roblox_live' ? { layout: 'vertical_crop' } : null
            }, account);

            if (this._isDestroyed) break;
            this.store.upsertLiveSchedule({
              activeStreamId: summary.id,
              lastStartedAt: new Date().toISOString(),
              lastError: ''
            }, sched.id);
            activeStreams = this.manager.listStreams();
            changed = true;
          } catch (err) {
            this.store.upsertLiveSchedule({
              activeStreamId: null,
              lastError: err.message || 'Error iniciando directo programado'
            }, sched.id);
            changed = true;
          }
        } else if (!inWindow && runningStream) {
          try {
            await this.manager.stopStream(runningStream.id);
          } catch {}
          if (this._isDestroyed) break;
          this.store.upsertLiveSchedule({
            activeStreamId: null,
            lastStoppedAt: new Date().toISOString(),
            lastError: ''
          }, sched.id);
          activeStreams = this.manager.listStreams();
          changed = true;
        } else if (sched.activeStreamId && !runningStream) {
          this.store.upsertLiveSchedule({ activeStreamId: null }, sched.id);
          changed = true;
        }
      }

      if (changed && !this._isDestroyed) {
        this.emit('schedules_updated', this.store.listLiveSchedules());
      }
    } finally {
      this._ticking = false;
    }
  }

  destroy() {
    this._isDestroyed = true;
    if (this._timer) {
      clearInterval(this._timer);
      this._timer = null;
    }
    this.removeAllListeners();
  }
}
