(function initProjecto9xHubUI() {
  const esc = (v) => String(v ?? '')
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;')
    .replace(/"/g, '&quot;')
    .replace(/'/g, '&#39;');

  const PLATFORMS = {
    tiktok: {
      id: 'tiktok',
      name: 'TikTok',
      subtitle: 'Inicia y detén directos, configura Roblox y gestiona tus cuentas TikTok.',
      accent: '#ff2d55',
      defaultTab: 'platform-home',
      tabs: [
        'platform-home',
        'growth-autopilot', 'warmup', 'growth-series', 'growth-clips',
        'streams', 'war3d', 'roblox', 'monitors', 'discover',
        'alerts-core', 'alerts-rules', 'alerts-tts',
        'accounts', 'analytics', 'vpn'
      ],
      labels: {
        'platform-home': 'Resumen TikTok',
        'growth-autopilot': 'Campaña de contenido con meta de seguidores',
        warmup: 'Preparación de cuentas (Warmup)',
        'growth-series': 'Convertir videos largos en clips',
        'growth-clips': 'Recortar video vertical',
        war3d: 'Dance Party',
        streams: 'Directos',
        roblox: 'Roblox Dance Live',
        monitors: 'Retransmitir 24/7',
        discover: 'Buscar Directos',
        'alerts-core': 'Alertas y OBS',
        'alerts-rules': 'GIFs y Reglas',
        'alerts-tts': 'Voz interactiva para directos',
        analytics: 'Programar directos y resultados',
        accounts: 'Cuentas TikTok',
        vpn: 'VPN (Solo TikTok)'
      }
    },
    youtube: {
      id: 'youtube',
      name: 'YouTube',
      subtitle: 'Inicia directos, consulta clips y gestiona tus canales de YouTube Shorts.',
      accent: '#ff0033',
      defaultTab: 'platform-home',
      tabs: ['platform-home', 'kids-shorts', 'growth-clips', 'streams', 'roblox', 'monitors', 'discover', 'accounts', 'analytics'],
      labels: {
        'platform-home': 'Resumen YouTube',
        'kids-shorts': 'YouTube Shorts',
        'growth-clips': 'Recortar video vertical',
        streams: 'YouTube Live',
        roblox: 'Roblox Dance Live',
        monitors: 'Retransmitir 24/7',
        discover: 'Buscar en YouTube',
        analytics: 'Programar directos y resultados',
        accounts: 'Cuentas YouTube'
      }
    },
    facebook: {
      id: 'facebook',
      name: 'Facebook',
      subtitle: 'Inicia directos con una clave RTMP y consulta las campañas guardadas.',
      accent: '#1877f2',
      defaultTab: 'platform-home',
      tabs: ['platform-home', 'facebook-reels', 'growth-clips', 'streams', 'monitors', 'accounts', 'analytics'],
      labels: {
        'platform-home': 'Resumen Facebook',
        'facebook-reels': 'Campañas de Reels',
        'growth-clips': 'Recortar video vertical',
        streams: 'Facebook Live',
        monitors: 'Retransmitir 24/7',
        analytics: 'Programar directos y resultados',
        accounts: 'Cuentas Facebook'
      }
    },
    system: {
      id: 'system',
      name: 'Ajustes',
      subtitle: 'Todas tus cuentas, ganancias históricas, horarios 24/7 y VPN del servidor.',
      accent: '#22c55e',
      defaultTab: 'accounts',
      tabs: ['accounts', 'streams', 'warmup', 'analytics', 'vpn'],
      labels: {
        accounts: 'Todas mis cuentas',
        streams: 'Todos los directos',
        warmup: 'Preparación de cuentas (Warmup)',
        analytics: 'Programar directos y resultados',
        vpn: 'VPN (Solo TikTok)'
      }
    },
    voice: {
      id: 'voice',
      name: 'Crear audio con IA',
      subtitle: 'Genera audio local con voces predefinidas o clona una voz autorizada desde una muestra corta.',
      accent: '#38bdf8',
      defaultTab: 'voice-studio',
      tabs: ['voice-studio'],
      labels: {
        'voice-studio': 'Crear audio con IA'
      }
    }
  };

  const TOOL_GUIDES = {
    streams: ['radio', 'Directos', 'Elige la cuenta, la fuente y el encuadre. Iniciar prepara la salida. El estado En vivo confirma que FFmpeg ya envía video.'],
    war3d: ['video', 'Dance Party', 'Elige uno de los siete estilos y abre la vista previa. La pista solo se emite al iniciar el directo.'],
    roblox: ['video', 'Captura de Roblox', 'Ejecuta el capturador en el PC y confirma que llega señal. El botón de emisión envía esa captura a la cuenta seleccionada.'],
    monitors: ['activity', 'Monitores 24/7', 'Cada monitor revisa un origen y puede activar su retransmisión. Pausarlo suspende las próximas comprobaciones.'],
    discover: ['compass', 'Descubrimiento', 'Busca una fuente en vivo para cargarla en Directos o añádela al Radar para seguir su estado.'],
    'growth-autopilot': ['trending', 'Campaña de contenido con meta de seguidores', 'Define la cuenta, el objetivo y la frecuencia. Usa "Simular sin publicar" para generar material de prueba sin publicarlo.'],
    'growth-series': ['video', 'Convertir videos largos en clips', 'Importa un video largo, revisa sus partes y genera una vista previa antes de activar una campaña.'],
    'growth-clips': ['video', 'Recortar video vertical', 'Busca un origen, crea una vista previa vertical y exporta el clip listo para publicar.'],
    'kids-shorts': ['video', 'YouTube Shorts', 'Gestiona canales, crea Shorts con IA, revisa el Radar y programa la agenda. Verifica los resultados en Videos.'],
    'facebook-reels': ['video', 'Facebook Reels', 'Vincula una página y prepara una campaña. Puedes guardar un borrador antes de activar la programación o publicación.'],
    'alerts-core': ['bell', 'Alertas y OBS', 'Conecta el chat del directo y copia el enlace para OBS. Las pruebas muestran exactamente el evento y mensaje usado.'],
    'alerts-rules': ['bell', 'GIFs y reglas', 'Gestiona tu biblioteca de GIFs y define las reglas del chat por separado.'],
    'alerts-tts': ['mic', 'Voz interactiva para directos', 'Configura cuándo lee mensajes el co-host. Usa "Reproducir prueba" para probar en local o "Hablar en el directo" con una emisión activa.'],
    accounts: ['users', 'Cuentas de emisión', 'Añade una cuenta con el método de acceso de su plataforma. Verificar consulta la sesión o la conexión configurada.'],
    warmup: ['activity', 'Preparación de cuentas (Warmup)', 'Define el horario y elige conexión directa o p9x-vpn. Consulta la ruta efectiva, pausas programadas y el resultado de la última ejecución.'],
    analytics: ['activity', 'Programar directos y resultados', 'Separa la programación de horarios automáticos de la consulta de resultados y sesiones LIVE.'],
    vpn: ['shield', 'VPN (Solo TikTok)', 'Red aislada exclusiva para TikTok. YouTube y Facebook operan en conexión directa sin pasar por el túnel.'],
    'voice-studio': ['mic', 'Crear audio con IA', 'Genera un audio de muestra o crea un perfil de voz autorizado desde una grabación.']
  };

  let deps = {
    switchTabRaw: null,
    getState: () => ({}),
    onPlatformChanged: null
  };

  let hubState = {
    view: 'home',       // 'home' | 'platform'
    platform: 'home',   // 'home' | 'tiktok' | 'youtube' | 'facebook' | 'system'
    tab: 'platform-home',
    kidsShorts: null,
    facebook: null,
    growth: null,
    warmup: null,
    analytics: null,
    vpn: null
  };

  let overviewChart = null;
  let bound = false;

  const el = (id) => document.getElementById(id);

  function fmtCompact(n) {
    const v = Number(n) || 0;
    if (v >= 1_000_000) return `${(v / 1_000_000).toFixed(1)}M`;
    if (v >= 1_000) return `${(v / 1_000).toFixed(1)}K`;
    return String(v);
  }

  function hydrateIcons() {
    if (window.lucide && typeof window.lucide.createIcons === 'function') {
      try {
        window.lucide.createIcons();
      } catch {}
    }
  }

  function applyTheme(theme) {
    const normalized = theme === 'light' ? 'light' : 'dark';
    document.documentElement.dataset.theme = normalized;
    const btn = el('themeToggleBtn');
    if (btn) {
      btn.textContent = normalized === 'light' ? 'Tema: Claro' : 'Tema: Oscuro';
      btn.setAttribute('aria-pressed', normalized === 'light' ? 'true' : 'false');
    }
    try {
      window.localStorage?.setItem('p9x_theme', normalized);
    } catch {}
    if (overviewChart) {
      overviewChart.destroy();
      overviewChart = null;
      if (hubState.view === 'home' && el('hubChartDrawer')?.open) {
        renderOverviewChart();
      }
    }
    try {
      window.dispatchEvent(new CustomEvent('p9x:themechange', { detail: { theme: normalized } }));
    } catch {}
  }

  function initThemeToggle() {
    let saved = 'dark';
    try {
      const stored = window.localStorage?.getItem('p9x_theme');
      if (stored === 'light' || stored === 'dark') saved = stored;
    } catch {}
    applyTheme(saved);
    const btn = el('themeToggleBtn');
    if (btn && !btn.dataset.themeBound) {
      btn.dataset.themeBound = '1';
      btn.addEventListener('click', () => {
        const next = document.documentElement.dataset.theme === 'light' ? 'dark' : 'light';
        applyTheme(next);
        window.Projecto9xMotion?.pulseElement?.(btn);
      });
    }
  }

  function animateEntrance(selector, container = null) {
    const motion = window.Projecto9xMotion;
    if (!motion) return;
    if (container) {
      motion.animateViewTransition(container, selector);
    } else {
      motion.animateCards(selector, 'view');
    }
  }

  function updateHash(platform, tab, push = true) {
    const nextHash = platform === 'home'
      ? '#home'
      : (tab && tab !== 'platform-home' ? `#${platform}/${tab}` : `#${platform}`);
    if (window.location.hash === nextHash) return;
    try {
      if (push) {
        window.history.pushState({ platform, tab }, '', nextHash);
      } else {
        window.history.replaceState({ platform, tab }, '', nextHash);
      }
    } catch {
      window.location.hash = nextHash;
    }
  }

  function parseHashRoute() {
    const raw = String(window.location.hash || '').replace(/^#\/?/, '').trim();
    if (!raw || raw === 'home') return { platform: 'home', tab: null };
    const [plat, tab] = raw.split('/');
    if (PLATFORMS[plat]) {
      return { platform: plat, tab: tab || PLATFORMS[plat].defaultTab };
    }
    return { platform: 'home', tab: null };
  }

  function applySidebarFilter(platformId) {
    const cfg = PLATFORMS[platformId];
    const allowed = cfg ? new Set(cfg.tabs) : null;
    const nav = document.querySelector('.nav-tabs');
    if (!nav) return;

    nav.querySelectorAll('.tab-btn[data-tab]').forEach((btn) => {
      const key = btn.dataset.tab;
      const show = !allowed || allowed.has(key);
      btn.style.display = show ? '' : 'none';
      const lbl = btn.querySelector('.tab-label');
      if (lbl && cfg?.labels?.[key]) {
        lbl.textContent = cfg.labels[key];
      }
    });

    nav.querySelectorAll('.nav-group').forEach((grp) => {
      const visibleCount = Array.from(grp.querySelectorAll('.tab-btn')).filter((b) => b.style.display !== 'none').length;
      grp.style.display = visibleCount > 0 ? '' : 'none';
    });
  }

  function applySubtab(scopeId, subtabKey, { persist = true } = {}) {
    const scope = el(scopeId);
    if (!scope) return;
    const key = String(subtabKey || 'all');
    const bar = scope.querySelector(`.subtab-bar[data-subtab-scope="${scopeId}"]`);
    if (bar) {
      bar.querySelectorAll('.subtab-btn[data-subtab]').forEach((btn) => {
        const active = btn.dataset.subtab === key;
        btn.classList.toggle('active', active);
        btn.setAttribute('aria-selected', active ? 'true' : 'false');
      });
    }
    const panels = scope.querySelectorAll('[data-subtab-panel]');
    panels.forEach((panel) => {
      const show = key === 'all' || panel.dataset.subtabPanel === key;
      panel.style.display = show ? '' : 'none';
    });
    const grid = scope.querySelector('.dashboard-grid');
    if (grid) {
      const cols = Array.from(grid.children).filter((c) => c.classList?.contains('streams-column'));
      let visibleCols = 0;
      cols.forEach((col) => {
        const colPanels = col.querySelectorAll('[data-subtab-panel]');
        if (colPanels.length === 0) {
          visibleCols += col.style.display !== 'none' ? 1 : 0;
          return;
        }
        const hasVisible = Array.from(colPanels).some((p) => p.style.display !== 'none');
        col.style.display = hasVisible ? '' : 'none';
        if (hasVisible) visibleCols += 1;
      });
      grid.classList.toggle('single-col-grid', visibleCols <= 1);
    }
    if (persist) {
      try { sessionStorage.setItem(`p9x_subtab_${scopeId}`, key); } catch {}
      window.Projecto9xMotion?.animateSubpanel?.(scope, '[data-subtab-panel]');
    }
  }

  function initSubtabBars() {
    document.querySelectorAll('.subtab-bar[data-subtab-scope]').forEach((bar) => {
      const scopeId = bar.dataset.subtabScope;
      bar.querySelectorAll('.subtab-btn[data-subtab]').forEach((btn) => {
        btn.addEventListener('click', () => applySubtab(scopeId, btn.dataset.subtab));
      });
      const defaultKey = bar.querySelector('.subtab-btn.active')?.dataset.subtab || 'all';
      const saved = sessionStorage.getItem(`p9x_subtab_${scopeId}`) || defaultKey;
      applySubtab(scopeId, saved, { persist: false });
    });
  }

  function setMobileSidebar(open, { restoreFocus = false } = {}) {
    const shell = el('studioShell');
    const btn = el('mobileSidebarBtn');
    if (!shell) return;
    shell.classList.toggle('sidebar-open', Boolean(open));
    if (btn) btn.setAttribute('aria-expanded', open ? 'true' : 'false');
    if (open) el('mobileSidebarCloseBtn')?.focus();
    else if (restoreFocus) btn?.focus();
  }

  function buildPlatformMenuData(platformId) {
    const st = deps.getState?.() || {};
    const accounts = Array.isArray(st.accounts) ? st.accounts : [];
    const accById = new Map(accounts.map((a) => [a.id, a]));
    const streams = Array.isArray(st.streams) ? st.streams : [];
    const activeStreams = streams.filter((s) =>
      ['checking', 'starting', 'running', 'reconnecting'].includes(s.status) &&
      (accById.get(s.config?.accountId)?.platform || s.account?.platform) === platformId
    );
    const monitors = Array.isArray(st.monitors) ? st.monitors : [];
    const enabledMonitors = monitors.filter((m) =>
      m.enabled && accById.get(m.accountId)?.platform === platformId
    ).length;
    const growthTargets = Array.isArray(hubState.growth?.targets) ? hubState.growth.targets : [];
    const growthClips = Array.isArray(hubState.growth?.clips) ? hubState.growth.clips : [];

    if (platformId === 'tiktok') {
      const ttAccs = accounts.filter((a) => a.platform === 'tiktok');
      const liveAccs = ttAccs.filter((a) => a.verified && !/Sin permiso/i.test(String(a.statusText || '')));
      const activeAp = growthTargets.filter((t) => t.autopilot?.enabled).length;
      const primary = growthTargets[0] || null;
      const vpnUp = Boolean(hubState.vpn?.tunUp);

      const formatTargetGoalProgress = (target) => {
        if (!target) return null;
        const rawCur = target.currentFollowers ?? target.followers;
        const rawGoal = target.goalFollowers ?? target.followersGoal ?? target.goal;
        const curNum = Number(rawCur);
        const goalNum = Number(rawGoal);
        const hasGoal = Number.isFinite(goalNum) && goalNum > 0;
        const curSafe = Number.isFinite(curNum) && curNum >= 0 ? curNum : 0;
        if (!hasGoal) return 'Meta no configurada';
        return `${curSafe.toLocaleString()}/${goalNum.toLocaleString()} seguidores`;
      };

      const nextSteps = [];
      if (ttAccs.length === 0) {
        nextSteps.push({
          done: false,
          title: 'Paso 1: Agrega tu primera cuenta de TikTok',
          desc: 'Pega tus cookies de TikTok o conecta Streamlabs para habilitar subidas y directos.',
          btnLabel: 'Ir a Cuentas',
          tab: 'accounts'
        });
      } else {
        nextSteps.push({
          done: true,
          title: `${ttAccs.length} cuenta(s) TikTok guardadas (${liveAccs.length} con LIVE activo)`,
          desc: ttAccs.map((a) => `@${a.username || a.name}`).join(', '),
          btnLabel: 'Ver Cuentas',
          tab: 'accounts'
        });
      }
      if (activeAp === 0) {
        nextSteps.push({
          done: false,
          title: 'Configura tu campaña de contenido con meta de seguidores',
          desc: 'Define tema, meta de seguidores y frecuencia o usa "Simular sin publicar" antes de activarla.',
          btnLabel: 'Abrir Campañas',
          tab: 'growth'
        });
      } else {
        const goalTxt = formatTargetGoalProgress(primary);
        nextSteps.push({
          done: true,
          title: `Campaña de contenido activa (${activeAp} campaña)`,
          desc: primary
            ? (goalTxt === 'Meta no configurada'
              ? `@${primary.handle || primary.name || 'cuenta'}: Meta no configurada`
              : `Meta @${primary.handle || primary.name || 'cuenta'}: ${goalTxt}`)
            : 'Subiendo videos programados',
          btnLabel: 'Ver Progreso',
          tab: 'growth'
        });
      }
      if (!vpnUp) {
        nextSteps.push({
          done: false,
          title: 'Revisa tu VPN antes de transmitir o subir a TikTok',
          desc: 'El tráfico TikTok pasa aislado por ProtonVPN para proteger tu IP.',
          btnLabel: 'Abrir VPN',
          tab: 'vpn'
        });
      }

      const wuAccsLocal = Array.isArray(hubState.warmup?.accounts) ? hubState.warmup.accounts : [];
      const wuCooldownLocal = wuAccsLocal.filter((a) => Boolean(a.inCooldown)).length;
      const wuReadyLocal = wuAccsLocal.filter((a) => a.enabled !== false && !a.inCooldown).length;
      const wuSummaryBadge = hubState.warmup?.activeSession
        ? `En curso @${hubState.warmup.activeSession.handle}`
        : (!wuAccsLocal.length
          ? 'No configurado'
          : (hubState.warmup?.enabled === false
            ? 'En pausa'
            : (wuCooldownLocal > 0
              ? `${wuReadyLocal} listas · ${wuCooldownLocal} pausa prog.`
              : `${wuReadyLocal} listas`)));

      const sections = [
        {
          title: 'Contenido y Videos Automáticos',
          items: [
            {
              tab: 'growth-autopilot',
              icon: 'trending-up',
              title: 'Campaña de contenido con meta de seguidores',
              desc: 'Configura campañas automáticas, frecuencia diaria, meta real de seguidores o simula sin publicar.',
              badge: activeAp > 0 ? `${activeAp} activa(s)` : (growthTargets.length > 0 ? 'En pausa' : 'No configurado'),
              badgeClass: activeAp > 0 ? 'is-ok' : ''
            },
            {
              tab: 'warmup',
              icon: 'activity',
              title: 'Preparación de cuentas (Warmup)',
              desc: 'Prepara cuentas nuevas y reactiva cuentas con baja visibilidad mediante navegación orgánica programada.',
              badge: wuSummaryBadge,
              badgeClass: hubState.warmup?.activeSession
                ? 'is-live'
                : (wuCooldownLocal > 0 ? 'is-warn' : (wuAccsLocal.length > 0 && hubState.warmup?.enabled ? 'is-ok' : ''))
            },
            {
              tab: 'growth-series',
              icon: 'clapperboard',
              title: 'Convertir videos largos en clips',
              desc: 'Divide videos largos o episodios en clips verticales con estilo opcional de suspenso y subtítulos.',
              badge: 'Clips largos',
              badgeClass: ''
            },
            {
              tab: 'growth-clips',
              icon: 'scissors',
              title: 'Recortar video vertical',
              desc: 'Busca videos, crea una vista previa vertical y exporta clips 9:16 listos para publicar.',
              badge: `${growthClips.length} clips`,
              badgeClass: ''
            }
          ]
        },
        {
          title: 'Directos en Vivo (LIVE)',
          items: [
            {
              tab: 'war3d',
              icon: 'swords',
              title: 'Dance Party (GPU)',
              desc: 'Elige entre 7 escenas interactivas (Guerra de Bases, Batalla Campal, Fortaleza, Beyblade, Pista VIP, Goku y VTuber IA) con vista previa 3D.',
              badge: '7 escenas interactivas',
              badgeClass: 'is-ok'
            },
            {
              tab: 'streams',
              icon: 'radio',
              title: 'Configurar un Directo TikTok',
              desc: 'Retransmite otro directo en vertical o abre una Pista 3D interactiva.',
              badge: activeStreams.length > 0 ? `${activeStreams.length} en vivo` : (liveAccs.length > 0 ? 'Listo' : 'No configurado'),
              badgeClass: activeStreams.length > 0 ? 'is-live' : (liveAccs.length > 0 ? 'is-ok' : '')
            },
            {
              tab: 'roblox',
              icon: 'sparkles',
              title: 'Roblox Dance Live',
              desc: 'Captura tu juego Roblox desde la PC; chat y regalos hacen bailar al Rey en tarima.',
              badge: 'TikTok LIVE',
              badgeClass: ''
            },
            {
              tab: 'monitors',
              icon: 'activity',
              title: 'Retransmitir Canales 24/7',
              desc: 'Vigila canales externos y abre tu TikTok LIVE solo cuando empiecen a transmitir.',
              badge: `${enabledMonitors} regla(s)`,
              badgeClass: ''
            },
            {
              tab: 'discover',
              icon: 'compass',
              title: 'Buscar Directos para Retransmitir',
              desc: 'Explora directos en vivo en YouTube para cargarlos en Directos de TikTok.',
              badge: 'Explorador',
              badgeClass: ''
            },
            {
              tab: 'alerts-core',
              icon: 'bell',
              title: 'Alertas de Chat y OBS',
              desc: 'Conecta el chat en vivo, configura el overlay OBS y prueba alertas.',
              badge: 'Overlay',
              badgeClass: ''
            },
            {
              tab: 'alerts-tts',
              icon: 'mic',
              title: 'Co-Host y Voz en Vivo',
              desc: 'Responde al chat y regalos con voz IA automática durante tus transmisiones.',
              badge: 'Audio LIVE',
              badgeClass: ''
            }
          ]
        },
        {
          title: 'Cuentas, Ganancias y Protección',
          items: [
            {
              tab: 'accounts',
              icon: 'users',
              title: 'Mis Cuentas de TikTok',
              desc: 'Agrega nuevas cuentas, renueva cookies o revisa permisos de TikTok LIVE.',
              badge: `${ttAccs.length} cuenta(s)`,
              badgeClass: ''
            },
            {
              tab: 'analytics',
              icon: 'bar-chart-3',
              title: 'Ganancias y Horarios 24/7',
              desc: 'Consulta monedas ganadas por LIVE y programa encendidos automáticos.',
              badge: `$${(Number(hubState.analytics?.today?.usd) || 0).toFixed(2)} hoy`,
              badgeClass: ''
            },
            {
              tab: 'vpn',
              icon: 'shield-check',
              title: 'Conexión VPN (TikTok)',
              desc: 'Enciende, cambia de país o revisa la IP del túnel privado de TikTok.',
              badge: vpnUp ? 'Conectada' : 'Revisar',
              badgeClass: vpnUp ? 'is-ok' : 'is-warn'
            }
          ]
        }
      ];
      return { nextSteps, sections };
    }

    if (platformId === 'youtube') {
      const ks = hubState.kidsShorts || {};
      const ksEnabled = Boolean(ks.settings?.enabled);
      const ksTotal = Number(ks.totalProduced ?? ks.videos?.length ?? 0);
      const ksToday = Number(ks.producedToday ?? 0);
      const ksVideos = Array.isArray(ks.videos) ? ks.videos.length : 0;
      const ksPending = Number(ks.pendingUploadCount ?? 0);
      const ksChannels = Array.isArray(ks.channels) ? ks.channels : [];
      const ytAccs = accounts.filter((a) => a.platform === 'youtube');
      const ytProjected = ytAccs.filter((a) => a.source === 'kids_shorts_oauth' || a.readOnly === true);
      const ytRtmpAccs = ytAccs.filter((a) => a.source !== 'kids_shorts_oauth' && a.readOnly !== true);
      const chPool = ksChannels.length ? ksChannels : ytProjected;
      const ksOAuthOk = chPool.filter((c) => c.canUpload || ((c.connected || c.verified) && !c.oauthExpired)).length;
      const ksExpired = Number(ks.oauthExpiredCount ?? chPool.filter((c) => c.oauthExpired && !c.hasZendriverCookies).length);
      const ksQuota = Number(ks.quotaBlockedCount ?? chPool.filter((c) => c.quotaBlocked).length);
      const ksNextSlot = ks.nextSlotInfo || null;
      const ksChTotal = chPool.length || 3;

      const statusBits = [
        `${ksVideos} video(s) en disco (${ksToday} hoy${ksPending > 0 ? `, ${ksPending} pend.` : ''})`,
        `${ksOAuthOk}/${ksChTotal} canales listos`
      ];
      if (ksExpired > 0) statusBits.push(`${ksExpired} OAuth expirado(s)`);
      if (ksQuota > 0) statusBits.push(`${ksQuota} con cuota pausada`);
      if (ksNextSlot) statusBits.push(`próx. ${ksNextSlot.effectiveTime || ksNextSlot.time} (${String(ksNextSlot.account || '').toUpperCase()})`);

      const nextSteps = [
        {
          done: ksEnabled && ksExpired === 0,
          title: ksExpired > 0
            ? `${ksExpired} canal(es) YouTube Shorts con OAuth expirado`
            : (ksEnabled
              ? `YouTube Shorts activo (${(ks.settings?.schedule || []).filter((s) => s.enabled !== false).length} horarios diarios)`
              : 'YouTube Shorts está pausado'),
          desc: statusBits.join(' · '),
          btnLabel: ksExpired > 0 ? 'Conectar canal para Shorts' : 'Abrir Kids Shorts',
          tab: 'kids-shorts',
          ksSubview: ksExpired > 0 ? 'channels' : null
        },
        {
          done: ytRtmpAccs.length > 0,
          title: ytRtmpAccs.length > 0
            ? `${ytRtmpAccs.length} canal(es) de YouTube Live (RTMP) configurados`
            : 'Opcional: agrega una clave de YouTube Live para hacer directos',
          desc: ytRtmpAccs.length > 0
            ? `Ya puedes transmitir YouTube Live 24/7 o Roblox Dance Live (${ytProjected.length} canal(es) Shorts OAuth visibles en Cuentas).`
            : 'Solo necesitas la clave RTMP de YouTube Studio si quieres emitir directos en vivo o Roblox Dance Live.',
          btnLabel: ytAccs.length > 0 ? 'Ver Cuentas' : 'Agregar Canal YT',
          tab: 'accounts'
        }
      ];

      const sections = [
        {
          title: 'Videos Automáticos (YouTube Shorts)',
          items: [
            {
              tab: 'kids-shorts',
              icon: 'clapperboard',
              title: 'YouTube Shorts',
              desc: 'Genera Shorts gaming, revisa logs en vivo, ajusta horarios con jitter o gestiona OAuth2/Zendriver.',
              badge: ks.isProducing
                ? 'Creando...'
                : (ksExpired > 0 ? `${ksExpired} OAuth exp.` : `${ksTotal} creados`),
              badgeClass: ksExpired > 0 ? 'is-warn' : (ksEnabled ? 'is-ok' : '')
            },
            {
              tab: 'growth',
              icon: 'scissors',
              title: 'Recortar Videos en Vertical 9:16',
              desc: 'Convierte cualquier video o clip de YouTube a formato vertical listo para subir a Shorts.',
              badge: `${growthClips.length} guardados`,
              badgeClass: ''
            }
          ]
        },
        {
          title: 'Directos en Vivo (YouTube Live)',
          items: [
            {
              tab: 'roblox',
              icon: 'sparkles',
              title: 'Roblox Dance Live en YouTube',
              desc: 'Emite tu escenario Roblox en vivo por YouTube (formato vertical Shorts Live o 16:9 clásico).',
              badge: 'YouTube + TikTok',
              badgeClass: ''
            },
            {
              tab: 'streams',
              icon: 'radio',
              title: 'Iniciar YouTube Live 24/7',
              desc: 'Retransmite una fuente o Pista 3D hacia tu canal de YouTube sin OBS.',
              badge: ytRtmpAccs.length > 0 ? 'Listo' : 'Falta clave RTMP',
              badgeClass: ytRtmpAccs.length > 0 ? 'is-ok' : 'is-warn'
            },
            {
              tab: 'discover',
              icon: 'compass',
              title: 'Buscar Directos en YouTube',
              desc: 'Explora transmisiones en vivo por categoría y guárdalas en tu Radar.',
              badge: 'Explorador',
              badgeClass: ''
            },
            {
              tab: 'monitors',
              icon: 'activity',
              title: 'Retransmitir Canales 24/7',
              desc: 'Vigila un canal favorito y enciende tu YouTube Live automáticamente.',
              badge: `${enabledMonitors} regla(s)`,
              badgeClass: ''
            }
          ]
        },
        {
          title: 'Cuentas y Control',
          items: [
            {
              tab: 'accounts',
              icon: 'users',
              title: 'Cuentas YouTube (RTMP + Kids Shorts)',
              desc: 'Consulta tus canales OAuth de Shorts y configura claves RTMP para directos 24/7.',
              badge: `${ytRtmpAccs.length} RTMP · ${ksChTotal} Shorts`,
              badgeClass: ksExpired > 0 ? 'is-warn' : ''
            },
            {
              tab: 'analytics',
              icon: 'calendar',
              title: 'Horarios de Directos 24/7',
              desc: 'Programa en qué horas arranca o se apaga automáticamente tu directo en YouTube.',
              badge: 'Agenda 24/7',
              badgeClass: ''
            }
          ]
        }
      ];
      return { nextSteps, sections };
    }

    // Facebook
    const fbAccs = accounts.filter((a) => a.platform === 'facebook');
    const fbReadyReels = fbAccs.filter((a) => a.hasFbToken && a.fbPageId);
    const fbReadyLive = fbAccs.filter((a) => a.hasStreamKey);
    const fbCamps = Array.isArray(hubState.facebook?.campaigns) ? hubState.facebook.campaigns : [];
    const fbActiveAp = fbCamps.filter((c) => c.enabled).length;

    const nextSteps = [];
    if (fbAccs.length === 0) {
      nextSteps.push({
        done: false,
        title: 'Paso 1: Conecta tu primera Página de Facebook',
        desc: 'Agrega el ID de tu Página y Token de acceso (para Reels automáticos) y/o tu Stream Key (para Facebook Live).',
        btnLabel: 'Conectar Página Ahora',
        tab: 'accounts'
      });
    } else {
      nextSteps.push({
        done: true,
        title: `${fbAccs.length} Página(s) de Facebook agregadas`,
        desc: `${fbReadyReels.length} lista(s) para Reels automáticos · ${fbReadyLive.length} lista(s) para Facebook Live.`,
        btnLabel: 'Ver Cuentas',
        tab: 'accounts'
      });
    }
    if (fbReadyReels.length > 0 && fbActiveAp === 0) {
      nextSteps.push({
        done: false,
        title: 'Paso 2: Crea tu campaña de Campañas de Reels',
        desc: 'Elige tema, cuántos Reels al día quieres y activa el piloto para subirlos solos.',
        btnLabel: 'Configurar Reels Auto',
        tab: 'facebook-reels'
      });
    } else if (fbActiveAp > 0) {
      nextSteps.push({
        done: true,
        title: `${fbActiveAp} campaña(s) de Facebook Reels activa(s)`,
        desc: `${hubState.facebook?.summary?.totalPublished || 0} Reel(s) publicados en total.`,
        btnLabel: 'Ver Reels',
        tab: 'facebook-reels'
      });
    }

    const sections = [
      {
        title: 'Campañas de Reels y Videos',
        items: [
          {
            tab: 'facebook-reels',
            icon: 'film',
            title: 'Campañas de Reels en tu Página',
            desc: 'Crea y publica Reels verticales automáticamente, lee seguidores y revisa el historial.',
            badge: fbActiveAp > 0 ? `${fbActiveAp} activa(s)` : (fbReadyReels.length > 0 ? 'Lista' : 'Falta Token'),
            badgeClass: fbActiveAp > 0 ? 'is-ok' : (fbReadyReels.length === 0 ? 'is-warn' : '')
          },
          {
            tab: 'growth',
            icon: 'scissors',
            title: 'Recortar Videos en Vertical 9:16',
            desc: 'Recorta videos desde YouTube para prepararlos como borrador o Reel en tu Página.',
            badge: `${growthClips.length} guardados`,
            badgeClass: ''
          }
        ]
      },
      {
        title: 'Directos en Vivo (Facebook Live)',
        items: [
          {
            tab: 'streams',
            icon: 'radio',
            title: 'Configurar Facebook Live',
            desc: 'Transmite en vivo en tu Página o perfil usando tu clave de transmisión RTMPS.',
            badge: fbReadyLive.length > 0 ? 'Listo' : 'Falta Stream Key',
            badgeClass: fbReadyLive.length > 0 ? 'is-ok' : ''
          },
          {
            tab: 'monitors',
            icon: 'activity',
            title: 'Retransmitir 24/7 a Facebook',
            desc: 'Enciende Facebook Live automáticamente cada vez que prenda tu canal fuente.',
            badge: `${enabledMonitors} regla(s)`,
            badgeClass: ''
          }
        ]
      },
      {
        title: 'Cuentas y Horarios',
        items: [
          {
            tab: 'accounts',
            icon: 'users',
            title: 'Conectar Página de Facebook',
            desc: 'Guarda el ID de tu Página, Token de acceso para Reels y clave RTMPS para Live.',
            badge: `${fbAccs.length} página(s)`,
            badgeClass: ''
          },
          {
            tab: 'analytics',
            icon: 'calendar',
            title: 'Horarios de Directos 24/7',
            desc: 'Programa en qué horas arranca o se apaga automáticamente tu Facebook Live.',
            badge: 'Agenda 24/7',
            badgeClass: ''
          }
        ]
      }
    ];
    return { nextSteps, sections };
  }

  function renderPlatformHome(platformId = hubState.platform) {
    const container = el('platformHomeContainer');
    if (!container) return;
    const cfg = PLATFORMS[platformId];
    if (!cfg || platformId === 'system') return;

    if (document.documentElement.dataset.backend === 'rust') {
      const groups = [
        ['Contenido', ['kids-shorts', 'growth-clips', 'growth-series', 'growth-autopilot', 'facebook-reels', 'voice-studio']],
        ['Directos', ['streams', 'roblox', 'war3d', 'monitors', 'discover']],
        ['Resultados', ['analytics']],
        ['Cuentas y herramientas', ['accounts', 'warmup', 'alerts-core', 'alerts-rules', 'alerts-tts', 'vpn']]
      ];
      container.innerHTML = `
        <div class="plat-home-hero plat-hero-${esc(platformId)}">
          <h2>${esc(cfg.name)}</h2>
          <p class="hint">${esc(cfg.subtitle)}</p>
        </div>
        ${groups.map(([title, tabs]) => {
          const available = tabs.filter((tab) => cfg.tabs.includes(tab));
          if (!available.length) return '';
          return `<section class="plat-menu-section">
            <h3 class="plat-menu-section-title">${esc(title)}</h3>
            <div class="workspace-links">
              ${available.map((tab) => `<button type="button" class="btn btn-secondary"
                data-open-platform="${esc(platformId)}" data-open-tab="${esc(tab)}">${esc(cfg.labels[tab] || tab)}</button>`).join('')}
            </div>
          </section>`;
        }).join('')}
      `;
      return;
    }

    const { nextSteps, sections } = buildPlatformMenuData(platformId);

    const stepsHtml = nextSteps.map((st, i) => `
      <div class="next-step-row ${st.done ? 'is-done' : 'is-todo'}">
        <div class="ns-badge-num">${st.done ? '✓' : (i + 1)}</div>
        <div class="ns-body">
          <strong>${esc(st.title)}</strong>
          <span>${esc(st.desc)}</span>
        </div>
        <button type="button" class="btn btn-sm ${st.done ? 'btn-neutral-sm' : 'btn-primary'}" data-open-platform="${esc(platformId)}" data-open-tab="${esc(st.tab)}"${st.ksSubview ? ` data-ks-subview="${esc(st.ksSubview)}"` : ''}>
          ${esc(st.btnLabel)} →
        </button>
      </div>
    `).join('');

    const sectionsHtml = sections.map((sec) => `
      <section class="plat-menu-section">
        <h3 class="plat-menu-section-title">${esc(sec.title)}</h3>
        <div class="plat-menu-grid">
          ${sec.items.map((item) => `
            <article class="plat-menu-card" data-open-platform="${esc(platformId)}" data-open-tab="${esc(item.tab)}" role="button" tabindex="0">
              <div class="pmc-head">
                <div class="pmc-icon"><i data-lucide="${esc(item.icon)}" class="lu-ico"></i></div>
                ${item.badge ? `<span class="hub-status-pill ${esc(item.badgeClass || '')}">${esc(item.badge)}</span>` : ''}
              </div>
              <h4>${esc(item.title)}</h4>
              <p>${esc(item.desc)}</p>
              <span class="pmc-cta">Abrir <i data-lucide="arrow-right" class="lu-ico"></i></span>
            </article>
          `).join('')}
        </div>
      </section>
    `).join('');

    container.innerHTML = `
      <div class="plat-home-hero plat-hero-${esc(platformId)}">
        <div>
          <span class="hub-eyebrow">ESPACIO DE ${esc(cfg.name.toUpperCase())}</span>
          <h2>¿Qué quieres hacer en ${esc(cfg.name)}?</h2>
          <p class="hint">${esc(cfg.subtitle)}</p>
        </div>
      </div>

      <section class="card next-steps-card">
        <div class="card-header" style="margin-bottom:8px;">
          <div>
            <h3>¿Qué toca hacer ahora?</h3>
            <small class="hint">Guía rápida según lo que ya tienes conectado en ${esc(cfg.name)}</small>
          </div>
        </div>
        <div class="next-steps-list">${stepsHtml}</div>
      </section>

      ${sectionsHtml}
    `;
    hydrateIcons();
  }

  function renderToolGuide(platformId, tabKey) {
    const banner = el('toolGuideBanner');
    if (!banner) return;

    const guide = TOOL_GUIDES[tabKey];
    const visible = hubState.view === 'platform' && Boolean(guide);
    banner.style.display = visible ? 'grid' : 'none';
    if (!visible) return;

    const [icon, title, description] = guide;
    const label = PLATFORMS[platformId]?.labels[tabKey] || title;
    banner.innerHTML = `
      <span class="workspace-intro-icon" aria-hidden="true"><svg class="ico"><use href="#ico-${icon}"/></svg></span>
      <div class="workspace-intro-copy">
        <h1>${esc(label)}</h1>
        <p>${esc(description)}</p>
      </div>
    `;
  }

  function applyContextualVisibility(platformId, tabKey) {
    // El estudio de voz conserva su área de trabajo a pantalla completa.
    const shellEl = el('studioShell');
    if (shellEl) {
      const fullWidthMode = hubState.view === 'platform' && platformId === 'voice';
      shellEl.classList.toggle('is-platform-home', fullWidthMode);
    }

    setMobileSidebar(false);

    // Mostrar Centro de Mando solo en Ajustes (system) o en el Resumen de TikTok (nunca encima de formularios)
    const cc = el('commandCenterStrip');
    if (cc) {
      cc.style.display = ((platformId === 'system' && tabKey !== 'streams') || (platformId === 'tiktok' && tabKey === 'platform-home')) ? '' : 'none';
    }

    // En Growth tab: cada herramienta tiene su propio botón en el menú lateral; ocultamos la barra de subtabs duplicada
    const leftCol = el('growthTikTokLeftCol');
    const growthGrid = el('growthDashboardGrid');
    const growthSubtabs = el('growthSubtabs');
    if (leftCol && growthGrid) {
      const isDedicatedGrowth = tabKey === 'growth-autopilot' || tabKey === 'growth-series' || tabKey === 'growth-clips';
      const onlyClipFactory = platformId === 'youtube' || platformId === 'facebook' || tabKey === 'growth-clips';
      if (growthSubtabs) growthSubtabs.style.display = (onlyClipFactory || isDedicatedGrowth) ? 'none' : 'flex';
      if (onlyClipFactory) {
        applySubtab('tab-growth', 'clips', { persist: false });
        leftCol.style.display = 'none';
        growthGrid.classList.add('growth-clips-only', 'single-col-grid');
      } else {
        growthGrid.classList.remove('growth-clips-only');
        const subKey = tabKey === 'growth-series' ? 'series'
          : (tabKey === 'growth-autopilot' ? 'autopilot' : (sessionStorage.getItem('p9x_subtab_tab-growth') || 'autopilot'));
        applySubtab('tab-growth', subKey, { persist: false });
      }
    }

    // En Alerts tab: cada sub-herramienta tiene su propio menú lateral; ocultamos la barra de subtabs duplicada
    const alertsSubtabs = el('alertsSubtabs');
    if (tabKey === 'alerts-core' || tabKey === 'alerts-rules' || tabKey === 'alerts-tts') {
      if (alertsSubtabs) alertsSubtabs.style.display = 'none';
      applySubtab('tab-alerts', tabKey.replace('alerts-', ''), { persist: false });
    } else if (alertsSubtabs) {
      alertsSubtabs.style.display = 'flex';
    }

    // En Analítica/Horarios, ocultar columna de monedas TikTok LIVE dentro de YouTube y Facebook
    const anCoinsCol = el('analyticsCoinsCol');
    const anGrid = el('analyticsDashboardGrid');
    if (anCoinsCol && anGrid) {
      const hideCoins = platformId === 'youtube' || platformId === 'facebook';
      anCoinsCol.style.display = hideCoins ? 'none' : '';
      anGrid.classList.toggle('single-col-grid', hideCoins);
    }

    // VPN en cabecera solo aplica a Inicio, TikTok y Ajustes (YouTube/Facebook no usan la VPN TikTok)
    const vpnPill = el('vpnPill');
    if (vpnPill) {
      const hideVpn = platformId === 'youtube' || platformId === 'facebook';
      vpnPill.style.display = hideVpn ? 'none' : '';
    }
  }

  function updateContextBar() {
    const bar = el('platformContextBar');
    if (!bar) return;
    const isHome = hubState.view === 'home';
    bar.style.display = isHome ? 'none' : 'flex';
    if (isHome) return;

    const cfg = PLATFORMS[hubState.platform] || PLATFORMS.system;
    bar.dataset.platform = cfg.id;

    bar.querySelectorAll('.plat-pill-btn[data-platform]').forEach((btn) => {
      const active = btn.dataset.platform === cfg.id;
      btn.classList.toggle('active', active);
      if (active) btn.setAttribute('aria-current', 'true');
      else btn.removeAttribute('aria-current');
    });

    const bcPlat = el('bcPlatformName');
    const bcTab = el('bcTabName');
    if (bcPlat) bcPlat.textContent = cfg.name;
    if (bcTab) bcTab.textContent = cfg.labels?.[hubState.tab] || hubState.tab;

    const backStudioBtn = el('pcbBackToStudioBtn');
    if (backStudioBtn) {
      const showStudioBack = ['tiktok', 'youtube', 'facebook'].includes(cfg.id) && hubState.tab !== 'platform-home';
      backStudioBtn.style.display = showStudioBack ? 'inline-flex' : 'none';
      if (showStudioBack) {
        backStudioBtn.dataset.openPlatform = cfg.id;
        backStudioBtn.dataset.openTab = 'platform-home';
        const lbl = backStudioBtn.querySelector('span:last-of-type');
        if (lbl) lbl.textContent = `Volver al estudio ${cfg.name}`;
      }
    }
  }

  function resetViewportScroll() {
    try {
      window.scrollTo({ top: 0, left: 0, behavior: 'auto' });
      document.documentElement.scrollTop = 0;
      document.body.scrollTop = 0;
      const mainEl = document.querySelector('.studio-main');
      if (mainEl && typeof mainEl.scrollTop === 'number') mainEl.scrollTop = 0;
    } catch {}
  }

  function openHome({ pushHistory = true } = {}) {
    hubState.view = 'home';
    hubState.platform = 'home';

    window.Projecto9xMotion?.cancelChannel?.('view');
    const hubEl = el('view-hub');
    const shellEl = el('studioShell');
    if (hubEl) hubEl.style.display = '';
    if (shellEl) {
      shellEl.style.display = 'none';
      shellEl.classList.remove('is-platform-home');
    }
    if (el('vpnPill')) el('vpnPill').style.display = '';
    updateContextBar();
    updateHash('home', null, pushHistory);
    renderHubMetrics();
    if (el('hubChartDrawer')?.open) renderOverviewChart();
    hydrateIcons();
    resetViewportScroll();
    window.Projecto9xMotion?.animateHomeOverview?.('#view-hub');
  }

  function openPlatform(platformId, targetTab = null, { pushHistory = true } = {}) {
    const cfg = PLATFORMS[platformId] || PLATFORMS.tiktok;
    let normalizedTarget = targetTab;
    if (normalizedTarget === 'growth') normalizedTarget = (cfg.id === 'youtube' || cfg.id === 'facebook') ? 'growth-clips' : 'growth-autopilot';
    if (normalizedTarget === 'alerts') normalizedTarget = 'alerts-core';
    const chosenTab = (normalizedTarget && cfg.tabs.includes(normalizedTarget)) ? normalizedTarget : cfg.defaultTab;

    hubState.view = 'platform';
    hubState.platform = cfg.id;
    hubState.tab = chosenTab;

    const hubEl = el('view-hub');
    const shellEl = el('studioShell');
    if (hubEl) hubEl.style.display = 'none';
    if (shellEl) shellEl.style.display = '';

    applySidebarFilter(cfg.id);
    if (chosenTab === 'platform-home') {
      renderPlatformHome(cfg.id);
    }
    if (deps.switchTabRaw) deps.switchTabRaw(chosenTab, { fromHub: true });
    applyContextualVisibility(cfg.id, chosenTab);
    renderToolGuide(cfg.id, chosenTab);
    updateContextBar();
    updateHash(cfg.id, chosenTab, pushHistory);

    if (typeof deps.onPlatformChanged === 'function') {
      deps.onPlatformChanged(cfg.id, chosenTab);
    }
    hydrateIcons();
    resetViewportScroll();
    window.Projecto9xMotion?.cancelChannel?.('home');
    const animPanel = chosenTab.startsWith('growth-') ? 'growth'
      : (chosenTab.startsWith('alerts-') ? 'alerts' : (chosenTab === 'war3d' ? 'streams' : chosenTab));
    const animContainer = chosenTab === 'platform-home'
      ? '#platformHomeContainer'
      : `#tab-${animPanel}`;
    const animSel = chosenTab === 'platform-home'
      ? '#platformHomeContainer .plat-menu-card'
      : `#tab-${animPanel} .card`;
    animateEntrance(animSel, animContainer);
  }

  function syncTabFromOutside(tabKey) {
    if (!tabKey) return;
    hubState.tab = tabKey;

    if (hubState.view === 'home') {
      let inferred = 'tiktok';
      if (tabKey === 'kids-shorts' || tabKey === 'discover') inferred = 'youtube';
      else if (tabKey === 'facebook-reels') inferred = 'facebook';
      else if (tabKey === 'voice-studio') inferred = 'voice';
      else if (tabKey === 'accounts' || tabKey === 'vpn' || tabKey === 'analytics') inferred = 'system';
      openPlatform(inferred, tabKey, { pushHistory: true });
      return;
    }

    const cfg = PLATFORMS[hubState.platform];
    if (cfg && !cfg.tabs.includes(tabKey)) {
      let nextPlat = 'system';
      if (tabKey === 'kids-shorts' || tabKey === 'discover') nextPlat = 'youtube';
      else if (tabKey === 'facebook-reels') nextPlat = 'facebook';
      else if (tabKey === 'voice-studio') nextPlat = 'voice';
      else if (tabKey.startsWith('alerts') || tabKey.startsWith('growth')) nextPlat = 'tiktok';
      openPlatform(nextPlat, tabKey, { pushHistory: true });
      return;
    }

    if (tabKey === 'platform-home') {
      renderPlatformHome(hubState.platform);
    }
    applyContextualVisibility(hubState.platform, tabKey);
    renderToolGuide(hubState.platform, tabKey);
    updateContextBar();
    updateHash(hubState.platform, tabKey, true);
    if (typeof deps.onPlatformChanged === 'function') {
      deps.onPlatformChanged(hubState.platform, tabKey);
    }
    hydrateIcons();
    resetViewportScroll();
    const animPanel = tabKey.startsWith('growth-') ? 'growth'
      : (tabKey.startsWith('alerts-') ? 'alerts' : (tabKey === 'war3d' ? 'streams' : tabKey));
    const animContainer = tabKey === 'platform-home'
      ? '#platformHomeContainer'
      : `#tab-${animPanel}`;
    const animSel = tabKey === 'platform-home'
      ? '#platformHomeContainer .plat-menu-card'
      : `#tab-${animPanel} .card`;
    animateEntrance(animSel, animContainer);
  }

  function renderHubMetrics() {
    const st = deps.getState?.() || {};
    const accounts = Array.isArray(st.accounts) ? st.accounts : [];
    const streams = Array.isArray(st.streams) ? st.streams : [];
    const monitors = Array.isArray(st.monitors) ? st.monitors : [];
    const activeStreams = streams.filter((s) => ['checking', 'starting', 'running', 'reconnecting'].includes(s.status));
    const activeMonitors = monitors.filter((m) => m && m.enabled !== false && m.status !== 'paused');

    const ttAccs = accounts.filter((a) => a.platform === 'tiktok');
    const ytAccs = accounts.filter((a) => a.platform === 'youtube');
    const fbAccs = accounts.filter((a) => a.platform === 'facebook');

    const accById = new Map(accounts.map((a) => [a.id, a]));
    const countLiveFor = (plat) => activeStreams.filter((s) => {
      const a = accById.get(s.config?.accountId);
      return (s.platform || a?.platform || s.account?.platform) === plat;
    }).length;

    const ttLive = countLiveFor('tiktok');
    const ytLive = countLiveFor('youtube');
    const fbLive = countLiveFor('facebook');

    const growthTargets = Array.isArray(hubState.growth?.targets) ? hubState.growth.targets : [];
    const ttActiveAutopilots = growthTargets.filter((t) => t.autopilot?.enabled).length;
    const ttPublished = Array.isArray(hubState.growth?.publishHistory) ? hubState.growth.publishHistory.length : 0;
    const primaryTarget = growthTargets[0] || null;

    const ks = hubState.kidsShorts || {};
    const ksVideosCount = Array.isArray(ks.videos) ? ks.videos.length : 0;
    const ksTotal = Number(ks.totalProduced ?? ksVideosCount ?? 0);
    const ksToday = Number(ks.producedToday ?? 0);
    const ksPending = Number(ks.pendingUploadCount ?? 0);
    const ksEnabled = Boolean(ks.settings?.enabled);
    const ksSlots = Array.isArray(ks.settings?.schedule) ? ks.settings.schedule.filter((s) => s.enabled !== false).length : 0;
    const ksChannels = Array.isArray(ks.channels) ? ks.channels : [];
    const ytProjected = ytAccs.filter((a) => a.source === 'kids_shorts_oauth' || a.readOnly === true);
    const ytRtmpAccs = ytAccs.filter((a) => a.source !== 'kids_shorts_oauth' && a.readOnly !== true);
    const ksChPool = ksChannels.length ? ksChannels : ytProjected;
    const ksChTotal = ksChPool.length;
    const ksChReady = ksChPool.filter((c) => c.canUpload || ((c.connected || c.verified) && !c.oauthExpired)).length;
    const ksExpired = Number(ks.oauthExpiredCount ?? ksChPool.filter((c) => c.oauthExpired && !c.hasZendriverCookies).length);
    const ksQuota = Number(ks.quotaBlockedCount ?? ksChPool.filter((c) => c.quotaBlocked).length);
    const ksNextSlot = ks.nextSlotInfo || null;

    const fb = hubState.facebook?.summary || {};
    const fbFollowers = Number(fb.totalFollowers || 0);
    const fbActiveAp = Number(fb.activeAutopilots || 0);
    const fbPublished = Number(fb.totalPublished || 0);

    const revToday = Number(hubState.analytics?.today?.usd || 0);
    const coinsToday = Number(hubState.analytics?.today?.coins || 0);

    const totalAutomators = ttActiveAutopilots + (ksEnabled ? 1 : 0) + fbActiveAp;
    if (el('hubKpiLive')) el('hubKpiLive').textContent = String(activeStreams.length);
    if (el('hubKpiRevenue')) el('hubKpiRevenue').textContent = `$${revToday.toFixed(2)}`;
    if (el('hubKpiRevenueSub')) el('hubKpiRevenueSub').textContent = `${coinsToday.toLocaleString()} monedas hoy`;
    if (el('hubKpiContent')) el('hubKpiContent').textContent = String(ttPublished + ksTotal + fbPublished);
    if (el('hubKpiContentSub')) el('hubKpiContentSub').textContent = `${ksTotal} YT · ${ttPublished} TT · ${fbPublished} FB`;
    if (el('hubKpiAutomators')) el('hubKpiAutomators').textContent = String(totalAutomators);
    if (el('hubKpiAccounts')) el('hubKpiAccounts').textContent = String(accounts.length);

    const ttLiveReady = ttAccs.filter((a) => a.verified && !/Sin permiso/i.test(String(a.statusText || ''))).length;
    const fbReadyReels = fbAccs.filter((a) => a.hasFbToken && a.fbPageId);
    const fbReadyLive = fbAccs.filter((a) => a.hasStreamKey);
    const fbCampsList = Array.isArray(hubState.facebook?.campaigns) ? hubState.facebook.campaigns : [];

    if (el('hubTtStatus')) {
      let ttStatusTxt = '';
      let ttStatusCls = '';
      if (ttLive > 0) {
        ttStatusTxt = `${ttLive} En Vivo`;
        ttStatusCls = 'is-live';
      } else {
        const campPart = growthTargets.length === 0
          ? 'Campañas: no configurado'
          : (ttActiveAutopilots > 0 ? `Campañas: ${ttActiveAutopilots} activa(s)` : 'Campañas: en pausa');
        const livePart = ttLiveReady > 0
          ? 'Live: listo'
          : (ttAccs.length > 0 ? 'Live: falta permiso/clave' : 'Live: no configurado');
        ttStatusTxt = `${campPart} · ${livePart}`;
        ttStatusCls = (ttActiveAutopilots > 0 || ttLiveReady > 0) ? 'is-ok' : (ttAccs.length === 0 ? 'is-warn' : '');
      }
      el('hubTtStatus').textContent = ttStatusTxt;
      el('hubTtStatus').className = `hub-status-pill ${ttStatusCls}`.trim();
    }
    if (el('hubTtAccounts')) el('hubTtAccounts').textContent = String(ttAccs.length);
    if (el('hubTtAutopilots')) {
      el('hubTtAutopilots').textContent = growthTargets.length === 0
        ? 'Sin campañas'
        : `${ttActiveAutopilots} activa(s) · ${growthTargets.length} guardada(s)`;
    }
    if (el('hubTtGoal')) {
      if (primaryTarget) {
        const rawCur = primaryTarget.currentFollowers ?? primaryTarget.followers;
        const rawGoal = primaryTarget.goalFollowers ?? primaryTarget.followersGoal ?? primaryTarget.goal;
        const curNum = Number(rawCur);
        const goalNum = Number(rawGoal);
        const hasGoal = Number.isFinite(goalNum) && goalNum > 0;
        const handleLabel = primaryTarget.handle || primaryTarget.name || 'cuenta';
        el('hubTtGoal').textContent = hasGoal
          ? `@${handleLabel}: ${fmtCompact(Number.isFinite(curNum) ? curNum : 0)}/${fmtCompact(goalNum)}`
          : `@${handleLabel}: Meta no configurada`;
      } else {
        el('hubTtGoal').textContent = ttPublished > 0 ? `${ttPublished} subidos` : 'Meta no configurada';
      }
    }

    if (el('hubYtStatus')) {
      let ytStatusTxt = '';
      let ytStatusCls = '';
      if (ytLive > 0) {
        ytStatusTxt = `${ytLive} En Vivo`;
        ytStatusCls = 'is-live';
      } else {
        const shortsPart = ks.isProducing
          ? 'Shorts: produciendo'
          : (ksExpired > 0
            ? `Shorts: ${ksExpired} OAuth exp.`
            : (ksQuota > 0
              ? 'Shorts: cuota pausada'
              : (ksChTotal === 0
                ? 'Shorts: no configurado'
                : (ksEnabled ? 'Shorts: activo' : 'Shorts: en pausa'))));
        const livePart = ytRtmpAccs.length > 0 ? 'Live: listo' : 'Live: falta clave';
        ytStatusTxt = `${shortsPart} · ${livePart}`;
        if (ks.isProducing || ksExpired > 0 || ksQuota > 0) ytStatusCls = 'is-warn';
        else if (ksEnabled || ytRtmpAccs.length > 0) ytStatusCls = 'is-ok';
      }
      el('hubYtStatus').textContent = ytStatusTxt;
      el('hubYtStatus').className = `hub-status-pill ${ytStatusCls}`.trim();
    }
    if (el('hubYtShortsTotal')) {
      const todayPart = ksToday > 0 ? `${ksToday} hoy` : '';
      const pendPart = ksPending > 0 ? `${ksPending} pend.` : '';
      const detail = [todayPart, pendPart].filter(Boolean).join(' · ');
      el('hubYtShortsTotal').textContent = detail ? `${ksTotal} (${detail})` : `${ksTotal}`;
    }
    if (el('hubYtAccounts')) {
      el('hubYtAccounts').textContent = `${ytRtmpAccs.length} RTMP · ${ksChReady}/${ksChTotal || 3} Kids`;
    }
    if (el('hubYtSchedule')) {
      const schedParts = [];
      if (ksChTotal > 0) {
        schedParts.push(`${ksChReady}/${ksChTotal} OAuth`);
      } else if (ytRtmpAccs.length > 0) {
        schedParts.push(`${ytRtmpAccs.length} RTMP`);
      }
      if (ksNextSlot && (ksNextSlot.effectiveTime || ksNextSlot.time)) {
        const nextAcc = ksNextSlot.account ? ` ${String(ksNextSlot.account).toUpperCase()}` : '';
        schedParts.push(`Próx. ${ksNextSlot.effectiveTime || ksNextSlot.time}${nextAcc}`);
      } else if (ksEnabled && ksSlots > 0) {
        schedParts.push(`${ksSlots}/día`);
      } else if (!schedParts.length) {
        schedParts.push('No configurado');
      }
      if (ksExpired > 0) schedParts.push(`${ksExpired} exp.`);
      if (ksQuota > 0) schedParts.push(`${ksQuota} cuota`);
      el('hubYtSchedule').textContent = schedParts.join(' · ');
    }

    if (el('hubFbStatus')) {
      let fbStatusTxt = '';
      let fbStatusCls = '';
      if (fbLive > 0) {
        fbStatusTxt = `${fbLive} En Vivo`;
        fbStatusCls = 'is-live';
      } else {
        const reelsPart = fbReadyReels.length === 0
          ? 'Reels: falta conectar página'
          : (fbActiveAp > 0 ? `Reels: ${fbActiveAp} activa(s)` : (fbCampsList.length > 0 ? 'Reels: en pausa' : 'Reels: listo'));
        const livePart = fbReadyLive.length > 0 ? 'Live: listo' : 'Live: falta clave';
        fbStatusTxt = `${reelsPart} · ${livePart}`;
        fbStatusCls = (fbActiveAp > 0 || (fbReadyReels.length > 0 && fbReadyLive.length > 0))
          ? 'is-ok'
          : ((fbReadyReels.length === 0 || fbReadyLive.length === 0) ? 'is-warn' : '');
      }
      el('hubFbStatus').textContent = fbStatusTxt;
      el('hubFbStatus').className = `hub-status-pill ${fbStatusCls}`.trim();
    }
    if (el('hubFbPages')) el('hubFbPages').textContent = String(fbAccs.length);
    if (el('hubFbFollowers')) el('hubFbFollowers').textContent = fmtCompact(fbFollowers);
    if (el('hubFbReels')) el('hubFbReels').textContent = `${fbPublished} pub. · ${fbActiveAp} auto`;

    // Command Center Overview real-time telemetry
    const backendReady = Boolean(document.documentElement.dataset.backend);
    const sessionBadge = el('cmdSessionBadge');
    if (sessionBadge) {
      sessionBadge.textContent = backendReady ? 'Sesión activa' : 'En espera';
      sessionBadge.className = `hub-status-pill ${backendReady ? 'is-ok' : ''}`;
    }
    const lastSyncEl = el('cmdLastSync');
    if (lastSyncEl && backendReady) {
      try {
        lastSyncEl.textContent = `Actualizado ${new Date().toLocaleTimeString('es-DO', { hour: '2-digit', minute: '2-digit', second: '2-digit' })}`;
      } catch {
        lastSyncEl.textContent = 'Actualizado';
      }
    }

    const liveBadge = el('cmdLiveBadge');
    if (liveBadge) {
      liveBadge.textContent = activeStreams.length > 0 ? `${activeStreams.length} al aire` : 'En espera';
      liveBadge.className = `cmd-kpi-badge ${activeStreams.length > 0 ? 'is-live' : ''}`;
    }
    if (el('cmdKpiLiveSub')) {
      el('cmdKpiLiveSub').textContent = `${activeStreams.length} directo(s) · ${activeMonitors.length} monitor(es) 24/7`;
    }

    const pipeBadge = el('cmdPipelinesBadge');
    if (pipeBadge) {
      const producing = Boolean(ks.isProducing);
      pipeBadge.textContent = producing ? 'Produciendo' : `${totalAutomators} activas`;
      pipeBadge.className = `cmd-kpi-badge ${producing || totalAutomators > 0 ? 'is-ok' : ''}`;
    }

    // Warmup & pausa programada telemetry
    const wuAccs = Array.isArray(hubState.warmup?.accounts) ? hubState.warmup.accounts : [];
    const wuCooldowns = wuAccs.filter((a) => Boolean(a.inCooldown));
    const wuReady = wuAccs.filter((a) => a.enabled !== false && !a.inCooldown);
    if (el('cmdKpiWarmup')) {
      el('cmdKpiWarmup').textContent = wuAccs.length ? `${wuReady.length} / ${wuAccs.length}` : 'No configurado';
    }
    if (el('cmdKpiWarmupSub')) {
      el('cmdKpiWarmupSub').textContent = wuAccs.length
        ? `${wuReady.length} listas · ${wuCooldowns.length} en pausa programada`
        : 'Sin cuentas en preparación (Warmup)';
    }
    const wuBadge = el('cmdWarmupBadge');
    if (wuBadge) {
      if (!wuAccs.length) {
        wuBadge.textContent = 'No configurado';
        wuBadge.className = 'cmd-kpi-badge';
      } else if (hubState.warmup?.enabled === false) {
        wuBadge.textContent = 'En pausa';
        wuBadge.className = 'cmd-kpi-badge';
      } else if (wuCooldowns.length > 0) {
        wuBadge.textContent = `${wuCooldowns.length} pausa prog.`;
        wuBadge.className = 'cmd-kpi-badge is-warn';
      } else {
        wuBadge.textContent = hubState.warmup?.activeSession ? 'En sesión' : 'Saludable';
        wuBadge.className = 'cmd-kpi-badge is-ok';
      }
    }

    // VPN badge inside Command Center
    const vpnBadge = el('cmdVpnBadge');
    if (vpnBadge) {
      const vpn = hubState.vpn;
      if (!vpn) {
        vpnBadge.textContent = 'VPN (Solo TikTok): …';
        vpnBadge.className = 'cmd-kpi-badge';
      } else if (vpn.tunUp || vpn.connected || vpn.active) {
        const label = vpn.country || vpn.exitIp || vpn.activeProfile || 'p9x-vpn';
        vpnBadge.textContent = `VPN (Solo TikTok): ${label}`;
        vpnBadge.className = 'cmd-kpi-badge is-ok';
      } else {
        vpnBadge.textContent = 'VPN (Solo TikTok): Directa';
        vpnBadge.className = 'cmd-kpi-badge is-warn';
      }
    }

    // Live Feed & Queues list
    const liveFeed = el('cmdLiveFeedList');
    if (liveFeed) {
      const rows = [];
      for (const s of activeStreams.slice(0, 4)) {
        const acc = accById.get(s.config?.accountId ?? s.accountId);
        const plat = s.platform || acc?.platform || s.account?.platform || 'tiktok';
        const name = acc?.name || acc?.handle || s.accountName || s.config?.title || s.id || 'Directo';
        const statusLabel = s.status === 'running' ? 'En vivo' : (s.status || 'Iniciando');
        const effRoute = s.effectiveRoute || (s.listenPort || s.seiPort ? 'p9x-vpn' : (plat === 'tiktok' ? 'p9x-vpn' : 'direct'));
        const routePill = `<span class="route-pill ${effRoute === 'p9x-vpn' ? 'route-pill-vpn' : 'route-pill-direct'}">${effRoute === 'p9x-vpn' ? 'p9x-vpn' : 'directo'}</span>`;
        rows.push(`
          <div class="cmd-ops-row">
            <div class="cmd-ops-row-main">
              <strong>${esc(name)}</strong>
              <span>${esc(plat.toUpperCase())} · Modo ${esc(s.config?.mode || s.mode || 'estándar')} · ${routePill}</span>
            </div>
            <span class="hub-status-pill ${s.status === 'running' ? 'is-live' : 'is-warn'}">${esc(statusLabel)}</span>
          </div>
        `);
      }
      if (!rows.length) {
        rows.push(`
          <div class="cmd-ops-row">
            <div class="cmd-ops-row-main">
              <strong>Sin directos activos ahora</strong>
              <span>${esc(accounts.length)} cuenta(s) configuradas · ${esc(activeMonitors.length)} monitor(es) 24/7 · ${esc(growthTargets.length)} campaña(s) Growth</span>
            </div>
            <button type="button" class="cmd-chip-btn" data-open-platform="tiktok" data-open-tab="streams">Configurar directo</button>
          </div>
        `);
      }
      liveFeed.innerHTML = rows.join('');
    }

    // Warmup & Services summary list
    const wuList = el('cmdWarmupSummaryList');
    if (wuList) {
      const rows = [];
      for (const acc of wuAccs.slice(0, 4)) {
        const handle = acc.handle ? `@${acc.handle}` : (acc.accountId || 'Cuenta');
        const route = acc.lastRunMetrics?.effectiveRoute || (acc.useVpn ? 'p9x-vpn' : 'direct');
        const detail = acc.inCooldown
          ? (acc.lastError || acc.cooldownReason || 'En pausa programada activa')
          : `Ruta: ${route} · Sesiones hoy: ${Number(acc.sessionsToday || 0)}/${Number(acc.sessionsPerDay || 0)}`;
        const badgeText = acc.inCooldown ? 'Pausa programada' : 'Lista';
        const badgeCls = acc.inCooldown ? 'is-warn' : 'is-ok';
        rows.push(`
          <div class="cmd-ops-row">
            <div class="cmd-ops-row-main">
              <strong>${esc(handle)}</strong>
              <span>${esc(detail)}</span>
            </div>
            <span class="hub-status-pill ${badgeCls}">${esc(badgeText)}</span>
          </div>
        `);
      }
      if (!rows.length) {
        rows.push(`
          <div class="cmd-ops-row">
            <div class="cmd-ops-row-main">
              <strong>Sin cuentas Warmup registradas</strong>
              <span>${esc(accounts.length)} cuenta(s) totales en el panel</span>
            </div>
            <button type="button" class="cmd-chip-btn" data-open-platform="system" data-open-tab="warmup">Configurar</button>
          </div>
        `);
      }
      wuList.innerHTML = rows.join('');
    }

    if (hubState.view === 'platform' && hubState.tab === 'platform-home') {
      renderPlatformHome(hubState.platform);
    }
  }

  function renderOverviewChart() {
    const canvas = el('hubOverviewChart');
    if (!canvas || !window.Chart) return;

    const ksTotal = Number(hubState.kidsShorts?.totalProduced || 0);
    const ksVideos = Array.isArray(hubState.kidsShorts?.videos) ? hubState.kidsShorts.videos.length : 0;
    const ttClips = Array.isArray(hubState.growth?.clips) ? hubState.growth.clips.length : 0;
    const ttPub = Array.isArray(hubState.growth?.publishHistory) ? hubState.growth.publishHistory.length : 0;
    const fbPub = Number(hubState.facebook?.summary?.totalPublished || 0);
    const fbAuto = Number(hubState.facebook?.summary?.activeAutopilots || 0);

    const chartData = {
      labels: ['TikTok', 'YouTube (Kids Shorts)', 'Facebook (Reels)'],
      datasets: [
        {
          label: 'Total Producidos / Publicados',
          data: [ttPub + ttClips, ksTotal, fbPub],
          backgroundColor: ['rgba(255, 45, 85, 0.78)', 'rgba(255, 0, 51, 0.78)', 'rgba(24, 119, 242, 0.78)'],
          borderColor: ['#ff2d55', '#ff3b5c', '#3b82f6'],
          borderWidth: 1.5,
          borderRadius: 8
        },
        {
          label: 'En Lista / Activos',
          data: [ttClips, ksVideos, fbAuto],
          backgroundColor: ['rgba(0, 242, 234, 0.45)', 'rgba(245, 158, 11, 0.5)', 'rgba(56, 189, 248, 0.48)'],
          borderColor: ['#00f2ea', '#f59e0b', '#38bdf8'],
          borderWidth: 1.5,
          borderRadius: 8
        }
      ]
    };

    if (overviewChart) {
      overviewChart.data = chartData;
      overviewChart.update('none');
      return;
    }

    const isLight = document.documentElement.dataset.theme === 'light';
    const legendColor = isLight ? '#334155' : '#cbd5e1';
    const tickColor = isLight ? '#475569' : '#94a3b8';
    const gridColor = isLight ? 'rgba(15, 23, 42, 0.08)' : 'rgba(148, 163, 184, 0.1)';
    const tooltipBg = isLight ? '#ffffff' : '#0f172a';
    const tooltipTitle = isLight ? '#0f172a' : '#f8fafc';
    const tooltipBody = isLight ? '#334155' : '#cbd5e1';

    overviewChart = new window.Chart(canvas.getContext('2d'), {
      type: 'bar',
      data: chartData,
      options: {
        responsive: true,
        maintainAspectRatio: false,
        plugins: {
          legend: {
            position: 'bottom',
            labels: {
              color: legendColor,
              font: { family: '"IBM Plex Sans", sans-serif', size: 12 },
              boxWidth: 12,
              padding: 14
            }
          },
          tooltip: {
            backgroundColor: tooltipBg,
            borderColor: 'rgba(148,163,184,0.3)',
            borderWidth: 1,
            titleColor: tooltipTitle,
            bodyColor: tooltipBody
          }
        },
        scales: {
          x: {
            ticks: { color: legendColor, font: { size: 12 } },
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

  function bindHubEvents() {
    const brand = document.querySelector('.header .brand');
    if (brand) {
      brand.style.cursor = 'pointer';
      brand.title = 'Volver al Inicio (3 Plataformas)';
      brand.addEventListener('click', () => openHome());
      brand.addEventListener('keydown', (e) => {
        if (e.key === 'Enter' || e.key === ' ') {
          e.preventDefault();
          openHome();
        }
      });
    }

    const techToggleBtn = el('sysDetailsToggleBtn');
    const techTray = el('sysTechTray');
    if (techToggleBtn && techTray) {
      techToggleBtn.addEventListener('click', () => {
        const nextOpen = techTray.hasAttribute('hidden');
        if (nextOpen) techTray.removeAttribute('hidden');
        else techTray.setAttribute('hidden', '');
        techToggleBtn.setAttribute('aria-expanded', nextOpen ? 'true' : 'false');
        techToggleBtn.textContent = nextOpen ? 'Servidor ▴' : 'Servidor ▾';
      });
    }

    const chartDrawer = el('hubChartDrawer');
    if (chartDrawer) {
      chartDrawer.addEventListener('toggle', () => {
        if (chartDrawer.open) {
          setTimeout(() => renderOverviewChart(), 40);
        }
      });
    }

    el('mobileSidebarBtn')?.addEventListener('click', () => {
      const isOpen = el('studioShell')?.classList.contains('sidebar-open');
      setMobileSidebar(!isOpen);
    });
    el('mobileSidebarCloseBtn')?.addEventListener('click', () => setMobileSidebar(false, { restoreFocus: true }));
    el('sidebarBackdrop')?.addEventListener('click', () => setMobileSidebar(false, { restoreFocus: true }));
    document.querySelectorAll('#studioSidebar .tab-btn').forEach((btn) => {
      btn.addEventListener('click', () => setMobileSidebar(false));
    });
    initSubtabBars();

    document.addEventListener('toggle', (e) => {
      const det = e.target;
      if (det?.tagName === 'DETAILS' && det.open && (det.classList.contains('adv-drawer') || det.classList.contains('hub-extra-drawer'))) {
        const body = det.querySelector('.adv-drawer-body, .hub-drawer-body');
        if (body) window.Projecto9xMotion?.animateDrawer?.(body);
      }
    }, true);

    document.addEventListener('click', (e) => {
      const backBtn = e.target.closest('[data-hub-home]');
      if (backBtn) {
        e.preventDefault();
        openHome();
        return;
      }

      const openBtn = e.target.closest('[data-open-platform]');
      if (openBtn) {
        e.preventDefault();
        const plat = openBtn.dataset.openPlatform;
        const tab = openBtn.dataset.openTab || null;
        const ksSubview = openBtn.dataset.ksSubview || null;
        openPlatform(plat, tab);
        if (ksSubview && tab === 'kids-shorts') {
          window.Projecto9xKidsShorts?.openSubView?.(ksSubview, { focusHeader: true });
        }
      }
    });

    document.addEventListener('keydown', (e) => {
      if (e.key === 'Escape' && el('studioShell')?.classList.contains('sidebar-open')) {
        setMobileSidebar(false, { restoreFocus: true });
        return;
      }
      if (e.key !== 'Enter' && e.key !== ' ') return;
      const card = e.target.closest('.plat-menu-card[data-open-platform]');
      if (!card || e.target.closest('button')) return;
      e.preventDefault();
      openPlatform(card.dataset.openPlatform, card.dataset.openTab || null);
    });

    window.addEventListener('popstate', () => {
      const route = parseHashRoute();
      if (route.platform === 'home') {
        openHome({ pushHistory: false });
      } else {
        openPlatform(route.platform, route.tab, { pushHistory: false });
      }
    });
  }

  window.Projecto9xHub = {
    init(injectedDeps) {
      deps = { ...deps, ...(injectedDeps || {}) };
      initThemeToggle();
      window.Projecto9xMotion?.bindInteractiveFeedback?.();
      if (!bound) {
        bindHubEvents();
        bound = true;
      }
      const initial = parseHashRoute();
      if (initial.platform === 'home') {
        openHome({ pushHistory: false });
      } else {
        openPlatform(initial.platform, initial.tab, { pushHistory: false });
      }
      hydrateIcons();
    },
    setTheme: applyTheme,
    openHome,
    openPlatform,
    syncTabFromOutside,
    getActivePlatform() {
      return hubState.platform;
    },
    updateData(partial = {}) {
      if (partial.kidsShorts) hubState.kidsShorts = partial.kidsShorts;
      if (partial.facebook) hubState.facebook = partial.facebook;
      if (partial.growth) hubState.growth = partial.growth;
      if (partial.warmup) hubState.warmup = partial.warmup;
      if (partial.analytics) hubState.analytics = partial.analytics;
      if (partial.vpn) hubState.vpn = partial.vpn;
      renderHubMetrics();
      if (hubState.view === 'home' && el('hubChartDrawer')?.open) {
        renderOverviewChart();
      }
    },
    refresh() {
      renderHubMetrics();
      if (hubState.view === 'home' && el('hubChartDrawer')?.open) renderOverviewChart();
      hydrateIcons();
    }
  };

  // Inicializar tema y feedback táctil de inmediato (incluso antes del desbloqueo por PIN)
  initThemeToggle();
  window.Projecto9xMotion?.bindInteractiveFeedback?.();
})();
