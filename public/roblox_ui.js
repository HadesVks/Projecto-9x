(() => {
  const esc = (s) => String(s ?? '').replace(/[&<>"']/g, (c) => (
    { '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' }[c]
  ));

  let deps = null;
  let lastSnapshot = null;
  let lastIngest = {};
  let startingLive = false;
  let lastStreams = [];
  let bridgeKey = '';
  let musicTracks = [];
  let currentWebTrack = '';
  let shieldTickTimer = null;
  let lastLocalVolAt = 0;
  let volSyncTimer = null;
  let suppressAudioEvents = false;
  let bound = false;
  const bpmCache = new Map();
  let bpmAnalyzeSeq = 0;

  function setAutoBeatBadge(text, active = false) {
    const badge = el('rbxAutoBeatBadge');
    if (!badge) return;
    badge.textContent = text;
    badge.className = active ? 'tag tag-accent' : 'tag';
  }

  // Detector automático de BPM con Web Audio API (analiza energía de graves / kick por autocorrelación)
  async function analyzeAndSyncTrackBpm(filename) {
    if (!filename) return;
    const seq = ++bpmAnalyzeSeq;
    if (bpmCache.has(filename)) {
      const cached = bpmCache.get(filename);
      setAutoBeatBadge(`🟢 Auto-Beat Sync: ${cached} BPM`, true);
      if (lastSnapshot?.config?.danceBpm !== cached) {
        patchRobloxConfig({ danceBpm: cached }).catch(() => {});
      }
      return;
    }
    setAutoBeatBadge('⏳ Analizando beat...', false);
    try {
      const resp = await fetch(`/dance-music/${encodeURIComponent(filename)}`);
      if (!resp.ok || seq !== bpmAnalyzeSeq) return;
      const arrBuf = await resp.arrayBuffer();
      const AudioCtx = window.AudioContext || window.webkitAudioContext;
      if (!AudioCtx) return;
      const ctx = new AudioCtx();
      const audioBuf = await ctx.decodeAudioData(arrBuf.slice(0));
      ctx.close().catch(() => {});
      if (seq !== bpmAnalyzeSeq) return;

      const sr = audioBuf.sampleRate;
      const ch = audioBuf.getChannelData(0);
      // Tomar hasta 30s desde el 15% de la canción (zona con beat estable)
      const startSample = Math.min(Math.floor(ch.length * 0.15), Math.max(0, ch.length - sr * 20));
      const maxSamples = Math.min(ch.length - startSample, sr * 30);
      const step = Math.max(1, Math.floor(sr * 0.01)); // ventanas de 10 ms (100 Hz)
      const envLen = Math.floor(maxSamples / step);
      if (envLen < 300) return;

      // Filtro paso-bajo simple (énfasis en kick/graves) + envolvente de energía positiva
      const env = new Float32Array(envLen);
      let lp = 0;
      const alpha = 0.08;
      let prevE = 0;
      for (let i = 0; i < envLen; i++) {
        let sum = 0;
        const base = startSample + i * step;
        for (let k = 0; k < step; k += 4) {
          lp += alpha * (ch[base + k] - lp);
          sum += lp * lp;
        }
        const e = Math.sqrt(sum / Math.max(1, step / 4));
        env[i] = Math.max(0, e - prevE);
        prevE = e * 0.85 + prevE * 0.15;
      }

      // Autocorrelación para lags entre 78 BPM y 158 BPM (a 100 Hz: lag = 6000 / bpm)
      let bestBpm = 120;
      let bestScore = -1;
      for (let bpm = 78; bpm <= 158; bpm++) {
        const lag = Math.round(6000 / bpm);
        let score = 0;
        const limit = envLen - lag;
        for (let i = 0; i < limit; i++) {
          score += env[i] * env[i + lag];
        }
        // Ligero peso armónico en 2x lag (estabilidad de compás)
        const lag2 = lag * 2;
        if (lag2 < envLen) {
          let score2 = 0;
          for (let i = 0; i < envLen - lag2; i++) {
            score2 += env[i] * env[i + lag2];
          }
          score += score2 * 0.5;
        }
        if (score > bestScore) {
          bestScore = score;
          bestBpm = bpm;
        }
      }

      bpmCache.set(filename, bestBpm);
      if (seq !== bpmAnalyzeSeq) return;
      setAutoBeatBadge(`🟢 Auto-Beat Sync: ${bestBpm} BPM`, true);
      await patchRobloxConfig({ danceBpm: bestBpm }).catch(() => {});
    } catch (_) {
      if (seq === bpmAnalyzeSeq) {
        const fb = lastSnapshot?.config?.danceBpm || 120;
        setAutoBeatBadge(`🟢 Auto-Beat Sync: ${fb} BPM`, true);
      }
    }
  }

  function parsePct(val, fallback = 65) {
    const n = Number(val);
    return Number.isFinite(n) ? Math.max(0, Math.min(100, Math.round(n))) : fallback;
  }

  function applyWebVolumeUi(pct) {
    const clean = parsePct(pct, 65);
    const audio = el('rbxWebAudioPlayer');
    if (audio) audio.volume = clean / 100;
    const range = el('rbxWebVolRange');
    if (range && Number(range.value) !== clean) range.value = String(clean);
    const lbl = el('rbxWebVolLabel');
    if (lbl) lbl.textContent = clean === 0 ? '0% (Mute)' : `${clean}%`;
  }

  function updateBatDownloadLink() {
    const link = el('rbxDownloadBatBtn');
    if (!link) return;
    const quality = encodeURIComponent(el('rbxLiveQualitySelect')?.value || '720p30');
    link.href = `/api/roblox/launcher.bat?quality=${quality}`;
  }

  const el = (id) => document.getElementById(id);

  function readFileAsDataUrl(file) {
    return new Promise((resolve, reject) => {
      const reader = new FileReader();
      reader.onload = () => resolve(String(reader.result || ''));
      reader.onerror = () => reject(new Error('No se pudo leer el archivo de audio.'));
      reader.readAsDataURL(file);
    });
  }

  function formatTrackLabel(filename) {
    const raw = String(filename || '');
    const genreMatch = raw.match(/^(DEMBOW|EDM|URBAN|POP)_(.+)$/i);
    if (genreMatch) {
      const cleanName = genreMatch[2].replace(/\.[^.]+$/, '').replace(/_/g, ' ');
      return `[${genreMatch[1].toUpperCase()}] ${cleanName}`;
    }
    return raw
      .replace(/^[0-9a-z]+_/i, '')
      .replace(/\.[^.]+$/, '')
      .replace(/_/g, ' ');
  }

  function normalizeTrackEntry(t) {
    if (typeof t === 'string') {
      const filename = t.trim();
      if (!filename) return null;
      return { filename, isDefault: filename.toLowerCase().startsWith('default_') };
    }
    if (t && typeof t === 'object' && typeof t.filename === 'string' && t.filename.trim()) {
      return {
        filename: t.filename.trim(),
        isDefault: Boolean(t.isDefault) || t.filename.toLowerCase().startsWith('default_')
      };
    }
    return null;
  }

  function getTrackList() {
    const raw = musicTracks.length > 0 ? musicTracks : (deps?.getDanceMusic?.() || []);
    if (!Array.isArray(raw)) return [];
    return raw.map(normalizeTrackEntry).filter(Boolean);
  }

  function syncAudioSource(filename, autoPlay = false) {
    const audio = el('rbxWebAudioPlayer');
    if (!audio) return;
    suppressAudioEvents = true;
    setTimeout(() => { suppressAudioEvents = false; }, 160);
    if (!filename) {
      audio.removeAttribute('src');
      audio.load();
      return;
    }
    const nextUrl = `/dance-music/${encodeURIComponent(filename)}`;
    if (audio.getAttribute('data-track') !== filename) {
      audio.setAttribute('data-track', filename);
      audio.src = nextUrl;
    }
    const range = el('rbxWebVolRange');
    const volPct = range ? parsePct(range.value, 65) : parsePct(lastSnapshot?.config?.webMusicVolume, 65);
    audio.volume = volPct / 100;
    currentWebTrack = filename;
    if (autoPlay) {
      audio.play().catch(() => {});
    }
    analyzeAndSyncTrackBpm(filename);
  }

  function renderMusicSelect(preferred = '') {
    const sel = el('rbxWebMusicSelect');
    const delBtn = el('rbxDeleteMusicBtn');
    const allTracks = getTrackList();
    const realTracks = allTracks.filter((t) => !t.isDefault);
    const tracks = realTracks.length > 0 ? realTracks : allTracks;
    if (!sel) return;

    if (tracks.length === 0) {
      sel.innerHTML = '<option value="">Sin pistas en dance_party/music</option>';
      if (delBtn) delBtn.disabled = true;
      return;
    }

    const wanted = preferred || currentWebTrack || lastSnapshot?.config?.webMusicTrack || tracks[0].filename;
    sel.innerHTML = tracks.map((t) => {
      const label = t.isDefault ? `${formatTrackLabel(t.filename)} (Base)` : formatTrackLabel(t.filename);
      return `<option value="${esc(t.filename)}">${esc(label)}</option>`;
    }).join('');

    const chosen = tracks.some((t) => t.filename === wanted) ? wanted : tracks[0].filename;
    sel.value = chosen;
    syncAudioSource(chosen, false);

    const activeTrack = tracks.find((t) => t.filename === chosen);
    if (delBtn) delBtn.disabled = !activeTrack || Boolean(activeTrack.isDefault);
  }

  let preferredPlatform = '';

  function updateIngestHostDisplay() {
    const hostInp = el('rbxIngestHostInput');
    if (hostInp) {
      const host = window.location.hostname || '127.0.0.1';
      hostInp.value = `${host} : 19550 / 34872`;
    }
  }

  function renderAccountSelect(platformHint) {
    if (platformHint !== undefined && platformHint !== null) {
      preferredPlatform = String(platformHint);
    }
    const sel = el('rbxLiveAccountSelect');
    if (!sel) return;
    const allAccounts = deps?.getAccounts?.() || [];
    const accounts = ['tiktok', 'youtube', 'facebook'].includes(preferredPlatform)
      ? allAccounts.filter((a) => a.platform === preferredPlatform)
      : allAccounts.filter((a) => ['tiktok', 'youtube', 'facebook', 'kick', 'twitch', 'custom'].includes(a.platform));
    const prev = sel.value;

    const platBadge = (p) => (p === 'youtube' ? 'YouTube Live' : (p === 'tiktok' ? 'TikTok' : (p === 'facebook' ? 'Facebook' : p.toUpperCase())));
    const noAccBox = el('rbxNoAccountNotice');

    if (accounts.length === 0) {
      const targetName = preferredPlatform ? platBadge(preferredPlatform) : 'TikTok o YouTube';
      sel.innerHTML = `<option value="">Aún no tienes cuenta de ${esc(targetName)} — agrégala en Cuentas</option>`;
      if (noAccBox) {
        const destPlat = ['tiktok', 'youtube', 'facebook'].includes(preferredPlatform) ? preferredPlatform : 'system';
        noAccBox.style.display = 'flex';
        noAccBox.innerHTML = `
          <span>Conecta una cuenta de <strong>${esc(targetName)}</strong> primero para poder poner Roblox en vivo aquí.</span>
          <button type="button" class="btn btn-sm btn-primary" data-open-platform="${esc(destPlat)}" data-open-tab="accounts">Conectar cuenta →</button>
        `;
      }
      renderSimulcastBox();
      syncPlatformHints();
      renderIngestAndStreamBadges();
      return;
    }

    if (noAccBox) {
      noAccBox.style.display = 'none';
      noAccBox.innerHTML = '';
    }

    sel.innerHTML = accounts.map((a) => {
      const tag = a.platform === 'tiktok' && a.verified === false ? ' [sin LIVE]' : '';
      const handlePart = a.username ? ` @${a.username}` : '';
      return `<option value="${esc(a.id)}">[${esc(platBadge(a.platform))}] ${esc(a.name || a.username || a.id)}${esc(handlePart)}${esc(tag)}</option>`;
    }).join('');

    if (prev && accounts.some((a) => a.id === prev)) {
      sel.value = prev;
    }
    renderSimulcastBox();
    syncPlatformHints();
    renderIngestAndStreamBadges();
  }

  function renderSimulcastBox() {
    const box = el('rbxSimulcastBox');
    if (!box) return;
    const primaryId = el('rbxLiveAccountSelect')?.value || '';
    const rtmpExtras = (deps?.getAccounts?.() || []).filter((a) =>
      a.id !== primaryId && a.platform !== 'tiktok' && a.hasStreamKey !== false && a.rtmpServer
    );
    if (rtmpExtras.length === 0) {
      box.innerHTML = '<span class="hint">Agrega cuentas RTMP de YouTube o Facebook en Cuentas para activar Simulcast (ej. TikTok + YouTube a la vez).</span>';
      return;
    }
    const prevChecked = new Set(Array.from(box.querySelectorAll('input[type="checkbox"]:checked')).map((i) => i.value));
    box.innerHTML = rtmpExtras.map((a) => `
      <label class="checkbox-container" style="margin:0;">
        <input type="checkbox" class="rbx-simulcast-chk" value="${esc(a.id)}" ${prevChecked.has(a.id) ? 'checked' : ''} />
        <span><strong>${esc(a.name)}</strong> (${esc(a.platform.toUpperCase())})</span>
      </label>
    `).join('');
  }

  function syncPlatformHints() {
    const accId = el('rbxLiveAccountSelect')?.value || '';
    const acc = (deps?.getAccounts?.() || []).find((a) => a.id === accId);
    const plat = preferredPlatform || acc?.platform || 'tiktok';
    const isTikTok = plat === 'tiktok';

    const chatBadge = el('rbxChatStatusBadge');
    if (chatBadge) chatBadge.style.display = isTikTok ? '' : 'none';
    const chatGroup = el('rbxTikTokChatGroup');
    if (chatGroup) chatGroup.style.display = isTikTok ? '' : 'none';
    const goalWrap = el('rbxLiveGoalWrap');
    if (goalWrap) goalWrap.style.display = isTikTok ? '' : 'none';
    const goalBody = el('rbxLiveGoalBody');
    const goalChk = el('rbxNativeGiftGoal');
    if (goalBody && goalChk) goalBody.style.display = goalChk.checked ? '' : 'none';

    const accLabel = el('rbxAccountLabel');
    if (accLabel) {
      accLabel.textContent = plat === 'youtube'
        ? 'Cuenta de YouTube Live (Stream Key RTMP)'
        : plat === 'facebook'
          ? 'Página de Facebook (RTMPS Live)'
          : 'Cuenta de TikTok LIVE';
    }

    const rulesTitle = el('rbxRulesStepTitle');
    if (rulesTitle) {
      rulesTitle.textContent = isTikTok
        ? '3. Reglas de Prioridades, Filtro Real de Chat & TikTok'
        : '3. Reglas de Prioridades & Filtro Real de Chat';
    }
    const rulesHint = el('rbxRulesHint');
    if (rulesHint) {
      rulesHint.innerHTML = 'Cada usuario del chat se verifica contra la <strong>API oficial de Roblox</strong> (ignora comentarios normales y nunca pone skins random). Regalos: <strong>Priority Plus (1–29)</strong>, <strong>Meteor (30–99)</strong>, <strong>Fatality (100–298)</strong>, <strong>Statue (299+)</strong>.';
    }

    const noteEl = el('rbxPlatformHint');
    if (noteEl) {
      if (plat === 'youtube') {
        noteEl.textContent = 'Modo YouTube Live: usa Vertical 9:16 para Shorts en vivo o Horizontal 16:9 para pantalla ancha.';
      } else if (plat === 'facebook') {
        noteEl.textContent = 'Modo Facebook Live: transmite directamente a tu Página de Facebook.';
      } else {
        noteEl.textContent = 'Modo TikTok LIVE: el chat, likes y regalos del público entran solos.';
      }
    }
  }

  function renderIngestAndStreamBadges() {
    const ingBadge = el('rbxIngestBadge');
    if (ingBadge) {
      if (lastIngest.videoReady === true) {
        const mbps = (Number(lastIngest.kbps || 0) / 1000).toFixed(1);
        const ip = String(lastIngest.remoteIp || '');
        const route = ip.startsWith('100.') ? 'Tailscale' : 'LAN';
        ingBadge.textContent = `Vídeo listo · ${mbps} Mbps (${route})`;
        ingBadge.className = 'tag tag-accent';
      } else {
        ingBadge.textContent = (lastIngest.tcpConnected ?? lastIngest.connected)
          ? 'TCP conectado · sin vídeo H.264 válido'
          : 'Captura no detectada · TCP desconectado';
        ingBadge.className = 'tag';
      }
    }

    const liveBadge = el('rbxLiveStreamBadge');
    const goBtn = el('rbxGoLiveBtn');
    const stopBtn = el('rbxStopLiveBtn');
    const hasAccount = Boolean(el('rbxLiveAccountSelect')?.value);
    const activeLive = (lastStreams || []).find((s) =>
      s.config?.mode === 'roblox_live' && ['checking', 'starting', 'running', 'reconnecting'].includes(s.status)
    );
    const isStreaming = lastIngest.streaming === true;
    const hasActiveEmission = Boolean(activeLive || lastIngest.live || isStreaming);
    const preflightHint = el('rbxStartLiveHint');
    if (preflightHint) {
      const message = hasAccount && !hasActiveEmission ? capturePreflightMessage() : '';
      if (preflightHint.textContent !== message) preflightHint.textContent = message;
      preflightHint.hidden = !message;
    }
    if (liveBadge) {
      if (activeLive) {
        const fps = activeLive.stats?.fps ? ` · ${activeLive.stats.fps} fps` : '';
        const routeTxt = activeLive.effectiveRoute ? ` · ${activeLive.effectiveRoute}` : '';
        liveBadge.textContent = activeLive.status === 'running'
          ? `🔴 EN VIVO (${activeLive.id}${fps}${routeTxt})`
          : `⏳ ${activeLive.status.toUpperCase()} (${activeLive.id}${routeTxt})`;
        liveBadge.className = 'tag tag-accent';
      } else if (lastIngest.live || isStreaming) {
        const accLbl = lastIngest?.accountName ? ` · ${lastIngest.accountName}` : '';
        const routeLbl = lastIngest?.effectiveRoute
          ? ` · ${lastIngest.effectiveRoute === 'p9x-vpn' ? `p9x-vpn${lastIngest.proxyPort ? `:${lastIngest.proxyPort}` : ''}` : 'directo'}`
          : '';
        const encLbl = lastIngest?.encoder ? ` · ${lastIngest.encoder}` : '';
        liveBadge.textContent = `${isStreaming ? '🔴 EN VIVO' : 'Directo: esperando salida de vídeo'}${accLbl}${routeLbl}${encLbl}`;
        liveBadge.className = 'tag tag-accent';
      } else {
        liveBadge.textContent = 'Directo: apagado';
        liveBadge.className = 'tag';
      }
    }
    if (goBtn) goBtn.disabled = startingLive || hasActiveEmission || !hasAccount || Boolean(capturePreflightMessage());
    if (stopBtn) stopBtn.disabled = !hasActiveEmission;
    const stopHint = el('rbxStopLiveHint');
    if (stopHint) {
      stopHint.style.display = hasActiveEmission ? 'none' : 'inline';
    }
  }

  function capturePreflightMessage() {
    if (lastIngest.videoReady === true) return '';
    return (lastIngest.tcpConnected ?? lastIngest.connected)
      ? 'TCP conectado sin vídeo H.264 válido en :19550. Verifica OBS/capturadora antes de iniciar.'
      : 'Captura de vídeo no detectada en :19550. Ejecuta Iniciar_Roblox_Live.bat y verifica OBS/capturadora.';
  }

  function renderRobloxLiveError(err) {
    const box = el('rbxLiveErrorBanner');
    if (!box) return;
    if (!err) {
      box.style.display = 'none';
      box.innerHTML = '';
      return;
    }
    const isVpnDown = Boolean(err.vpnDown || (err.status === 503 && /vpn|tun-p9x/i.test(String(err.message || ''))));
    const title = isVpnDown
      ? 'La VPN de TikTok (p9x-vpn) no está activa — emisión bloqueada sin fuga a tu IP'
      : 'No se pudo iniciar la emisión de Roblox';
    const techSummary = isVpnDown
      ? `HTTP 503 · VPN (p9x-vpn) caída`
      : `Estado técnico${err.status ? ` (HTTP ${err.status})` : ''}`;
    box.innerHTML = `
      <strong>${esc(title)}</strong>
      <div>${esc(err.message || 'No se pudo iniciar la transmisión de Roblox.')}</div>
      <details class="tech-details-inline" style="margin-top:6px;">
        <summary>Ver detalles</summary>
        <div class="hint" style="margin-top:4px;">${esc(techSummary)}</div>
      </details>
      ${isVpnDown ? `
        <div class="live-error-banner-actions">
          <button type="button" class="btn btn-sm btn-accent-sm" data-rbx-err-act="open-vpn">Abrir VPN (Solo TikTok)</button>
          <button type="button" class="btn btn-sm btn-neutral-sm" data-rbx-err-act="force-direct">Usar Sin VPN (directo)</button>
        </div>
      ` : ''}
    `;
    box.style.display = 'block';
  }

  function renderMainDonorBox() {
    const mainBox = el('rbxMainDonorBox');
    if (!mainBox) return;
    const donor = lastSnapshot?.mainDonor;
    if (!donor) {
      mainBox.innerHTML = '<span class="hint">Esperando primera donación o prueba...</span>';
      return;
    }

    const now = Date.now();
    const prioUntil = Number(donor.priorityUntil || donor.shieldUntil || 0);
    const remSec = prioUntil > now ? Math.ceil((prioUntil - now) / 1000) : 0;
    const pct = Math.min(100, Math.round((remSec / 30) * 100));
    const actionLbl = donor.giftAction || donor.effectType || 'chat';

    mainBox.innerHTML = `
      <div style="display:flex;justify-content:space-between;align-items:center;gap:8px;flex-wrap:wrap;">
        <div>
          <strong>@${esc(donor.tiktokUser)}</strong>
          <span class="tag tag-accent" style="margin-left:6px;">Roblox: ${esc(donor.robloxUsername || 'Sin vincular')}</span>
        </div>
        <span class="tag">${esc(donor.giftName || 'Chat')} · <strong>${esc(actionLbl)}</strong></span>
      </div>
      <div style="margin-top:8px;">
        <div style="display:flex;justify-content:space-between;font-size:12px;margin-bottom:4px;">
          <span>${remSec > 0
            ? `👑 Priority activo: <strong>${remSec}s</strong> (protegido contra chat normal)`
            : '💬 Modo libre — el siguiente usuario verificado del chat puede entrar'}</span>
          <span class="hint">${remSec > 0 ? `${remSec}s` : '0s'}</span>
        </div>
        <div style="height:6px;border-radius:99px;background:var(--border-subtle);overflow:hidden;">
          <div style="height:100%;width:${pct}%;background:${remSec > 0 ? 'var(--accent-amber)' : 'var(--accent-cyan)'};transition:width 0.35s linear;"></div>
        </div>
      </div>
    `;
  }

  async function refreshMusicTracks(preferred = '') {
    if (!deps?.apiJson) return;
    try {
      const data = await deps.apiJson('/api/dance-party/music');
      if (Array.isArray(data.tracks)) {
        musicTracks = data.tracks;
        deps?.setDanceMusic?.(data.tracks);
        renderMusicSelect(preferred);
      }
    } catch {}
  }

  function renderState() {
    if (!lastSnapshot) return;
    const cfg = lastSnapshot.config || {};
    const topLikes = Array.isArray(lastSnapshot.topLikes) ? lastSnapshot.topLikes : [];
    const links = Array.isArray(lastSnapshot.recentLinks) ? lastSnapshot.recentLinks : [];

    const navBadge = el('robloxLinksCount');
    if (navBadge) navBadge.textContent = String(lastSnapshot.linksCount || 0);

    const targetInp = el('rbxTikTokTarget');
    if (targetInp && !targetInp.value && cfg.tiktokTarget) {
      targetInp.value = cfg.tiktokTarget;
    }
    const fbChk = el('rbxFallbackChk');
    if (fbChk) fbChk.checked = cfg.tiktokFallback !== false;

    const styleSel = el('rbxMusicStyleSelect');
    if (styleSel && document.activeElement !== styleSel && cfg.musicStyle) {
      styleSel.value = cfg.musicStyle;
    }

    const audioModeSel = el('rbxAudioModeSelect');
    if (audioModeSel && document.activeElement !== audioModeSel && cfg.audioMode) {
      audioModeSel.value = cfg.audioMode;
    }
    const volInp = el('rbxWebVolRange');
    if (volInp && document.activeElement !== volInp && (Date.now() - lastLocalVolAt) > 1200 && cfg.webMusicVolume !== undefined) {
      applyWebVolumeUi(cfg.webMusicVolume);
    }

    const camSel = el('rbxCameraPresetSelect');
    if (camSel && document.activeElement !== camSel && cfg.cameraPreset) {
      camSel.value = cfg.cameraPreset;
    }
    const camSpdInp = el('rbxCameraSpeedRange');
    if (camSpdInp && document.activeElement !== camSpdInp && cfg.cameraSpeed !== undefined) {
      camSpdInp.value = String(cfg.cameraSpeed);
      const lbl = el('rbxCameraSpeedLabel');
      if (lbl) lbl.textContent = `${Number(cfg.cameraSpeed).toFixed(1)}x`;
    }
    const camFocusChk = el('rbxCamFocusChk');
    if (camFocusChk) camFocusChk.checked = cfg.cameraFocusEnabled !== false;
    const camFocusSecInp = el('rbxCamFocusSecInput');
    if (camFocusSecInp && document.activeElement !== camFocusSecInp && cfg.cameraFocusSec !== undefined) {
      camFocusSecInp.value = String(cfg.cameraFocusSec);
    }

    const chatModeSel = el('rbxChatTriggerModeSelect');
    if (chatModeSel && document.activeElement !== chatModeSel && cfg.chatTriggerMode) {
      chatModeSel.value = cfg.chatTriggerMode;
    }
    const stageRotInp = el('rbxStageRotateSecInput');
    if (stageRotInp && document.activeElement !== stageRotInp && cfg.stageRotateSec !== undefined) {
      stageRotInp.value = String(cfg.stageRotateSec);
    }
    document.querySelectorAll('[data-rbx-stage]').forEach((btn) => {
      const st = btn.getAttribute('data-rbx-stage');
      if (st && st !== 'next') {
        btn.className = (st === 'sunset_beach' ? 'sunny_beach' : st) === (cfg.stageMode || 'auto') ? 'btn btn-sm btn-accent-sm' : 'btn btn-sm btn-neutral-sm';
      }
    });
    const clearShieldBtn = el('rbxClearShieldBtn');
    if (clearShieldBtn) {
      const active = Number(lastSnapshot.priorityRemainingSec || 0) > 0 || Number(lastSnapshot.mainDonor?.priorityUntil || 0) > Date.now();
      clearShieldBtn.disabled = !active;
    }

    const rbxSndInp = el('rbxRobloxSoundIdInput');
    if (rbxSndInp && document.activeElement !== rbxSndInp && cfg.robloxSoundId && !rbxSndInp.value) {
      rbxSndInp.value = cfg.robloxSoundId;
    }
    const rbxVolInp = el('rbxRobloxSoundVolInput');
    if (rbxVolInp && document.activeElement !== rbxVolInp && cfg.robloxSoundVolume !== undefined) {
      rbxVolInp.value = String(cfg.robloxSoundVolume);
    }
    const rbxSndStatus = el('rbxRobloxSoundStatus');
    if (rbxSndStatus) {
      if (cfg.audioMode === 'web_dj') {
        rbxSndStatus.textContent = 'Audio dentro de Roblox: 🔇 silenciado (suena pista DJ del Panel en PC y TikTok).';
      } else if (cfg.audioMode === 'silent') {
        rbxSndStatus.textContent = 'Audio dentro de Roblox: 🔇 silenciado (Directo sin música).';
      } else if (cfg.robloxSoundId) {
        rbxSndStatus.textContent = cfg.robloxSoundPlaying
          ? `Audio Roblox: ▶️ sonando ${cfg.robloxSoundId} (${cfg.robloxSoundVolume ?? 65}%)`
          : `Audio Roblox: ⏹️ pausado (${cfg.robloxSoundId})`;
      } else {
        rbxSndStatus.textContent = `Audio Roblox: ▶️ música automática del estilo (${cfg.musicStyle || 'dembow'}, ${cfg.robloxSoundVolume ?? 65}%).`;
      }
    }

    if (cfg.webMusicTrack && cfg.webMusicTrack !== currentWebTrack) {
      renderMusicSelect(cfg.webMusicTrack);
    }

    const slStatus = el('rbxStreamlabsStatus');
    if (slStatus) {
      slStatus.textContent = cfg.hasStreamlabsToken
        ? `Streamlabs Socket: ${cfg.streamlabsState || 'disconnected'}${cfg.streamlabsError ? ` (${cfg.streamlabsError})` : ''}`
        : 'Streamlabs Socket: opcional (no configurado)';
    }

    const keyInput = el('rbxBridgeKeyInput');
    if (keyInput && bridgeKey) {
      keyInput.value = bridgeKey;
    }
    updateIngestHostDisplay();

    renderMainDonorBox();

    const topBox = el('rbxTopLikesBox');
    if (topBox) {
      const statue = lastSnapshot.statueOwner;
      const prioList = Array.isArray(lastSnapshot.priorityQueuePreview) ? lastSnapshot.priorityQueuePreview : [];
      const chatList = Array.isArray(lastSnapshot.chatQueuePreview) ? lastSnapshot.chatQueuePreview : [];
      topBox.innerHTML = `
        <div style="margin-bottom:6px;font-size:12px;">
          🗿 <strong>Estatua Dorada:</strong> ${statue ? `${esc(statue.robloxUsername)} (@${esc(statue.tiktokUser)} · ${statue.totalCoins || 0} 🪙)` : '<span class="hint">Roblox (esperando regalo Statue)</span>'}
        </div>
        <div style="margin-bottom:6px;font-size:12px;">
          👑 <strong>Cola Priority VIP (${Number(lastSnapshot.priorityQueueCount || 0)}):</strong>
          ${prioList.length > 0 ? prioList.map((q) => `<span class="tag tag-accent" style="margin:2px;">${esc(q.robloxUsername || q.tiktokUser)}</span>`).join('') : '<span class="hint">vacía</span>'}
        </div>
        <div style="font-size:12px;">
          💬 <strong>Cola Chat Verificada (${Number(lastSnapshot.chatQueueCount || 0)}):</strong>
          ${chatList.length > 0 ? chatList.map((q) => `<span class="tag" style="margin:2px;">${esc(q.robloxUsername)}</span>`).join('') : '<span class="hint">vacía</span>'}
        </div>
      `;
    }

    const linksBox = el('rbxRecentLinksBox');
    if (linksBox) {
      if (links.length === 0) {
        linksBox.innerHTML = '<span class="hint">Ningún usuario ha puesto su nombre todavía.</span>';
      } else {
        linksBox.innerHTML = links.map((l) => `
          <span class="tag" style="margin:2px 4px 2px 0;">@${esc(l.tiktokUser)} → <strong>${esc(l.robloxUsername)}</strong></span>
        `).join('');
      }
    }

    const actBadge = el('rbxActivityCountBadge');
    if (actBadge) {
      actBadge.textContent = `${Number(lastSnapshot.activityCount || 0)} activos`;
    }
    const actBox = el('rbxInvisibleStatsBox');
    if (actBox) {
      const activity = Array.isArray(lastSnapshot.topActivity) ? lastSnapshot.topActivity : [];
      if (activity.length === 0) {
        actBox.innerHTML = '<span class="hint">Observando silenciosamente: likes, regalos, destronos, chat y follows aparecerán aquí sin mostrarse en el directo.</span>';
      } else {
        actBox.innerHTML = activity.map((a) => `
          <div style="display:flex;justify-content:space-between;align-items:center;gap:8px;padding:4px 0;border-bottom:1px solid rgba(255,255,255,0.06);font-size:12px;">
            <span>
              <strong>@${esc(a.tiktokUser)}</strong>
              <small class="hint">(${esc(a.robloxUsername || 'VIP')})</small>
            </span>
            <span class="hint">🪙 ${a.totalCoins || 0} · ⚔️ ${a.dethrones || 0} · ❤️ ${a.likes || 0} · 💬 ${a.chats || 0}</span>
          </div>
        `).join('');
      }
    }
  }

  function renderAlertsListenerBadge(alertsStatus) {
    const badge = el('rbxChatStatusBadge');
    if (!badge) return;
    const listeners = Array.isArray(alertsStatus?.listeners) ? alertsStatus.listeners : [];
    const wanted = String(el('rbxTikTokTarget')?.value || '').trim().replace(/^@+/, '').toLowerCase();
    const rbx = listeners.find((l) => l.key === 'roblox')
      || (wanted ? listeners.find((l) => String(l.target || '').toLowerCase() === wanted) : null);
    if (!rbx) {
      badge.textContent = 'Chat TikTok: desconectado';
      badge.className = 'tag';
      return;
    }
    badge.textContent = `Chat TikTok (@${rbx.target}): ${rbx.state}`;
    badge.className = rbx.state === 'connected' ? 'tag tag-accent' : 'tag';
  }

  async function patchRobloxConfig(payload, toastMsg = '') {
    const data = await deps.apiJson('/api/roblox/config', {
      method: 'PATCH',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify(payload)
    });
    if (!data.ok || !data.config) throw new Error('El Bridge no confirmó la configuración.');
    lastSnapshot = { ...lastSnapshot, config: data.config };
    renderState();
    if (toastMsg) deps.notify(toastMsg);
    return data;
  }

  async function goLiveRoblox() {
    const accountId = el('rbxLiveAccountSelect')?.value || '';
    if (!accountId) {
      deps.notify('Selecciona una cuenta destino (TikTok o YouTube) primero.', true);
      return;
    }
    if (startingLive || lastIngest.live || lastIngest.streaming) return;
    const captureError = capturePreflightMessage();
    if (captureError) {
      deps.notify(captureError, true);
      return;
    }
    const targetAcc = (deps?.getAccounts?.() || []).find((a) => a.id === accountId);
    const platLabel = targetAcc?.platform === 'youtube' ? 'YouTube Live' : (targetAcc?.platform === 'facebook' ? 'Facebook Live' : 'TikTok LIVE');
    const extraAccountIds = Array.from(document.querySelectorAll('#rbxSimulcastBox .rbx-simulcast-chk:checked'))
      .map((i) => i.value)
      .filter((id) => id && id !== accountId);

    const audioMode = el('rbxAudioModeSelect')?.value || 'web_dj';
    const track = el('rbxWebMusicSelect')?.value || '';
    const webMusicVolume = parsePct(el('rbxWebVolRange')?.value, 65);
    const rawRbxVpn = el('rbxUseVpnSelect')?.value || '';
    const useVpnOverride = rawRbxVpn === 'true' ? true : (rawRbxVpn === 'false' ? false : null);
    const encoder = el('rbxEncoderSelect')?.value || 'auto';
    const payload = {
      accountId,
      ...(useVpnOverride !== null ? { useVpn: useVpnOverride } : {}),
      extraAccountIds,
      tiktokTitle: el('rbxLiveTitleInput')?.value.trim() || 'Roblox Skin Rating Live',
      layout: el('rbxLiveLayoutSelect')?.value || 'vertical_letterbox',
      quality: el('rbxLiveQualitySelect')?.value || '720p30',
      encoder,
      audioMode,
      mixMusic: audioMode === 'web_dj',
      musicTrack: track,
      webMusicVolume,
      webMusicPaused: false,
      tiktokTarget: el('rbxTikTokTarget')?.value.trim() || '',
      liveGoal: (() => {
        const tier3Gift = el('rbxGoalTier3Select')?.value === 'corgi' ? 'corgi' : 'hand_hearts';
        const tier3Val = Math.max(1, Math.min(9999, Math.round(Number(el('rbxGoalTarget_tier3')?.value) || (tier3Gift === 'corgi' ? 3 : 5))));
        return {
          enabled: el('rbxNativeGiftGoal') ? Boolean(el('rbxNativeGiftGoal').checked) : true,
          description: el('rbxNativeGoalDesc')?.value.trim().slice(0, 80) || 'Meta de la comunidad en vivo',
          targets: {
            bravo: Math.max(1, Math.min(9999, Math.round(Number(el('rbxGoalTarget_bravo')?.value) || 20))),
            doughnut: Math.max(1, Math.min(9999, Math.round(Number(el('rbxGoalTarget_doughnut')?.value) || 10))),
            tier3Gift,
            hand_hearts: tier3Gift === 'hand_hearts' ? tier3Val : 5,
            corgi: tier3Gift === 'corgi' ? tier3Val : 3
          }
        };
      })()
    };
    startingLive = true;
    renderIngestAndStreamBadges();
    renderRobloxLiveError(null);
    try {
      const data = await deps.apiJson('/api/roblox/go-live', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify(payload)
      });
      if (!data.ok || !data.ingest?.live) throw new Error('El servidor no confirmó el arranque de Roblox.');
      if (data.state) lastSnapshot = data.state;
      lastIngest = data.ingest;
      if (data.status) renderAlertsListenerBadge(data.status);
      renderState();
      renderIngestAndStreamBadges();
      if (audioMode === 'web_dj' && el('rbxAutoPlayWebChk')?.checked) {
        syncAudioSource(track || currentWebTrack, true);
      } else if (audioMode !== 'web_dj') {
        const audio = el('rbxWebAudioPlayer');
        if (audio && !audio.paused) audio.pause();
      }
      const simTxt = extraAccountIds.length > 0 ? ` + ${extraAccountIds.length} Simulcast` : '';
      const routeTxt = data.ingest?.effectiveRoute ? ` [${data.ingest.effectiveRoute}]` : '';
      deps.notify(`Arranque de Roblox solicitado hacia ${platLabel}${simTxt}${routeTxt}.`);
    } catch (err) {
      renderRobloxLiveError(err);
      deps.notify(err.message, true);
    } finally {
      startingLive = false;
      renderIngestAndStreamBadges();
    }
  }

  async function stopLiveRoblox() {
    try {
      const data = await deps.apiJson('/api/roblox/stop-live', { method: 'POST' });
      if (!data.ok || !data.ingest || data.ingest.live) throw new Error('El servidor no confirmó la detención.');
      lastIngest = data.ingest;
      renderIngestAndStreamBadges();
      deps.notify('Directo de Roblox detenido.');
    } catch (err) {
      deps.notify(err.message, true);
    }
  }

  async function saveConfig() {
    const payload = {
      tiktokTarget: el('rbxTikTokTarget')?.value.trim() || '',
      tiktokFallback: Boolean(el('rbxFallbackChk')?.checked),
      musicStyle: el('rbxMusicStyleSelect')?.value || 'edm',
      audioMode: el('rbxAudioModeSelect')?.value || 'web_dj',
      webMusicTrack: el('rbxWebMusicSelect')?.value || '',
      webMusicVolume: parsePct(el('rbxWebVolRange')?.value, 65),
      cameraPreset: el('rbxCameraPresetSelect')?.value || 'auto',
      cameraFocusEnabled: Boolean(el('rbxCamFocusChk')?.checked),
      chatTriggerMode: el('rbxChatTriggerModeSelect')?.value || 'smart'
    };
    const stageRot = Number(el('rbxStageRotateSecInput')?.value);
    if (Number.isFinite(stageRot) && stageRot >= 30 && stageRot <= 300) {
      payload.stageRotateSec = Math.round(stageRot);
    }
    const camSpeed = Number(el('rbxCameraSpeedRange')?.value);
    if (Number.isFinite(camSpeed) && camSpeed >= 0.4 && camSpeed <= 2.2) {
      payload.cameraSpeed = Number(camSpeed.toFixed(2));
    }
    const camFocusSec = Number(el('rbxCamFocusSecInput')?.value);
    if (Number.isFinite(camFocusSec) && camFocusSec >= 2 && camFocusSec <= 10) {
      payload.cameraFocusSec = Math.round(camFocusSec);
    }
    const rbxSound = el('rbxRobloxSoundIdInput')?.value.trim();
    if (rbxSound !== undefined) payload.robloxSoundId = rbxSound;
    const rbxVol = Number(el('rbxRobloxSoundVolInput')?.value);
    if (Number.isFinite(rbxVol) && rbxVol >= 0 && rbxVol <= 100) {
      payload.robloxSoundVolume = Math.round(rbxVol);
    }
    const tokenVal = el('rbxStreamlabsToken')?.value.trim();
    if (tokenVal) payload.streamlabsSocketToken = tokenVal;

    try {
      await patchRobloxConfig(payload, 'Configuración de Roblox Dance guardada.');
      if (el('rbxStreamlabsToken')) el('rbxStreamlabsToken').value = '';
    } catch (err) {
      deps.notify(err.message, true);
    }
  }

  async function focusCameraSlot(slot) {
    const durationSec = Math.max(2, Math.min(10, Math.round(Number(el('rbxCamFocusSecInput')?.value) || 4)));
    try {
      await deps.apiJson('/api/roblox/camera-focus', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ slot, durationSec })
      });
      deps.notify(`Cámara enfocando a ${slot} (${durationSec}s).`);
    } catch (err) {
      deps.notify(err.message, true);
    }
  }

  async function clearCurrentShieldNow() {
    try {
      const data = await deps.apiJson('/api/roblox/clear-shield', { method: 'POST' });
      if (data.state) lastSnapshot = data.state;
      renderState();
      deps.notify('Escudo del Rey quitado en vivo.');
    } catch (err) {
      deps.notify(err.message, true);
    }
  }

  async function applyMusicStyle() {
    const musicStyle = el('rbxMusicStyleSelect')?.value || 'edm';
    const payload = { musicStyle };
    const prefix = `${musicStyle.toUpperCase()}_`;
    const tracks = getTrackList().filter((t) => !t.isDefault);
    const curTrack = el('rbxWebMusicSelect')?.value || currentWebTrack || '';
    if (!curTrack.toUpperCase().startsWith(prefix)) {
      const match = tracks.find((t) => t.filename.toUpperCase().startsWith(prefix));
      if (match) {
        payload.webMusicTrack = match.filename;
        const audio = el('rbxWebAudioPlayer');
        const wasPlaying = Boolean(audio && !audio.paused);
        renderMusicSelect(match.filename);
        if (wasPlaying) syncAudioSource(match.filename, true);
      }
    }
    try {
      await patchRobloxConfig(payload);
      const trackNote = payload.webMusicTrack ? ` • 🎵 ${formatTrackLabel(payload.webMusicTrack)}` : '';
      deps.notify(`Coreografía cambiada a ${musicStyle.toUpperCase()}${trackNote}.`);
    } catch (err) {
      deps.notify(err.message, true);
    }
  }

  async function selectWebMusicTrack(filename, autoPlay = false) {
    if (!filename) return;
    syncAudioSource(filename, autoPlay);
    const delBtn = el('rbxDeleteMusicBtn');
    const track = getTrackList().find((t) => t.filename === filename);
    if (delBtn) delBtn.disabled = !track || Boolean(track.isDefault);
    try {
      const payload = { webMusicTrack: filename };
      if (autoPlay) payload.webMusicPaused = false;
      await patchRobloxConfig(payload);
      deps.notify(`Pista seleccionada para el navegador y el próximo arranque en modo DJ: ${formatTrackLabel(filename)}.`);
    } catch (err) {
      deps.notify(`Error cambiando canción: ${err.message}`, true);
    }
  }

  async function handleUploadMusic() {
    const inp = el('rbxMusicUploadInput');
    const btn = el('rbxUploadMusicBtn');
    const file = inp?.files?.[0];
    if (!file) return;
    if (file.size > 12 * 1024 * 1024) {
      deps.notify('La pista excede el límite de 12 MB.', true);
      inp.value = '';
      return;
    }
    if (btn) btn.disabled = true;
    try {
      const resp = await fetch(`/api/dance-party/music?filename=${encodeURIComponent(file.name)}`, {
        method: 'POST',
        headers: { 'Content-Type': 'application/octet-stream' },
        body: file
      });
      const data = await resp.json().catch(() => ({}));
      if (!resp.ok || data.ok === false) {
        throw new Error(data.error || `Error HTTP ${resp.status}`);
      }
      const listData = await deps.apiJson('/api/dance-party/music').catch(() => null);
      if (Array.isArray(listData?.tracks)) {
        musicTracks = listData.tracks;
        deps?.setDanceMusic?.(listData.tracks);
      }
      const nextFile = data.filename || file.name;
      renderMusicSelect(nextFile);
      if (nextFile) await selectWebMusicTrack(nextFile, true);
      deps.notify(`Pista subida y cargada: ${formatTrackLabel(nextFile)}`);
    } catch (err) {
      deps.notify(err.message, true);
    } finally {
      if (inp) inp.value = '';
      if (btn) btn.disabled = false;
    }
  }

  async function handleDeleteMusic() {
    const sel = el('rbxWebMusicSelect');
    const btn = el('rbxDeleteMusicBtn');
    const filename = sel?.value || '';
    const track = getTrackList().find((t) => t.filename === filename);
    if (!filename || !track || track.isDefault) return;
    if (btn) btn.disabled = true;
    try {
      const data = await deps.apiJson(`/api/dance-party/music/${encodeURIComponent(filename)}`, {
        method: 'DELETE'
      });
      if (Array.isArray(data.tracks)) {
        musicTracks = data.tracks;
        deps?.setDanceMusic?.(data.tracks);
      }
      renderMusicSelect();
      const nextSel = el('rbxWebMusicSelect')?.value || '';
      await patchRobloxConfig({ webMusicTrack: nextSel });
      deps.notify('Pista eliminada.');
    } catch (err) {
      deps.notify(err.message, true);
    } finally {
      if (btn) btn.disabled = false;
    }
  }

  function playNextWebTrack(autoPlay = true) {
    const allTracks = getTrackList();
    const realTracks = allTracks.filter((t) => !t.isDefault);
    const tracks = realTracks.length > 0 ? realTracks : allTracks;
    if (tracks.length === 0) return;
    const sel = el('rbxWebMusicSelect');
    const idx = tracks.findIndex((t) => t.filename === (sel?.value || currentWebTrack));
    const next = tracks[(idx + 1) % tracks.length];
    if (sel) sel.value = next.filename;
    selectWebMusicTrack(next.filename, autoPlay);
  }

  async function connectChat() {
    const target = el('rbxTikTokTarget')?.value.trim() || '';
    if (!target) {
      deps.notify('Escribe tu @usuario de TikTok primero.', true);
      return;
    }
    try {
      const data = await deps.apiJson('/api/roblox/connect', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ target })
      });
      const listener = data.status?.listeners?.find((entry) => entry.key === 'roblox');
      if (!data.ok || listener?.state !== 'connected') throw new Error('TikTok LIVE no confirmó la conexión del chat.');
      if (data.state) lastSnapshot = data.state;
      renderState();
      if (data.status) renderAlertsListenerBadge(data.status);
      deps.notify(`Conectado al chat TikTok de @${target} para Roblox.`);
    } catch (err) {
      deps.notify(err.message, true);
    }
  }

  async function disconnectChat() {
    try {
      const data = await deps.apiJson('/api/roblox/disconnect', { method: 'POST' });
      if (data.status) renderAlertsListenerBadge(data.status);
      deps.notify('Chat TikTok para Roblox desconectado.');
    } catch (err) {
      deps.notify(err.message, true);
    }
  }

  async function sendTest(type, extra = {}) {
    const tiktokUser = el('rbxTestTikTokUser')?.value.trim() || 'hadess888';
    const robloxUsername = el('rbxTestRobloxUser')?.value.trim() || 'Roblox';
    try {
      const data = await deps.apiJson('/api/roblox/test', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ type, tiktokUser, robloxUsername, ...extra })
      });
      if (data.state) lastSnapshot = data.state;
      renderState();
      if (data.event?.type === 'shield_block') {
        deps.notify(`🛡️ Escudo activo: @${data.event.currentKing} protegido (${data.event.remainingSec}s restantes).`);
      }
    } catch (err) {
      deps.notify(err.message, true);
    }
  }

  function bindEvents() {
    if (bound) return;
    bound = true;
    el('rbxGoLiveBtn')?.addEventListener('click', goLiveRoblox);
    el('rbxUseVpnSelect')?.addEventListener('change', () => renderRobloxLiveError(null));
    el('rbxLiveErrorBanner')?.addEventListener('click', (e) => {
      const btn = e.target.closest('button[data-rbx-err-act]');
      if (!btn) return;
      const act = btn.dataset.rbxErrAct;
      if (act === 'open-vpn') {
        window.Projecto9xHub?.openPlatform?.('system', 'vpn');
      } else if (act === 'force-direct' && el('rbxUseVpnSelect')) {
        el('rbxUseVpnSelect').value = 'false';
        renderRobloxLiveError(null);
        deps.notify?.('Roblox cambiado a Sin VPN (directo). Puedes pulsar Poner Roblox en Vivo.');
      }
    });
    el('rbxNativeGiftGoal')?.addEventListener('change', syncPlatformHints);
    el('rbxGoalTier3Select')?.addEventListener('change', () => {
      const isCorgi = el('rbxGoalTier3Select')?.value === 'corgi';
      const img = el('rbxGoalTier3Img');
      if (img) {
        img.src = isCorgi ? '/dance-gifts/gift_corgi.png' : '/dance-gifts/gift_hand_hearts.png';
        img.alt = isCorgi ? 'Corgi' : 'Hand Heart';
      }
      const inp = el('rbxGoalTarget_tier3');
      if (inp && (inp.value === '5' || inp.value === '3')) {
        inp.value = isCorgi ? '3' : '5';
      }
    });
    el('rbxStopLiveBtn')?.addEventListener('click', stopLiveRoblox);
    el('rbxConnectChatBtn')?.addEventListener('click', connectChat);
    el('rbxDisconnectChatBtn')?.addEventListener('click', disconnectChat);
    el('rbxSaveCfgBtn')?.addEventListener('click', saveConfig);
    el('rbxMusicStyleSelect')?.addEventListener('change', () => applyMusicStyle());
    el('rbxApplyStyleBtn')?.addEventListener('click', () => applyMusicStyle());
    document.querySelectorAll('[data-rbx-style]').forEach((btn) => {
      btn.addEventListener('click', () => {
        const st = btn.getAttribute('data-rbx-style');
        const sel = el('rbxMusicStyleSelect');
        if (sel && st) sel.value = st;
        applyMusicStyle();
      });
    });

    el('rbxAudioModeSelect')?.addEventListener('change', async (e) => {
      const mode = e.target.value;
      try {
        await patchRobloxConfig({ audioMode: mode }, mode === 'web_dj'
          ? 'Modo DJ Web: misma canción en navegador + TikTok (Roblox silenciado).'
          : mode === 'roblox_game'
            ? 'Modo Música Roblox: activada música interna del club en el juego.'
            : 'Modo Sin Música activado.');
      } catch (err) {
        deps.notify(err.message, true);
      }
    });

    el('rbxWebVolRange')?.addEventListener('input', (e) => {
      const pct = parsePct(e.target.value, 65);
      lastLocalVolAt = Date.now();
      applyWebVolumeUi(pct);
      clearTimeout(volSyncTimer);
      volSyncTimer = setTimeout(() => {
        patchRobloxConfig({ webMusicVolume: pct }).catch(() => {});
      }, 160);
    });
    el('rbxWebVolRange')?.addEventListener('change', async (e) => {
      clearTimeout(volSyncTimer);
      const pct = parsePct(e.target.value, 65);
      lastLocalVolAt = Date.now();
      applyWebVolumeUi(pct);
      try {
        await patchRobloxConfig({ webMusicVolume: pct });
      } catch (err) {
        deps.notify(`No se pudo aplicar volumen en vivo: ${err.message}`, true);
      }
    });
    el('rbxLiveQualitySelect')?.addEventListener('change', updateBatDownloadLink);

    el('rbxCameraPresetSelect')?.addEventListener('change', async (e) => {
      try {
        await patchRobloxConfig({ cameraPreset: e.target.value }, `Cámara cambiada en vivo: ${e.target.value}.`);
      } catch (err) {
        deps.notify(err.message, true);
      }
    });

    el('rbxCameraSpeedRange')?.addEventListener('input', (e) => {
      const spd = Math.max(0.4, Math.min(2.2, Number(e.target.value) || 1));
      const lbl = el('rbxCameraSpeedLabel');
      if (lbl) lbl.textContent = `${spd.toFixed(1)}x`;
    });
    el('rbxCameraSpeedRange')?.addEventListener('change', async (e) => {
      const spd = Math.max(0.4, Math.min(2.2, Number(e.target.value) || 1));
      try {
        await patchRobloxConfig({ cameraSpeed: Number(spd.toFixed(2)) }, `Velocidad de cámara: ${spd.toFixed(1)}x.`);
      } catch (err) {
        deps.notify(err.message, true);
      }
    });

    el('rbxCamFocusChk')?.addEventListener('change', async (e) => {
      try {
        await patchRobloxConfig({ cameraFocusEnabled: Boolean(e.target.checked) },
          e.target.checked ? 'Auto-enfoque al entrar activado.' : 'Auto-enfoque al entrar desactivado.');
      } catch (err) {
        deps.notify(err.message, true);
      }
    });
    el('rbxCamFocusSecInput')?.addEventListener('change', async (e) => {
      const sec = Math.max(2, Math.min(10, Math.round(Number(e.target.value) || 4)));
      try {
        await patchRobloxConfig({ cameraFocusSec: sec }, `Duración enfoque: ${sec}s.`);
      } catch (err) {
        deps.notify(err.message, true);
      }
    });

    document.querySelectorAll('[data-rbx-focus]').forEach((btn) => {
      btn.addEventListener('click', () => {
        const slot = btn.getAttribute('data-rbx-focus');
        if (slot) focusCameraSlot(slot);
      });
    });

    document.querySelectorAll('[data-rbx-stage]').forEach((btn) => {
      btn.addEventListener('click', async () => {
        const stageId = btn.getAttribute('data-rbx-stage') || 'next';
        try {
          const data = await deps.apiJson('/api/roblox/stage', {
            method: 'POST',
            headers: { 'Content-Type': 'application/json' },
            body: JSON.stringify({ stageId })
          });
          if (!data.ok || !data.event?.stageId) throw new Error('El Bridge no confirmó que el escenario quedara en cola.');
          if (data.state) lastSnapshot = data.state;
          renderState();
          deps.notify(`Escenario en cola del Bridge: ${data.event.stageId}.`);
        } catch (err) {
          deps.notify(err.message, true);
        }
      });
    });

    el('rbxStageRotateSecInput')?.addEventListener('change', async (e) => {
      const sec = Math.max(10, Math.min(180, Math.round(Number(e.target.value) || 30)));
      try {
        await patchRobloxConfig({ stageRotateSec: sec }, `Rotación de paisajes cada ${sec}s.`);
      } catch (err) {
        deps.notify(err.message, true);
      }
    });

    el('rbxChatTriggerModeSelect')?.addEventListener('change', async (e) => {
      try {
        await patchRobloxConfig({ chatTriggerMode: e.target.value },
          e.target.value === 'command_only' ? 'Filtro estricto: solo !roblox o @usuario.' : 'Filtro inteligente + API Roblox activado.');
      } catch (err) {
        deps.notify(err.message, true);
      }
    });
    el('rbxClearShieldBtn')?.addEventListener('click', clearCurrentShieldNow);

    el('rbxWebMusicSelect')?.addEventListener('change', (e) => {
      const audio = el('rbxWebAudioPlayer');
      const wasPlaying = audio ? !audio.paused : false;
      selectWebMusicTrack(e.target.value, wasPlaying);
    });
    el('rbxUploadMusicBtn')?.addEventListener('click', () => el('rbxMusicUploadInput')?.click());
    el('rbxMusicUploadInput')?.addEventListener('change', handleUploadMusic);
    el('rbxDeleteMusicBtn')?.addEventListener('click', handleDeleteMusic);

    el('rbxWebPlayBtn')?.addEventListener('click', () => {
      const audio = el('rbxWebAudioPlayer');
      const sel = el('rbxWebMusicSelect');
      if (!audio) return;
      if (!audio.src && sel?.value) {
        selectWebMusicTrack(sel.value, true);
        return;
      }
      if (audio.paused) {
        audio.play().catch((err) => deps.notify(`No se pudo reproducir: ${err.message}`, true));
      } else {
        audio.pause();
      }
    });
    el('rbxWebNextBtn')?.addEventListener('click', () => playNextWebTrack(true));
    el('rbxWebAudioPlayer')?.addEventListener('play', () => {
      if (suppressAudioEvents) return;
      patchRobloxConfig({ webMusicPaused: false }).catch(() => {});
    });
    el('rbxWebAudioPlayer')?.addEventListener('pause', () => {
      const audio = el('rbxWebAudioPlayer');
      if (suppressAudioEvents || audio?.ended) return;
      patchRobloxConfig({ webMusicPaused: true }).catch(() => {});
    });
    el('rbxWebAudioPlayer')?.addEventListener('ended', () => {
      const loopChk = el('rbxWebLoopChk');
      if (loopChk?.checked) playNextWebTrack(true);
    });

    el('rbxPlayRobloxSoundBtn')?.addEventListener('click', async () => {
      const soundId = el('rbxRobloxSoundIdInput')?.value.trim() || '';
      const vol = Number(el('rbxRobloxSoundVolInput')?.value);
      try {
        await patchRobloxConfig({
          audioMode: 'roblox_game',
          robloxSoundId: soundId,
          robloxSoundVolume: Number.isFinite(vol) ? vol : 65,
          robloxSoundPlaying: true
        }, soundId ? 'Audio enviado a Roblox.' : 'Activada música automática dentro de Roblox.');
      } catch (err) {
        deps.notify(err.message, true);
      }
    });

    el('rbxStopRobloxSoundBtn')?.addEventListener('click', async () => {
      try {
        await patchRobloxConfig({ audioMode: 'web_dj', robloxSoundPlaying: false }, 'Audio interno de Roblox silenciado.');
      } catch (err) {
        deps.notify(err.message, true);
      }
    });

    el('rbxRobloxSoundVolInput')?.addEventListener('change', async () => {
      const vol = Number(el('rbxRobloxSoundVolInput')?.value);
      if (!Number.isFinite(vol)) return;
      try {
        await patchRobloxConfig({ robloxSoundVolume: vol });
      } catch {}
    });

    el('rbxClearTokenBtn')?.addEventListener('click', async () => {
      try {
        await patchRobloxConfig({ streamlabsSocketToken: '' }, 'Token Streamlabs Socket eliminado.');
      } catch (err) {
        deps.notify(err.message, true);
      }
    });

    el('rbxTestChatBtn')?.addEventListener('click', () => sendTest('chat'));
    el('rbxTestPrioBtn')?.addEventListener('click', () => sendTest('gift', { giftName: '¡Bravo!', coins: 15, amountText: '15 coins' }));
    el('rbxTestMeteorBtn')?.addEventListener('click', () => sendTest('gift', { giftName: 'Doughnut', coins: 30, amountText: '30 coins' }));
    el('rbxTestFatalityBtn')?.addEventListener('click', () => sendTest('gift', { giftName: 'Hand Hearts', coins: 100, amountText: '100 coins' }));
    el('rbxTestStatueBtn')?.addEventListener('click', () => sendTest('gift', { giftName: 'Corgi', coins: 299, amountText: '299 coins' }));
    el('rbxTestResetBtn')?.addEventListener('click', () => sendTest('reset'));
    el('rbxLiveAccountSelect')?.addEventListener('change', () => {
      renderSimulcastBox();
      syncPlatformHints();
      renderIngestAndStreamBadges();
    });
  }

  window.Projecto9xRoblox = {
    init(injectedDeps) {
      deps = injectedDeps;
      bindEvents();
      updateBatDownloadLink();
      updateIngestHostDisplay();
      renderAccountSelect();
      renderMusicSelect();
      refreshMusicTracks();
      renderIngestAndStreamBadges();
      if (lastSnapshot) renderState();
      if (!shieldTickTimer) {
        shieldTickTimer = setInterval(() => {
          const until = Number(lastSnapshot?.mainDonor?.shieldUntil || lastSnapshot?.mainDonor?.priorityUntil || 0);
          if (until > 0) {
            renderMainDonorBox();
            const clearBtn = el('rbxClearShieldBtn');
            if (clearBtn) clearBtn.disabled = until <= Date.now();
          }
        }, 1000);
      }
    },
    refreshAccountsDropdown(platformHint) {
      renderAccountSelect(platformHint);
    },
    setBridgeKey(k) {
      bridgeKey = String(k || '');
      renderState();
    },
    applySnapshot(snap) {
      if (!snap) return;
      lastSnapshot = snap;
      if (document.activeElement !== el('rbxLiveAccountSelect')) {
        renderAccountSelect();
      }
      renderState();
    },
    applyIngestStatus(st) {
      if (!st) return;
      lastIngest = st;
      renderIngestAndStreamBadges();
    },
    applyStreams(streams) {
      lastStreams = Array.isArray(streams) ? streams : [];
      renderIngestAndStreamBadges();
    },
    applyAlertsStatus(status) {
      renderAlertsListenerBadge(status);
    }
  };
})();
