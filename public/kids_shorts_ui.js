(function initProjecto9xKidsShortsUI() {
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
    refreshAccounts: null
  };

  const DEFAULT_CHANNELS = [
    { id: 'hades', channelName: 'Hades', niche: 'Terror & Lore' },
    { id: 'angel', channelName: 'Angel', niche: 'Speedrun & Retos' },
    { id: 'itskacks', channelName: 'Itskacks', niche: 'Glitches & Circus' }
  ];

  function getChannelList() {
    if (Array.isArray(ksState?.channels) && ksState.channels.length > 0) {
      return ksState.channels;
    }
    return DEFAULT_CHANNELS;
  }

  function applyApiStateResponse(res) {
    if (!res || typeof res !== 'object') return;
    if (Array.isArray(res.channels) || Array.isArray(res.videos) || res.settings) {
      const prevLogs = Array.isArray(ksState?.logs) ? ksState.logs : [];
      ksState = {
        ...res,
        logs: Array.isArray(res.logs) ? res.logs : prevLogs
      };
    } else if (ksState) {
      ksState = { ...ksState, ...res };
    } else {
      ksState = res;
    }
    window.Projecto9xHub?.updateData?.({ kidsShorts: ksState });
  }

  let ksState = null;
  let channelChart = null;
  let bound = false;
  let lastOAuthSig = '';
  const openCallbackChannels = new Set();

  let trendingRequest = null;
  let trendingError = '';

  function setActiveSubView(viewName) {
    const valid = new Set(['overview', 'remotion', 'schedule', 'videos', 'channels', 'radar']);
    const target = valid.has(viewName) ? viewName : 'overview';
    document.querySelectorAll('#ksSubNav .ks-subtab').forEach((btn) => {
      const active = btn.dataset.ksView === target;
      btn.classList.toggle('active', active);
      if (active) btn.setAttribute('aria-current', 'true');
      else btn.removeAttribute('aria-current');
    });
    let activePanelEl = null;
    document.querySelectorAll('#tab-kids-shorts .ks-subpanel').forEach((panel) => {
      const isMatch = panel.dataset.ksPanel === target;
      panel.classList.toggle('active', isMatch);
      if (isMatch) activePanelEl = panel;
    });
    if (activePanelEl) {
      window.Projecto9xMotion?.animateSubpanel?.(activePanelEl, '.card');
    }
    try { localStorage.setItem('p9x_ks_subtab', target); } catch {}
    if (target === 'overview' && channelChart) {
      setTimeout(() => { try { channelChart.resize(); } catch {} }, 40);
    }
  }

  function fmtDateShort(iso) {
    if (!iso) return '';
    const d = new Date(iso);
    if (Number.isNaN(d.getTime())) return String(iso).slice(0, 16);
    return d.toLocaleString([], { month: 'short', day: '2-digit', hour: '2-digit', minute: '2-digit' });
  }

  function syncDynamicChannelSelects() {
    const channels = getChannelList();
    const sig = channels.map((c) => `${c.id}:${c.channelName || ''}:${c.youtubeHandle || ''}`).join('|');

    const updateSelect = (selId, optionsHtml) => {
      const sel = el(selId);
      if (!sel || sel.dataset.chSig === sig) return;
      const prev = sel.value;
      sel.dataset.chSig = sig;
      sel.innerHTML = optionsHtml;
      if (prev && Array.from(sel.options).some((o) => o.value === prev)) {
        sel.value = prev;
      }
    };

    const chOpts = channels
      .map((c) => {
        const extra = c.niche ? ` (${c.niche})` : '';
        return `<option value="${esc(c.id)}">${esc(c.channelName || c.id)}${esc(extra)}</option>`;
      })
      .join('');
    updateSelect(
      'ksProduceAccount',
      `<option value="rotate">Rotar automáticamente (el siguiente)</option>${chOpts}<option value="all">Crear 1 para cada canal (todos · ${channels.length})</option>`
    );

    const simpleOpts = channels
      .map((c) => `<option value="${esc(c.id)}">${esc(c.channelName || c.id)}</option>`)
      .join('');
    updateSelect('ksRemAccount', simpleOpts);
    updateSelect('ksVideosFilterChannel', `<option value="">Todos los canales</option>${simpleOpts}`);
    updateSelect('ksTrendingChannelFilter', `<option value="">Todos los canales</option>${simpleOpts}`);
    updateSelect(
      'ksCustomCharChannel',
      channels.map((c) => `<option value="${esc(c.id)}">Canal: ${esc(c.channelName || c.id)}</option>`).join('')
    );
    updateSelect(
      'ksAnalyticsChannelFilter',
      `<option value="">Todos los canales</option>` +
        channels
          .map((c) => {
            const h = c.youtubeHandle ? ` (${c.youtubeHandle})` : '';
            return `<option value="${esc(c.id)}">${esc(c.channelName || c.id)}${esc(h)}</option>`;
          })
          .join('')
    );
  }

  function renderCharacterSelect() {
    const charSel = el('ksProduceCharacter');
    if (!charSel || !ksState || !Array.isArray(ksState.characters)) return;
    const acc = (el('ksProduceAccount')?.value || 'rotate').toLowerCase();
    const prevVal = charSel.value;
    const allChars = ksState.characters;
    const knownIds = new Set(getChannelList().map((c) => String(c.id || '').toLowerCase()));
    const isSpecificChannel = knownIds.has(acc);
    const filtered = isSpecificChannel
      ? allChars.filter((c) => String(c.group || c.channel || '').toLowerCase() === acc)
      : allChars;
    const listToShow = filtered.length > 0 ? filtered : allChars;
    const sig = `${acc}:${listToShow.map((c) => `${c.id}:${c.dynamic ? 1 : 0}`).join(',')}`;
    if (charSel.dataset.sig === sig) return;
    charSel.dataset.sig = sig;
    charSel.innerHTML = `<option value="">Automático (rotación justa LRU · ${listToShow.length} personajes)</option>` +
      listToShow.map((c) => {
        const grp = c.group || c.channel || '';
        const dynTag = c.dynamic ? ' ★' : '';
        return `<option value="${esc(c.id)}">${esc(c.label || c.name || c.id)}${dynTag}${isSpecificChannel || !grp ? '' : ` (${esc(grp)})`}</option>`;
      }).join('');
    if (prevVal && listToShow.some((c) => c.id === prevVal)) {
      charSel.value = prevVal;
    } else {
      charSel.value = '';
    }
  }

  function renderSelectsOnce() {
    if (!ksState) return;
    syncDynamicChannelSelects();
    const tplSel = el('ksProduceTemplate');
    if (tplSel && tplSel.options.length <= 1 && Array.isArray(ksState.templates)) {
      tplSel.innerHTML = '<option value="">Automática (anti-repetición)</option>' +
        ksState.templates.map((t) => `<option value="${esc(t.id)}">${esc(t.label)} — ${esc(t.desc)}</option>`).join('');
    }
    renderCharacterSelect();
  }

  function renderKpisAndStatus() {
    if (!ksState) return;
    const navBadge = el('kidsShortsCount');
    if (navBadge) navBadge.textContent = String(ksState.totalProduced || 0);

    if (el('ksKpiTotal')) el('ksKpiTotal').textContent = String(ksState.totalProduced || 0);
    if (el('ksKpiToday')) el('ksKpiToday').textContent = `${ksState.producedToday || 0} hoy · Hist. ${ksState.antiBot?.structuredHistoryCount || 0}/600`;

    const nextSlot = ksState.nextSlotInfo;
    const schedEnabled = Boolean(ksState.settings?.enabled);
    const chCount = getChannelList().length;
    const hasRealSlot = Boolean(schedEnabled && nextSlot && (nextSlot.effectiveTime || nextSlot.time));
    if (el('ksKpiNext')) {
      el('ksKpiNext').textContent = hasRealSlot
        ? `${nextSlot.effectiveTime || nextSlot.time}`
        : 'Sin envío programado';
    }
    if (el('ksKpiNextSub')) {
      el('ksKpiNextSub').textContent = hasRealSlot
        ? `${String(nextSlot.account || '').toUpperCase()}${nextSlot.tomorrow ? ' (mañana)' : ' (hoy, hora ajustada)'}`
        : (schedEnabled ? `${chCount} canal(es) sin horas activas` : 'Programación en pausa');
    }

    const vidCount = (ksState.videos || []).length;
    const pendCount = Number(ksState.pendingUploadCount || 0);
    if (el('ksKpiVideos')) el('ksKpiVideos').textContent = `${vidCount} MP4`;
    if (el('ksKpiVideosSub')) {
      el('ksKpiVideosSub').textContent = pendCount > 0 ? `${pendCount} pendiente(s) por subir` : 'Todos sincronizados';
    }
    if (el('ksSubBadgeSlots')) {
      const activeSlots = (ksState.settings?.schedule || []).filter((s) => s.enabled !== false).length;
      el('ksSubBadgeSlots').textContent = String(activeSlots);
    }

    const stTag = el('ksEngineStatusTag');
    if (stTag) {
      if (ksState.isProducing) {
        stTag.textContent = `Creando video (${ksState.currentJob?.account || '...'})`;
        stTag.className = 'tag tag-warn';
      } else if (ksState.settings?.enabled) {
        stTag.textContent = 'Creación automática activa';
        stTag.className = 'tag tag-accent';
      } else {
        stTag.textContent = 'Pausado (solo manual)';
        stTag.className = 'tag';
      }
    }

    const oauthVal = el('ksKpiOAuth');
    const oauthSub = el('ksKpiOAuthSub');
    if (oauthVal) {
      const chs = Array.isArray(ksState.channels) ? ksState.channels : [];
      const ready = chs.filter((c) => c.canUpload || (c.connected && !c.oauthExpired)).length;
      const zdCount = chs.filter((c) => c.mode === 'zendriver_fallback').length;
      const blocked = Number(ksState.oauthExpiredCount ?? chs.filter((c) => c.oauthExpired && !c.hasZendriverCookies).length);
      const quotaBlocked = Number(ksState.quotaBlockedCount ?? chs.filter((c) => c.quotaBlocked).length);
      oauthVal.textContent = blocked > 0
        ? `${ready}/${chs.length || 3} (Renovar)`
        : (quotaBlocked > 0 ? `${ready}/${chs.length || 3} (Cuota)` : `${ready}/${chs.length || 3} OK`);
      oauthVal.style.color = blocked > 0 || ready === 0 ? 'var(--studio-danger, #f87171)' : (quotaBlocked > 0 ? 'var(--studio-warn, #fbbf24)' : '');
      if (oauthSub) {
        if (blocked > 0) {
          oauthSub.textContent = `${blocked} canal(es) OAuth expirado(s) · Reconecta o pega cookies Zendriver`;
        } else if (quotaBlocked > 0) {
          oauthSub.textContent = `${quotaBlocked} canal(es) con cuota pausada · Revisa Canales de YouTube`;
        } else if (zdCount > 0) {
          oauthSub.textContent = `${ready - zdCount} OAuth2 + ${zdCount} Zendriver · Qwen3-TTS 1.7B`;
        } else {
          oauthSub.textContent = 'Qwen3-TTS 1.7B INT8 + Mastering';
        }
      }
    }

    const pendBtn = el('ksUploadPendingBtn');
    if (pendBtn) {
      const pendCount = Number(ksState.pendingUploadCount || 0);
      pendBtn.style.display = pendCount > 0 ? '' : 'none';
      if (!pendBtn.disabled) {
        pendBtn.textContent = `Subir Pendientes (${pendCount})`;
      }
    }

    const prodBtn = el('ksProduceNowBtn');
    const prodOnlyBtn = el('ksProduceOnlyBtn');
    if (prodBtn) {
      prodBtn.disabled = Boolean(ksState.isProducing);
      prodBtn.textContent = ksState.isProducing
        ? `Produciendo (${ksState.currentJob?.account || '...'})...`
        : 'Publicar Short';
    }
    if (prodOnlyBtn) {
      prodOnlyBtn.disabled = Boolean(ksState.isProducing);
      prodOnlyBtn.textContent = ksState.isProducing ? 'En curso...' : 'Producir Short';
    }

    const cancelBtn = el('ksCancelProduceBtn');
    if (cancelBtn) {
      const producing = Boolean(ksState.isProducing);
      cancelBtn.style.display = producing ? '' : 'none';
      if (!producing) {
        cancelBtn.disabled = false;
        cancelBtn.textContent = 'Cancelar producción';
      }
    }

    const banner = el('ksLiveJobBanner');
    if (banner) {
      if (ksState.isProducing && ksState.currentJob) {
        banner.style.display = 'block';
        banner.className = 'cookies-detect-box detect-ok';
        banner.innerHTML = `<strong>Producción en curso:</strong> Canal <code>${esc(ksState.currentJob.account)}</code> · Plantilla <code>${esc(ksState.currentJob.template || 'auto')}</code> · Personaje <code>${esc(ksState.currentJob.character || 'auto')}</code>`;
      } else if (ksState.lastResult?.status === 'error') {
        banner.style.display = 'block';
        banner.className = 'cookies-detect-box detect-err';
        banner.innerHTML = `<strong>Último error:</strong> ${esc(ksState.lastResult.error || 'Fallo en producción')}`;
      } else if (ksState.lastResult?.status === 'cancelled') {
        banner.style.display = 'block';
        banner.className = 'cookies-detect-box detect-warn';
        banner.innerHTML = `<strong>Producción cancelada:</strong> ${esc(ksState.lastResult.message || 'El proceso fue detenido limpiamente.')}`;
      } else {
        banner.style.display = 'none';
      }
    }

    // Settings inputs
    const enChk = el('ksSchedEnabled');
    const upChk = el('ksAutoUpload');
    const maxInp = el('ksMaxVideos');
    const jitInp = el('ksJitterMin');
    const gapInp = el('ksMinGlobalGap');
    if (enChk) enChk.checked = Boolean(ksState.settings?.enabled);
    if (upChk) upChk.checked = Boolean(ksState.settings?.autoUpload);
    if (maxInp && document.activeElement !== maxInp) {
      maxInp.value = String(ksState.settings?.maxOutputVideos || 27);
    }
    if (jitInp && document.activeElement !== jitInp) {
      jitInp.value = String(ksState.settings?.jitterMin ?? 14);
    }
    if (gapInp && document.activeElement !== gapInp) {
      gapInp.value = String(ksState.settings?.minGlobalGapMin ?? 25);
    }

    const antiStrip = el('ksAntiBotStrip');
    if (antiStrip) {
      const ab = ksState.antiBot || {};
      const histCount = Number(ab.structuredHistoryCount ?? ksState.totalProduced ?? 0);
      const histMax = Number(ab.structuredHistoryMax || 600);
      const qb = Number(ab.quotaBlockedCount || 0);
      const qbTag = qb > 0
        ? `<span class="ks-status-pill is-err">Circuit Breaker: ${qb} canal(es) en pausa</span>`
        : `<span class="tag tag-accent">Circuit Breaker: OK</span>`;
      const tzEl = el('ksScheduleTzHint');
      if (tzEl) {
        try {
          const tz = Intl.DateTimeFormat().resolvedOptions().timeZone || 'America/Santo_Domingo';
          tzEl.textContent = `Zona horaria: ${tz}`;
        } catch {}
      }
      antiStrip.innerHTML = [
        `<span class="tag">Historial: ${histCount}/${histMax}</span>`,
        `<span class="tag">Rotación equilibrada</span>`,
        `<span class="tag">Miniaturas: Omitidas</span>`,
        `<span class="tag">Comentario diferido: +${esc(ab.delayedCommentSec || '45-135')}s</span>`,
        qbTag
      ].join('');
    }
  }

  let scheduleDirty = false;
  let lastVideosSig = '';

  function renderScheduleEditor() {
    const list = el('ksScheduleList');
    if (!list || !ksState || scheduleDirty) return;
    const slots = Array.isArray(ksState.settings?.schedule) ? ksState.settings.schedule : [];
    const templates = Array.isArray(ksState.templates) ? ksState.templates : [];

    if (slots.length === 0) {
      list.innerHTML = '<div class="hint">Sin horarios programados. Agrega un horario abajo.</div>';
      return;
    }

    const channels = getChannelList();
    list.innerHTML = slots.map((s, idx) => {
      const effBadge = (s.effectiveTime && (Number(ksState.settings?.jitterMin || 0) > 0 || s.effectiveTime !== s.time))
        ? `<span class="hint p9x-accent-title" style="font-size:0.7rem;line-height:1.1;" title="Hora estimada con variación aleatoria para hoy">Hoy ~${esc(s.effectiveTime)}</span>`
        : '';
      const chOptions = channels.map((c) => `<option value="${esc(c.id)}" ${s.account === c.id ? 'selected' : ''}>${esc(c.channelName || c.id)}</option>`).join('');
      const hasMatch = channels.some((c) => c.id === s.account);
      const extraOpt = !hasMatch && s.account ? `<option value="${esc(s.account)}" selected>${esc(s.account)}</option>` : '';
      const rowNum = idx + 1;
      const timeId = `ksSlotTime_${idx}`;
      const accId = `ksSlotAccount_${idx}`;
      const tplId = `ksSlotTemplate_${idx}`;
      return `
      <div class="ks-sched-row" data-idx="${idx}">
        <label class="checkbox-container" style="margin:0;" title="Activar horario ${rowNum}">
          <input type="checkbox" class="ks-slot-enabled" aria-label="Activar horario ${rowNum}" ${s.enabled !== false ? 'checked' : ''} />
        </label>
        <div style="display:flex;flex-direction:column;gap:2px;">
          <label for="${timeId}" class="sr-only">Hora del envío ${rowNum}</label>
          <input id="${timeId}" type="time" class="ks-slot-time" aria-label="Hora del envío ${rowNum}" value="${esc(s.time || '13:30')}" />
          ${effBadge}
        </div>
        <div>
          <label for="${accId}" class="sr-only">Canal del envío ${rowNum}</label>
          <select id="${accId}" class="ks-slot-account" aria-label="Canal del envío ${rowNum}">
            ${chOptions}${extraOpt}
          </select>
        </div>
        <div>
          <label for="${tplId}" class="sr-only">Plantilla del envío ${rowNum}</label>
          <select id="${tplId}" class="ks-slot-template" aria-label="Plantilla del envío ${rowNum}">
            <option value="">Plantilla Auto</option>
            ${templates.map((t) => `<option value="${esc(t.id)}" ${s.template === t.id ? 'selected' : ''}>${esc(t.label)}</option>`).join('')}
          </select>
        </div>
        <button type="button" class="btn btn-sm btn-danger-sm ks-remove-slot-btn" data-idx="${idx}" aria-label="Quitar hora ${rowNum}">Quitar hora</button>
      </div>
    `;
    }).join('');
  }

  function renderGoogleAppBox() {
    const app = ksState?.googleApp || {};
    const badge = el('ksGoogleAppBadge');
    if (badge) {
      badge.className = `tag ${app.configured ? 'tag-accent' : ''}`;
      badge.textContent = app.configured
        ? `App Lista (${app.clientIdMasked || 'OAuth'})`
        : 'Paso 1 pendiente';
    }
    const clrBtn = el('ksClearGoogleAppBtn');
    if (clrBtn) clrBtn.style.display = app.configured ? '' : 'none';
    const cidInp = el('ksGoogleAppCid');
    if (cidInp && !cidInp.value) {
      cidInp.placeholder = app.configured ? `${app.clientIdMasked} (guardado)` : 'xxxx.apps.googleusercontent.com';
    }
    const csecInp = el('ksGoogleAppCsec');
    if (csecInp && !csecInp.value) {
      csecInp.placeholder = app.hasClientSecret ? 'Guardado (vacío = conservar)' : 'GOCSPX-...';
    }
  }

  function renderOAuthChannels(force = false) {
    renderGoogleAppBox();
    const box = el('ksOAuthChannelsBox');
    if (!box || !ksState) return;
    const activeEl = document.activeElement;
    if (!force && activeEl && box.contains(activeEl) && ['INPUT', 'TEXTAREA', 'SELECT'].includes(activeEl.tagName)) {
      return;
    }
    const channels = Array.isArray(ksState.channels) ? ksState.channels : [];
    const hasApp = Boolean(ksState.googleApp?.configured);
    const sig = `${hasApp ? 1 : 0}|${Array.from(openCallbackChannels).join(',')}|` + channels.map((c) =>
      `${c.id}:${c.connected}:${c.oauthExpired}:${c.lastOAuthError || ''}:${c.quotaBlocked}:${c.quotaBlockedUntil || ''}:${c.lastQuotaError || ''}:${c.hasZendriverCookies}:${c.zendriverCookieCount || 0}:${c.zendriverUpdatedAt || ''}:${c.youtubeTitle || ''}:${c.subscriberCount ?? ''}`
    ).join('|');
    if (!force && sig === lastOAuthSig) return;
    lastOAuthSig = sig;

    box.innerHTML = channels.map((ch) => {
      const canStart = hasApp || (ch.clientIdMasked && ch.hasClientSecret);
      const ytMeta = ch.youtubeTitle
        ? `<div class="hint" style="margin-top:4px;">YouTube real: <strong>${esc(ch.youtubeTitle)}</strong>${ch.youtubeHandle ? ` (${esc(ch.youtubeHandle)})` : ''}${ch.subscriberCount !== null && ch.subscriberCount !== undefined ? ` · ${Number(ch.subscriberCount).toLocaleString()} subs` : ''}</div>`
        : '';
      const isCbOpen = openCallbackChannels.has(ch.id);
      const isOAuthLive = ch.connected && !ch.oauthExpired;
      const badgeText = isOAuthLive
        ? 'OAuth2 Activo'
        : (ch.hasZendriverCookies
          ? 'Respaldo Zendriver Activo'
          : (ch.oauthExpired ? 'OAuth Expirado (7d)' : 'Sin conectar (simulación)'));
      const badgeStyle = isOAuthLive
        ? ''
        : (ch.hasZendriverCookies
          ? 'background:var(--studio-info-bg);color:var(--studio-info);border:1px solid var(--studio-info-border);'
          : (ch.oauthExpired
            ? 'background:var(--studio-danger-bg);color:var(--studio-danger);border:1px solid var(--studio-danger-border);'
            : ''));
      const errBanner = (ch.oauthExpired || ch.lastOAuthError)
        ? `<div class="error-text ks-wrap-text" style="margin-top:6px;font-size:0.76rem;">⚠️ ${esc(ch.lastOAuthError || 'Token OAuth expirado (Google Testing 7d). Reconecta con Google o guarda cookies de respaldo Zendriver.')}</div>`
        : '';
      const quotaBanner = ch.quotaBlocked
        ? `<div class="hint ks-wrap-text" style="margin-top:6px;color:var(--studio-warn);font-size:0.76rem;display:flex;align-items:center;justify-content:space-between;gap:8px;flex-wrap:wrap;">
            <span>🛑 Circuit Breaker de cuota activo hasta ${esc(fmtDateShort(ch.quotaBlockedUntil))} (${esc(ch.lastQuotaError || 'límite diario YouTube API')}).</span>
            <button type="button" class="btn btn-sm btn-neutral-sm ks-oa-reset-quota" data-channel="${esc(ch.id)}">Reiniciar Cuota</button>
          </div>`
        : '';
      const zdUpdatedTxt = ch.zendriverUpdatedAt ? ` · act. ${fmtDateShort(ch.zendriverUpdatedAt)}` : '';
      return `
      <div class="ks-oauth-card">
        <div class="ks-oauth-head">
          <div>
            <strong>${esc(ch.channelName)}</strong>
            <span class="hint" style="margin-left:6px;">${esc(ch.niche)} · ${esc(ch.voice)}</span>
            ${ytMeta}
          </div>
          <span class="tag ${isOAuthLive ? 'tag-accent' : ''}" style="${badgeStyle}">${badgeText}</span>
        </div>
        ${errBanner}
        ${quotaBanner}

        <div class="inline-actions-row" style="gap:6px;flex-wrap:wrap;margin-top:8px;">
          <button type="button" class="btn btn-sm btn-primary ks-oa-start" data-channel="${esc(ch.id)}" ${!canStart ? 'disabled title="Primero guarda client_secret.json o Client ID + Secret en el Paso 1"' : ''}>
            ${ch.oauthExpired ? 'Renovar OAuth Google' : (ch.connected ? 'Reconectar con Google' : 'Conectar con Google')}
          </button>
          ${ch.connected ? `<button type="button" class="btn btn-sm btn-accent-sm ks-oa-verify" data-channel="${esc(ch.id)}">Verificar</button>` : ''}
          ${ch.connected ? `<button type="button" class="btn btn-sm btn-danger-sm ks-oa-clear" data-channel="${esc(ch.id)}">Desconectar</button>` : ''}
        </div>

        <div class="ks-oa-callback-box sl-redirect-box" style="display:${isCbOpen ? 'block' : 'none'};margin-top:8px;">
          <label>Si tras autorizar en Google la pestaña mostró <code>127.0.0.1</code> sin cargar (normal si accedes desde otra PC), copia la URL completa de esa barra y pégala aquí:</label>
          <div class="inline-actions-row" style="gap:6px;">
            <input type="text" class="ks-oa-callback-url" placeholder="http://127.0.0.1:9090/oauth/youtube/callback?state=...&code=..." style="flex:1;min-width:200px;" />
            <button type="button" class="btn btn-sm btn-primary ks-oa-exchange" data-channel="${esc(ch.id)}">Completar Conexión</button>
          </div>
        </div>

        <details class="adv-drawer" style="margin-top:8px;">
          <summary>${ch.hasZendriverCookies ? `Respaldo Zendriver listo (${Number(ch.zendriverCookieCount || 0)} cookies${esc(zdUpdatedTxt)})` : 'Respaldo sin OAuth (Cookies YouTube Studio · Zendriver)'}</summary>
          <div class="adv-drawer-body ks-zd-form" data-channel="${esc(ch.id)}">
            <div class="hint" style="margin-bottom:6px;font-size:0.75rem;">
              Si el token OAuth caduca cada 7 días, pega aquí las cookies exportadas de <code>studio.youtube.com</code> (JSON de Cookie-Editor o header <code>SID=...; SAPISID=...</code>) para que publique automáticamente vía Zendriver.
            </div>
            <textarea class="ks-zd-cookies-inp" rows="3" placeholder='[{"name":"SID","value":"...","domain":".youtube.com"}, ...]' style="width:100%;font-family:var(--font-mono);font-size:11px;padding:6px;border-radius:6px;"></textarea>
            <div class="inline-actions-row" style="justify-content:flex-end;gap:6px;margin-top:6px;">
              ${ch.hasZendriverCookies ? `<button type="button" class="btn btn-sm btn-accent-sm ks-zd-verify" data-channel="${esc(ch.id)}">Probar Sesión</button>` : ''}
              ${ch.hasZendriverCookies ? `<button type="button" class="btn btn-sm btn-danger-sm ks-zd-del" data-channel="${esc(ch.id)}">Quitar Cookies</button>` : ''}
              <button type="button" class="btn btn-sm btn-primary ks-zd-save" data-channel="${esc(ch.id)}">Guardar Cookies</button>
            </div>
          </div>
        </details>

        <details class="adv-drawer" style="margin-top:8px;">
          <summary>${ch.connected ? `Modo manual / claves (${esc(ch.clientIdMasked)})` : 'Configuración manual avanzada (Refresh Token)'}</summary>
          <div class="adv-drawer-body ks-oauth-form" data-channel="${esc(ch.id)}">
            <div class="form-row">
              <div class="form-group col-half">
                <label>Client ID</label>
                <input type="text" class="ks-oa-cid" placeholder="${ch.clientIdMasked || 'xxxx.apps.googleusercontent.com'}" />
              </div>
              <div class="form-group col-half">
                <label>Client Secret</label>
                <input type="password" class="ks-oa-csec" placeholder="${ch.hasClientSecret ? 'Guardado (vacío = conservar)' : 'GOCSPX-...'}" />
              </div>
            </div>
            <div class="form-group">
              <label>Refresh Token de YouTube</label>
              <input type="password" class="ks-oa-rtok" placeholder="${ch.hasRefreshToken ? 'Guardado (vacío = conservar)' : '1//0g...'}" />
            </div>
            <div class="inline-actions-row" style="justify-content:flex-end;gap:6px;">
              ${ch.connected ? `<button type="button" class="btn btn-sm btn-danger-sm ks-oa-clear" data-channel="${esc(ch.id)}">Desconectar</button>` : ''}
              <button type="button" class="btn btn-sm btn-primary ks-oa-save" data-channel="${esc(ch.id)}">Guardar Claves</button>
            </div>
          </div>
        </details>
      </div>`;
    }).join('');
  }

  function renderChart() {
    const canvas = el('ksChannelChart');
    if (!canvas || !window.Chart || !ksState) return;
    const stats = ksState.accountStats || {};
    const tplStats = ksState.templateStats || {};
    const chList = getChannelList();
    const chIds = Array.from(new Set([...chList.map((c) => c.id), ...Object.keys(stats)]));
    const chPalette = [
      'rgba(239, 68, 68, 0.8)',
      'rgba(56, 189, 248, 0.8)',
      'rgba(192, 132, 252, 0.8)',
      'rgba(245, 158, 11, 0.8)'
    ];
    const chLabels = chIds.map((id) => {
      const found = chList.find((c) => c.id === id);
      return found?.channelName || id;
    });
    const chCounts = chIds.map((id) => Number(stats[id] || 0));
    const tplLabels = Object.keys(tplStats);
    const tplCounts = tplLabels.map((k) => Number(tplStats[k] || 0));

    const data = {
      labels: [...chLabels, ...tplLabels.map((t) => t.replace(/_/g, ' '))],
      datasets: [{
        label: 'Shorts Producidos',
        data: [...chCounts, ...tplCounts],
        backgroundColor: [
          ...chIds.map((_, i) => chPalette[i % chPalette.length]),
          ...tplLabels.map(() => 'rgba(34, 197, 94, 0.55)')
        ],
        borderRadius: 6
      }]
    };

    if (channelChart) {
      channelChart.data = data;
      channelChart.update('none');
      return;
    }

    const isLight = document.documentElement.dataset.theme === 'light';
    const tickColor = isLight ? '#334155' : '#94a3b8';
    const gridColor = isLight ? 'rgba(15, 23, 42, 0.08)' : 'rgba(148, 163, 184, 0.1)';
    const tipBg = isLight ? '#ffffff' : '#0f172a';
    const tipFg = isLight ? '#0f172a' : '#f8fafc';

    channelChart = new window.Chart(canvas.getContext('2d'), {
      type: 'bar',
      data,
      options: {
        responsive: true,
        maintainAspectRatio: false,
        plugins: {
          legend: { display: false },
          tooltip: {
            backgroundColor: tipBg,
            titleColor: tipFg,
            bodyColor: tickColor,
            borderColor: 'rgba(148,163,184,0.3)',
            borderWidth: 1
          }
        },
        scales: {
          x: {
            ticks: { color: tickColor, font: { size: 11 } },
            grid: { display: false }
          },
          y: {
            beginAtZero: true,
            ticks: { color: tickColor, precision: 0 },
            grid: { color: gridColor }
          }
        }
      }
    });
  }

  window.addEventListener('p9x:themechange', () => {
    if (channelChart) {
      try { channelChart.destroy(); } catch {}
      channelChart = null;
      renderChart();
    }
  });

  function _videoStatusMeta(v) {
    const raw = String(v.status || v.uploadStatus || '').toLowerCase();
    const ytId = String(v.youtubeVideoId || '');
    const isRealPublished = (raw === 'success' || raw === 'published') && ytId && !ytId.startsWith('simulated') && !ytId.startsWith('oauth_expired') && !ytId.startsWith('local_');
    if (isRealPublished) return { label: 'Publicado ✓', cls: 'is-ok', published: true, ytId };
    if (raw === 'quota_exceeded') return { label: 'Cuota pausada', cls: 'is-warn', published: false, ytId: '' };
    if (raw === 'oauth_expired' || ytId.startsWith('oauth_expired')) return { label: 'OAuth expirado', cls: 'is-err', published: false, ytId: '' };
    if (raw === 'simulated' || ytId.startsWith('simulated')) return { label: 'Pendiente (simulado)', cls: 'is-warn', published: false, ytId: '' };
    if (raw === 'local_only') return { label: 'Solo local', cls: 'is-neutral', published: false, ytId: '' };
    if (raw === 'error' || raw === 'qa_rejected') return { label: 'Error', cls: 'is-err', published: false, ytId: '' };
    return { label: raw || 'Listo', cls: 'is-neutral', published: false, ytId: '' };
  }

  function renderVideosGallery(force = false) {
    const grid = el('ksVideosGrid');
    const countEl = el('ksVideosCount');
    if (!grid || !ksState) return;
    const allVideos = Array.isArray(ksState.videos) ? ksState.videos : [];
    if (countEl) countEl.textContent = String(allVideos.length);

    const chFilter = (el('ksVideosFilterChannel')?.value || '').trim().toLowerCase();
    const stFilter = (el('ksVideosFilterStatus')?.value || '').trim().toLowerCase();
    const videos = allVideos.filter((v) => {
      if (chFilter && String(v.account || '').toLowerCase() !== chFilter) return false;
      const sm = _videoStatusMeta(v);
      if (stFilter === 'published' && !sm.published) return false;
      if (stFilter === 'pending' && sm.published) return false;
      return true;
    });

    // No interrumpir si hay un <video> reproduciéndose, el usuario edita un campo o tiene abierto el drawer de metadatos
    const hasPlaying = Array.from(grid.querySelectorAll('video')).some((vid) => !vid.paused && !vid.ended);
    const activeEl = document.activeElement;
    const activeTag = activeEl?.tagName || '';
    const isEditingField = Boolean(activeEl && grid.contains(activeEl) && (activeTag === 'INPUT' || activeTag === 'TEXTAREA' || activeTag === 'SELECT'));
    const hasOpenDrawer = Boolean(grid.querySelector('details.ks-vid-meta-drawer[open]'));
    const sig = `${chFilter}:${stFilter}|` + videos.slice(0, 24).map((v) => `${v.filename}:${v.status || v.uploadStatus || ''}:${v.youtubeVideoId || ''}:${v.sizeMb}:${v.vlmScore ?? ''}:${v.thumbUrl || ''}`).join('|');
    if (!force && (hasPlaying || isEditingField || hasOpenDrawer || (sig && sig === lastVideosSig))) return;
    lastVideosSig = sig;

    if (videos.length === 0) {
      if (allVideos.length === 0) {
        grid.innerHTML = `
          <div class="empty-state" style="grid-column:1/-1;padding:18px;display:flex;flex-direction:column;align-items:center;gap:10px;">
            <p style="margin:0;">Aún no hay Shorts en tu biblioteca.</p>
            <button type="button" id="ksCreateFirstShortBtn" class="btn btn-sm btn-primary">Crear primer Short</button>
          </div>
        `;
        el('ksCreateFirstShortBtn')?.addEventListener('click', () => {
          setActiveSubView('overview');
          const prodBtn = el('ksProduceNowBtn');
          prodBtn?.scrollIntoView?.({ block: 'center', behavior: 'smooth' });
          prodBtn?.focus?.();
        });
      } else {
        grid.innerHTML = '<div class="hint" style="padding:12px;">Ningún Short coincide con los filtros seleccionados.</div>';
      }
      return;
    }

    const recentSimCount = allVideos.slice(0, 5).filter((v) => {
      const st = String(v.status || v.uploadStatus || '').toLowerCase();
      return st === 'simulated' || String(v.youtubeVideoId || '').startsWith('simulated');
    }).length;
    const simBanner = recentSimCount >= 2
      ? '<div class="error-text ks-wrap-text" style="grid-column:1/-1;padding:10px 12px;border-radius:8px;border:1px solid rgba(239,68,68,0.4);background:rgba(239,68,68,0.1);">Aviso: los últimos Shorts se marcaron como <strong>simulated</strong> (no se subieron a YouTube) porque el token OAuth de Google caducó. Reconecta los canales en la pestaña "Canales de YouTube".</div>'
      : '';

    const chList = getChannelList();
    grid.innerHTML = simBanner + videos.slice(0, 24).map((v) => {
      const sm = _videoStatusMeta(v);
      const videoUrl = v.url || v.videoUrl || '';
      const thumbUrl = String(v.thumbUrl || '').trim();
      const posterAttr = thumbUrl ? ` poster="${esc(thumbUrl)}"` : '';
      const noThumbPlaceholder = thumbUrl
        ? ''
        : `<span class="ks-video-poster-placeholder" aria-hidden="true">MP4 9:16 · ${esc((v.account || 'YT').toUpperCase())}</span>`;
      const ytLink = sm.ytId
        ? `<a href="https://www.youtube.com/shorts/${encodeURIComponent(sm.ytId)}" target="_blank" rel="noopener" class="btn btn-sm btn-accent-sm" style="text-decoration:none;">YouTube ↗</a>`
        : '';
      const chOptions = chList
        .map((c) => `<option value="${esc(c.id)}" ${v.account === c.id ? 'selected' : ''}>${esc(c.channelName || c.id)}</option>`)
        .join('');
      const extraChOpt = v.account && !chList.some((c) => c.id === v.account)
        ? `<option value="${esc(v.account)}" selected>${esc(v.account)}</option>`
        : '';
      const revealHtml = v.revealText && v.revealText !== v.hookText
        ? `<div class="ks-video-reveal ks-wrap-text" title="${esc(v.revealText)}">Reveal: ${esc(v.revealText.slice(0, 110))}${v.revealText.length > 110 ? '…' : ''}</div>`
        : '';
      const descHtml = v.description
        ? `<div class="ks-video-desc ks-wrap-text" title="${esc(v.description)}">${esc(v.description.slice(0, 140))}${v.description.length > 140 ? '…' : ''}</div>`
        : '';
      const qaNoteHtml = v.qaNote
        ? `<div class="ks-video-qa-note ks-wrap-text">QA: ${esc(v.qaNote)}</div>`
        : '';
      const aiChip = v.aiUsed === true
        ? '<span class="tag tag-accent">IA</span>'
        : (v.aiUsed === false ? '<span class="tag">Curado</span>' : '');
      return `
      <article class="ks-video-card" data-file="${esc(v.filename)}">
        <div class="ks-video-player-wrap${thumbUrl ? '' : ' is-no-thumb'}">
          ${noThumbPlaceholder}
          <video controls preload="none" playsinline${posterAttr} src="${esc(videoUrl)}"></video>
        </div>
        <div class="ks-video-meta">
          <div style="display:flex;justify-content:space-between;align-items:center;gap:6px;flex-wrap:wrap;">
            <span class="ks-status-pill ${sm.cls}">${esc(sm.label)}</span>
            <span class="hint" style="font-size:0.72rem;">${esc(fmtDateShort(v.createdAt))}</span>
          </div>
          <div class="ks-video-title" title="${esc(v.title)}">${esc(v.title)}</div>
          <div class="ks-video-chips">
            <span class="tag">${esc((v.account || 'yt').toUpperCase())}</span>
            ${v.game ? `<span class="tag">${esc(v.game)}</span>` : ''}
            ${v.template ? `<span class="tag">${esc(String(v.template).replace(/_/g, ' '))}</span>` : ''}
            ${v.vlmScore !== null && v.vlmScore !== undefined && v.vlmScore !== '' ? `<span class="tag tag-accent">QA ${esc(v.vlmScore)}</span>` : ''}
            ${aiChip}
            <span class="tag">${esc(v.sizeMb)} MB</span>
          </div>
          ${v.hookText ? `<div class="hint ks-wrap-text" style="font-size:11px;margin-top:2px;opacity:0.9;">🎙️ ${esc(v.hookText.slice(0, 110))}${v.hookText.length > 110 ? '…' : ''}</div>` : ''}
          ${revealHtml}
          ${descHtml}
          ${qaNoteHtml}
          <div class="ks-video-actions" style="flex-wrap:wrap;">
            <input type="text" class="ks-vid-title-inp" value="${esc(v.title)}" maxlength="100" aria-label="Título para YouTube" style="width:100%;font-size:12px;padding:4px 8px;margin-bottom:4px;" />
            <select class="ks-vid-upload-ch" data-file="${esc(v.filename)}" aria-label="Canal YouTube destino">
              ${chOptions}${extraChOpt}
            </select>
            <button type="button" class="btn btn-sm ${sm.published ? 'btn-neutral-sm' : 'btn-primary'} ks-vid-upload-btn" data-file="${esc(v.filename)}">${sm.published ? 'Re-subir' : 'Subir'}</button>
            ${ytLink}
            <a href="${esc(videoUrl)}" download="${esc(v.filename)}" class="btn btn-sm btn-neutral-sm" style="text-decoration:none;">MP4</a>
            <button type="button" class="btn btn-sm btn-danger-sm ks-vid-del-btn" data-file="${esc(v.filename)}" title="Borrar MP4" aria-label="Borrar MP4">✕</button>
          </div>
          <details class="adv-drawer ks-vid-meta-drawer">
            <summary>Opciones de subida (privacidad, descripción, tags)</summary>
            <div class="adv-drawer-body ks-vid-meta-fields">
              <label>
                <span>Privacidad</span>
                <select class="ks-vid-privacy-sel" aria-label="Privacidad YouTube">
                  <option value="public" selected>Público</option>
                  <option value="unlisted">Oculto (Unlisted)</option>
                  <option value="private">Privado</option>
                </select>
              </label>
              <label>
                <span>Descripción</span>
                <textarea class="ks-vid-desc-inp" rows="2" maxlength="4000" placeholder="Descripción opcional del Short...">${esc(v.description || '')}</textarea>
              </label>
              <label>
                <span>Tags (separados por coma)</span>
                <input type="text" class="ks-vid-tags-inp" placeholder="shorts, gaming, roblox" />
              </label>
              <label>
                <span>Comentario fijado (opcional)</span>
                <input type="text" class="ks-vid-comment-inp" maxlength="500" placeholder="¿Qué personaje ganó para ti?" />
              </label>
            </div>
          </details>
        </div>
      </article>
    `;
    }).join('');
  }

  function renderLogs() {
    const feed = el('ksLogsFeed');
    if (!feed || !ksState) return;
    const logs = Array.isArray(ksState.logs) ? ksState.logs : [];
    if (logs.length === 0) {
      feed.innerHTML = '<div class="hint" style="padding:8px;">Los logs de generación de Kids Shorts aparecerán aquí en tiempo real.</div>';
      return;
    }
    feed.innerHTML = logs.slice(0, 30).map((l) => `
      <div class="activity-row lvl-${esc(l.level || 'info')}">
        <span class="act-time">${esc(fmtDateShort(l.ts))}</span>
        <span class="act-msg">${esc(l.message)}</span>
      </div>
    `).join('');
  }

  let ksAnalytics = null;

  function renderYoutubeAnalytics() {
    const chBox = el('ksAnalyticsChannelsGrid');
    const vList = el('ksAnalyticsVideosList');
    const totalsEl = el('ksAnalyticsTotals');
    if (!chBox || !vList) return;
    if (!ksAnalytics || !Array.isArray(ksAnalytics.channels)) {
      chBox.innerHTML = '<div class="hint" style="padding:8px;">Pulsa "Actualizar" para cargar vistas, likes y comentarios de tus canales.</div>';
      vList.innerHTML = '';
      return;
    }
    const fmt = (n) => Number(n || 0).toLocaleString();
    if (totalsEl && ksAnalytics.totals) {
      const t = ksAnalytics.totals;
      const syncTag = ksAnalytics.fetchedAt
        ? ` · ${ksAnalytics.fromCache ? 'caché' : 'en vivo'} ${fmtDateShort(ksAnalytics.fetchedAt)}`
        : '';
      totalsEl.textContent = `Total: ${fmt(t.subscribers)} subs · ${fmt(t.views)} vistas · ${fmt(t.likes)} likes · ${fmt(t.comments)} comentarios (${fmt(t.videos)} Shorts)${syncTag}`;
    }
    chBox.innerHTML = ksAnalytics.channels.map((c) => {
      const eng = c.engagementRate !== undefined
        ? Number(c.engagementRate).toFixed(2)
        : (c.totalViews > 0 ? (((Number(c.totalLikes || 0) + Number(c.totalComments || 0)) / Number(c.totalViews)) * 100).toFixed(2) : '0.00');
      const topHtml = c.topVideo
        ? `<div class="hint" style="font-size:0.72rem;margin-top:7px;white-space:nowrap;overflow:hidden;text-overflow:ellipsis;" title="${esc(c.topVideo.title)}">🏆 Top: <strong>${fmt(c.topVideo.views)}</strong> · ${esc(c.topVideo.title)}</div>`
        : '';
      return `
      <div class="ks-analytics-card">
        <div style="display:flex;justify-content:space-between;align-items:center;gap:6px;">
          <strong style="font-size:0.9rem;">${esc(c.name || c.id)}</strong>
          <span class="tag tag-accent">${fmt(c.subscribers)} subs</span>
        </div>
        <div class="hint" style="font-size:0.74rem;margin:2px 0 8px;">${esc(c.handle || c.id)} · Prom. <strong>${fmt(c.avgViews)}</strong>/Short · Eng. <strong>${eng}%</strong></div>
        <div class="ks-analytics-metrics">
          <div class="ks-analytics-metric"><span>Vistas</span><strong>${fmt(c.totalViews)}</strong></div>
          <div class="ks-analytics-metric"><span>Likes</span><strong>${fmt(c.totalLikes)}</strong></div>
          <div class="ks-analytics-metric"><span>Coments</span><strong>${fmt(c.totalComments)}</strong></div>
        </div>
        ${topHtml}
      </div>
    `;
    }).join('');

    const filterCh = (el('ksAnalyticsChannelFilter')?.value || '').trim().toLowerCase();
    const sortMode = (el('ksAnalyticsSort')?.value || 'views').trim().toLowerCase();
    const allVids = [];
    ksAnalytics.channels.forEach((c) => {
      if (filterCh && c.id !== filterCh) return;
      (c.videos || []).forEach((v) => allVids.push({ ...v, channelId: c.id, channelName: c.name || c.id }));
    });
    if (sortMode === 'recent') {
      allVids.sort((a, b) => String(b.publishedAt || '').localeCompare(String(a.publishedAt || '')) || (Number(b.views) || 0) - (Number(a.views) || 0));
    } else {
      allVids.sort((a, b) => (Number(b.views) || 0) - (Number(a.views) || 0));
    }

    if (!allVids.length) {
      vList.innerHTML = '<div class="hint" style="padding:8px;">Sin videos encontrados para este filtro.</div>';
      return;
    }
    vList.innerHTML = allVids.slice(0, 20).map((v) => `
      <div class="ks-analytics-row">
        <div style="min-width:0;flex:1;">
          <div style="font-size:0.83rem;font-weight:600;white-space:nowrap;overflow:hidden;text-overflow:ellipsis;" title="${esc(v.title)}">
            <span class="tag" style="margin-right:5px;">${esc(v.channelId.toUpperCase())}</span>${esc(v.title || v.id)}
          </div>
          <div class="hint" style="font-size:0.74rem;margin-top:3px;">
            <strong>${fmt(v.views)}</strong> vistas · <strong>${fmt(v.likes)}</strong> likes · <strong>${fmt(v.comments)}</strong> comentarios ${v.publishedAt ? `· ${esc(v.publishedAt)}` : ''}
          </div>
        </div>
        <a href="${esc(v.url)}" target="_blank" rel="noopener" class="btn btn-sm btn-neutral-sm" style="text-decoration:none;flex-shrink:0;">Ver ↗</a>
      </div>
    `).join('');
  }

  async function loadYoutubeAnalytics(forceRefresh = false) {
    const btn = el('ksRefreshAnalyticsBtn');
    const prevHtml = btn ? btn.innerHTML : '';
    if (btn) {
      btn.disabled = true;
      if (forceRefresh) btn.textContent = 'Actualizando...';
    }
    try {
      const res = await deps.apiJson(`/api/kids-shorts/analytics${forceRefresh ? '?refresh=1' : ''}`);
      const payload = Array.isArray(res?.channels)
        ? res
        : (res?.analytics && Array.isArray(res.analytics.channels) ? { ...res.analytics, fromCache: res.fromCache, fetchedAt: res.fetchedAt } : null);
      if (payload) {
        ksAnalytics = payload;
        renderYoutubeAnalytics();
        if (forceRefresh) {
          deps.notify?.('Analítica de YouTube actualizada.');
        }
      }
    } catch (err) {
      const chBox = el('ksAnalyticsChannelsGrid');
      if (chBox) chBox.innerHTML = `<div class="hint ks-wrap-text">Error cargando analítica: ${esc(err.message)}</div>`;
      if (forceRefresh) {
        deps.notify?.(err.message || 'Error actualizando analítica YouTube', true);
      }
    } finally {
      if (btn) {
        btn.disabled = false;
        if (forceRefresh && prevHtml) btn.innerHTML = prevHtml;
      }
    }
  }

  async function loadTrendingCharacters() {
    if (trendingRequest || !deps || !ksState) return;
    trendingError = '';
    trendingRequest = deps.apiJson('/api/kids-shorts/trending-characters');
    renderTrendingCharacters();
    try {
      const catalog = await trendingRequest;
      ksState = { ...ksState, trendingCharacters: catalog };
    } catch (error) {
      trendingError = error.message;
    } finally {
      trendingRequest = null;
      renderTrendingCharacters();
    }
  }

  function renderTrendingCharacters() {
    const listEl = el('ksTrendingCharsList');
    const metaEl = el('ksTrendingMeta');
    const syncBtn = el('ksSyncTrendingBtn');
    if (!listEl || !ksState) return;

    const tr = ksState.trendingCharacters || {};
    if (syncBtn) {
      syncBtn.disabled = Boolean(tr.isSyncing);
      syncBtn.textContent = tr.isSyncing ? 'Analizando YouTube...' : 'Actualizar Tendencias YouTube';
    }
    if (metaEl) {
      if (trendingRequest) {
        metaEl.textContent = 'Cargando catálogo…';
      } else if (trendingError) {
        metaEl.textContent = trendingError;
      } else if (tr.available && tr.updatedAt) {
        metaEl.textContent = `Actualizado: ${fmtDateShort(tr.updatedAt)} · ${tr.scrapedVideosCount || 0} Shorts analizados · ${tr.installedCount || 0}/${tr.totalCatalogCount || 0} personajes instalados`;
      } else {
        metaEl.textContent = 'El catálogo se actualiza al consultar tendencias de YouTube.';
      }
    }

    const filterCh = (el('ksTrendingChannelFilter')?.value || '').trim().toLowerCase();
    const chars = Array.isArray(tr.characters) ? tr.characters : [];
    const filtered = filterCh ? chars.filter((c) => String(c.channel || '').toLowerCase() === filterCh) : chars;

    if (!filtered.length) {
      listEl.innerHTML = '<div class="hint" style="padding:8px;">Pulsa "Actualizar Tendencias YouTube" para detectar los personajes más virales y descargar los que falten.</div>';
      return;
    }

    const fmt = (n) => Number(n || 0).toLocaleString();
    listEl.innerHTML = filtered.slice(0, 32).map((c) => `
      <div class="ks-char-card">
        <div style="display:flex;justify-content:space-between;align-items:center;gap:6px;">
          <strong style="font-size:0.83rem;white-space:nowrap;overflow:hidden;text-overflow:ellipsis;">#${c.rank || '-'} ${esc(c.name)}</strong>
          <span class="tag ${c.installed ? 'tag-accent' : ''}" style="font-size:0.68rem;">${c.installed ? 'Instalado' : 'Disponible'}</span>
        </div>
        <div class="hint" style="font-size:0.72rem;">
          ${esc(c.game)} · <strong>${esc(String(c.channel || '').toUpperCase())}</strong> · Score <strong>${Number(c.score || 0).toFixed(1)}</strong> (${fmt(c.totalViews)} vistas)
        </div>
        <div style="display:flex;justify-content:flex-end;gap:6px;margin-top:2px;">
          ${!c.installed && c.canDownload ? `<button type="button" class="btn btn-sm btn-primary ks-dl-char-btn" data-char-id="${esc(c.id)}">Descargar PNG</button>` : ''}
        </div>
      </div>
    `).join('');
  }

  function renderAll() {
    if (!ksState) return;
    renderSelectsOnce();
    renderKpisAndStatus();
    renderScheduleEditor();
    renderOAuthChannels();
    renderTrendingCharacters();
    renderChart();
    renderVideosGallery();
    renderLogs();
  }

  function collectScheduleFromDom() {
    const rows = document.querySelectorAll('#ksScheduleList .ks-sched-row');
    return Array.from(rows).map((row) => ({
      enabled: Boolean(row.querySelector('.ks-slot-enabled')?.checked),
      time: row.querySelector('.ks-slot-time')?.value || '13:30',
      account: row.querySelector('.ks-slot-account')?.value || 'hades',
      template: row.querySelector('.ks-slot-template')?.value || ''
    }));
  }

  function bindEvents() {
    if (bound) return;
    bound = true;

    try {
      const savedSub = localStorage.getItem('p9x_ks_subtab');
      if (savedSub) setActiveSubView(savedSub);
    } catch {}

    el('ksSubNav')?.addEventListener('click', (e) => {
      const btn = e.target.closest('.ks-subtab');
      if (!btn || !btn.dataset.ksView) return;
      setActiveSubView(btn.dataset.ksView);
      if (btn.dataset.ksView === 'radar') loadTrendingCharacters();
    });

    el('ksProduceAccount')?.addEventListener('change', () => renderCharacterSelect());

    async function triggerShortsProduce({ forceNoUpload = null } = {}) {
      const account = el('ksProduceAccount')?.value || 'rotate';
      const template = el('ksProduceTemplate')?.value || '';
      const character = el('ksProduceCharacter')?.value || '';
      const noUpload = forceNoUpload !== null ? Boolean(forceNoUpload) : Boolean(el('ksProduceNoUpload')?.checked);
      try {
        const res = await deps.apiJson('/api/kids-shorts/produce', {
          method: 'POST',
          headers: { 'Content-Type': 'application/json' },
          body: JSON.stringify({ account, template, character, noUpload })
        });
        applyApiStateResponse(res);
        renderAll();
        deps.notify?.(noUpload
          ? `Producción local iniciada (sin publicar) para: ${(res.job?.queue || [account]).join(', ')}.`
          : `Producción y publicación iniciada para: ${(res.job?.queue || [account]).join(', ')}.`);
      } catch (err) {
        deps.notify?.(err.message, true);
      }
    }

    el('ksProduceOnlyBtn')?.addEventListener('click', () => triggerShortsProduce({ forceNoUpload: true }));
    el('ksProduceNowBtn')?.addEventListener('click', () => triggerShortsProduce({ forceNoUpload: null }));

    el('ksDiscardSettingsBtn')?.addEventListener('click', () => {
      scheduleDirty = false;
      renderAll();
      deps.notify?.('Cambios de programación descartados.');
    });

    el('ksCancelProduceBtn')?.addEventListener('click', async () => {
      const btn = el('ksCancelProduceBtn');
      if (btn) {
        btn.disabled = true;
        btn.textContent = 'Cancelando...';
      }
      try {
        const res = await deps.apiJson('/api/kids-shorts/cancel', { method: 'POST' });
        applyApiStateResponse(res);
        lastVideosSig = '';
        renderAll();
        const msg = res.result?.message || res.message || 'Producción cancelada limpiamente.';
        deps.notify?.(msg);
      } catch (err) {
        deps.notify?.(err.message || 'No se pudo cancelar la producción.', true);
        if (btn) {
          btn.disabled = false;
          btn.textContent = 'Cancelar producción';
        }
      }
    });

    el('ksRefreshAnalyticsBtn')?.addEventListener('click', () => loadYoutubeAnalytics(true));
    el('ksAnalyticsChannelFilter')?.addEventListener('change', () => renderYoutubeAnalytics());
    el('ksAnalyticsSort')?.addEventListener('change', () => renderYoutubeAnalytics());
    el('ksVideosFilterChannel')?.addEventListener('change', () => renderVideosGallery(true));
    el('ksVideosFilterStatus')?.addEventListener('change', () => renderVideosGallery(true));

    el('ksTrendingChannelFilter')?.addEventListener('change', () => renderTrendingCharacters());

    el('ksSyncTrendingBtn')?.addEventListener('click', async () => {
      const btn = el('ksSyncTrendingBtn');
      if (btn) {
        btn.disabled = true;
        btn.textContent = 'Analizando YouTube...';
      }
      try {
        const res = await deps.apiJson('/api/kids-shorts/trending-characters/sync', {
          method: 'POST',
          headers: { 'Content-Type': 'application/json' },
          body: JSON.stringify({ downloadTop: 3 })
        });
        trendingError = '';
        ksState = res;
        renderAll();
        const dlCount = (res.result?.downloaded || []).filter((d) => d && d.ok).length;
        deps.notify?.(`Radar semanal actualizado (${res.result?.scrapedVideosCount || 0} Shorts)${dlCount ? ` · +${dlCount} personaje(s) nuevo(s)` : ''}.`);
      } catch (err) {
        deps.notify?.(err.message || 'Error actualizando tendencias YouTube', true);
      } finally {
        if (btn) {
          btn.disabled = false;
          btn.textContent = 'Actualizar Tendencias YouTube';
        }
      }
    });

    el('ksTrendingCharsList')?.addEventListener('click', async (e) => {
      const dlBtn = e.target.closest('.ks-dl-char-btn');
      if (!dlBtn) return;
      const charId = dlBtn.dataset.charId;
      if (!charId) return;
      dlBtn.disabled = true;
      dlBtn.textContent = 'Descargando...';
      try {
        const res = await deps.apiJson('/api/kids-shorts/characters/download', {
          method: 'POST',
          headers: { 'Content-Type': 'application/json' },
          body: JSON.stringify({ id: charId })
        });
        ksState = res;
        renderAll();
        deps.notify?.(`Personaje '${res.result?.name || charId}' descargado y listo.`);
      } catch (err) {
        deps.notify?.(err.message || 'Error descargando personaje', true);
        dlBtn.disabled = false;
        dlBtn.textContent = 'Descargar PNG';
      }
    });

    el('ksDownloadCustomCharBtn')?.addEventListener('click', async () => {
      const btn = el('ksDownloadCustomCharBtn');
      const id = el('ksCustomCharId')?.value?.trim() || '';
      const name = el('ksCustomCharName')?.value?.trim() || '';
      const game = el('ksCustomCharGame')?.value?.trim() || '';
      const channel = el('ksCustomCharChannel')?.value || 'hades';
      const url = el('ksCustomCharUrl')?.value?.trim() || '';
      if (!id || !url) {
        deps.notify?.('Indica al menos el ID y la URL PNG transparente del personaje.', true);
        return;
      }
      if (btn) {
        btn.disabled = true;
        btn.textContent = 'Descargando...';
      }
      try {
        const res = await deps.apiJson('/api/kids-shorts/characters/download', {
          method: 'POST',
          headers: { 'Content-Type': 'application/json' },
          body: JSON.stringify({ id, name, game, channel, url, force: true })
        });
        ksState = res;
        if (el('ksCustomCharId')) el('ksCustomCharId').value = '';
        if (el('ksCustomCharName')) el('ksCustomCharName').value = '';
        if (el('ksCustomCharGame')) el('ksCustomCharGame').value = '';
        if (el('ksCustomCharUrl')) el('ksCustomCharUrl').value = '';
        renderAll();
        deps.notify?.(`Personaje '${res.result?.name || id}' descargado y agregado al canal ${channel}.`);
      } catch (err) {
        deps.notify?.(err.message || 'Error descargando personaje personalizado', true);
      } finally {
        if (btn) {
          btn.disabled = false;
          btn.textContent = 'Descargar y Registrar PNG';
        }
      }
    });
    loadYoutubeAnalytics(false);

    el('ksUploadPendingBtn')?.addEventListener('click', async () => {
      const btn = el('ksUploadPendingBtn');
      if (!btn) return;
      btn.disabled = true;
      btn.textContent = 'Subiendo lote...';
      try {
        const res = await deps.apiJson('/api/kids-shorts/upload-pending', {
          method: 'POST',
          headers: { 'Content-Type': 'application/json' },
          body: JSON.stringify({ maxCount: 6 })
        });
        ksState = res;
        lastVideosSig = '';
        renderAll();
        const r = res.result || {};
        const skipTxt = r.skipped ? `, ${r.skipped} omitido(s) por OAuth expirado` : '';
        deps.notify?.(
          `Lote YouTube: ${r.uploaded || 0} subido(s)${skipTxt}${r.failed ? `, ${r.failed} error(es)` : ''}.`,
          Boolean((r.failed || r.skipped) && !r.uploaded)
        );
      } catch (err) {
        deps.notify?.(err.message || 'Error subiendo lote pendiente', true);
      } finally {
        btn.disabled = false;
        renderKpisAndStatus();
      }
    });

    const setScheduleDirty = (dirty) => {
      scheduleDirty = Boolean(dirty);
      const saveSpan = el('ksSaveSettingsBtn')?.querySelector('span');
      if (saveSpan) {
        saveSpan.textContent = scheduleDirty
          ? 'Guardar Horarios y Configuración (cambios sin guardar)'
          : 'Guardar Horarios y Configuración';
      }
    };

    ['ksSchedEnabled', 'ksAutoUpload', 'ksMaxVideos', 'ksJitterMin', 'ksMinGlobalGap'].forEach((id) => {
      el(id)?.addEventListener('change', () => setScheduleDirty(true));
    });

    el('ksAddSlotBtn')?.addEventListener('click', () => {
      if (!ksState) return;
      const cur = collectScheduleFromDom();
      cur.push({ time: '16:00', account: 'hades', template: '', enabled: true });
      ksState.settings.schedule = cur;
      scheduleDirty = false;
      renderScheduleEditor();
      setScheduleDirty(true);
    });

    el('ksScheduleList')?.addEventListener('change', () => {
      setScheduleDirty(true);
    });

    el('ksScheduleList')?.addEventListener('click', (e) => {
      const btn = e.target.closest('.ks-remove-slot-btn');
      if (!btn || !ksState) return;
      const idx = Number(btn.dataset.idx);
      const cur = collectScheduleFromDom();
      cur.splice(idx, 1);
      ksState.settings.schedule = cur;
      scheduleDirty = false;
      renderScheduleEditor();
      setScheduleDirty(true);
    });

    el('ksSaveSettingsBtn')?.addEventListener('click', async () => {
      try {
        const payload = {
          enabled: Boolean(el('ksSchedEnabled')?.checked),
          autoUpload: Boolean(el('ksAutoUpload')?.checked),
          maxOutputVideos: Number(el('ksMaxVideos')?.value) || 27,
          jitterMin: Number(el('ksJitterMin')?.value ?? 14),
          minGlobalGapMin: Number(el('ksMinGlobalGap')?.value ?? 25),
          schedule: collectScheduleFromDom()
        };
        const res = await deps.apiJson('/api/kids-shorts/settings', {
          method: 'PATCH',
          headers: { 'Content-Type': 'application/json' },
          body: JSON.stringify(payload)
        });
        setScheduleDirty(false);
        ksState = res;
        renderAll();
        deps.notify?.('Programación y parámetros Anti-Bot guardados.');
      } catch (err) {
        deps.notify?.(err.message, true);
      }
    });

    el('ksGoogleJsonFile')?.addEventListener('change', (e) => {
      const file = e.target.files?.[0];
      if (!file) return;
      const reader = new FileReader();
      reader.onload = async () => {
        try {
          const res = await deps.apiJson('/api/kids-shorts/oauth/app', {
            method: 'PUT',
            headers: { 'Content-Type': 'application/json' },
            body: JSON.stringify({ rawJson: String(reader.result || '') })
          });
          ksState = res;
          renderAll();
          deps.notify?.('Archivo client_secret.json guardado. Ahora pulsa "Conectar con Google" en tus canales.');
        } catch (err) {
          deps.notify?.(err.message, true);
        } finally {
          e.target.value = '';
        }
      };
      reader.readAsText(file);
    });

    el('ksSaveGoogleAppBtn')?.addEventListener('click', async () => {
      try {
        const res = await deps.apiJson('/api/kids-shorts/oauth/app', {
          method: 'PUT',
          headers: { 'Content-Type': 'application/json' },
          body: JSON.stringify({
            clientId: el('ksGoogleAppCid')?.value?.trim() || '',
            clientSecret: el('ksGoogleAppCsec')?.value?.trim() || ''
          })
        });
        ksState = res;
        if (el('ksGoogleAppCid')) el('ksGoogleAppCid').value = '';
        if (el('ksGoogleAppCsec')) el('ksGoogleAppCsec').value = '';
        renderAll();
        deps.notify?.('App de Google guardada. Ya puedes autorizar canales en 1 clic.');
      } catch (err) {
        deps.notify?.(err.message, true);
      }
    });

    el('ksClearGoogleAppBtn')?.addEventListener('click', async () => {
      if (!window.confirm('¿Quitar las credenciales compartidas de Google App?')) return;
      try {
        const res = await deps.apiJson('/api/kids-shorts/oauth/app', {
          method: 'PUT',
          headers: { 'Content-Type': 'application/json' },
          body: JSON.stringify({ clear: true })
        });
        ksState = res;
        renderAll();
        deps.notify?.('Google App eliminada.');
      } catch (err) {
        deps.notify?.(err.message, true);
      }
    });

    window.addEventListener('message', async (ev) => {
      if (!ev.data || ev.data.type !== 'p9x_youtube_oauth_done') return;
      if (ev.data.ok) {
        if (ev.data.channelId) openCallbackChannels.delete(ev.data.channelId);
        try {
          const fresh = await deps.apiJson('/api/kids-shorts/state');
          applyApiStateResponse(fresh);
          lastOAuthSig = '';
          renderAll();
        } catch {}
        deps.refreshAccounts?.();
        deps.notify?.(`¡Canal ${ev.data.youtubeTitle || ev.data.channelId || 'YouTube'} conectado!`);
      } else if (ev.data.error) {
        deps.notify?.(String(ev.data.error), true);
      }
    });

    el('ksOAuthChannelsBox')?.addEventListener('click', async (e) => {
      const startBtn = e.target.closest('.ks-oa-start');
      const exchangeBtn = e.target.closest('.ks-oa-exchange');
      const verifyBtn = e.target.closest('.ks-oa-verify');
      const saveBtn = e.target.closest('.ks-oa-save');
      const clearBtn = e.target.closest('.ks-oa-clear');
      const resetQuotaBtn = e.target.closest('.ks-oa-reset-quota');
      const zdSaveBtn = e.target.closest('.ks-zd-save');
      const zdVerifyBtn = e.target.closest('.ks-zd-verify');
      const zdDelBtn = e.target.closest('.ks-zd-del');
      const triggerBtn = startBtn || exchangeBtn || verifyBtn || saveBtn || clearBtn || resetQuotaBtn || zdSaveBtn || zdVerifyBtn || zdDelBtn;
      if (!triggerBtn) return;

      const chId = triggerBtn.dataset.channel;
      if (!chId) return;

      try {
        if (resetQuotaBtn) {
          resetQuotaBtn.disabled = true;
          const res = await deps.apiJson(`/api/kids-shorts/oauth/${encodeURIComponent(chId)}/reset-quota`, { method: 'POST' });
          applyApiStateResponse(res);
          lastOAuthSig = '';
          renderAll();
          deps.refreshAccounts?.();
          deps.notify?.(`Circuit Breaker de cuota reiniciado para ${chId}.`);
          return;
        }
        if (zdSaveBtn) {
          const form = zdSaveBtn.closest('.ks-zd-form');
          const rawCookies = form?.querySelector('.ks-zd-cookies-inp')?.value?.trim() || '';
          if (!rawCookies) {
            deps.notify?.('Pega las cookies JSON o header de studio.youtube.com primero.', true);
            return;
          }
          zdSaveBtn.disabled = true;
          const res = await deps.apiJson(`/api/kids-shorts/zendriver/${encodeURIComponent(chId)}/cookies`, {
            method: 'POST',
            headers: { 'Content-Type': 'application/json' },
            body: JSON.stringify({ cookies: rawCookies })
          });
          applyApiStateResponse(res);
          lastOAuthSig = '';
          renderAll();
          deps.refreshAccounts?.();
          deps.notify?.(`Cookies Zendriver guardadas para ${chId} (${res.result?.count || 0} cookies).`);
          return;
        }
        if (zdVerifyBtn) {
          zdVerifyBtn.disabled = true;
          zdVerifyBtn.textContent = 'Probando...';
          const res = await deps.apiJson(`/api/kids-shorts/zendriver/${encodeURIComponent(chId)}/verify`, { method: 'POST' });
          applyApiStateResponse(res);
          lastOAuthSig = '';
          renderAll();
          deps.refreshAccounts?.();
          deps.notify?.(
            res.result?.ok
              ? `Sesión Zendriver YouTube Studio activa para ${chId}.`
              : (res.result?.error || `Sesión Zendriver expirada para ${chId}.`),
            !res.result?.ok
          );
          return;
        }
        if (zdDelBtn) {
          zdDelBtn.disabled = true;
          const res = await deps.apiJson(`/api/kids-shorts/zendriver/${encodeURIComponent(chId)}/cookies`, { method: 'DELETE' });
          applyApiStateResponse(res);
          lastOAuthSig = '';
          renderAll();
          deps.refreshAccounts?.();
          deps.notify?.(`Cookies Zendriver eliminadas para ${chId}.`);
          return;
        }
        if (startBtn) {
          startBtn.disabled = true;
          const clientType = ksState?.googleApp?.clientType || 'installed';
          const port = window.location.port ? `:${window.location.port}` : '';
          const redirectUri = clientType === 'web'
            ? `${window.location.origin}/oauth/youtube/callback`
            : `http://127.0.0.1${port}/oauth/youtube/callback`;
          const res = await deps.apiJson(`/api/kids-shorts/oauth/${encodeURIComponent(chId)}/start`, {
            method: 'POST',
            headers: { 'Content-Type': 'application/json' },
            body: JSON.stringify({ redirectUri })
          });
          openCallbackChannels.add(chId);
          renderOAuthChannels(true);
          window.open(res.authUrl, '_blank');
          deps.notify?.('Se abrió Google para autorizar el canal. Si no cierra solo (LAN), pega la URL de retorno abajo.');
          return;
        }
        if (exchangeBtn) {
          const card = exchangeBtn.closest('.ks-oauth-card');
          const codeOrUrl = card?.querySelector('.ks-oa-callback-url')?.value?.trim() || '';
          if (!codeOrUrl) {
            deps.notify?.('Pega la URL completa de retorno (http://127.0.0.1:9090/oauth/youtube/callback?code=...) primero.', true);
            return;
          }
          exchangeBtn.disabled = true;
          const res = await deps.apiJson(`/api/kids-shorts/oauth/${encodeURIComponent(chId)}/exchange`, {
            method: 'POST',
            headers: { 'Content-Type': 'application/json' },
            body: JSON.stringify({ codeOrUrl })
          });
          openCallbackChannels.delete(chId);
          applyApiStateResponse(res);
          lastOAuthSig = '';
          renderAll();
          deps.refreshAccounts?.();
          const title = res.result?.youtubeTitle || chId;
          deps.notify?.(`¡Canal ${title} conectado por OAuth2 oficial!`);
          return;
        }
        if (verifyBtn) {
          verifyBtn.disabled = true;
          const res = await deps.apiJson(`/api/kids-shorts/oauth/${encodeURIComponent(chId)}/verify`, { method: 'POST' });
          applyApiStateResponse(res);
          lastOAuthSig = '';
          renderAll();
          deps.refreshAccounts?.();
          const m = res.result?.meta;
          deps.notify?.(m?.title ? `Verificado: ${m.title} (${m.subscribers} subs)` : `Token de ${chId} válido.`);
          return;
        }
        if (clearBtn) {
          const res = await deps.apiJson(`/api/kids-shorts/oauth/${encodeURIComponent(chId)}`, {
            method: 'PUT',
            headers: { 'Content-Type': 'application/json' },
            body: JSON.stringify({ clear: true })
          });
          applyApiStateResponse(res);
          lastOAuthSig = '';
          renderAll();
          deps.refreshAccounts?.();
          deps.notify?.(`Credenciales OAuth2 de ${chId} eliminadas.`);
          return;
        }
        const form = saveBtn.closest('.ks-oauth-form');
        const payload = {
          clientId: form?.querySelector('.ks-oa-cid')?.value?.trim() || undefined,
          clientSecret: form?.querySelector('.ks-oa-csec')?.value?.trim() || undefined,
          refreshToken: form?.querySelector('.ks-oa-rtok')?.value?.trim() || undefined
        };
        const res = await deps.apiJson(`/api/kids-shorts/oauth/${encodeURIComponent(chId)}`, {
          method: 'PUT',
          headers: { 'Content-Type': 'application/json' },
          body: JSON.stringify(payload)
        });
        applyApiStateResponse(res);
        lastOAuthSig = '';
        renderAll();
        deps.refreshAccounts?.();
        deps.notify?.(`Credenciales OAuth2 de ${chId} guardadas.`);
      } catch (err) {
        deps.notify?.(err.message, true);
        if (startBtn) startBtn.disabled = false;
        if (exchangeBtn) exchangeBtn.disabled = false;
        if (verifyBtn) verifyBtn.disabled = false;
        if (zdSaveBtn) zdSaveBtn.disabled = false;
        if (zdVerifyBtn) {
          zdVerifyBtn.disabled = false;
          zdVerifyBtn.textContent = 'Probar Sesión';
        }
        if (zdDelBtn) zdDelBtn.disabled = false;
      }
    });

    el('ksVideosGrid')?.addEventListener('click', async (e) => {
      const upBtn = e.target.closest('.ks-vid-upload-btn');
      const delBtn = e.target.closest('.ks-vid-del-btn');
      if (upBtn) {
        const file = upBtn.dataset.file;
        const card = upBtn.closest('.ks-video-card');
        const account = card?.querySelector('.ks-vid-upload-ch')?.value || 'hades';
        const customTitle = card?.querySelector('.ks-vid-title-inp')?.value?.trim() || '';
        const privacy = card?.querySelector('.ks-vid-privacy-sel')?.value || 'public';
        const description = card?.querySelector('.ks-vid-desc-inp')?.value?.trim() || '';
        const tags = card?.querySelector('.ks-vid-tags-inp')?.value?.trim() || '';
        const pinnedComment = card?.querySelector('.ks-vid-comment-inp')?.value?.trim() || '';
        const uploadPayload = { account, title: customTitle, privacy };
        if (description) uploadPayload.description = description;
        if (tags) uploadPayload.tags = tags;
        if (pinnedComment) uploadPayload.pinnedComment = pinnedComment;
        upBtn.disabled = true;
        upBtn.textContent = 'Subiendo...';
        try {
          const res = await deps.apiJson(`/api/kids-shorts/videos/${encodeURIComponent(file)}/upload`, {
            method: 'POST',
            headers: { 'Content-Type': 'application/json' },
            body: JSON.stringify(uploadPayload)
          });
          applyApiStateResponse(res);
          upBtn.blur();
          lastVideosSig = '';
          renderAll();
          renderVideosGallery(true);
          const st = res.result?.status;
          if (st === 'success') {
            deps.notify?.(`¡Short subido a YouTube (${account}${res.result?.engine === 'zendriver' ? ' vía Zendriver' : ''})! ID: ${res.result.video_id}`);
          } else if (st === 'quota_exceeded') {
            deps.notify?.(res.result?.error || `Cuota diaria alcanzada en ${account} (Circuit Breaker activado).`, true);
          } else if (st === 'oauth_expired' || st === 'error') {
            deps.notify?.(res.result?.error || `Error subiendo a ${account}: reconecta OAuth o pega cookies Zendriver.`, true);
          } else {
            deps.notify?.(`Simulación OK en ${account}: añade OAuth2 o cookies Zendriver para subir real a YouTube.`);
          }
        } catch (err) {
          deps.notify?.(err.message, true);
          upBtn.disabled = false;
          upBtn.textContent = 'Subir';
        }
        return;
      }

      if (delBtn) {
        const file = delBtn.dataset.file;
        if (!window.confirm(`¿Eliminar el video ${file} del disco?`)) return;
        delBtn.disabled = true;
        try {
          const res = await deps.apiJson(`/api/kids-shorts/videos/${encodeURIComponent(file)}`, { method: 'DELETE' });
          applyApiStateResponse(res);
          delBtn.blur();
          lastVideosSig = '';
          renderAll();
          renderVideosGallery(true);
          deps.notify?.(`Video ${file} eliminado.`);
        } catch (err) {
          deps.notify?.(err.message, true);
          delBtn.disabled = false;
        }
      }
    });
  }

  // --- Remotion AI Studio (Remotion + Remocn + Skill Qwen3.5-4B + QA Visual) ---
  let remPollTimer = null;

  function renderRemotionState(st) {
    if (!st) return;
    const btn = el('ksRemProduceBtn');
    const cancelBtn = el('ksRemCancelBtn');
    const goBtn = el('ksRemGoVideosBtn');
    const pBox = el('ksRemProgressBox');
    const pBar = el('ksRemProgressBar');
    const pStage = el('ksRemStageText');
    const pPct = el('ksRemPctText');
    const qaBadge = el('ksRemQaBadge');
    const qaGrid = el('ksRemQaGrid');
    const logsEl = el('ksRemLogs');

    if (btn) {
      btn.disabled = Boolean(st.running);
      btn.textContent = st.running ? 'Renderizando con IA + Remotion...' : 'Generar Short con Remotion + QA Visual';
    }
    if (cancelBtn) {
      cancelBtn.style.display = st.running ? 'inline-flex' : 'none';
    }
    if (pBox && (st.job || st.cancelled || st.error || st.lastResult)) {
      pBox.style.display = 'block';
      const pct = st.job ? Number(st.job.pct || 0) : (st.lastResult && !st.running ? 100 : 0);
      if (pBar) pBar.style.width = `${Math.max(0, Math.min(100, pct))}%`;
      if (pStage) {
        pStage.textContent = st.job?.message || st.job?.stage
          || (st.cancelled ? (st.message || 'Render cancelado') : (st.error || (st.lastResult ? 'Render completado' : 'Procesando...')));
      }
      if (pPct) pPct.textContent = `${pct}%`;
    }
    if (goBtn) {
      goBtn.style.display = st.lastResult && !st.running ? 'inline-flex' : 'none';
    }
    const qa = st.job?.qa || st.lastResult?.qa;
    if (qaBadge) {
      if (qa) {
        qaBadge.textContent = `QA ${qa.score || 9}/10 · ${qa.legible ? 'OK' : 'Revisar'}`;
        qaBadge.className = qa.legible ? 'tag tag-accent' : 'tag tag-warn';
      } else if (st.running) {
        qaBadge.textContent = 'En proceso...';
        qaBadge.className = 'tag tag-warn';
      }
    }
    if (qaGrid && qa && Array.isArray(qa.stills) && qa.stills.length) {
      const bust = Date.now();
      qaGrid.innerHTML = qa.stills.map((f, i) => `
        <div style="border-radius:8px;overflow:hidden;border:1px solid rgba(255,255,255,0.12);background:#090c10;">
          <img src="/remotion-qa-stills/${esc(f)}?t=${bust}" alt="QA ${i + 1}" style="width:100%;display:block;aspect-ratio:9/16;object-fit:cover;" />
        </div>
      `).join('');
    }
    if (logsEl && Array.isArray(st.logs) && st.logs.length) {
      logsEl.textContent = st.logs.join('\n');
      logsEl.scrollTop = logsEl.scrollHeight;
    }

    if (st.running && !remPollTimer) {
      remPollTimer = setInterval(refreshRemotionState, 3500);
    } else if (!st.running && remPollTimer) {
      clearInterval(remPollTimer);
      remPollTimer = null;
      if (st.lastResult && deps.apiJson) {
        deps.apiJson('/api/kids-shorts/state').then((snap) => {
          if (snap) {
            ksState = snap;
            lastVideosSig = '';
            renderAll();
            renderVideosGallery(true);
          }
        }).catch(() => {});
      }
    }
  }

  async function refreshRemotionState() {
    if (!deps.apiJson) return;
    try {
      const st = await deps.apiJson('/api/kids-shorts/remotion/state');
      renderRemotionState(st);
    } catch {}
  }

  function bindRemotionEvents() {
    const btn = el('ksRemProduceBtn');
    const cancelBtn = el('ksRemCancelBtn');
    const goBtn = el('ksRemGoVideosBtn');
    cancelBtn?.addEventListener('click', async () => {
      try {
        const st = await deps.apiJson('/api/kids-shorts/remotion/cancel', { method: 'POST' });
        renderRemotionState(st);
        deps.notify?.(st.message || (st.cancelled ? 'Render de Remotion cancelado.' : 'No había render de Remotion activo.'));
      } catch (err) {
        deps.notify?.(err.message, true);
      }
    });
    btn?.addEventListener('click', async () => {
      const topic = el('ksRemTopic')?.value?.trim() || '';
      if (topic.length < 4) {
        deps.notify?.('Escribe un tema de al menos 4 caracteres para el Short.', true);
        return;
      }
      const account = el('ksRemAccount')?.value || 'hades';
      const voice = el('ksRemVoice')?.value || 'qwen3:eric:trailer';
      const durationSec = Number(el('ksRemDuration')?.value || 40);
      const stylePreset = el('ksRemStyle')?.value || 'tech_proxmox';
      btn.disabled = true;
      try {
        const st = await deps.apiJson('/api/kids-shorts/remotion/produce', {
          method: 'POST',
          headers: { 'Content-Type': 'application/json' },
          body: JSON.stringify({ topic, account, voice, durationSec, stylePreset })
        });
        renderRemotionState(st);
        deps.notify?.('Remotion AI Studio iniciado. Puedes seguir el progreso y el QA Visual aquí.');
      } catch (err) {
        btn.disabled = false;
        deps.notify?.(err.message, true);
      }
    });
    goBtn?.addEventListener('click', () => setActiveSubView('videos'));
    refreshRemotionState();
  }

  window.Projecto9xKidsShorts = {
    init(injectedDeps) {
      deps = { ...deps, ...(injectedDeps || {}) };
      bindEvents();
      bindRemotionEvents();
    },
    getState() {
      return ksState;
    },
    openSubView(viewName, opts = {}) {
      setActiveSubView(viewName);
      if (viewName === 'radar') loadTrendingCharacters();
      if (opts && opts.focusHeader && viewName === 'channels') {
        const heading = el('ksChannelsHeading');
        if (heading) {
          heading.scrollIntoView?.({ block: 'start', behavior: 'auto' });
          heading.focus?.({ preventScroll: true });
        }
      }
    },
    applySnapshot(snap) {
      if (!snap) return;
      applyApiStateResponse(snap);
      renderAll();
    },
    applyRemotionState(st) {
      if (!st) return;
      renderRemotionState(st);
    },
    appendLog(item) {
      if (!item) return;
      if (!ksState) ksState = { logs: [] };
      if (!Array.isArray(ksState.logs)) ksState.logs = [];
      ksState.logs.unshift(item);
      if (ksState.logs.length > 60) ksState.logs.length = 60;
      renderLogs();
    }
  };
})();
