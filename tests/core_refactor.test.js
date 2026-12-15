import { describe, it } from 'node:test';
import assert from 'node:assert/strict';
import fs from 'fs';
import os from 'os';
import path from 'path';
import { PassThrough } from 'stream';
import { fileURLToPath } from 'node:url';

import { AccountStore } from '../account_store.js';
import { AlertEngine } from '../alert_engine.js';
import { ChannelMonitor } from '../channel_monitor.js';
import { GrowthStudio } from '../growth_studio.js';
import { LiveAudioMixer } from '../live_audio_mixer.js';
import { buildWindowsLauncherBat } from '../windows_launcher.js';
import { RobloxBridge, normalizeRobloxSoundId, parseRobloxLinkCommand, sanitizeFallbackRobloxName } from '../roblox_bridge.js';
import {
  DANCE_PARTY_STYLES,
  StreamInstance,
  StreamManager,
  validateTikTokPolicyCompliance
} from '../stream_engine.js';
import { atomicWriteFileSync, cleanHandle, wrapText } from '../utils.js';
import { YouTubeDiscoveryService } from '../youtube_scraper.js';
import '../public/cookie_parser.js';

const { parseTikTokCookiesInput } = globalThis.TikTokCookieParser;

async function withTempDir(fn) {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'p9x-ref-'));
  try {
    return await fn(dir);
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
}

