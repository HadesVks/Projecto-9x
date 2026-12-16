(function initProjecto9xGrowthUI() {
  const DEFAULT_FUNNEL_TPL = '🎮 ¡Únete a @{handle}! Nuevos clips gaming todos los días ({current}/{goal})';

  function uiIcon(id, cls = 'ico') {
    return `<svg class="${cls}" aria-hidden="true"><use href="#ico-${id}"/></svg>`;
  }

  function esc(v) {
    return String(v ?? '')
      .replace(/&/g, '&amp;')
      .replace(/</g, '&lt;')
      .replace(/>/g, '&gt;')
      .replace(/"/g, '&quot;')
      .replace(/'/g, '&#39;');
  }

  function cleanHandle(v) {
    return String(v || '').trim().replace(/^@+/, '').split(/[/?#\s]/)[0] || '';
  }

  function formatCompactNum(n) {
    const num = Number(n) || 0;
    if (num >= 1_000_000) return `${(num / 1_000_000).toFixed(1)}M`;
    if (num >= 1_000) return `${(num / 1_000).toFixed(1)}K`;
    return String(num);
  }

  function formatRelativeTime(iso) {
    if (!iso) return 'nunca';
    const ms = Date.now() - Date.parse(iso);
    if (!Number.isFinite(ms)) return 'nunca';
    if (ms < 60_000) return 'hace <1m';
    const mins = Math.floor(ms / 60_000);
    if (mins < 60) return `hace ${mins}m`;
    const hrs = Math.floor(mins / 60);
    if (hrs < 24) return `hace ${hrs}h`;
    return `hace ${Math.floor(hrs / 24)}d`;
  }

  function formatClockTime(iso) {
    if (!iso) return '';
    const d = new Date(iso);
    if (Number.isNaN(d.getTime())) return '';
    return d.toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' });
  }

  function formatTimecode(sec) {
    const total = Math.max(0, Math.floor(Number(sec) || 0));
    const hrs = Math.floor(total / 3600);
    const mins = Math.floor((total % 3600) / 60);
    const secs = total % 60;
    if (hrs > 0) return `${hrs}:${String(mins).padStart(2, '0')}:${String(secs).padStart(2, '0')}`;
    return `${String(mins).padStart(2, '0')}:${String(secs).padStart(2, '0')}`;
  }

  function getContentModeMeta(mode) {
    if (mode === 'epic_moments') {
      return { value: 'epic_moments', label: '⚡ Momentos Épicos', shortLabel: 'Momentos Épicos', cls: 'cdrama-badge-epic' };
    }
    return { value: 'story_arc', label: '🎬 Novela con Hilo', shortLabel: 'Novela con Hilo', cls: 'cdrama-badge-story' };
  }

  function getSuspenseMeta(level) {
    const lvl = String(level || 'high').toLowerCase();
    if (lvl === 'extreme') return { value: 'extreme', label: 'Suspenso Extremo', shortLabel: 'Extremo', cls: 'cdrama-badge-suspense-extreme' };
    if (lvl === 'normal') return { value: 'normal', label: 'Suspenso Normal', shortLabel: 'Normal', cls: 'cdrama-badge-suspense-normal' };
    return { value: 'high', label: 'Suspenso Alto', shortLabel: 'Alto', cls: 'cdrama-badge-suspense-high' };
  }

  function getRenderEngineMeta(engine) {
    const eng = String(engine || 'hybrid_remotion').toLowerCase();
    if (eng === 'ffmpeg_fast') return { value: 'ffmpeg_fast', label: '⚡ FFmpeg', fullLabel: '⚡ FFmpeg Rápido', cls: 'cdrama-badge-ffmpeg' };
    return { value: 'hybrid_remotion', label: '✨ Remotion', fullLabel: '✨ Remotion + FFmpeg', cls: 'cdrama-badge-remotion' };
  }

  function formatMomentTypeLabel(mt) {
    const key = String(mt || '').trim().toLowerCase();
    const map = {
      climax: 'Clímax',
      twist: 'Giro Inesperado',
      confrontation: 'Confrontación',
      revelation: 'Revelación',
      cliffhanger: 'Cliffhanger',
      epic_peak: 'Momento Épico',
      buildup: 'Tensión',
      betrayal: 'Traición'
    };
    return map[key] || (key ? key.replace(/_/g, ' ') : '');
  }

  function getSuspenseScoreTier(score) {
    const n = Math.max(0, Math.min(100, Math.round(Number(score) || 0)));
    if (n >= 80) return { score: n, cls: 'score-extreme' };
    if (n >= 60) return { score: n, cls: 'score-high' };
    return { score: n, cls: 'score-normal' };
  }

  function buildSparklineSvg(history = []) {
    if (!Array.isArray(history) || history.length < 2) return '';
    const pts = history.slice(-24).map((p) => Number(p.followers) || 0);
    const min = Math.min(...pts);
    const max = Math.max(...pts);
    const span = Math.max(1, max - min);
    const w = 112;
    const h = 24;
    const pad = 3;
    const coords = pts.map((v, idx) => {
      const x = pad + (idx / Math.max(1, pts.length - 1)) * (w - pad * 2);
      const y = h - pad - ((v - min) / span) * (h - pad * 2);
      return `${x.toFixed(1)},${y.toFixed(1)}`;
    });
    const stroke = pts[pts.length - 1] >= pts[0] ? '#22c55e' : '#f59e0b';
    return `<svg class="growth-sparkline-svg" viewBox="0 0 ${w} ${h}" aria-label="Tendencia de seguidores">
      <polyline fill="none" stroke="${stroke}" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" points="${coords.join(' ')}" />
    </svg>`;
  }

  let localState = {
    targets: [],
    funnel: {
      enabled: false,
      template: DEFAULT_FUNNEL_TPL,
      includeExistingDonation: true,
      celebrateFollows: true,
      autoRotateSec: 20,
      lastSyncedAt: null
    },
    clips: [],
    publishHistory: [],
    jobs: [],
    activityLogs: [],
    busy: { render: false, upload: false, autopilotTargetId: null },
    vaapiSupported: false,
    ytItems: [],
    ytSearching: false
  };

  let activePlatform = 'tiktok';

  let deps = {
    apiJson: null,
    notify: null,
    getAccounts: () => [],
    getDonationStyles: () => []
  };

  function el(id) {
    return document.getElementById(id);
  }

  function applyPlatformMode() {
    const isYT = activePlatform === 'youtube';
    const isFB = activePlatform === 'facebook';
    const isTT = !isYT && !isFB;

    const targetGrp = el('growthClipTargetGroup');
    if (targetGrp) targetGrp.style.display = isTT ? '' : 'none';
    const histCard = el('growthPubHistoryCard');
    if (histCard) histCard.style.display = isTT ? '' : 'none';

    const capLbl = el('growthClipCaptionLabel');
    if (capLbl) {
      capLbl.textContent = isYT
        ? 'Descripción del Short'
        : isFB
          ? 'Descripción del Reel'
          : 'Descripción TikTok';
    }

    const sub = el('growthClipsSubtitle');
    if (sub) {
      sub.textContent = isYT
        ? 'Elige tu canal y sube directo a YouTube Shorts o descarga MP4'
        : isFB
          ? 'Elige tu Página y publica como Facebook Reel o descarga MP4'
          : 'Sube directo a TikTok o descarga MP4';
    }

    const destBar = el('growthUploadDestBar');
    if (destBar) destBar.style.display = (isYT || isFB) ? 'flex' : 'none';
    const ytWrap = el('growthYtDestWrap');
    if (ytWrap) ytWrap.style.display = isYT ? 'flex' : 'none';
    const fbWrap = el('growthFbDestWrap');
    if (fbWrap) fbWrap.style.display = isFB ? 'flex' : 'none';

    const fbSel = el('growthFbPageSelect');
    if (fbSel) {
      const prev = fbSel.value;
      const fbPages = (deps.getAccounts() || []).filter((a) => a.platform === 'facebook' && a.hasFbToken && a.fbPageId);
      fbSel.innerHTML = '';
      if (fbPages.length === 0) {
        const opt = document.createElement('option');
        opt.value = '';
        opt.textContent = 'Conecta una Página con Token en Cuentas Facebook';
        fbSel.appendChild(opt);
      } else {
        for (const acc of fbPages) {
          const opt = document.createElement('option');
          opt.value = acc.id;
          opt.textContent = `${acc.name} (ID: ${acc.fbPageId})`;
          fbSel.appendChild(opt);
        }
        if (prev && fbPages.some((p) => p.id === prev)) {
          fbSel.value = prev;
        }
      }
    }

    renderClips();
  }

  function renderCountBadge() {
    const badge = el('growthCount');
    if (badge) badge.textContent = String(localState.targets.length || 0);
  }

  function populateStyleSelect(selectEl) {
    if (!selectEl || selectEl.options.length > 1) return;
    const raw = deps.getDonationStyles();
    const entries = Array.isArray(raw)
      ? raw.map((s) => [s.id ?? s.value, s.label || s.name || s.id])
      : Object.entries(raw || {}).map(([k, v]) => [k, v?.label || v?.name || k]);
    if (entries.length > 0) {
      selectEl.innerHTML = '';
      for (const [id, label] of entries) {
        const opt = document.createElement('option');
        opt.value = id;
        opt.textContent = label;
        selectEl.appendChild(opt);
      }
      if (Array.from(selectEl.options).some((o) => o.value === 'tiktok')) {
        selectEl.value = 'tiktok';
      }
    }
  }

  function getAvailableTikTokHandles() {
    const set = new Set();
    const accs = (typeof deps.getAccounts === 'function' ? deps.getAccounts() : []) || [];
    accs.forEach((a) => {
      if (String(a?.platform || 'tiktok').toLowerCase() !== 'tiktok') return;
      const h = String(a.handle || a.username || '').trim().replace(/^@+/, '').toLowerCase();
      if (h) set.add(h);
    });
    (localState.targets || []).forEach((t) => {
      const h = String(t?.handle || '').trim().replace(/^@+/, '').toLowerCase();
      if (h) set.add(h);
    });
    return Array.from(set);
  }

  function populateCDramaAccountSelect() {
    const handles = getAvailableTikTokHandles();
    const sel = el('cdramaSeriesTargetHandle');
    if (sel) {
      const prev = sel.value;
      sel.innerHTML = '<option value="">Todas las cuentas (Cola compartida)</option>' +
        handles.map((h) => `<option value="${esc(h)}">Solo @${esc(h)}</option>`).join('');
      if (prev && handles.includes(prev)) sel.value = prev;
    }
    const filterSel = el('cdramaSeriesFilterHandle');
    if (filterSel) {
      const prevF = filterSel.value;
      filterSel.innerHTML = '<option value="">Ver todas las cuentas</option>' +
        handles.map((h) => `<option value="${esc(h)}">Solo @${esc(h)}</option>`).join('') +
        '<option value="__shared__">Solo compartidas</option>';
      if (prevF && (prevF === '__shared__' || handles.includes(prevF))) filterSel.value = prevF;
    }
  }

  function renderGlobalSafetyControls() {
    const btn = el('growthGlobalPauseBtn');
    if (btn) {
      const paused = Boolean(localState.globalPaused);
      btn.classList.toggle('btn-danger-sm', !paused);
      btn.classList.toggle('btn-accent-sm', paused);
      btn.innerHTML = paused
        ? `${uiIcon('play')} Reanudar Pilotos`
        : `${uiIcon('pause')} Pausar Todo`;
      btn.title = paused
        ? 'PAUSA GLOBAL ACTIVA — Haz clic para reanudar los pilotos automáticos'
        : 'Detener TODOS los pilotos automáticos al instante';
    }
    const sum = el('growthStorageSummary');
    if (sum && localState.storage) {
      const st = localState.storage;
      const mb = Number(st.totalMb || 0);
      const label = mb >= 1024 ? `${(mb / 1024).toFixed(2)} GB` : `${mb.toFixed(0)} MB`;
      sum.textContent = `SSD: ${label}`;
      sum.title = `Clips: ${st.clips?.mb || 0} MB • Series: ${st.cdrama?.mb || 0} MB • Kids: ${st.kids?.mb || 0} MB • Publicados: ${st.postedClips || 0}`;
    }
  }

  function populateAccountLinks() {
    populateCDramaAccountSelect();
    const accSel = el('growthTargetAccountSelect');
    if (accSel) {
      const prev = accSel.value;
      const accounts = (deps.getAccounts() || []).filter((a) => a.platform === 'tiktok');
      accSel.innerHTML = '<option value="">Sin vincular (solo seguimiento público)</option>';
      for (const acc of accounts) {
        const opt = document.createElement('option');
        opt.value = acc.id;
        const badge = acc.verified ? 'LIVE' : '0→1K';
        const ck = acc.hasCookies ? 'Cookies OK' : 'Sin cookies';
        const handle = acc.username ? `@${acc.username}` : acc.name;
        opt.textContent = `${acc.name} (${handle}) [${badge} • ${ck}]`;
        accSel.appendChild(opt);
      }
      if (prev && Array.from(accSel.options).some((o) => o.value === prev)) {
        accSel.value = prev;
      }
    }

    const clipSel = el('growthClipTargetSelect');
    if (clipSel) {
      const prev = clipSel.value;
      clipSel.innerHTML = '<option value="">General (sin mención de cuenta)</option>';
      for (const gt of localState.targets) {
        const opt = document.createElement('option');
        opt.value = gt.id;
        opt.textContent = `@${gt.handle} (${gt.currentFollowers}/${gt.goalFollowers})`;
        clipSel.appendChild(opt);
      }
      if (prev && Array.from(clipSel.options).some((o) => o.value === prev)) {
        clipSel.value = prev;
      } else if (localState.targets.length > 0 && !clipSel.value) {
        const firstPending = localState.targets.find((t) => !t.canGoLive);
        if (firstPending) clipSel.value = firstPending.id;
      }
    }

    populateStyleSelect(el('growthClipStyle'));
    populateStyleSelect(el('growthApStyle'));
    applyPlatformMode();
  }

  function renderAutopilotBadge(gt) {
    const ap = gt.autopilot || {};
    const runningHere = localState.busy?.autopilotTargetId === gt.id || ap.status === 'running';
    if (runningHere) {
      return '<span class="badge badge-starting"><span class="dot"></span>Ejecutando ciclo...</span>';
    }
    if (ap.status === 'paused_goal') {
      return '<span class="badge badge-running"><span class="dot"></span>Meta cumplida (Pausado)</span>';
    }
    if (ap.status === 'paused_captcha') {
      return '<span class="badge badge-error">Pausado: CAPTCHA</span>';
    }
    if (ap.status === 'paused_auth') {
      return '<span class="badge badge-error">Pausado: Renovar cookies</span>';
    }
    const cooldownMs = ap.cooldownUntil ? (Date.parse(ap.cooldownUntil) - Date.now()) : 0;
    if (cooldownMs > 0) {
      const hrsLeft = Math.max(1, Math.ceil(cooldownMs / 3600000));
      return `<span class="badge badge-checking">${esc(ap.cooldownReason || 'Pausa programada')} · vence ${esc(new Date(ap.cooldownUntil).toLocaleString('es-DO'))} (${hrsLeft} h)</span>`;
    }
    if (ap.status === 'paused_fyp') {
      return '<span class="badge badge-error">Pausado: Bloqueo FYP</span>';
    }
    if (ap.status === 'error') return '<span class="badge badge-error">Piloto con error</span>';
    if (ap.status === 'running') return '<span class="badge badge-running">Ciclo en curso</span>';
    if (ap.enabled) {
      const nextStr = ap.nextRunAt ? ` • Próx ${formatClockTime(ap.nextRunAt)}` : '';
      return `<span class="badge badge-running"><span class="dot"></span>Piloto ACTIVO${esc(nextStr)}</span>`;
    }
    return '<span class="badge badge-checking">Piloto pausado</span>';
  }

  function renderTargets() {
    const container = el('growthTargetsList');
    if (!container) return;
    if (!localState.targets.length) {
      container.innerHTML = `
        <div class="empty-state" style="padding:18px;">
          <p>Aún no tienes campañas de seguidores configuradas.</p>
          <small>Elige una cuenta TikTok, los temas de YouTube y activa el piloto automático arriba.</small>
        </div>`;
      return;
    }

    const todayKey = (() => {
      const d = new Date();
      return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, '0')}-${String(d.getDate()).padStart(2, '0')}`;
    })();

    container.innerHTML = localState.targets.map((gt) => {
      const rawGoal = gt.goalFollowers ?? gt.followersGoal ?? gt.goal;
      const parsedGoal = Number(rawGoal);
      const hasGoal = Number.isFinite(parsedGoal) && parsedGoal > 0;
      const goal = hasGoal ? parsedGoal : 0;
      const rawCur = gt.currentFollowers ?? gt.followers;
      const cur = Math.max(0, Number.isFinite(Number(rawCur)) ? Number(rawCur) : 0);
      const startF = Math.max(0, Number(gt.startFollowers) || 0);
      const gained = cur - startF;
      const pct = hasGoal ? Math.min(100, Math.round((cur / goal) * 100)) : 0;
      const rem = hasGoal ? Math.max(0, goal - cur) : 0;
      const unlocked = Boolean(gt.canGoLive) || (hasGoal && cur >= goal);
      const ap = gt.autopilot || {};
      const topics = Array.isArray(ap.topics) ? ap.topics : [];
      const uploadsToday = ap.uploadsTodayDate === todayKey ? (ap.uploadsToday || 0) : 0;
      const visLabel = ap.visibility === 'private' ? 'privado' : ap.visibility === 'friends' ? 'amigos' : 'público';

      const goalBadge = gt.canGoLive
        ? '<span class="badge badge-running"><span class="dot"></span>LIVE Desbloqueado</span>'
        : (!hasGoal
          ? '<span class="badge badge-checking">Meta no configurada</span>'
          : (cur >= goal
            ? '<span class="badge badge-starting">Meta alcanzada</span>'
            : `<span class="badge badge-checking">Faltan ${rem.toLocaleString()}</span>`));

      const sparkline = buildSparklineSvg(gt.followerHistory || []);
      const an = gt.analytics || {};
      const gainedTag = gained > 0 ? `+${gained.toLocaleString()} desde inicio` : (gained < 0 ? `${gained}` : 'sin cambios aún');
      const paceParts = [];
      if (an.followersPerDay > 0) paceParts.push(`+${an.followersPerDay}/día`);
      if (an.etaDays > 0) paceParts.push(`ETA ~${an.etaDays}d`);
      else if (an.etaDays === 0) paceParts.push('Meta lograda');
      if (Array.isArray(ap.manualQueue) && ap.manualQueue.length > 0) paceParts.push(`${ap.manualQueue.length} en cola`);
      if (Array.isArray(ap.sourceChannels) && ap.sourceChannels.length > 0) paceParts.push(`${ap.sourceChannels.length} canal(es) YT`);
      const errMsg = ap.lastError || gt.lastPollError || '';
      const srcModeLabel = ap.sourceMode === 'cdrama_narrated'
        ? '🎬 Novela con Hilo + Suspenso'
        : ap.sourceMode === 'epic_moments'
          ? '⚡ Momentos Épicos / Virales'
          : ap.sourceMode === 'tiktok_stories'
            ? 'Historias Reddit/TikTok'
            : ap.sourceMode === 'original_v5'
              ? '100% Original V5'
              : ap.sourceMode === 'youtube_clips'
                ? 'Clips YouTube'
                : 'Híbrido V5+YT';
      const isSuspenseSource = ap.sourceMode === 'cdrama_narrated' || ap.sourceMode === 'epic_moments';
      const apSuspMeta = getSuspenseMeta(ap.suspenseLevel || 'high');
      const apEngMeta = getRenderEngineMeta(ap.renderEngine || 'hybrid_remotion');
      const audit = gt.studioAudit && typeof gt.studioAudit === 'object' ? gt.studioAudit : null;
      const auditHtml = audit && audit.ok
        ? (audit.fypBlockedCount > 0
          ? `<div class="growth-ap-error" style="margin-top:6px;">⚠️ <strong>FYP restringido:</strong> ${audit.fypBlockedCount}/${audit.fypChecked} videos recientes marcados NO elegibles para Para Ti • Promedio: ${audit.avgViews} vistas (racha 0 vistas: ${audit.zeroViewStreak}) • Auditado ${esc(formatRelativeTime(audit.checkedAt))}</div>`
          : `<div class="cookies-detect-box detect-ok" style="margin-top:6px;padding:6px 10px;font-size:12px;">✅ <strong>FYP saludable:</strong> ${audit.fypChecked}/${audit.fypChecked} videos aptos para Para Ti • Promedio: ${audit.avgViews} vistas (${audit.totalPosts} posts) • ${esc(formatRelativeTime(audit.checkedAt))}</div>`)
        : '';

      return `
        <div class="growth-target-card" data-id="${esc(gt.id)}">
          <div class="growth-target-head">
            <div>
              <strong>@${esc(gt.handle)}</strong>
              ${gt.label && gt.label !== `@${gt.handle}` ? `<span class="hint">• ${esc(gt.label)}</span>` : ''}
              <div class="growth-target-meta">
                <span>Nicho: <b>${esc(gt.niche || 'gaming')}</b></span>
                <span>• Fuente: <b>${esc(srcModeLabel)}</b></span>
                <span>• TikTok: <b>${gt.videosCount || 0}</b> videos / <b>${formatCompactNum(gt.likesCount || 0)}</b> likes</span>
                <span>• Clips: <b>${gt.clipsPosted || 0}</b> subidos</span>
                ${paceParts.length ? `<span>• <b>${esc(paceParts.join(' • '))}</b></span>` : ''}
              </div>
            </div>
            <div class="growth-target-badges" style="display:flex;gap:6px;flex-wrap:wrap;justify-content:flex-end;">
              <span class="badge ${ap.useVpn !== false ? 'badge-checking' : 'badge-running'}" title="Red usada para subir y auditar esta cuenta">${ap.useVpn !== false ? 'VPN' : 'IP Directa'}</span>
              ${renderAutopilotBadge(gt)}
              ${goalBadge}
            </div>
          </div>

          <div class="growth-progress-wrap">
            <div class="growth-progress-bar">
              <div class="growth-progress-fill ${unlocked ? 'unlocked' : ''}" style="width:${pct}%"></div>
            </div>
            <div class="growth-progress-labels">
              <span>${hasGoal ? `<strong>${cur.toLocaleString()}</strong> / ${goal.toLocaleString()} seguidores (${gainedTag})` : `<strong>${cur.toLocaleString()}</strong> seguidores · Meta no configurada`}</span>
              <span><strong>${hasGoal ? `${pct}%` : '—'}</strong></span>
            </div>
            <div class="growth-sparkline-row">
              <span>Lectura TikTok: ${esc(formatRelativeTime(gt.lastCheckedAt))} (cada ${Number(ap.pollIntervalMin) || 15}m)</span>
              ${sparkline}
            </div>
          </div>

          <div class="growth-ap-summary">
            <span><strong>Ritmo:</strong> ${uploadsToday}/${ap.videosPerDay || 2} hoy • c/${ap.minIntervalMin || 240}m${ap.jitterMin ? ` (±${ap.jitterMin}m)` : ''} • ${String(ap.activeHoursStart ?? 8).padStart(2, '0')}h-${String(ap.activeHoursEnd ?? 23).padStart(2, '0')}h • ${visLabel} • ${ap.clipDurationSec || 22}s${ap.antiDuplicate !== false ? ' • Anti-Dup' : ''}${ap.hookDurationSec > 0 && ap.burnHook !== false ? ` • Hook ${ap.hookDurationSec}s` : ''}</span>
            ${isSuspenseSource ? `<span class="cdrama-pill ${apSuspMeta.cls}">${esc(apSuspMeta.label)}</span><span class="cdrama-pill ${apEngMeta.cls}">${esc(apEngMeta.label)}</span>` : ''}
            ${topics.length
              ? `<div style="display:flex;flex-wrap:wrap;gap:4px;width:100%;margin-top:2px;">${topics.map((t) => `<span class="growth-topic-chip">${esc(t)}</span>`).join('')}</div>`
              : `<span class="hint" style="width:100%;">${isSuspenseSource ? 'Usa la Biblioteca de Novelas &amp; Momentos Épicos para gestionar los videos asignados a esta cuenta.' : `Temas automáticos del nicho (${esc(gt.niche || 'gaming')}) — pulsa "Editar" para elegir tus propios temas.`}</span>`
            }
          </div>

          ${auditHtml}
          ${errMsg ? `<div class="growth-ap-error">${esc(errMsg)}</div>` : ''}

          <div class="growth-target-actions">
            <button type="button" class="btn btn-sm ${ap.enabled ? 'btn-danger-sm' : 'btn-primary'} gt-btn" data-act="toggle-autopilot" data-id="${esc(gt.id)}">
              ${uiIcon(ap.enabled ? 'pause' : 'play')} ${ap.enabled ? 'Pausar Piloto' : 'Activar Piloto'}
            </button>
            <button type="button" class="btn btn-sm btn-accent-sm gt-btn" data-act="run-now" data-id="${esc(gt.id)}" title="Generar video 9:16 y subirlo ahora a TikTok">
              ${uiIcon('upload')} Subir 1 Ahora
            </button>
            <button type="button" class="btn btn-sm btn-neutral-sm gt-btn" data-act="audit-fyp" data-id="${esc(gt.id)}" title="Auditar en TikTok Studio vistas reales y si TikTok restringe el feed Para Ti">
              ${uiIcon('activity')} Auditar FYP
            </button>
            <button type="button" class="btn btn-sm ${ap.useVpn !== false ? 'btn-neutral-sm' : 'btn-accent-sm'} gt-btn" data-act="toggle-vpn" data-id="${esc(gt.id)}" title="Cambiar entre ProtonVPN aislado o IP directa residencial del servidor para esta cuenta">
              ${uiIcon('shield')} ${ap.useVpn !== false ? 'Red: VPN' : 'Red: Directa'}
            </button>
            <button type="button" class="btn btn-sm ${(ap.cooldownUntil && Date.parse(ap.cooldownUntil) > Date.now()) ? 'btn-danger-sm' : 'btn-neutral-sm'} gt-btn" data-act="toggle-cooldown" data-id="${esc(gt.id)}" title="Activar pausa programada de 48h o cancelar pausa activa">
              ${uiIcon('pause')} ${(ap.cooldownUntil && Date.parse(ap.cooldownUntil) > Date.now()) ? 'Quitar pausa programada' : 'Pausa programada 48h'}
            </button>
            <button type="button" class="btn btn-sm btn-neutral-sm gt-btn" data-act="edit-campaign" data-id="${esc(gt.id)}">
              ${uiIcon('sliders')} Editar
            </button>
            <button type="button" class="btn btn-sm btn-neutral-sm gt-btn" data-act="sync-followers" data-id="${esc(gt.id)}" title="Leer seguidores reales en TikTok (sin gastar RapidAPI)">
              ${uiIcon('refresh')} Seguidores
            </button>
            <button type="button" class="btn btn-sm btn-neutral-sm gt-btn" data-act="check-studio" data-id="${esc(gt.id)}" title="Comprobar cookies en TikTok Studio">
              ${uiIcon('shield')} Studio
            </button>
            <button type="button" class="btn btn-sm btn-neutral-sm gt-btn" data-act="dry-run" data-id="${esc(gt.id)}" title="Generar video y validar flujo sin pulsar Publicar">
              ${uiIcon('eye')} Simular sin publicar
            </button>
            <button type="button" class="btn btn-sm btn-neutral-sm gt-btn" data-act="verify" data-id="${esc(gt.id)}">
              ${uiIcon('check')} ${gt.accountId ? 'LIVE' : 'Sync'}
            </button>
            <button type="button" class="btn btn-sm ${gt.promoEnabled ? 'btn-accent-sm' : 'btn-neutral-sm'} gt-btn" data-act="toggle-promo" data-id="${esc(gt.id)}">
              ${gt.promoEnabled ? 'Promo ON' : 'Promo OFF'}
            </button>
            <button type="button" class="btn btn-sm btn-neutral-sm gt-btn" data-act="select-clip" data-id="${esc(gt.id)}">${uiIcon('video')} Clip</button>
            <button type="button" class="btn btn-sm btn-danger-sm gt-btn" data-act="delete" data-id="${esc(gt.id)}" title="Eliminar campaña" aria-label="Eliminar campaña">${uiIcon('trash')}</button>
          </div>
        </div>
      `;
    }).join('');
  }

  function renderActivityFeed() {
    const box = el('growthActivityFeed');
    if (!box) return;
    const logs = Array.isArray(localState.activityLogs) ? localState.activityLogs : [];
    if (!logs.length) {
      box.innerHTML = '<div class="hint" style="padding:10px;">Sin actividad registrada todavía. Activa el piloto o pulsa "Subir 1 Ahora".</div>';
      return;
    }
    box.innerHTML = logs.slice(0, 25).map((item) => {
      const lvl = ['success', 'warn', 'error', 'info'].includes(item.level) ? item.level : 'info';
      return `
        <div class="growth-activity-item lvl-${lvl}">
          <span class="growth-activity-time">${esc(formatClockTime(item.ts))}</span>
          <div class="growth-activity-msg">${esc(item.message)}</div>
        </div>
      `;
    }).join('');
  }

  function renderFunnelForm() {
    const f = localState.funnel || {};
    const enChk = el('growthFunnelEnabled');
    const keepChk = el('growthFunnelKeepDonation');
    const tplInp = el('growthFunnelTemplate');
    const rotInp = el('growthFunnelRotateSec');
    const statusBox = el('growthFunnelStatus');

    if (enChk) enChk.checked = Boolean(f.enabled);
    if (keepChk) keepChk.checked = f.includeExistingDonation !== false;
    if (tplInp && document.activeElement !== tplInp) {
      tplInp.value = f.template || DEFAULT_FUNNEL_TPL;
    }
    if (rotInp && document.activeElement !== rotInp) {
      rotInp.value = String(f.autoRotateSec || 20);
    }
    if (statusBox) {
      const promoTargets = localState.targets.filter((gt) => gt.promoEnabled && !gt.canGoLive && gt.currentFollowers < gt.goalFollowers);
      if (f.enabled && promoTargets.length > 0) {
        statusBox.className = 'cookies-detect-box detect-ok';
        statusBox.innerHTML = `<div class="cookie-detect-title">Embudo ACTIVO rotando ${promoTargets.length} cuenta(s): ${promoTargets.map((t) => `@${esc(t.handle)}`).join(', ')}</div>`;
      } else if (promoTargets.length > 0) {
        statusBox.className = 'cookies-detect-box';
        statusBox.innerHTML = `<div class="cookie-detect-title">${promoTargets.length} cuenta(s) listas para promocionar. Pulsa "Aplicar Ahora a LIVEs Activos".</div>`;
      } else {
        statusBox.className = 'cookies-detect-box';
        statusBox.innerHTML = '<div class="cookie-detect-title">Agrega al menos una cuenta con Promo LIVE activa para alimentar el embudo.</div>';
      }
    }
  }

  function renderClipJobs() {
    const box = el('growthJobStatus');
    if (!box) return;
    const latest = localState.jobs[0];
    if (!latest) {
      box.style.display = 'none';
      return;
    }
    box.style.display = 'block';
    const cls = latest.status === 'error' ? 'detect-err' : latest.status === 'ready' ? 'detect-ok' : '';
    box.className = `cookies-detect-box ${cls}`;
    box.innerHTML = `<div class="cookie-detect-title"><strong>${esc(latest.progressText || latest.status)}</strong></div>`;
  }

  function renderClips() {
    const cnt = el('growthClipsCount');
    if (cnt) cnt.textContent = String(localState.clips.length || 0);
    const grid = el('growthClipsGrid');
    if (!grid) return;
    const isYT = activePlatform === 'youtube';
    const isFB = activePlatform === 'facebook';
    const isTT = !isYT && !isFB;

    if (!localState.clips.length) {
      const emptyHint = isYT
        ? 'Busca un video arriba para recortarlo en vertical 9:16 y subirlo a YouTube Shorts.'
        : isFB
          ? 'Busca un video arriba para recortarlo en vertical 9:16 y publicarlo como Facebook Reel.'
          : 'Activa el piloto automático o busca un video arriba para generar y subir un TikTok vertical 1080x1920.';
      grid.innerHTML = `
        <div class="empty-state" style="padding:20px;grid-column:1/-1;">
          <p>Aún no has renderizado clips 9:16.</p>
          <small>${emptyHint}</small>
        </div>`;
      return;
    }

    grid.innerHTML = localState.clips.map((c) => {
      const available = c.fileStatus !== 'missing';
      const unindexed = c.fileStatus === 'unindexed';
      const url = c.url || '/clips-assets/' + encodeURIComponent(c.filename);
      const isCDrama = Boolean(c.seriesId || c.part || ['cdrama_narrated', 'epic_moments'].includes(c.sourceMode));
      const queueStatus = c.queueStatus || (isCDrama ? 'unlinked' : '');
      const queueLabels = {
        pending: 'Cola: pendiente',
        published: 'Cola: parte publicada',
        unavailable: 'Cola: parte no disponible',
        unlinked: 'Serie y parte sin identificar'
      };
      const needsVerification = c.uploadStatus === 'uploading';
      const reconcile = c.uploadStatus === 'confirmed_pending_queue';
      const stLabel = c.posted ? 'Publicado'
        : reconcile ? 'Confirmado en TikTok · falta actualizar cola'
        : needsVerification ? 'Publicación en curso o pendiente de verificar'
        : c.uploadStatus === 'dry_run_ok' ? 'Simulación OK'
        : ['error', 'captcha_required', 'auth_expired'].includes(c.uploadStatus) ? 'Error de subida'
        : 'Pendiente';
      const stClass = c.posted ? 'tag-accent' : '';
      const canUploadTikTok = (available || reconcile) && !unindexed && !c.posted
        && (reconcile || (!['published', 'unavailable', 'unlinked'].includes(queueStatus) && !needsVerification));
      const primaryActionBtn = isTT
        ? canUploadTikTok ? `<button type="button" class="btn btn-sm btn-primary gc-btn" data-act="upload" data-id="${esc(c.id)}">${uiIcon('upload')} ${reconcile ? 'Actualizar cola' : 'TikTok'}</button>` : ''
        : !available || unindexed ? '' : isYT
          ? `<button type="button" class="btn btn-sm btn-primary gc-btn" data-act="upload-yt" data-id="${esc(c.id)}" title="Subir este clip 9:16 a YouTube Shorts">${uiIcon('upload')} YT Shorts</button>`
          : `<button type="button" class="btn btn-sm btn-primary gc-btn" data-act="upload-fb" data-id="${esc(c.id)}" title="Publicar este clip 9:16 como Facebook Reel">${uiIcon('upload')} Publicar Reel</button>`;

      return `
      <article class="growth-clip-card" data-clip-id="${esc(c.id)}">
        <div class="growth-clip-video-wrap">
          ${available ? `<video controls preload="none" playsinline src="${esc(url)}"></video>` : '<span class="hint">MP4 ausente en disco</span>'}
        </div>
        <div class="growth-clip-body">
          <div class="growth-clip-head">
            <strong>${esc(c.hookText || c.sourceTitle || 'Clip 9:16')}</strong>
            ${unindexed ? '<span class="tag">MP4 sin indexar</span>' : isTT ? `<span class="tag ${stClass}">${esc(stLabel)}</span>` : ''}
          </div>
          ${c.seriesId && c.part ? `<div class="hint">${esc(c.seriesTitle || c.seriesId)} · Parte ${esc(c.part)}</div>` : ''}
          ${queueLabels[queueStatus] ? `<div class="hint">${esc(queueLabels[queueStatus])}</div>` : ''}
          <div class="growth-clip-meta">
            ${isTT && c.targetHandle ? `<span>@${esc(c.targetHandle)}</span> • ` : ''}
            ${c.autoGenerated ? '<span>Auto</span> • ' : ''}
            ${c.durationSec ? `<span>${Number(c.durationSec)}s</span> • ` : ''}<span>${Number(c.sizeMB || 0)} MB</span>${c.quality ? ` • <span>${esc(c.quality)}</span>` : ''}
            ${c.remotionUsed ? ' • <span class="cdrama-pill cdrama-badge-remotion">✨ Remotion</span>' : ''}
            ${Number(c.suspenseScore) > 0 ? ` • <span class="cdrama-pill cdrama-badge-score">🔥 ${Math.round(Number(c.suspenseScore))}/100</span>` : ''}
            ${c.momentType ? ` • <span class="cdrama-pill cdrama-badge-moment">${esc(formatMomentTypeLabel(c.momentType))}</span>` : ''}
            ${c.dubbed ? ` • <span class="tag tag-accent">🎙️ Doblado ${esc(String(c.detectedLanguage || '').toUpperCase())}→ES</span>` : ''}
            ${(Number(c.sfxCount) || 0) > 0 ? ` • <span class="tag">🔊 ${Number(c.sfxCount)} SFX</span>` : ''}
            ${c.subtitled ? ' • <span class="tag">💬 Subs</span>' : ''}
          </div>
          ${c.storyBeat ? `<div class="hint" style="margin:0;font-size:0.75rem;">${esc(c.storyBeat)}</div>` : ''}
          ${isTT && c.uploadError ? `<div class="growth-ap-error" style="margin-top:0;">${esc(c.uploadError)}</div>` : ''}
          ${!unindexed ? `<textarea class="growth-clip-copybox" readonly rows="3">${esc(c.postText || '')}</textarea>` : ''}
          <div class="growth-clip-actions">
            ${primaryActionBtn}
            ${isFB ? '<button type="button" class="btn btn-sm btn-neutral-sm" data-open-platform="facebook" data-open-tab="facebook-reels">Ir a Facebook Reels</button>' : ''}
            ${!unindexed ? `<button type="button" class="btn btn-sm btn-accent-sm gc-btn" data-act="copy" data-id="${esc(c.id)}">${uiIcon('copy')} Copiar</button>` : ''}
            ${available ? `<a href="${esc(url)}" download="${esc(c.filename)}" class="btn btn-sm btn-neutral-sm">${uiIcon('download')} MP4</a>` : ''}
            ${isTT && !c.posted && !queueStatus && !unindexed ? `<button type="button" class="btn btn-sm btn-neutral-sm gc-btn" data-act="posted" data-id="${esc(c.id)}" title="Marcar manualmente como subido">${uiIcon('check')}</button>` : ''}
            ${!unindexed && !needsVerification && !reconcile ? `<button type="button" class="btn btn-sm btn-danger-sm gc-btn" data-act="delete" data-id="${esc(c.id)}" title="Eliminar clip" aria-label="Eliminar clip">${uiIcon('trash')}</button>` : ''}
          </div>
        </div>
      </article>
    `;
    }).join('');
  }

  function renderYtResults() {
    const box = el('growthYtResults');
    if (!box) return;
    if (localState.ytSearching) {
      box.innerHTML = '<div class="hint" style="padding:10px;">Buscando clips en YouTube...</div>';
      return;
    }
    if (!localState.ytItems.length) {
      box.innerHTML = '';
      return;
    }
    box.innerHTML = localState.ytItems.map((it) => `
      <div class="growth-yt-item">
        <img src="${esc(it.cover)}" alt="" loading="lazy" />
        <div class="growth-yt-info">
          <strong title="${esc(it.title)}">${esc(it.title)}</strong>
          <small>${esc(it.channel_name || it.handle)} • ${formatCompactNum(it.viewers || it.views)} vistas • ${esc(it.duration_text || 'VOD')}</small>
        </div>
        <button type="button" class="btn btn-sm btn-primary growth-yt-pick"
          data-url="${esc(it.watch_url || it.live_url)}"
          data-title="${esc(it.title)}"
          data-dur="${Number(it.duration_sec) || 20}">Usar</button>
      </div>
    `).join('');
  }

  function renderPublishHistory() {
    const cnt = el('growthPubHistCount');
    const box = el('growthPublishHistory');
    const list = Array.isArray(localState.publishHistory) ? localState.publishHistory : [];
    if (cnt) cnt.textContent = String(list.length);
    if (!box) return;
    if (!list.length) {
      box.innerHTML = '<div class="hint" style="padding:10px;">Sin publicaciones guardadas aún. Cada video que suba el piloto quedará registrado aquí permanentemente.</div>';
      return;
    }
    box.innerHTML = list.slice(0, 35).map((p) => {
      const dt = p.publishedAt ? new Date(p.publishedAt).toLocaleString([], { month: '2-digit', day: '2-digit', hour: '2-digit', minute: '2-digit' }) : '';
      return `
        <div class="growth-activity-item lvl-success">
          <span class="growth-activity-time">${esc(dt)}</span>
          <div class="growth-activity-msg">
            <strong>@${esc(p.targetHandle || 'cuenta')}</strong> • ${esc(p.hookText || p.sourceTitle || p.clipId)}
            <div class="hint" style="margin-top:2px;">
              ${p.topic ? `Tema: <b>${esc(p.topic)}</b> • ` : ''}${p.durationSec || 0}s • ${esc(p.visibility || 'public')}${p.followersAtPost !== null && p.followersAtPost !== undefined ? ` • ${p.followersAtPost} seg. al subir` : ''}
            </div>
          </div>
        </div>
      `;
    }).join('');
  }

  let applyQueueSnapshot;

  function applySnapshot(snapshot) {
    if (!snapshot || typeof snapshot !== 'object') return;
    if (Array.isArray(snapshot.targets)) localState.targets = snapshot.targets;
    if (snapshot.funnel) localState.funnel = snapshot.funnel;
    if (Array.isArray(snapshot.clips)) localState.clips = snapshot.clips;
    if (Array.isArray(snapshot.publishHistory)) localState.publishHistory = snapshot.publishHistory;
    const jobs = snapshot.activeJobs || snapshot.jobs;
    if (Array.isArray(jobs)) localState.jobs = jobs.slice().sort((a, b) => String(b.startedAt || '').localeCompare(String(a.startedAt || ''))).slice(0, 10);
    if (Array.isArray(snapshot.activityLogs)) localState.activityLogs = snapshot.activityLogs;
    if (snapshot.busy) localState.busy = snapshot.busy;
    if (snapshot.vaapiSupported !== undefined) localState.vaapiSupported = Boolean(snapshot.vaapiSupported);
    if (snapshot.globalPaused !== undefined) localState.globalPaused = Boolean(snapshot.globalPaused);
    if (snapshot.storage) localState.storage = snapshot.storage;
    renderCountBadge();
    renderGlobalSafetyControls();
    populateAccountLinks();
    renderTargets();
    renderActivityFeed();
    renderFunnelForm();
    renderClipJobs();
    renderClips();
    renderPublishHistory();
    if (Array.isArray(snapshot.cdramaSeries)) applyQueueSnapshot?.(snapshot.cdramaSeries);
    window.Projecto9xPro?.updateGrowthSummary?.(snapshot);
    window.Projecto9xHub?.updateData?.({ growth: localState });
    window.Projecto9xFacebook?.refresh?.();
  }

  function applyJobUpdate(job) {
    if (!job || !job.id) return;
    const idx = localState.jobs.findIndex((j) => j.id === job.id);
    if (idx === -1) localState.jobs.unshift(job);
    else localState.jobs[idx] = job;
    localState.jobs = localState.jobs.slice(0, 10);
    renderClipJobs();
    if (job.status === 'ready') {
      deps.notify?.(job.progressText || `Clip 9:16 listo (${job.clip?.sizeMB || '?'} MB).`);
    } else if (job.status === 'error') {
      deps.notify?.(`Error: ${job.error || job.progressText}`, true);
    }
  }

  function applyActivityLog(entry) {
    if (!entry || !entry.id) return;
    localState.activityLogs = [entry, ...localState.activityLogs.filter((l) => l.id !== entry.id)].slice(0, 30);
    renderActivityFeed();
  }

  function readDaysChecked(containerId) {
    const wrap = el(containerId);
    if (!wrap) return [0, 1, 2, 3, 4, 5, 6];
    const days = Array.from(wrap.querySelectorAll('input[type="checkbox"]:checked')).map((i) => Number(i.value));
    return days.length ? days : [0, 1, 2, 3, 4, 5, 6];
  }

  function setDaysChecked(containerId, days = [0, 1, 2, 3, 4, 5, 6]) {
    const wrap = el(containerId);
    if (!wrap) return;
    const set = new Set((Array.isArray(days) && days.length ? days : [0, 1, 2, 3, 4, 5, 6]).map(Number));
    wrap.querySelectorAll('input[type="checkbox"]').forEach((cb) => {
      cb.checked = set.has(Number(cb.value));
    });
  }

  function syncAutopilotSuspenseRow() {
    const row = el('growthApSuspenseRow');
    if (!row) return;
    const mode = el('growthApSourceMode')?.value || 'cdrama_narrated';
    const isSuspense = mode === 'cdrama_narrated' || mode === 'epic_moments';
    row.classList.toggle('is-highlighted', isSuspense);
  }

  function resetTargetForm() {
    if (el('growthTargetEditId')) el('growthTargetEditId').value = '';
    if (el('growthEditBanner')) el('growthEditBanner').style.display = 'none';
    if (el('growthSaveTargetBtn')) el('growthSaveTargetBtn').textContent = 'Guardar Campaña';
    if (el('growthTargetHandle')) el('growthTargetHandle').value = '';
    if (el('growthTargetLabel')) el('growthTargetLabel').value = '';
    if (el('growthTargetAccountSelect')) el('growthTargetAccountSelect').value = '';
    if (el('growthTargetNiche')) el('growthTargetNiche').value = 'gaming';
    if (el('growthTargetCurrent')) el('growthTargetCurrent').value = '0';
    if (el('growthTargetGoal')) el('growthTargetGoal').value = '1000';
    if (el('growthTargetCta')) el('growthTargetCta').value = '';
    if (el('growthTargetPromo')) el('growthTargetPromo').checked = true;
    if (el('growthApEnabled')) el('growthApEnabled').checked = false;
    if (el('growthApSourceMode')) el('growthApSourceMode').value = 'cdrama_narrated';
    if (el('growthApSuspenseLevel')) el('growthApSuspenseLevel').value = 'high';
    if (el('growthApRenderEngine')) el('growthApRenderEngine').value = 'hybrid_remotion';
    syncAutopilotSuspenseRow();
    if (el('growthApTopics')) el('growthApTopics').value = '';
    if (el('growthApVideosPerDay')) el('growthApVideosPerDay').value = '2';
    if (el('growthApIntervalMin')) el('growthApIntervalMin').value = '240';
    if (el('growthApJitterMin')) el('growthApJitterMin').value = '15';
    if (el('growthApHoursStart')) el('growthApHoursStart').value = '8';
    if (el('growthApHoursEnd')) el('growthApHoursEnd').value = '23';
    if (el('growthApPollMin')) el('growthApPollMin').value = '15';
    if (el('growthApVisibility')) el('growthApVisibility').value = 'public';
    if (el('growthApUseVpn')) el('growthApUseVpn').value = '1';
    if (el('growthApCooldownHours')) el('growthApCooldownHours').value = '';
    if (el('growthApClipDur')) el('growthApClipDur').value = '45';
    if (el('growthApHookDur')) el('growthApHookDur').value = '5';
    if (el('growthApQuality')) el('growthApQuality').value = '1080p30';
    if (el('growthApMode')) el('growthApMode').value = 'vertical_blur';
    if (el('growthApStyle')) el('growthApStyle').value = 'tiktok';
    if (el('growthApAiLang')) el('growthApAiLang').value = 'es';
    if (el('growthApAiTone')) el('growthApAiTone').value = 'viral';
    if (el('growthApBurnHook')) el('growthApBurnHook').checked = true;
    if (el('growthApBurnBadge')) el('growthApBurnBadge').checked = false;
    if (el('growthApProgressBar')) el('growthApProgressBar').checked = true;
    if (el('growthApAntiDup')) el('growthApAntiDup').checked = true;
    if (el('growthApMirror')) el('growthApMirror').checked = false;
    if (el('growthApLoudnorm')) el('growthApLoudnorm').checked = true;
    if (el('growthApAllowComments')) el('growthApAllowComments').checked = true;
    if (el('growthApAllowDuet')) el('growthApAllowDuet').checked = true;
    if (el('growthApAllowStitch')) el('growthApAllowStitch').checked = true;
    if (el('growthApPauseWhileLive')) el('growthApPauseWhileLive').checked = true;
    if (el('growthApChannels')) el('growthApChannels').value = '';
    if (el('growthApMinViews')) el('growthApMinViews').value = '0';
    if (el('growthApExclude')) el('growthApExclude').value = '';
    if (el('growthApManualQueue')) el('growthApManualQueue').value = '';
    setDaysChecked('growthApDaysRow', [0, 1, 2, 3, 4, 5, 6]);
    if (el('growthApHashtags')) el('growthApHashtags').value = '';
    if (el('growthApBadge')) el('growthApBadge').value = '';
    if (el('growthApShortOnly')) el('growthApShortOnly').checked = false;
    if (el('growthApAutoUpload')) el('growthApAutoUpload').checked = true;
    if (el('growthApReviewOnly')) el('growthApReviewOnly').checked = false;
    if (el('growthApCrossAntiDupe')) el('growthApCrossAntiDupe').checked = true;
    if (el('growthApPauseOnGoal')) el('growthApPauseOnGoal').checked = true;
    if (el('growthApDeleteAfter')) el('growthApDeleteAfter').checked = false;
  }

  function loadTargetIntoForm(gt) {
    if (!gt) return;
    const ap = gt.autopilot || {};
    if (el('growthTargetEditId')) el('growthTargetEditId').value = gt.id;
    if (el('growthEditBanner')) el('growthEditBanner').style.display = 'block';
    if (el('growthEditBannerText')) el('growthEditBannerText').textContent = `Editando campaña @${gt.handle}`;
    if (el('growthSaveTargetBtn')) el('growthSaveTargetBtn').textContent = `Actualizar @${gt.handle}`;
    if (el('growthTargetHandle')) el('growthTargetHandle').value = `@${gt.handle}`;
    if (el('growthTargetLabel')) el('growthTargetLabel').value = gt.label || '';
    if (el('growthTargetAccountSelect')) el('growthTargetAccountSelect').value = gt.accountId || '';
    if (el('growthTargetNiche')) el('growthTargetNiche').value = gt.niche || 'gaming';
    if (el('growthTargetCurrent')) el('growthTargetCurrent').value = String(gt.currentFollowers || 0);
    if (el('growthTargetGoal')) el('growthTargetGoal').value = String(gt.goalFollowers || 1000);
    if (el('growthTargetCta')) el('growthTargetCta').value = gt.promoCta || '';
    if (el('growthTargetPromo')) el('growthTargetPromo').checked = Boolean(gt.promoEnabled);
    if (el('growthApEnabled')) el('growthApEnabled').checked = Boolean(ap.enabled);
    if (el('growthApSourceMode')) el('growthApSourceMode').value = ap.sourceMode || 'hybrid';
    if (el('growthApSuspenseLevel')) el('growthApSuspenseLevel').value = ap.suspenseLevel || 'high';
    if (el('growthApRenderEngine')) el('growthApRenderEngine').value = ap.renderEngine || 'hybrid_remotion';
    syncAutopilotSuspenseRow();
    if (el('growthApTopics')) el('growthApTopics').value = (ap.topics || []).join(', ');
    if (el('growthApVideosPerDay')) el('growthApVideosPerDay').value = String(ap.videosPerDay || 2);
    if (el('growthApIntervalMin')) el('growthApIntervalMin').value = String(ap.minIntervalMin || 240);
    if (el('growthApJitterMin')) el('growthApJitterMin').value = String(ap.jitterMin ?? 15);
    if (el('growthApHoursStart')) el('growthApHoursStart').value = String(ap.activeHoursStart ?? 8);
    if (el('growthApHoursEnd')) el('growthApHoursEnd').value = String(ap.activeHoursEnd ?? 23);
    if (el('growthApPollMin')) el('growthApPollMin').value = String(ap.pollIntervalMin || 15);
    if (el('growthApVisibility')) el('growthApVisibility').value = ap.visibility || 'public';
    if (el('growthApUseVpn')) el('growthApUseVpn').value = ap.useVpn === false ? '0' : '1';
    if (el('growthApCooldownHours')) el('growthApCooldownHours').value = '';
    if (el('growthApClipDur')) el('growthApClipDur').value = String(ap.clipDurationSec || 45);
    if (el('growthApHookDur')) el('growthApHookDur').value = String(ap.hookDurationSec ?? 5);
    if (el('growthApQuality')) el('growthApQuality').value = ap.quality || '1080p30';
    if (el('growthApMode')) el('growthApMode').value = ap.mode || 'vertical_blur';
    if (el('growthApStyle')) el('growthApStyle').value = ap.style || 'tiktok';
    if (el('growthApAiLang')) el('growthApAiLang').value = ap.aiLanguage || 'es';
    if (el('growthApAiTone')) el('growthApAiTone').value = ap.aiTone || 'viral';
    if (el('growthApBurnHook')) el('growthApBurnHook').checked = ap.burnHook !== false;
    if (el('growthApBurnBadge')) el('growthApBurnBadge').checked = Boolean(ap.burnBadge);
    if (el('growthApProgressBar')) el('growthApProgressBar').checked = ap.progressBar !== false;
    if (el('growthApAntiDup')) el('growthApAntiDup').checked = ap.antiDuplicate !== false;
    if (el('growthApMirror')) el('growthApMirror').checked = Boolean(ap.mirror);
    if (el('growthApLoudnorm')) el('growthApLoudnorm').checked = ap.loudnorm !== false;
    if (el('growthApAllowComments')) el('growthApAllowComments').checked = ap.allowComments !== false;
    if (el('growthApAllowDuet')) el('growthApAllowDuet').checked = ap.allowDuet !== false;
    if (el('growthApAllowStitch')) el('growthApAllowStitch').checked = ap.allowStitch !== false;
    if (el('growthApPauseWhileLive')) el('growthApPauseWhileLive').checked = ap.pauseWhileLive !== false;
    if (el('growthApChannels')) el('growthApChannels').value = (ap.sourceChannels || []).map((c) => `@${c}`).join(', ');
    if (el('growthApMinViews')) el('growthApMinViews').value = String(ap.minViews || 0);
    if (el('growthApExclude')) el('growthApExclude').value = (ap.excludeKeywords || []).join(', ');
    if (el('growthApManualQueue')) el('growthApManualQueue').value = (ap.manualQueue || []).join('\n');
    setDaysChecked('growthApDaysRow', ap.activeDays || [0, 1, 2, 3, 4, 5, 6]);
    if (el('growthApHashtags')) el('growthApHashtags').value = ap.customHashtags || '';
    if (el('growthApBadge')) el('growthApBadge').value = ap.customBadge || '';
    if (el('growthApShortOnly')) el('growthApShortOnly').checked = Boolean(ap.shortOnly);
    if (el('growthApAutoUpload')) el('growthApAutoUpload').checked = ap.autoUpload !== false;
    if (el('growthApReviewOnly')) el('growthApReviewOnly').checked = Boolean(ap.reviewOnly);
    if (el('growthApCrossAntiDupe')) el('growthApCrossAntiDupe').checked = ap.preventCrossAccountDupes !== false;
    if (el('growthApPauseOnGoal')) el('growthApPauseOnGoal').checked = ap.pauseOnGoal !== false;
    if (el('growthApDeleteAfter')) el('growthApDeleteAfter').checked = Boolean(ap.deleteAfterUpload);

    el('growthTargetForm')?.scrollIntoView({ behavior: 'smooth', block: 'start' });
    el('growthApTopics')?.focus();
  }

  async function saveTarget() {
    const editId = el('growthTargetEditId')?.value?.trim() || '';
    const rawHandle = cleanHandle(el('growthTargetHandle')?.value || '');
    const accountId = el('growthTargetAccountSelect')?.value || '';
    const linkedAcc = accountId ? (deps.getAccounts() || []).find((a) => a.id === accountId) : null;
    const handle = rawHandle || cleanHandle(linkedAcc?.username || '');
    if (!handle) {
      deps.notify?.('Selecciona una cuenta TikTok o escribe un @usuario.', true);
      return;
    }

    const rawTopics = String(el('growthApTopics')?.value || '')
      .split(/[\n,;]+/)
      .map((s) => s.trim())
      .filter(Boolean);

    const numOr = (id, def) => {
      const raw = el(id)?.value;
      if (raw === '' || raw === null || raw === undefined) return def;
      const n = Number(raw);
      return Number.isFinite(n) ? n : def;
    };

    const autopilot = {
      enabled: Boolean(el('growthApEnabled')?.checked),
      sourceMode: el('growthApSourceMode')?.value || 'hybrid',
      suspenseLevel: el('growthApSuspenseLevel')?.value || 'high',
      renderEngine: el('growthApRenderEngine')?.value || 'hybrid_remotion',
      topics: rawTopics,
      sourceChannels: String(el('growthApChannels')?.value || ''),
      excludeKeywords: String(el('growthApExclude')?.value || ''),
      minViews: numOr('growthApMinViews', 0),
      manualQueue: String(el('growthApManualQueue')?.value || ''),
      videosPerDay: numOr('growthApVideosPerDay', 3),
      minIntervalMin: numOr('growthApIntervalMin', 180),
      jitterMin: numOr('growthApJitterMin', 15),
      activeHoursStart: numOr('growthApHoursStart', 8),
      activeHoursEnd: numOr('growthApHoursEnd', 23),
      activeDays: readDaysChecked('growthApDaysRow'),
      pauseWhileLive: Boolean(el('growthApPauseWhileLive')?.checked),
      pollIntervalMin: numOr('growthApPollMin', 15),
      visibility: el('growthApVisibility')?.value || 'public',
      clipDurationSec: numOr('growthApClipDur', 22),
      hookDurationSec: numOr('growthApHookDur', 5),
      quality: el('growthApQuality')?.value || '1080p30',
      mode: el('growthApMode')?.value || 'vertical_blur',
      style: el('growthApStyle')?.value || 'tiktok',
      burnHook: Boolean(el('growthApBurnHook')?.checked),
      burnBadge: Boolean(el('growthApBurnBadge')?.checked),
      progressBar: Boolean(el('growthApProgressBar')?.checked),
      antiDuplicate: Boolean(el('growthApAntiDup')?.checked),
      mirror: Boolean(el('growthApMirror')?.checked),
      loudnorm: Boolean(el('growthApLoudnorm')?.checked),
      aiLanguage: el('growthApAiLang')?.value || 'es',
      aiTone: el('growthApAiTone')?.value || 'viral',
      allowComments: Boolean(el('growthApAllowComments')?.checked),
      allowDuet: Boolean(el('growthApAllowDuet')?.checked),
      allowStitch: Boolean(el('growthApAllowStitch')?.checked),
      customHashtags: el('growthApHashtags')?.value?.trim() || '',
      customBadge: el('growthApBadge')?.value?.trim() || '',
      shortOnly: Boolean(el('growthApShortOnly')?.checked),
      autoUpload: Boolean(el('growthApAutoUpload')?.checked),
      reviewOnly: Boolean(el('growthApReviewOnly')?.checked),
      preventCrossAccountDupes: el('growthApCrossAntiDupe') ? Boolean(el('growthApCrossAntiDupe').checked) : true,
      pauseOnGoal: Boolean(el('growthApPauseOnGoal')?.checked),
      deleteAfterUpload: Boolean(el('growthApDeleteAfter')?.checked),
      useVpn: el('growthApUseVpn') ? el('growthApUseVpn').value !== '0' : true,
      ...(el('growthApCooldownHours')?.value !== '' && el('growthApCooldownHours')?.value !== undefined
        ? { cooldownHours: Number(el('growthApCooldownHours').value) }
        : {})
    };

    const payload = {
      ...(editId ? { id: editId } : {}),
      handle,
      label: el('growthTargetLabel')?.value?.trim() || `@${handle}`,
      accountId,
      niche: el('growthTargetNiche')?.value || 'gaming',
      currentFollowers: Number(el('growthTargetCurrent')?.value) || 0,
      goalFollowers: Number(el('growthTargetGoal')?.value) || 1000,
      promoEnabled: Boolean(el('growthTargetPromo')?.checked),
      promoCta: el('growthTargetCta')?.value?.trim() || '',
      autopilot
    };

    try {
      const res = await deps.apiJson('/api/growth/targets', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify(payload)
      });
      applySnapshot(res);
      resetTargetForm();
      deps.notify?.(
        `Campaña @${handle} ${editId ? 'actualizada' : 'guardada'}` +
        (autopilot.enabled ? ' — Piloto Automático ACTIVADO.' : '.')
      );
    } catch (err) {
      deps.notify?.(err.message, true);
    }
  }

  async function syncAllFollowers() {
    const btn = el('growthSyncAllBtn');
    if (btn) btn.disabled = true;
    try {
      deps.notify?.('Leyendo seguidores reales de TikTok vía VPN...');
      const res = await deps.apiJson('/api/growth/targets/sync-all-followers', { method: 'POST' });
      applySnapshot(res);
      const okCount = (res.results || []).filter((r) => r.ok).length;
      deps.notify?.(`Seguidores actualizados en ${okCount}/${(res.results || []).length} campaña(s).`);
    } catch (err) {
      deps.notify?.(err.message, true);
    } finally {
      if (btn) btn.disabled = false;
    }
  }

  async function handleTargetListClick(e) {
    const btn = e.target.closest('.gt-btn');
    if (!btn) return;
    const id = btn.dataset.id;
    const act = btn.dataset.act;
    const gt = localState.targets.find((t) => t.id === id);
    if (!gt) return;

    if (act === 'edit-campaign') {
      loadTargetIntoForm(gt);
      return;
    }

    if (act === 'select-clip') {
      if (el('growthClipTargetSelect')) el('growthClipTargetSelect').value = gt.id;
      el('growthClipUrl')?.focus();
      deps.notify?.(`Clips configurados para impulsar a @${gt.handle}`);
      return;
    }

    try {
      btn.disabled = true;
      if (act === 'toggle-autopilot') {
        const nextEnabled = !gt.autopilot?.enabled;
        const res = await deps.apiJson(`/api/growth/targets/${encodeURIComponent(id)}/autopilot`, {
          method: 'PATCH',
          headers: { 'Content-Type': 'application/json' },
          body: JSON.stringify({ enabled: nextEnabled })
        });
        applySnapshot(res);
        deps.notify?.(nextEnabled
          ? `Piloto automático ACTIVADO para @${gt.handle}.`
          : `Piloto automático pausado para @${gt.handle}.`);
      } else if (act === 'run-now' || act === 'dry-run') {
        const dryRun = act === 'dry-run';
        const res = await deps.apiJson(`/api/growth/targets/${encodeURIComponent(id)}/autopilot/run-now`, {
          method: 'POST',
          headers: { 'Content-Type': 'application/json' },
          body: JSON.stringify({ dryRun })
        });
        applySnapshot(res);
        deps.notify?.(res.message || (dryRun ? 'Simulación iniciada.' : 'Ciclo automático iniciado.'));
      } else if (act === 'sync-followers') {
        deps.notify?.(`Leyendo seguidores actuales de @${gt.handle} en TikTok...`);
        const res = await deps.apiJson(`/api/growth/targets/${encodeURIComponent(id)}/sync-followers`, { method: 'POST' });
        applySnapshot(res);
        if (res.sync?.ok) {
          const cur = res.sync.target?.currentFollowers ?? gt.currentFollowers;
          const delta = res.sync.delta || 0;
          deps.notify?.(`@${gt.handle}: ${cur.toLocaleString()} seguidores${delta > 0 ? ` (+${delta})` : ''}.`);
        } else {
          deps.notify?.(res.sync?.error || 'No se pudo leer el perfil público.', true);
        }
      } else if (act === 'check-studio') {
        deps.notify?.(`Verificando cookies de @${gt.handle} en TikTok Studio vía VPN...`);
        const res = await deps.apiJson(`/api/growth/targets/${encodeURIComponent(id)}/check-upload-session`, { method: 'POST' });
        applySnapshot(res);
        if (res.session?.ok) {
          deps.notify?.(res.session.status_text || `Sesión Studio lista para @${gt.handle}.`);
        } else {
          deps.notify?.(res.session?.error || 'Sesión no válida en TikTok Studio.', true);
        }
      } else if (act === 'toggle-vpn') {
        const nextVpn = gt.autopilot?.useVpn === false;
        const res = await deps.apiJson(`/api/growth/targets/${encodeURIComponent(id)}/autopilot`, {
          method: 'PATCH',
          headers: { 'Content-Type': 'application/json' },
          body: JSON.stringify({ useVpn: nextVpn })
        });
        applySnapshot(res);
        deps.notify?.(`Red de @${gt.handle} cambiada a ${nextVpn ? 'VPN Aislado (ProtonVPN)' : 'IP Directa del Servidor'}.`);
      } else if (act === 'toggle-cooldown') {
        const isActive = Boolean(gt.autopilot?.cooldownUntil && Date.parse(gt.autopilot.cooldownUntil) > Date.now());
        const hours = isActive ? 0 : 48;
        const res = await deps.apiJson(`/api/growth/targets/${encodeURIComponent(id)}/cooldown`, {
          method: 'POST',
          headers: { 'Content-Type': 'application/json' },
          body: JSON.stringify({ hours })
        });
        applySnapshot(res);
        deps.notify?.(hours > 0 ? `Cooldown de 48h activado para @${gt.handle}.` : `Cooldown cancelado para @${gt.handle}.`);
      } else if (act === 'audit-fyp') {
        deps.notify?.(`Auditando elegibilidad FYP y vistas de @${gt.handle} en TikTok Studio (puede tardar ~30s)...`);
        const res = await deps.apiJson(`/api/growth/targets/${encodeURIComponent(id)}/audit-fyp`, { method: 'POST' });
        applySnapshot(res);
        if (res.audit?.ok) {
          if (res.audit.fypBlockedCount > 0) {
            deps.notify?.(`⚠️ @${gt.handle}: ${res.audit.fypBlockedCount}/${res.audit.fypChecked} videos recientes bloqueados para Para Ti (prom. ${res.audit.avgViews} vistas).`, true);
          } else {
            deps.notify?.(`✅ @${gt.handle}: ${res.audit.fypChecked}/${res.audit.fypChecked} videos aptos para Para Ti (prom. ${res.audit.avgViews} vistas).`);
          }
        } else {
          deps.notify?.(res.audit?.error || 'No se pudo completar la auditoría FYP.', true);
        }
      } else if (act === 'edit-num') {
        const val = prompt(`Seguidores actuales de @${gt.handle}:`, String(gt.currentFollowers || 0));
        if (val === null) { btn.disabled = false; return; }
        const num = Math.max(0, Math.floor(Number(val)));
        if (!Number.isFinite(num)) { deps.notify?.('Número inválido.', true); btn.disabled = false; return; }
        const res = await deps.apiJson(`/api/growth/targets/${encodeURIComponent(id)}`, {
          method: 'PATCH',
          headers: { 'Content-Type': 'application/json' },
          body: JSON.stringify({ followersAbsolute: num })
        });
        applySnapshot(res);
      } else if (act === 'toggle-promo') {
        const res = await deps.apiJson(`/api/growth/targets/${encodeURIComponent(id)}`, {
          method: 'PATCH',
          headers: { 'Content-Type': 'application/json' },
          body: JSON.stringify({ promoEnabled: !gt.promoEnabled })
        });
        applySnapshot(res);
      } else if (act === 'verify') {
        deps.notify?.(`Verificando permiso LIVE de @${gt.handle} vía VPN...`);
        const res = await deps.apiJson(`/api/growth/targets/${encodeURIComponent(id)}/verify`, { method: 'POST' });
        applySnapshot(res);
        if (res.verify?.can_stream) {
          deps.notify?.(`@${gt.handle} ya tiene permiso LIVE activado.`);
        } else {
          deps.notify?.(`Estado @${gt.handle}: ${res.verify?.status_text || 'Aún sin permiso LIVE'}`, !res.verify?.valid);
        }
      } else if (act === 'delete') {
        if (!confirm(`¿Eliminar campaña @${gt.handle}?`)) { btn.disabled = false; return; }
        const res = await deps.apiJson(`/api/growth/targets/${encodeURIComponent(id)}`, { method: 'DELETE' });
        applySnapshot(res);
      }
    } catch (err) {
      deps.notify?.(err.message, true);
    } finally {
      btn.disabled = false;
    }
  }

  async function saveFunnel(applyNow) {
    const payload = {
      enabled: applyNow ? true : Boolean(el('growthFunnelEnabled')?.checked),
      includeExistingDonation: Boolean(el('growthFunnelKeepDonation')?.checked),
      template: el('growthFunnelTemplate')?.value?.trim() || DEFAULT_FUNNEL_TPL,
      autoRotateSec: Number(el('growthFunnelRotateSec')?.value) || 20,
      applyNow: Boolean(applyNow)
    };
    try {
      const res = await deps.apiJson('/api/growth/funnel', {
        method: 'PATCH',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify(payload)
      });
      applySnapshot(res);
      if (applyNow) {
        const count = res.sync?.appliedStreamIds?.length || 0;
        deps.notify?.(count > 0
          ? `Embudo aplicado en vivo a ${count} transmisión(es) activa(s).`
          : 'Embudo guardado (se activará al lanzar un directo con banner).');
      } else {
        deps.notify?.('Configuración del embudo guardada.');
      }
    } catch (err) {
      deps.notify?.(err.message, true);
    }
  }

  async function searchClips(keywordOverride = null) {
    const kw = (keywordOverride || el('growthYtQuery')?.value || '').trim();
    if (!kw) {
      deps.notify?.('Escribe un tema o juego para buscar clips virales.', true);
      return;
    }
    if (el('growthYtQuery')) el('growthYtQuery').value = kw;
    localState.ytSearching = true;
    renderYtResults();
    try {
      const shortOnly = Boolean(el('growthYtShortOnly')?.checked);
      const res = await deps.apiJson(
        `/api/growth/search-clips?q=${encodeURIComponent(kw)}&limit=10&shortOnly=${shortOnly ? '1' : '0'}`
      );
      localState.ytItems = Array.isArray(res.items) ? res.items : [];
      if (!localState.ytItems.length) {
        deps.notify?.('No se encontraron videos para esa búsqueda. Prueba otra palabra clave.');
      }
    } catch (err) {
      deps.notify?.(err.message, true);
    } finally {
      localState.ytSearching = false;
      renderYtResults();
    }
  }

  async function runAiSuggest() {
    const btn = el('growthAiSuggestBtn');
    const url = el('growthClipUrl')?.value?.trim() || '';
    const pickedYt = localState.ytItems.find((it) => (it.watch_url || it.live_url) === url);
    const sourceTitle = pickedYt?.title || el('growthClipHook')?.value?.trim() || el('growthYtQuery')?.value?.trim() || 'Momento viral épico';
    const targetId = activePlatform === 'tiktok' ? (el('growthClipTargetSelect')?.value || '') : '';
    const target = localState.targets.find((t) => t.id === targetId);
    const niche = el('growthClipNiche')?.value || target?.niche || 'gaming';

    if (btn) { btn.disabled = true; btn.textContent = 'Generando...'; }
    try {
      const res = await deps.apiJson('/api/growth/clips/ai-suggest', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({
          sourceTitle,
          niche,
          targetHandle: target?.handle || ''
        })
      });
      if (el('growthClipHook')) el('growthClipHook').value = res.hookText || '';
      if (el('growthClipCaption')) el('growthClipCaption').value = res.caption || '';
      if (el('growthClipTags')) el('growthClipTags').value = (res.hashtags || []).join(' ');
      deps.notify?.(res.aiUsed ? 'Gancho y SEO generados.' : 'Plantilla base aplicada.');
    } catch (err) {
      deps.notify?.(err.message, true);
    } finally {
      if (btn) { btn.disabled = false; btn.textContent = 'Sugerir Gancho y SEO'; }
    }
  }

  async function renderClip() {
    const sourceUrl = el('growthClipUrl')?.value?.trim() || '';
    if (!sourceUrl) {
      deps.notify?.('Ingresa o selecciona una URL de video origen primero.', true);
      return;
    }
    const rawTags = String(el('growthClipTags')?.value || '')
      .split(/\s+/)
      .map((s) => s.trim())
      .filter(Boolean);

    const payload = {
      sourceUrl,
      targetId: activePlatform === 'tiktok' ? (el('growthClipTargetSelect')?.value || '') : '',
      startSec: Number(el('growthClipStart')?.value) || 0,
      durationSec: Number(el('growthClipDur')?.value) || 20,
      hookText: el('growthClipHook')?.value?.trim() || '',
      bottomBadge: el('growthClipBadge')?.value?.trim() || '',
      caption: el('growthClipCaption')?.value?.trim() || '',
      hashtags: rawTags,
      mode: el('growthClipMode')?.value || 'vertical_blur',
      quality: el('growthClipQuality')?.value || '1080p30',
      style: el('growthClipStyle')?.value || 'tiktok',
      niche: el('growthClipNiche')?.value || 'gaming',
      autoDubEs: el('growthClipAutoDub') ? Boolean(el('growthClipAutoDub').checked) : true,
      dubVoice: el('growthClipDubVoice')?.value || 'qwen3:ryan',
      enableSfx: el('growthClipSfx') ? Boolean(el('growthClipSfx').checked) : true,
      burnSubtitles: el('growthClipSubs') ? Boolean(el('growthClipSubs').checked) : true,
      dynamicZoom: el('growthClipZoom') ? Boolean(el('growthClipZoom').checked) : true
    };

    try {
      const res = await deps.apiJson('/api/growth/clips/render', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify(payload)
      });
      if (res.job) applyJobUpdate(res.job);
      deps.notify?.('Renderizando clip 9:16 en segundo plano...');
    } catch (err) {
      deps.notify?.(err.message, true);
    }
  }

  async function handleClipsGridClick(e) {
    const btn = e.target.closest('.gc-btn');
    if (!btn) return;
    const id = btn.dataset.id;
    const act = btn.dataset.act;
    const clip = localState.clips.find((c) => c.id === id);
    if (!clip) return;

    if (act === 'copy') {
      try {
        await navigator.clipboard.writeText(clip.postText || '');
        deps.notify?.('Descripción y hashtags copiados.');
      } catch {
        const box = btn.closest('.growth-clip-card')?.querySelector('.growth-clip-copybox');
        if (box) { box.select(); document.execCommand('copy'); }
        deps.notify?.('Texto copiado.');
      }
      return;
    }

    try {
      btn.disabled = true;
      if (act === 'upload') {
        const fallbackTargetId = clip.targetId || el('growthClipTargetSelect')?.value || '';
        const target = localState.targets.find((t) => t.id === fallbackTargetId);
        const vis = target?.autopilot?.visibility || 'public';
        deps.notify?.(clip.uploadStatus === 'confirmed_pending_queue' ? 'Actualizando la cola con la confirmación guardada…'
          : `Subiendo clip a TikTok${clip.targetHandle ? ` (@${clip.targetHandle})` : ''} vía VPN...`);
        const res = await deps.apiJson(`/api/growth/clips/${encodeURIComponent(id)}/upload`, {
          method: 'POST',
          headers: { 'Content-Type': 'application/json' },
          body: JSON.stringify({
            targetId: fallbackTargetId,
            visibility: vis,
            dryRun: false
          })
        });
        applySnapshot(res);
        if (res.upload?.ok && res.upload.posted === true) {
          deps.notify?.(res.upload.reconciled ? 'Cola actualizada con la confirmación guardada.' : (res.upload.message || 'Video publicado en TikTok.'));
        } else {
          deps.notify?.(res.upload?.error || 'Error subiendo video a TikTok.', true);
        }
      } else if (act === 'upload-yt') {
        const ytAccount = el('growthYtChannelSelect')?.value || 'hades';
        deps.notify?.(`Subiendo clip 9:16 a YouTube Shorts (${ytAccount})...`);
        const res = await deps.apiJson(`/api/youtube/clips/${encodeURIComponent(id)}/upload`, {
          method: 'POST',
          headers: { 'Content-Type': 'application/json' },
          body: JSON.stringify({ account: ytAccount })
        });
        const st = res.result?.status;
        deps.notify?.(
          st === 'success'
            ? `¡Clip subido a YouTube Shorts! ID: ${res.result.video_id}`
            : 'Simulación YouTube OK (configura OAuth2 en YouTube → Kids Shorts para subir real).'
        );
      } else if (act === 'upload-fb') {
        const accountId = el('growthFbPageSelect')?.value || '';
        if (!accountId) {
          deps.notify?.('Primero conecta una Página de Facebook con ID y Token en Cuentas Facebook.', true);
          return;
        }
        deps.notify?.('Publicando clip 9:16 como Facebook Reel...');
        const res = await deps.apiJson(`/api/facebook/clips/${encodeURIComponent(id)}/upload`, {
          method: 'POST',
          headers: { 'Content-Type': 'application/json' },
          body: JSON.stringify({
            accountId,
            description: clip.postText || ''
          })
        });
        window.Projecto9xFacebook?.applySnapshot?.(res);
        deps.notify?.(res.result?.simulated
          ? 'Simulación Reel completada.'
          : `Reel publicado en Facebook (${res.result?.videoId || 'OK'}).`);
      } else if (act === 'posted') {
        const res = await deps.apiJson(`/api/growth/clips/${encodeURIComponent(id)}/posted`, { method: 'POST' });
        applySnapshot(res);
        deps.notify?.('Clip marcado como subido.');
      } else if (act === 'delete') {
        const res = await deps.apiJson(`/api/growth/clips/${encodeURIComponent(id)}`, { method: 'DELETE' });
        applySnapshot(res);
        deps.notify?.('Clip eliminado.');
      }
    } catch (err) {
      deps.notify?.(err.message, true);
    } finally {
      btn.disabled = false;
    }
  }

  function appendTopicPreset(topic) {
    const area = el('growthApTopics');
    if (!area || !topic) return;
    const cur = area.value
      .split(/[\n,;]+/)
      .map((s) => s.trim())
      .filter(Boolean);
    if (!cur.some((t) => t.toLowerCase() === topic.toLowerCase())) {
      cur.push(topic);
      area.value = cur.join(', ');
    }
  }

  function bindOnce() {
    el('growthSaveTargetBtn')?.addEventListener('click', saveTarget);
    el('growthCancelEditBtn')?.addEventListener('click', resetTargetForm);
    el('growthSyncAllBtn')?.addEventListener('click', syncAllFollowers);
    el('growthTargetsList')?.addEventListener('click', handleTargetListClick);
    el('growthApSourceMode')?.addEventListener('change', syncAutopilotSuspenseRow);
    syncAutopilotSuspenseRow();

    el('growthApTopicPresets')?.addEventListener('click', (e) => {
      const chip = e.target.closest('.preset-chip');
      if (!chip?.dataset.topic) return;
      appendTopicPreset(chip.dataset.topic);
    });

    el('growthTargetAccountSelect')?.addEventListener('change', (e) => {
      const accId = e.target.value;
      const acc = (deps.getAccounts() || []).find((a) => a.id === accId);
      if (acc?.username && el('growthTargetHandle')) {
        el('growthTargetHandle').value = `@${acc.username}`;
      }
      if (acc?.name && el('growthTargetLabel') && !el('growthTargetLabel').value.trim()) {
        el('growthTargetLabel').value = acc.name;
      }
    });

    el('growthSaveFunnelBtn')?.addEventListener('click', () => saveFunnel(false));
    el('growthApplyFunnelBtn')?.addEventListener('click', () => saveFunnel(true));

    el('growthYtSearchBtn')?.addEventListener('click', () => searchClips());
    el('growthYtQuery')?.addEventListener('keydown', (e) => {
      if (e.key === 'Enter') { e.preventDefault(); searchClips(); }
    });
    el('growthYtPresets')?.addEventListener('click', (e) => {
      const chip = e.target.closest('.preset-chip');
      if (!chip?.dataset.q) return;
      searchClips(chip.dataset.q);
    });
    el('growthYtResults')?.addEventListener('click', (e) => {
      const pick = e.target.closest('.growth-yt-pick');
      if (!pick) return;
      if (el('growthClipUrl')) el('growthClipUrl').value = pick.dataset.url || '';
      const dur = Number(pick.dataset.dur) || 0;
      if (dur > 2 && dur <= 45 && el('growthClipDur')) {
        el('growthClipDur').value = String(Math.max(10, Math.min(45, dur)));
      }
      if (el('growthClipHook') && pick.dataset.title) {
        el('growthClipHook').value = pick.dataset.title.split(/\s+/).slice(0, 7).join(' ').toUpperCase();
      }
      deps.notify?.('Video cargado. Pulsa "Sugerir Gancho" o "Exportar clip".');
    });

    el('growthAiSuggestBtn')?.addEventListener('click', runAiSuggest);
    el('growthRenderClipBtn')?.addEventListener('click', renderClip);
    el('growthClipsGrid')?.addEventListener('click', handleClipsGridClick);

    // --- Biblioteca de Novelas & Momentos Épicos (Suspenso + Remotion) ---
    let seriesPollTimer = null;
    let cachedCDramaSeries = [];
    let cachedCDramaIngesting = {};
    const expandedSeriesParts = new Set();
    const seriesPartsCache = new Map();

    function syncCdramaIngestModeUi() {
      const mode = el('cdramaSeriesMode')?.value || 'story_arc';
      const isEpic = mode === 'epic_moments';
      const wrap = el('cdramaMaxMomentsWrap');
      const maxInp = el('cdramaSeriesMaxMoments');
      const btnLbl = el('cdramaAddSeriesBtnLabel');
      if (wrap) wrap.style.display = isEpic ? '' : 'none';
      if (maxInp) maxInp.disabled = !isEpic;
      if (btnLbl) {
        btnLbl.textContent = isEpic
          ? 'Crear clips de momentos destacados'
          : 'Crear clips de este video';
      }
    }
    el('cdramaSeriesMode')?.addEventListener('change', syncCdramaIngestModeUi);
    syncCdramaIngestModeUi();

    function fmtMin(sec) {
      const m = Math.floor((Number(sec) || 0) / 60);
      const s = Math.floor((Number(sec) || 0) % 60);
      return `${m}m ${String(s).padStart(2, '0')}s`;
    }

    function readIngestFormOptions() {
      const mode = el('cdramaSeriesMode')?.value === 'epic_moments' ? 'epic_moments' : 'story_arc';
      const suspenseLevel = el('cdramaSeriesSuspenseLevel')?.value || 'high';
      const renderEngine = el('cdramaSeriesRenderEngine')?.value || 'hybrid_remotion';
      const clipSec = Math.max(35, Math.min(115, Number(el('cdramaSeriesClipSec')?.value) || 66));
      const maxMoments = Math.max(3, Math.min(40, Number(el('cdramaSeriesMaxMoments')?.value) || 12));
      const targetHandle = (el('cdramaSeriesTargetHandle')?.value || '').trim();
      return { mode, suspenseLevel, renderEngine, clipSec, maxMoments, targetHandle };
    }

    function renderCDramaPreviewBanner(data) {
      const banner = el('cdramaPreviewBanner');
      if (!banner) return;
      if (!data) {
        banner.style.display = 'none';
        banner.innerHTML = '';
        return;
      }
      const videoSrc = data.previewUrl || data.videoUrl || '';
      const modeMeta = getContentModeMeta(data.mode || 'story_arc');
      const remotionUsed = Boolean(data.remotionUsed);
      const scoreRaw = Number(data.suspenseScore ?? data.suspense_score ?? 0);
      const scoreTier = getSuspenseScoreTier(scoreRaw);
      const momentLabel = formatMomentTypeLabel(data.momentType || data.moment_type);
      const storyBeat = String(data.storyBeat || data.story_beat || '').trim();
      const hookText = String(data.hookText || data.hook_text || '').trim();
      const caption = String(data.caption || '').trim();
      const partLabel = modeMeta.value === 'epic_moments'
        ? `Momento #${data.part || 1}${data.totalParts ? ` / ${data.totalParts}` : ''}`
        : `Parte ${data.part || 1}${data.totalParts ? ` / ${data.totalParts}` : ''}`;

      banner.style.display = 'block';
      banner.innerHTML = `
        <div class="cdrama-preview-head">
          <div class="cdrama-preview-title-row">
            <strong>🎬 Vista Previa Lista: ${esc(data.title || 'Clip')}</strong>
            <span class="tag tag-accent">${esc(partLabel)}</span>
            <span class="cdrama-pill ${modeMeta.cls}">${esc(modeMeta.label)}</span>
            <span class="cdrama-pill ${remotionUsed ? 'cdrama-badge-remotion' : 'cdrama-badge-ffmpeg'}">
              ${remotionUsed ? '✨ Remotion Alpha Pack' : '⚡ FFmpeg Rápido'}
            </span>
            ${momentLabel ? `<span class="cdrama-pill cdrama-badge-moment">${esc(momentLabel)}</span>` : ''}
            ${data.duration ? `<span class="tag">⏱ ${Math.round(Number(data.duration) || 0)}s</span>` : ''}
          </div>
          <div class="cdrama-preview-head-actions">
            ${videoSrc ? `<a href="${esc(videoSrc)}" target="_blank" rel="noopener" class="btn btn-sm btn-neutral-sm">Abrir MP4 ↗</a>` : ''}
            <button type="button" class="btn btn-sm btn-neutral-sm" id="cdramaClosePreviewBtn" aria-label="Cerrar vista previa">✕ Cerrar</button>
          </div>
        </div>
        <div class="cdrama-preview-body ${videoSrc ? 'has-video' : ''}">
          ${videoSrc ? `
            <div class="cdrama-preview-video-wrap">
              <video controls playsinline preload="metadata" src="${esc(videoSrc)}"></video>
            </div>
          ` : ''}
          <div class="cdrama-preview-meta">
            ${scoreRaw > 0 ? `
              <div class="cdrama-score-block">
                <div class="cdrama-score-label-row">
                  <span>Índice de Suspenso / Tensión</span>
                  <strong class="${scoreTier.cls}">${scoreTier.score} / 100</strong>
                </div>
                <div class="cdrama-score-track">
                  <div class="cdrama-score-fill ${scoreTier.cls}" style="width:${scoreTier.score}%"></div>
                </div>
              </div>
            ` : ''}
            ${hookText ? `<div class="cdrama-preview-field"><span>Gancho (Cold-Open):</span><strong>${esc(hookText)}</strong></div>` : ''}
            ${storyBeat ? `<div class="cdrama-preview-field"><span>Resumen / Giro:</span><p>${esc(storyBeat)}</p></div>` : ''}
            ${caption ? `
              <div class="cdrama-preview-field">
                <div style="display:flex;justify-content:space-between;align-items:center;gap:6px;">
                  <span>Caption sugerido:</span>
                  <button type="button" class="btn btn-sm btn-accent-sm" id="cdramaCopyPreviewCaptionBtn">${uiIcon('copy')} Copiar</button>
                </div>
                <textarea id="cdramaPreviewCaptionBox" class="growth-clip-copybox" readonly rows="3">${esc(caption)}</textarea>
              </div>
            ` : ''}
          </div>
        </div>
      `;
      banner.scrollIntoView({ behavior: 'smooth', block: 'nearest' });
    }

    el('cdramaPreviewBanner')?.addEventListener('click', async (e) => {
      if (e.target.closest('#cdramaClosePreviewBtn')) {
        renderCDramaPreviewBanner(null);
        return;
      }
      if (e.target.closest('#cdramaCopyPreviewCaptionBtn')) {
        const txt = el('cdramaPreviewCaptionBox')?.value || '';
        if (txt && navigator.clipboard?.writeText) {
          try {
            await navigator.clipboard.writeText(txt);
            deps.notify?.('Caption copiado al portapapeles.');
          } catch (_) {
            deps.notify?.('No se pudo copiar automáticamente.', true);
          }
        }
      }
    });

    function renderSeriesPartsDrawer(s) {
      if (!expandedSeriesParts.has(s.id)) return '';
      const entry = seriesPartsCache.get(s.id);
      const isEpic = (s.mode || 'story_arc') === 'epic_moments';
      if (!entry || entry.loading) {
        return `<div class="cdrama-parts-drawer"><div class="hint" style="padding:8px;">⏳ Cargando ${isEpic ? 'momentos épicos' : 'partes con suspenso'}...</div></div>`;
      }
      if (entry.error) {
        return `<div class="cdrama-parts-drawer"><div class="growth-ap-error" style="margin:0;">Error cargando momentos: ${esc(entry.error)}</div></div>`;
      }
      const parts = Array.isArray(entry.data?.parts) ? entry.data.parts : [];
      if (!parts.length) {
        return `<div class="cdrama-parts-drawer"><div class="hint" style="padding:8px;">No hay partes registradas para este video. Pulsa "⚡ Re-analizar con Suspenso" para generarlas.</div></div>`;
      }
      const nextPartNum = Math.max(1, Number(s.next_part) || 1);
      return `
        <div class="cdrama-parts-drawer">
          <div class="cdrama-parts-drawer-head">
            <span><strong>${isEpic ? '⚡ Momentos Épicos Extraídos' : '🎬 Partes de la Novela con Suspenso'}</strong> (${parts.length})</span>
            <button type="button" class="btn btn-sm btn-neutral-sm cdrama-parts-refresh-btn" data-id="${esc(s.id)}">↻ Actualizar</button>
          </div>
          <div class="cdrama-parts-list">
            ${parts.map((pt) => {
              const pNum = Number(pt.part) || 1;
              const hasScore = pt.suspense_score !== undefined && pt.suspense_score !== null && Number(pt.suspense_score) > 0;
              const scoreTier = getSuspenseScoreTier(pt.suspense_score || 0);
              const mtLabel = formatMomentTypeLabel(pt.moment_type);
              const beat = String(pt.story_beat || '').trim();
              const cliff = String(pt.cliffhanger_quote || pt.cliffhanger || '').trim();
              const isUploaded = Boolean(pt.uploaded);
              const isNext = !isUploaded && pNum === nextPartNum;
              const statusPill = isUploaded
                ? '<span class="cdrama-pill cdrama-part-uploaded">Subido ✓</span>'
                : (isNext
                  ? '<span class="cdrama-pill cdrama-part-next">Próximo ▶</span>'
                  : '<span class="cdrama-pill cdrama-part-pending">Pendiente</span>');
              const rangeStr = `${formatTimecode(pt.start_sec)} – ${formatTimecode(pt.end_sec)}`;
              const durSec = Math.round(Number(pt.duration_sec) || Math.max(0, (Number(pt.end_sec) || 0) - (Number(pt.start_sec) || 0)));
              return `
                <div class="cdrama-part-row ${isUploaded ? 'is-uploaded' : ''} ${isNext ? 'is-next' : ''}">
                  <div class="cdrama-part-top">
                    <div class="cdrama-part-id">
                      <strong>${isEpic ? `Momento #${pNum}` : `Ep. ${pNum}`}</strong>
                      <span class="cdrama-part-time">${esc(rangeStr)} · ${durSec}s</span>
                      ${statusPill}
                      ${mtLabel ? `<span class="cdrama-pill cdrama-badge-moment">${esc(mtLabel)}</span>` : ''}
                    </div>
                    <div class="cdrama-part-right">
                      ${hasScore ? `
                        <div class="cdrama-mini-score" title="Puntuación de Suspenso / Tensión: ${scoreTier.score}/100">
                          <span class="cdrama-mini-score-val ${scoreTier.cls}">🔥 ${scoreTier.score}</span>
                          <div class="cdrama-mini-score-track">
                            <div class="cdrama-score-fill ${scoreTier.cls}" style="width:${scoreTier.score}%"></div>
                          </div>
                        </div>
                      ` : '<span class="hint" style="font-size:0.72rem;">Sin score</span>'}
                      <button type="button" class="btn btn-sm btn-secondary cdrama-part-preview-btn" data-id="${esc(s.id)}" data-part="${pNum}" title="Renderizar vista previa de esta parte sin subirla">▶ Preview</button>
                    </div>
                  </div>
                  ${(beat || cliff) ? `
                    <div class="cdrama-part-snippet">
                      ${beat ? `<span class="cdrama-part-beat">${esc(beat)}</span>` : ''}
                      ${cliff ? `<span class="cdrama-part-cliff">“${esc(cliff)}”</span>` : ''}
                    </div>
                  ` : ''}
                </div>
              `;
            }).join('')}
          </div>
        </div>
      `;
    }

    async function fetchSeriesParts(seriesId, force = false) {
      if (!force && seriesPartsCache.has(seriesId) && !seriesPartsCache.get(seriesId)?.error) {
        return;
      }
      seriesPartsCache.set(seriesId, { loading: true, error: null, data: null });
      renderCDramaSeries(cachedCDramaSeries, cachedCDramaIngesting);
      try {
        const res = await deps.apiJson(`/api/growth/cdrama/series/${encodeURIComponent(seriesId)}/parts`);
        seriesPartsCache.set(seriesId, { loading: false, error: null, data: res });
      } catch (err) {
        seriesPartsCache.set(seriesId, { loading: false, error: err.message || 'Error leyendo partes', data: null });
      }
      renderCDramaSeries(cachedCDramaSeries, cachedCDramaIngesting);
    }

    function renderCDramaSeries(series, ingesting) {
      cachedCDramaSeries = Array.isArray(series) ? series : [];
      cachedCDramaIngesting = ingesting || {};
      populateCDramaAccountSelect();
      const statusEl = el('cdramaIngestStatus');
      const addBtn = el('cdramaAddSeriesBtn');
      if (statusEl) {
        if (ingesting?.running) {
          const iMode = getContentModeMeta(ingesting.mode || 'story_arc').shortLabel;
          const iSusp = getSuspenseMeta(ingesting.suspenseLevel || 'high').shortLabel;
          const iEng = getRenderEngineMeta(ingesting.renderEngine || 'hybrid_remotion').label;
          statusEl.textContent = `⏳ Analizando (${iMode} • Suspenso ${iSusp} • ${iEng})... (${ingesting.title || 'en progreso'})`;
          statusEl.style.color = '#fbbf24';
        } else if (ingesting?.lastError) {
          statusEl.textContent = `❌ Error: ${ingesting.lastError}`;
          statusEl.style.color = '#fca5a5';
        } else {
          statusEl.textContent = '';
        }
      }
      if (addBtn) addBtn.disabled = Boolean(ingesting?.running);

      const listEl = el('cdramaSeriesList');
      if (!listEl) return;
      const filterVal = (el('cdramaSeriesFilterHandle')?.value || '').trim();
      const filtered = cachedCDramaSeries.filter((s) => {
        if (!filterVal) return true;
        const assigned = String(s.target_handle || '').trim().replace(/^@+/, '').toLowerCase();
        if (filterVal === '__shared__') return !assigned;
        return assigned === filterVal;
      });
      if (!filtered.length) {
        listEl.innerHTML = `<div class="hint" style="padding:8px;">${cachedCDramaSeries.length ? 'No hay videos asignados a este filtro.' : 'No hay novelas ni videos en cola todavía. Pega un enlace de YouTube o Dailymotion arriba para comenzar.'}</div>`;
        return;
      }
      const handles = getAvailableTikTokHandles();
      listEl.innerHTML = filtered.map((s) => {
        const total = Math.max(1, Number(s.total_parts) || 1);
        const done = Math.min(total, Number(s.uploaded_parts) || 0);
        const nextEp = Math.min(total, Math.max(1, Number(s.next_part) || (done + 1)));
        const pct = Math.round((done / total) * 100);
        const badge = s.status === 'active'
          ? '<span class="tag tag-accent">ACTIVA</span>'
          : (s.status === 'completed' ? '<span class="tag">COMPLETADA</span>' : '<span class="tag">EN COLA</span>');
        const modeVal = s.mode === 'epic_moments' ? 'epic_moments' : 'story_arc';
        const suspenseVal = ['normal', 'high', 'extreme'].includes(s.suspense_level) ? s.suspense_level : 'high';
        const engineVal = s.render_engine === 'ffmpeg_fast' ? 'ffmpeg_fast' : 'hybrid_remotion';
        const modeMeta = getContentModeMeta(modeVal);
        const suspMeta = getSuspenseMeta(suspenseVal);
        const engMeta = getRenderEngineMeta(engineVal);
        const avgScore = Number(s.avg_suspense_score ?? s.avgSuspenseScore ?? 0);
        const avgTier = avgScore > 0 ? getSuspenseScoreTier(avgScore) : null;
        const assigned = String(s.target_handle || '').trim().replace(/^@+/, '').toLowerCase();
        const assignOptions = Array.from(new Set([...handles, ...(assigned ? [assigned] : [])]));
        const ownerBadge = assigned
          ? `<span class="cdrama-pill cdrama-badge-owner">Solo @${esc(assigned)}</span>`
          : '<span class="tag">Compartida</span>';
        const platLabel = s.platform === 'dailymotion' ? 'Dailymotion' : 'YouTube';
        const subInfo = s.has_subs
          ? `${platLabel} • Subtítulos limpios ✓`
          : (s.audio_segmented ? `${platLabel} • Audio IA + Whisper ✓` : `${platLabel} • Audio directo`);
        const isPartsOpen = expandedSeriesParts.has(s.id);
        const unitLabel = modeVal === 'epic_moments' ? 'Momento' : 'Ep.';

        return `
          <div class="cdrama-series-card" data-series-id="${esc(s.id)}">
            <div class="cdrama-card-top">
              <div class="cdrama-card-title-group">
                <strong class="cdrama-card-title">${esc(s.title || s.id)}</strong>
                <div class="cdrama-badges-row">
                  ${badge}
                  <span class="cdrama-pill ${modeMeta.cls}">${esc(modeMeta.label)}</span>
                  <span class="cdrama-pill ${suspMeta.cls}">${esc(suspMeta.label)}</span>
                  <span class="cdrama-pill ${engMeta.cls}">${esc(engMeta.label)}</span>
                  ${avgTier ? `<span class="cdrama-pill cdrama-badge-score ${avgTier.cls}">🔥 Tensión ${avgTier.score}/100</span>` : ''}
                  ${ownerBadge}
                </div>
              </div>
              <div class="cdrama-card-inline-selects">
                <select class="cdrama-assign-select" data-id="${esc(s.id)}" aria-label="Cuenta TikTok asignada" title="Asignar este video a una cuenta específica">
                  <option value="" ${!assigned ? 'selected' : ''}>Compartida</option>
                  ${assignOptions.map((h) => `<option value="${esc(h)}" ${assigned === h ? 'selected' : ''}>Solo @${esc(h)}</option>`).join('')}
                </select>
                <select class="cdrama-setting-select cdrama-mode-select" data-id="${esc(s.id)}" data-field="mode" aria-label="Modo de extracción" title="Cambiar modo (luego pulsa Re-analizar para re-cortar)">
                  <option value="story_arc" ${modeVal === 'story_arc' ? 'selected' : ''}>🎬 Novela</option>
                  <option value="epic_moments" ${modeVal === 'epic_moments' ? 'selected' : ''}>⚡ Épicos</option>
                </select>
                <select class="cdrama-setting-select cdrama-suspense-select" data-id="${esc(s.id)}" data-field="suspenseLevel" aria-label="Nivel de suspenso" title="Nivel de suspenso aplicado al render">
                  <option value="normal" ${suspenseVal === 'normal' ? 'selected' : ''}>Susp: Normal</option>
                  <option value="high" ${suspenseVal === 'high' ? 'selected' : ''}>Susp: Alto</option>
                  <option value="extreme" ${suspenseVal === 'extreme' ? 'selected' : ''}>Susp: Extremo</option>
                </select>
                <select class="cdrama-setting-select cdrama-engine-select" data-id="${esc(s.id)}" data-field="renderEngine" aria-label="Motor visual" title="Motor de renderizado visual">
                  <option value="hybrid_remotion" ${engineVal === 'hybrid_remotion' ? 'selected' : ''}>✨ Remotion</option>
                  <option value="ffmpeg_fast" ${engineVal === 'ffmpeg_fast' ? 'selected' : ''}>⚡ FFmpeg</option>
                </select>
              </div>
            </div>

            <div class="cdrama-card-meta-row">
              <span class="hint" style="margin:0;">Progreso: <strong>${unitLabel} ${done} / ${total}</strong> (${pct}%) • ${s.status === 'completed' ? 'Sin partes pendientes' : `Próximo: <strong>${unitLabel} ${nextEp}</strong>`} • ${fmtMin(s.total_duration_sec)} • ${subInfo}</span>
              <span class="cdrama-part-jump">
                <input type="number" class="cdrama-part-input" data-id="${esc(s.id)}" value="${nextEp}" min="1" max="${total}" aria-label="Número de parte siguiente" />
                <button type="button" class="btn btn-neutral-sm btn-sm cdrama-set-part-btn" data-id="${esc(s.id)}">Fijar ${unitLabel}</button>
              </span>
            </div>

            <div class="cdrama-progress-track">
              <div class="cdrama-progress-fill" style="width:${pct}%;"></div>
            </div>

            <div class="cdrama-card-actions">
              <button type="button" class="btn btn-sm ${isPartsOpen ? 'btn-accent-sm' : 'btn-neutral-sm'} cdrama-parts-btn" data-id="${esc(s.id)}" aria-expanded="${isPartsOpen ? 'true' : 'false'}">
                📋 ${isPartsOpen ? 'Ocultar' : 'Ver'} Momentos / Partes (${total})
              </button>
              <button type="button" class="btn btn-sm btn-accent-sm cdrama-reanalyze-btn" data-id="${esc(s.id)}" title="Re-analizar los cortes pendientes con el motor de Suspenso sin volver a descargar el video">
                ⚡ Re-analizar con Suspenso
              </button>
              ${s.status === 'queued' ? `<button type="button" class="btn btn-secondary btn-sm cdrama-act-btn" data-id="${esc(s.id)}">▶ Activar</button>` : ''}
              <button type="button" class="btn btn-secondary btn-sm cdrama-preview-btn" data-id="${esc(s.id)}" ${s.status === 'completed' ? 'disabled' : ''} title="Renderizar vista previa del ${unitLabel} ${nextEp} sin subirlo ni consumirlo">▶ Vista Previa</button>
              <button type="button" class="btn btn-danger-sm btn-sm cdrama-del-btn" data-id="${esc(s.id)}">Quitar</button>
            </div>

            ${renderSeriesPartsDrawer(s)}
          </div>
        `;
      }).join('');
      window.Projecto9xMotion?.animateListOnce?.('cdrama-series', '#cdramaSeriesList .cdrama-series-card');
    }

    async function loadCDramaSeries() {
      try {
        const res = await deps.apiJson('/api/growth/cdrama/series');
        renderCDramaSeries(res.series || [], res.ingesting || {});
        if (res.ingesting?.running) {
          clearTimeout(seriesPollTimer);
          seriesPollTimer = setTimeout(loadCDramaSeries, 4000);
        }
      } catch (err) {
        const listEl = el('cdramaSeriesList');
        if (listEl) listEl.innerHTML = `<div class="hint">Error cargando series: ${esc(err.message)}</div>`;
      }
    }

    function fmtCompactViews(n) {
      const v = Number(n) || 0;
      if (v >= 1000000) return `${(v / 1000000).toFixed(1)}M`;
      if (v >= 1000) return `${(v / 1000).toFixed(1)}K`;
      return String(v);
    }

    async function searchDailymotionSeries() {
      const q = (el('cdramaDmQuery')?.value || 'drama chino doblado español').trim();
      const sort = el('cdramaDmSort')?.value || 'visited';
      const minMinutes = Number(el('cdramaDmMinMin')?.value ?? 30);
      const verticalOnly = Boolean(el('cdramaDmVerticalOnly')?.checked);
      const statusEl = el('cdramaDmStatus');
      const resBox = el('cdramaDmResults');
      const btn = el('cdramaDmSearchBtn');
      if (btn) btn.disabled = true;
      if (statusEl) statusEl.textContent = '⏳ Buscando y verificando streams activos en Dailymotion...';
      try {
        const qs = new URLSearchParams({
          q,
          sort,
          minMinutes: String(minMinutes),
          verticalOnly: verticalOnly ? '1' : '0',
          limit: '10'
        });
        const data = await deps.apiJson(`/api/growth/cdrama/dailymotion/search?${qs.toString()}`);
        const items = Array.isArray(data.items) ? data.items : [];
        if (statusEl) {
          statusEl.textContent = items.length
            ? `✅ ${items.length} series activas verificadas`
            : 'Sin resultados activos con esos filtros.';
        }
        if (resBox) {
          resBox.style.display = items.length ? 'flex' : 'none';
          resBox.innerHTML = items.map((it) => {
            const qBadge = (it.max_quality >= 720)
              ? `<span class="tag tag-accent">${esc(String(it.max_quality))}p HD</span>`
              : `<span class="tag">${esc(String(it.max_quality || 480))}p</span>`;
            const arBadge = it.is_vertical
              ? '<span class="tag tag-accent">📱 9:16</span>'
              : '<span class="tag">🎬 16:9</span>';
            const langBadge = it.language ? `<span class="tag">🔊 ${esc(String(it.language).toUpperCase())}</span>` : '';
            const thumb = it.thumbnail_url
              ? `<img src="${esc(it.thumbnail_url)}" alt="" loading="lazy" style="width:74px;height:52px;object-fit:cover;border-radius:6px;flex-shrink:0;background:#111;" />`
              : '';
            return `
              <div class="p9x-surface-box" style="display:flex;gap:10px;align-items:center;justify-content:space-between;padding:8px 10px;">
                <div style="display:flex;gap:10px;align-items:center;min-width:0;flex:1;">
                  ${thumb}
                  <div style="min-width:0;flex:1;">
                    <div style="font-weight:600;font-size:0.88rem;white-space:nowrap;overflow:hidden;text-overflow:ellipsis;" title="${esc(it.title)}">${esc(it.title)}</div>
                    <div class="hint" style="margin:3px 0 0;display:flex;gap:6px;align-items:center;flex-wrap:wrap;">
                      ${arBadge} ${qBadge} ${langBadge}
                      <span>⏱ ${fmtMin(it.duration_sec)}</span>
                      <span>• 👁 ${fmtCompactViews(it.views_total)}</span>
                      <span>• ${esc(it.owner || 'Dailymotion')}</span>
                    </div>
                  </div>
                </div>
                <div style="display:flex;gap:6px;flex-shrink:0;">
                  <button type="button" class="btn btn-primary btn-sm cdrama-dm-enqueue-btn" data-url="${esc(it.url)}" data-title="${esc((it.title || '').slice(0, 62))}">➕ Encolar</button>
                </div>
              </div>
            `;
          }).join('');
        }
      } catch (err) {
        if (statusEl) statusEl.textContent = `❌ ${err.message || 'Error buscando en Dailymotion'}`;
        deps.notify?.(err.message || 'Error buscando en Dailymotion', true);
      } finally {
        if (btn) btn.disabled = false;
      }
    }

    el('cdramaDmSearchBtn')?.addEventListener('click', searchDailymotionSeries);
    el('cdramaDmQuery')?.addEventListener('keydown', (e) => {
      if (e.key === 'Enter') {
        e.preventDefault();
        searchDailymotionSeries();
      }
    });
    el('cdramaDmResults')?.addEventListener('click', async (e) => {
      const btn = e.target.closest('.cdrama-dm-enqueue-btn');
      if (!btn?.dataset.url) return;
      const url = btn.dataset.url;
      const rawTitle = (btn.dataset.title || '').replace(/[\[\(【].*?[\]\)】]/g, ' ').split('|')[0].trim().slice(0, 62);
      const opts = readIngestFormOptions();
      btn.disabled = true;
      try {
        await deps.apiJson('/api/growth/cdrama/series', {
          method: 'POST',
          headers: { 'Content-Type': 'application/json' },
          body: JSON.stringify({
            url,
            title: rawTitle,
            clipSec: opts.clipSec,
            targetHandle: opts.targetHandle,
            mode: opts.mode,
            suspenseLevel: opts.suspenseLevel,
            renderEngine: opts.renderEngine,
            maxMoments: opts.maxMoments
          })
        });
        deps.notify?.(`Encolando "${rawTitle || 'video'}" (${getContentModeMeta(opts.mode).shortLabel})${opts.targetHandle ? ` solo para @${opts.targetHandle}` : ''}...`);
        loadCDramaSeries();
      } catch (err) {
        deps.notify?.(err.message || 'Error encolando video de Dailymotion', true);
        btn.disabled = false;
      }
    });

    el('cdramaAddSeriesBtn')?.addEventListener('click', async () => {
      const url = (el('cdramaSeriesUrl')?.value || '').trim();
      const title = (el('cdramaSeriesTitle')?.value || '').trim();
      const opts = readIngestFormOptions();
      if (!url) return deps.notify?.('Pega una URL de YouTube o Dailymotion (novela, película, podcast, anime o stream).', true);
      try {
        await deps.apiJson('/api/growth/cdrama/series', {
          method: 'POST',
          headers: { 'Content-Type': 'application/json' },
          body: JSON.stringify({
            url,
            title,
            clipSec: opts.clipSec,
            targetHandle: opts.targetHandle,
            mode: opts.mode,
            suspenseLevel: opts.suspenseLevel,
            renderEngine: opts.renderEngine,
            maxMoments: opts.maxMoments
          })
        });
        if (el('cdramaSeriesUrl')) el('cdramaSeriesUrl').value = '';
        if (el('cdramaSeriesTitle')) el('cdramaSeriesTitle').value = '';
        deps.notify?.(`Descargando en modo ${getContentModeMeta(opts.mode).shortLabel}${opts.targetHandle ? ` solo para @${opts.targetHandle}` : ''}...`);
        loadCDramaSeries();
      } catch (err) {
        deps.notify?.(err.message || 'Error agregando video a la biblioteca', true);
      }
    });

    el('cdramaRefreshSeriesBtn')?.addEventListener('click', loadCDramaSeries);
    el('cdramaSeriesFilterHandle')?.addEventListener('change', () => renderCDramaSeries(cachedCDramaSeries, cachedCDramaIngesting));

    el('growthGlobalPauseBtn')?.addEventListener('click', async () => {
      const nextPaused = !Boolean(localState.globalPaused);
      try {
        const res = await deps.apiJson('/api/growth/global-pause', {
          method: 'POST',
          headers: { 'Content-Type': 'application/json' },
          body: JSON.stringify({ paused: nextPaused })
        });
        localState.globalPaused = Boolean(res.globalPaused);
        renderGlobalSafetyControls();
        deps.notify?.(localState.globalPaused ? 'PAUSA GLOBAL activada: todos los pilotos detenidos.' : 'Pilotos automáticos reanudados.');
      } catch (err) {
        deps.notify?.(err.message || 'Error cambiando pausa global', true);
      }
    });

    el('growthCleanupStorageBtn')?.addEventListener('click', async () => {
      if (!confirm('¿Eliminar MP4s ya publicados con más de 3 días y archivos temporales para liberar espacio en el SSD? (No borra clips pendientes ni series activas)')) return;
      try {
        const res = await deps.apiJson('/api/growth/storage/cleanup', {
          method: 'POST',
          headers: { 'Content-Type': 'application/json' },
          body: JSON.stringify({ olderThanDays: 3 })
        });
        if (res.storage) {
          localState.storage = res.storage;
          renderGlobalSafetyControls();
        }
        deps.notify?.(`Limpieza completada: ${res.removedFiles || 0} archivo(s), ${res.freedMb || 0} MB liberados.`);
      } catch (err) {
        deps.notify?.(err.message || 'Error limpiando almacenamiento', true);
      }
    });

    el('cdramaSeriesList')?.addEventListener('change', async (e) => {
      const sel = e.target.closest('.cdrama-assign-select');
      if (sel?.dataset.id) {
        const targetHandle = (sel.value || '').trim();
        sel.disabled = true;
        try {
          const res = await deps.apiJson(`/api/growth/cdrama/series/${encodeURIComponent(sel.dataset.id)}/assign`, {
            method: 'PATCH',
            headers: { 'Content-Type': 'application/json' },
            body: JSON.stringify({ targetHandle })
          });
          renderCDramaSeries(res.series || [], res.ingesting || {});
          deps.notify?.(targetHandle ? `Video asignado exclusivamente a @${targetHandle}.` : 'Video movido a cola compartida.');
        } catch (err) {
          deps.notify?.(err.message || 'Error asignando video', true);
          loadCDramaSeries();
        }
        return;
      }
      const setSel = e.target.closest('.cdrama-setting-select');
      if (setSel?.dataset.id && setSel.dataset.field) {
        const sid = setSel.dataset.id;
        const field = setSel.dataset.field;
        const val = setSel.value;
        setSel.disabled = true;
        try {
          const res = await deps.apiJson(`/api/growth/cdrama/series/${encodeURIComponent(sid)}/settings`, {
            method: 'PATCH',
            headers: { 'Content-Type': 'application/json' },
            body: JSON.stringify({ [field]: val })
          });
          renderCDramaSeries(res.series || [], res.ingesting || {});
          const labelMap = { mode: 'Modo de extracción', suspenseLevel: 'Nivel de suspenso', renderEngine: 'Motor visual' };
          deps.notify?.(`${labelMap[field] || 'Ajuste'} actualizado.${field === 'mode' ? ' Pulsa "⚡ Re-analizar con Suspenso" para aplicar los nuevos cortes.' : ''}`);
        } catch (err) {
          deps.notify?.(err.message || 'Error guardando ajuste', true);
          loadCDramaSeries();
        }
      }
    });

    async function triggerSeriesPreview(sid, partNum, btnEl) {
      const sObj = cachedCDramaSeries.find((x) => x.id === sid) || {};
      const origHtml = btnEl ? btnEl.innerHTML : '';
      if (btnEl) {
        btnEl.disabled = true;
        btnEl.textContent = 'Renderizando...';
      }
      try {
        const payload = {
          ...(partNum ? { part: Number(partNum) } : {}),
          mode: sObj.mode || 'story_arc',
          suspenseLevel: sObj.suspense_level || 'high',
          renderEngine: sObj.render_engine || 'hybrid_remotion'
        };
        const res = await deps.apiJson(`/api/growth/cdrama/series/${encodeURIComponent(sid)}/preview`, {
          method: 'POST',
          headers: { 'Content-Type': 'application/json' },
          body: JSON.stringify(payload)
        });
        renderCDramaPreviewBanner(res);
        if (res.clip) applySnapshot({ clips: [{ ...res.clip, fileStatus: 'present', queueStatus: res.queueStatus }, ...localState.clips.filter((clip) => clip.id !== res.clip.id)] });
        deps.notify?.(`Vista previa #${res.part || partNum || 1} lista (${Math.round(res.duration || 0)}s${res.remotionUsed ? ' • Remotion ✨' : ''}).`);
      } catch (err) {
        deps.notify?.(err.message || 'Error generando vista previa', true);
      } finally {
        if (btnEl) {
          btnEl.disabled = false;
          btnEl.innerHTML = origHtml;
        }
      }
    }

    el('cdramaSeriesList')?.addEventListener('click', async (e) => {
      const partsBtn = e.target.closest('.cdrama-parts-btn');
      if (partsBtn?.dataset.id) {
        const sid = partsBtn.dataset.id;
        if (expandedSeriesParts.has(sid)) {
          expandedSeriesParts.delete(sid);
          renderCDramaSeries(cachedCDramaSeries, cachedCDramaIngesting);
        } else {
          expandedSeriesParts.add(sid);
          fetchSeriesParts(sid, false);
        }
        return;
      }
      const refreshPartsBtn = e.target.closest('.cdrama-parts-refresh-btn');
      if (refreshPartsBtn?.dataset.id) {
        fetchSeriesParts(refreshPartsBtn.dataset.id, true);
        return;
      }
      const partPrevBtn = e.target.closest('.cdrama-part-preview-btn');
      if (partPrevBtn?.dataset.id) {
        await triggerSeriesPreview(partPrevBtn.dataset.id, Number(partPrevBtn.dataset.part) || 1, partPrevBtn);
        return;
      }
      const reanalyzeBtn = e.target.closest('.cdrama-reanalyze-btn');
      if (reanalyzeBtn?.dataset.id) {
        const sid = reanalyzeBtn.dataset.id;
        const sObj = cachedCDramaSeries.find((x) => x.id === sid) || {};
        const mode = sObj.mode || el('cdramaSeriesMode')?.value || 'story_arc';
        const suspenseLevel = sObj.suspense_level || el('cdramaSeriesSuspenseLevel')?.value || 'high';
        const renderEngine = sObj.render_engine || el('cdramaSeriesRenderEngine')?.value || 'hybrid_remotion';
        const clipSec = Number(sObj.clip_sec) || Number(el('cdramaSeriesClipSec')?.value) || 66;
        const maxMoments = Number(el('cdramaSeriesMaxMoments')?.value) || 12;
        const origTxt = reanalyzeBtn.textContent;
        reanalyzeBtn.disabled = true;
        reanalyzeBtn.textContent = '⏳ Analizando...';
        try {
          const res = await deps.apiJson(`/api/growth/cdrama/series/${encodeURIComponent(sid)}/reanalyze`, {
            method: 'POST',
            headers: { 'Content-Type': 'application/json' },
            body: JSON.stringify({ mode, suspenseLevel, renderEngine, clipSec, maxMoments })
          });
          seriesPartsCache.delete(sid);
          renderCDramaSeries(res.series || [], res.ingesting || {});
          if (expandedSeriesParts.has(sid)) {
            fetchSeriesParts(sid, true);
          }
          deps.notify?.(`Re-análisis con Suspenso completado (${getContentModeMeta(mode).shortLabel} • ${getSuspenseMeta(suspenseLevel).label}).`);
        } catch (err) {
          deps.notify?.(err.message || 'Error re-analizando con suspenso', true);
          reanalyzeBtn.disabled = false;
          reanalyzeBtn.textContent = origTxt;
        }
        return;
      }
      const actBtn = e.target.closest('.cdrama-act-btn');
      if (actBtn?.dataset.id) {
        try {
          const res = await deps.apiJson(`/api/growth/cdrama/series/${encodeURIComponent(actBtn.dataset.id)}/activate`, { method: 'POST' });
          renderCDramaSeries(res.series || [], res.ingesting || {});
          deps.notify?.('Serie marcada como ACTIVA.');
        } catch (err) {
          deps.notify?.(err.message, true);
        }
        return;
      }
      const setPartBtn = e.target.closest('.cdrama-set-part-btn');
      if (setPartBtn?.dataset.id) {
        const sid = setPartBtn.dataset.id;
        const inp = el('cdramaSeriesList')?.querySelector(`.cdrama-part-input[data-id="${CSS.escape(sid)}"]`);
        const nextPart = Math.max(1, parseInt(inp?.value || '1', 10) || 1);
        setPartBtn.disabled = true;
        try {
          const res = await deps.apiJson(`/api/growth/cdrama/series/${encodeURIComponent(sid)}/part`, {
            method: 'PATCH',
            headers: { 'Content-Type': 'application/json' },
            body: JSON.stringify({ nextPart })
          });
          renderCDramaSeries(res.series || [], res.ingesting || {});
          deps.notify?.(`Próximo episodio ajustado a Ep. ${nextPart}.`);
        } catch (err) {
          deps.notify?.(err.message || 'Error ajustando episodio', true);
          setPartBtn.disabled = false;
        }
        return;
      }
      const prevBtn = e.target.closest('.cdrama-preview-btn');
      if (prevBtn?.dataset.id) {
        await triggerSeriesPreview(prevBtn.dataset.id, null, prevBtn);
        return;
      }
      const delBtn = e.target.closest('.cdrama-del-btn');
      if (delBtn?.dataset.id) {
        if (!confirm('¿Eliminar esta serie de la cola y borrar su archivo descargado?')) return;
        try {
          const sid = delBtn.dataset.id;
          const res = await deps.apiJson(`/api/growth/cdrama/series/${encodeURIComponent(sid)}`, { method: 'DELETE' });
          expandedSeriesParts.delete(sid);
          seriesPartsCache.delete(sid);
          renderCDramaSeries(res.series || [], res.ingesting || {});
          deps.notify?.('Serie eliminada de la cola.');
        } catch (err) {
          deps.notify?.(err.message, true);
        }
      }
    });

    applyQueueSnapshot = (series) => renderCDramaSeries(series, cachedCDramaIngesting);
    loadCDramaSeries();
  }

  let bound = false;
  window.Projecto9xGrowth = {
    init(configDeps) {
      deps = { ...deps, ...configDeps };
      if (!bound) {
        bound = true;
        bindOnce();
      }
      populateAccountLinks();
    },
    applySnapshot,
    applyJobUpdate,
    applyActivityLog,
    refreshAccountsDropdown: populateAccountLinks,
    setActivePlatform(plat) {
      activePlatform = ['tiktok', 'youtube', 'facebook'].includes(plat) ? plat : 'tiktok';
      applyPlatformMode();
    },
    getClips: () => localState.clips.filter((clip) => !['missing', 'unindexed'].includes(clip.fileStatus))
  };
})();
