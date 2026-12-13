import { describe, it } from 'node:test';
import assert from 'node:assert/strict';
import { EventEmitter } from 'events';
import fs from 'fs';
import os from 'os';
import path from 'path';

import { AccountStore } from '../account_store.js';
import { FacebookReelsStudio } from '../facebook_reels.js';

import {
  assertSafeMediaSourceUrl,
  buildCleanTikTokUploadPayload,
  buildFallbackTikTokPack,
  computeNextRunAt,
  extractYouTubeVideoId,
  formatFunnelBannerText,
  GrowthStudio,
  isWithinActiveHours,
  looksCorruptedOrSpanglish,
  sanitizeTikTokCaptionText,
  sanitizeTikTokHashtags,
  scrubBotTells,
  stripNonBmpForDrawtext
} from '../growth_studio.js';
import { extractYouTubeTarget } from '../youtube_scraper.js';

function createMockStore() {
  let targets = [
    {
      id: 'gt-1',
      handle: 'gamer_cero',
      label: 'Gamer Cero',
      accountId: '',
      niche: 'gaming',
      currentFollowers: 120,
      startFollowers: 0,
      goalFollowers: 1000,
      canGoLive: false,
      promoEnabled: true,
      promoCta: '',
      liveFollowsGained: 0
    },
    {
      id: 'gt-2',
      handle: 'ya_desbloqueada',
      label: 'Ya Live',
      accountId: '',
      niche: 'humor',
      currentFollowers: 1150,
      goalFollowers: 1000,
      canGoLive: true,
      promoEnabled: true,
      liveFollowsGained: 0
    }
  ];
  let funnel = {
    enabled: false,
    template: '🚀 Meta @{handle}: {current}/{goal} seg. (faltan {remaining})',
    includeExistingDonation: true,
    celebrateFollows: true,
    autoRotateSec: 20,
    lastSyncedAt: null
  };

  return {
    listGrowthTargets: () => targets.map((t) => ({ ...t })),
    getGrowthTarget: (id) => targets.find((t) => t.id === id) || null,
    adjustGrowthTargetStats: (idOrHandle, updates = {}) => {
      const gt = targets.find((t) => t.id === idOrHandle || t.handle === idOrHandle);
      if (!gt) return null;
      if (updates.followersDelta) gt.currentFollowers += updates.followersDelta;
      if (updates.liveFollowsDelta) gt.liveFollowsGained += updates.liveFollowsDelta;
      if (updates.followersAbsolute !== undefined) gt.currentFollowers = updates.followersAbsolute;
      if (updates.canGoLive !== undefined) gt.canGoLive = Boolean(updates.canGoLive);
      return { ...gt };
    },
    getGrowthFunnelConfig: () => ({ ...funnel }),
    updateGrowthFunnelConfig: (patch = {}) => {
      funnel = { ...funnel, ...patch };
      return { ...funnel };
    },
    getDonationDefaults: () => ({ text: 'Apoya el directo | Dale Tap Tap' })
  };
}

