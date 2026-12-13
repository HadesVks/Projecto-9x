import { describe, it } from 'node:test';
import assert from 'node:assert/strict';
import fs from 'fs';
import os from 'os';
import path from 'path';

import { AccountStore } from '../account_store.js';
import { StreamInstance, StreamManager, resolveStreamLiveGoalConfig } from '../stream_engine.js';

async function withTempDir(fn) {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'p9x-test-'));
  try {
    return await fn(dir);
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
}

describe('Streamlabs & RapidAPI quota integration', () => {
  it('stores Streamlabs tokens securely, masks output, verifies, and searches categories', async () => {
    await withTempDir(async (tmpDir) => {
      const runnerCalls = [];
      const store = new AccountStore({
        configPath: path.join(tmpDir, 'config.json'),
        accountsDir: path.join(tmpDir, 'accounts'),
        disableLegacyMigration: true,
        tiktokRunner: async (args) => {
          runnerCalls.push(args);
          if (args.includes('--verify')) {
            return {
              stdout: JSON.stringify({
                valid: true,
                authenticated: true,
                auth_mode: 'streamlabs',
                can_stream: true,
                application_status: 'approved',
                status_text: 'Ready (Streamlabs • approved)',
                account: 'sl_creator',
                followers_count: 1450
              })
            };
          }
          if (args.includes('--streamlabs-categories')) {
            return {
              stdout: JSON.stringify({
                ok: true,
                categories: [
                  { full_name: 'IRL / Chatting', game_mask_id: '1001' },
                  { full_name: 'Other', game_mask_id: '' }
                ]
              })
            };
          }
          throw new Error(`Unexpected runner args: ${args.join(' ')}`);
        }
      });

      const created = store.createAccount({
        name: 'Cuenta SL',
        platform: 'tiktok',
        authType: 'streamlabs',
        streamlabsToken: 'Bearer sl_secret_token_1234567890abcdef',
        streamlabsCategory: '1001',
        streamlabsCategoryName: 'IRL / Chatting'
      });

      assert.equal(created.authType, 'streamlabs');
      assert.equal(created.hasStreamlabsToken, true);
      assert.equal(created.streamlabsTokenMasked, 'sl_s****cdef');
      assert.equal('streamlabsToken' in created, false);

      const raw = store.getAccountRaw(created.id);
      assert.ok(raw.streamlabsAbsPath && fs.existsSync(raw.streamlabsAbsPath));
      assert.equal(fs.statSync(raw.streamlabsAbsPath).mode & 0o777, 0o600);

      const verifyRes = await store.verifyTikTokAccount(created.id);
      assert.equal(verifyRes.can_stream, true);
      assert.deepEqual(runnerCalls[0].slice(0, 5), [
        '--verify',
        '--auth-mode',
        'streamlabs',
        '--token-file',
        raw.streamlabsAbsPath
      ]);

      const refreshed = store.listAccountsSafe().find((a) => a.id === created.id);
      assert.equal(refreshed.verified, true);
      assert.equal(refreshed.username, 'sl_creator');
      assert.equal(refreshed.applicationStatus, 'approved');
      assert.equal(refreshed.followersCount, 1450);

      const cats = await store.searchStreamlabsCategories(created.id, 'VeryLongGameQueryNameExceeding25Chars');
      assert.equal(cats.length, 2);
      const queryIdx = runnerCalls[1].indexOf('--query');
      assert.ok(queryIdx !== -1 && runnerCalls[1][queryIdx + 1].length <= 25);

      store.updateAccount(created.id, {
        streamlabsCategory: '',
        streamlabsCategoryName: 'Other'
      });
      const updated = store.listAccountsSafe().find((a) => a.id === created.id);
      assert.equal(updated.streamlabsCategory, '');
      assert.equal(updated.streamlabsCategoryName, 'Other');

      store.deleteAccount(created.id);
      assert.equal(fs.existsSync(path.dirname(raw.streamlabsAbsPath)), false);
    });
  });

  it('computes RapidAPI quota used, resetEpoch and ecoMode accurately', async () => {
    await withTempDir((tmpDir) => {
      const mgr = new StreamManager({});
      const healthyPath = path.join(tmpDir, 'quota_ok.json');
      fs.writeFileSync(
        healthyPath,
        JSON.stringify({ limit: '7000', remaining: '6733', reset: '59150', updated: 1794876983 }),
        'utf-8'
      );
      const qHealthy = mgr._readRapidApiQuota(healthyPath);
      assert.equal(qHealthy.limit, 7000);
      assert.equal(qHealthy.remaining, 6733);
      assert.equal(qHealthy.used, 267);
      assert.equal(qHealthy.resetEpoch, 1794876983 + 59150);
      assert.equal(qHealthy.pctLeft, 96);
      assert.equal(qHealthy.ecoMode, false);

      const lowPath = path.join(tmpDir, 'quota_low.json');
      fs.writeFileSync(
        lowPath,
        JSON.stringify({ limit: '7000', remaining: '850', reset: '12000', updated: 1794880000 }),
        'utf-8'
      );
      const qLow = mgr._readRapidApiQuota(lowPath);
      assert.equal(qLow.used, 6150);
      assert.equal(qLow.ecoMode, true);
    });
  });

  it('blocks unapproved Streamlabs accounts cleanly before spawning ffmpeg', async () => {
    const pipeline = new StreamInstance({
      id: 'live-test',
      listenPort: 19399,
      vaapiSupported: false,
      tiktokRunner: async () => ({ stdout: '{}' })
    });
    await assert.rejects(
      () => pipeline.start(
        { sourceUrl: 'https://www.youtube.com/watch?v=dQw4w9WgXcQ' },
        {
          id: 'acc-sl-unapproved',
          name: 'SL Test',
          platform: 'tiktok',
          authType: 'streamlabs',
          username: 'new_acc',
          verified: false,
          statusText: 'Sin permiso Streamlabs LIVE (not_eligible)',
          applicationStatus: 'not_eligible'
        }
      ),
      /Sin permiso|no tiene permiso LIVE aprobado en Streamlabs/i
    );
  });

  it('normalizes native TikTok LIVE Goal across modes and updates/cancels live via tiktokRunner', async () => {
    const dpGoal = resolveStreamLiveGoalConfig({
      mode: 'dance_party',
      danceParty: { style: 'faction_war', lang: 'es', nativeGiftGoal: true }
    });
    assert.equal(dpGoal.enabled, true);
    assert.match(dpGoal.description, /apoyar el LIVE/i);

    const rbxGoal = resolveStreamLiveGoalConfig({ mode: 'roblox_live' });
    assert.equal(rbxGoal.enabled, false);
    assert.match(rbxGoal.description, /apoyar el LIVE/i);

    const rsGoal = resolveStreamLiveGoalConfig({
      mode: 'vertical_blur',
      liveGoal: { enabled: true, description: 'Meta Restream', targets: { rose: 80, finger_heart: 20, doughnut: 10 } }
    });
    assert.equal(rsGoal.enabled, true);
    assert.equal(rsGoal.description, 'Meta Restream');
    assert.equal(rsGoal.targets.rose, 80);

    const calls = [];
    const inst = new StreamInstance({
      id: 'live-goal-test',
      listenPort: 19398,
      vaapiSupported: false,
      tiktokRunner: async (args) => {
        calls.push(args);
        if (args.includes('--set-live-goal')) {
          return {
            stdout: JSON.stringify({
              ok: true,
              live_goal_ok: true,
              live_goal_id: '7711999000111222333',
              live_goal_pinned: true
            })
          };
        }
        return {
          stdout: JSON.stringify({
            ok: true,
            live_goal_ok: false,
            live_goal_cancelled: true,
            live_goal_id: '',
            live_goal_pinned: false
          })
        };
      }
    });
    inst.status = 'running';
    inst.accountInfo = {
      id: 'acc-tt',
      name: 'TT Cookies',
      platform: 'tiktok',
      authType: 'cookies',
      cookiesAbsPath: '/tmp/fake_cookies.json'
    };
    inst.config = {
      mode: 'roblox_live',
      liveGoal: rbxGoal
    };
    inst.tiktokSession = { room_id: '7711462960153070350', share_url: 'https://tiktok.com/@test/live' };

    const upd = await inst.updateLiveGoal({ enabled: true, description: '1=Turbo 5=Hielo 30=VIP' });
    assert.equal(upd.tiktokSession.liveGoalOk, true);
    assert.equal(upd.tiktokSession.liveGoalPinned, true);
    assert.equal(upd.tiktokSession.liveGoalId, '7711999000111222333');
    assert.ok(calls[0].includes('--set-live-goal'));

    const off = await inst.updateLiveGoal({ enabled: false });
    assert.equal(off.liveGoal.enabled, false);
    assert.equal(off.tiktokSession.liveGoalOk, false);
    assert.ok(calls[1].includes('--cancel-live-goal'));
    await inst.destroy();
  });
});
