(function initProjecto9xProUI() {
  const DAY_NAMES = ['D', 'L', 'M', 'X', 'J', 'V', 'S'];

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

  function fmtTime(iso) {
    if (!iso) return '';
    const d = new Date(iso);
    if (Number.isNaN(d.getTime())) return '';
    return d.toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' });
  }

  function fmtDuration(sec) {
    const s = Math.max(0, Math.floor(Number(sec) || 0));
    const h = Math.floor(s / 3600);
    const m = Math.floor((s % 3600) / 60);
    if (h > 0) return `${h}h ${m}m`;
    return `${m}m ${s % 60}s`;
  }

  function uiIcon(id) {
    return `<svg class="ico" aria-hidden="true"><use href="#ico-${id}"/></svg>`;
  }

  let deps = {
    apiJson: null,
    notify: null,
    getAccounts: () => [],
    switchTab: null,
    onAccountsRefreshed: null
  };

  let state = {
    tts: null,
    analytics: null,
    schedules: [],
    cookieHealth: null,
    vpnWatchdog: null,
    growth: null
  };

  let activePlatform = 'home';

  function getPlatformFilter() {
    return ['tiktok', 'youtube', 'facebook'].includes(activePlatform) ? activePlatform : null;
  }

  function getFilteredSchedules() {
    const plat = getPlatformFilter();
    if (!plat) return state.schedules;
    const accMap = new Map((deps.getAccounts() || []).map((a) => [a.id, a]));
    return state.schedules.filter((s) => accMap.get(s.accountId)?.platform === plat);
  }

  function getPlatLabel(p) {
    if (p === 'tiktok') return 'TikTok';
    if (p === 'youtube') return 'YouTube Live';
    if (p === 'facebook') return 'Facebook';
    return 'tu plataforma';
  }

  // --- 1. Centro de Mando ---
  function renderCommandCenter() {
    // Ingresos Hoy
    const today = state.analytics?.today || { usd: 0, coins: 0, sessions: 0 };
    if (el('ccRevenueToday')) el('ccRevenueToday').textContent = `$${(Number(today.usd) || 0).toFixed(2)}`;
    if (el('ccCoinsToday')) el('ccCoinsToday').textContent = `${(today.coins || 0).toLocaleString()} monedas • ${today.sessions || 0} LIVEs`;

    // Piloto Growth
    const targets = Array.isArray(state.growth?.targets) ? state.growth.targets : [];
    const activeAp = targets.filter((t) => t.autopilot?.enabled);
    if (el('ccGrowthStatus')) {
      el('ccGrowthStatus').textContent = activeAp.length > 0 ? `${activeAp.length} activo(s)` : 'Pausado';
    }
    if (el('ccGrowthNext')) {
      const nextList = activeAp
        .map((t) => ({ handle: t.handle, ts: Date.parse(t.autopilot?.nextRunAt || 0) || 0, iso: t.autopilot?.nextRunAt }))
        .filter((x) => x.ts > 0)
        .sort((a, b) => a.ts - b.ts);
      if (nextList.length > 0) {
        el('ccGrowthNext').textContent = `@${nextList[0].handle} próx ${fmtTime(nextList[0].iso)}`;
      } else if (targets.length > 0) {
        const t0 = targets[0];
        el('ccGrowthNext').textContent = `@${t0.handle}: ${t0.currentFollowers}/${t0.goalFollowers}`;
      } else {
        el('ccGrowthNext').textContent = 'Sin campañas';
      }
    }

    // Voz TTS
    const ttsCfg = state.tts?.config || {};
    const ttsOk = Boolean(state.tts?.health?.ok);
    if (el('ccTtsStatus')) {
      el('ccTtsStatus').textContent = ttsCfg.enabled ? (ttsCfg.aiCoHostEnabled ? 'Activo + IA' : 'Activo') : 'Pausado';
    }
    if (el('ccTtsEngine')) {
      el('ccTtsEngine').textContent = ttsOk ? 'Voice :5002 OK' : 'Servidor :5002 offline';
    }

    // Agenda 24/7
    const enabledScheds = state.schedules.filter((s) => s.enabled);
    const liveScheds = enabledScheds.filter((s) => s.activeStreamId);
    const filteredEnabledCount = getFilteredSchedules().filter((s) => s.enabled).length;
    if (el('schedulesCount')) el('schedulesCount').textContent = String(filteredEnabledCount);
    if (el('ccSchedCount')) el('ccSchedCount').textContent = `${enabledScheds.length} horario(s)`;
    if (el('ccSchedActive')) {
      el('ccSchedActive').textContent = liveScheds.length > 0 ? `${liveScheds.length} en emisión ahora` : 'En espera';
    }

    // Salud Cookies
    const ch = state.cookieHealth;
    if (el('ccCookieHealth') && ch) {
      const bad = (ch.expired || 0) + (ch.missing || 0);
      if (bad > 0) {
        el('ccCookieHealth').textContent = `${bad} alerta(s)`;
        el('ccCookieSub').textContent = `${ch.expired || 0} vencidas • ${ch.missing || 0} sin cookies`;
      } else if ((ch.expiringSoon || 0) > 0) {
        el('ccCookieHealth').textContent = `${ch.expiringSoon} por vencer`;
        el('ccCookieSub').textContent = `${ch.ok}/${ch.total} saludables`;
      } else {
        el('ccCookieHealth').textContent = ch.total > 0 ? `${ch.ok}/${ch.total} OK` : 'Sin cuentas';
        el('ccCookieSub').textContent = 'Cookies vigentes';
      }
    }

    // VPN Watchdog
    const wd = state.vpnWatchdog;
    if (el('ccVpnWatchdog') && wd) {
      el('ccVpnWatchdog').textContent = wd.config?.enabled ? 'Auto-Failover ON' : 'Manual';
      el('ccVpnSub').textContent = wd.failoverCount > 0 ? `${wd.failoverCount} rotación(es)` : 'Sin caídas';
    }
  }

  // --- 2. Simulcast Multi-Destino ---
  function renderSimulcastCheckboxes(containerId, excludeAccountId = '', selectedIds = []) {
    const box = el(containerId);
    if (!box) return;
    const prefix = containerId === 'schedSimulcastBox' ? 'sim-sched' : 'sim-main';
    const allAccs = deps.getAccounts() || [];
    const accounts = allAccs.filter((a) => a.id && a.id !== excludeAccountId);
    const selSet = new Set(Array.isArray(selectedIds) ? selectedIds : []);
    if (!accounts.length) {
      box.innerHTML = '<span class="hint">Agrega más cuentas en "Mis Cuentas" para activar Simulcast.</span>';
      return;
    }
    box.innerHTML = accounts.map((acc) => {
      const accVpn = acc.useVpn ?? acc.use_vpn;
      const routeLbl = accVpn === true ? 'p9x-vpn' : (accVpn === false ? 'directo' : (acc.platform === 'tiktok' ? 'p9x-vpn' : 'directo'));
      return `
        <label class="checkbox-container simulcast-item">
          <input type="checkbox" class="${prefix}-cb" value="${esc(acc.id)}" ${selSet.has(acc.id) ? 'checked' : ''} />
          <span><strong>${esc(acc.name)}</strong> <small class="hint">(${esc(acc.platform)} · ${esc(routeLbl)})</small></span>
        </label>
      `;
    }).join('');
  }

  function renderSimulcastBoxes() {
    const allAccs = deps.getAccounts() || [];
    const mainExclude = el('accountSelect')?.value || '';
    const schedExclude = el('schedAccountSelect')?.value || '';

    const mainBox = el('simulcastAccountsBox');
    if (mainBox) {
      const prev = getSelectedSimulcastIds('sim-main');
      renderSimulcastCheckboxes('simulcastAccountsBox', mainExclude, prev);
    }

    const schedBox = el('schedSimulcastBox');
    if (schedBox) {
      const prev = getSelectedSimulcastIds('sim-sched');
      renderSimulcastCheckboxes('schedSimulcastBox', schedExclude, prev);
    }

    const schedAccSel = el('schedAccountSelect');
    const saveBtn = el('schedSaveBtn');
    const noAccBox = el('schedNoAccountNotice');
    if (schedAccSel) {
      const prevVal = schedAccSel.value;
      const plat = getPlatformFilter();
      const filteredAccs = plat ? allAccs.filter((a) => a.platform === plat) : allAccs;
      const platName = getPlatLabel(plat);

      if (!filteredAccs.length) {
        schedAccSel.innerHTML = `<option value="">Sin cuentas de ${esc(platName)} configuradas</option>`;
        if (saveBtn) saveBtn.disabled = true;
        if (noAccBox) {
          const targetPlat = plat || 'system';
          noAccBox.style.display = 'flex';
          noAccBox.innerHTML = `
            <span>Agrega una cuenta de <strong>${esc(platName)}</strong> antes de crear un horario 24/7 aquí.</span>
            <button type="button" class="btn btn-sm btn-primary" data-open-platform="${esc(targetPlat)}" data-open-tab="accounts">Conectar cuenta →</button>
          `;
        }
      } else {
        if (saveBtn) saveBtn.disabled = false;
        if (noAccBox) {
          noAccBox.style.display = 'none';
          noAccBox.innerHTML = '';
        }
        schedAccSel.innerHTML = filteredAccs
          .map((a) => `<option value="${esc(a.id)}">${esc(a.name)} (${esc(a.platform)})</option>`)
          .join('');
        if (prevVal && filteredAccs.some((a) => a.id === prevVal)) schedAccSel.value = prevVal;
      }
    }
  }

  function getSelectedSimulcastIds(prefix = 'sim-main') {
    return Array.from(document.querySelectorAll(`input.${prefix}-cb:checked`)).map((cb) => cb.value);
  }

  // --- 3. Voz TTS en Vivo + Co-Host IA ---
  function renderTtsPanel() {
    const t = state.tts;
    if (!t) return;
    const cfg = t.config || {};
    const h = t.health || {};

    const badge = el('ttsHealthBadge');
    if (badge) {
      badge.className = `tag ${h.ok ? 'tag-accent' : ''}`;
      badge.textContent = h.ok ? 'Qwen3-TTS 1.7B OK' : 'Voice Server :5002 Offline';
    }

    const voiceSel = el('ttsVoiceSelect');
    if (voiceSel && Array.isArray(t.voices) && t.voices.length > 0 && voiceSel.dataset.loaded !== '1') {
      const qwenOnly = t.voices.filter((v) => String(v.id || '').startsWith('qwen3:'));
      const listToShow = qwenOnly.length ? qwenOnly : t.voices;
      voiceSel.innerHTML = listToShow.map((v) => {
        const cleanName = String(v.name || v.id).replace(/^[^\w\sÁÉÍÓÚÑáéíóúñ]+/u, '').replace(/Pastor(a)?\s+/gi, '').trim();
        return `<option value="${esc(v.id)}">${esc(cleanName || v.id)}</option>`;
      }).join('');
      voiceSel.dataset.loaded = '1';
    }
    if (voiceSel && cfg.voice && document.activeElement !== voiceSel) {
      if (Array.from(voiceSel.options).some((o) => o.value === cfg.voice)) {
        voiceSel.value = cfg.voice;
      }
    }

    if (el('ttsEnabled')) el('ttsEnabled').checked = Boolean(cfg.enabled);
    if (el('ttsAiCoHost')) el('ttsAiCoHost').checked = Boolean(cfg.aiCoHostEnabled);
    if (el('ttsRateSelect') && cfg.rate) el('ttsRateSelect').value = cfg.rate;
    if (el('ttsVolumePct')) {
      el('ttsVolumePct').value = String(cfg.volumePct ?? 90);
      if (el('ttsVolVal')) el('ttsVolVal').textContent = String(cfg.volumePct ?? 90);
    }
    if (el('ttsDuckPct')) {
      el('ttsDuckPct').value = String(cfg.duckMusicPct ?? 35);
      if (el('ttsDuckVal')) el('ttsDuckVal').textContent = String(cfg.duckMusicPct ?? 35);
    }
    if (el('ttsSpeakGifts')) el('ttsSpeakGifts').checked = cfg.speakGifts !== false;
    if (el('ttsSpeakFollows')) el('ttsSpeakFollows').checked = cfg.speakFollows !== false;
    if (el('ttsSpeakAllChat')) el('ttsSpeakAllChat').checked = Boolean(cfg.speakAllChat);
    if (el('ttsMinCoins') && document.activeElement !== el('ttsMinCoins')) el('ttsMinCoins').value = String(cfg.minGiftCoins || 1);
    if (el('ttsChatCmd') && document.activeElement !== el('ttsChatCmd')) el('ttsChatCmd').value = cfg.speakChatCommand ?? '!di';
    if (el('ttsAiPersona') && document.activeElement !== el('ttsAiPersona')) el('ttsAiPersona').value = cfg.aiPersona || '';
    if (el('ttsGiftTpl') && document.activeElement !== el('ttsGiftTpl')) el('ttsGiftTpl').value = cfg.giftTemplate || '';
    if (el('ttsFollowTpl') && document.activeElement !== el('ttsFollowTpl')) el('ttsFollowTpl').value = cfg.followTemplate || '';
    if (el('ttsCooldownSec') && document.activeElement !== el('ttsCooldownSec')) el('ttsCooldownSec').value = String(cfg.cooldownSec || 5);
    if (el('ttsBlockedWords') && document.activeElement !== el('ttsBlockedWords')) {
      el('ttsBlockedWords').value = Array.isArray(cfg.blockedWords)
        ? cfg.blockedWords.join(', ')
        : String(cfg.blockedWords || '');
    }

    const feed = el('ttsRecentFeed');
    if (feed) {
      const list = Array.isArray(t.recentSpeaks) ? t.recentSpeaks : [];
      if (!list.length) {
        feed.innerHTML = '<div class="hint" style="padding:8px;">Sin frases habladas todavía. Prueba escribiendo arriba y pulsando "Hablar".</div>';
      } else {
        feed.innerHTML = list.map((r) => `
          <div class="growth-activity-item ${r.type === 'error' ? 'lvl-error' : 'lvl-info'}">
            <span class="growth-activity-time">${esc(fmtTime(r.ts))}</span>
            <div class="growth-activity-msg">
              <strong>[${esc(r.type)}] ${esc(r.user || '')}</strong>${r.aiUsed ? ' <span class="tag">IA</span>' : ''}: ${esc(r.text || '')}
              ${r.audioUrl ? ` <a href="${esc(r.audioUrl)}" target="_blank" rel="noopener" class="hint" style="text-decoration:underline;">Escuchar</a>` : ''}
            </div>
          </div>
        `).join('');
      }
    }
  }

  async function saveTtsConfig() {
    const payload = {
      enabled: Boolean(el('ttsEnabled')?.checked),
      aiCoHostEnabled: Boolean(el('ttsAiCoHost')?.checked),
      voice: el('ttsVoiceSelect')?.value || 'qwen3:ryan',
      rate: el('ttsRateSelect')?.value || '+4%',
      volumePct: Number(el('ttsVolumePct')?.value) || 90,
      duckMusicPct: Number(el('ttsDuckPct')?.value ?? 35),
      speakGifts: Boolean(el('ttsSpeakGifts')?.checked),
      speakFollows: Boolean(el('ttsSpeakFollows')?.checked),
      speakAllChat: Boolean(el('ttsSpeakAllChat')?.checked),
      minGiftCoins: Number(el('ttsMinCoins')?.value) || 1,
      speakChatCommand: el('ttsChatCmd')?.value?.trim() || '',
      aiPersona: el('ttsAiPersona')?.value?.trim() || '',
      giftTemplate: el('ttsGiftTpl')?.value?.trim() || '',
      followTemplate: el('ttsFollowTpl')?.value?.trim() || '',
      cooldownSec: Number(el('ttsCooldownSec')?.value) || 5,
      blockedWords: el('ttsBlockedWords')?.value || ''
    };
    try {
      const res = await deps.apiJson('/api/tts/config', {
        method: 'PATCH',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify(payload)
      });
      state.tts = res;
      renderTtsPanel();
      renderCommandCenter();
      deps.notify?.(`Configuración de Voz TTS guardada (${payload.enabled ? 'ACTIVA' : 'Pausada'}).`);
    } catch (err) {
      deps.notify?.(err.message, true);
    }
  }

  function syncTtsLiveAvailability() {
    const streams = typeof deps.getStreams === 'function' ? deps.getStreams() : [];
    const activeCount = Array.isArray(streams)
      ? streams.filter((s) => ['checking', 'starting', 'running', 'reconnecting'].includes(s.status)).length
      : 0;
    const liveBtn = el('ttsSpeakNowBtn');
    const hint = el('ttsLiveStateHint');
    if (liveBtn) {
      liveBtn.disabled = activeCount === 0;
      liveBtn.title = activeCount > 0
        ? `Inyectar voz en ${activeCount} directo(s) activo(s)`
        : 'Desactivado: no hay un directo activo ahora';
    }
    if (hint) {
      hint.textContent = activeCount > 0
        ? `Directo activo detectado (${activeCount}): "Hablar en el directo" enviará la voz al stream en vivo.`
        : 'Hablar en el directo está desactivado porque no hay una emisión activa. Usa "Reproducir prueba" para escuchar la voz aquí.';
    }
    return activeCount;
  }

  async function speakManualNow({ previewOnly = false } = {}) {
    const text = el('ttsManualInput')?.value?.trim() || '';
    if (!text) {
      deps.notify?.('Escribe un texto primero para probar la voz.', true);
      return;
    }
    if (!previewOnly && syncTtsLiveAvailability() === 0) {
      deps.notify?.('No hay ningún directo activo ahora. Usa "Reproducir prueba" para escuchar la voz en local.', true);
      return;
    }
    const btn = el(previewOnly ? 'ttsPreviewLocalBtn' : 'ttsSpeakNowBtn');
    if (btn) btn.disabled = true;
    try {
      const res = await deps.apiJson('/api/tts/speak', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({
          text,
          voice: el('ttsVoiceSelect')?.value || '',
          useAi: Boolean(el('ttsManualAi')?.checked),
          streamId: previewOnly ? 'preview' : 'all'
        })
      });
      state.tts = res;
      renderTtsPanel();
      if (el('ttsManualInput')) el('ttsManualInput').value = '';
      if (res.spoken?.audioUrl) {
        try {
          const a = new Audio(res.spoken.audioUrl);
          a.volume = 0.85;
          a.play().catch(() => {});
        } catch {}
      }
      deps.notify?.(previewOnly
        ? `Prueba reproducida (${res.spoken?.engine || 'TTS'}, ${res.spoken?.duration || '?'}s).`
        : `Voz enviada al directo activo (${res.spoken?.engine || 'TTS'}, ${res.spoken?.duration || '?'}s).`);
    } catch (err) {
      deps.notify?.(err.message, true);
    } finally {
      if (btn) btn.disabled = false;
      syncTtsLiveAvailability();
    }
  }

  // --- 4. Analítica Histórica LIVE ---
  function renderAnalytics() {
    const an = state.analytics;
    if (!an) return;
    const setKpi = (usdId, metaId, b, extra) => {
      if (el(usdId)) el(usdId).textContent = `$${(Number(b?.usd) || 0).toFixed(2)}`;
      if (el(metaId)) el(metaId).textContent = extra || `${(b?.coins || 0).toLocaleString()} monedas • ${b?.hours || 0}h`;
    };
    setKpi('anTodayUsd', 'anTodayMeta', an.today);
    setKpi('an7dUsd', 'an7dMeta', an.last7d);
    setKpi('an30dUsd', 'an30dMeta', an.last30d);
    setKpi('anAllUsd', 'anAllMeta', an.allTime, `${an.allTime?.sessions || 0} sesiones • ${(an.allTime?.follows || 0).toLocaleString()} follows`);

    // 14-day Interactive Chart.js v4 Bar Chart (with SVG fallback)
    const chartBox = el('anDailyChart');
    if (chartBox) {
      const series = Array.isArray(an.dailySeries) ? an.dailySeries : [];
      if (window.Chart) {
        let canvas = chartBox.querySelector('canvas');
        if (!canvas) {
          chartBox.innerHTML = '<div style="position:relative;height:180px;width:100%;"><canvas id="anDailyCanvas"></canvas></div>';
          canvas = chartBox.querySelector('canvas');
        }
        const labels = series.map((d) => (d.date || '').slice(5));
        const coinsData = series.map((d) => Number(d.coins) || 0);
        const usdData = series.map((d) => Number(d.usd) || 0);

        if (chartBox._chartInstance) {
          chartBox._chartInstance.data.labels = labels;
          chartBox._chartInstance.data.datasets[0].data = coinsData;
          chartBox._chartInstance.update('none');
        } else {
          chartBox._chartInstance = new window.Chart(canvas.getContext('2d'), {
            type: 'bar',
            data: {
              labels,
              datasets: [{
                label: 'Monedas',
                data: coinsData,
                backgroundColor: coinsData.map((v) => v > 0 ? 'rgba(34, 197, 94, 0.82)' : 'rgba(148, 163, 184, 0.18)'),
                borderColor: '#22c55e',
                borderWidth: 1,
                borderRadius: 5
              }]
            },
            options: {
              responsive: true,
              maintainAspectRatio: false,
              plugins: {
                legend: { display: false },
                tooltip: {
                  backgroundColor: '#0f172a',
                  borderColor: 'rgba(148,163,184,0.3)',
                  borderWidth: 1,
                  callbacks: {
                    label: (ctx) => {
                      const idx = ctx.dataIndex;
                      const u = usdData[idx] || 0;
                      const sess = series[idx]?.sessions || 0;
                      return ` ${ctx.parsed.y.toLocaleString()} monedas ($${u.toFixed(2)}) · ${sess} LIVEs`;
                    }
                  }
                }
              },
              scales: {
                x: {
                  ticks: { color: '#94a3b8', font: { family: '"JetBrains Mono", monospace', size: 10 } },
                  grid: { display: false }
                },
                y: {
                  beginAtZero: true,
                  ticks: { color: '#94a3b8', precision: 0 },
                  grid: { color: 'rgba(148, 163, 184, 0.1)' }
                }
              }
            }
          });
        }
      } else {
        const maxCoins = Math.max(10, ...series.map((d) => Number(d.coins) || 0));
        const w = 520;
        const h = 110;
        const barW = Math.floor((w - 20) / Math.max(1, series.length)) - 6;
        const bars = series.map((d, idx) => {
          const val = Number(d.coins) || 0;
          const bh = Math.max(3, Math.round((val / maxCoins) * (h - 28)));
          const x = 10 + idx * (barW + 6);
          const y = h - 18 - bh;
          const lbl = (d.date || '').slice(5);
          return `
            <g>
              <title>${esc(d.date)}: ${val} monedas ($${(d.usd || 0).toFixed(2)}) • ${d.sessions || 0} LIVEs</title>
              <rect x="${x}" y="${y}" width="${barW}" height="${bh}" rx="3" fill="${val > 0 ? '#22c55e' : 'rgba(148,163,184,0.22)'}" />
              <text x="${x + barW / 2}" y="${h - 4}" text-anchor="middle" fill="#94a3b8" font-size="8.5" font-family="monospace">${esc(lbl)}</text>
            </g>
          `;
        }).join('');
        chartBox.innerHTML = `<svg viewBox="0 0 ${w} ${h}" class="an-chart-svg" role="img" aria-label="Monedas por día">${bars}</svg>`;
      }
    }

    const hof = el('anHallOfFame');
    if (hof) {
      const list = Array.isArray(an.hallOfFame) ? an.hallOfFame : [];
      hof.innerHTML = list.length
        ? list.map((g, i) => `
            <div class="growth-activity-item lvl-success">
              <span class="growth-activity-time">#${i + 1}</span>
              <div class="growth-activity-msg"><strong>${esc(g.user)}</strong> — ${(g.coins || 0).toLocaleString()} monedas ($${(g.usd || 0).toFixed(2)})</div>
            </div>`).join('')
        : '<div class="hint" style="padding:8px;">Sin gifters registrados todavía.</div>';
    }

    const byAcc = el('anByAccount');
    if (byAcc) {
      const list = Array.isArray(an.byAccount) ? an.byAccount : [];
      byAcc.innerHTML = list.length
        ? list.map((a) => `
            <div class="growth-activity-item lvl-info">
              <span class="growth-activity-time">${esc(a.platform)}</span>
              <div class="growth-activity-msg"><strong>${esc(a.accountName)}</strong> — $${(a.usd || 0).toFixed(2)} (${(a.coins || 0).toLocaleString()} mon. • ${a.sessions} LIVEs • ${a.hours}h)</div>
            </div>`).join('')
        : '<div class="hint" style="padding:8px;">Sin sesiones por cuenta todavía.</div>';
    }

    const sessBox = el('anSessionsList');
    if (sessBox) {
      const list = Array.isArray(an.recentSessions) ? an.recentSessions : [];
      sessBox.innerHTML = list.length
        ? list.map((s) => {
            const dt = s.startedAt ? new Date(s.startedAt).toLocaleString([], { month: '2-digit', day: '2-digit', hour: '2-digit', minute: '2-digit' }) : '';
            return `
              <div class="growth-activity-item ${s.active ? 'lvl-success' : 'lvl-info'}">
                <span class="growth-activity-time">${esc(dt)}</span>
                <div class="growth-activity-msg">
                  <strong>${esc(s.accountName)}</strong> (${esc(s.mode)}) ${s.active ? '<span class="tag tag-accent">EN VIVO</span>' : ''}
                  ${s.simulcastCount > 0 ? `<span class="tag">+${s.simulcastCount} Simulcast</span>` : ''}
                  <div class="hint" style="margin-top:2px;">
                    Duración: <b>${fmtDuration(s.durationSec)}</b> • <b>${(s.totalCoins || 0).toLocaleString()}</b> mon. ($${(s.estimatedUsd || 0).toFixed(2)}) • Pico: <b>${s.peakViewers || 0}</b> viewers • +<b>${s.totalFollows || 0}</b> follows
                  </div>
                </div>
              </div>
            `;
          }).join('')
        : '<div class="hint" style="padding:10px;">Cuando inicies tu próximo LIVE, aquí quedará el historial automático de duración, viewers, monedas e ingresos.</div>';
    }
  }

  // --- 5. Programador de Directos 24/7 ---
  function renderSchedules() {
    const box = el('liveSchedulesList');
    const plat = getPlatformFilter();
    const list = getFilteredSchedules();
    if (el('schedulesCount')) {
      el('schedulesCount').textContent = String(list.filter((s) => s.enabled).length);
    }
    if (!box) return;
    if (!list.length) {
      const platTxt = plat ? ` para ${esc(getPlatLabel(plat))}` : '';
      box.innerHTML = `<div class="empty-state" style="padding:16px;"><p>Sin horarios programados${platTxt}.</p><small>Crea un horario arriba para encender y apagar tus directos automáticamente todos los días.</small></div>`;
      return;
    }
    const accMap = new Map((deps.getAccounts() || []).map((a) => [a.id, a]));
    box.innerHTML = list.map((s) => {
      const acc = accMap.get(s.accountId);
      const daysTxt = (s.daysOfWeek || []).map((d) => DAY_NAMES[d] || '').join(' ');
      const schedVpn = s.useVpn ?? s.use_vpn;
      const effRoute = schedVpn === true
        ? 'p9x-vpn'
        : (schedVpn === false
          ? 'direct'
          : ((acc?.useVpn ?? acc?.use_vpn) === true
            ? 'p9x-vpn'
            : ((acc?.useVpn ?? acc?.use_vpn) === false
              ? 'direct'
              : (acc?.platform === 'tiktok' ? 'p9x-vpn' : 'direct'))));
      const routePill = `<span class="route-pill ${effRoute === 'p9x-vpn' ? 'route-pill-vpn' : 'route-pill-direct'}">${effRoute === 'p9x-vpn' ? 'VPN (p9x-vpn)' : 'Directo'}</span>`;
      const statusBadge = s.activeStreamId
        ? `<span class="badge badge-running"><span class="dot"></span>En Vivo (${esc(s.activeStreamId)})</span>`
        : s.enabled
          ? '<span class="badge badge-starting">Programado</span>'
          : '<span class="badge badge-checking">Pausado</span>';
      return `
        <div class="growth-target-card" data-sched-id="${esc(s.id)}">
          <div class="growth-target-head">
            <div>
              <strong>${esc(s.name)}</strong> ${routePill}
              <div class="growth-target-meta">
                <span>Cuenta: <b>${esc(acc?.name || s.accountId)}</b></span>
                <span>• Modo: <b>${esc(s.mode)}</b></span>
                <span>• <b>${esc(s.startTime)} → ${esc(s.endTime)}</b> (${esc(daysTxt)})</span>
                ${s.extraAccountIds?.length ? `<span>• +${s.extraAccountIds.length} Simulcast</span>` : ''}
              </div>
            </div>
            <div>${statusBadge}</div>
          </div>
          ${s.lastError ? `<div class="growth-ap-error">${esc(s.lastError)}</div>` : ''}
          <div class="growth-target-actions">
            <button type="button" class="btn btn-sm ${s.enabled ? 'btn-neutral-sm' : 'btn-primary'} sc-btn" data-act="toggle" data-id="${esc(s.id)}">
              ${uiIcon(s.enabled ? 'pause' : 'play')} ${s.enabled ? 'Pausar' : 'Activar'}
            </button>
            <button type="button" class="btn btn-sm btn-neutral-sm sc-btn" data-act="edit" data-id="${esc(s.id)}">${uiIcon('edit')} Editar</button>
            <button type="button" class="btn btn-sm btn-danger-sm sc-btn" data-act="delete" data-id="${esc(s.id)}">${uiIcon('trash')}</button>
          </div>
        </div>
      `;
    }).join('');
  }

  function resetScheduleForm() {
    if (el('schedEditId')) el('schedEditId').value = '';
    if (el('schedName')) el('schedName').value = '';
    if (el('schedSourceUrl')) el('schedSourceUrl').value = '';
    if (el('schedTitle')) el('schedTitle').value = '';
    if (el('schedStartTime')) el('schedStartTime').value = '18:00';
    if (el('schedEndTime')) el('schedEndTime').value = '23:00';
    if (el('schedUseVpn')) el('schedUseVpn').value = '';
    renderSimulcastCheckboxes('schedSimulcastBox', el('schedAccountSelect')?.value || '', []);
    if (el('schedCancelBtn')) el('schedCancelBtn').style.display = 'none';
    if (el('schedSaveBtn')) el('schedSaveBtn').innerHTML = `${uiIcon('calendar')} Guardar Horario`;
  }

  async function saveSchedule() {
    const button = el('schedSaveBtn');
    if (button?.disabled) return;
    const editId = el('schedEditId')?.value?.trim() || '';
    const days = Array.from(document.querySelectorAll('#schedDaysRow input:checked')).map((i) => Number(i.value));
    const rawSchedVpn = el('schedUseVpn')?.value || '';
    const schedUseVpn = rawSchedVpn === 'true' ? true : (rawSchedVpn === 'false' ? false : null);
    const payload = {
      name: el('schedName')?.value?.trim() || 'Directo Programado',
      accountId: el('schedAccountSelect')?.value || '',
      extraAccountIds: getSelectedSimulcastIds('sim-sched'),
      mode: el('schedMode')?.value || 'dance_party',
      quality: el('schedQuality')?.value || '1080p30',
      sourceUrl: el('schedSourceUrl')?.value?.trim() || '',
      tiktokTitle: el('schedTitle')?.value?.trim() || 'En Vivo 24/7 | Projecto 9x',
      danceStyle: el('schedDanceStyle')?.value || 'arena_royale',
      startTime: el('schedStartTime')?.value || '18:00',
      endTime: el('schedEndTime')?.value || '23:00',
      useVpn: schedUseVpn,
      daysOfWeek: days.length ? days : [0, 1, 2, 3, 4, 5, 6]
    };
    if (document.documentElement.dataset.backend === 'rust' && payload.mode === 'roblox_live') {
      deps.notify?.('El planificador Rust no puede iniciar una captura de PC. Abre Roblox para emitir la señal recibida.', true);
      return;
    }
    if (button) {
      button.disabled = true;
      button.setAttribute('aria-busy', 'true');
    }
    try {
      const url = editId ? `/api/schedules/${encodeURIComponent(editId)}` : '/api/schedules';
      const res = await deps.apiJson(url, {
        method: editId ? 'PATCH' : 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify(payload)
      });
      state.schedules = res.schedules || [];
      renderSchedules();
      renderCommandCenter();
      resetScheduleForm();
      deps.notify?.(`Horario "${payload.name}" ${editId ? 'actualizado' : 'guardado'}.`);
    } catch (err) {
      deps.notify?.(err.message, true);
    } finally {
      if (button) {
        button.disabled = false;
        button.removeAttribute('aria-busy');
      }
    }
  }

  // --- 6. VPN Auto-Failover Watchdog ---
  function renderVpnWatchdog() {
    const wd = state.vpnWatchdog;
    if (!wd) return;
    const cfg = wd.config || {};
    if (el('vpnWdBadge')) {
      el('vpnWdBadge').className = `tag ${cfg.enabled ? 'tag-accent' : ''}`;
      el('vpnWdBadge').textContent = cfg.enabled ? 'Watchdog ACTIVO' : 'Desactivado';
    }
    if (el('vpnWdEnabled')) el('vpnWdEnabled').checked = Boolean(cfg.enabled);
    if (el('vpnWdInterval') && document.activeElement !== el('vpnWdInterval')) el('vpnWdInterval').value = String(cfg.checkIntervalSec || 45);
    if (el('vpnWdThreshold') && document.activeElement !== el('vpnWdThreshold')) el('vpnWdThreshold').value = String(cfg.failThreshold || 2);

    const evBox = el('vpnWdEvents');
    if (evBox) {
      const list = Array.isArray(wd.events) ? wd.events : [];
      evBox.innerHTML = list.length
        ? list.map((e) => `
            <div class="growth-activity-item lvl-${esc(e.level || 'info')}">
              <span class="growth-activity-time">${esc(fmtTime(e.ts))}</span>
              <div class="growth-activity-msg">${esc(e.message)}</div>
            </div>`).join('')
        : '<div class="hint" style="padding:8px;">Sin eventos de failover recientes.</div>';
    }
  }

  // --- 7. Salud de Cookies + Backup/Restore ---
  function renderCookieHealthBanner() {
    const box = el('accountsCookieHealthBanner');
    if (!box) return;
    if (activePlatform === 'youtube' || activePlatform === 'facebook') {
      box.style.display = 'none';
      return;
    }
    const ch = state.cookieHealth;
    if (!ch) return;
    if (ch.total === 0) {
      box.style.display = 'none';
      return;
    }
    box.style.display = 'block';
    const hasErr = (ch.expired || 0) + (ch.missing || 0) > 0;
    const hasWarn = (ch.expiringSoon || 0) > 0;
    box.className = `cookies-detect-box ${hasErr ? 'detect-err' : (hasWarn ? '' : 'detect-ok')}`;
    if (!hasErr && !hasWarn) {
      box.innerHTML = `<div class="cookie-detect-title">Salud de Cookies: ${ch.ok}/${ch.total} cuentas TikTok saludables y vigentes.</div>`;
    } else {
      const details = (ch.issues || []).map((i) => `${esc(i.name)}: ${esc(i.message)}`).join(' • ');
      box.innerHTML = `<div class="cookie-detect-title">Atención en Cookies (${ch.ok}/${ch.total} OK): ${details}</div>`;
    }
  }

  function bindOnce() {
    el('commandCenterStrip')?.addEventListener('click', (e) => {
      const card = e.target.closest('[data-jump-tab]');
      if (!card) return;
      deps.switchTab?.(card.dataset.jumpTab);
    });

    // TTS
    el('ttsVolumePct')?.addEventListener('input', (e) => {
      if (el('ttsVolVal')) el('ttsVolVal').textContent = e.target.value;
    });
    el('ttsDuckPct')?.addEventListener('input', (e) => {
      if (el('ttsDuckVal')) el('ttsDuckVal').textContent = e.target.value;
    });
    el('ttsSaveConfigBtn')?.addEventListener('click', saveTtsConfig);
    el('ttsPreviewLocalBtn')?.addEventListener('click', () => speakManualNow({ previewOnly: true }));
    el('ttsSpeakNowBtn')?.addEventListener('click', () => speakManualNow({ previewOnly: false }));
    syncTtsLiveAvailability();

    // Timezone label in schedule form
    const tzHint = el('schedTimezoneHint');
    if (tzHint) {
      try {
        const tz = Intl.DateTimeFormat().resolvedOptions().timeZone || 'America/Santo_Domingo';
        tzHint.textContent = `Zona horaria local: ${tz}`;
      } catch {}
    }

    // Analytics / Schedule mode tabs
    const anTabs = el('anModeTabs');
    if (anTabs) {
      const applyAnView = (view) => {
        anTabs.querySelectorAll('[data-an-view]').forEach((b) => {
          const act = b.dataset.anView === view;
          b.classList.toggle('active', act);
          b.setAttribute('aria-selected', act ? 'true' : 'false');
        });
        const grid = el('analyticsDashboardGrid');
        const resultsCol = el('analyticsCoinsCol');
        const schedCol = grid?.children?.[1];
        if (resultsCol) resultsCol.style.display = (view === 'results' || view === 'both') ? '' : 'none';
        if (schedCol) schedCol.style.display = (view === 'schedule' || view === 'both') ? '' : 'none';
        if (grid) grid.classList.toggle('single-col-grid', view !== 'both');
      };
      anTabs.addEventListener('click', (e) => {
        const btn = e.target.closest('[data-an-view]');
        if (btn) applyAnView(btn.dataset.anView);
      });
    }
    el('ttsManualInput')?.addEventListener('keydown', (e) => {
      if (e.key === 'Enter') { e.preventDefault(); speakManualNow(); }
    });

    // Analytics
    el('analyticsClearBtn')?.addEventListener('click', async () => {
      if (!confirm('¿Limpiar el historial de sesiones LIVE pasadas? (Las sesiones activas se conservan)')) return;
      try {
        const res = await deps.apiJson('/api/analytics/live', { method: 'DELETE' });
        state.analytics = res.analytics;
        renderAnalytics();
        renderCommandCenter();
        deps.notify?.('Historial de sesiones LIVE limpiado.');
      } catch (err) {
        deps.notify?.(err.message, true);
      }
    });

    // Schedules
    el('schedAccountSelect')?.addEventListener('change', (e) => {
      const prev = getSelectedSimulcastIds('sim-sched');
      renderSimulcastCheckboxes('schedSimulcastBox', e.target.value || '', prev);
    });
    el('schedMode')?.addEventListener('change', (e) => {
      const needsUrl = !['dance_party', 'roblox_live'].includes(e.target.value);
      if (el('schedSourceUrlGroup')) el('schedSourceUrlGroup').style.display = needsUrl ? 'block' : 'none';
    });
    el('schedSaveBtn')?.addEventListener('click', saveSchedule);
    el('schedCancelBtn')?.addEventListener('click', resetScheduleForm);
    el('schedTickBtn')?.addEventListener('click', async () => {
      try {
        const res = await deps.apiJson('/api/schedules/tick', { method: 'POST' });
        state.schedules = res.schedules || [];
        renderSchedules();
        renderCommandCenter();
        const started = res.startedStreamIds?.length || 0;
        deps.notify?.(started ? `Directos iniciados por el planificador: ${started}.` : 'Horarios evaluados. No se iniciaron directos.');
      } catch (err) {
        deps.notify?.(err.message, true);
      }
    });
    el('liveSchedulesList')?.addEventListener('click', async (e) => {
      const btn = e.target.closest('.sc-btn');
      if (!btn) return;
      const id = btn.dataset.id;
      const act = btn.dataset.act;
      const sched = state.schedules.find((s) => s.id === id);
      if (!sched) return;
      if (act === 'edit') {
        if (el('schedEditId')) el('schedEditId').value = sched.id;
        if (el('schedName')) el('schedName').value = sched.name || '';
        if (el('schedAccountSelect')) el('schedAccountSelect').value = sched.accountId || '';
        if (el('schedMode')) {
          el('schedMode').value = sched.mode || 'dance_party';
          el('schedMode').dispatchEvent(new Event('change'));
        }
        if (el('schedQuality')) el('schedQuality').value = sched.quality || '1080p30';
        if (el('schedSourceUrl')) el('schedSourceUrl').value = sched.sourceUrl || '';
        if (el('schedTitle')) el('schedTitle').value = sched.tiktokTitle || '';
        if (el('schedDanceStyle')) el('schedDanceStyle').value = sched.danceStyle || 'faction_war';
        if (el('schedStartTime')) el('schedStartTime').value = sched.startTime || '18:00';
        if (el('schedEndTime')) el('schedEndTime').value = sched.endTime || '23:00';
        if (el('schedUseVpn')) {
          const uv = sched.useVpn ?? sched.use_vpn;
          el('schedUseVpn').value = uv === true ? 'true' : (uv === false ? 'false' : '');
        }
        renderSimulcastCheckboxes('schedSimulcastBox', sched.accountId || '', Array.isArray(sched.extraAccountIds) ? sched.extraAccountIds : []);
        const dSet = new Set((sched.daysOfWeek || [0, 1, 2, 3, 4, 5, 6]).map(Number));
        document.querySelectorAll('#schedDaysRow input[type="checkbox"]').forEach((cb) => { cb.checked = dSet.has(Number(cb.value)); });
        if (el('schedCancelBtn')) el('schedCancelBtn').style.display = 'inline-flex';
        if (el('schedSaveBtn')) el('schedSaveBtn').innerHTML = `${uiIcon('save')} Actualizar Horario`;
        return;
      }
      try {
        btn.disabled = true;
        if (act === 'toggle') {
          const res = await deps.apiJson(`/api/schedules/${encodeURIComponent(id)}`, {
            method: 'PATCH',
            headers: { 'Content-Type': 'application/json' },
            body: JSON.stringify({ enabled: !sched.enabled })
          });
          state.schedules = res.schedules || [];
          renderSchedules();
          renderCommandCenter();
        } else if (act === 'delete') {
          if (!confirm(`¿Eliminar horario "${sched.name}"?`)) { btn.disabled = false; return; }
          const res = await deps.apiJson(`/api/schedules/${encodeURIComponent(id)}`, { method: 'DELETE' });
          state.schedules = res.schedules || [];
          renderSchedules();
          renderCommandCenter();
        }
      } catch (err) {
        deps.notify?.(err.message, true);
      } finally {
        btn.disabled = false;
      }
    });

    // VPN Watchdog
    el('vpnWdSaveBtn')?.addEventListener('click', async () => {
      try {
        const res = await deps.apiJson('/api/vpn/watchdog', {
          method: 'PATCH',
          headers: { 'Content-Type': 'application/json' },
          body: JSON.stringify({
            enabled: Boolean(el('vpnWdEnabled')?.checked),
            checkIntervalSec: Number(el('vpnWdInterval')?.value) || 45,
            failThreshold: Number(el('vpnWdThreshold')?.value) || 2
          })
        });
        state.vpnWatchdog = res.watchdog;
        renderVpnWatchdog();
        renderCommandCenter();
        const wdEnabled = res.config?.enabled ?? res.watchdog?.config?.enabled;
        deps.notify?.(`VPN Auto-Failover ${wdEnabled ? 'ACTIVADO' : 'desactivado'}.`);
      } catch (err) {
        deps.notify?.(err.message, true);
      }
    });
    el('vpnWdRotateNowBtn')?.addEventListener('click', async () => {
      const btn = el('vpnWdRotateNowBtn');
      if (!btn || btn.disabled) return;
      btn.disabled = true;
      try {
        deps.notify?.('Rotando túnel ProtonVPN al siguiente perfil disponible...');
        const res = await deps.apiJson('/api/vpn/failover', { method: 'POST' });
        state.vpnWatchdog = res.watchdog;
        renderVpnWatchdog();
        renderCommandCenter();
        deps.notify?.(res.profileName ? `VPN rotado a: ${res.profileName}` : 'Túnel VPN reiniciado.');
      } catch (err) {
        deps.notify?.(err.message, true);
      } finally {
        if (btn) btn.disabled = false;
      }
    });

    // Accounts verify all + Backup/Restore
    el('accountsVerifyAllBtn')?.addEventListener('click', async () => {
      const btn = el('accountsVerifyAllBtn');
      if (btn) btn.disabled = true;
      try {
        deps.notify?.('Verificando todas las cuentas TikTok vía VPN...');
        const res = await deps.apiJson('/api/accounts/verify-all', { method: 'POST' });
        state.cookieHealth = res.cookieHealth;
        renderCookieHealthBanner();
        renderCommandCenter();
        deps.onAccountsRefreshed?.(res.accounts);
        const okCount = (res.results || []).filter((r) => r.valid).length;
        deps.notify?.(`Verificación completa: ${okCount}/${(res.results || []).length} cuentas válidas.`);
      } catch (err) {
        deps.notify?.(err.message, true);
      } finally {
        if (btn) btn.disabled = false;
      }
    });

    el('configExportBtn')?.addEventListener('click', () => {
      window.location.href = '/api/config/export';
    });

    el('configImportInput')?.addEventListener('change', (e) => {
      const file = e.target.files?.[0];
      if (!file) return;
      const reader = new FileReader();
      reader.onload = async () => {
        try {
          const parsed = JSON.parse(String(reader.result || '{}'));
          if (!confirm(`¿Restaurar configuración desde "${file.name}"? Sobrescribirá campañas, horarios, TTS y presets.`)) return;
          const res = await deps.apiJson('/api/config/import', {
            method: 'POST',
            headers: { 'Content-Type': 'application/json' },
            body: JSON.stringify(parsed)
          });
          if (res.liveSchedules) state.schedules = res.liveSchedules;
          if (res.tts) state.tts = res.tts;
          if (res.vpnWatchdog) state.vpnWatchdog = res.vpnWatchdog;
          if (res.growth) {
            state.growth = res.growth;
            window.Projecto9xGrowth?.applySnapshot?.(res.growth);
          }
          renderTtsPanel();
          renderSchedules();
          renderVpnWatchdog();
          renderCommandCenter();
          deps.notify?.(`Backup restaurado (${(res.restored || []).join(', ')}).`);
        } catch (err) {
          deps.notify?.(`Error restaurando backup: ${err.message}`, true);
        } finally {
          e.target.value = '';
        }
      };
      reader.readAsText(file);
    });
  }

  let bound = false;
  window.Projecto9xPro = {
    init(configDeps) {
      deps = { ...deps, ...configDeps };
      if (!bound) {
        bound = true;
        bindOnce();
      }
      renderSimulcastBoxes();
    },
    applyBootstrap(data) {
      if (!data) return;
      if (data.tts) state.tts = data.tts;
      if (data.analytics) state.analytics = data.analytics;
      if (Array.isArray(data.liveSchedules)) state.schedules = data.liveSchedules;
      if (data.cookieHealth) state.cookieHealth = data.cookieHealth;
      if (data.vpnWatchdog) state.vpnWatchdog = data.vpnWatchdog;
      if (data.growth) state.growth = data.growth;
      renderSimulcastBoxes();
      renderTtsPanel();
      renderAnalytics();
      renderSchedules();
      renderVpnWatchdog();
      renderCookieHealthBanner();
      renderCommandCenter();
    },
    applyAnalytics(summary) {
      state.analytics = summary;
      renderAnalytics();
      renderCommandCenter();
    },
    applySchedules(list) {
      state.schedules = Array.isArray(list) ? list : [];
      renderSchedules();
      renderCommandCenter();
    },
    applyTtsState(snap) {
      state.tts = snap;
      renderTtsPanel();
      syncTtsLiveAvailability();
      renderCommandCenter();
    },
    syncTtsLiveAvailability,
    applyTtsSpeak(rec) {
      if (!state.tts) state.tts = { config: {}, health: {}, voices: [], recentSpeaks: [] };
      const prev = Array.isArray(state.tts.recentSpeaks) ? state.tts.recentSpeaks : [];
      state.tts.recentSpeaks = [rec, ...prev.filter((r) => r.id !== rec.id)].slice(0, 15);
      renderTtsPanel();
    },
    applyVpnWatchdog(wd) {
      state.vpnWatchdog = wd;
      renderVpnWatchdog();
      renderCommandCenter();
    },
    updateGrowthSummary(g) {
      state.growth = g;
      renderCommandCenter();
    },
    refreshAccountsDropdown() {
      renderSimulcastBoxes();
    },
    setActivePlatform(plat) {
      activePlatform = String(plat || 'home');
      renderSimulcastBoxes();
      renderSchedules();
      renderCookieHealthBanner();
      renderCommandCenter();
    },
    getSelectedSimulcastIds() {
      return getSelectedSimulcastIds('sim-main');
    },
    setSelectedSimulcastIds(ids = []) {
      const mainExclude = el('accountSelect')?.value || '';
      renderSimulcastCheckboxes('simulcastAccountsBox', mainExclude, ids);
    }
  };
})();