describe('Projecto 9x — Módulo Growth 0→1K LIVE Unlocker', () => {
  it('valida URLs públicas contra SSRF e inyección de flags y normaliza YouTube Shorts', async () => {
    await assert.rejects(assertSafeMediaSourceUrl('http://127.0.0.1/clip.mp4'), /interna|privada|no permitido/i);
    await assert.rejects(assertSafeMediaSourceUrl('-o /tmp/evil'), /inválida/i);
    await assert.rejects(assertSafeMediaSourceUrl('ftp://1.1.1.1/file.mp4'), /http/i);

    const okUrl = await assertSafeMediaSourceUrl('https://www.youtube.com/shorts/dQw4w9WgXcQ');
    assert.ok(okUrl.startsWith('https://www.youtube.com/shorts/'));
    assert.equal(
      extractYouTubeTarget('https://www.youtube.com/shorts/dQw4w9WgXcQ'),
      'https://www.youtube.com/watch?v=dQw4w9WgXcQ'
    );
  });

  it('genera fallback viral 9:16 libre de engagement-bait y formatea banner dinámico del embudo con {remaining}', () => {
    const pack = buildFallbackTikTokPack({
      sourceTitle: 'Clutch imposible en la última zona #shorts',
      niche: 'gaming',
      targetHandle: '@nueva_gaming'
    });
    assert.ok(pack.hookText.length >= 5);
    assert.equal(pack.caption.includes('@nueva_gaming'), false, 'No debe incluir auto-mención @handle que activa penalización FYP');
    assert.doesNotMatch(pack.caption, /llegar a 1k|activar live|parte 2 en (?:live|vivo)/i);
    assert.doesNotMatch(pack.postText, /#shorts\b/i);
    assert.equal(pack.hashtags.length, 5);
    assert.ok(pack.postText.includes('#fyp'));

    assert.equal(
      sanitizeTikTokCaptionText('Jugada épica @olimpic29 Sigue para llegar a 1K y activar LIVE! #shorts', { handle: 'olimpic29' }),
      'Jugada épica'
    );
    assert.equal(looksCorruptedOrSpanglish('¿QUÉ PASÓ CUANDO EL CAR DE GTA SE CAÍO?', 'es'), true);
    assert.equal(looksCorruptedOrSpanglish('El final de esta partida nadie lo vio venir', 'es'), false);

    const banner = formatFunnelBannerText(
      { handle: 'nueva_gaming', currentFollowers: 350, goalFollowers: 1000 },
      'Meta @{handle}: {current}/{goal} (faltan {remaining})'
    );
    assert.equal(banner, 'Meta @nueva_gaming: 350/1000 (faltan 650)');
  });

  it('sincroniza el embudo hacia streams activos y contabiliza follows en tiempo real', () => {
    const store = createMockStore();
    const alerts = new EventEmitter();
    const updatedCalls = [];
    const manager = {
      listStreams: () => [
        { id: 'live-1', status: 'running' },
        { id: 'live-2', status: 'stopped' }
      ],
      updateDonation: (id, updates) => {
        updatedCalls.push({ id, updates });
        return updates;
      }
    };

    const studio = new GrowthStudio({ store, manager, alerts, vaapiSupported: false });
    const syncRes = studio.syncFunnelToActiveStreams({ forceEnable: true });
    assert.deepEqual(syncRes.appliedStreamIds, ['live-1']);
    assert.equal(syncRes.activeTargetsCount, 1); // Excluye la cuenta que ya tiene canGoLive: true
    assert.ok(updatedCalls[0].updates.text.includes('Meta @gamer_cero: 120/1000 seg. (faltan 880)'));
    assert.ok(updatedCalls[0].updates.text.includes('Apoya el directo'));

    // Evento Webcast FOLLOW hacia la cuenta en campaña
    alerts.emit('tiktok_live_event', {
      streamId: 'live-1',
      target: 'gamer_cero',
      type: 'follow',
      user: 'viewer1'
    });
    const refreshed = store.getGrowthTarget('gt-1');
    assert.equal(refreshed.currentFollowers, 121);
    assert.equal(refreshed.liveFollowsGained, 1);

    studio.destroy();
  });

  it('extrae IDs de YouTube, limpia emojis para drawtext y calcula horarios/ventana de autopilot', () => {
    assert.equal(extractYouTubeVideoId('https://www.youtube.com/watch?v=dQw4w9WgXcQ&t=5s'), 'dQw4w9WgXcQ');
    assert.equal(extractYouTubeVideoId('https://www.youtube.com/shorts/abcDEF12345'), 'abcDEF12345');
    assert.equal(extractYouTubeVideoId('https://youtu.be/xyz98765432'), 'xyz98765432');

    assert.equal(stripNonBmpForDrawtext('🔥 Sigue a @olimpic29 • Parte 2 🚀'), 'Sigue a @olimpic29 • Parte 2');

    assert.equal(isWithinActiveHours(8, 23, new Date('2026-11-19T14:00:00')), true);
    assert.equal(isWithinActiveHours(8, 23, new Date('2026-11-19T05:00:00')), false);
    assert.equal(isWithinActiveHours(22, 4, new Date('2026-11-19T23:30:00')), true);
    assert.equal(isWithinActiveHours(22, 4, new Date('2026-11-19T02:00:00')), true);
    assert.equal(isWithinActiveHours(22, 4, new Date('2026-11-19T12:00:00')), false);

    const now = new Date('2026-11-19T10:00:00');
    const nextSameDay = computeNextRunAt({
      enabled: true,
      videosPerDay: 3,
      minIntervalMin: 120,
      activeHoursStart: 8,
      activeHoursEnd: 23,
      uploadsToday: 1,
      uploadsTodayDate: '2026-11-19',
      lastUploadAt: new Date('2026-11-19T09:30:00').toISOString()
    }, now.getTime());
    assert.ok(nextSameDay);
    assert.equal(new Date(nextSameDay).getHours(), 11);
    assert.equal(new Date(nextSameDay).getMinutes(), 30);

    const nextTomorrow = computeNextRunAt({
      enabled: true,
      videosPerDay: 2,
      minIntervalMin: 60,
      activeHoursStart: 9,
      activeHoursEnd: 23,
      uploadsToday: 2,
      uploadsTodayDate: '2026-11-19',
      lastUploadAt: new Date('2026-11-19T09:30:00').toISOString()
    }, now.getTime());
    assert.ok(nextTomorrow);
    assert.equal(new Date(nextTomorrow).getDate(), 20);
    assert.equal(new Date(nextTomorrow).getHours(), 9);
  });

  it('filtra duplicados en descubrimiento y auto-pausa campaña al alcanzar la meta de seguidores', async () => {
    const store = createMockStore();
    const target = store.getGrowthTarget('gt-1');
    target.autopilot = {
      enabled: true,
      topics: ['gta 5 fails'],
      shortOnly: true,
      pauseOnGoal: true,
      usedSourceIds: ['dup11111111']
    };
    let lastAutopilotPatch = null;
    store.updateGrowthTargetAutopilot = (id, patch) => {
      const gt = store.getGrowthTarget(id);
      gt.autopilot = { ...(gt.autopilot || {}), ...patch };
      lastAutopilotPatch = patch;
      return { ...gt };
    };
    store.syncGrowthTargetFollowersPublic = async (id) => {
      const gt = store.getGrowthTarget(id);
      const prev = gt.currentFollowers;
      gt.currentFollowers = 1005;
      return { ok: true, target: { ...gt }, prevFollowers: prev, delta: 1005 - prev };
    };

    const discovery = {
      searchVideos: async () => ({
        success: true,
        items: [
          { watch_url: 'https://www.youtube.com/watch?v=dup11111111', title: 'Duplicado', views: 999999, duration_sec: 25 },
          { watch_url: 'https://www.youtube.com/shorts/new22222222', title: 'Nuevo Viral', views: 50000, duration_sec: 20 }
        ]
      })
    };

    const studio = new GrowthStudio({
      store,
      manager: { listStreams: () => [] },
      alerts: new EventEmitter(),
      discovery,
      vaapiSupported: false
    });

    const picked = await studio._discoverFreshCandidate(store.getGrowthTarget('gt-1'));
    assert.equal(picked.item.title, 'Nuevo Viral');
    assert.equal(picked.topic, 'gta 5 fails');

    const syncRes = await studio.syncTargetFollowers('gt-1');
    assert.equal(syncRes.ok, true);
    assert.equal(lastAutopilotPatch?.enabled, false);
    assert.equal(lastAutopilotPatch?.status, 'paused_goal');

    studio.destroy();
  });

  it('deleteAccount removes linked growth targets and Facebook pilot campaigns', () => {
    const tmpDir = fs.mkdtempSync(path.join(os.tmpdir(), 'p9x-del-acc-'));
    try {
      const store = new AccountStore({
        configPath: path.join(tmpDir, 'config.json'),
        accountsDir: path.join(tmpDir, 'accounts'),
        disableLegacyMigration: true
      });

      const ttAcc = store.createAccount({
        name: 'TikTok Test',
        platform: 'tiktok',
        authType: 'rtmp',
        username: 'cuenta_borrar',
        rtmpUrl: 'rtmp://push.tiktok.com/live',
        streamKey: 'test-key-12345'
      });
      const ttOther = store.createAccount({
        name: 'TikTok Keep',
        platform: 'tiktok',
        authType: 'rtmp',
        username: 'cuenta_seguir',
        rtmpUrl: 'rtmp://push.tiktok.com/live',
        streamKey: 'test-key-67890'
      });

      const gtById = store.upsertGrowthTarget({
        handle: 'cuenta_borrar_alias',
        accountId: ttAcc.id,
        autopilot: { enabled: true }
      });
      const gtByHandle = store.upsertGrowthTarget({
        handle: 'cuenta_borrar',
        accountId: '',
        autopilot: { enabled: true }
      });
      const gtKeep = store.upsertGrowthTarget({
        handle: 'cuenta_seguir',
        accountId: ttOther.id,
        autopilot: { enabled: true }
      });

      const delRes = store.deleteAccount(ttAcc.id);
      assert.equal(delRes.deleted, true);
      assert.deepEqual(delRes.removedGrowthTargets.sort(), [gtById.id, gtByHandle.id].sort());
      assert.deepEqual(store.listGrowthTargets().map((g) => g.id), [gtKeep.id]);

      const fbAcc = store.createAccount({
        name: 'FB Page Borrar',
        platform: 'facebook',
        authType: 'facebook_api',
        fbPageId: '123456789',
        fbAccessToken: 'EAAtesttoken1234567890abcdef123456'
      });
      const fbKeep = store.createAccount({
        name: 'FB Page Keep',
        platform: 'facebook',
        authType: 'facebook_api',
        fbPageId: '987654321',
        fbAccessToken: 'EAAtesttoken6543210987fedcba654321'
      });

      const fbStudio = new FacebookReelsStudio({
        store,
        statePath: path.join(tmpDir, 'fb_state.json'),
        enableScheduler: false
      });
      const campDel = fbStudio.upsertCampaign({ accountId: fbAcc.id, enabled: true });
      const campKeep = fbStudio.upsertCampaign({ accountId: fbKeep.id, enabled: true });

      const removedFb = fbStudio.deleteCampaignsByAccount(fbAcc.id);
      assert.deepEqual(removedFb, [campDel.id]);
      assert.deepEqual(fbStudio.data.campaigns.map((c) => c.id), [campKeep.id]);
      fbStudio.destroy();
    } finally {
      fs.rmSync(tmpDir, { recursive: true, force: true });
    }
  });

  it('normaliza epic_moments, suspenseLevel y renderEngine en AccountStore autopilot', () => {
    const tmpDir = fs.mkdtempSync(path.join(os.tmpdir(), 'p9x-ap-suspense-'));
    try {
      const store = new AccountStore({
        configPath: path.join(tmpDir, 'config.json'),
        accountsDir: path.join(tmpDir, 'accounts'),
        disableLegacyMigration: true
      });

      const created = store.upsertGrowthTarget({
        handle: 'momentos_epicos_acc',
        autopilot: {
          enabled: false,
          sourceMode: 'epic_moments',
          suspenseLevel: 'extreme',
          renderEngine: 'ffmpeg_fast'
        }
      });
      assert.equal(created.autopilot.sourceMode, 'epic_moments');
      assert.equal(created.autopilot.suspenseLevel, 'extreme');
      assert.equal(created.autopilot.renderEngine, 'ffmpeg_fast');

      // Valores inválidos caen a defaults seguros y válidos se preservan en patch parcial
      const updated = store.updateGrowthTargetAutopilot(created.id, {
        suspenseLevel: 'invalido',
        renderEngine: 'motor_falso'
      });
      assert.equal(updated.autopilot.sourceMode, 'epic_moments');
      assert.equal(updated.autopilot.suspenseLevel, 'high');
      assert.equal(updated.autopilot.renderEngine, 'hybrid_remotion');

      const defaulted = store.upsertGrowthTarget({
        handle: 'novela_default_acc',
        autopilot: { sourceMode: 'desconocido' }
      });
      assert.equal(defaulted.autopilot.sourceMode, 'cdrama_narrated');
      assert.equal(defaulted.autopilot.suspenseLevel, 'high');
      assert.equal(defaulted.autopilot.renderEngine, 'hybrid_remotion');
    } finally {
      fs.rmSync(tmpDir, { recursive: true, force: true });
    }
  });

  it('pre-flight series guard y preferencia de modo funcionan para cdrama_narrated y epic_moments', async () => {
    const tmpDir = fs.mkdtempSync(path.join(os.tmpdir(), 'p9x-series-guard-'));
    try {
      const queuePath = path.join(tmpDir, 'cdrama_series_queue.json');
      fs.writeFileSync(queuePath, JSON.stringify({
        series: [
          { id: 's_story', title: 'Novela A', target_handle: 'cuenta_mixta', status: 'active', mode: 'story_arc' },
          { id: 's_epic', title: 'Podcast Viral', target_handle: 'cuenta_mixta', status: 'queued', mode: 'epic_moments' },
          { id: 's_legacy', title: 'Novela Legacy', target_handle: 'cuenta_legacy', status: 'active' }
        ]
      }));

      const store = new AccountStore({
        configPath: path.join(tmpDir, 'config.json'),
        accountsDir: path.join(tmpDir, 'accounts'),
        disableLegacyMigration: true
      });
      const gtNoSeries = store.upsertGrowthTarget({
        handle: 'cuenta_sin_fuente',
        autopilot: {
          enabled: true,
          sourceMode: 'epic_moments',
          suspenseLevel: 'high',
          renderEngine: 'hybrid_remotion',
          status: 'waiting'
        }
      });

      const studio = new GrowthStudio({
        store,
        manager: { listStreams: () => [] },
        alerts: new EventEmitter(),
        vaapiSupported: false,
        cdramaQueuePath: queuePath
      });

      // Preferencia por modo cuando la cuenta tiene ambos tipos
      assert.equal(studio._findAssignedSeriesForHandle('cuenta_mixta', 'epic_moments')?.id, 's_epic');
      assert.equal(studio._findAssignedSeriesForHandle('cuenta_mixta', 'cdrama_narrated')?.id, 's_story');
      assert.equal(studio._hasAssignedSeriesForHandle('cuenta_mixta', 'epic_moments'), true);

      // Compatibilidad con series legacy sin campo mode
      assert.equal(studio._hasAssignedSeriesForHandle('cuenta_legacy', 'epic_moments'), true);
      assert.equal(studio._findAssignedSeriesForHandle('cuenta_legacy', 'cdrama_narrated')?.id, 's_legacy');

      // Aislamiento entre cuentas cuando hay series con target_handle
      assert.equal(studio._hasAssignedSeriesForHandle('cuenta_sin_fuente', 'epic_moments'), false);

      // Pre-flight guard en _tickAutopilotScheduler pausa en waiting_series sin lanzar error en bucle
      await studio._tickAutopilotScheduler();
      const afterTick = store.getGrowthTarget(gtNoSeries.id);
      assert.equal(afterTick.autopilot.status, 'waiting_series');
      assert.equal(afterTick.autopilot.nextRunAt, null);
      assert.match(afterTick.autopilot.lastError, /Momentos Épicos|asignada/i);

      // getStorageStatus apunta a cdrama_inbox real y devuelve estructura válida
      const storage = studio.getStorageStatus();
      assert.equal(typeof storage.cdrama?.mb, 'number');
      assert.equal(typeof storage.totalMb, 'number');

      studio.destroy();
    } finally {
      fs.rmSync(tmpDir, { recursive: true, force: true });
    }
  });

  it('elimina todos los rastros de bot/IA en captions, hooks, hashtags y playlists sin dañar español natural', () => {
    const FORBIDDEN_RE = /suspenseScore|suspense_score|tensi[oó]n|%|momento\s+[eé]pico\s*#|parte\s+\d+\s*\/\s*\d+|ep\.?\s*\d+\s*\/\s*\d+|remotion|(?<![a-záéíóúñ])(?:ai|ia)(?![a-záéíóúñ])|piloto|autopilot|punto\s+de\s+quiebre|momento\s+decisivo|antes\s*:|contin[uú]a\s+en\s+la\s+parte|historia\s+completa\s+en\s+el\s+perfil|tension[_]?tag/i;

    const dirtyCaption =
      'TENSIÓN CRÍTICA 95% | ANTES: la discusión en la oficina. PUNTO DE QUIEBRE - Momento Épico #4 ' +
      'Parte 3/20 [Remotion] [AI] suspenseScore: 95% Piloto automático — ' +
      'La traición de su familia quedó al descubierto 😱 CONTINÚA EN LA PARTE 4. HISTORIA COMPLETA EN EL PERFIL';

    const cleaned = scrubBotTells(dirtyCaption);
    assert.doesNotMatch(cleaned, FORBIDDEN_RE);
    assert.ok(cleaned.includes('Parte 3'), `Debe conservar "Parte 3" sin el total: ${cleaned}`);
    assert.ok(cleaned.includes('La traición de su familia quedó al descubierto'), `Debe preservar español natural: ${cleaned}`);

    // Español natural con subcadenas "ai"/"ia" (traición, familia, historia, día, baile, caía) intacto
    const natural = 'La historia de la traición de su familia el día del baile nunca caía bien - Parte 2';
    assert.equal(sanitizeTikTokCaptionText(natural, { handle: 'cuenta_demo' }), natural);

    // Hashtags bot filtrados con fallback limpio
    assert.deepEqual(
      sanitizeTikTokHashtags(['#dramachino', '#ai', '#Remotion', '#piloto', '#shorts', '#tension', '#cdrama'], ['#fallback'], 5),
      ['#dramachino', '#cdrama']
    );
    assert.deepEqual(
      sanitizeTikTokHashtags(['#ai', '#ia', '#remotion', '#shorts'], ['#dramachino', '#parati'], 4),
      ['#dramachino', '#parati']
    );

    // Fallback pack limpia sourceTitle contaminado con señales de bot
    const pack = buildFallbackTikTokPack({
      sourceTitle: 'TENSIÓN 92% | Momento Épico #7 Parte 2/15 [Remotion] [AI] Piloto — Venganza inesperada',
      niche: 'entretenimiento',
      targetHandle: '@cuenta_demo'
    });
    assert.doesNotMatch(pack.hookText, FORBIDDEN_RE);
    assert.doesNotMatch(pack.caption, FORBIDDEN_RE);
    assert.doesNotMatch(pack.postText, FORBIDDEN_RE);
    assert.ok(pack.caption.includes('Venganza inesperada'));

    // Payload limpio omite playlist si el título original era puro boilerplate de bot
    const pureBotPlaylist = buildCleanTikTokUploadPayload({
      postText: 'Momento Épico #2 | Tensión 88% — Nadie esperaba esto - Ep. 2/12\n\n#dramachino #ai #remotion',
      seriesTitle: 'Momento Épico #2 [Remotion] [AI]'
    }, { handle: 'cuenta_demo' });
    assert.doesNotMatch(pureBotPlaylist.caption, FORBIDDEN_RE);
    assert.ok(pureBotPlaylist.caption.includes('Ep. 2'));
    assert.ok(pureBotPlaylist.caption.includes('#dramachino'));
    assert.equal(pureBotPlaylist.playlistName, '');
  });

  it('uploadClipToTikTok envía descripción y playlist 100% libres de bot tells mientras preserva metadatos internos del dashboard', async () => {
    const tmpDir = fs.mkdtempSync(path.join(os.tmpdir(), 'p9x-upload-clean-'));
    const clipsDir = path.join(path.dirname(new URL(import.meta.url).pathname), '..', 'growth_clips');
    const dummyMp4Name = `tmp_test_antibot_${Date.now().toString(36)}.mp4`;
    const dummyMp4Path = path.join(clipsDir, dummyMp4Name);
    const dummyCookiesPath = path.join(tmpDir, 'cookies.json');

    try {
      fs.mkdirSync(clipsDir, { recursive: true });
      fs.writeFileSync(dummyMp4Path, Buffer.from('00000018ftypmp42', 'utf-8'));
      fs.writeFileSync(dummyCookiesPath, JSON.stringify([{ name: 'sessionid', value: 'test' }]));

      const store = createMockStore();
      store.getAccountRaw = (id) => (id === 'acc-tt-1'
        ? { id: 'acc-tt-1', name: 'Cuenta Novelas', platform: 'tiktok', authType: 'cookies', username: 'novelas_clean', cookiesAbsPath: dummyCookiesPath }
        : null);

      let capturedArgs = [];
      let capturedCaptionFileText = '';
      const mockRunner = async (args) => {
        capturedArgs = args.slice();
        const capIdx = args.indexOf('--caption-file');
        if (capIdx !== -1 && args[capIdx + 1]) {
          capturedCaptionFileText = fs.readFileSync(args[capIdx + 1], 'utf-8');
        }
        return { stdout: JSON.stringify({ ok: true, dry_run: true, elapsed_sec: 1.2 }), stderr: '' };
      };

      const studio = new GrowthStudio({
        store,
        manager: { listStreams: () => [] },
        alerts: new EventEmitter(),
        tiktokRunner: mockRunner,
        vpnTikTokRunner: mockRunner,
        tiktokDirectRunner: mockRunner,
        vaapiSupported: false
      });
      // Evitar tocar growth_clips/clips_index.json de producción en test unitario
      studio._saveClipsIndex = () => {};

      const clip = {
        id: 'clip_antibot_1',
        filename: dummyMp4Name,
        targetId: 'gt-1',
        targetHandle: 'novelas_clean',
        seriesTitle: 'La Cosecha de la Traición | Parte 1/20 | Tensión 91% [Remotion]',
        hookText: 'NO SABÍAN QUIÉN ERA ELLA',
        caption: 'TENSIÓN 91% | PUNTO DE QUIEBRE | ANTES: la humillación. Ella mostró el contrato real 😱 - Parte 4/20 [AI] Piloto',
        hashtags: ['#dramachino', '#cdrama', '#ai', '#remotion'],
        postText:
          'TENSIÓN 91% | PUNTO DE QUIEBRE | ANTES: la humillación. Ella mostró el contrato real 😱 - Parte 4/20 [AI] Piloto\n\n' +
          '#dramachino #cdrama #ai #remotion #piloto',
        suspenseScore: 91,
        momentType: 'climax',
        storyBeat: 'La protagonista revela el documento notarial frente a la junta.',
        renderEngine: 'hybrid_remotion',
        remotionUsed: true,
        posted: false,
        uploadStatus: 'pending'
      };
      studio.clips = [clip];

      const res = await studio.uploadClipToTikTok(clip.id, { accountId: 'acc-tt-1', dryRun: true });
      assert.equal(res.ok, true);

      const titleIdx = capturedArgs.indexOf('--title');
      const sentPlaylist = titleIdx !== -1 ? capturedArgs[titleIdx + 1] : '';
      const FORBIDDEN_RE = /suspenseScore|tensi[oó]n|%|momento\s+[eé]pico\s*#|parte\s+\d+\s*\/\s*\d+|remotion|(?<![a-záéíóúñ])(?:ai|ia)(?![a-záéíóúñ])|piloto|punto\s+de\s+quiebre|momento\s+decisivo|antes\s*:|contin[uú]a\s+en\s+la\s+parte|historia\s+completa\s+en\s+el\s+perfil/i;

      assert.doesNotMatch(capturedCaptionFileText, FORBIDDEN_RE, `Descripción subida contiene bot tells: ${capturedCaptionFileText}`);
      assert.ok(capturedCaptionFileText.includes('Ella mostró el contrato real'));
      assert.ok(capturedCaptionFileText.includes('Parte 4'));
      assert.ok(capturedCaptionFileText.includes('#dramachino'));
      assert.ok(capturedCaptionFileText.includes('#cdrama'));

      assert.doesNotMatch(sentPlaylist, FORBIDDEN_RE, `Playlist contiene bot tells: ${sentPlaylist}`);
      assert.equal(sentPlaylist, 'La Cosecha de la Traición | Parte 1');

      // Los metadatos internos siguen disponibles en el store del dashboard
      const stored = studio.listClips().find((c) => c.id === clip.id);
      assert.equal(stored.suspenseScore, 91);
      assert.equal(stored.momentType, 'climax');
      assert.equal(stored.storyBeat, 'La protagonista revela el documento notarial frente a la junta.');
      assert.equal(stored.renderEngine, 'hybrid_remotion');
      assert.equal(stored.remotionUsed, true);

      studio.destroy();
    } finally {
      try { if (fs.existsSync(dummyMp4Path)) fs.unlinkSync(dummyMp4Path); } catch {}
      fs.rmSync(tmpDir, { recursive: true, force: true });
    }
  });
});
