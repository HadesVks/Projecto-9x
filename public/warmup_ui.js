(function initProjecto9xWarmupUI() {
  const INTENSITY_DEFAULTS = {
    revive: { sessionsPerDay: 3, durationSec: 420 },
    normal: { sessionsPerDay: 2, durationSec: 300 },
    light: { sessionsPerDay: 2, durationSec: 210 }
  };

  let deps = {
    apiJson: null,
    notify: null,
    onStateUpdated: null
  };

  let snapshot = null;
  let loaded = false;
  let loading = false;
  let bound = false;
  let runningAccountId = null;

  const el = (id) => document.getElementById(id);

  function esc(v) {
    return String(v ?? '')
      .replace(/&/g, '&amp;')
      .replace(/</g, '&lt;')
      .replace(/>/g, '&gt;')
      .replace(/"/g, '&quot;')
      .replace(/'/g, '&#39;');
  }

  function fmtHour(h) {
    const n = Math.max(0, Math.min(23, Number(h) || 0));
    return `${String(n).padStart(2, '0')}:00`;
  }

  function fmtTimeShort(iso) {
    if (!iso) return '—';
    const d = new Date(iso);
    if (Number.isNaN(d.getTime())) return '—';
    const now = new Date();
    const sameDay =
      d.getFullYear() === now.getFullYear() &&
      d.getMonth() === now.getMonth() &&
      d.getDate() === now.getDate();
    const hhmm = d.toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' });
    if (sameDay) return `Hoy ${hhmm}`;
    const tomorrow = new Date(now);
    tomorrow.setDate(tomorrow.getDate() + 1);
    const isTomorrow =
      d.getFullYear() === tomorrow.getFullYear() &&
      d.getMonth() === tomorrow.getMonth() &&
      d.getDate() === tomorrow.getDate();
    if (isTomorrow) return `Mañana ${hhmm}`;
    return d.toLocaleString([], { day: '2-digit', month: '2-digit', hour: '2-digit', minute: '2-digit' });
  }

  function fmtLogTime(iso) {
    if (!iso) return '--:--:--';
    const d = new Date(iso);
    if (Number.isNaN(d.getTime())) return '--:--:--';
    return d.toLocaleTimeString([], { hour: '2-digit', minute: '2-digit', second: '2-digit' });
  }

  function reasonLabel(reason) {
    if (reason === 'needs_manual_review') return 'Pausa automática (revisión manual)';
    if (reason === 'captcha_required') return 'CAPTCHA (backoff)';
    if (reason === 'auth_expired') return 'Cookies expiradas (24h)';
    if (reason === 'error_backoff') return 'Backoff error (1h)';
    return reason || 'Cooldown';
  }

  function fmtRemaining(iso, nowMs = Date.now()) {
    if (!iso) return '';
    const untilMs = Date.parse(iso);
    if (!Number.isFinite(untilMs) || untilMs <= nowMs) return '';
    const diffMin = Math.ceil((untilMs - nowMs) / 60000);
    if (diffMin < 60) return `${diffMin}m`;
    const hours = Math.floor(diffMin / 60);
    const mins = diffMin % 60;
    return mins > 0 ? `${hours}h ${mins}m` : `${hours}h`;
  }

  function isCooldownActive(acc, nowMs = Date.now()) {
    const untilMs = acc?.cooldownUntil ? Date.parse(acc.cooldownUntil) : Number.NaN;
    if (Number.isFinite(untilMs)) {
      return untilMs > nowMs;
    }
    return Boolean(acc?.inCooldown);
  }

  function isCaptchaCooldownActive(acc, nowMs = Date.now()) {
    if (acc?.cooldownReason !== 'captcha_required') return false;
    return isCooldownActive(acc, nowMs);
  }

  function updateSidebarBadge() {
    const badge = el('warmupCount');
    if (!badge) return;
    const accs = Array.isArray(snapshot?.accounts) ? snapshot.accounts : [];
    const activeCount = snapshot?.enabled
      ? accs.filter((a) => a.enabled && !a.inCooldown).length
      : 0;
    badge.textContent = String(activeCount);
    badge.classList.toggle('badge-live', Boolean(snapshot?.activeSession));
  }

  function renderGlobalBar() {
    const toggle = el('warmupGlobalToggle');
    const toggleLabel = el('warmupGlobalLabel');
    const startInput = el('warmupHoursStart');
    const endInput = el('warmupHoursEnd');
    const hoursPill = el('warmupHoursPill');
    const sessionPill = el('warmupActiveSessionPill');
    const summaryMeta = el('warmupGlobalMeta');

    if (!snapshot) return;

    const enabled = Boolean(snapshot.enabled);
    if (toggle) toggle.checked = enabled;
    if (toggleLabel) {
      toggleLabel.textContent = enabled ? 'Warm-Up Global Activo' : 'Warm-Up Global Pausado';
    }

    if (startInput && document.activeElement !== startInput) {
      startInput.value = String(snapshot.activeHoursStart ?? 8);
    }
    if (endInput && document.activeElement !== endInput) {
      endInput.value = String(snapshot.activeHoursEnd ?? 23);
    }
    if (hoursPill) {
      const range = `${fmtHour(snapshot.activeHoursStart)}–${fmtHour(snapshot.activeHoursEnd)}`;
      hoursPill.textContent = snapshot.withinActiveHours ? `Horario ${range} · En ventana` : `Horario ${range} · Fuera de ventana`;
      hoursPill.className = `wu-pill ${snapshot.withinActiveHours ? 'wu-pill-ok' : 'wu-pill-muted'}`;
    }

    if (sessionPill) {
      const act = snapshot.activeSession;
      if (act) {
        const mode = act.dryRun ? 'Dry-Run' : (act.useVpn ? 'VPN' : 'Directo');
        sessionPill.textContent = `▶ Ejecutando @${act.handle} (${mode})`;
        sessionPill.className = 'wu-pill wu-pill-running';
      } else if (snapshot.growthBusy) {
        sessionPill.textContent = `⏸ Growth ocupado (${snapshot.growthBusyReason || 'proceso'})`;
        sessionPill.className = 'wu-pill wu-pill-warn';
      } else {
        sessionPill.textContent = 'Sin sesión en curso';
        sessionPill.className = 'wu-pill wu-pill-muted';
      }
    }

    if (summaryMeta) {
      const accs = Array.isArray(snapshot.accounts) ? snapshot.accounts : [];
      const activeAccs = accs.filter((a) => a.enabled).length;
      const inCd = accs.filter((a) => a.inCooldown).length;
      const sessionsToday = accs.reduce((sum, a) => sum + (Number(a.sessionsToday) || 0), 0);
      summaryMeta.textContent = `${accs.length} cuenta${accs.length === 1 ? '' : 's'} TikTok · ${activeAccs} activa${activeAccs === 1 ? '' : 's'} · ${sessionsToday} sesiones hoy${inCd > 0 ? ` · ${inCd} en cooldown` : ''}`;
    }
  }

  function getAccountStatusInfo(acc) {
    const isRunning =
      (snapshot?.activeSession && snapshot.activeSession.accountId === acc.accountId) ||
      runningAccountId === acc.accountId;

    if (isRunning) {
      return { label: 'En ejecución', cls: 'wu-status-running' };
    }
    if (acc.lastStatus === 'needs_manual_review' || acc.cooldownReason === 'needs_manual_review') {
      return { label: 'Revisión manual', cls: 'wu-status-cooldown' };
    }
    if (acc.inCooldown) {
      return { label: reasonLabel(acc.cooldownReason), cls: 'wu-status-cooldown' };
    }
    if (acc.isStreamingLive) {
      return { label: 'En Vivo', cls: 'wu-status-live' };
    }
    if (snapshot?.enabled && acc.enabled) {
      return { label: 'Activo', cls: 'wu-status-active' };
    }
    return { label: 'Pausado', cls: 'wu-status-paused' };
  }

  function renderAccounts() {
    const grid = el('warmupAccountsGrid');
    if (!grid) return;

    const accs = Array.isArray(snapshot?.accounts) ? snapshot.accounts : [];
    if (accs.length === 0) {
      grid.innerHTML = '<div class="empty-state-box">No se detectaron cuentas TikTok con cookies válidas. Agrega o renueva cookies en "Mis Cuentas".</div>';
      return;
    }

    const busyGlobal = Boolean(snapshot?.activeSession || runningAccountId);
    const nowMs = Date.now();

    grid.innerHTML = accs.map((acc) => {
      const status = getAccountStatusInfo(acc);
      const isRunning = status.cls === 'wu-status-running';
      const hasCooldown = Boolean(acc.inCooldown || acc.cooldownUntil);
      const needsManualReview =
        acc.lastStatus === 'needs_manual_review' || acc.cooldownReason === 'needs_manual_review';
      const cooldownActive = hasCooldown && isCooldownActive(acc, nowMs);
      const captchaLockActive = isCaptchaCooldownActive(acc, nowMs);
      const remainingTxt = captchaLockActive ? fmtRemaining(acc.cooldownUntil, nowMs) : '';
      const vpnCls = acc.useVpn ? 'wu-vpn-on' : 'wu-vpn-off';
      const vpnTxt = acc.useVpn ? 'VPN' : 'Directo';
      const lastRouteRun = snapshot?.lastRouteRunAt?.[acc.useVpn ? 'vpn' : 'direct'];
      const followersTxt = Number.isFinite(Number(acc.followersCount))
        ? `${Number(acc.followersCount).toLocaleString()} seg.`
        : '';
      const nextTxt = acc.enabled && snapshot?.enabled
        ? fmtTimeShort(acc.nextRunAt)
        : 'Pausado';
      const lastTxt = acc.lastRunAt
        ? `${fmtTimeShort(acc.lastRunAt)}${acc.lastDurationSec ? ` (${acc.lastDurationSec}s)` : ''}`
        : 'Sin sesiones aún';
      const cooldownInfo = needsManualReview
        ? '<div class="wu-cooldown-alert">⚠ Pausa automática tras múltiples CAPTCHAs · revisa cookies/IP y desbloquea manualmente.</div>'
        : (hasCooldown
          ? `<div class="wu-cooldown-alert">⚠ ${esc(reasonLabel(acc.cooldownReason))} · ${cooldownActive ? `hasta ${esc(fmtTimeShort(acc.cooldownUntil))}` : `vencido (${esc(fmtTimeShort(acc.cooldownUntil))})`}</div>`
          : '');
      const lastErrorText = typeof acc.lastError === 'string' ? acc.lastError.trim() : '';
      const errInfo = lastErrorText
        ? `<div class="wu-error-line" role="status" title="${esc(lastErrorText)}"><span class="wu-error-label">Último error:</span> ${esc(lastErrorText)}</div>`
        : '';

      const metrics = acc.lastRunMetrics;
      const metricCode = metrics && typeof metrics.code === 'string' ? metrics.code.trim() : '';
      const intensity = acc.intensity || 'light';
      const sessionsToday = Number(acc.sessionsToday) || 0;
      const sessionsPerDay = Number(acc.sessionsPerDay) || 2;
      const durationSec = Number(acc.durationSec) || 210;
      const lockId = `wu-cd-lock-${String(acc.accountId || '').replace(/[^a-zA-Z0-9_-]/g, '_')}`;
      const lockMsg = remainingTxt
        ? `Bloqueado por CAPTCHA · disponible en ${remainingTxt} (hasta ${fmtTimeShort(acc.cooldownUntil)})`
        : 'Bloqueado por CAPTCHA hasta que venza el cooldown';
      const resetCooldownControl = needsManualReview
        ? '<button type="button" class="btn btn-sm btn-danger-sm" data-wu-action="force-reset-cooldown">↺ Desbloquear tras revisión</button>'
        : (hasCooldown
          ? (captchaLockActive
            ? `<button type="button" class="btn btn-sm btn-danger-sm" data-wu-action="reset-cooldown" disabled aria-disabled="true" aria-describedby="${esc(lockId)}" title="${esc(lockMsg)}">↺ Quitar Cooldown</button><button type="button" class="btn btn-sm btn-neutral-sm" data-wu-action="force-reset-cooldown" title="Forzar desbloqueo tras revisar cookies o IP">Desbloquear tras revisión</button><span class="wu-cooldown-lock-hint" id="${esc(lockId)}">${esc(lockMsg)}</span>`
            : '<button type="button" class="btn btn-sm btn-danger-sm" data-wu-action="reset-cooldown">↺ Quitar Cooldown</button>')
          : '');

      return `
        <article class="wu-account-card ${isRunning ? 'is-running' : ''} ${hasCooldown ? 'is-cooldown' : ''}" data-account-id="${esc(acc.accountId)}">
          <div class="wu-card-head">
            <div class="wu-card-ident">
              <div class="wu-handle-row">
                <strong class="wu-handle">@${esc(acc.handle)}</strong>
                ${followersTxt ? `<span class="wu-followers">${esc(followersTxt)}</span>` : ''}
              </div>
              <div class="wu-submeta">
                <span>Próx: <strong>${esc(nextTxt)}</strong></span>
                <span>·</span>
                <span>Últ: ${esc(lastTxt)}</span>
              </div>
            </div>
            <div class="wu-card-badges">
              <span class="wu-badge ${status.cls}">${esc(status.label)}</span>
              <span class="wu-badge ${vpnCls}">${esc(vpnTxt)}</span>
            </div>
          </div>

          ${lastRouteRun ? `<p class="hint">Última sesión por esta ruta: ${esc(fmtTimeShort(lastRouteRun))}</p>` : ''}
          ${metrics ? `<dl class="wu-run-summary">
            <div><dt>Ruta solicitada</dt><dd>${esc(metrics.requestedRoute)}</dd></div>
            <div><dt>Ruta verificada</dt><dd>${metrics.effectiveRoute === 'vpn' ? 'VPN' : metrics.effectiveRoute === 'direct' ? 'Directa' : 'Sin verificar'}</dd></div>
            <div><dt>Acciones</dt><dd>${esc(metrics.found)} encontradas · ${esc(metrics.attempted)} intentos · ${esc(metrics.confirmed)} confirmadas</dd></div>
            <div><dt>Duración</dt><dd>${esc(metrics.durationSec)} s</dd></div>
            ${metricCode ? `<div><dt>Código</dt><dd class="wu-metric-code">${esc(metricCode)}</dd></div>` : ''}
          </dl>` : ''}
          ${cooldownInfo}
          ${errInfo}

          <div class="wu-metrics-row" aria-label="Métricas de hoy">
            <div class="wu-metric"><span>Sesiones</span><strong>${sessionsToday}/${sessionsPerDay}</strong></div>
            <div class="wu-metric"><span>Videos</span><strong>${Number(acc.videosWatched) || 0}</strong></div>
            <div class="wu-metric"><span>Likes</span><strong>${Number(acc.likesGiven) || 0}</strong></div>
            <div class="wu-metric"><span>Favs</span><strong>${Number(acc.bookmarksGiven) || 0}</strong></div>
            <div class="wu-metric"><span>Coment.</span><strong>${Number(acc.commentsPosted) || 0}</strong></div>
            <div class="wu-metric"><span>Búsq.</span><strong>${Number(acc.searchesDone) || 0}</strong></div>
            <div class="wu-metric"><span>Follows</span><strong>${Number(acc.followsGiven) || 0}</strong></div>
          </div>

          <div class="wu-controls-grid">
            <label class="wu-switch-field">
              <input type="checkbox" class="wu-in-enabled" ${acc.enabled ? 'checked' : ''} />
              <span>Activa</span>
            </label>

            <label class="wu-switch-field">
              <input type="checkbox" class="wu-in-vpn" ${acc.useVpn ? 'checked' : ''} />
              <span>Usar VPN</span>
            </label>

            <label class="wu-input-field">
              <span>Intensidad</span>
              <select class="wu-in-intensity">
                <option value="revive" ${intensity === 'revive' ? 'selected' : ''}>Revive (420s)</option>
                <option value="normal" ${intensity === 'normal' ? 'selected' : ''}>Normal (300s)</option>
                <option value="light" ${intensity === 'light' ? 'selected' : ''}>Light (210s)</option>
              </select>
            </label>

            <label class="wu-input-field">
              <span>Sesiones/día</span>
              <input type="number" class="wu-in-sessions" min="1" max="8" step="1" value="${sessionsPerDay}" />
            </label>

            <label class="wu-input-field">
              <span>Duración (s)</span>
              <input type="number" class="wu-in-duration" min="15" max="1200" step="15" value="${durationSec}" />
            </label>
          </div>

          <div class="wu-card-actions">
            <button type="button" class="btn btn-sm btn-accent-sm" data-wu-action="save">Guardar ajustes de esta cuenta</button>
            <button type="button" class="btn btn-sm btn-primary" data-wu-action="run" ${busyGlobal || needsManualReview ? 'disabled' : ''}>${isRunning ? 'Ejecutando...' : '▶ Ejecutar ahora'}</button>
            <button type="button" class="btn btn-sm btn-neutral-sm" data-wu-action="dry-run" ${busyGlobal || needsManualReview ? 'disabled' : ''}>Simular sesión</button>
            ${resetCooldownControl}
          </div>
        </article>
      `;
    }).join('');
    window.Projecto9xMotion?.animateListOnce?.('warmup-accounts', '#warmupAccountsGrid .wu-account-card');
  }

  function renderLogs() {
    const list = el('warmupLogsList');
    if (!list) return;
    const logs = Array.isArray(snapshot?.logs) ? snapshot.logs.slice(0, 15) : [];
    if (logs.length === 0) {
      list.innerHTML = '<div class="wu-log-empty">Sin actividad registrada todavía.</div>';
      return;
    }

    list.innerHTML = logs.map((entry) => {
      const lvl = String(entry.level || 'info').toLowerCase();
      const lvlCls =
        lvl === 'ok' || lvl === 'success' ? 'wu-lvl-ok'
          : (lvl === 'warn' || lvl === 'warning' ? 'wu-lvl-warn'
            : (lvl === 'error' ? 'wu-lvl-error' : 'wu-lvl-info'));
      const handle = entry.handle ? `@${entry.handle}` : 'global';
      return `
        <div class="wu-log-row">
          <span class="wu-log-ts">${esc(fmtLogTime(entry.ts))}</span>
          <span class="wu-log-lvl ${lvlCls}">${esc(lvl.toUpperCase())}</span>
          <span class="wu-log-handle">${esc(handle)}</span>
          <span class="wu-log-msg">${esc(entry.message || '')}</span>
        </div>
      `;
    }).join('');
  }

  function renderAll() {
    updateSidebarBadge();
    renderGlobalBar();
    renderAccounts();
    renderLogs();
  }

  function applySnapshot(data) {
    if (!data || typeof data !== 'object') return;
    snapshot = data;
    loaded = true;
    if (!snapshot.activeSession) {
      runningAccountId = null;
    }
    renderAll();
    deps.onStateUpdated?.(snapshot);
  }

  function applyActivityLog(entry) {
    if (!entry || typeof entry !== 'object') return;
    if (!snapshot) {
      snapshot = { enabled: true, accounts: [], logs: [entry] };
    } else {
      const prev = Array.isArray(snapshot.logs) ? snapshot.logs : [];
      if (!prev.some((l) => l.id && l.id === entry.id)) {
        snapshot.logs = [entry, ...prev].slice(0, 50);
      }
    }
    renderLogs();
  }

  async function refresh(silent = false) {
    if (!deps.apiJson || loading) return;
    loading = true;
    const btn = el('warmupRefreshBtn');
    const feedback = el('warmupStatusFeedback');
    if (feedback) feedback.textContent = 'Consultando el estado de Warmup…';
    if (btn) btn.disabled = true;
    try {
      const data = await deps.apiJson('/api/warmup/status');
      applySnapshot(data);
      if (feedback) feedback.textContent = '';
    } catch (err) {
      if (feedback) feedback.textContent = `No se pudo actualizar el estado. ${err.message}`;
      if (!silent) {
        deps.notify?.(`Error cargando Warm-Up: ${err.message}`, true);
      }
    } finally {
      loading = false;
      if (btn) btn.disabled = false;
    }
  }

  async function saveGlobalConfig(payload, successMsg) {
    if (!deps.apiJson) return;
    try {
      const data = await deps.apiJson('/api/warmup/config', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify(payload)
      });
      applySnapshot(data);
      if (successMsg) deps.notify?.(successMsg);
    } catch (err) {
      deps.notify?.(`Error guardando Warm-Up: ${err.message}`, true);
      renderGlobalBar();
    }
  }

  async function handleCardClick(e) {
    const btn = e.target.closest('button[data-wu-action]');
    if (!btn || !deps.apiJson) return;
    const card = btn.closest('.wu-account-card[data-account-id]');
    if (!card) return;
    const accountId = card.dataset.accountId;
    const action = btn.dataset.wuAction;

    if (action === 'save') {
      const enabled = Boolean(card.querySelector('.wu-in-enabled')?.checked);
      const useVpn = Boolean(card.querySelector('.wu-in-vpn')?.checked);
      const intensity = card.querySelector('.wu-in-intensity')?.value || 'light';
      const sessionsPerDay = Number(card.querySelector('.wu-in-sessions')?.value) || 2;
      const durationSec = Number(card.querySelector('.wu-in-duration')?.value) || 210;

      btn.disabled = true;
      try {
        const data = await deps.apiJson('/api/warmup/config', {
          method: 'POST',
          headers: { 'Content-Type': 'application/json' },
          body: JSON.stringify({
            accountId,
            enabled,
            useVpn,
            intensity,
            sessionsPerDay,
            durationSec
          })
        });
        applySnapshot(data);
        deps.notify?.('Configuración de Warm-Up guardada.');
      } catch (err) {
        deps.notify?.(`Error guardando cuenta: ${err.message}`, true);
      } finally {
        btn.disabled = false;
      }
      return;
    }

    if (action === 'run' || action === 'dry-run') {
      const dryRun = action === 'dry-run';
      runningAccountId = accountId;
      renderAccounts();
      deps.notify?.(dryRun ? 'Iniciando Dry-Run de Warm-Up...' : 'Iniciando sesión de Warm-Up ahora...');
      try {
        const data = await deps.apiJson(`/api/warmup/run/${encodeURIComponent(accountId)}`, {
          method: 'POST',
          headers: { 'Content-Type': 'application/json' },
          body: JSON.stringify({ dryRun })
        });
        runningAccountId = null;
        if (data.status) {
          applySnapshot(data.status);
        } else {
          await refresh(true);
        }
        deps.notify?.(
          data.ok
            ? `Warm-Up ${dryRun ? '(Dry-Run) ' : ''}completado para @${data.handle || accountId}.`
            : `Warm-Up finalizó con aviso para @${data.handle || accountId}.`,
          !data.ok
        );
      } catch (err) {
        runningAccountId = null;
        if (err.data?.status) applySnapshot(err.data.status);
        else renderAccounts();
        const detail = err.data?.result?.error || err.message;
        deps.notify?.(`Error ejecutando Warm-Up: ${detail}`, true);
      }
      return;
    }

    if (action === 'reset-cooldown' || action === 'force-reset-cooldown') {
      if (btn.disabled || btn.getAttribute('aria-disabled') === 'true') return;
      const force = action === 'force-reset-cooldown';
      btn.disabled = true;
      try {
        const opts = force
          ? {
              method: 'POST',
              headers: { 'Content-Type': 'application/json' },
              body: JSON.stringify({ force: true })
            }
          : { method: 'POST' };
        const data = await deps.apiJson(`/api/warmup/reset-cooldown/${encodeURIComponent(accountId)}`, opts);
        applySnapshot(data);
        deps.notify?.(force ? 'Cuenta desbloqueada tras revisión.' : 'Cooldown eliminado.');
      } catch (err) {
        deps.notify?.(`Error quitando cooldown: ${err.message}`, true);
      } finally {
        btn.disabled = false;
      }
    }
  }

  function handleCardChange(e) {
    const sel = e.target.closest('.wu-in-intensity');
    if (!sel) return;
    const card = sel.closest('.wu-account-card');
    const preset = INTENSITY_DEFAULTS[sel.value];
    if (!card || !preset) return;
    const sessInput = card.querySelector('.wu-in-sessions');
    const durInput = card.querySelector('.wu-in-duration');
    if (sessInput) sessInput.value = String(preset.sessionsPerDay);
    if (durInput) durInput.value = String(preset.durationSec);
  }

  function bindEvents() {
    if (bound) return;
    bound = true;

    el('warmupGlobalToggle')?.addEventListener('change', (e) => {
      const enabled = Boolean(e.target.checked);
      saveGlobalConfig(
        { enabled },
        enabled ? 'Warm-Up Global activado.' : 'Warm-Up Global pausado.'
      );
    });

    el('warmupSaveHoursBtn')?.addEventListener('click', () => {
      const activeHoursStart = Number(el('warmupHoursStart')?.value);
      const activeHoursEnd = Number(el('warmupHoursEnd')?.value);
      saveGlobalConfig(
        { activeHoursStart, activeHoursEnd },
        `Horario Warm-Up actualizado (${fmtHour(activeHoursStart)}–${fmtHour(activeHoursEnd)}).`
      );
    });

    el('warmupRefreshBtn')?.addEventListener('click', () => {
      refresh(false);
    });

    el('warmupAccountsGrid')?.addEventListener('click', handleCardClick);
    el('warmupAccountsGrid')?.addEventListener('change', handleCardChange);
  }

  window.Projecto9xWarmup = {
    init(injectedDeps) {
      deps = { ...deps, ...(injectedDeps || {}) };
      bindEvents();
    },
    ensureLoaded() {
      if (!loaded) refresh(true);
    },
    refresh,
    applySnapshot,
    applyActivityLog,
    getSnapshot() {
      return snapshot;
    }
  };
})();
