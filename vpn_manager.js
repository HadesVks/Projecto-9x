import http from 'http';

const CTL_SOCKET = '/run/p9x-vpnd/ctl.sock';
const TUN_DEV = 'tun-p9x';
const STATUS_CACHE_TTL_MS = 5000;
const IP_CHECK_COOLDOWN_MS = 15000;

function requestDaemon(method, endpoint, body = null, timeoutMs = 30000) {
  return new Promise((resolve, reject) => {
    const payload = body ? JSON.stringify(body) : null;
    const headers = { Accept: 'application/json' };
    if (payload !== null) {
      headers['Content-Type'] = 'application/json';
      headers['Content-Length'] = Buffer.byteLength(payload);
    }

    const req = http.request(
      {
        socketPath: CTL_SOCKET,
        path: endpoint,
        method,
        headers,
        timeout: timeoutMs,
      },
      (res) => {
        let raw = '';
        res.setEncoding('utf8');
        res.on('error', (err) => {
          const wrapped = new Error(`Error leyendo respuesta de p9x-vpnd: ${err.message}`);
          wrapped.statusCode = 503;
          reject(wrapped);
        });
        res.on('data', (chunk) => { raw += chunk; });
        res.on('end', () => {
          let parsed = null;
          try {
            parsed = raw ? JSON.parse(raw) : {};
          } catch {
            return reject(new Error(`Respuesta invalida de p9x-vpnd (HTTP ${res.statusCode})`));
          }
          if (res.statusCode >= 400 || !parsed.success) {
            const err = new Error(parsed.error || `Error p9x-vpnd HTTP ${res.statusCode}`);
            err.statusCode = res.statusCode >= 400 ? res.statusCode : 500;
            err.stdout = parsed.stdout || '';
            err.stderr = parsed.stderr || '';
            err.exitCode = parsed.exitCode;
            err.vpnDown = Boolean(parsed.vpnDown);
            return reject(err);
          }
          resolve(parsed);
        });
      }
    );

    req.on('timeout', () => {
      req.destroy(new Error('Timeout esperando respuesta de p9x-vpnd'));
    });
    req.on('error', (err) => {
      const wrapped = new Error(`Servicio p9x-vpnd no disponible: ${err.message}`);
      wrapped.statusCode = 503;
      reject(wrapped);
    });

    if (payload !== null) req.write(payload);
    req.end();
  });
}

export class VpnManager {
  constructor() {
    this.cachedStatus = null;
    this.lastStatusAt = 0;
    this.statusRefreshPromise = null;
    this.daemonError = null;

    this.exitIp = null;
    this.lastIpCheckAt = 0;
    this.lastIpCheckTunIp = '';
    this.ipCheckPromise = null;

    // Network bandwidth counters for tun-p9x (queried inside p9x-vpn via p9x-vpnd)
    this.accumRxBytes = 0;
    this.accumTxBytes = 0;
    this.prevRawRx = null;
    this.prevRawTx = null;
    this.prevSampleAt = 0;
    this.rxRateBps = 0;
    this.txRateBps = 0;
    this.peakRxRateBps = 0;
    this.peakTxRateBps = 0;
    this.ifacePresent = false;
    this.ifaceRxBytes = 0;
    this.ifaceTxBytes = 0;
    this.sessionStartedAt = new Date().toISOString();
    this.netRefreshPromise = null;

    // Auto-Failover Watchdog
    this._watchdogTimer = null;
    this._watchdogConfigGetter = null;
    this._watchdogTicking = false;
    this._failoverPromise = null;
    this._manualOff = false;
    this.watchdogState = {
      consecutiveFailures: 0,
      failoverCount: 0,
      lastCheckAt: null,
      lastFailoverAt: null,
      lastResult: 'idle',
      events: []
    };
  }

  _recordWatchdogEvent(level, message) {
    this.watchdogState.events.unshift({
      ts: new Date().toISOString(),
      level,
      message: String(message || '').slice(0, 220)
    });
    if (this.watchdogState.events.length > 20) {
      this.watchdogState.events.length = 20;
    }
  }

  startWatchdog(getConfigFn) {
    this._watchdogConfigGetter = typeof getConfigFn === 'function' ? getConfigFn : null;
    this.stopWatchdog();
    this._watchdogTimer = setInterval(() => {
      this._tickWatchdog().catch(() => {});
    }, 20 * 1000);
    this._watchdogTimer.unref?.();
  }

  stopWatchdog() {
    if (this._watchdogTimer) {
      clearInterval(this._watchdogTimer);
      this._watchdogTimer = null;
    }
  }

