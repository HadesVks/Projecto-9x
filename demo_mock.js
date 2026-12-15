/* Projecto-9x Static Preview Mock (temporary gh-pages review only — zero real server data) */
(function () {
  const CATALOG = {"qualityProfiles": {"480p30": {"label": "480p 30fps (Máxima Fluidez / Bajo Ancho)", "width": 480, "height": 854, "w16": 854, "h16": 480, "fps": 30, "gop": 60, "bitrate": "1500k", "bufsize": "3000k", "fontSize": 18, "fontSize16": 18, "boxPad": 10, "wrapChars": 30, "wrapChars16": 54}, "720p30": {"label": "720p 30fps (Ideal Multi-Stream)", "width": 720, "height": 1280, "w16": 1280, "h16": 720, "fps": 30, "gop": 60, "bitrate": "2800k", "bufsize": "5600k", "fontSize": 24, "fontSize16": 22, "boxPad": 14, "wrapChars": 34, "wrapChars16": 62}, "1080p30": {"label": "1080p 30fps (Alta Calidad)", "width": 1080, "height": 1920, "w16": 1920, "h16": 1080, "fps": 30, "gop": 60, "bitrate": "4500k", "bufsize": "9000k", "fontSize": 32, "fontSize16": 30, "boxPad": 18, "wrapChars": 36, "wrapChars16": 68}, "1080p60": {"label": "1080p 60fps (Fluidez Máxima)", "width": 1080, "height": 1920, "w16": 1920, "h16": 1080, "fps": 60, "gop": 120, "bitrate": "6000k", "bufsize": "12000k", "fontSize": 32, "fontSize16": 30, "boxPad": 18, "wrapChars": 36, "wrapChars16": 68}}, "donationStyles": {"dark": {"label": "Oscuro Clásico", "fontcolor": "white", "boxcolor": "black@0.76", "borderw": 0, "bordercolor": "black@0"}, "tiktok": {"label": "Neón TikTok", "fontcolor": "0x00f2fe", "boxcolor": "0x0f172a@0.86", "borderw": 2, "bordercolor": "0xff0050@0.88"}, "gold": {"label": "Dorado VIP", "fontcolor": "0xffd54f", "boxcolor": "0x1e1400@0.86", "borderw": 2, "bordercolor": "0xd97706@0.88"}, "alert": {"label": "Alerta Roja", "fontcolor": "white", "boxcolor": "0x7f1d1d@0.88", "borderw": 2, "bordercolor": "0xff3366@0.9"}}, "tiktokTopics": [{"id": "5", "label": "Gaming (5)"}, {"id": "42", "label": "Charla / Entretenimiento (42)"}, {"id": "6", "label": "Música (6)"}, {"id": "3", "label": "Baile / Dance (3)"}, {"id": "13", "label": "Deportes / Fitness (13)"}, {"id": "4", "label": "Comida / Food (4)"}, {"id": "45", "label": "Educación (45)"}], "danceStyles": [{"id": "faction_war", "label": "Teatro de Guerra 3D: Búnkeres, Jets & Contadores (GPU 3D)", "badge": "Táctico Top"}, {"id": "arena_royale", "label": "Batalla Campal 3D: Tanques & Colosos PvP (GPU 3D)", "badge": "PvP 3D"}, {"id": "king_duel", "label": "Asedio a la Fortaleza 3D: Rey vs Oleadas (1vN)", "badge": "Duelos Racha"}, {"id": "spinner_clash", "label": "Beyblade Xtreme 3D: 5 Estadios + Burst Finish (GPU 3D)", "badge": "Beyblade X"}, {"id": "club_plaza", "label": "Pista 3D VIP & Trono del Rey (Escudo 30s + DJ)", "badge": "VIP Club"}, {"id": "goku_live", "label": "Goku Interactivo Anime: Saluda al Entrar & Habla con el Chat IA", "badge": "Goku IA"}, {"id": "vtuber_flow", "label": "VTuber IA Realista (Google Flow / Veo 3): Video-Estados + Chat IA", "badge": "VTuber IA"}]};
  const NOW = new Date().toISOString();
  const PLUS_2H = new Date(Date.now() + 2 * 3600 * 1000).toISOString();

  const DEMO_ACCOUNTS = [
    {
      id: "acc-demo-tt-1",
      name: "Demo TikTok Principal",
      platform: "tiktok",
      handle: "demo_creator_9x",
      tiktokHandle: "demo_creator_9x",
      enabled: true,
      hasCookies: true,
      hasStreamKey: true,
      useVpn: true,
      followers: 18420,
      extra: {}
    },
    {
      id: "acc-demo-yt-1",
      name: "Demo YouTube Shorts",
      platform: "youtube",
      handle: "@DemoShorts9X",
      enabled: true,
      hasOAuth: true,
      hasStreamKey: true,
      followers: 42900,
      extra: {}
    },
    {
      id: "acc-demo-fb-1",
      name: "Demo Facebook Reels",
      platform: "facebook",
      handle: "DemoReels9X",
      enabled: true,
      followers: 12350,
      extra: {}
    }
  ];

  const DEMO_ALERTS_CONFIG = {
    enabled: true,
    volume: 0.75,
    durationSec: 5,
    position: "top-center",
    theme: "neon",
    gifs: [],
    sounds: ["chime_demo.mp3"],
    rules: []
  };

  const DEMO_WARMUP = {
    ok: true,
    enabled: true,
    activeHoursStart: 8,
    activeHoursEnd: 23,
    minIntervalMin: 180,
    jitterMin: 45,
    activeSession: null,
    accounts: [
      {
        accountId: "acc-demo-tt-1",
        handle: "demo_creator_9x",
        name: "Demo TikTok Principal",
        enabled: true,
        intensity: "light",
        niche: "general",
        useVpn: true,
        sessionsToday: 2,
        sessionsPerDay: 4,
        videosWatched: 14,
        likesGiven: 3,
        commentsPosted: 1,
        searchesDone: 2,
        avgWatchSec: 14.5,
        totalSessions: 24,
        lastStatus: "ok",
        lastError: "",
        inCooldown: false,
        cooldownUntil: null,
        cooldownReason: "",
        lastRunAt: NOW,
        nextRunAt: PLUS_2H
      }
    ],
    logs: [
      {
        id: "demo-log-1",
        ts: NOW,
        level: "success",
        accountId: "acc-demo-tt-1",
        handle: "demo_creator_9x",
        message: "Warm-up OK (Demo, light): 7 videos (avg 14.5s), 2 likes, 1 búsqueda."
      }
    ]
  };

  const DEMO_SAFETY = {
    ok: true,
    accounts: [
      {
        accountId: "acc-demo-tt-1",
        handle: "demo_creator_9x",
        name: "Demo TikTok Principal",
        status: "clean",
        score: 96,
        scoreMax: 100,
        scoreAvailable: true,
        scoreTier: "Excelente",
        activeCount: 0,
        historyCount: 0,
        activeViolations: [],
        historyViolations: [],
        checkedAt: NOW
      }
    ],
    byAccount: {},
    totalActiveViolations: 0,
    primaryScore: 96,
    alertsLog: []
  };

  const DEMO_VOICE_VOICES = {
    ok: true,
    online: true,
    cloningReady: true,
    engine: "dual",
    voices: [
      { slug: "es_demo_narrator", name: "Narrador ES (Piper Demo)", language: "es", engine: "piper", builtin: true },
      { slug: "en_demo_host", name: "Co-Host EN (Piper Demo)", language: "en", engine: "piper", builtin: true },
      { slug: "demo_clone_1", name: "Voz Clonada Demo (Qwen3)", language: "es", engine: "qwen", builtin: false }
    ]
  };

  const DEMO_BOOTSTRAP = {
    ok: true,
    demo: true,
    version: "3.0.0-rust-preview",
    qualityProfiles: CATALOG.qualityProfiles || [],
    donationStyles: CATALOG.donationStyles || [],
    tiktokTopics: CATALOG.tiktokTopics || [],
    danceStyles: CATALOG.danceStyles || [],
    accounts: DEMO_ACCOUNTS,
    savedPresets: [],
    presets: [],
    donationDefaults: {},
    streams: [],
    monitors: [],
    radarCreators: [],
    radar: [],
    schedules: [],
    liveSchedules: [],
    safety: DEMO_SAFETY,
    analytics: {
      ok: true,
      sessions: [],
      totals: { streams: 12, hours: 18.5, peakViewers: 430, totalGifts: 89 }
    },
    alerts: {
      connected: false,
      platform: null,
      recent: [],
      active: null
    },
    alertsStatus: { connected: false, recent: [], active: null },
    alertsConfig: DEMO_ALERTS_CONFIG,
    alertSounds: ["chime_demo.mp3"],
    danceMusic: [],
    roblox: {
      connected: false,
      live: false,
      stageId: "neon_arena",
      shieldActive: false,
      config: { serverHost: "127.0.0.1", ingestPort: 19550, stageId: "neon_arena" },
      events: []
    },
    robloxState: { connected: false, live: false, stageId: "neon_arena" },
    robloxBridgeKey: "demo-preview-key-000000000000",
    robloxIngest: { listening: false, connected: false, fps: 0, bitrateKbps: 0 },
    tts: {
      enabled: false,
      voice: "es_demo_narrator",
      engine: "piper",
      language: "es",
      online: true,
      history: []
    },
    warmup: DEMO_WARMUP,
    growth: {
      ok: true,
      globalPaused: false,
      targets: [
        {
          id: "demo-target-1",
          accountId: "acc-demo-tt-1",
          name: "Campaña Demo C-Drama",
          handle: "demo_creator_9x",
          niche: "cdrama",
          followers: 18420,
          followersGoal: 25000,
          autopilot: { enabled: false, status: "idle", postsPerDay: 2 }
        }
      ],
      cdramaSeries: [],
      clips: [],
      funnel: { views: 84200, likes: 6320, comments: 412, shares: 295 }
    },
    facebook: {
      ok: true,
      oauthConfigured: false,
      campaigns: [],
      clips: []
    },
    kidsShorts: {
      ok: true,
      available: true,
      running: false,
      channels: [
        { id: "demo-ch-1", name: "Canal Demo Kids", connected: true, videosCount: 14 }
      ],
      videos: [],
      settings: { llmTimeout: 60, useLlm: true },
      analytics: { views: 31500, subscribers: 1240, videos: 14 }
    },
    remotion: {
      ok: true,
      running: false,
      jobs: [],
      templates: ["quiz_arcade", "odd_one_out", "story_vertical"]
    },
    vpn: {
      ok: true,
      success: true,
      tunUp: true,
      serviceActive: true,
      serviceState: "active",
      serviceSubState: "running",
      activeProfileId: "demo-us-node",
      tunIp: "10.99.0.2",
      profiles: [{ id: "demo-us-node", name: "Demo VPN Node (US)" }]
    },
    vpnWatchdog: { enabled: true, healthy: true, failoverCount: 0 },
    lastConfig: {},
    pinEnabled: false,
    useTikTokVpn: true,
    system: {
      cpuPercent: 18.4,
      memUsedMb: 2850,
      memTotalMb: 7880,
      swapUsedMb: 120,
      uptimeSec: 86420,
      vaapiSupported: true,
      rapidApiQuota: { remaining: 480, limit: 500 },
      network: { rxKbps: 120, txKbps: 45 },
      activeStreams: 0
    }
  };

  function jsonResponse(data, status) {
    return new Response(JSON.stringify(data), {
      status: status || 200,
      headers: { "Content-Type": "application/json; charset=utf-8" }
    });
  }

  const origFetch = window.fetch.bind(window);
  window.fetch = function (input, init) {
    const rawUrl = typeof input === "string" ? input : (input && input.url ? input.url : "");
    let path = rawUrl;
    try {
      const u = new URL(rawUrl, window.location.href);
      path = u.pathname;
    } catch (_) {}

    const method = ((init && init.method) || "GET").toUpperCase();

    if (path.startsWith("/api/")) {
      if (path === "/api/auth/status") {
        return Promise.resolve(jsonResponse({ ok: true, authenticated: true, pinEnabled: false, demo: true }));
      }
      if (path === "/api/bootstrap") {
        return Promise.resolve(jsonResponse(DEMO_BOOTSTRAP));
      }
      if (path === "/api/warmup/status") {
        return Promise.resolve(jsonResponse(DEMO_WARMUP));
      }
      if (path === "/api/voice-studio/voices") {
        return Promise.resolve(jsonResponse(DEMO_VOICE_VOICES));
      }
      if (path === "/api/vtuber/profiles") {
        return Promise.resolve(jsonResponse({ ok: true, profiles: [] }));
      }
      if (path === "/api/kids-shorts/state") {
        return Promise.resolve(jsonResponse(DEMO_BOOTSTRAP.kidsShorts));
      }
      if (path === "/api/kids-shorts/analytics") {
        return Promise.resolve(jsonResponse({ ok: true, analytics: DEMO_BOOTSTRAP.kidsShorts.analytics }));
      }
      if (path === "/api/kids-shorts/remotion/state") {
        return Promise.resolve(jsonResponse(DEMO_BOOTSTRAP.remotion));
      }
      if (path === "/api/kids-shorts/trending-characters") {
        return Promise.resolve(jsonResponse({ ok: true, characters: [] }));
      }
      if (path === "/api/vpn/status" || path === "/api/vpn/profiles") {
        return Promise.resolve(jsonResponse(DEMO_BOOTSTRAP.vpn));
      }
      if (path === "/api/vpn/logs") {
        return Promise.resolve(jsonResponse({ ok: true, logs: ["[demo] VPN conectado en nodo de muestra"] }));
      }
      if (path === "/api/growth/targets") {
        return Promise.resolve(jsonResponse({ ok: true, targets: DEMO_BOOTSTRAP.growth.targets }));
      }
      if (path === "/api/growth/cdrama/series") {
        return Promise.resolve(jsonResponse({ ok: true, series: [], ingesting: false }));
      }
      if (path === "/api/growth/funnel") {
        return Promise.resolve(jsonResponse({ ok: true, funnel: DEMO_BOOTSTRAP.growth.funnel }));
      }
      if (path === "/api/facebook/campaigns") {
        return Promise.resolve(jsonResponse(DEMO_BOOTSTRAP.facebook));
      }
      if (path === "/api/safety/check" || path.startsWith("/api/safety/")) {
        return Promise.resolve(jsonResponse(DEMO_SAFETY));
      }
      if (path === "/api/alerts" || path === "/api/alerts/config") {
        return Promise.resolve(jsonResponse({ ok: true, config: DEMO_ALERTS_CONFIG, alerts: DEMO_BOOTSTRAP.alerts }));
      }
      if (path === "/api/alerts/gifs") {
        return Promise.resolve(jsonResponse({ ok: true, gifs: [] }));
      }
      if (path === "/api/alerts/sounds") {
        return Promise.resolve(jsonResponse({ ok: true, sounds: DEMO_BOOTSTRAP.alertSounds, config: DEMO_ALERTS_CONFIG }));
      }
      if (path === "/api/analytics/live") {
        return Promise.resolve(jsonResponse(DEMO_BOOTSTRAP.analytics));
      }
      if (path === "/api/accounts") {
        return Promise.resolve(jsonResponse({ ok: true, accounts: DEMO_ACCOUNTS }));
      }
      if (path === "/api/streams") {
        return Promise.resolve(jsonResponse({ ok: true, streams: [] }));
      }
      if (path === "/api/monitors") {
        return Promise.resolve(jsonResponse({ ok: true, monitors: [] }));
      }
      if (path === "/api/schedules") {
        return Promise.resolve(jsonResponse({ ok: true, schedules: [] }));
      }
      if (path === "/api/discovery/radar") {
        return Promise.resolve(jsonResponse({ ok: true, radar: [] }));
      }
      if (path === "/api/dance-party/music") {
        return Promise.resolve(jsonResponse({ ok: true, tracks: DEMO_BOOTSTRAP.danceMusic }));
      }
      if (path === "/api/tts/config") {
        return Promise.resolve(jsonResponse({ ok: true, tts: DEMO_BOOTSTRAP.tts }));
      }
      return Promise.resolve(jsonResponse({
        ok: true,
        success: true,
        demo: true,
        message: method === "GET"
          ? "Datos de vista previa estática"
          : "Acción simulada en vista previa estática (GitHub Pages)"
      }));
    }

    return origFetch(input, init);
  };

  class DemoEventSource {
    constructor(url) {
      this.url = url;
      this.readyState = 1;
      this._listeners = {};
      setTimeout(() => {
        if (typeof this.onopen === "function") this.onopen(new Event("open"));
        if (String(url).includes("overlay")) {
          this._emit("overlay_init", {
            ok: true,
            config: DEMO_ALERTS_CONFIG,
            overlayConfig: DEMO_ALERTS_CONFIG,
            active: null
          });
        } else {
          this._emit("init", DEMO_BOOTSTRAP);
        }
      }, 40);
    }
    addEventListener(type, fn) {
      (this._listeners[type] = this._listeners[type] || []).push(fn);
    }
    removeEventListener(type, fn) {
      if (!this._listeners[type]) return;
      this._listeners[type] = this._listeners[type].filter((f) => f !== fn);
    }
    _emit(type, data) {
      const ev = new MessageEvent(type, { data: JSON.stringify(data) });
      (this._listeners[type] || []).forEach((fn) => {
        try { fn(ev); } catch (_) {}
      });
    }
    close() {
      this.readyState = 2;
    }
  }
  window.EventSource = DemoEventSource;

  document.addEventListener("DOMContentLoaded", () => {
    if (window.location.pathname.includes("overlay")) return;
    const bar = document.createElement("div");
    bar.id = "p9xDemoPreviewBanner";
    bar.style.cssText = "position:fixed;bottom:12px;right:12px;z-index:99999;background:#111827;color:#e5e7eb;border:1px solid #374151;border-radius:8px;padding:6px 10px;font:12px/1.3 'IBM Plex Sans',system-ui,sans-serif;box-shadow:0 4px 14px rgba(0,0,0,.35);display:flex;align-items:center;gap:8px;";
    bar.innerHTML = '<span>Vista previa estática (GitHub Pages · datos demo)</span><button type="button" aria-label="Cerrar aviso" style="background:none;border:none;color:#9ca3af;cursor:pointer;font-size:14px;line-height:1;">×</button>';
    bar.querySelector("button").addEventListener("click", () => bar.remove());
    document.body.appendChild(bar);
  });
})();
