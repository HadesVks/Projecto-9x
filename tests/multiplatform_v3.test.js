import assert from 'node:assert/strict';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { describe, it } from 'node:test';
import { AccountStore } from '../account_store.js';
import { KidsShortsBridge } from '../kids_shorts_bridge.js';
import {
  FacebookReelsStudio,
  discoverFacebookPages,
  exchangeForLongLivedUserToken,
  inspectFacebookToken,
  publishFacebookReel,
  verifyFacebookPage
} from '../facebook_reels.js';
import { QUALITY_PROFILES, StreamInstance } from '../stream_engine.js';

describe('Projecto 9x v3.0 — Multi-Platform Monetizer (TikTok · YouTube · Facebook)', () => {
  it('KidsShortsBridge gestiona programación, OAuth enmascarado, historial y bloquea path traversal', () => {
    const tmpBase = fs.mkdtempSync(path.join(os.tmpdir(), 'p9x-ks-'));
    fs.mkdirSync(path.join(tmpBase, 'scripts'), { recursive: true });
    fs.mkdirSync(path.join(tmpBase, 'config'), { recursive: true });
    fs.mkdirSync(path.join(tmpBase, 'output'), { recursive: true });
    fs.mkdirSync(path.join(tmpBase, 'temp'), { recursive: true });
    fs.writeFileSync(path.join(tmpBase, 'scripts', 'ai_viral_director.py'), '# stub\n');
    fs.writeFileSync(
      path.join(tmpBase, 'historial_basura.md'),
      '- Fecha: 2026-11-19 13:30:00 | Cuenta: hades | Plantilla: mystery_doors | Personaje: roblox_seek | Video: short_mystery_doors_hades_111.mp4 | VLM: 9/10 | Status: simulated\n'
    );
    fs.writeFileSync(path.join(tmpBase, 'output', 'short_mystery_doors_hades_111.mp4'), Buffer.alloc(1024, 1));

    const ks = new KidsShortsBridge({ baseDir: tmpBase, enableScheduler: false });
    assert.equal(ks.available, true);
    assert.equal(ks.getNextRotationAccount(), 'angel');

    // Path traversal blocked
    assert.equal(ks.resolveVideoPath('../config/youtube_accounts.json'), null);
    assert.ok(ks.resolveVideoPath('short_mystery_doors_hades_111.mp4'));

    // Update schedule & settings
    ks.updateSettings({
      enabled: false,
      maxOutputVideos: 20,
      schedule: [{ time: '14:00', account: 'angel', template: 'trivia_quiz', enabled: true }]
    });
    const snap = ks.getStateSnapshot();
    assert.equal(snap.settings.enabled, false);
    assert.equal(snap.settings.maxOutputVideos, 20);
    assert.equal(snap.settings.schedule.length, 1);
    assert.equal(snap.settings.schedule[0].account, 'angel');
    assert.equal(snap.videos.length, 1);

    // OAuth secrets are stored securely & never leaked raw in summary
    const oauthSummary = ks.updateChannelOAuth('hades', {
      clientId: '1234567890-abc.apps.googleusercontent.com',
      clientSecret: 'GOCSPX-super-secret-value',
      refreshToken: '1//0g-refresh-token-secret'
    });
    const hadesOauth = oauthSummary.find((c) => c.id === 'hades');
    assert.equal(hadesOauth.connected, true);
    assert.equal(hadesOauth.mode, 'live_oauth');
    assert.ok(hadesOauth.clientIdMasked.includes('****'));
    assert.equal(JSON.stringify(oauthSummary).includes('GOCSPX-super-secret-value'), false);
    assert.equal(JSON.stringify(oauthSummary).includes('1//0g-refresh-token-secret'), false);

    // Delete video cleanly
    ks.deleteVideo('short_mystery_doors_hades_111.mp4');
    assert.equal(ks.listVideos().length, 0);

    ks.destroy();
    fs.rmSync(tmpBase, { recursive: true, force: true });
  });

  it('AccountStore soporta cuentas Facebook (Page ID + Token Reels y/o RTMPS) y YouTube con ytChannelKey', () => {
    const tmpDir = fs.mkdtempSync(path.join(os.tmpdir(), 'p9x-acc3-'));
    const store = new AccountStore({
      configPath: path.join(tmpDir, 'config.json'),
      accountsDir: path.join(tmpDir, 'accounts'),
      disableLegacyMigration: true
    });

    const fbSafe = store.createAccount({
      name: 'Mi Página Viral FB',
      platform: 'facebook',
      fbPageId: '104599887766554',
      fbAccessToken: 'EAAGm0PX4ZCpsBA_test_long_page_access_token_12345'
    });
    assert.equal(fbSafe.platform, 'facebook');
    assert.equal(fbSafe.fbPageId, '104599887766554');
    assert.equal(fbSafe.hasFbToken, true);
    assert.ok(fbSafe.fbTokenMasked.includes('****'));
    assert.equal(JSON.stringify(fbSafe).includes('EAAGm0PX4ZCpsBA_test_long_page_access_token_12345'), false);

    const fbRaw = store.getAccountRaw(fbSafe.id);
    assert.equal(fbRaw.fbAccessToken, 'EAAGm0PX4ZCpsBA_test_long_page_access_token_12345');

    const ytSafe = store.createAccount({
      name: 'Hades YouTube Live',
      platform: 'youtube',
      rtmpServer: 'rtmp://a.rtmp.youtube.com/live2/',
      streamKey: 'abcd-efgh-ijkl-mnop',
      ytChannelKey: 'hades'
    });
    assert.equal(ytSafe.platform, 'youtube');
    assert.equal(ytSafe.ytChannelKey, 'hades');
    assert.equal(ytSafe.hasStreamKey, true);

    fs.rmSync(tmpDir, { recursive: true, force: true });
  });

  it('Facebook Graph API v25.0 verifica Página, publica Reel en 3 fases y sincroniza seguidores', async () => {
    const tmpDir = fs.mkdtempSync(path.join(os.tmpdir(), 'p9x-fb-'));
    const fakeMp4 = path.join(tmpDir, 'reel.mp4');
    fs.writeFileSync(fakeMp4, Buffer.from('00000018667479706d703432', 'hex'));

    const calls = [];
    const mockFetch = async (url, opts = {}) => {
      calls.push({ url: String(url), method: opts.method || 'GET', headers: opts.headers || {} });
      const u = String(url);
      if (u.includes('fields=id,name,followers_count')) {
        return {
          ok: true,
          status: 200,
          json: async () => ({ id: '104599887766554', name: 'Viral Gaming Page', followers_count: 4250, fan_count: 4100 })
        };
      }
      if (u.includes('/video_reels') && String(opts.body || '').includes('upload_phase=start')) {
        return {
          ok: true,
          status: 200,
          json: async () => ({ video_id: '9988776655', upload_url: 'https://rupload.facebook.com/video-upload/v25.0/9988776655' })
        };
      }
      if (u.includes('rupload.facebook.com')) {
        return {
          ok: true,
          status: 200,
          json: async () => ({ success: true })
        };
      }
      if (u.includes('/video_reels') && String(opts.body || '').includes('upload_phase=finish')) {
        return {
          ok: true,
          status: 200,
          json: async () => ({ success: true, post_id: '104599887766554_9988776655' })
        };
      }
      return { ok: false, status: 404, json: async () => ({ error: { message: 'unexpected' } }) };
    };

    const ver = await verifyFacebookPage({
      pageId: '104599887766554',
      accessToken: 'EAAGm0PX4ZCpsBA_test_long_page_access_token_12345',
      fetchImpl: mockFetch
    });
    assert.equal(ver.ok, true);
    assert.equal(ver.followersCount, 4250);

    const pub = await publishFacebookReel({
      pageId: '104599887766554',
      accessToken: 'EAAGm0PX4ZCpsBA_test_long_page_access_token_12345',
      videoPath: fakeMp4,
      description: 'Test Reel #reels',
      fetchImpl: mockFetch
    });
    assert.equal(pub.ok, true);
    assert.equal(pub.videoId, '9988776655');
    assert.equal(calls.length, 4);

    // FacebookReelsStudio campaign + follower sync
    const store = new AccountStore({
      configPath: path.join(tmpDir, 'config.json'),
      accountsDir: path.join(tmpDir, 'accounts'),
      disableLegacyMigration: true
    });
    const fbAcc = store.createAccount({
      name: 'Viral Gaming Page',
      platform: 'facebook',
      fbPageId: '104599887766554',
      fbAccessToken: 'EAAGm0PX4ZCpsBA_test_long_page_access_token_12345'
    });
    const studio = new FacebookReelsStudio({
      store,
      statePath: path.join(tmpDir, 'fb_state.json'),
      enableScheduler: false,
      fetchImpl: mockFetch
    });
    const camp = studio.upsertCampaign({ accountId: fbAcc.id, niche: 'gaming', goalFollowers: 10000, enabled: true });
    await studio.syncPageFollowers(camp.id);
    const snap = studio.getStateSnapshot();
    assert.equal(snap.campaigns[0].currentFollowers, 4250);
    assert.equal(snap.summary.connectedPages, 1);

    studio.destroy();
    fs.rmSync(tmpDir, { recursive: true, force: true });
  });

  it('StreamInstance soporta 480p30 y preserva extraDestinations para Simulcast en Roblox YouTube/TikTok', () => {
    assert.ok(QUALITY_PROFILES['480p30']);
    assert.equal(QUALITY_PROFILES['480p30'].width, 480);
    assert.equal(QUALITY_PROFILES['480p30'].height, 854);

    const inst = new StreamInstance({ id: 'rbx-yt-sim', vaapiSupported: false });
    // Prevent real ffmpeg spawn; just verify config normalization & tee args
    inst.config = {
      mode: 'roblox_live',
      quality: '480p30',
      extraDestinations: [
        { id: 'yt-1', name: 'YouTube Live', platform: 'youtube', url: 'rtmp://a.rtmp.youtube.com/live2/yt-key' },
        { id: 'fb-1', name: 'Facebook Live', platform: 'facebook', url: 'rtmps://live-api-s.facebook.com:443/rtmp/fb-key' }
      ]
    };
    const out = inst._appendRtmpOutputArgs([], 'rtmp://10.200.9.2:19350/live/obs');
    const tee = out[out.length - 1];
    assert.ok(tee.includes('rtmp://a.rtmp.youtube.com/live2/yt-key'));
    assert.ok(tee.includes('rtmps://live-api-s.facebook.com:443/rtmp/fb-key'));
  });

  it('YouTube OAuth2 PKCE configura Google App, intercambia código y verifica canal sin filtrar secretos', async () => {
    const tmpBase = fs.mkdtempSync(path.join(os.tmpdir(), 'p9x-yt-oauth-'));
    fs.mkdirSync(path.join(tmpBase, 'scripts'), { recursive: true });
    fs.mkdirSync(path.join(tmpBase, 'config'), { recursive: true });
    fs.mkdirSync(path.join(tmpBase, 'output'), { recursive: true });
    fs.mkdirSync(path.join(tmpBase, 'temp'), { recursive: true });
    fs.writeFileSync(path.join(tmpBase, 'scripts', 'ai_viral_director.py'), '# stub\n');

    const mockFetch = async (url, opts = {}) => {
      const u = String(url);
      if (u.startsWith('https://oauth2.googleapis.com/token')) {
        const body = String(opts.body || '');
        if (body.includes('grant_type=authorization_code')) {
          return {
            ok: true,
            status: 200,
            json: async () => ({
              access_token: 'ya29.test_access_token',
              refresh_token: '1//0g_test_refresh_secret_999'
            })
          };
        }
        return {
          ok: true,
          status: 200,
          json: async () => ({ access_token: 'ya29.refreshed_access_token' })
        };
      }
      if (u.includes('youtube/v3/channels')) {
        return {
          ok: true,
          status: 200,
          json: async () => ({
            items: [{
              id: 'UC_TEST_HADES_123',
              snippet: { title: 'Hades Shorts Oficial', customUrl: '@hades_shorts' },
              statistics: { subscriberCount: '12400' }
            }]
          })
        };
      }
      return { ok: false, status: 404, json: async () => ({ error: 'unexpected' }) };
    };

    const ks = new KidsShortsBridge({ baseDir: tmpBase, enableScheduler: false, fetchImpl: mockFetch });
    const appSummary = ks.saveGoogleAppCredentials({
      rawJson: JSON.stringify({
        installed: {
          client_id: '999888777-abcd.apps.googleusercontent.com',
          client_secret: 'GOCSPX-top_secret_google_app_key'
        }
      })
    });
    assert.equal(appSummary.configured, true);
    assert.equal(appSummary.clientType, 'installed');
    assert.equal(JSON.stringify(appSummary).includes('GOCSPX-top_secret_google_app_key'), false);

    const started = ks.startYouTubeOAuth('hades', {
      redirectUri: 'http://127.0.0.1:9090/oauth/youtube/callback'
    });
    assert.ok(started.authUrl.includes('accounts.google.com/o/oauth2/v2/auth'));
    assert.ok(started.authUrl.includes('code_challenge_method=S256'));
    assert.ok(started.authUrl.includes('access_type=offline'));

    const callbackUrl = `http://127.0.0.1:9090/oauth/youtube/callback?state=${encodeURIComponent(started.state)}&code=4/0A_MOCK_AUTH_CODE`;
    const completed = await ks.completeYouTubeOAuth({ codeOrUrl: callbackUrl, channelId: 'hades' });
    assert.equal(completed.ok, true);
    assert.equal(completed.youtubeTitle, 'Hades Shorts Oficial');
    assert.equal(completed.youtubeHandle, '@hades_shorts');
    assert.equal(completed.subscriberCount, 12400);

    const hadesCh = completed.channels.find((c) => c.id === 'hades');
    assert.equal(hadesCh.connected, true);
    assert.equal(JSON.stringify(completed).includes('1//0g_test_refresh_secret_999'), false);
    assert.equal(JSON.stringify(completed).includes('GOCSPX-top_secret_google_app_key'), false);

    const verified = await ks.verifyChannelOAuth('angel').catch((e) => ({ err: e.message }));
    assert.ok(verified.err);
    const verifiedOk = await ks.verifyChannelOAuth('hades');
    assert.equal(verifiedOk.ok, true);
    assert.equal(verifiedOk.meta.title, 'Hades Shorts Oficial');

    ks.destroy();
    fs.rmSync(tmpBase, { recursive: true, force: true });
  });

  it('Facebook canjea token temporal a Page Token Permanente y conecta Páginas sin exponer tokens', async () => {
    const tmpDir = fs.mkdtempSync(path.join(os.tmpdir(), 'p9x-fb-perm-'));
    const mockFetch = async (url) => {
      const u = String(url);
      if (u.includes('/oauth/access_token') && u.includes('fb_exchange_token')) {
        return {
          ok: true,
          status: 200,
          json: async () => ({
            access_token: 'EAAG_LONG_LIVED_USER_TOKEN_SECRET',
            token_type: 'bearer',
            expires_in: 5184000
          })
        };
      }
      if (u.includes('/me/accounts')) {
        return {
          ok: true,
          status: 200,
          json: async () => ({
            data: [
              {
                id: '555666777888',
                name: 'Clips Virales RD',
                access_token: 'EAAG_PERMANENT_PAGE_TOKEN_SECRET_XYZ',
                followers_count: 8900,
                fan_count: 8500,
                tasks: ['MANAGE', 'CREATE_CONTENT']
              }
            ]
          })
        };
      }
      if (u.includes('/debug_token')) {
        return {
          ok: true,
          status: 200,
          json: async () => ({
            data: {
              app_id: '112233445566',
              type: 'PAGE',
              is_valid: true,
              expires_at: 0,
              scopes: ['pages_show_list', 'pages_manage_posts']
            }
          })
        };
      }
      if (u.includes('555666777888?fields=id,name,followers_count')) {
        return {
          ok: true,
          status: 200,
          json: async () => ({ id: '555666777888', name: 'Clips Virales RD', followers_count: 8950, fan_count: 8500 })
        };
      }
      return { ok: false, status: 404, json: async () => ({ error: { message: 'not found' } }) };
    };

    const ex = await exchangeForLongLivedUserToken({
      appId: '112233445566',
      appSecret: 'fb_app_secret_999',
      shortToken: 'EAAG_SHORT_TEMP_TOKEN_123456',
      fetchImpl: mockFetch
    });
    assert.equal(ex.accessToken, 'EAAG_LONG_LIVED_USER_TOKEN_SECRET');

    const pages = await discoverFacebookPages({ accessToken: ex.accessToken, fetchImpl: mockFetch });
    assert.equal(pages.length, 1);
    assert.equal(pages[0].pageId, '555666777888');

    const dbg = await inspectFacebookToken({
      inputToken: pages[0].accessToken,
      appId: '112233445566',
      appSecret: 'fb_app_secret_999',
      fetchImpl: mockFetch
    });
    assert.equal(dbg.neverExpires, true);

    const store = new AccountStore({
      configPath: path.join(tmpDir, 'config.json'),
      accountsDir: path.join(tmpDir, 'accounts'),
      disableLegacyMigration: true
    });
    const studio = new FacebookReelsStudio({
      store,
      statePath: path.join(tmpDir, 'fb_state.json'),
      enableScheduler: false,
      fetchImpl: mockFetch
    });

    const disc = await studio.exchangeAndDiscoverPages({
      appId: '112233445566',
      appSecret: 'fb_app_secret_999',
      token: 'EAAG_SHORT_TEMP_TOKEN_123456'
    });
    assert.equal(disc.exchangedLongLived, true);
    assert.equal(disc.pages.length, 1);
    assert.equal(disc.pages[0].permanentToken, true);
    assert.equal(JSON.stringify(disc).includes('EAAG_PERMANENT_PAGE_TOKEN_SECRET_XYZ'), false);
    assert.equal(JSON.stringify(disc).includes('fb_app_secret_999'), false);

    const conn = studio.connectDiscoveredPage({
      discoveryToken: disc.discoveryToken,
      pageId: '555666777888'
    });
    assert.equal(conn.ok, true);
    assert.equal(conn.account.fbPageId, '555666777888');
    assert.equal(conn.account.hasFbToken, true);
    assert.equal(store.getAccountRaw(conn.account.id).fbAccessToken, 'EAAG_PERMANENT_PAGE_TOKEN_SECRET_XYZ');

    const inspected = await studio.inspectStoredAccount(conn.account.id);
    assert.equal(inspected.ok, true);
    assert.equal(inspected.pageInfo.followersCount, 8950);
    assert.equal(inspected.tokenInfo.neverExpires, true);
    assert.ok(inspected.statusText.includes('Token Permanente'));

    studio.destroy();
    fs.rmSync(tmpDir, { recursive: true, force: true });
  });

  it('KidsShortsBridge V4 parsea Titulo/QA en historial y expone metadatos enriquecidos por video', () => {
    const tmpBase = fs.mkdtempSync(path.join(os.tmpdir(), 'p9x-ks-v4-'));
    fs.mkdirSync(path.join(tmpBase, 'scripts'), { recursive: true });
    fs.mkdirSync(path.join(tmpBase, 'config'), { recursive: true });
    fs.mkdirSync(path.join(tmpBase, 'output'), { recursive: true });
    fs.mkdirSync(path.join(tmpBase, 'temp'), { recursive: true });
    fs.writeFileSync(path.join(tmpBase, 'scripts', 'ai_viral_director.py'), '# stub\n');
    fs.writeFileSync(
      path.join(tmpBase, 'historial_basura.md'),
      '- Fecha: 2026-11-22 18:00:00 | Cuenta: hades | Plantilla: mystery_doors | Personaje: roblox_seek | Video: short_mystery_doors_hades_222.mp4 | VLM: 10/10 | Status: local_only | Titulo: ¡Solo 1 puerta te salva de Seek! #Shorts #RobloxDoors\n'
    );
    const mp4 = path.join(tmpBase, 'output', 'short_mystery_doors_hades_222.mp4');
    fs.writeFileSync(mp4, Buffer.alloc(1024, 1));
    fs.writeFileSync(`${mp4}.meta.json`, JSON.stringify({
      title: '¡Solo 1 puerta te salva de Seek! #Shorts #RobloxDoors',
      game: 'Roblox Doors',
      hook_text: 'Elige puerta 1, 2 o 3',
      reveal_text: 'La puerta 2 era segura',
      ai_used: true,
      vlm_score: 10,
      upload_status: 'local_only'
    }));

    const ks = new KidsShortsBridge({ baseDir: tmpBase, enableScheduler: false });
    const hist = ks.parseHistoryEntries();
    assert.equal(hist.length, 1);
    assert.equal(hist[0].title, '¡Solo 1 puerta te salva de Seek! #Shorts #RobloxDoors');
    assert.equal(hist[0].vlmScore, '10/10');

    const vids = ks.listVideos();
    assert.equal(vids.length, 1);
    assert.equal(vids[0].game, 'Roblox Doors');
    assert.equal(vids[0].hookText, 'Elige puerta 1, 2 o 3');
    assert.equal(vids[0].aiUsed, true);

    ks.destroy();
    fs.rmSync(tmpBase, { recursive: true, force: true });
  });

  it('KidsShortsBridge gestiona cookies Zendriver (JSON/Header), fallback de modo y omite canales bloqueados en lote', async () => {
    const tmpBase = fs.mkdtempSync(path.join(os.tmpdir(), 'p9x-ks-zd-'));
    const tmpZd = path.join(tmpBase, 'zd_data');
    fs.mkdirSync(path.join(tmpBase, 'scripts'), { recursive: true });
    fs.mkdirSync(path.join(tmpBase, 'config'), { recursive: true });
    fs.mkdirSync(path.join(tmpBase, 'output'), { recursive: true });
    fs.mkdirSync(path.join(tmpBase, 'temp'), { recursive: true });
    fs.writeFileSync(path.join(tmpBase, 'scripts', 'ai_viral_director.py'), '# stub\n');
    fs.writeFileSync(
      path.join(tmpBase, 'config', 'youtube_accounts.json'),
      JSON.stringify({
        angel: {
          channel_name: 'Angel',
          client_id: 'cid-test.apps.googleusercontent.com',
          client_secret: 'csec-test',
          refresh_token: '1//expired',
          oauth_expired: true,
          last_oauth_error: 'Token OAuth expirado (Google Testing 7d).'
        }
      })
    );
    const mp4 = path.join(tmpBase, 'output', 'short_pause_challenge_angel_999.mp4');
    fs.writeFileSync(mp4, Buffer.alloc(1024, 1));
    fs.writeFileSync(`${mp4}.meta.json`, JSON.stringify({
      title: 'Reto Angel #Shorts',
      account: 'angel',
      upload_status: 'oauth_expired'
    }));

    const ks = new KidsShortsBridge({ baseDir: tmpBase, zendriverDataDir: tmpZd, enableScheduler: false });

    // 1. Con OAuth expirado y sin cookies Zendriver, el canal no puede subir y el lote lo omite sin fallar
    let angel = ks.getOAuthSummary().find((c) => c.id === 'angel');
    assert.equal(angel.mode, 'oauth_expired');
    assert.equal(angel.canUpload, false);

    const batch = await ks.uploadPendingSimulated({ maxCount: 6 });
    assert.equal(batch.uploaded, 0);
    assert.equal(batch.skipped, 1);
    assert.equal(batch.items[0].status, 'skipped_auth');

    // 2. Rechaza cookies sin SID/SAPISID
    assert.throws(() => ks.saveZendriverCookies('angel', 'PREF=tz=America.Santo_Domingo'), /SID|SAPISID/);

    // 3. Acepta Cookie header válido y cambia modo a zendriver_fallback
    const saved = ks.saveZendriverCookies('angel', 'SID=abc123; SAPISID=xyz789; PREF=f1=50000000');
    assert.equal(saved.ok, true);
    assert.equal(saved.count, 3);
    angel = ks.getOAuthSummary().find((c) => c.id === 'angel');
    assert.equal(angel.hasZendriverCookies, true);
    assert.equal(angel.mode, 'zendriver_fallback');
    assert.equal(angel.canUpload, true);

    // 4. Eliminar cookies devuelve el modo a oauth_expired
    ks.deleteZendriverCookies('angel');
    angel = ks.getOAuthSummary().find((c) => c.id === 'angel');
    assert.equal(angel.hasZendriverCookies, false);
    assert.equal(angel.mode, 'oauth_expired');
    assert.equal(angel.canUpload, false);

    ks.destroy();
    fs.rmSync(tmpBase, { recursive: true, force: true });
  });

  it('KidsShortsBridge aplica jitter humano, orden cronológico, estado Anti-Bot y reset de Circuit Breaker', () => {
    const tmpBase = fs.mkdtempSync(path.join(os.tmpdir(), 'p9x-ks-antibot-'));
    fs.mkdirSync(path.join(tmpBase, 'scripts'), { recursive: true });
    fs.mkdirSync(path.join(tmpBase, 'config'), { recursive: true });
    fs.mkdirSync(path.join(tmpBase, 'data'), { recursive: true });
    fs.mkdirSync(path.join(tmpBase, 'output'), { recursive: true });
    fs.writeFileSync(path.join(tmpBase, 'scripts', 'ai_viral_director.py'), '# mock\n');
    fs.writeFileSync(path.join(tmpBase, 'data', 'production_history.json'), JSON.stringify([
      { ts: '2026-12-01', account: 'hades', template: 'mystery_doors', character: 'poppy_dogday', title: 'Test 1' },
      { ts: '2026-12-01', account: 'angel', template: 'pause_challenge', character: 'minecraft_zombie', title: 'Test 2' }
    ]));
    const futureIso = new Date(Date.now() + 3 * 3600 * 1000).toISOString();
    fs.writeFileSync(path.join(tmpBase, 'config', 'youtube_accounts.json'), JSON.stringify({
      hades: {
        channel_name: 'Hades',
        client_id: 'cid',
        client_secret: 'csec',
        refresh_token: 'rtok',
        quota_blocked_until: futureIso,
        last_quota_error: 'HTTP 403 quotaExceeded'
      }
    }, null, 2));

    const ks = new KidsShortsBridge({ baseDir: tmpBase, enableScheduler: false });
    const updated = ks.updateSettings({
      jitterMin: 14,
      minGlobalGapMin: 25,
      schedule: [
        { time: '22:40', account: 'itskacks', enabled: true },
        { time: '09:10', account: 'hades', enabled: true },
        { time: '14:05', account: 'angel', enabled: true }
      ]
    });
    assert.equal(updated.jitterMin, 14);
    assert.equal(updated.minGlobalGapMin, 25);
    assert.deepEqual(updated.schedule.map((s) => s.time), ['09:10', '14:05', '22:40']);

    const snap = ks.getStateSnapshot();
    assert.equal(snap.antiBot.structuredHistoryCount, 2);
    assert.equal(snap.antiBot.thumbnailsDisabled, true);
    assert.equal(snap.antiBot.quotaBlockedCount, 1);
    assert.ok(snap.nextSlotInfo && snap.nextSlotInfo.effectiveTime);
    for (const s of snap.settings.schedule) {
      assert.match(s.effectiveTime, /^\d{2}:\d{2}$/);
      const mm = Number(s.effectiveTime.split(':')[1]);
      assert.notEqual(mm % 15, 0);
    }

    const hadesBefore = snap.channels.find((c) => c.id === 'hades');
    assert.equal(hadesBefore.quotaBlocked, true);

    ks.resetQuotaBreaker('hades');
    const snapAfter = ks.getStateSnapshot();
    assert.equal(snapAfter.antiBot.quotaBlockedCount, 0);
    assert.equal(snapAfter.channels.find((c) => c.id === 'hades').quotaBlocked, false);

    ks.destroy();
    fs.rmSync(tmpBase, { recursive: true, force: true });
  });

  it('FacebookReelsStudio.runCampaignNow usa growth.discovery.searchVideos y espera startClipRenderJob async', async () => {
    const { EventEmitter } = await import('node:events');
    const tmpDir = fs.mkdtempSync(path.join(os.tmpdir(), 'p9x-fb-run-'));
    const store = new AccountStore({
      configPath: path.join(tmpDir, 'config.json'),
      accountsDir: path.join(tmpDir, 'accounts'),
      disableLegacyMigration: true
    });
    const fbAcc = store.createAccount({
      name: 'FB Test Page',
      platform: 'facebook',
      fbPageId: '104599887766554',
      fbAccessToken: 'EAAGm0PX4ZCpsBA_test_long_page_access_token_12345'
    });

    const mockGrowth = new EventEmitter();
    let capturedRenderOpts = null;
    mockGrowth.discovery = {
      searchVideos: async () => ({
        success: true,
        items: [{ watch_url: 'https://www.youtube.com/watch?v=dQw4w9WgXcQ', title: 'Momento epico gaming' }]
      })
    };
    mockGrowth.startClipRenderJob = async (opts) => {
      capturedRenderOpts = opts;
      const job = { id: 'clip_fb_test', status: 'rendering' };
      setTimeout(() => {
        mockGrowth.emit('growth_clip_job', {
          id: 'clip_fb_test',
          status: 'ready',
          clip: { id: 'clip_fb_test', filename: 'clip_fb_test.mp4', hashtags: ['#gaming', '#viral'] }
        });
      }, 10);
      return job;
    };

    const studio = new FacebookReelsStudio({
      store,
      growth: mockGrowth,
      statePath: path.join(tmpDir, 'fb_state.json'),
      enableScheduler: false
    });
    const camp = studio.upsertCampaign({
      accountId: fbAcc.id,
      niche: 'gaming',
      autoPublish: false,
      enabled: true
    });
    const origFetch = globalThis.fetch;
    globalThis.fetch = async () => ({
      ok: true,
      status: 200,
      json: async () => ({
        choices: [{
          message: {
            content: JSON.stringify({
              hookText: 'NO VAS A CREER ESTO',
              caption: 'Increíble jugada en el último segundo ¿qué opinas?',
              hashtags: ['#gaming', '#reels', '#viral', '#clips', '#fyp']
            })
          }
        }]
      })
    });
    try {
      const res = await studio.runCampaignNow(camp.id);
      assert.equal(res.ok, true);
      assert.equal(res.clip.id, 'clip_fb_test');
      assert.equal(Array.isArray(capturedRenderOpts.hashtags), true);
      assert.equal(capturedRenderOpts.hookText, 'NO VAS A CREER ESTO');
      assert.equal(mockGrowth.listenerCount('growth_clip_job'), 0);
    } finally {
      globalThis.fetch = origFetch;
      studio.destroy();
      fs.rmSync(tmpDir, { recursive: true, force: true });
    }
  });
});