  async triggerFailover(reason = 'manual') {
    if (this._failoverPromise) return this._failoverPromise;
    this._failoverPromise = (async () => {
      const status = await this.refreshStatus(true);
      const profiles = Array.isArray(status?.profiles) ? status.profiles : [];
      const activeId = status?.activeProfileId || '';
      if (profiles.length >= 2) {
        const idx = profiles.findIndex((p) => p.id === activeId);
        const next = profiles[(idx + 1) % profiles.length];
        this._recordWatchdogEvent('warn', `Failover (${reason}): rotando VPN de ${activeId || 'ninguno'} → ${next.name || next.id}`);
        const res = await this.activateProfile(next.id);
        this.watchdogState.failoverCount += 1;
        this.watchdogState.lastFailoverAt = new Date().toISOString();
        this.watchdogState.consecutiveFailures = 0;
        this.watchdogState.lastResult = `rotated:${next.id}`;
        return { action: 'rotated', profileId: next.id, profileName: next.name || next.id, state: res };
      }
      this._recordWatchdogEvent('warn', `Failover (${reason}): reiniciando túnel OpenVPN (solo hay ${profiles.length} perfil).`);
      const res = await this.toggle('restart');
      this.watchdogState.failoverCount += 1;
      this.watchdogState.lastFailoverAt = new Date().toISOString();
      this.watchdogState.consecutiveFailures = 0;
      this.watchdogState.lastResult = 'restarted';
      return { action: 'restarted', state: res };
    })();
    try {
      return await this._failoverPromise;
    } finally {
      this._failoverPromise = null;
    }
  }

  async _tickWatchdog() {
    if (this._watchdogTicking || this._manualOff) return;
    const cfg = this._watchdogConfigGetter?.();
    if (!cfg || !cfg.enabled) return;

    const intervalMs = Math.max(20, Number(cfg.checkIntervalSec) || 45) * 1000;
    const lastCheckMs = Date.parse(this.watchdogState.lastCheckAt || 0) || 0;
    if (lastCheckMs > 0 && (Date.now() - lastCheckMs) < intervalMs) return;

    this._watchdogTicking = true;
    try {
      this.watchdogState.lastCheckAt = new Date().toISOString();
      const status = await this.refreshStatus(true);
      let healthy = Boolean(status?.tunUp);
      if (healthy) {
        const ipInfo = await this.refreshExitIp(true);
        healthy = Boolean(ipInfo && ipInfo.ip && !ipInfo.error);
      }

      if (healthy) {
        if (this.watchdogState.consecutiveFailures > 0) {
          this._recordWatchdogEvent('success', `Túnel VPN recuperado (IP: ${this.exitIp?.ip || 'OK'}).`);
        }
        this.watchdogState.consecutiveFailures = 0;
        this.watchdogState.lastResult = 'healthy';
        return;
      }

      this.watchdogState.consecutiveFailures += 1;
      this.watchdogState.lastResult = `unhealthy(${this.watchdogState.consecutiveFailures})`;
      const threshold = Math.max(1, Number(cfg.failThreshold) || 2);
      const cooldownMs = Math.max(30, Number(cfg.cooldownSec) || 120) * 1000;
      const lastFoMs = Date.parse(this.watchdogState.lastFailoverAt || 0) || 0;

      if (this.watchdogState.consecutiveFailures >= threshold && (Date.now() - lastFoMs) >= cooldownMs) {
        await this.triggerFailover('watchdog');
      }
    } catch (err) {
      this._recordWatchdogEvent('error', `Watchdog error: ${err.message}`);
    } finally {
      this._watchdogTicking = false;
    }
  }

  getWatchdogSnapshot() {
    const cfg = this._watchdogConfigGetter?.() || { enabled: false, checkIntervalSec: 45, failThreshold: 2, cooldownSec: 120 };
    return {
      config: cfg,
      manualOff: this._manualOff,
      ...this.watchdogState,
      events: this.watchdogState.events.slice(0, 12)
    };
  }

