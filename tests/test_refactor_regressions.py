import json
import os
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

PROJECT_ROOT = Path(__file__).resolve().parent.parent
TIKTOK_DIR = PROJECT_ROOT / "tiktok"
LIBS_DIR = TIKTOK_DIR / "Libs"

for p in (str(TIKTOK_DIR), str(LIBS_DIR)):
    if p not in sys.path:
        sys.path.insert(0, p)

import tiktok_manager
from Libs import XFrameSign


class RefactorRegressionTests(unittest.TestCase):
    def test_pid_alive_delegates_to_zombie_aware_check(self):
        with tempfile.TemporaryDirectory() as tmpdir:
            pid_file = Path(tmpdir) / "proxy.pid"
            pid_file.write_text(str(os.getpid()), encoding="utf-8")

            with patch.object(tiktok_manager, "_is_pid_alive", return_value=False) as mock_check:
                self.assertFalse(tiktok_manager._pid_alive(pid_file))
                mock_check.assert_called_once_with(os.getpid())

            pid_file.write_text("not-a-number", encoding="utf-8")
            self.assertFalse(tiktok_manager._pid_alive(pid_file))

    def test_xframesign_load_disk_cache_handles_corrupt_until(self):
        with tempfile.TemporaryDirectory() as tmpdir:
            cache_path = Path(tmpdir) / "frame_sign_cache.json"
            cache_path.write_text(
                json.dumps({"8311|||2": {"until": "corrupt-value", "items": {"1": {"a": 1}}}}),
                encoding="utf-8",
            )
            key = ("8311", "", "", "", "2")
            with patch.object(XFrameSign, "_CACHE_PATH", cache_path):
                XFrameSign._load_disk_cache(key)

    def test_dance_worker_state_lru_and_safe_int_in_system_python(self):
        script = f"""
import sys
sys.path.insert(0, {str(PROJECT_ROOT / "dance_party")!r})
import dance_worker

st = dance_worker.DanceWorldState(lang="en", ambient_bots=False)
st.apply_event({{"type": "like", "user": "@bad_num", "count": "oops"}})
st.apply_event({{"type": "gift", "user": "@bad_gift", "coins": "bad", "repeatCount": "nan"}})
self_likes = st.total_likes_by_user.get("@bad_num")
assert self_likes == 1, f"expected 1, got {{self_likes}}"

for i in range(2050):
    st.apply_event({{"type": "like", "user": f"@fan_{{i}}", "count": 1}})
assert len(st.total_likes_by_user) == 2000, len(st.total_likes_by_user)
assert "@fan_2049" in st.total_likes_by_user
assert "@fan_0" not in st.total_likes_by_user
print("DANCE_WORKER_OK")
"""
        res = subprocess.run(
            ["/usr/bin/python3", "-c", script],
            capture_output=True,
            text=True,
            timeout=15,
            check=True,
        )
        self.assertIn("DANCE_WORKER_OK", res.stdout)

    def test_dance_worker_renders_cached_ui_and_trimmed_sprites(self):
        script = f"""
import sys, time
sys.path.insert(0, {str(PROJECT_ROOT / "dance_party")!r})
import dance_worker

wide_stages, hd_stages = dance_worker.ensure_stage_caches()
sprites_bank = dance_worker.load_all_sprites()
shadow_ovals = dance_worker.build_shadow_ovals()
fw_frames = dance_worker.build_firework_frames()
fonts = {{
    "viewers": dance_worker.load_font(dance_worker.FONT_EXTRABOLD, 15),
    "hype": dance_worker.load_font(dance_worker.FONT_EXTRABOLD, 12),
    "badge": dance_worker.load_font(dance_worker.FONT_BLACK, 12),
    "toast_head": dance_worker.load_font(dance_worker.FONT_BLACK, 15),
    "toast_sub": dance_worker.load_font(dance_worker.FONT_SEMIBOLD, 13),
    "ticker": dance_worker.load_font(dance_worker.FONT_BOLD, 13),
    "ticker_hl": dance_worker.load_font(dance_worker.FONT_BLACK, 13),
}}

for lang in ("en", "es"):
    st = dance_worker.DanceWorldState(lang=lang, ambient_bots=True)
    gi, ti, ci = dance_worker.load_gift_icons(st.lang_cfg)
    hud, vpill = dance_worker.load_cached_ui_assets(st.lang, st.lang_cfg, gi, ci)
    st.apply_event({{"type": "viewers", "count": 512}})
    st.apply_event({{"type": "chat", "user": "@hola", "text": "Fuego!"}})
    img_auto = dance_worker.render_frame(0, time.monotonic(), st, sprites_bank, wide_stages, hd_stages, hud, vpill, ti, shadow_ovals, fw_frames, fonts)
    assert img_auto.mode == "RGB" and img_auto.size == (720, 1280)

    st.apply_event({{"type": "gift", "user": "@vip_king", "giftName": "Hand Hearts", "coins": 100, "repeatCount": 1}})
    img_gift = dance_worker.render_frame(1, time.monotonic(), st, sprites_bank, wide_stages, hd_stages, hud, vpill, ti, shadow_ovals, fw_frames, fonts)
    assert img_gift.mode == "RGB" and img_gift.size == (720, 1280)
print("DANCE_RENDER_OK")
"""
        res = subprocess.run(
            ["/usr/bin/python3", "-c", script],
            capture_output=True,
            text=True,
            timeout=30,
            check=True,
        )
        self.assertIn("DANCE_RENDER_OK", res.stdout)

    def test_dance_worker_multi_style_rendering_and_mechanics(self):
        script = f"""
import sys, time
sys.path.insert(0, {str(PROJECT_ROOT / "dance_party")!r})
import dance_worker

wide_stages, hd_stages = dance_worker.ensure_stage_caches("arena_royale")
sprites_bank = dance_worker.load_all_sprites()
shadow_ovals = dance_worker.build_shadow_ovals()
fw_frames = dance_worker.build_firework_frames()
fonts = {{
    "viewers": dance_worker.load_font(dance_worker.FONT_EXTRABOLD, 15),
    "hype": dance_worker.load_font(dance_worker.FONT_EXTRABOLD, 12),
    "badge": dance_worker.load_font(dance_worker.FONT_BLACK, 11),
    "toast_head": dance_worker.load_font(dance_worker.FONT_BLACK, 15),
    "toast_sub": dance_worker.load_font(dance_worker.FONT_SEMIBOLD, 13),
    "ticker": dance_worker.load_font(dance_worker.FONT_BOLD, 13),
    "ticker_hl": dance_worker.load_font(dance_worker.FONT_BLACK, 13),
}}

st = dance_worker.DanceWorldState(lang="es", ambient_bots=True, style="club_plaza", goal_target=200)
gi, ti, ci = dance_worker.load_gift_icons(st.lang_cfg)
hud, vpill = dance_worker.load_cached_ui_assets(st.lang, st.lang_cfg, gi, ci)

# 1. Club Plaza: King Shield 30s prevents weaker dethrone, stronger dethrone succeeds
st.apply_event({{"type": "gift", "user": "@whale1", "coins": 100, "repeatCount": 1}})
assert st.king["user"] == "@whale1"
st.apply_event({{"type": "gift", "user": "@challenger", "coins": 100, "repeatCount": 1}})
assert st.king["user"] == "@whale1", "Shield should block equal-coin dethrone within 30s"
st.apply_event({{"type": "gift", "user": "@mega_whale", "coins": 200, "repeatCount": 1}})
assert st.king["user"] == "@mega_whale"
assert st.goal_coins == 400 and st.goal_target == 800

# 2. Hot-swap -> Arena Royale: autonomous PvP combat + Like beam boost + Gift Titan 2X
st.apply_event({{"type": "style", "style": "arena_royale"}})
assert st.style == "arena_royale"
st.apply_event({{"type": "like", "user": "@turbo_fan", "count": 6}})
st.apply_event({{"type": "gift", "user": "@titan_user", "coins": 30, "repeatCount": 1}})
titan_f = next((f for f in st.fighters if f["user"] == "@titan_user"), None)
assert titan_f is not None and titan_f["max_hp"] >= 600 and titan_f["scale_mult"] >= 1.6
img_royale = dance_worker.render_frame(2, time.monotonic(), st, sprites_bank, wide_stages, hd_stages, hud, vpill, ti, shadow_ovals, fw_frames, fonts)
assert img_royale.mode == "RGB" and img_royale.size == (720, 1280)

# 3. Hot-swap -> King Duel (1vN): gift challenges & claims central throne
st.apply_event({{"type": "style", "style": "king_duel"}})
assert st.style == "king_duel"
st.apply_event({{"type": "gift", "user": "@king_slayer", "coins": 25, "repeatCount": 1}})
assert st.arena_king_user == "@king_slayer"
img_king = dance_worker.render_frame(3, time.monotonic(), st, sprites_bank, wide_stages, hd_stages, hud, vpill, ti, shadow_ovals, fw_frames, fonts)
assert img_king.mode == "RGB" and img_king.size == (720, 1280)

# 4. Hot-swap -> Spinner Clash (plus legacy alias mapping vip_race -> spinner_clash)
st.apply_event({{"type": "style", "style": "vip_race"}})
assert st.style == "spinner_clash"
st.apply_event({{"type": "gift", "user": "@spin_god", "coins": 100, "repeatCount": 1}})
spin_f = next((f for f in st.fighters if f["user"] == "@spin_god"), None)
assert spin_f is not None and spin_f["spinner_tier"] == 3 and len(st.combat_fx) > 0
img_spin = dance_worker.render_frame(4, time.monotonic(), st, sprites_bank, wide_stages, hd_stages, hud, vpill, ti, shadow_ovals, fw_frames, fonts)
assert img_spin.mode == "RGB" and img_spin.size == (720, 1280)

# 5. Hot-swap -> Faction War 3D (team_battle alias, custom teams, chat commands, nuke + titan, GPU render)
st.apply_event({{"type": "style", "style": "team_battle"}})
assert st.style == "faction_war"
st.apply_event({{"type": "teams", "teamA": "RD", "teamB": "PR"}})
assert st.war3d.team_a_name == "RD" and st.war3d.team_b_name == "PR"
st.apply_event({{"type": "chat", "user": "@cmd_rd", "text": "RD"}})
assert st.war3d.user_teams.get("@cmd_rd") == "red"
st.apply_event({{"type": "chat", "user": "@cmd_pr", "text": "PR"}})
assert st.war3d.user_teams.get("@cmd_pr") == "blue"
st.apply_event({{"type": "gift", "user": "@cmd_rd", "giftName": "Hand Hearts", "coins": 100, "repeatCount": 1}})
assert any(u["unit_type"] == "titan" and u["team"] == "red" for u in st.war3d.units)
assert any(p["kind"] == "nuke" for p in st.war3d.projectiles)
img_war = dance_worker.render_frame(5, time.monotonic() + 0.05, st, sprites_bank, wide_stages, hd_stages, hud, vpill, ti, shadow_ovals, fw_frames, fonts)
assert img_war.mode == "RGB" and img_war.size == (720, 1280)

# 6. v2 Gift HUD mode hot-swap (floating / top_cards / hidden) + Studio War SFX pack + King Duel quadrant spread + Ring-Out
import tempfile
from pathlib import Path
import war_sfx
sfx_map = war_sfx.ensure_war_sfx_assets()
for req_sfx in ("cannon", "explosion", "laser", "missile", "clash", "nuke_siren", "nuke_boom", "titan", "victory", "ring_out", "nova_blast", "shield_up", "like_boost", "member_join", "heli_deploy"):
    assert req_sfx in sfx_map and sfx_map[req_sfx].exists() and sfx_map[req_sfx].stat().st_size > 10000, f"Missing/tiny studio SFX: {{req_sfx}}"
assert len(war_sfx.list_sfx_variants("cannon")) >= 3 and len(war_sfx.list_sfx_variants("explosion")) >= 3 and len(war_sfx.list_sfx_variants("clash")) >= 3
with tempfile.TemporaryDirectory() as sfx_tmp:
    mix_out = str(Path(sfx_tmp) / "test_mix.wav")
    war_sfx.mix_sfx_timeline_to_wav([(0.0, "member_join", 0.55), (0.2, "like_boost", 0.65), (0.4, "cannon", 0.8), (0.6, "clash", 0.8), (0.9, "nuke_boom", 0.95)], 2.2, mix_out)
    assert Path(mix_out).exists() and Path(mix_out).stat().st_size > 100000
for hmode, hpos, exp_mode in (("floating", "top_left", "floating"), ("floating", "top_right", "floating"), ("floating", "bottom_right", "floating"), ("top_cards", "bottom_right", "floating"), ("hidden", "bottom_right", "hidden")):
    st.apply_event({{"type": "hud", "giftHudMode": hmode, "giftHudPos": hpos, "giftHudTitle": "TUS PODERES", "giftLabels": {{"rose": "Ataque x2"}}}})
    assert st.gift_hud_mode == exp_mode and st.gift_hud_pos == hpos and st.gift_labels.get("rose") == "Ataque x2"
    im_h = dance_worker.render_frame(6, time.monotonic() + 0.08, st, sprites_bank, wide_stages, hd_stages, hud, vpill, ti, shadow_ovals, fw_frames, fonts)
    assert im_h.mode == "RGB" and im_h.size == (720, 1280)

# Verify King Duel keeps challengers outside the central Citadel moat (no pile-up)
st.apply_event({{"type": "style", "style": "king_duel"}})
t_kd = max(time.monotonic(), st.last_sim_tick) + 0.04
for step_i in range(25):
    t_kd += 0.04
    st._step_combat_simulation(t_kd)
king_low = st.arena_king_user.lower()
for f in st.fighters:
    if f["alive"] and f["user"].lower() != king_low:
        mdx = (f["x"] - st.arena_cx) / 215.0
        mdy = (f["y"] - (st.arena_cy - 15.0)) / 168.0
        assert (mdx * mdx + mdy * mdy) >= 0.90, f"King Duel challenger inside moat: {{f['user']}}"
print("MULTI_STYLE_OK")
"""
        res = subprocess.run(
            ["/usr/bin/python3", "-c", script],
            capture_output=True,
            text=True,
            timeout=45,
            check=True,
        )
        self.assertIn("MULTI_STYLE_OK", res.stdout)

    def test_tiktok_uploader_caption_sanitization_and_device_id_and_backoff(self):
        import tiktok_uploader
        from Libs import ffmpeg_sei_proxy

        # 1. Sanitización de captions: quita auto-menciones @handle y #shorts
        cleaned = tiktok_uploader.sanitize_caption_for_tiktok(
            "Jugada épica @olimpic29 en el último segundo #gaming #shorts #fyp #YouTubeShorts",
            handle="@olimpic29",
        )
        self.assertNotIn("@olimpic29", cleaned.lower())
        self.assertNotIn("#shorts", cleaned.lower())
        self.assertNotIn("#youtubeshorts", cleaned.lower())
        self.assertIn("#gaming", cleaned)
        self.assertIn("#fyp", cleaned)

        # 2. Device ID persistente por cuenta (19 dígitos, 0600, idempotente)
        with tempfile.TemporaryDirectory() as tmpdir:
            ck = Path(tmpdir) / "cookies.json"
            ck.write_text("[]", encoding="utf-8")
            did1 = tiktok_manager._get_or_create_device_id(str(ck))
            did2 = tiktok_manager._get_or_create_device_id(str(ck))
            self.assertEqual(did1, did2)
            self.assertEqual(len(did1), 19)
            self.assertTrue(did1.isdigit())
            self.assertEqual((Path(tmpdir) / "device_id.txt").stat().st_mode & 0o777, 0o600)

        # 3. Proxy SEI: backoff progresivo para micro-cortes VPN y rw_timeout
        self.assertTrue(hasattr(ffmpeg_sei_proxy, "PUSH_RECOVERY_BACKOFF_SECS"))
        self.assertGreaterEqual(len(ffmpeg_sei_proxy.PUSH_RECOVERY_BACKOFF_SECS), 5)
        self.assertLess(ffmpeg_sei_proxy.PUSH_RECOVERY_BACKOFF_SECS[0], ffmpeg_sei_proxy.PUSH_RECOVERY_BACKOFF_SECS[-1])

    def test_pass2_cookies_timezone_device_identity_and_signer_retry(self):
        import tiktok_headless
        import tiktok_uploader
        from Libs import signers
        from unittest.mock import MagicMock

        # 1. save_cookies preserva domain/expires/httpOnly/secure, omite escritura si no cambió y escribe 0600 atómico si cambia
        with tempfile.TemporaryDirectory() as tmpdir:
            ck_path = Path(tmpdir) / "cookies.json"
            initial = [
                {
                    "name": "sessionid",
                    "value": "abc123",
                    "domain": ".tiktok.com",
                    "path": "/",
                    "expires": 1999999999,
                    "httpOnly": True,
                    "secure": True,
                    "sameSite": "Lax",
                },
                {
                    "name": "store-country-code",
                    "value": "fr",
                    "domain": ".tiktok.com",
                    "path": "/",
                    "expires": 1999999999,
                    "httpOnly": False,
                    "secure": True,
                },
            ]
            ck_path.write_text(json.dumps(initial), encoding="utf-8")
            with tiktok_headless.Stream(cookies_path=str(ck_path)) as stream:
                old_mtime = ck_path.stat().st_mtime_ns
                # Sin cambios -> no debe reescribir el archivo ni perder metadatos
                stream.save_cookies(str(ck_path))
                self.assertEqual(ck_path.stat().st_mtime_ns, old_mtime)

                # Con cambio de valor -> actualiza valor preservando metadatos y 0600
                stream.s.cookies.set("sessionid", "xyz789")
                stream.save_cookies(str(ck_path))
                saved = json.loads(ck_path.read_text(encoding="utf-8"))
                by_name = {c["name"]: c for c in saved}
                self.assertEqual(by_name["sessionid"]["value"], "xyz789")
                self.assertEqual(by_name["sessionid"]["domain"], ".tiktok.com")
                self.assertEqual(by_name["sessionid"]["expires"], 1999999999)
                self.assertTrue(by_name["sessionid"]["httpOnly"])
                self.assertEqual(ck_path.stat().st_mode & 0o777, 0o600)

                # 2. _studio_params y _browser_tz_locale_for_cookies alinean timezone con store-country-code (nunca Africa/Tunis)
                with patch.object(stream, "getLiveStudioLatestVersion", return_value="1.0.0"):
                    params_fr = stream._studio_params(device_id="7000000000000000001", install_id="7000000000000000002")
                self.assertEqual(params_fr["timezone_name"], "Europe/Paris")
                self.assertEqual(params_fr["device_id"], "7000000000000000001")
                self.assertEqual(params_fr["install_id"], "7000000000000000002")
                self.assertNotEqual(params_fr["timezone_name"], "Africa/Tunis")

            self.assertEqual(tiktok_uploader._browser_tz_locale_for_cookies(initial), ("Europe/Paris", "en-US"))
            self.assertEqual(
                tiktok_uploader._browser_tz_locale_for_cookies([{"name": "store-country-code", "value": "us"}]),
                ("America/Los_Angeles", "en-US"),
            )

            # 3. _get_or_register_device_identity guarda device_identity.json (0600) y lo reutiliza sin re-registrar
            with patch(
                "Libs.device_gen.register_desktop_device_identifiers",
                return_value=("7123456789012345678", "7987654321098765432"),
            ) as mock_reg:
                d1, i1 = tiktok_manager._get_or_register_device_identity(str(ck_path))
                d2, i2 = tiktok_manager._get_or_register_device_identity(str(ck_path))
                self.assertEqual((d1, i1), ("7123456789012345678", "7987654321098765432"))
                self.assertEqual((d2, i2), (d1, i1))
                mock_reg.assert_called_once()
                self.assertIsNone(mock_reg.call_args.kwargs.get("session"))
                ident_path = Path(tmpdir) / "device_identity.json"
                self.assertTrue(ident_path.exists())
                self.assertEqual(ident_path.stat().st_mode & 0o777, 0o600)

        # 4. getAccountInfo hace failover de IDC si passport/account/info/v2/ responde error_code 13 en store-idc
        fake = tiktok_headless.Stream.__new__(tiktok_headless.Stream)
        fake.s = MagicMock()
        fake.s.headers = {}
        fake.s.cookies = {"store-idc": "alisg", "tt-target-idc": "useast5", "store-country-code": "us"}
        fake.getServerUrl = lambda: "https://webcast16-normal-c-alisg.tiktokv.com/"
        fake.getLiveStudioLatestVersion = lambda: "1.27.0"
        tried_passport = []

        def fake_signed_get(url, params=None, priority_region=""):
            if "passport/account/info/v2/" in url:
                tried_passport.append(url)
                if "useast8.tiktokv.us" in url:
                    return {"data": {"user_id": 7480558826396992555, "username": "hadess888"}}
                return {"data": {"user_id": 0, "error_code": 13, "description": "session expired"}}
            if url.endswith("webcast/room/create_info/"):
                return {"data": {"live_scenario": {"enable_live_studio": True}}}
            if url.endswith("webcast/game/basic/create_info/"):
                return {"data": {"has_live_studio_login": True, "is_game_anchor": True}}
            return {}

        fake._signed_get_json = fake_signed_get
        info_idc = fake.getAccountInfo(include_dual=False)
        self.assertTrue(info_idc["can_go_live"])
        self.assertEqual(info_idc["account"]["username"], "hadess888")
        self.assertTrue(any("useast8.tiktokv.us" in u for u in tried_passport))

        # 5. signers._post_signatures reintenta errores transitorios (red + 502) y completa con éxito
        resp_502 = MagicMock(status_code=502, headers={}, text="Bad Gateway")
        resp_502.json.return_value = {"error": "Bad Gateway"}
        resp_200 = MagicMock(status_code=200, headers={}, text="{}")
        resp_200.json.return_value = {
            "headers": {"x-khronos": "1700000000", "x-ladon": "ladon_ok", "x-argus": "argus_ok"}
        }
        side_effects = [RuntimeError("curl: (28) Connection timed out"), resp_502, resp_200]
        with patch.object(signers.requests, "post", side_effect=side_effects) as mock_post, \
             patch.object(signers.time, "sleep", return_value=None), \
             patch.object(signers, "_rate_limit_wait_seconds", return_value=0), \
             patch.object(signers, "_update_quota_headers", return_value=None), \
             patch.object(signers, "_log", return_value=None):
            out = signers._post_signatures({"params": "aid=8311"}, timeout=5, retries=2)
            self.assertEqual(out["x-khronos"], "1700000000")
            self.assertEqual(out["x-ladon"], "ladon_ok")
            self.assertEqual(out["x-argus"], "argus_ok")
            self.assertEqual(mock_post.call_count, 3)

        # 6. setLiveGoal envía JSON a webcast/goal/commit/ con status=2 (ONGOING), room_id/room_id_str, description y subgoals
        captured_goal = {}
        def fake_post_json(url, *, params=None, payload=None, priority_region="", timeout=20):
            captured_goal["url"] = url
            captured_goal["payload"] = payload
            return {"status_code": 0, "data": {"goal": {"id_str": "999001", "sub_goals": [{"id_str": "5655"}]}}}

        fake._signed_post_json = fake_post_json
        g_out = fake.setLiveGoal(
            description="1=Tanques 5=Heli",
            subgoals=[{"id": 5655, "type": 1, "target": 50}],
            room_id=123456,
            goal_id=888001,
        )
        self.assertEqual(g_out["status_code"], 0)
        self.assertTrue(captured_goal["url"].endswith("webcast/goal/commit/"))
        self.assertEqual(captured_goal["payload"]["room_id"], 123456)
        self.assertEqual(captured_goal["payload"]["room_id_str"], "123456")
        self.assertEqual(captured_goal["payload"]["goal_id"], 888001)
        self.assertEqual(captured_goal["payload"]["goal_id_str"], "888001")
        self.assertEqual(captured_goal["payload"]["status"], 2)
        self.assertEqual(captured_goal["payload"]["subgoals"][0]["id"], 5655)

        # 7. pinLiveGoal fija el subgoal en pantalla vía webcast/goal/pin/ incluyendo sub_goal_id + sub_goal_id_str
        captured_pin = {}
        def fake_pin_post(url, *, params=None, payload=None, priority_region="", timeout=20):
            captured_pin["url"] = url
            captured_pin["payload"] = payload
            return {"status_code": 0, "data": {"success": True}}

        fake._signed_post_json = fake_pin_post
        p_out = fake.pinLiveGoal(room_id=123456, goal_id=999001, sub_goal_id=5655)
        self.assertEqual(p_out["status_code"], 0)
        self.assertTrue(captured_pin["url"].endswith("webcast/goal/pin/"))
        self.assertEqual(captured_pin["payload"]["room_id"], 123456)
        self.assertEqual(captured_pin["payload"]["goal_id"], 999001)
        self.assertEqual(captured_pin["payload"]["goal_id_str"], "999001")
        self.assertEqual(captured_pin["payload"]["sub_goal_id"], 5655)
        self.assertEqual(captured_pin["payload"]["sub_goal_id_str"], "5655")
        self.assertEqual(captured_pin["payload"]["type"], 1)

        # 8. getLiveGoal envía owner_id, sec_owner_id y goal_scene=1 (evita status_code=10011 invalid ownerId:0)
        captured_get_goal = {}
        def fake_get_json(url, *, params=None, priority_region=""):
            captured_get_goal["url"] = url
            captured_get_goal["params"] = dict(params or {})
            return {"status_code": 0, "data": {"ongoing_goal": {"id_str": "777001", "description": "Old"}}}

        fake._signed_get_json = fake_get_json
        fake.ownerUserId = "7480558826396992555"
        fake.ownerSecUid = "MS4wLjABAAAA_test_sec"
        get_out = fake.getLiveGoal(room_id=123456)
        self.assertEqual(get_out["status_code"], 0)
        self.assertEqual(captured_get_goal["params"]["owner_id"], "7480558826396992555")
        self.assertEqual(captured_get_goal["params"]["sec_owner_id"], "MS4wLjABAAAA_test_sec")
        self.assertEqual(captured_get_goal["params"]["goal_scene"], "1")

        # 9. apply_or_refresh_live_goal actualiza ongoing_goal con status=2 y fija el primer subgoal disponible; cancel usa status=4
        post_calls = []
        def fake_multi_post_json(url, *, params=None, payload=None, priority_region="", timeout=20):
            post_calls.append((url, dict(payload or {})))
            if url.endswith("webcast/goal/commit/"):
                return {"status_code": 0, "data": {"goal": {"id_str": "999001", "sub_goals": [{"id_str": "5655"}]}}}
            return {"status_code": 0, "data": {"success": True}}

        fake._signed_post_json = fake_multi_post_json
        applied = tiktok_manager.apply_or_refresh_live_goal(
            fake,
            room_id=123456,
            description="1=Tanques 5=Heli 30=Titan",
            subgoals=[{"id": 5655, "type": 1, "target": 50}, {"id": 5487, "type": 1, "target": 15}],
        )
        self.assertTrue(applied["live_goal_ok"])
        self.assertTrue(applied["live_goal_pinned"])
        self.assertEqual(applied["live_goal_id"], "999001")
        self.assertEqual(applied["live_goal_pinned_subgoal"], 5655)
        self.assertTrue(post_calls[0][0].endswith("webcast/goal/commit/"))
        self.assertEqual(post_calls[0][1]["status"], 2)
        self.assertEqual(post_calls[0][1]["goal_id"], 777001)
        self.assertTrue(post_calls[1][0].endswith("webcast/goal/pin/"))
        self.assertEqual(post_calls[1][1]["sub_goal_id"], 5655)

        post_calls.clear()
        cancelled = tiktok_manager.apply_or_refresh_live_goal(fake, room_id=123456, cancel=True)
        self.assertTrue(cancelled["live_goal_cancelled"])
        self.assertEqual(post_calls[0][1]["status"], 4)

    def test_war_modes_3d_physics_collisions_and_logic(self):
        script = f"""
import math, sys, time
sys.path.insert(0, {str(PROJECT_ROOT / "dance_party")!r})
import dance_worker, war_engine

# 1. Faction War: bridge guardrails, heli h_lbl offset, no unit merging, winning-team MVP!
st_fw = dance_worker.DanceWorldState(lang="es", ambient_bots=True, style="faction_war", team_a="RD", team_b="PR")
t = time.monotonic()
st_fw.apply_event({{"type": "chat", "user": "@red_hero", "text": "RD"}})
st_fw.apply_event({{"type": "chat", "user": "@blue_boss", "text": "PR"}})
st_fw.apply_event({{"type": "gift", "user": "@blue_boss", "coins": 20, "repeatCount": 1}})
st_fw.apply_event({{"type": "gift", "user": "@red_hero", "coins": 30, "repeatCount": 1}})
st_fw.apply_event({{"type": "gift", "user": "@blue_boss", "coins": 5, "repeatCount": 1}})
assert war_engine.UNIT_SPECS["heli"]["h_lbl"] <= 1.1, "Heli label offset must stay close above helicopter"
for _ in range(90):
    t += 0.04
    st_fw.war3d.step(0.04, t)
    for u in st_fw.war3d.units:
        if u["alive"] and u["unit_type"] != "heli" and abs(u["z"]) < 1.30:
            assert (1.65 <= abs(u["x"]) <= 3.65), f"Ground unit off bridge over plasma river: {{u['x']}}, {{u['z']}}"
# Ensure MVP belongs to the winning team even if losing team dealt more damage!
st_fw.war3d.mvp_damage_by_team["blue"]["@blue_boss"] = 9999
st_fw.war3d.mvp_damage_by_team["red"]["@red_hero"] = 750
st_fw.war3d._damage_base("blue", 5000.0, "@red_hero", t + 0.1)
assert st_fw.war3d.victory is not None and st_fw.war3d.victory["winner"] == "red"
assert st_fw.war3d.victory["mvp"] == "@red_hero", f"Expected winning team MVP, got {{st_fw.war3d.victory['mvp']}}"

# 2. Arena Royale: 4 solid cover bunkers, 1:1 storm wall, no initial spawn on center crate, no overlaps!
st_ar = dance_worker.DanceWorldState(lang="es", ambient_bots=True, style="arena_royale")
for f in st_ar.fighters:
    assert math.hypot(f["wx"], f["wz"]) > 2.0, "Initial Arena Royale bot must not spawn on center supply crate"
st_ar.apply_event({{"type": "gift", "user": "@titan_a", "coins": 30, "repeatCount": 1}})
st_ar.apply_event({{"type": "gift", "user": "@titan_b", "coins": 100, "repeatCount": 1}})
t = max(time.monotonic(), st_ar.last_sim_tick)
for _ in range(80):
    t += 0.04
    st_ar._step_combat_simulation(t)
    alive_ar = [f for f in st_ar.fighters if f["alive"]]
    for f in alive_ar:
        is_t = (t < f["titan_until"]) or f["scale_mult"] >= 1.50
        rf = war_engine.arena_collision_radius(f["scale_mult"], is_titan=is_t)
        assert math.hypot(f["wx"], f["wz"]) <= st_ar.storm_radius + 0.08, "Fighter escaped red storm wall"
        for bx, bz, hx, hz in war_engine.ARENA_ROYALE_BUNKERS:
            qx = max(bx - hx, min(bx + hx, f["wx"]))
            qz = max(bz - hz, min(bz + hz, f["wz"]))
            d_b = math.hypot(f["wx"] - qx, f["wz"] - qz)
            assert d_b >= rf - 0.12, f"Fighter {{f['user']}} clipped inside bunker ({{d_b:.2f}} < {{rf:.2f}})"

# 3. King Duel: Raid Boss HP >= 1000, challengers outside moat, 20+ gift cleanly evicts old King!
st_kd = dance_worker.DanceWorldState(lang="es", ambient_bots=True, style="king_duel")
king0 = next(f for f in st_kd.fighters if f["user"].lower() == st_kd.arena_king_user.lower())
assert king0["max_hp"] >= 1000.0, f"King Boss HP too low: {{king0['max_hp']}}"
old_king_name = king0["user"]
st_kd.apply_event({{"type": "gift", "user": "@usurper_king", "coins": 25, "repeatCount": 1}})
assert st_kd.arena_king_user == "@usurper_king"
new_king = next(f for f in st_kd.fighters if f["user"] == "@usurper_king")
old_king = next(f for f in st_kd.fighters if f["user"] == old_king_name)
assert new_king["wx"] == 0.0 and new_king["wz"] == 0.0 and new_king["hp"] >= 1000.0
assert math.hypot(old_king["wx"], old_king["wz"]) >= war_engine.KING_MOAT_R, "Old King was not evicted outside moat!"

# 4. Spinner Clash: ZERO blade overlap, ZERO outer wall clipping, EVERY SINGLE LIKE boosts RPM, member welcome!
st_sc = dance_worker.DanceWorldState(lang="es", ambient_bots=True, style="spinner_clash")
assert st_sc.round_duration >= 60.0, f"Round too short: {{st_sc.round_duration}}"
st_sc.apply_event({{"type": "member", "user": "@nuevo_fan"}})
assert st_sc.war3d.welcome_banner is not None and "@nuevo_fan" in st_sc.war3d.welcome_banner["title"]
fan_f = next(f for f in st_sc.fighters if f["user"] == "@nuevo_fan")
rpm_before = fan_f["spinner_rpm"]
st_sc.apply_event({{"type": "like", "user": "@nuevo_fan", "count": 1}})
assert fan_f["spinner_rpm"] > rpm_before + 80.0, f"1 Like must immediately raise RPM: {{rpm_before}} -> {{fan_f['spinner_rpm']}}"
assert any("RPM" in p["text"] for p in st_sc.war3d.popups3d), "Like must emit visible +RPM 3D popup"
st_sc.apply_event({{"type": "gift", "user": "@spin_champ", "coins": 30, "repeatCount": 1}})
t = max(time.monotonic(), st_sc.last_sim_tick)
for _ in range(90):
    t += 0.04
    st_sc._step_combat_simulation(t)
    alive_sc = [f for f in st_sc.fighters if f["alive"]]
    for i, fa in enumerate(alive_sc):
        ra = war_engine.spinner_collision_radius(fa["scale_mult"])
        assert math.hypot(fa["wx"], fa["wz"]) + ra <= war_engine.SPINNER_BOWL_WALL_R + 0.12, f"Spinner clipped stadium wall: {{fa['user']}}"
        for fb in alive_sc[i + 1:]:
            rb = war_engine.spinner_collision_radius(fb["scale_mult"])
            dist_ab = math.hypot(fa["wx"] - fb["wx"], fa["wz"] - fb["wz"])
            assert dist_ab >= (ra + rb) - 0.14, f"Spinners clipped into each other: {{dist_ab:.2f}} < {{ra+rb:.2f}}"
snap_sc = st_sc.snapshot_render_data(t + 0.04)
alive_snap = [f for f in snap_sc["fighters"] if f["alive"]]
if alive_snap:
    best_alive = max(alive_snap, key=lambda x: (x["spinner_rpm"], x["kills"], x["hp"]))
    assert snap_sc["top_killer"] == best_alive["user"], f"Wrong spinner TOP user: {{snap_sc['top_killer']}} vs {{best_alive['user']}}"
    assert snap_sc["top_rpm"] == int(round(best_alive["spinner_rpm"])), "Wrong spinner TOP RPM"

print("PHYSICS_3D_LOGIC_OK")
"""
        res = subprocess.run(
            ["/usr/bin/python3", "-c", script],
            capture_output=True,
            text=True,
            timeout=30,
            check=True,
        )
        self.assertIn("PHYSICS_3D_LOGIC_OK", res.stdout)

    def test_war_v3_tactical_outposts_sector_counters_and_fearless_gifts(self):
        script = f"""
import sys, time
sys.path.insert(0, {str(PROJECT_ROOT / "dance_party")!r})
import dance_worker, war_engine

st = dance_worker.DanceWorldState(lang="es", ambient_bots=False, style="faction_war", team_a="RD", team_b="PR")
w = st.war3d
t = time.monotonic()

# 1. 4 Destructible Forward Outposts protect HQ armor shield (25% mitigation with 2 alive -> 12.5% with 1 -> 0% with 0)
assert len(w.outposts) == 4 and w.alive_outpost_count("blue") == 2
assert abs(w.get_base_shield_mult("blue") - 0.75) < 1e-6
w._damage_outpost(w.outposts["blue_left"], 900.0, "red", "@cmd_rd", t)
assert not w.outposts["blue_left"]["alive"] and w.alive_outpost_count("blue") == 1
assert abs(w.get_base_shield_mult("blue") - 0.875) < 1e-6
assert w.sector_control > 20.0, "Destroying enemy Outpost must surge central sector control"

# 2. Chat flank orders (IZQ / DER) and structure repair (CURA) work intuitively
st.apply_event({{"type": "chat", "user": "@flank_l", "text": "RD izq"}})
assert w.user_teams.get("@flank_l") == "red" and "@flank_l" in w.explicit_team_users
assert any(u["user"] == "@flank_l" and u["lane"] == 0 for u in w.units)
st.apply_event({{"type": "chat", "user": "@flank_r", "text": "PR der"}})
assert any(u["user"] == "@flank_r" and u["lane"] == 1 for u in w.units)
w.base_a_hp = 2000.0
st.apply_event({{"type": "chat", "user": "@medic_rd", "text": "RD cura"}})
assert w.base_a_hp > 2000.0, "Chat CURA must repair HQ"

# 3. Rock-Paper-Scissors Counter Matrix sanity
assert war_engine.COUNTER_MATRIX["trooper"]["tank"] > 1.3
assert war_engine.COUNTER_MATRIX["heli"]["tank"] > 1.4
assert war_engine.COUNTER_MATRIX["artillery"]["outpost"] > 1.4
assert war_engine.CAPTURE_POWER["trooper"] > war_engine.CAPTURE_POWER["tank"]

# 4. Fearless Gifts: deploy shields, guaranteed Jet+6 Missiles on 20c, Coloso+Repair on 30c, Nuke bypasses shield on 100c
st.apply_event({{"type": "gift", "user": "@flank_l", "coins": 1, "repeatCount": 1}})
rose_tanks = [u for u in w.units if u["user"] == "@flank_l" and u["unit_type"] == "tank"]
assert len(rose_tanks) >= 2 and all(u["shield_until"] > t for u in rose_tanks)

st.apply_event({{"type": "gift", "user": "@flank_l", "coins": 20, "repeatCount": 1}})
assert len(w.airstrikes) >= 1, "20-coin gift must immediately launch Supersonic Jet Airstrike"
assert sum(1 for p in w.projectiles if p["kind"] == "missile") >= 6

# Step simulation so Jet drops precision bombs & Central Sector capture advances
for _ in range(45):
    t += 0.04
    w.step(0.04, t)
assert any(p["kind"] == "bomb" for p in w.projectiles) or len(w.craters) > 0

# 100-coin Nuke bypasses HQ shield completely!
w.base_b_hp = 3600.0
w._damage_base("blue", 700.0, "@whale_rd", t, bypass_shield=True)
assert abs(w.base_b_hp - 2900.0) < 1e-3, f"Nuke must bypass HQ shield: got {{w.base_b_hp}}"

# 3-Phase escalation
w.round_start = t - 80.0
pnum, _plbl, pdmg, _pw = w.get_match_phase(t)
assert pnum == 3 and pdmg > 1.3

print("WAR_V3_TACTICAL_OK")
"""
        res = subprocess.run(
            ["/usr/bin/python3", "-c", script],
            capture_output=True,
            text=True,
            timeout=30,
            check=True,
        )
        self.assertIn("WAR_V3_TACTICAL_OK", res.stdout)

    def test_spinner_clash_beyblade_3d_overhaul(self):
        script = f"""
import sys, time
sys.path.insert(0, {str(PROJECT_ROOT / "dance_party")!r})
import dance_worker, war_engine, war_sfx

sfx_map = war_sfx.ensure_war_sfx_assets()
for cue in ("bey_launch", "x_dash", "burst_finish"):
    assert cue in sfx_map and sfx_map[cue].exists() and sfx_map[cue].stat().st_size > 8000, cue

fonts = {{
    "viewers": dance_worker.load_font(dance_worker.FONT_EXTRABOLD, 15),
    "hype": dance_worker.load_font(dance_worker.FONT_EXTRABOLD, 12),
    "badge": dance_worker.load_font(dance_worker.FONT_BLACK, 11),
    "toast_head": dance_worker.load_font(dance_worker.FONT_BLACK, 15),
    "toast_sub": dance_worker.load_font(dance_worker.FONT_SEMIBOLD, 13),
    "ticker": dance_worker.load_font(dance_worker.FONT_BOLD, 13),
    "ticker_hl": dance_worker.load_font(dance_worker.FONT_BLACK, 13),
    "big": dance_worker.load_font(dance_worker.FONT_BLACK, 24),
}}
st = dance_worker.DanceWorldState(lang="es", ambient_bots=True, style="spinner_clash", goal_target=500)
gi, ti, ci = dance_worker.load_gift_icons(st.lang_cfg)
hud, vpill = dance_worker.load_cached_ui_assets(st.lang, st.lang_cfg, gi, ci)

# 1. Viewer automatic Beyblade assignment + Ripcord launch + automatic Evolution via Likes & Gifts
st.apply_event({{"type": "chat", "user": "@dran_blader", "text": "vamos!"}})
f_human = next(f for f in st.fighters if f["user"] == "@dran_blader")
assert not f_human["is_bot"] and f_human["bey_type"] in war_engine.BEYBLADE_ARCHETYPES
assert f_human["launch_until"] > time.monotonic() - 1.0

for _ in range(4):
    st.apply_event({{"type": "like", "user": "@dran_blader", "count": 4}})
assert f_human["spinner_tier"] >= 2, f"Expected Nv.2 evolution from likes, got {{f_human['spinner_tier']}}"

st.apply_event({{"type": "gift", "user": "@dran_blader", "giftName": "Doughnut", "coins": 30, "repeatCount": 1}})
assert f_human["spinner_tier"] == 3 and f_human["scale_mult"] >= 1.5

# 2. Burst Finish 3-part 3D shatter (Blade + Ratchet + Bit)
now = time.monotonic()
bot_victim = next(f for f in st.fighters if f["is_bot"] and f["alive"])
bot_victim["wx"], bot_victim["wz"] = 0.5, 0.5
bot_victim["hp"] = 10.0
st._apply_damage(f_human, bot_victim, 80.0, now, knock=2.0)
assert not bot_victim["alive"] and len(st.war3d.burst_parts) >= 3
meshes_b = {{bp["mesh"] for bp in st.war3d.burst_parts}}
assert {{"bey_part_blade", "bey_part_ratchet", "bey_part_bit"}}.issubset(meshes_b)

# 3. Verify all 5 Rotating 3D Beystadiums render cleanly at 720x1280
seen_stadiums = set()
for r_step in range(5):
    seen_stadiums.add(st.stadium_idx)
    im = dance_worker.render_frame(r_step, time.monotonic() + r_step * 0.1, st, None, None, None, hud, vpill, ti, None, None, fonts)
    assert im.mode == "RGB" and im.size == (720, 1280)
    st._reset_battle_round(time.monotonic() + r_step + 1.0, winner_name="@dran_blader", winner_stat="3500 RPM")
assert seen_stadiums == {{0, 1, 2, 3, 4}}, seen_stadiums
print("BEYBLADE_3D_OVERHAUL_OK")
"""
        res = subprocess.run(
            ["/usr/bin/python3", "-c", script],
            capture_output=True,
            text=True,
            timeout=40,
            check=True,
        )
        self.assertIn("BEYBLADE_3D_OVERHAUL_OK", res.stdout)


if __name__ == "__main__":
    unittest.main()
