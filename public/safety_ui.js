(function initProjecto9xSafetyUI() {
  function esc(v) {
    return String(v ?? '')
      .replace(/&/g, '&amp;')
      .replace(/</g, '&lt;')
      .replace(/>/g, '&gt;')
      .replace(/"/g, '&quot;')
      .replace(/'/g, '&#39;');
  }

  function el(id) {
    return document.getElementById(id);
  }

  function fmtEpoch(sec) {
    const n = Number(sec);
    if (!Number.isFinite(n) || n <= 0) return '';
    const d = new Date(n * 1000);
    if (Number.isNaN(d.getTime())) return '';
    return d.toLocaleString([], {
      day: '2-digit',
      month: '2-digit',
      hour: '2-digit',
      minute: '2-digit'
    });
  }

  function fmtIsoTime(iso) {
    if (!iso) return 'Sin revisar';
    const d = new Date(iso);
    if (Number.isNaN(d.getTime())) return 'Sin revisar';
    return d.toLocaleTimeString([], { hour: '2-digit', minute: '2-digit', second: '2-digit' });
  }

  function scoreClass(score, available) {
    if (!available || score === null || score === undefined) return 'score-muted';
    const n = Number(score);
    if (n >= 90) return 'score-good';
    if (n >= 75) return 'score-warn';
    return 'score-danger';
  }

  function safeExternalUrl(url) {
    const raw = String(url || '').trim();
    return /^https:\/\/([a-z0-9-]+\.)*(tiktok\.com|tiktokv\.com)\//i.test(raw) ? raw : '';
  }

  let deps = {
    apiJson: null,
    notify: null,
    openAccountsTab: null
  };

  let snapshot = null;
  let checkingAll = false;
  let bound = false;

  function renderGlobalAlertBanner() {
    const banner = el('safetyGlobalAlertBanner');
    if (!banner) return;
    const accs = Array.isArray(snapshot?.accounts) ? snapshot.accounts : [];
    const withActive = accs.filter((a) => (Number(a.activeCount) || 0) > 0 || a.status === 'active_violation');
    if (withActive.length === 0) {
      banner.style.display = 'none';
      banner.innerHTML = '';
      return;
    }

    const firstAcc = withActive[0];
    const firstV = (firstAcc.activeViolations || [])[0] || null;
    const label = firstAcc.username ? `@${firstAcc.username}` : firstAcc.name;
    const scoreTxt = firstAcc.scoreAvailable ? `Score ${firstAcc.score}/${firstAcc.scoreMax || 100}` : 'Score N/D';
    const untilTxt = firstV?.is_permanent
      ? 'Permanente'
      : (firstV?.end_time ? `Hasta ${fmtEpoch(firstV.end_time)}` : '');
    const detailHref = safeExternalUrl(firstV?.detail_url);

    banner.style.display = 'flex';
    banner.innerHTML = `
      <div class="safety-banner-left">
        <span class="safety-pulse-dot" aria-hidden="true"></span>
        <div>
          <strong>🚨 INFRACCIÓN ACTIVA EN ${esc(label)} (${snapshot.totalActiveViolations} activa${snapshot.totalActiveViolations > 1 ? 's' : ''}) · ${esc(scoreTxt)}</strong>
          <div class="safety-banner-sub">
            ${esc(firstV?.title || 'Restricción LIVE detectada')} — ${esc(firstV?.reason || 'Revisa el panel de infracciones')}${untilTxt ? ` • ${esc(untilTxt)}` : ''}
          </div>
        </div>
      </div>
      <div class="safety-banner-actions">
        ${detailHref ? `<a class="btn btn-sm btn-neutral-sm" href="${esc(detailHref)}" target="_blank" rel="noopener">Abrir en TikTok</a>` : ''}
        <button type="button" class="btn btn-sm btn-danger-sm" id="safetyBannerJumpBtn">Ver Infracciones</button>
      </div>
    `;
    el('safetyBannerJumpBtn')?.addEventListener('click', () => {
      deps.openAccountsTab?.();
      setTimeout(() => el('safetyDetectorCard')?.scrollIntoView({ behavior: 'smooth', block: 'start' }), 120);
    });
  }

  function renderCommandCenterCard() {
    const valEl = el('ccSafetyScore');
    const subEl = el('ccSafetySub');
    const cardEl = el('ccSafetyCard');
    if (!valEl || !subEl) return;

    if (!snapshot || !snapshot.totalAccounts) {
      valEl.textContent = 'Sin cuentas';
      valEl.className = 'cc-val';
      subEl.textContent = 'Agrega cookies TikTok';
      cardEl?.classList.remove('cc-card-danger', 'cc-card-warn');
      return;
    }

    const active = Number(snapshot.totalActiveViolations) || 0;
    const hist = Number(snapshot.totalHistoryViolations) || 0;
    const score = snapshot.primaryScore;
    const hasScore = score !== null && score !== undefined && Number.isFinite(Number(score));

    cardEl?.classList.remove('cc-card-danger', 'cc-card-warn');
    if (active > 0) {
      valEl.textContent = `🚨 ${active} ACTIVA${active > 1 ? 'S' : ''}`;
      valEl.className = 'cc-val score-danger';
      subEl.textContent = `${hasScore ? `Score ${score}/100 • ` : ''}${hist} en historial`;
      cardEl?.classList.add('cc-card-danger');
    } else if (hasScore) {
      valEl.textContent = `${score}/100`;
      valEl.className = `cc-val ${scoreClass(score, true)}`;
      subEl.textContent = `0 activas • ${hist} en historial`;
      if (score < 80) cardEl?.classList.add('cc-card-warn');
    } else {
      valEl.textContent = 'Revisar';
      valEl.className = 'cc-val';
      subEl.textContent = `${snapshot.totalAccounts} canal(es) TikTok`;
    }
  }

  function renderRobloxMiniBadge() {
    const badge = el('rbxSafetyMiniBadge');
    if (!badge) return;
    if (!snapshot || !snapshot.totalAccounts) {
      badge.style.display = 'none';
      return;
    }
    const active = Number(snapshot.totalActiveViolations) || 0;
    const hist = Number(snapshot.totalHistoryViolations) || 0;
    const score = snapshot.primaryScore;
    const hasScore = score !== null && score !== undefined && Number.isFinite(Number(score));

    badge.style.display = 'inline-flex';
    if (active > 0) {
      badge.className = 'safety-mini-pill safety-mini-danger';
      badge.textContent = `🚨 ${active} infracción activa · Score ${hasScore ? `${score}/100` : 'N/D'}`;
    } else if (hasScore) {
      badge.className = `safety-mini-pill ${score >= 90 ? 'safety-mini-ok' : (score >= 75 ? 'safety-mini-warn' : 'safety-mini-danger')}`;
      badge.textContent = `🛡️ Score ${score}/100 · 0 activas (${hist} hist.)`;
    } else {
      badge.className = 'safety-mini-pill safety-mini-muted';
      badge.textContent = '🛡️ Score: sin revisar';
    }
  }

  function renderViolationRow(v, isActive) {
    const startTxt = fmtEpoch(v.start_time);
    const endTxt = v.is_permanent ? 'Permanente' : fmtEpoch(v.end_time);
    const detailHref = safeExternalUrl(v.detail_url);
    return `
      <div class="safety-v-item ${isActive ? 'is-active' : ''}">
        <div class="safety-v-head">
          <strong>${isActive ? '🚨 ' : '⚠️ '}${esc(v.title || 'Infracción LIVE')}</strong>
          <span class="safety-v-time">${esc(startTxt || endTxt || '')}</span>
        </div>
        <div class="safety-v-reason">${esc(v.reason || 'Sin detalle')}</div>
        <div class="safety-v-meta">
          ${v.room_title ? `<span>LIVE: <strong>${esc(v.room_title)}</strong></span>` : ''}
          ${endTxt ? `<span>Fin: <strong>${esc(endTxt)}</strong></span>` : ''}
          ${v.perception_code ? `<code>${esc(v.perception_code)}</code>` : ''}
          ${detailHref ? `<a href="${esc(detailHref)}" target="_blank" rel="noopener">Ver en TikTok ↗</a>` : ''}
        </div>
      </div>
    `;
  }

  function renderDetectorPanel() {
    const container = el('safetyAccountsList');
    const summaryPill = el('safetySummaryPill');
    const checkAllBtn = el('safetyCheckAllBtn');
    if (!container) return;

    if (checkAllBtn) {
      checkAllBtn.disabled = checkingAll;
      checkAllBtn.textContent = checkingAll ? 'Revisando...' : '🔄 Revisar Ahora';
    }

    const accs = Array.isArray(snapshot?.accounts) ? snapshot.accounts : [];
    if (summaryPill) {
      const act = Number(snapshot?.totalActiveViolations) || 0;
      const hist = Number(snapshot?.totalHistoryViolations) || 0;
      summaryPill.textContent = act > 0
        ? `🚨 ${act} activa(s) • ${hist} historial`
        : `✅ 0 activas • ${hist} historial`;
      summaryPill.className = `tag ${act > 0 ? 'tag-danger' : 'tag-accent'}`;
    }

    if (accs.length === 0) {
      container.innerHTML = '<div class="hint">Agrega al menos una cuenta de TikTok con Cookies para monitorear infracciones y Standing Score.</div>';
      return;
    }

    container.innerHTML = accs.map((a) => {
      const label = a.username ? `@${a.username}` : a.name;
      const scoreVal = a.scoreAvailable && Number.isFinite(Number(a.score)) ? Number(a.score) : null;
      const maxVal = Number(a.scoreMax) || 100;
      const pct = scoreVal !== null ? Math.max(0, Math.min(100, Math.round((scoreVal / maxVal) * 100))) : 0;
      const scCls = scoreClass(scoreVal, a.scoreAvailable);
      const actCount = Number(a.activeCount) || 0;
      const histCount = Number(a.historyCount) || 0;
      const activeList = Array.isArray(a.activeViolations) ? a.activeViolations : [];
      const historyList = Array.isArray(a.historyViolations) ? a.historyViolations : [];
      const txList = Array.isArray(a.scoreTransactions) ? a.scoreTransactions : [];
      const revoked = Array.isArray(a.revokedPermissions) ? a.revokedPermissions : [];

      const activeHtml = activeList.length > 0
        ? `<div class="safety-v-list">${activeList.map((v) => renderViolationRow(v, true)).join('')}</div>`
        : (actCount > 0
          ? `<div class="safety-active-warn">🚨 TikTok reporta ${actCount} restricción(es) activa(s). Pulsa "Revisar" para refrescar detalle.</div>`
          : `<div class="safety-clean-pill">✅ Sin infracciones activas en este canal</div>`);

      const txHtml = txList.length > 0
        ? `
          <div class="safety-tx-strip">
            <span class="safety-sub-title">Movimientos de Score:</span>
            ${txList.slice(0, 6).map((t) => {
              const delta = Number(t.delta) || 0;
              const sign = delta > 0 ? `+${delta}` : String(delta);
              const cls = delta > 0 ? 'tx-pos' : (delta < 0 ? 'tx-neg' : 'tx-neu');
              const why = delta < 0 ? 'Infracción' : 'LIVE limpio';
              return `<span class="safety-tx-chip ${cls}" title="${esc(why)} · ${esc(fmtEpoch(t.event_time))}">${esc(sign)} → ${esc(t.score_after)} <small>(${esc(fmtEpoch(t.event_time))})</small></span>`;
            }).join('')}
          </div>
        `
        : '';

      const histHtml = historyList.length > 0
        ? `
          <details class="safety-history-details" ${actCount > 0 ? 'open' : ''}>
            <summary>Historial de infracciones del canal (${histCount} total · mostrando últimas ${historyList.length})</summary>
            <div class="safety-v-list" style="margin-top:8px;">
              ${historyList.map((v) => renderViolationRow(v, false)).join('')}
            </div>
          </details>
        `
        : `<div class="hint" style="margin-top:6px;">Historial: ${histCount} infracción(es) registrada(s)${a.checkedAt ? '' : ' (pulsa Revisar para cargar)'}.</div>`;

      return `
        <div class="safety-acc-card ${actCount > 0 ? 'has-active' : ''}" data-safety-acc="${esc(a.accountId)}">
          <div class="safety-acc-top">
            <div>
              <div class="safety-acc-title">
                <strong>${esc(a.name)}</strong>
                <span class="hint">${esc(label)}</span>
                ${a.liveRoomId ? '<span class="tag tag-accent">🟢 En vivo (auto 3m)</span>' : ''}
              </div>
              <div class="hint" style="font-size:0.74rem;margin-top:2px;">
                Última revisión: ${esc(fmtIsoTime(a.checkedAt))}${a.error ? ` • ⚠️ ${esc(a.error)}` : ''}
              </div>
            </div>
            <div class="safety-acc-right">
              <div class="safety-score-box ${scCls}">
                <span class="safety-score-num">${scoreVal !== null ? `${scoreVal}` : 'N/D'}<small>/${maxVal}</small></span>
                <span class="safety-score-tier">${esc(a.scoreTier || 'Sin revisar')}</span>
              </div>
              <button type="button" class="btn btn-sm btn-neutral-sm btn-safety-check-one" data-acc-id="${esc(a.accountId)}" ${a.checking ? 'disabled' : ''}>
                ${a.checking ? 'Revisando...' : 'Revisar'}
              </button>
            </div>
          </div>

          <div class="safety-score-bar-track" aria-label="Score del canal">
            <div class="safety-score-bar-fill ${scCls}" style="width:${pct}%;"></div>
          </div>

          ${revoked.length > 0 ? `<div class="safety-active-warn">⛔ Permisos LIVE revocados: ${esc(revoked.map((p) => p?.name || p?.permission_name || JSON.stringify(p)).join(', '))}</div>` : ''}
          ${activeHtml}
          ${txHtml}
          ${histHtml}
        </div>
      `;
    }).join('');
  }

  function renderAll() {
    renderGlobalAlertBanner();
    renderCommandCenterCard();
    renderRobloxMiniBadge();
    renderDetectorPanel();
  }

  async function checkAll() {
    if (!deps.apiJson || checkingAll) return;
    checkingAll = true;
    renderDetectorPanel();
    try {
      const data = await deps.apiJson('/api/safety/check', { method: 'POST' });
      if (data?.safety) snapshot = data.safety;
      renderAll();
      const act = Number(snapshot?.totalActiveViolations) || 0;
      deps.notify(
        act > 0
          ? `🚨 Atención: ${act} infracción(es) activa(s) detectada(s) en tu canal.`
          : `🛡️ Revisión completa: 0 infracciones activas (Score ${snapshot?.primaryScore ?? 'N/D'}/100).`,
        act > 0
      );
    } catch (err) {
      deps.notify(err.message || 'No se pudo consultar infracciones.', true);
    } finally {
      checkingAll = false;
      renderDetectorPanel();
    }
  }

  async function checkOne(accountId) {
    if (!deps.apiJson || !accountId) return;
    try {
      const data = await deps.apiJson(`/api/safety/${encodeURIComponent(accountId)}/check`, { method: 'POST' });
      if (data?.safety) snapshot = data.safety;
      renderAll();
      const acc = (snapshot?.accounts || []).find((x) => x.accountId === accountId);
      if (acc) {
        const act = Number(acc.activeCount) || 0;
        const sc = acc.scoreAvailable ? `${acc.score}/${acc.scoreMax || 100}` : 'N/D';
        deps.notify(
          act > 0
            ? `🚨 ${acc.username ? `@${acc.username}` : acc.name}: ${act} infracción(es) activa(s) · Score ${sc}`
            : `🛡️ ${acc.username ? `@${acc.username}` : acc.name}: 0 activas · Score ${sc} (${acc.historyCount || 0} en historial)`,
          act > 0
        );
      }
    } catch (err) {
      deps.notify(err.message || 'Error consultando infracciones del canal.', true);
    }
  }

  function bindEvents() {
    if (bound) return;
    bound = true;
    el('safetyCheckAllBtn')?.addEventListener('click', checkAll);
    el('safetyAccountsList')?.addEventListener('click', (e) => {
      const btn = e.target.closest('.btn-safety-check-one');
      if (!btn) return;
      const accId = btn.getAttribute('data-acc-id');
      if (accId) checkOne(accId);
    });
    el('rbxSafetyMiniBadge')?.addEventListener('click', () => {
      deps.openAccountsTab?.();
      setTimeout(() => el('safetyDetectorCard')?.scrollIntoView({ behavior: 'smooth', block: 'start' }), 120);
    });
  }

  window.Projecto9xSafety = {
    init(nextDeps = {}) {
      deps = { ...deps, ...nextDeps };
      bindEvents();
    },
    applySnapshot(nextSnap) {
      if (!nextSnap || typeof nextSnap !== 'object') return;
      snapshot = nextSnap;
      renderAll();
    },
    handleAlert(alertObj) {
      if (!alertObj) return;
      const msg = alertObj.type === 'active_violation'
        ? `🚨 INFRACCIÓN DETECTADA en ${alertObj.accountLabel}: ${alertObj.title} — ${alertObj.reason}`
        : `⚠️ Standing Score cambió en ${alertObj.accountLabel}: ${alertObj.score}/100`;
      deps.notify?.(msg, true);
      renderAll();
    },
    refresh: renderAll
  };
})();