  _applyNetDevSample(dev, activeStreamKbps = 0) {
    const now = Date.now();
    if (!dev || !dev.ifacePresent) {
      this.ifacePresent = false;
      this.ifaceRxBytes = 0;
      this.ifaceTxBytes = 0;
      this.prevRawRx = null;
      this.prevRawTx = null;
      this.prevSampleAt = now;
      this.rxRateBps = 0;
      this.txRateBps = 0;
      return this.getNetworkSnapshot(activeStreamKbps);
    }

    const rxBytes = Number(dev.rxBytes) || 0;
    const txBytes = Number(dev.txBytes) || 0;
    this.ifacePresent = true;
    this.ifaceRxBytes = rxBytes;
    this.ifaceTxBytes = txBytes;

    if (this.prevRawRx === null || this.prevSampleAt <= 0) {
      this.prevRawRx = rxBytes;
      this.prevRawTx = txBytes;
      this.prevSampleAt = now;
    } else {
      const dtSec = Math.max(0.25, (now - this.prevSampleAt) / 1000);
      const deltaRx = rxBytes >= this.prevRawRx ? (rxBytes - this.prevRawRx) : rxBytes;
      const deltaTx = txBytes >= this.prevRawTx ? (txBytes - this.prevRawTx) : txBytes;

      this.accumRxBytes += deltaRx;
      this.accumTxBytes += deltaTx;

      // Avoid huge fake rate spikes if the tunnel restarted during the interval
      if (rxBytes >= this.prevRawRx && txBytes >= this.prevRawTx) {
        this.rxRateBps = Math.round(deltaRx / dtSec);
        this.txRateBps = Math.round(deltaTx / dtSec);
        if (this.rxRateBps > this.peakRxRateBps) this.peakRxRateBps = this.rxRateBps;
        if (this.txRateBps > this.peakTxRateBps) this.peakTxRateBps = this.txRateBps;
      } else {
        this.rxRateBps = 0;
        this.txRateBps = 0;
      }

      this.prevRawRx = rxBytes;
      this.prevRawTx = txBytes;
      this.prevSampleAt = now;
    }

    return this.getNetworkSnapshot(activeStreamKbps);
  }

  async refreshNetworkFromDaemon(activeStreamKbps = 0) {
    if (this.netRefreshPromise) {
      await this.netRefreshPromise;
      return this.getNetworkSnapshot(activeStreamKbps);
    }

    this.netRefreshPromise = requestDaemon('GET', '/netdev', null, 5000)
      .then((res) => this._applyNetDevSample(res, activeStreamKbps))
      .catch(() => this._applyNetDevSample(null, activeStreamKbps))
      .finally(() => {
        this.netRefreshPromise = null;
      });

    return this.netRefreshPromise;
  }

  sampleNetworkStats(activeStreamKbps = 0) {
    if (!this.netRefreshPromise) {
      this.refreshNetworkFromDaemon(activeStreamKbps).catch(() => {});
    }
    return this.getNetworkSnapshot(activeStreamKbps);
  }

  getNetworkSnapshot(activeStreamKbps = 0) {
    const rxBytes = this.accumRxBytes;
    const txBytes = this.accumTxBytes;
    return {
      iface: TUN_DEV,
      ifacePresent: this.ifacePresent,
      rxBps: this.rxRateBps,
      txBps: this.txRateBps,
      totalBps: this.rxRateBps + this.txRateBps,
      peakRxBps: this.peakRxRateBps,
      peakTxBps: this.peakTxRateBps,
      rxBytes,
      txBytes,
      totalBytes: rxBytes + txBytes,
      ifaceTotalBytes: this.ifaceRxBytes + this.ifaceTxBytes,
      activeStreamsKbps: Math.round(activeStreamKbps * 10) / 10,
      sessionStartedAt: this.sessionStartedAt,
    };
  }

  async resetTrafficStats(activeStreamKbps = 0) {
    let dev = null;
    try {
      dev = await requestDaemon('GET', '/netdev', null, 5000);
    } catch {}
    this.accumRxBytes = 0;
    this.accumTxBytes = 0;
    this.rxRateBps = 0;
    this.txRateBps = 0;
    this.peakRxRateBps = 0;
    this.peakTxRateBps = 0;
    this.ifacePresent = Boolean(dev && dev.ifacePresent);
    this.ifaceRxBytes = this.ifacePresent ? (Number(dev.rxBytes) || 0) : 0;
    this.ifaceTxBytes = this.ifacePresent ? (Number(dev.txBytes) || 0) : 0;
    this.prevRawRx = this.ifacePresent ? this.ifaceRxBytes : null;
    this.prevRawTx = this.ifacePresent ? this.ifaceTxBytes : null;
    this.prevSampleAt = Date.now();
    this.sessionStartedAt = new Date().toISOString();
    return this.getNetworkSnapshot(activeStreamKbps);
  }

