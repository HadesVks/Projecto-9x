import { describe, it } from 'node:test';
import assert from 'node:assert/strict';
import { EventEmitter } from 'events';
import fs from 'fs';
import os from 'os';
import path from 'path';

import { AccountStore } from '../account_store.js';
import { computeGrowthAnalytics, GrowthStudio } from '../growth_studio.js';
import { LiveAnalyticsStore } from '../live_analytics.js';
import { isWithinScheduleWindow, LiveScheduler } from '../live_scheduler.js';
import { LiveTtsCoHost, renderTtsTemplate } from '../tts_cohost.js';
import { StreamInstance, StreamManager, TIKTOK_TOPICS, validateTikTokPolicyCompliance } from '../stream_engine.js';
import { AlertEngine, formatAlertCaption } from '../alert_engine.js';
import { SafetyMonitor } from '../safety_monitor.js';
import { VpnManager } from '../vpn_manager.js';

describe('Projecto 9x Pro — Growth Pro, TTS Co-Host, Analítica LIVE, Scheduler y Simulcast', () => {
  it('calcula analítica de crecimiento (velocidad + ETA) y respeta cola manual + filtros de exclusión', async () => {
    const now = Date.now();
    const target = {
      id: 'gt-pro',
      handle: 'cuenta_pro',
      currentFollowers: 200,
      startFollowers: 100,
      goalFollowers: 1000,
      followerHistory: [
        { ts: new Date(now - 2 * 86400000).toISOString(), followers: 100, likes: 10, videos: 2 },
        { ts: new Date(now).toISOString(), followers: 200, likes: 50, videos: 6 }
      ],
      autopilot: {
        topics: ['gta 5 fails'],
        excludeKeywords: ['trailer', 'podcast'],
        minViews: 10000,
        manualQueue: ['https://www.youtube.com/shorts/abc12345678'],
        usedSourceIds: []
      }
    };
    const an = computeGrowthAnalytics(target, [
      { targetId: 'gt-pro', topic: 'gta 5 fails', publishedAt: new Date(now - 3600000).toISOString() }
    ]);
    assert.equal(an.gainedTotal, 100);
    assert.equal(an.followersPerDay, 50);
    assert.equal(an.etaDays, 16);
    assert.equal(an.uploadsLast7d, 1);

    let queueSaved = null;
    const mockStore = {
      listGrowthTargets: () => [target],
      getGrowthTarget: () => target,
      updateGrowthTargetAutopilot: (_id, patch) => {
        if (patch.manualQueue) queueSaved = patch.manualQueue;
        target.autopilot = { ...target.autopilot, ...patch };
        return target;
      },
      getGrowthFunnelConfig: () => ({ enabled: false })
    };
    const discovery = {
      searchVideos: async () => ({
        success: true,
        items: [
          { watch_url: 'https://www.youtube.com/watch?v=blk11111111', title: 'GTA 6 Trailer Oficial', views: 500000, duration_sec: 30 },
          { watch_url: 'https://www.youtube.com/watch?v=low22222222', title: 'Clip random', views: 500, duration_sec: 20 },
          { watch_url: 'https://www.youtube.com/watch?v=win33333333', title: 'Jugada épica viral', views: 95000, duration_sec: 22 }
        ]
      })
    };

    const studio = new GrowthStudio({
      store: mockStore,
      manager: { listStreams: () => [] },
      alerts: new EventEmitter(),
      discovery
    });

    // 1. Prioriza cola manual
    const first = await studio._discoverFreshCandidate(target);
    assert.equal(first.topic, 'Cola manual');
    assert.equal(first.item.watch_url, 'https://www.youtube.com/shorts/abc12345678');
    assert.deepEqual(queueSaved, []);

    // 2. Filtra excludeKeywords y minViews al pasar a temas
    const second = await studio._discoverFreshCandidate(target);
    assert.equal(second.item.title, 'Jugada épica viral');
    studio.destroy();
  });

  it('persiste analítica histórica de sesiones LIVE, monetización, Hall of Fame y CSV', () => {
    const tmpFile = path.join(os.tmpdir(), `p9x_an_${Date.now()}.json`);
    const manager = new EventEmitter();
    const analytics = new LiveAnalyticsStore({ manager, filePath: tmpFile, enableAutoFlush: false });

    manager.emit('stream_status', {
      id: 'live-1',
      status: 'running',
      account: { id: 'acc-1', name: 'Principal', platform: 'tiktok', username: 'hadess888' },
      config: { mode: 'dance_party', tiktokTitle: 'Fiesta 3D', extraAccountIds: ['acc-yt'] },
      stats: { uptimeSeconds: 120 },
      monetization: { totalCoins: 400, totalGifts: 5, totalLikes: 900, totalFollows: 14, peakViewers: 85, topGifters: [{ user: 'alice', coins: 300 }, { user: 'bob', coins: 100 }] }
    });
    manager.emit('stream_status', { id: 'live-1', status: 'stopped' });

    const sum = analytics.getSummary();
    assert.equal(sum.allTime.sessions, 1);
    assert.equal(sum.allTime.coins, 400);
    assert.equal(sum.allTime.usd, 2);
    assert.equal(sum.allTime.peakViewers, 85);
    assert.equal(sum.hallOfFame[0].user, 'alice');
    assert.equal(sum.recentSessions[0].simulcastCount, 1);

    const csv = analytics.exportCsv();
    assert.ok(csv.includes('Principal') && csv.includes('400'));

    // Recargar desde disco
    analytics.destroy();
    const reloaded = new LiveAnalyticsStore({ manager: new EventEmitter(), filePath: tmpFile, enableAutoFlush: false });
    assert.equal(reloaded.getSummary().allTime.coins, 400);
    reloaded.destroy();
    try { fs.unlinkSync(tmpFile); } catch {}
  });

  it('evalúa horarios diurnos/nocturnos y arranca/detiene directos en LiveScheduler', async () => {
    assert.equal(isWithinScheduleWindow('18:00', '23:00', [4], new Date('2026-11-19T20:00:00')), true);
    assert.equal(isWithinScheduleWindow('18:00', '23:00', [4], new Date('2026-11-19T17:59:00')), false);
    // Ventana nocturna que cruza medianoche (Jueves 22:00 -> Viernes 02:00)
    assert.equal(isWithinScheduleWindow('22:00', '02:00', [4], new Date('2026-11-20T01:30:00')), true);
    assert.equal(isWithinScheduleWindow('22:00', '02:00', [4], new Date('2026-11-20T02:30:00')), false);

    let sched = {
      id: 'sched-1',
      name: 'Noche 3D',
      enabled: true,
      accountId: 'acc-1',
      extraAccountIds: [],
      mode: 'dance_party',
      quality: '1080p30',
      startTime: '18:00',
      endTime: '23:00',
      daysOfWeek: [0, 1, 2, 3, 4, 5, 6],
      activeStreamId: null
    };
    const started = [];
    const stopped = [];
    const activeStreams = [];
    const store = {
      listLiveSchedules: () => [{ ...sched }],
      upsertLiveSchedule: (patch) => { sched = { ...sched, ...patch }; return sched; },
      getAccountRaw: () => ({ id: 'acc-1', name: 'Principal', platform: 'tiktok' }),
      getDonationDefaults: () => ({ enabled: false })
    };
    const manager = {
      listStreams: () => activeStreams,
      createAndStartStream: async (cfg) => {
        started.push(cfg);
        const s = { id: 'live-99', status: 'running', account: { id: 'acc-1' } };
        activeStreams.push(s);
        return s;
      },
      stopStream: async (id) => {
        stopped.push(id);
        activeStreams.length = 0;
      }
    };

    const scheduler = new LiveScheduler({ store, manager, enableLoop: false });
    await scheduler.tick(new Date('2026-11-19T19:00:00'));
    assert.equal(started.length, 1);
    assert.equal(sched.activeStreamId, 'live-99');

    await scheduler.tick(new Date('2026-11-19T23:15:00'));
    assert.deepEqual(stopped, ['live-99']);
    assert.equal(sched.activeStreamId, null);
    scheduler.destroy();
  });

  it('filtra eventos/palabras bloqueadas en LiveTtsCoHost y construye Simulcast -f tee válido', () => {
    assert.equal(
      renderTtsTemplate('Gracias {user} por {gift} ({coins})', { user: 'Juan', gift: 'Rosa', coins: 5 }),
      'Gracias Juan por Rosa (5)'
    );

    const alerts = new EventEmitter();
    const enqueued = [];
    const tts = new LiveTtsCoHost({
      store: {
        getTtsConfig: () => ({
          enabled: true,
          speakGifts: true,
          minGiftCoins: 10,
          speakFollows: false,
          speakChatCommand: '!di',
          speakAllChat: false,
          blockedWords: ['spam'],
          giftTemplate: 'Gracias {user} por {gift}',
          chatTemplate: '{user} dice {text}'
        })
      },
      manager: null,
      alerts
    });
    tts.enqueueSpeak = (item) => { enqueued.push(item); return true; };

    alerts.emit('tiktok_live_event', { type: 'gift', user: 'u1', giftName: 'Rosa', coins: 1, repeatCount: 1 });
    alerts.emit('tiktok_live_event', { type: 'gift', user: 'u2', giftName: 'León', coins: 50, repeatCount: 1 });
    alerts.emit('chat_message', { user: 'u3', text: 'hola sin comando' });
    alerts.emit('chat_message', { user: 'u4', text: '!di esto tiene spam malo' });
    alerts.emit('chat_message', { user: 'u5', text: '!di saludos al live' });

    assert.equal(enqueued.length, 2);
    assert.equal(enqueued[0].user, 'u2');
    assert.equal(enqueued[1].user, 'u5');
    tts.destroy();

    // Simulcast tee muxer sin escapar ':' en rtmp://
    const inst = new StreamInstance({ id: 'live-sim', vaapiSupported: false });
    inst.config = {
      extraDestinations: [{ id: 'yt-1', name: 'YouTube', platform: 'youtube', url: 'rtmp://a.rtmp.youtube.com/live2/abc123' }]
    };
    const outArgs = inst._appendRtmpOutputArgs([], 'rtmp://10.200.9.2:19350/live/obs');
    assert.ok(outArgs.includes('-f') && outArgs.includes('tee'));
    assert.ok(outArgs.includes('-use_fifo'));
    const teeStr = outArgs[outArgs.length - 1];
    assert.ok(teeStr.includes('[f=flv:onfail=abort]rtmp://10.200.9.2:19350/live/obs|'));
    assert.ok(teeStr.includes('[f=flv:onfail=ignore]rtmp://a.rtmp.youtube.com/live2/abc123'));
  });

  it('exporta y restaura backup seguro en AccountStore sin exponer PIN', () => {
    const tmpDir = fs.mkdtempSync(path.join(os.tmpdir(), 'p9x-bk-'));
    const cfgPath = path.join(tmpDir, 'config.json');
    const store = new AccountStore({ configPath: cfgPath, accountsDir: path.join(tmpDir, 'accs'), disableLegacyMigration: true });
    store.setAdminPin('1234');
    store.updateTtsConfig({ enabled: true, voice: 'qwen3:ryan' });
    store.updateVpnWatchdogConfig({ enabled: true, failThreshold: 3 });
    store.upsertLiveSchedule({ name: 'Test 24/7', accountId: 'acc-x', mode: 'dance_party', startTime: '10:00', endTime: '12:00' });

    const bundle = store.exportSafeBackup();
    assert.equal(bundle.schema, 'projecto-9x-backup-v1');
    assert.equal(bundle.security, undefined);
    assert.equal(bundle.ttsConfig.voice, 'qwen3:ryan');
    assert.equal(bundle.liveSchedules.length, 1);

    const store2 = new AccountStore({ configPath: path.join(tmpDir, 'config2.json'), accountsDir: path.join(tmpDir, 'accs2'), disableLegacyMigration: true });
    const res = store2.importSafeBackup(bundle);
    assert.ok(res.restored.includes('ttsConfig'));
    assert.equal(store2.getTtsConfig().voice, 'qwen3:ryan');
    assert.equal(store2.getVpnWatchdogConfig().failThreshold, 3);
    assert.equal(store2.listLiveSchedules().length, 1);

    fs.rmSync(tmpDir, { recursive: true, force: true });
  });

  it('expone summary.account, persiste monetización en stream_stats, reconcilia sesiones huérfanas y soporta reconexión en caliente', async () => {
    // 1. Validación ampliada de políticas TikTok LIVE (regalos/1K/24-7)
    const pol = validateTikTokPolicyCompliance({
      title: 'GTA VICE CITY ALL MISSION 24/7 LIVE!!!',
      bannerText: 'Doname una flor y te saludo • Sigue para llegar a 1K y activar LIVE'
    });
    assert.equal(pol.compliant, false);
    assert.ok(pol.warnings.length >= 3);
    assert.doesNotMatch(pol.sanitizedTitle, /24\s*\/\s*7/i);
    assert.doesNotMatch(pol.sanitizedBanner, /doname una flor|activar live/i);

    // 2. StreamInstance.getSummary() expone account y LiveAnalyticsStore persiste stream_stats + reconcilia huérfanas
    const tmpFile = path.join(os.tmpdir(), `p9x_an_hot_${Date.now()}.json`);
    fs.writeFileSync(tmpFile, JSON.stringify({
      sessions: [{ id: 'orphan-1', streamId: 'live-old', active: true, startedAt: new Date(Date.now() - 60000).toISOString(), durationSec: 0, coins: 0 }],
      gifters: {},
      daily: {}
    }), 'utf-8');

    const mgr = new EventEmitter();
    const analytics = new LiveAnalyticsStore({ manager: mgr, filePath: tmpFile, enableAutoFlush: false });
    assert.equal(analytics.sessions[0].active, false, 'Sesiones huérfanas activas deben cerrarse al recargar');
    assert.equal(analytics.sessions[0].finalStatus, 'interrupted');
    assert.equal(analytics._dirty, true, 'La reconciliación debe marcar _dirty para persistir en disco');

    const inst = new StreamInstance({
      id: 'live-hot-1',
      listenPort: 19388,
      vaapiSupported: false,
      tiktokRunner: async (args) => {
        if (args.includes('--status')) {
          return { stdout: JSON.stringify({ status: 'active', proxy_alive: true, heartbeat_alive: true, listen_port_open: true }) };
        }
        return { stdout: '{}' };
      }
    });
    inst.accountInfo = { id: 'acc-tt-1', name: 'TikTok Principal', platform: 'tiktok', authType: 'cookies', username: 'hadess888' };
    inst.config = {
      accountId: 'acc-tt-1',
      mode: 'vertical_blur',
      quality: '720p30',
      encoder: 'x264',
      autoReconnect: true,
      reconnectDelay: 2,
      antiRestriction: true,
      donation: { enabled: false }
    };
    inst.tiktokSession = { room_id: '7711999', local_proxy_url: 'rtmp://10.200.9.2:19388/live/obs' };
    inst.status = 'running';
    inst.startedAt = Date.now() - 120000;

    // Verificar que live restream no usa -re ni wallclock en pipe:3
    const restreamArgs = inst._buildFfmpegArgs('rtmp://10.200.9.2:19388/live/obs', {
      sizePx: 200, fps: 8, position: 'center', showText: true
    });
    assert.equal(restreamArgs.includes('-re'), false, 'Live restream no debe llevar -re en pipe:0');
    assert.equal(restreamArgs.includes('-use_wallclock_as_timestamps'), false, 'pipe:3 alertas no debe mezclar wallclock');

    const summary = inst.getSummary();
    assert.equal(summary.account.id, 'acc-tt-1');
    assert.equal(summary.account.username, 'hadess888');
    mgr.emit('stream_status', summary);

    inst.recordLiveInteraction({ type: 'viewers', count: 42 });
    inst.recordLiveInteraction({ type: 'like', count: 25 });
    inst.recordLiveInteraction({ type: 'follow', user: '@nuevo' });
    inst.recordLiveInteraction({ type: 'gift', user: '@topfan', coins: 50, repeatCount: 2 });
    mgr.emit('stream_stats', { id: inst.id, stats: inst.getSummary().stats, monetization: inst._getMonetizationSummary() });

    // Hot reconnect: si FFmpeg cae pero el proxy sigue vivo, conserva tiktokSession y programa reconexión en caliente
    let cleanupCalled = false;
    inst._cleanupTikTokSession = async () => { cleanupCalled = true; inst.tiktokSession = null; };
    await inst._handleProcessExit(1, { isReconnect: false });
    assert.equal(cleanupCalled, false, 'Hot reconnect no debe cerrar la sala TikTok mientras el proxy SEI siga sano');
    assert.equal(inst.tiktokSession.room_id, '7711999');
    assert.ok(inst.reconnectTimeout !== null);
    assert.equal(inst.monetization.totalCoins, 100, 'Hot reconnect debe conservar métricas de monetización del LIVE');

    // Finalizar y comprobar persistencia en analytics
    mgr.emit('stream_status', { ...inst.getSummary(), status: 'idle' });
    const aSum = analytics.getSummary();
    assert.equal(aSum.allTime.coins, 100);
    assert.equal(aSum.allTime.peakViewers, 42);
    assert.equal(aSum.recentSessions[0].accountName, 'TikTok Principal');

    await inst.destroy();
    analytics.destroy();
    try { fs.unlinkSync(tmpFile); } catch {}
  });

  it('alinea TIKTOK_TOPICS con LIVE Studio y mantiene Webcast listener activo con roomId cambiante y reconexión resiliente', async () => {
    const topicById = Object.fromEntries(TIKTOK_TOPICS.map((t) => [t.id, t.label]));
    assert.match(topicById['6'], /Música/i);
    assert.match(topicById['3'], /Baile|Dance/i);
    assert.match(topicById['13'], /Deportes|Fitness/i);
    assert.match(topicById['4'], /Comida|Food/i);
    assert.equal(topicById['14'], undefined);

    const mgr = new EventEmitter();
    const fakeStore = {
      getAlertsConfig: () => ({ enabled: false, burnIn: false, gifs: [{ id: 'g1', enabled: true }], rules: [] }),
      getAccountRaw: () => ({ id: 'acc-1', username: 'hadess888' }),
      updateAlertsConfig: () => {}
    };
    const alerts = new AlertEngine({ store: fakeStore, manager: mgr });
    await alerts.ready();
    const calls = [];
    alerts.connectChat = (opts) => {
      calls.push(opts);
      alerts.listeners.set(opts.key, {
        key: opts.key,
        target: opts.target,
        roomId: opts.roomId,
        state: 'connected',
        stopped: false,
        retries: 0,
        retryTimer: null,
        runAlertRules: opts.runAlertRules
      });
    };

    try {
      // 1. Con alertas desactivadas en config, un LIVE TikTok igual conecta Webcast (runAlertRules=false) para analítica/TTS/Roblox
      alerts._onStreamStatusChanged({
        id: 'live-1',
        status: 'running',
        config: { platform: 'tiktok', accountId: 'acc-1', mode: 'vertical_blur', alerts: { enabled: false } },
        account: { username: 'hadess888' },
        tiktokSession: { roomId: '1001' }
      });
      assert.equal(calls.length, 1);
      assert.equal(calls[0].roomId, '1001');
      assert.equal(calls[0].runAlertRules, false);

      // 2. Si cambia el roomId tras reconexión completa, debe reconectar Webcast al nuevo roomId
      alerts._onStreamStatusChanged({
        id: 'live-1',
        status: 'running',
        config: { platform: 'tiktok', accountId: 'acc-1', mode: 'vertical_blur', alerts: { enabled: false } },
        account: { username: 'hadess888' },
        tiktokSession: { roomId: '2002' }
      });
      assert.equal(calls.length, 2);
      assert.equal(calls[1].roomId, '2002');

      // 3. _scheduleReconnect: live-* sigue reintentando más allá de 8 intentos; manual se detiene en 8
      const liveEntry = { key: 'live-1', retries: 10, stopped: false, state: 'reconnecting', retryTimer: null };
      alerts._scheduleReconnect(liveEntry, 'hadess888', '2002', () => {});
      assert.equal(liveEntry.state, 'reconnecting');
      assert.equal(liveEntry.retries, 11);
      if (liveEntry.retryTimer) clearTimeout(liveEntry.retryTimer);

      const manualEntry = { key: 'manual', retries: 8, stopped: false, state: 'reconnecting', retryTimer: null };
      alerts._scheduleReconnect(manualEntry, 'hadess888', '', () => {});
      assert.equal(manualEntry.state, 'error');
      assert.equal(manualEntry.retries, 8);
    } finally {
      alerts.destroy();
    }
  });

  it('LiveTtsCoHost respeta idioma del stream y silencia regalos en nr_gift_ban; LiveAnalytics guarda telemetría extendida', () => {
    const tmpDir = fs.mkdtempSync(path.join(os.tmpdir(), 'p9x-live-opt-'));
    const mgr = new EventEmitter();
    mgr.listStreams = () => ([
      { id: 'live-en', status: 'running', config: { danceParty: { lang: 'en', style: 'spinner_clash' } } }
    ]);
    const mockAlerts = new EventEmitter();
    const mockStore = {
      getTtsConfig: () => ({ enabled: true, speakGifts: true, minGiftCoins: 1, giftTemplate: 'Thanks {user}!' })
    };
    const cohost = new LiveTtsCoHost({ store: mockStore, manager: mgr, alerts: mockAlerts });
    const analytics = new LiveAnalyticsStore({
      manager: mgr,
      filePath: path.join(tmpDir, 'live_analytics.json'),
      enableAutoFlush: false
    });
    try {
      assert.equal(cohost._resolveStreamLang('live-en', {}), 'en');
      cohost.muteGiftsForStream('live-en', 60_000);
      assert.equal(cohost.isGiftSpeechMuted('live-en'), true);
      mockAlerts.emit('tiktok_live_event', { type: 'gift', streamId: 'live-en', user: 'alice', coins: 10 });
      assert.equal(cohost.queue.length, 0);

      mgr.emit('stream_status', {
        id: 'live-en',
        status: 'running',
        account: { id: 'acc-1', name: 'US Main', platform: 'tiktok', username: 'us_main' },
        config: {
          mode: 'dance_party',
          quality: '720p30',
          tiktokTitle: 'Red vs Blue LIVE',
          danceParty: { lang: 'en', style: 'spinner_clash' }
        },
        stats: { encoder: 'h264_vaapi (GPU)', uptimeSeconds: 120 }
      });
      mgr.emit('stream_status', {
        id: 'live-en',
        status: 'stopped',
        lastError: 'safety_restricted:all_nr'
      });

      const saved = analytics.sessions[0];
      assert.equal(saved.lang, 'en');
      assert.equal(saved.style, 'spinner_clash');
      assert.equal(saved.quality, '720p30');
      assert.equal(saved.encoder, 'h264_vaapi (GPU)');
      assert.equal(saved.endReason, 'safety_restricted:all_nr');
    } finally {
      cohost.destroy();
      analytics.destroy();
      fs.rmSync(tmpDir, { recursive: true, force: true });
    }
  });

  it('cubre regresiones de auditoría backend-core (null counts, listener cleanup, template $, failover lock, StreamManager.getStream)', async () => {
    const tmpDir = fs.mkdtempSync(path.join(os.tmpdir(), 'p9x-audit-'));
    try {
      // 1. AccountStore: followers_count: null no sobreescribe seguidores a 0; importSafeBackup valida antes de mutar y resetea activeStreamId
      const store = new AccountStore({
        configPath: path.join(tmpDir, 'config.json'),
        accountsDir: path.join(tmpDir, 'accs'),
        disableLegacyMigration: true
      });
      const gt = store.upsertGrowthTarget({ handle: 'demo_user', currentFollowers: 420, goalFollowers: 1000 });
      store._appendFollowerSampleToTarget(gt, { followers: null, likes: null, videos: null });
      assert.equal(gt.currentFollowers, 420);

      store.updateTtsConfig({ voice: 'qwen3:ryan' });
      assert.throws(() => {
        store.importSafeBackup({
          schema: 'projecto-9x-backup-v1',
          ttsConfig: { voice: 'qwen3:serena' },
          liveSchedules: [{ startTime: 'bad', endTime: 'bad', accountId: 'x' }]
        });
      });
      assert.equal(store.getTtsConfig().voice, 'qwen3:ryan', 'Backup inválido no debe mutar parcialmente el config');

      store.importSafeBackup({
        schema: 'projecto-9x-backup-v1',
        liveSchedules: [{ name: 'Noche', accountId: 'acc-1', mode: 'dance_party', startTime: '18:00', endTime: '22:00', activeStreamId: 'live-stale' }]
      });
      assert.equal(store.listLiveSchedules()[0].activeStreamId, null);

      // 2. Listener cleanup en destroy() para AlertEngine, LiveAnalyticsStore y LiveTtsCoHost + $& safe templates + emoji-only TTS guard
      const mgr = new EventEmitter();
      const alerts = new AlertEngine({ store, manager: mgr });
      await alerts.ready();
      const analytics = new LiveAnalyticsStore({ manager: mgr, filePath: path.join(tmpDir, 'an.json'), enableAutoFlush: false });
      const tts = new LiveTtsCoHost({ store, manager: mgr, alerts });

      assert.equal(mgr.listenerCount('stream_status'), 2);
      assert.equal(alerts.listenerCount('chat_message'), 1);

      assert.equal(formatAlertCaption('@{user}: {text}', 'u$&1', 'hola $&'), '@u$&1: hola $&');
      assert.equal(renderTtsTemplate('{user} dice {text}', { user: 'a$$b', text: 'precio $&' }), 'a$$b dice precio $&');
      assert.equal(tts.enqueueSpeak({ text: '🔥🔥🔥 https://example.com' }), false, 'Texto vacío tras limpiar no debe encolarse');

      // 3. LiveAnalyticsStore acumula segundos sin perder precisión por redondeo incremental
      analytics.sessions = [
        { id: 's1', startedAt: new Date().toISOString(), durationSec: 15, accountId: 'a1', accountName: 'A1', totalCoins: 0, totalFollows: 0, topGifters: [] },
        { id: 's2', startedAt: new Date().toISOString(), durationSec: 15, accountId: 'a1', accountName: 'A1', totalCoins: 0, totalFollows: 0, topGifters: [] },
        { id: 's3', startedAt: new Date().toISOString(), durationSec: 15, accountId: 'a1', accountName: 'A1', totalCoins: 0, totalFollows: 0, topGifters: [] }
      ];
      const anSum = analytics.getSummary();
      assert.equal(anSum.byAccount[0].hours, 0.01);

      tts.destroy();
      analytics.destroy();
      alerts.destroy();
      assert.equal(mgr.listenerCount('stream_status'), 0);
      assert.equal(mgr.listenerCount('stream_stats'), 0);
      assert.equal(mgr.listenerCount('stream_removed'), 0);
      assert.equal(alerts.listenerCount('chat_message'), 0);
      assert.equal(alerts.listenerCount('tiktok_live_event'), 0);

      // 4. StreamManager.getStream(id)
      const sm = new StreamManager({});
      const dummy = { id: 'live-7' };
      sm.streams.set('live-7', dummy);
      assert.equal(sm.getStream('live-7'), dummy);
      assert.equal(sm.getStream('missing'), null);

      // 5. SafetyMonitor: score: null no genera caída falsa a 0
      const accCookies = path.join(tmpDir, 'ck.json');
      fs.writeFileSync(accCookies, '[]');
      const safetyStore = {
        listAccountsSafe: () => [{ id: 'acc-s1', platform: 'tiktok', authType: 'cookies', hasCookies: true }],
        getAccountRaw: () => ({ id: 'acc-s1', name: 'Test', username: 'test_tt', platform: 'tiktok', authType: 'cookies', cookiesAbsPath: accCookies })
      };
      const safety = new SafetyMonitor({
        store: safetyStore,
        manager: { listStreams: () => [] },
        vpn: null,
        stateFile: path.join(tmpDir, 'safety_state.json'),
        tiktokRunner: async () => ({
          stdout: JSON.stringify({ ok: true, score_available: true, score: null, history_count: 1, active_count: 0 })
        })
      });
      let alertFired = false;
      safety.on('safety_alert', () => { alertFired = true; });
      safety.byAccount.set('acc-s1', { ok: true, scoreAvailable: true, score: 95, activeCount: 0, activeViolations: [] });
      await safety.checkAccount('acc-s1', { light: true, force: true });
      assert.equal(alertFired, false, 'score: null no debe disparar alerta de caída a 0');
      safety.stop();

      // 6. VpnManager: llamadas concurrentes a triggerFailover se deduplican
      const vpn = new VpnManager();
      let activateCalls = 0;
      vpn.refreshStatus = async () => ({
        tunUp: false,
        activeProfileId: 'p1',
        profiles: [{ id: 'p1', name: 'US-1' }, { id: 'p2', name: 'US-2' }]
      });
      vpn.activateProfile = async (id) => {
        activateCalls += 1;
        await new Promise((r) => setTimeout(r, 30));
        return { tunUp: true, activeProfileId: id };
      };
      const [f1, f2] = await Promise.all([vpn.triggerFailover('watchdog'), vpn.triggerFailover('manual')]);
      assert.equal(activateCalls, 1);
      assert.equal(f1.profileId, 'p2');
      assert.equal(f2.profileId, 'p2');
    } finally {
      fs.rmSync(tmpDir, { recursive: true, force: true });
    }
  });
});
