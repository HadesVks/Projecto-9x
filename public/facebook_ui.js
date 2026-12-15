(function initProjecto9xFacebookUI() {
  const el = (id) => document.getElementById(id);
  const esc = (v) => String(v ?? '')
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;')
    .replace(/"/g, '&quot;')
    .replace(/'/g, '&#39;');

  let deps = {
    apiJson: null,
    notify: null,
    getAccounts: () => [],
    getGrowthClips: () => [],
    openAddFacebookAccount: null,
    onAccountsUpdated: null
  };

  let fbState = null;
  let lastDiscovery = null;
  let bound = false;
  let editingCampaignId = null;

  function fmtCompact(n) {
    const v = Number(n) || 0;
    if (v >= 1_000_000) return `${(v / 1_000_000).toFixed(1)}M`;
    if (v >= 1_000) return `${(v / 1_000).toFixed(1)}K`;
    return String(v);
  }

  function fmtDateShort(iso) {
    if (!iso) return '';
    const d = new Date(iso);
    if (Number.isNaN(d.getTime())) return '';
    return d.toLocaleString([], { month: 'short', day: '2-digit', hour: '2-digit', minute: '2-digit' });
  }

  function getFbAccounts() {
    const fromStore = (deps.getAccounts?.() || []).filter((a) => a.platform === 'facebook');
    if (fromStore.length > 0) return fromStore;
    return Array.isArray(fbState?.accounts) ? fbState.accounts : [];
  }

  function isReelsReady(acc) {
    return Boolean(acc && acc.hasFbToken && acc.fbPageId);
  }

  function updateReelsAccountLockUI() {
    const accs = getFbAccounts();
    const accById = new Map(accs.map((a) => [a.id, a]));
    const readyAccs = accs.filter(isReelsReady);

    const checkPair = (selId, noticeId, disableButtons = []) => {
      const sel = el(selId);
      const notice = el(noticeId);
      if (!sel || !notice) return;
      const chosen = accById.get(sel.value) || null;
      const blocked = !chosen || !isReelsReady(chosen);
      if (chosen && !isReelsReady(chosen)) {
        notice.innerHTML = `
          <span><strong>Esta página solo está conectada para Live.</strong> Conéctala en Graph API para publicar Reels.</span>
          <button type="button" class="btn btn-sm btn-primary fb-goto-reels-connect">Conectar página para Reels</button>
        `;
        notice.style.display = 'flex';
      } else if (accs.length > 0 && readyAccs.length === 0) {
        notice.innerHTML = `
          <span><strong>Esta página solo está conectada para Live.</strong> No hay ninguna página con Token de Página para Reels.</span>
          <button type="button" class="btn btn-sm btn-primary fb-goto-reels-connect">Conectar página para Reels</button>
        `;
        notice.style.display = 'flex';
      } else {
        notice.style.display = 'none';
        notice.innerHTML = '';
      }
      notice.querySelector('.fb-goto-reels-connect')?.addEventListener('click', () => {
        if (typeof deps.openAddFacebookAccount === 'function') deps.openAddFacebookAccount();
      });
      for (const btnId of disableButtons) {
        const b = el(btnId);
        if (b) b.disabled = blocked;
      }
    };

    checkPair('fbCampAccountSelect', 'fbCampAccountBlockNotice', ['fbSaveCampBtn', 'fbSaveDraftBtn']);
    checkPair('fbQuickClipAccount', 'fbQuickClipBlockNotice', []);
    document.querySelectorAll('#fbQuickClipsGrid .fb-upload-clip-btn').forEach((btn) => {
      const qAcc = accById.get(el('fbQuickClipAccount')?.value || '');
      btn.disabled = !qAcc || !isReelsReady(qAcc);
    });
  }

  function updateScheduleSummary() {
    const box = el('fbScheduleSummary');
    const saveBtn = el('fbSaveCampBtn');
    const enabled = Boolean(el('fbCampEnabled')?.checked);
    const autoPublish = Boolean(el('fbCampAutoPublish')?.checked);
    const perDay = Math.max(1, Math.min(12, Number(el('fbCampPerDay')?.value) || 3));
    const intervalMin = Math.max(30, Math.min(720, Number(el('fbCampInterval')?.value) || 180));
    let tz = 'America/Santo_Domingo';
    try {
      tz = Intl.DateTimeFormat().resolvedOptions().timeZone || tz;
    } catch {}
    const nextDate = new Date(Date.now() + intervalMin * 60 * 1000);
    const nextTimeStr = nextDate.toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' });

    if (saveBtn && !editingCampaignId) {
      saveBtn.textContent = enabled ? 'Activar programación' : 'Crear campaña';
    }
    if (!box) return;
    if (!enabled) {
      box.textContent = autoPublish
        ? 'Programación desactivada: se guardará como campaña pausada (la publicación automática solo corre al activar programación).'
        : 'Modo borrador: la campaña se guardará pausada sin programar ni publicar todavía.';
    } else if (autoPublish) {
      box.textContent = `Programación + publicación automática: ${perDay} Reel(s)/día cada ${intervalMin} min · próx. aprox. ${nextTimeStr} (${tz}).`;
    } else {
      box.textContent = `Programación en borrador: genera hasta ${perDay} Reel(s)/día cada ${intervalMin} min sin publicar automáticamente · próx. aprox. ${nextTimeStr} (${tz}).`;
    }
  }

  function renderAccountSelects() {
    const accs = getFbAccounts();
    const readyAccs = accs.filter(isReelsReady);
    const liveOnlyAccs = accs.filter((a) => !isReelsReady(a));
    const sel = el('fbCampAccountSelect');
    const quickSel = el('fbQuickClipAccount');
    const emptyNotice = el('fbNoAccountsNotice');
    if (emptyNotice) emptyNotice.style.display = accs.length === 0 ? 'flex' : 'none';

    let optsHtml = '';
    if (accs.length === 0) {
      optsHtml = '<option value="">Primero conecta una página en "Conectar para Reels"</option>';
    } else {
      const placeholder = readyAccs.length === 0
        ? '<option value="">Selecciona una página conectada para Reels…</option>'
        : '';
      const readyHtml = readyAccs
        .map((a) => `<option value="${esc(a.id)}">${esc(a.name)} (Lista para Reels)</option>`)
        .join('');
      const liveOnlyHtml = liveOnlyAccs
        .map((a) => `<option value="${esc(a.id)}">${esc(a.name)} (Solo Facebook Live)</option>`)
        .join('');
      optsHtml = placeholder + readyHtml + liveOnlyHtml;
    }

    for (const s of [sel, quickSel]) {
      if (!s) continue;
      const prev = s.value;
      s.innerHTML = optsHtml;
      if (prev && readyAccs.some((a) => a.id === prev)) {
        s.value = prev;
      } else if (readyAccs.length > 0) {
        s.value = readyAccs[0].id;
      } else {
        s.value = '';
      }
    }
    updateReelsAccountLockUI();
  }

  function renderKpis() {
    const sum = fbState?.summary || {};
    const badge = el('fbReelsCount');
    if (badge) badge.textContent = String(sum.activeAutopilots || 0);
    if (el('fbKpiPages')) el('fbKpiPages').textContent = `${sum.connectedPages || 0}/${sum.accountsCount || 0}`;
    if (el('fbKpiFollowers')) el('fbKpiFollowers').textContent = fmtCompact(sum.totalFollowers || 0);
    if (el('fbKpiAutopilots')) el('fbKpiAutopilots').textContent = String(sum.activeAutopilots || 0);
    if (el('fbKpiPublished')) el('fbKpiPublished').textContent = `${sum.totalPublished || 0} (${sum.publishedToday || 0} hoy)`;
  }

  function renderCampaigns() {
    const list = el('fbCampaignsList');
    if (!list) return;
    const camps = Array.isArray(fbState?.campaigns) ? fbState.campaigns : [];
    if (camps.length === 0) {
      list.innerHTML = '<div class="hint" style="padding:10px;">Sin campañas todavía. Completa los campos de arriba y pulsa "Crear campaña" o "Guardar borrador" para empezar.</div>';
      return;
    }
    list.innerHTML = camps.map((c) => {
      const pct = Math.min(100, Math.round(((Number(c.currentFollowers) || 0) / Math.max(1, Number(c.goalFollowers) || 10000)) * 100));
      return `
        <div class="growth-target-card">
          <div class="growth-target-head">
            <div>
              <strong>${esc(c.name)}</strong>
              <span class="tag ${c.enabled ? 'tag-accent' : ''}" style="margin-left:6px;">${c.enabled ? `Auto ${c.videosPerDay}/día` : 'Pausado'}</span>
              <span class="tag" style="margin-left:4px;">${esc(c.niche)}</span>
            </div>
            <span class="hint">${fmtCompact(c.currentFollowers)} / ${fmtCompact(c.goalFollowers)} seg. (${pct}%)</span>
          </div>
          <div class="growth-bar-track" style="margin:8px 0;">
            <div class="growth-bar-fill" style="width:${pct}%;background:#1877f2;"></div>
          </div>
          ${c.lastError ? `<div class="error-text" style="margin-bottom:6px;">${esc(c.lastError)}</div>` : ''}
          <div class="hint" style="font-size:11px;margin-bottom:8px;">
            Tema: <strong>${esc(c.topicQuery || c.niche)}</strong> · Publicados: <strong>${c.totalPublished || 0}</strong>
            ${c.nextRunAt && c.enabled ? ` · Próximo: ${esc(fmtDateShort(c.nextRunAt))}` : ''}
          </div>
          <div class="inline-actions-row" style="gap:6px;flex-wrap:wrap;">
            <button type="button" class="btn btn-sm btn-primary fb-camp-run" data-id="${esc(c.id)}" ${fbState?.busy ? 'disabled' : ''}>Ejecutar ahora</button>
            <button type="button" class="btn btn-sm btn-neutral-sm fb-camp-edit" data-id="${esc(c.id)}">Editar</button>
            <button type="button" class="btn btn-sm btn-accent-sm fb-camp-sync" data-id="${esc(c.id)}">Leer Seguidores</button>
            <button type="button" class="btn btn-sm btn-neutral-sm fb-camp-toggle" data-id="${esc(c.id)}" data-enabled="${c.enabled ? '1' : '0'}">${c.enabled ? 'Pausar' : 'Activar'}</button>
            <button type="button" class="btn btn-sm btn-danger-sm fb-camp-del" data-id="${esc(c.id)}">Eliminar</button>
          </div>
        </div>
      `;
    }).join('');
  }

  function renderQuickClips() {
    const box = el('fbQuickClipsGrid');
    if (!box) return;
    const clips = deps.getGrowthClips?.() || [];
    if (clips.length === 0) {
      box.innerHTML = `
        <div class="empty-state" style="padding:14px;display:flex;flex-direction:column;align-items:center;gap:8px;">
          <span class="hint">Aún no tienes clips verticales listos para publicar como Reel.</span>
          <button type="button" class="btn btn-sm btn-primary" data-open-platform="facebook" data-open-tab="growth-clips">Crear o elegir un clip</button>
        </div>
      `;
      return;
    }
    box.innerHTML = clips.slice(0, 8).map((c) => `
      <div class="ks-oauth-card" style="display:flex;justify-content:space-between;align-items:center;gap:10px;flex-wrap:wrap;">
        <div style="min-width:180px;flex:1;">
          <strong style="display:block;font-size:13px;">${esc(c.hookText || c.sourceTitle || c.filename)}</strong>
          <span class="hint">${esc(c.filename)} · ${esc(c.durationSec || 20)}s</span>
        </div>
        <button type="button" class="btn btn-sm btn-primary fb-upload-clip-btn" data-clip-id="${esc(c.id)}">Publicar Reel</button>
      </div>
    `).join('');
  }

  function renderHistoryAndLogs() {
    const histEl = el('fbPublishHistory');
    if (histEl) {
      const hist = Array.isArray(fbState?.publishHistory) ? fbState.publishHistory : [];
      histEl.innerHTML = hist.length === 0
        ? '<div class="hint" style="padding:10px;">Aún no se han publicado Facebook Reels desde este panel.</div>'
        : hist.slice(0, 20).map((h) => `
          <div class="activity-row lvl-ok">
            <span class="act-time">${esc(fmtDateShort(h.publishedAt))}</span>
            <span class="act-msg"><strong>${esc(h.accountName)}</strong> · Video ID <code>${esc(h.videoId)}</code> — ${esc(h.description || h.filename)}</span>
          </div>
        `).join('');
    }

    const logsEl = el('fbActivityFeed');
    if (logsEl) {
      const logs = Array.isArray(fbState?.activityLogs) ? fbState.activityLogs : [];
      logsEl.innerHTML = logs.length === 0
        ? '<div class="hint" style="padding:10px;">Sin actividad reciente en Facebook Reels.</div>'
        : logs.slice(0, 25).map((l) => `
          <div class="activity-row lvl-${esc(l.level || 'info')}">
            <span class="act-time">${esc(fmtDateShort(l.ts))}</span>
            <span class="act-msg"><strong>${esc(l.account)}:</strong> ${esc(l.message)}</span>
          </div>
        `).join('');
    }
  }

  function renderMetaWizard() {
    const app = fbState?.metaApp || {};
    const badge = el('fbMetaAppBadge');
    if (badge) {
      badge.className = `tag ${app.configured ? 'tag-accent' : ''}`;
      badge.textContent = app.configured ? `Meta App Lista (${app.appId})` : 'Meta App opcional';
    }
    const idInp = el('fbMetaAppId');
    if (idInp && !idInp.value && app.appId) idInp.value = app.appId;
    const secInp = el('fbMetaAppSecret');
    if (secInp && !secInp.value) {
      secInp.placeholder = app.hasAppSecret ? 'Guardado (vacío = conservar)' : 'App Secret...';
    }

    const box = el('fbDiscoveredPagesBox');
    if (!box) return;
    const pages = Array.isArray(lastDiscovery?.pages) ? lastDiscovery.pages : [];
    if (pages.length === 0) {
      box.innerHTML = '';
      return;
    }

    box.innerHTML = pages.map((pg) => `
      <div class="fb-discovered-card" data-page-id="${esc(pg.pageId)}">
        <div class="ks-oauth-head">
          <div>
            <strong>${esc(pg.pageName)}</strong>
            <span class="hint" style="margin-left:6px;">ID: <code>${esc(pg.pageId)}</code> · ${fmtCompact(pg.followersCount)} seg.</span>
          </div>
          <span class="tag ${pg.permanentToken ? 'tag-accent' : ''}">${pg.permanentToken ? 'Token de Página (larga duración)' : 'Página lista'}</span>
        </div>
        <div class="inline-actions-row" style="gap:8px;margin-top:8px;flex-wrap:wrap;">
          <input type="password" class="fb-disc-key" placeholder="Stream Key RTMPS opcional (solo si harás Facebook Live)" style="flex:1;min-width:220px;" />
          <button type="button" class="btn btn-sm btn-primary fb-connect-discovered-btn" data-page-id="${esc(pg.pageId)}" data-page-name="${esc(pg.pageName)}">
            ${pg.alreadyConnected ? 'Actualizar Token de Página' : '+ Conectar para Reels'}
          </button>
        </div>
      </div>
    `).join('');
  }

  function renderAll() {
    renderAccountSelects();
    renderKpis();
    renderCampaigns();
    renderQuickClips();
    renderHistoryAndLogs();
    renderMetaWizard();
    updateReelsAccountLockUI();
    updateScheduleSummary();
  }

  function bindEvents() {
    if (bound) return;
    bound = true;

    el('fbAddAccountShortcutBtn')?.addEventListener('click', () => {
      if (typeof deps.openAddFacebookAccount === 'function') deps.openAddFacebookAccount();
    });

    el('fbSaveMetaAppBtn')?.addEventListener('click', async () => {
      const appId = el('fbMetaAppId')?.value?.trim() || '';
      const appSecret = el('fbMetaAppSecret')?.value?.trim() || '';
      try {
        const res = await deps.apiJson('/api/facebook/oauth/app', {
          method: 'PUT',
          headers: { 'Content-Type': 'application/json' },
          body: JSON.stringify({ appId, appSecret })
        });
        fbState = res;
        if (el('fbMetaAppSecret')) el('fbMetaAppSecret').value = '';
        renderMetaWizard();
        deps.notify?.('Meta App guardada. Ahora pega tu token abajo y pulsa Detectar Páginas.');
      } catch (err) {
        deps.notify?.(err.message, true);
      }
    });

    el('fbExchangePagesBtn')?.addEventListener('click', async () => {
      const btn = el('fbExchangePagesBtn');
      const token = el('fbShortTokenInput')?.value?.trim() || '';
      if (!token) {
        deps.notify?.('Pega primero el Token temporal generado en Graph API Explorer.', true);
        return;
      }
      if (btn) btn.disabled = true;
      try {
        const res = await deps.apiJson('/api/facebook/oauth/exchange-pages', {
          method: 'POST',
          headers: { 'Content-Type': 'application/json' },
          body: JSON.stringify({
            appId: el('fbMetaAppId')?.value?.trim() || '',
            appSecret: el('fbMetaAppSecret')?.value?.trim() || '',
            token
          })
        });
        lastDiscovery = res;
        if (el('fbMetaAppSecret')) el('fbMetaAppSecret').value = '';
        if (res.metaApp && fbState) fbState.metaApp = res.metaApp;
        renderMetaWizard();
        const modeTxt = res.exchangedLongLived ? ' con Token de Página de larga duración' : '';
        deps.notify?.(`Detectadas ${res.pages?.length || 0} Página(s)${modeTxt}. Pulsa "+ Conectar para Reels".`);
      } catch (err) {
        deps.notify?.(err.message, true);
      } finally {
        if (btn) btn.disabled = false;
      }
    });

    el('fbDiscoveredPagesBox')?.addEventListener('click', async (e) => {
      const btn = e.target.closest('.fb-connect-discovered-btn');
      if (!btn || !lastDiscovery?.discoveryToken) return;
      const pageId = btn.dataset.pageId;
      const card = btn.closest('.fb-discovered-card');
      const streamKey = card?.querySelector('.fb-disc-key')?.value?.trim() || '';
      btn.disabled = true;
      try {
        const res = await deps.apiJson('/api/facebook/oauth/connect-page', {
          method: 'POST',
          headers: { 'Content-Type': 'application/json' },
          body: JSON.stringify({
            discoveryToken: lastDiscovery.discoveryToken,
            pageId,
            name: btn.dataset.pageName || '',
            streamKey
          })
        });
        fbState = res;
        lastDiscovery = null;
        if (el('fbShortTokenInput')) el('fbShortTokenInput').value = '';
        if (Array.isArray(res.accounts) && typeof deps.onAccountsUpdated === 'function') {
          deps.onAccountsUpdated(res.accounts);
        }
        renderAll();
        deps.notify?.(`¡Página "${res.account?.name || pageId}" conectada oficialmente!`);
      } catch (err) {
        deps.notify?.(err.message, true);
        btn.disabled = false;
      }
    });

    el('fbCampAccountSelect')?.addEventListener('change', updateReelsAccountLockUI);
    el('fbQuickClipAccount')?.addEventListener('change', updateReelsAccountLockUI);
    for (const id of ['fbCampEnabled', 'fbCampAutoPublish', 'fbCampPerDay', 'fbCampInterval']) {
      el(id)?.addEventListener('change', updateScheduleSummary);
      el(id)?.addEventListener('input', updateScheduleSummary);
    }

    el('fbCancelCampEditBtn')?.addEventListener('click', () => {
      editingCampaignId = null;
      el('fbSaveCampBtn').textContent = 'Crear campaña';
      el('fbCancelCampEditBtn').hidden = true;
      el('fbCampAccountSelect').closest('form')?.reset();
      renderAccountSelects();
      updateScheduleSummary();
    });

    async function submitCampaign({ forceDraft = false, triggerBtn = null } = {}) {
      const accountId = el('fbCampAccountSelect')?.value || '';
      const chosen = getFbAccounts().find((a) => a.id === accountId);
      if (!chosen || !isReelsReady(chosen)) {
        deps.notify?.('Esta página solo está conectada para Live. Conéctala en "Conectar para Reels" primero.', true);
        updateReelsAccountLockUI();
        return;
      }
      if (triggerBtn) triggerBtn.disabled = true;
      try {
        const editing = editingCampaignId;
        const endpoint = editing ? `/api/facebook/campaigns/${encodeURIComponent(editing)}` : '/api/facebook/campaigns';
        const enabledVal = forceDraft ? false : Boolean(el('fbCampEnabled')?.checked);
        const autoPubVal = forceDraft ? false : Boolean(el('fbCampAutoPublish')?.checked);
        const res = await deps.apiJson(endpoint, {
          method: editing ? 'PATCH' : 'POST',
          headers: { 'Content-Type': 'application/json' },
          body: JSON.stringify({
            accountId,
            niche: el('fbCampNiche')?.value || 'entretenimiento',
            topicQuery: el('fbCampTopic')?.value?.trim() || '',
            goalFollowers: Number(el('fbCampGoal')?.value) || 10000,
            videosPerDay: Number(el('fbCampPerDay')?.value) || 3,
            intervalMin: Number(el('fbCampInterval')?.value) || 180,
            clipDurationSec: Number(el('fbCampDur')?.value) || 22,
            quality: el('fbCampQuality')?.value || '720p30',
            enabled: enabledVal,
            autoPublish: autoPubVal
          })
        });
        fbState = res;
        editingCampaignId = null;
        if (el('fbSaveCampBtn')) el('fbSaveCampBtn').textContent = 'Crear campaña';
        if (el('fbCancelCampEditBtn')) el('fbCancelCampEditBtn').hidden = true;
        renderAll();
        deps.notify?.(forceDraft ? 'Borrador de campaña guardado (sin programar ni publicar).' : 'Campaña Facebook Reels guardada.');
      } catch (err) {
        deps.notify?.(err.message, true);
      } finally {
        if (triggerBtn) triggerBtn.disabled = false;
        updateReelsAccountLockUI();
      }
    }

    el('fbSaveDraftBtn')?.addEventListener('click', (event) => {
      submitCampaign({ forceDraft: true, triggerBtn: event.currentTarget });
    });

    el('fbSaveCampBtn')?.addEventListener('click', (event) => {
      submitCampaign({ forceDraft: false, triggerBtn: event.currentTarget });
    });

    el('fbCampaignsList')?.addEventListener('click', async (e) => {
      const editBtn = e.target.closest('.fb-camp-edit');
      if (editBtn?.dataset.id) {
        const camp = (fbState?.campaigns || []).find((c) => c.id === editBtn.dataset.id);
        if (camp) {
          editingCampaignId = camp.id;
          el('fbSaveCampBtn').textContent = 'Guardar cambios';
          el('fbCancelCampEditBtn').hidden = false;
          if (el('fbCampAccountSelect')) el('fbCampAccountSelect').value = camp.accountId || '';
          if (el('fbCampNiche')) el('fbCampNiche').value = camp.niche || 'entretenimiento';
          if (el('fbCampTopic')) el('fbCampTopic').value = camp.topicQuery || '';
          if (el('fbCampGoal')) el('fbCampGoal').value = String(camp.goalFollowers || 10000);
          if (el('fbCampPerDay')) el('fbCampPerDay').value = String(camp.videosPerDay || 3);
          if (el('fbCampInterval')) el('fbCampInterval').value = String(camp.intervalMin || 180);
          if (el('fbCampDur')) el('fbCampDur').value = String(camp.clipDurationSec || 22);
          if (el('fbCampQuality')) el('fbCampQuality').value = camp.quality || '720p30';
          if (el('fbCampEnabled')) el('fbCampEnabled').checked = Boolean(camp.enabled);
          if (el('fbCampAutoPublish')) el('fbCampAutoPublish').checked = camp.autoPublish !== false;
          el('fbCampAccountSelect')?.scrollIntoView({ behavior: 'smooth', block: 'center' });
          deps.notify?.(`Editando campaña "${camp.name}". Modifica y pulsa Guardar.`);
        }
        return;
      }
      const runBtn = e.target.closest('.fb-camp-run');
      const syncBtn = e.target.closest('.fb-camp-sync');
      const togBtn = e.target.closest('.fb-camp-toggle');
      const delBtn = e.target.closest('.fb-camp-del');

      try {
        if (runBtn) {
          runBtn.disabled = true;
          runBtn.textContent = 'Procesando...';
          const res = await deps.apiJson(`/api/facebook/campaigns/${encodeURIComponent(runBtn.dataset.id)}/run`, { method: 'POST' });
          fbState = res;
          renderAll();
          deps.notify?.('Campaña en ejecución. El resultado aparecerá en esta tarjeta.');
          return;
        }
        if (syncBtn) {
          syncBtn.disabled = true;
          const res = await deps.apiJson(`/api/facebook/campaigns/${encodeURIComponent(syncBtn.dataset.id)}/sync-followers`, { method: 'POST' });
          fbState = res;
          renderAll();
          deps.notify?.(`Seguidores actualizados: ${res.info?.followersCount ?? 0}.`);
          return;
        }
        if (togBtn) {
          const next = togBtn.dataset.enabled !== '1';
          const res = await deps.apiJson(`/api/facebook/campaigns/${encodeURIComponent(togBtn.dataset.id)}`, {
            method: 'PATCH',
            headers: { 'Content-Type': 'application/json' },
            body: JSON.stringify({ enabled: next })
          });
          fbState = res;
          renderAll();
          deps.notify?.(next ? 'Piloto Facebook activado.' : 'Piloto Facebook pausado.');
          return;
        }
        if (delBtn) {
          if (!window.confirm('¿Eliminar esta campaña de Facebook Reels?')) return;
          const res = await deps.apiJson(`/api/facebook/campaigns/${encodeURIComponent(delBtn.dataset.id)}`, { method: 'DELETE' });
          fbState = res;
          renderAll();
          deps.notify?.('Campaña Facebook eliminada.');
        }
      } catch (err) {
        deps.notify?.(err.message, true);
        renderAll();
      }
    });

    el('fbQuickClipsGrid')?.addEventListener('click', async (e) => {
      const btn = e.target.closest('.fb-upload-clip-btn');
      if (!btn) return;
      const accountId = el('fbQuickClipAccount')?.value || '';
      const chosenQuick = getFbAccounts().find((a) => a.id === accountId);
      if (!chosenQuick || !isReelsReady(chosenQuick)) {
        deps.notify?.('Esta página solo está conectada para Live. Conéctala en "Conectar para Reels" primero.', true);
        return;
      }
      btn.disabled = true;
      btn.textContent = 'Subiendo...';
      try {
        const res = await deps.apiJson(`/api/facebook/clips/${encodeURIComponent(btn.dataset.clipId)}/upload`, {
          method: 'POST',
          headers: { 'Content-Type': 'application/json' },
          body: JSON.stringify({ accountId })
        });
        fbState = res;
        renderAll();
        deps.notify?.(`¡Reel publicado en Facebook! Video ID: ${res.result?.videoId || 'OK'}`);
      } catch (err) {
        deps.notify?.(err.message, true);
        btn.disabled = false;
        btn.textContent = 'Publicar Reel';
      }
    });
  }

  window.Projecto9xFacebook = {
    init(injectedDeps) {
      deps = { ...deps, ...(injectedDeps || {}) };
      bindEvents();
      renderAll();
    },
    applySnapshot(snap) {
      if (!snap) return;
      fbState = snap;
      renderAll();
      window.Projecto9xHub?.updateData({ facebook: snap });
    },
    refresh() {
      renderAll();
    }
  };
})();