  _updateStatusCache(daemonPayload) {
    const { success, netdev, ...status } = daemonPayload;
    this.cachedStatus = status;
    this.lastStatusAt = Date.now();
    this.daemonError = null;
    if (netdev) {
      this._applyNetDevSample(netdev);
    }

    if (!status.tunUp) {
      this.exitIp = {
        ip: null,
        city: null,
        region: null,
        country: null,
        org: null,
        checkedAt: new Date().toISOString(),
        error: null,
      };
      this.lastIpCheckTunIp = '';
    } else if (status.tunIp && status.tunIp !== this.lastIpCheckTunIp) {
      this.refreshExitIp(false).catch(() => {});
    }
    return status;
  }

  async refreshStatus(force = false) {
    const now = Date.now();
    if (!force && this.cachedStatus && (now - this.lastStatusAt) < STATUS_CACHE_TTL_MS) {
      return this.cachedStatus;
    }
    if (this.statusRefreshPromise) {
      return this.statusRefreshPromise;
    }

    this.statusRefreshPromise = requestDaemon('GET', '/status', null, 6000)
      .then((res) => this._updateStatusCache(res))
      .catch((err) => {
        this.daemonError = err.message;
        if (!this.cachedStatus) {
          this.cachedStatus = {
            serviceActive: false,
            serviceState: 'unknown',
            serviceSubState: 'unknown',
            tunUp: false,
            tunIp: '',
            dnsServers: [],
            hasCredentials: false,
            usernameMasked: '',
            activeProfileId: '',
            profiles: [],
          };
        }
        return this.cachedStatus;
      })
      .finally(() => {
        this.statusRefreshPromise = null;
      });

    return this.statusRefreshPromise;
  }

  async refreshExitIp(force = false) {
    const status = this.cachedStatus || (await this.refreshStatus(false));
    if (!status.tunUp) {
      this.exitIp = {
        ip: null,
        city: null,
        region: null,
        country: null,
        org: null,
        checkedAt: new Date().toISOString(),
        error: null,
      };
      this.lastIpCheckTunIp = '';
      return this.exitIp;
    }

    const now = Date.now();
    if (
      !force &&
      this.exitIp &&
      this.exitIp.ip &&
      this.lastIpCheckTunIp === status.tunIp &&
      (now - this.lastIpCheckAt) < IP_CHECK_COOLDOWN_MS
    ) {
      return this.exitIp;
    }

    if (this.ipCheckPromise) return this.ipCheckPromise;

    this.ipCheckPromise = requestDaemon('GET', '/exit-ip', null, 12000)
      .then((res) => {
        const info = {
          ip: res.ip || null,
          city: res.city || null,
          region: res.region || null,
          country: res.country || null,
          org: res.org || null,
          checkedAt: new Date().toISOString(),
          error: null,
        };
        this.exitIp = info;
        this.lastIpCheckAt = Date.now();
        this.lastIpCheckTunIp = status.tunIp || '';
        return info;
      })
      .catch((err) => {
        const info = {
          error: err.message || 'Sin salida a internet',
          checkedAt: new Date().toISOString(),
        };
        this.exitIp = info;
        this.lastIpCheckAt = Date.now();
        this.lastIpCheckTunIp = status.tunIp || '';
        return info;
      })
      .finally(() => {
        this.ipCheckPromise = null;
      });

    return this.ipCheckPromise;
  }

  async runTikTokManager(args, timeoutMs = 38000) {
    const res = await requestDaemon(
      'POST',
      '/tiktok',
      { args, timeoutMs },
      Math.max(10000, Number(timeoutMs || 38000) + 6000)
    );
    return {
      stdout: res.stdout || '',
      stderr: res.stderr || '',
      exitCode: res.exitCode ?? 0,
    };
  }

  async runTikTokWarmup(args, timeoutMs = 960000) {
    const effectiveTimeout = Math.max(960000, Number(timeoutMs || 960000));
    const res = await requestDaemon(
      'POST',
      '/warmup',
      { args, timeoutMs: effectiveTimeout },
      effectiveTimeout + 15000
    );
    return {
      stdout: res.stdout || '',
      stderr: res.stderr || '',
      exitCode: res.exitCode ?? 0,
    };
  }

  getCachedSummary() {
    // Trigger background refresh without blocking SSE tick
    if ((Date.now() - this.lastStatusAt) >= STATUS_CACHE_TTL_MS && !this.statusRefreshPromise) {
      this.refreshStatus(false).catch(() => {});
    }
    const st = this.cachedStatus || {};
    const activeProfile = Array.isArray(st.profiles)
      ? st.profiles.find((p) => p.id === st.activeProfileId) || null
      : null;

    return {
      serviceActive: Boolean(st.serviceActive),
      serviceState: st.serviceState || 'unknown',
      serviceSubState: st.serviceSubState || 'unknown',
      tunUp: Boolean(st.tunUp),
      tunIp: st.tunIp || '',
      activeProfileId: st.activeProfileId || '',
      activeProfileName: activeProfile ? (activeProfile.serverLabel || activeProfile.name) : '',
      exitIp: this.exitIp,
      daemonError: this.daemonError,
    };
  }