describe('Refactor & Bugfix Regressions', () => {
  it('shared utils handle normalization, word wrap, and atomic write cleanly', async () => {
    assert.equal(cleanHandle(' @streamer_9x/live?a=1 '), 'streamer_9x');
    assert.equal(
      wrapText('uno dos tres cuatro', 8, { preserveParagraphs: false, maxLines: 2 }),
      'uno dos\ntres'
    );
    assert.equal(
      wrapText('linea uno\nlinea dos muy larga', 10, { preserveParagraphs: true }),
      'linea uno\nlinea dos\nmuy larga'
    );

    await withTempDir((dir) => {
      const target = path.join(dir, 'cfg.json');
      atomicWriteFileSync(target, '{"ok":true}', { mode: 0o600 });
      assert.equal(fs.readFileSync(target, 'utf8'), '{"ok":true}');
      assert.equal(fs.existsSync(`${target}.tmp`), false);
      assert.equal(fs.statSync(target).mode & 0o777, 0o600);
    });
  });

  it('cookie_parser preserves validation outputs after helper extraction', () => {
    const empty = parseTikTokCookiesInput('');
    assert.equal(empty.ok, false);
    assert.equal(empty.formatLabel, 'Vacío');

    const foreign = parseTikTokCookiesInput(JSON.stringify([{ name: 'c_user', value: '1', domain: '.facebook.com' }]));
    assert.equal(foreign.ok, false);
    assert.equal(foreign.isForeignPlatform, true);
    assert.equal(foreign.foreignPlatform, 'Facebook');

    const ok = parseTikTokCookiesInput(JSON.stringify([
      { name: 'sessionid', value: 'abc123', domain: '.tiktok.com', expires: Math.floor(Date.now() / 1000) + 3600 }
    ]));
    assert.equal(ok.ok, true);
    assert.equal(ok.meta.hasSessionId, true);
    assert.equal(ok.meta.tiktokCount, 1);
  });

  it('AlertEngine tracks isDestroyed, clears target cooldown state, and prunes stale users', async () => {
    await withTempDir(async (dir) => {
      const store = new AccountStore({
        configPath: path.join(dir, 'config.json'),
        accountsDir: path.join(dir, 'accounts'),
        disableLegacyMigration: true
      });
      const alerts = new AlertEngine({ store, manager: null });
      await alerts.ready();

      assert.equal(alerts.isDestroyed, false);
      alerts.globalCooldownAt.set('live-1', Date.now());
      alerts.lastGifByTarget.set('live-1', 'gif-a');
      alerts.roundRobinIdxByTarget.set('live-1', 3);
      alerts.userCooldownAt.set('live-1:u1', Date.now());
      alerts.userCooldownAt.set('live-2:u2', Date.now());

      alerts.clearTargetAlerts('live-1');
      assert.equal(alerts.globalCooldownAt.has('live-1'), false);
      assert.equal(alerts.lastGifByTarget.has('live-1'), false);
      assert.equal(alerts.roundRobinIdxByTarget.has('live-1'), false);
      assert.equal(alerts.userCooldownAt.has('live-1:u1'), false);
      assert.equal(alerts.userCooldownAt.has('live-2:u2'), true);

      // Simulate stale cooldown entries triggering opportunistic pruning (>500)
      const stale = Date.now() - 3600_000;
      for (let i = 0; i < 505; i++) {
        alerts.userCooldownAt.set(`live-2:old_${i}`, stale);
      }
      alerts.handleChatMessage('live-2', { user: 'fresh_user', text: 'hola' });
      assert.ok(alerts.userCooldownAt.size < 10);

      alerts.destroy();
      assert.equal(alerts.isDestroyed, true);
      assert.equal(alerts.userCooldownAt.size, 0);
    });
  });

  it('ChannelMonitor recovers stale activeStreamId and prunes deleted monitor runtime', async () => {
    await withTempDir(async (dir) => {
      const store = new AccountStore({
        configPath: path.join(dir, 'config.json'),
        accountsDir: path.join(dir, 'accounts'),
        disableLegacyMigration: true
      });
      const acc = store.createAccount({
        name: 'Canal Test',
        platform: 'twitch',
        rtmpServer: 'rtmp://live.twitch.tv/app/',
        streamKey: 'live_test_123456'
      });
      const mon = store.createMonitor({
        name: 'Mon 1',
        channelUrl: 'https://www.youtube.com/@demo/live',
        accountId: acc.id,
        enabled: true
      });

      const discovery = {
        lookupChannel: async () => ({ success: true, blocked: false, is_live: false, video_id: '', title: 'Offline' })
      };
      const manager = new StreamManager({});
      const monitor = new ChannelMonitor(store, manager, discovery);

      // Inject stale activeStreamId that is no longer in manager.listStreams()
      const rt = monitor._getRt(mon.id);
      rt.activeStreamId = 'live-999';
      rt.state = 'live';

      const checked = await monitor.checkNow(mon.id);
      assert.equal(checked.activeStreamId, null);
      assert.equal(checked.state, 'offline');

      // Prune deleted monitor from runtime on listWithStatus
      monitor._getRt('mon-deleted');
      assert.equal(monitor.runtime.has('mon-deleted'), true);
      monitor.listWithStatus();
      assert.equal(monitor.runtime.has('mon-deleted'), false);

      monitor.stop();
    });
  });

  it('YouTubeDiscoveryService updates LRU recency on hit and bounds cache size', async () => {
    const svc = new YouTubeDiscoveryService(null, { maxCacheEntries: 2, cacheTtlMs: 60000 });
    await svc._cached('k1', 60000, false, async () => ({ success: true, id: 1 }));
    await svc._cached('k2', 60000, false, async () => ({ success: true, id: 2 }));
    // Touch k1 so k2 becomes least-recently-used
    const hit = await svc._cached('k1', 60000, false, async () => ({ success: true, id: 99 }));
    assert.equal(hit.cached, true);
    assert.equal(hit.id, 1);

    await svc._cached('k3', 60000, false, async () => ({ success: true, id: 3 }));
    assert.equal(svc.cache.has('k1'), true);
    assert.equal(svc.cache.has('k2'), false);
    assert.equal(svc.cache.has('k3'), true);
    svc.destroy();
  });

  it('StreamManager prevents concurrent double-launch on the same account during async setup', async () => {
    const manager = new StreamManager({});
    let resolvePort;
    manager._allocatePort = () => new Promise((r) => { resolvePort = r; });

    const fakeAccount = {
      id: 'acc-tiktok-race',
      name: 'Race Account',
      platform: 'tiktok',
      authType: 'manual',
      rtmpServer: 'rtmp://push.example/stage/',
      streamKey: 'k_race'
    };

    const p1 = manager.createAndStartStream(
      { sourceUrl: 'ftp://invalid-scheme.local/live', mode: 'copy' },
      fakeAccount
    );

    assert.equal(manager.isAccountInUse(fakeAccount.id), true);
    await assert.rejects(
      () => manager.createAndStartStream(
        { sourceUrl: 'https://www.youtube.com/watch?v=dQw4w9WgXcQ', mode: 'copy' },
        fakeAccount
      ),
      /ya está iniciando/i
    );

    // Let p1 finish allocation; instance.start() rejects synchronously on invalid protocol without spawning processes
    resolvePort(null);
    await assert.rejects(p1, /inválida/i);
    assert.equal(manager.isAccountInUse(fakeAccount.id), false);
  });

  it('GrowthStudio returns newest clip jobs first and caps job map growth', async () => {
    await withTempDir(async (dir) => {
      const store = new AccountStore({
        configPath: path.join(dir, 'config.json'),
        accountsDir: path.join(dir, 'accounts'),
        disableLegacyMigration: true
      });
      const studio = new GrowthStudio({ store, manager: { listStreams: () => [] }, alerts: null });
      for (let i = 1; i <= 30; i++) {
        studio.jobs.set(`clip_${i}`, { id: `clip_${i}`, status: 'ready' });
        while (studio.jobs.size > 25) {
          studio.jobs.delete(studio.jobs.keys().next().value);
        }
      }
      const snap = studio.getStateSnapshot();
      assert.equal(studio.jobs.size, 25);
      assert.equal(snap.jobs.length, 10);
      assert.equal(snap.jobs[0].id, 'clip_30');
      assert.equal(snap.jobs[9].id, 'clip_21');
      studio.destroy();
    });
  });

  it('StreamInstance builds wallclock-synced and -shortest FFmpeg args for dance_party', () => {
    const inst = new StreamInstance({ id: 'live-dp-test', listenPort: 19399, vaapiSupported: false });
    inst.config = {
      mode: 'dance_party',
      quality: '720p30',
      encoder: 'x264',
      donation: { enabled: false },
      danceParty: { lang: 'en', ambientBots: true, musicTrack: '' }
    };

    const args = inst._buildFfmpegArgs('rtmp://10.200.9.2:19399/live/obs');
    assert.ok(args.includes('-use_wallclock_as_timestamps'), 'pipe:0 must use wallclock timestamps');
    assert.ok(args.includes('-shortest'), 'looping music must terminate when dance_worker closes');

    const loopIdx = args.indexOf('-stream_loop');
    assert.ok(loopIdx > 0, '-stream_loop missing');
    assert.equal(args[loopIdx - 1], '-re', '-re must pace the looping audio input');

    const pipeIdx = args.indexOf('pipe:0');
    assert.ok(pipeIdx > 0);
    assert.equal(args.slice(0, pipeIdx).includes('-r'), false, 'pipe:0 must not force fixed -r input fps');

    const fgIdx = args.indexOf('-filter_complex');
    assert.ok(fgIdx !== -1);
    const filterGraph = args[fgIdx + 1];
    assert.match(filterGraph, /\[0:v\]setpts=PTS-STARTPTS,fps=30/);
    assert.match(filterGraph, /\[1:a\]asetpts=PTS-STARTPTS\[a_out\]/);
  });

  it('RobloxBridge links !roblox users, ranks top 2 likes, uses TikTok fallback, and rotates expulsion effects', async () => {
    await withTempDir(async (dir) => {
      const bridge = new RobloxBridge({
        configPath: path.join(dir, 'rbx_cfg.json'),
        linksPath: path.join(dir, 'rbx_links.json')
      });

      assert.equal(parseRobloxLinkCommand('!roblox Builderman'), 'Builderman');
      assert.equal(parseRobloxLinkCommand('!rbx @Shedletsky_99'), 'Shedletsky_99');
      assert.equal(parseRobloxLinkCommand('me encanta roblox'), '');
      assert.equal(sanitizeFallbackRobloxName('@juan.perez'), 'juan_perez');

      bridge.linkViewerAccount('@fan_uno', 'Builderman', { nickname: 'Fan Uno', avatarUrl: 'https://example.com/a.jpg' });
      bridge.handleTikTokEvent({ type: 'like', user: '@fan_uno', count: 30 });
      bridge.handleTikTokEvent({ type: 'like', user: '@fan_dos', count: 55 });
      bridge.handleTikTokEvent({ type: 'like', user: '@fan_tres', count: 12 });
      // Regalo Priority Plus (Rose): activa temporizador VIP
      bridge.handleTikTokEvent({ type: 'gift', user: '@donor_vip', giftName: 'Rose', coins: 1, repeatCount: 5 });
      const afterRose = bridge.getPollPayload(0);
      assert.equal(afterRose.mainDonor.tiktokUser, 'donor_vip');
      assert.ok(afterRose.mainDonor.shieldUntil > 0);
      // Regalo Fatality (Hand Hearts / Galaxy): rompe prioridad y dispara fatality_slam
      bridge.handleTikTokEvent({ type: 'gift', user: '@fan_uno', giftName: 'Hand Hearts', coins: 100, repeatCount: 1 });

      const poll = bridge.getPollPayload(0);
      assert.equal(poll.topLikes.length, 0);
      const snap = bridge.getStateSnapshot();
      assert.ok(snap.topLikes.length >= 2);
      assert.equal(snap.topLikes[0].tiktokUser, 'fan_dos');
      assert.equal(snap.topLikes[0].robloxUsername, 'fan_dos');
      assert.equal(snap.topLikes[0].isLinked, false);
      assert.equal(snap.topLikes[1].tiktokUser, 'fan_uno');
      assert.equal(snap.topLikes[1].robloxUsername, 'Builderman');
      assert.equal(snap.topLikes[1].isLinked, true);

      assert.equal(poll.mainDonor.tiktokUser, 'fan_uno');
      assert.equal(poll.mainDonor.robloxUsername, 'Builderman');
      assert.equal(poll.mainDonor.giftAction, 'fatality');
      assert.ok(poll.mainDonor.shieldRemainingSec > 0 && poll.mainDonor.shieldRemainingSec <= 30);
      const gifts = poll.events.filter((e) => e.type === 'gift');
      assert.equal(gifts.length, 2);
      assert.notEqual(gifts[0].effectType, gifts[1].effectType);

      // Otro usuario con regalo Tier 1 (Priority Plus) durante VIP activo -> entra a priorityQueue sin destronar
      bridge.handleTikTokEvent({ type: 'gift', user: '@fan_dos', giftName: 'Rose', coins: 1, repeatCount: 1 });
      const afterBlocked = bridge.getPollPayload(0);
      assert.equal(afterBlocked.mainDonor.tiktokUser, 'fan_uno');
      assert.ok(afterBlocked.events.some((e) => e.type === 'priority_queued' && e.tiktokUser === 'fan_dos'));

      // Mismo Rey sigue regalando -> mantiene trono y sube racha/nivel (powerup)
      bridge.handleTikTokEvent({ type: 'gift', user: '@fan_uno', giftName: 'Corgi', coins: 299, repeatCount: 1 });
      const afterPowerup = bridge.getPollPayload(0);
      assert.equal(afterPowerup.mainDonor.tiktokUser, 'fan_uno');
      assert.equal(afterPowerup.mainDonor.giftAction, 'statue');
      assert.equal(afterPowerup.mainDonor.streakCoins, 399);
      assert.ok(afterPowerup.mainDonor.kingLevel >= 4);

      // Controles en tiempo real: cámara, clearCurrentShield y shieldEnabled
      bridge.updateConfig({
        cameraPreset: 'orbit',
        cameraSpeed: 1.5,
        cameraFocusEnabled: true,
        cameraFocusSec: 6
      });
      const focusEv = bridge.triggerCameraFocus('LikeRank1', 5.5);
      assert.equal(focusEv.slot, 'LikeRank1');
      const cleared = bridge.clearCurrentShield();
      assert.equal(cleared.mainDonor.shieldUntil, 0);
      assert.equal(cleared.mainDonor.shieldRemainingSec, 0);
      const camPoll = bridge.getPollPayload(0);
      assert.equal(camPoll.cameraPreset, 'orbit');
      assert.equal(camPoll.cameraSpeed, 1.5);
      assert.equal(camPoll.cameraFocusEnabled, true);
      assert.equal(camPoll.cameraFocusSec, 6);
      assert.ok(camPoll.events.some((e) => e.type === 'camera_focus' && e.slot === 'LikeRank1'));

      bridge.updateConfig({ shieldEnabled: false });
      bridge.handleTikTokEvent({ type: 'gift', user: '@fan_dos', giftName: 'Galaxy', coins: 50, repeatCount: 1 });
      const afterNoShield = bridge.getPollPayload(0);
      assert.equal(afterNoShield.mainDonor.tiktokUser, 'fan_dos');
      assert.equal(afterNoShield.mainDonor.shieldUntil, 0);
      bridge.destroy();
    });
  });

  it('RobloxBridge accepts plain Roblox usernames, syncs music style selector, and tracks invisible activity', async () => {
    await withTempDir(async (dir) => {
      const bridge = new RobloxBridge({
        configPath: path.join(dir, 'rbx_cfg.json'),
        linksPath: path.join(dir, 'rbx_links.json')
      });

      assert.equal(parseRobloxLinkCommand('CarlosPro_99'), 'CarlosPro_99');
      assert.equal(parseRobloxLinkCommand('mi usuario es Pedro_12'), 'Pedro_12');
      assert.equal(parseRobloxLinkCommand('hola'), '');
      assert.equal(parseRobloxLinkCommand('jajajajaja'), '');

      bridge.handleTikTokEvent({ type: 'member', user: '@carlos_tt' });
      bridge.linkViewerAccount('@carlos_tt', 'CarlosPro_99');
      bridge.handleTikTokEvent({ type: 'follow', user: '@carlos_tt' });
      bridge.handleTikTokEvent({ type: 'like', user: '@carlos_tt', count: 15 });
      bridge.handleTikTokEvent({ type: 'gift', user: '@primero', giftName: 'Rose', coins: 1 });
      bridge.handleTikTokEvent({ type: 'gift', user: '@carlos_tt', giftName: 'Galaxy', coins: 100 });

      bridge.updateConfig({ musicStyle: 'dembow' });
      const poll = bridge.getPollPayload(0);
      assert.equal(poll.musicStyle, 'dembow');
      assert.equal(poll.danceBpm, 96);
      assert.ok(poll.events.some((e) => e.type === 'style' && e.musicStyle === 'dembow'));

      const snap = bridge.getStateSnapshot();
      assert.equal(snap.activityCount, 2);
      const carlosAct = snap.topActivity.find((a) => a.tiktokUser === 'carlos_tt');
      assert.ok(carlosAct);
      assert.equal(carlosAct.robloxUsername, 'CarlosPro_99');
      assert.equal(carlosAct.dethrones, 1);
      assert.equal(carlosAct.likes, 15);
      assert.equal(carlosAct.totalCoins, 100);
      assert.equal(carlosAct.follows, 1);
      assert.equal(carlosAct.joins, 1);

      // Meta de 100 likes: conserva contador acumulado y rota al alcanzar 100 likes
      bridge.handleTikTokEvent({ type: 'like', user: '@primero', count: 250 });
      bridge.handleTikTokEvent({ type: 'like', user: '@carlos_tt', count: 105 }); // total 120
      bridge.handleTikTokEvent({ type: 'like', user: '@nuevo_100', count: 100 });
      const likePoll = bridge.getPollPayload(0);
      const likeSnap = bridge.getStateSnapshot();
      assert.equal(likeSnap.topLikes[0].tiktokUser, 'nuevo_100');
      assert.equal(likeSnap.topLikes[0].likes, 100);
      assert.equal(likeSnap.topLikes[1].tiktokUser, 'carlos_tt');
      assert.equal(likeSnap.topLikes[1].likes, 120);
      assert.ok(likePoll.events.some((e) => e.type === 'like_milestone' && e.tiktokUser === 'nuevo_100' && e.milestone === 100));

      assert.equal(normalizeRobloxSoundId('1848354536'), 'rbxassetid://1848354536');
      assert.equal(normalizeRobloxSoundId('https://create.roblox.com/store/asset/9048375035/Club'), 'rbxassetid://9048375035');
      bridge.updateConfig({
        webMusicTrack: '../hack/TikTok_USA_Viral_Club_Mix.mp3',
        webMusicVolume: 0,
        webMusicPaused: true,
        robloxSoundId: '1848354536',
        robloxSoundVolume: 80,
        robloxSoundPlaying: true
      });
      const pollMusic = bridge.getPollPayload(0);
      assert.equal(pollMusic.webMusicTrack, 'TikTok_USA_Viral_Club_Mix.mp3');
      assert.equal(pollMusic.webMusicVolume, 0);
      assert.equal(pollMusic.webMusicPaused, true);
      assert.ok(pollMusic.musicStartedAt > 0);
      assert.equal(pollMusic.musicPhaseSec, 0);
      assert.equal(pollMusic.robloxSoundId, 'rbxassetid://1848354536');
      assert.equal(pollMusic.robloxSoundVolume, 80);
      assert.equal(pollMusic.robloxSoundPlaying, true);

      bridge.updateConfig({ musicStyle: 'dembow', webMusicTrack: 'DEMBOW_Vendetta_Club.mp3' });
      const dembowTrackPoll = bridge.getPollPayload(0);
      assert.equal(dembowTrackPoll.danceBpm, 120);
      assert.equal(dembowTrackPoll.musicPhaseSec, 0.04);
      assert.ok(dembowTrackPoll.musicDurationSec > 170);

      bridge.updateConfig({ musicStyle: 'edm', webMusicTrack: 'EDM_Crab_Rave_Party.mp3' });
      const edmTrackPoll = bridge.getPollPayload(0);
      assert.equal(edmTrackPoll.danceBpm, 125);
      assert.equal(edmTrackPoll.musicPhaseSec, 0.08);

      const tWaitStart = Date.now();
      const waitPromise = bridge.waitForPollChange(edmTrackPoll.seq, 2500);
      setTimeout(() => bridge.updateConfig({ webMusicVolume: 55, webMusicPaused: false }), 25);
      const woke = await waitPromise;
      assert.ok(Date.now() - tWaitStart < 1000);
      assert.equal(woke.webMusicVolume, 55);
      assert.equal(woke.webMusicPaused, false);
      bridge.destroy();

      const mgr = new StreamManager({});
      assert.equal(mgr._isAllowedIngestIp('10.0.0.15'), true);
      assert.equal(mgr._isAllowedIngestIp('100.109.45.10'), true);
      assert.equal(mgr._isAllowedIngestIp('10.200.9.2'), false);
      assert.equal(mgr._isAllowedIngestIp('8.8.8.8'), false);

      // Verifica detección PAT en MPEG-TS (PUSI=1, PID=0x0000)
      const tsBuf = Buffer.alloc(188 * 2);
      tsBuf[0] = 0x47; tsBuf[1] = 0x41; tsBuf[2] = 0x00; // PID 0x100 (no PAT)
      tsBuf[188] = 0x47; tsBuf[189] = 0x40; tsBuf[190] = 0x00; // PAT en segundo paquete
      assert.equal(mgr._findMpegTsPatOffset(tsBuf), 188);

      // Ruta transcodificada cuando todavía no hay spec o layout vertical_blur
      const rlInst = new StreamInstance({ id: 'live-rl', listenPort: 19398, vaapiSupported: false });
      rlInst.config = {
        mode: 'roblox_live',
        quality: '720p30',
        encoder: 'x264',
        donation: { enabled: false },
        robloxLive: { layout: 'vertical_crop', audioMode: 'web_dj', mixMusic: true, musicTrack: 'default_club_128bpm.wav', volumePct: 65, paused: false }
      };
      const rlArgs = rlInst._buildFfmpegArgs('rtmp://10.200.9.2:19398/live/obs', null);
      assert.ok(rlArgs.includes('mpegts'));
      assert.ok(rlArgs.includes('pipe:0'));
      assert.ok(rlArgs.includes('pipe:3'));
      assert.ok(rlArgs.includes('s16le'));

      // Ruta Passthrough (-c:v copy) cuando el PC ya envía h264 720x1280@30fps en vertical_crop
      const rlPass = new StreamInstance({
        id: 'live-rl-pass',
        listenPort: 19396,
        vaapiSupported: false,
        ingestProvider: {
          isConnected: () => true,
          getSpec: () => ({ codec: 'h264', width: 720, height: 1280, fps: 30 }),
          attachPipe: () => {}
        }
      });
      rlPass.config = {
        mode: 'roblox_live',
        quality: '720p30',
        encoder: 'auto',
        donation: { enabled: false },
        robloxLive: { layout: 'vertical_crop', audioMode: 'web_dj', mixMusic: true, musicTrack: 'default_club_128bpm.wav', volumePct: 65, paused: false }
      };
      const passArgs = rlPass._buildFfmpegArgs('rtmp://10.200.9.2:19396/live/obs', null);
      assert.equal(passArgs[passArgs.indexOf('-c:v') + 1], 'copy');
      assert.ok(passArgs.includes('pipe:3'));
      assert.match(rlPass.stats.encoder, /copy/);

      // Fallback a transcodificación si layout vertical_blur recibe 1280x720
      rlPass.config.robloxLive.layout = 'vertical_blur';
      const blurArgs = rlPass._buildFfmpegArgs('rtmp://10.200.9.2:19396/live/obs', null);
      assert.notEqual(blurArgs[blurArgs.indexOf('-c:v') + 1], 'copy');

      // Verifica LiveAudioMixer volumen 0% (silencio exacto) y recuperación en vivo
      const pipeOut = new PassThrough();
      const chunks = [];
      pipeOut.on('data', (c) => chunks.push(c));
      const mixer = new LiveAudioMixer({
        mode: 'web_dj',
        trackPath: '/home/hades/Proyectos/Projecto-9x/dance_party/music/default_club_128bpm.wav',
        volumePct: 0,
        paused: false
      });
      try {
        mixer.attachPipe(pipeOut);
        await new Promise((r) => setTimeout(r, 120));
        const zeroBuf = Buffer.concat(chunks);
        assert.ok(zeroBuf.length >= 3528);
        assert.equal(zeroBuf.every((b) => b === 0), true);
        chunks.length = 0;
        mixer.setVolume(80);
        let activeBuf = Buffer.alloc(0);
        const deadline = Date.now() + 4000;
        while (Date.now() < deadline) {
          await new Promise((r) => setTimeout(r, 50));
          activeBuf = Buffer.concat(chunks);
          if (activeBuf.length >= 3528 && activeBuf.some((b) => b !== 0)) break;
        }
        assert.ok(activeBuf.length >= 3528);
        assert.equal(activeBuf.some((b) => b !== 0), true);
      } finally {
        mixer.stop();
      }

      // Verifica generador .bat Windows con captura completa, GPU fallback, límite de línea cmd.exe y decode C# válido
      const batCrop = buildWindowsLauncherBat('10.0.0.3', 19550, '109216433193290', { layout: 'vertical_crop', quality: '720p30' });
      const batLines = batCrop.split('\r\n');
      assert.ok(batLines.every((l) => l.length <= 2048), 'Todas las líneas del .bat deben ser <= 2048 chars para evitar error CS2001 en cmd.exe');
      const b64Joined = batLines
        .map((l) => l.match(/^[>]{1,2}\s+"%GRAB_DIR%\\p9x_grab_v8\.b64"\s+echo\((.+)$/))
        .filter(Boolean)
        .map((m) => m[1])
        .join('');
      const decodedCs = Buffer.from(b64Joined, 'base64').toString('utf8');
      assert.match(decodedCs, /public class P9xGrab/);
      assert.match(decodedCs, /EnumWindows\(/);
      assert.match(decodedCs, /HasImage\(buf\)/);
      assert.match(decodedCs, /ShowWindowAsync\(hwnd, 4\)/);
      assert.match(decodedCs, /GetProcessesByName\("RobloxPlayerBeta"\)/);
      assert.doesNotMatch(decodedCs, /GetProcessesByName\("RobloxStudioBeta"\)/);
      assert.match(decodedCs, /SendAntiAfkPulse/);
      assert.match(decodedCs, /SendInput/);
      assert.match(decodedCs, /SetThreadExecutionState/);
      assert.match(decodedCs, /0x7E/);
      assert.match(batCrop, /p9x_grab_v8\.exe/);
      assert.match(batCrop, /--probe %CAP_EDGE%/);
      assert.match(batCrop, /CAP_EDGE=1280/);
      assert.match(batCrop, /CAP_RATE=3500k/);
      assert.match(batCrop, /h264_nvenc/);
      assert.match(batCrop, /:check_probe/);
      assert.match(batCrop, /Cambiando encoder/);
      assert.match(batCrop, /-mpegts_flags \+resend_headers -muxdelay 0 -f mpegts/);
      assert.match(batCrop, /HADES_LAN=10\.0\.0\.8/);
      assert.match(batCrop, /HADES_TAILSCALE=100\.109\.45\.25/);
      assert.match(batCrop, /--route %HADES_PORT% %HADES_LAN% %HADES_TAILSCALE%/);
      assert.match(batCrop, /CAP_RATE_RECOVERY=2500k/);
      assert.match(batCrop, /ROUTE_RETRY=tailscale/);
      assert.match(batCrop, /if not defined ROUTE_RETRY goto route_ready/);
      assert.match(batCrop, /-rw_timeout 4500000/);
      assert.match(batCrop, /\?tcp_nodelay=1&timeout=4500000/);

      const batWide = buildWindowsLauncherBat('10.0.0.3', 19550, '109216433193290', { layout: 'horizontal', quality: '720p30' });
      assert.equal(batWide, batCrop, 'El encuadre se decide al iniciar el directo en el panel');
      const bat1080 = buildWindowsLauncherBat('10.0.0.3', 19550, '109216433193290', { quality: '1080p30' });
      assert.match(bat1080, /CAP_EDGE=1920/);
      assert.match(bat1080, /CAP_RATE=6000k/);
      const bat480 = buildWindowsLauncherBat('10.0.0.3', 19550, '109216433193290', { quality: '480p30' });
      assert.match(bat480, /CAP_EDGE=854/);
      assert.match(bat480, /CAP_RATE=2000k/);

      await rlPass.destroy();
      await rlInst.destroy();
    });
  });

  it('StreamInstance enforces topicId 5 for game modes and halts autoReconnect on TikTok push_code=152', async () => {
    const sid = `test-152-${Date.now()}`;
    const proxyLogPath = path.join(fileURLToPath(new URL('../tiktok/logs', import.meta.url)), `${sid}_proxy.log`);
    fs.mkdirSync(path.dirname(proxyLogPath), { recursive: true });
    fs.writeFileSync(
      proxyLogPath,
      '[sei] push recovery aborted (attempts=7, has_seq=True): Broken pipe\n[proxy] fatal: push aborted permanently (push_code=152); stopping listener\n',
      'utf8'
    );

    const inst = new StreamInstance({ id: sid, listenPort: 19399, vaapiSupported: false });
    try {
      inst._spawnPipeline = async () => {};
      await inst.start(
        { mode: 'roblox_live', topicId: '42', autoReconnect: true, quality: '720p30' },
        { id: 'acc-t', name: 'Test TikTok', platform: 'tiktok', authType: 'cookies', verified: true }
      );
      assert.equal(inst.config.topicId, '5');

      const dpInst = new StreamInstance({ id: `${sid}-dp`, listenPort: 19397, vaapiSupported: false });
      dpInst._spawnPipeline = async () => {};
      await dpInst.start(
        { mode: 'dance_party', topicId: '42', autoReconnect: true, quality: '720p30' },
        { id: 'acc-t', name: 'Test TikTok', platform: 'tiktok', authType: 'cookies', verified: true }
      );
      assert.equal(dpInst.config.topicId, '5');
      await dpInst.destroy();

      await inst._handleProcessExit(152, { isReconnect: false });
      assert.equal(inst.status, 'error');
      assert.equal(inst.reconnectTimeout, null);
      assert.match(inst.fatalSourceReason, /push_code=152/);
    } finally {
      await inst.destroy();
      try { fs.unlinkSync(proxyLogPath); } catch {}
    }
  });

  it('validates TikTok LIVE policies, tracks monetization telemetry, supports hot-swap 3D styles, and applies antiRestriction A/V filter', async () => {
    const expectedStyles = [
      'faction_war', 'arena_royale', 'king_duel', 'spinner_clash',
      'club_plaza', 'goku_live', 'vtuber_flow'
    ];
    assert.deepEqual(DANCE_PARTY_STYLES.map(({ id }) => id), expectedStyles);

    const bad = validateTikTokPolicyCompliance({
      title: 'Casino Bet365 Win Free Money Now!',
      bannerText: 'Follow for follow & CashApp giveaway'
    });
    assert.equal(bad.compliant, false);
    assert.ok(bad.warnings.length >= 3);
    assert.doesNotMatch(bad.sanitizedTitle, /casino|bet365|free money/i);
    assert.doesNotMatch(bad.sanitizedBanner, /follow for follow|cashapp/i);

    const good = validateTikTokPolicyCompliance({
      title: 'Interactive 3D Boss Raid Live!',
      bannerText: 'Welcome to the stage show'
    });
    assert.equal(good.compliant, true);
    assert.equal(good.warnings.length, 0);

    const inst = new StreamInstance({ id: 'live-mon-test', listenPort: 19395, vaapiSupported: false });
    try {
      const writtenEvents = [];
      inst.config = {
        mode: 'dance_party',
        quality: '720p30',
        encoder: 'x264',
        antiRestriction: true,
        donation: { enabled: false },
        danceParty: { style: 'club_plaza', goalCoins: 500, lang: 'en', ambientBots: true }
      };
      inst.danceProc = {
        stdin: {
          destroyed: false,
          writable: true,
          write: (chunk) => { writtenEvents.push(JSON.parse(chunk.trim())); }
        }
      };

      inst.recordLiveInteraction({ type: 'viewers', count: 320 });
      inst.recordLiveInteraction({ type: 'like', user: '@fan_a', count: 15 });
      inst.recordLiveInteraction({ type: 'follow', user: '@fan_b' });
      inst.recordLiveInteraction({ type: 'gift', user: '@whale_one', coins: 100, repeatCount: 2 });
      inst.recordLiveInteraction({ type: 'gift', user: '@whale_two', coins: 30, repeatCount: 1, _alreadySentToDance: true });

      const summary = inst.getSummary();
      assert.equal(summary.monetization.totalCoins, 230);
      assert.equal(summary.monetization.estimatedUsd, 1.15);
      assert.equal(summary.monetization.totalGifts, 3);
      assert.equal(summary.monetization.totalLikes, 15);
      assert.equal(summary.monetization.totalFollows, 1);
      assert.equal(summary.monetization.peakViewers, 320);
      assert.equal(summary.monetization.topGifters[0].user, 'whale_one');
      assert.equal(summary.monetization.topGifters[0].coins, 200);
      // 4 events sent to danceProc because the 5th had _alreadySentToDance=true
      assert.equal(writtenEvents.length, 4);

      for (const style of expectedStyles) {
        assert.equal(inst.updateDanceConfigLive({ style }).style, style);
        assert.equal(writtenEvents.filter((event) => event.type === 'style').at(-1).style, style);
      }

      const updatedDp = inst.updateDanceConfigLive({
        style: 'arena_royale',
        goalCoins: 1500,
        teamA: 'RD',
        teamB: 'PR',
        giftHudMode: 'floating',
        giftHudPos: 'bottom_right',
        giftHudTitle: 'PODERES LIVE',
        giftLabels: { rose: 'Misil 1x', hand_hearts: 'Nuke Total' }
      });
      assert.equal(updatedDp.style, 'arena_royale');
      assert.equal(updatedDp.goalCoins, 1500);
      assert.equal(updatedDp.teamA, 'RD');
      assert.equal(updatedDp.teamB, 'PR');
      assert.equal(updatedDp.giftHudMode, 'floating');
      assert.equal(updatedDp.giftHudPos, 'bottom_right');
      assert.equal(updatedDp.giftHudTitle, 'PODERES LIVE');
      assert.equal(updatedDp.giftLabels.rose, 'Misil 1x');
      assert.equal(writtenEvents.some((e) => e.type === 'style' && e.style === 'arena_royale'), true);
      assert.equal(writtenEvents.some((e) => e.type === 'goal' && e.target === 1500), true);
      assert.equal(writtenEvents.some((e) => e.type === 'teams' && e.teamA === 'RD' && e.teamB === 'PR'), true);
      assert.equal(writtenEvents.some((e) => e.type === 'hud' && e.giftHudPos === 'bottom_right' && e.giftLabels?.rose === 'Misil 1x'), true);
      const teamBattleDp = inst.updateDanceConfigLive({ style: 'team_battle' });
      assert.equal(teamBattleDp.style, 'faction_war');
      const aliasedDp = inst.updateDanceConfigLive({ style: 'vip_race' });
      assert.equal(aliasedDp.style, 'spinner_clash');

      // Verify sfxEnabled: true switches dance_party audio to pipe:3 + LiveAudioMixer polyphonic SFX works
      const sfxInst = new StreamInstance({ id: 'live-sfx-test', listenPort: 19393, vaapiSupported: false });
      sfxInst.config = {
        mode: 'dance_party',
        quality: '720p30',
        encoder: 'x264',
        donation: { enabled: false },
        danceParty: { style: 'faction_war', lang: 'es', sfxEnabled: true, giftHudMode: 'floating', musicTrack: '' }
      };
      const sfxArgs = sfxInst._buildFfmpegArgs('rtmp://10.200.9.2:19393/live/obs');
      assert.ok(sfxArgs.includes('pipe:3'), 'sfxEnabled dance_party must read mixed PCM audio from pipe:3');
      assert.equal(sfxArgs.includes('-stream_loop'), false, 'pipe:3 mode should not use direct -stream_loop');
      await sfxInst.destroy();

      const mixer = new LiveAudioMixer({ mode: 'silent' });
      const requiredCues = [
        'cannon', 'explosion', 'laser', 'missile', 'clash', 'nuke_siren', 'nuke_boom',
        'titan', 'victory', 'ring_out', 'nova_blast', 'shield_up', 'like_boost', 'member_join', 'heli_deploy'
      ];
      for (const cue of requiredCues) {
        assert.equal(mixer.playSfx(cue, 0.85), true, `playSfx should load studio WAV for ${cue}`);
      }
      assert.equal(mixer.activeSfx.length, 8, 'polyphony cap should allow 8 concurrent realistic SFX voices');
      const mixed = mixer._mixActiveSfxInto(null, 0);
      assert.equal(mixed.length, 3528);
      assert.ok(mixed.some((b) => b !== 0), 'mixed SFX PCM frame must contain non-zero audio');
      // Verify variant cycling avoids repeating the exact same cannon variant consecutively
      mixer.activeSfx = [];
      mixer.playSfx('cannon', 0.8);
      const firstCannonPcm = mixer.activeSfx[0].pcm;
      mixer.playSfx('cannon', 0.8);
      const secondCannonPcm = mixer.activeSfx[1].pcm;
      assert.notEqual(firstCannonPcm, secondCannonPcm, 'consecutive cannon triggers should alternate realistic variants');
      mixer.stop();

      // Verify antiRestriction adds video eq and audio fingerprint micro-shift on restreams
      const rsInst = new StreamInstance({ id: 'live-anti-restream', listenPort: 19394, vaapiSupported: false });
      rsInst.config = {
        mode: 'vertical_blur',
        quality: '720p30',
        encoder: 'x264',
        antiRestriction: true,
        donation: { enabled: false }
      };
      const rsArgs = rsInst._buildFfmpegArgs('rtmp://127.0.0.1:19394/live/obs', null);
      const fg = rsArgs[rsArgs.indexOf('-filter_complex') + 1];
      assert.match(fg, /eq=contrast=1\.02:saturation=1\.04/);
      assert.ok(rsArgs.includes('-af'));
      await rsInst.destroy();
    } finally {
      inst.danceProc = null;
      await inst.destroy();
    }
  });
});