  async getFullState(options = {}) {
    const { forceStatus = true, checkIp = false, activeStreamKbps = 0 } = options;
    const status = await this.refreshStatus(forceStatus);
    let exitIp = this.exitIp;
    if (checkIp || (status.tunUp && (!exitIp || !exitIp.ip))) {
      exitIp = await this.refreshExitIp(checkIp);
    }
    return {
      ...status,
      exitIp,
      daemonError: this.daemonError,
      network: await this.refreshNetworkFromDaemon(activeStreamKbps),
    };
  }

  async toggle(action, activeStreamKbps = 0) {
    const valid = new Set(['on', 'off', 'restart', 'start', 'stop']);
    const normalized = String(action || '').toLowerCase();
    if (!valid.has(normalized)) {
      const err = new Error('Accion VPN invalida (usa on, off o restart)');
      err.statusCode = 400;
      throw err;
    }

    const endpoint =
      normalized === 'on' || normalized === 'start'
        ? '/start'
        : normalized === 'off' || normalized === 'stop'
          ? '/stop'
          : '/restart';

    this._manualOff = endpoint === '/stop';
    if (!this._manualOff) {
      this.watchdogState.consecutiveFailures = 0;
    }

    const res = await requestDaemon('POST', endpoint, {}, 40000);
    const status = this._updateStatusCache(res);
    let exitIp = this.exitIp;
    if (status.tunUp) {
      exitIp = await this.refreshExitIp(true);
    }
    return {
      ...status,
      exitIp,
      daemonError: this.daemonError,
      network: await this.refreshNetworkFromDaemon(activeStreamKbps),
    };
  }

  async importProfiles(files = [], activateLast = false, activeStreamKbps = 0) {
    if (!Array.isArray(files) || files.length === 0) {
      const err = new Error('Debes enviar al menos un archivo .ovpn');
      err.statusCode = 400;
      throw err;
    }
    if (files.length > 20) {
      const err = new Error('Maximo 20 perfiles .ovpn por lote');
      err.statusCode = 400;
      throw err;
    }

    const imported = [];
    for (let i = 0; i < files.length; i++) {
      const f = files[i] || {};
      const shouldActivate = activateLast && i === files.length - 1;
      const res = await requestDaemon(
        'POST',
        '/import',
        {
          name: String(f.name || `perfil-${i + 1}.ovpn`),
          content: String(f.content || ''),
          activate: shouldActivate,
        },
        40000
      );
      this._updateStatusCache(res);
      if (res.importedId) imported.push(res.importedId);
    }

    const state = await this.getFullState({
      forceStatus: true,
      checkIp: Boolean(activateLast),
      activeStreamKbps,
    });
    return { importedIds: imported, ...state };
  }

  async activateProfile(id, activeStreamKbps = 0) {
    this._manualOff = false;
    this.watchdogState.consecutiveFailures = 0;
    const res = await requestDaemon('POST', '/activate', { id: String(id || '') }, 40000);
    const status = this._updateStatusCache(res);
    let exitIp = this.exitIp;
    if (status.tunUp) {
      exitIp = await this.refreshExitIp(true);
    }
    return {
      ...status,
      exitIp,
      daemonError: this.daemonError,
      network: await this.refreshNetworkFromDaemon(activeStreamKbps),
    };
  }

  async deleteProfile(id, activeStreamKbps = 0) {
    const res = await requestDaemon('POST', '/delete', { id: String(id || '') }, 15000);
    const status = this._updateStatusCache(res);
    return {
      ...status,
      exitIp: this.exitIp,
      daemonError: this.daemonError,
      network: await this.refreshNetworkFromDaemon(activeStreamKbps),
    };
  }

  async setCredentials(username, password, activeStreamKbps = 0) {
    const res = await requestDaemon(
      'POST',
      '/credentials',
      { username: String(username || ''), password: String(password || '') },
      40000
    );
    const status = this._updateStatusCache(res);
    let exitIp = this.exitIp;
    if (status.tunUp) {
      exitIp = await this.refreshExitIp(true);
    }
    return {
      ...status,
      exitIp,
      daemonError: this.daemonError,
      network: await this.refreshNetworkFromDaemon(activeStreamKbps),
    };
  }

  async getLogs() {
    return requestDaemon('GET', '/logs', null, 8000);
  }
}
