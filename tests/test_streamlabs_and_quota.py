import json
import sys
import unittest
from pathlib import Path
from unittest.mock import MagicMock, patch

PROJECT_ROOT = Path(__file__).resolve().parent.parent
TIKTOK_DIR = PROJECT_ROOT / "tiktok"
LIBS_DIR = TIKTOK_DIR / "Libs"

for p in (str(TIKTOK_DIR), str(LIBS_DIR)):
    if p not in sys.path:
        sys.path.insert(0, p)

import streamlabs_client
import tiktok_manager
from tiktok_headless import Stream


class FakeResponse:
    def __init__(self, status_code=200, payload=None, text=""):
        self.status_code = status_code
        self._payload = payload
        self.text = text or (json.dumps(payload) if payload is not None else "")

    def json(self):
        if isinstance(self._payload, Exception):
            raise self._payload
        return self._payload


class StreamlabsAndQuotaTests(unittest.TestCase):
    def test_pkce_pair_and_url_parsing(self):
        pkce = streamlabs_client.generate_pkce_pair(port=54321)
        self.assertEqual(len(pkce["code_verifier"]), 128)
        self.assertNotIn("=", pkce["code_challenge"])
        self.assertIn("port=54321", pkce["auth_url"])
        self.assertIn("code_flow=true", pkce["auth_url"])

        extracted = streamlabs_client.extract_code_from_input(
            "http://127.0.0.1:54321/?success=true&code=sl_auth_code_999&foo=bar"
        )
        self.assertEqual(extracted, "sl_auth_code_999")
        self.assertEqual(streamlabs_client.extract_code_from_input("raw_code_only"), "raw_code_only")

        with self.assertRaises(streamlabs_client.StreamlabsApiError):
            streamlabs_client.extract_code_from_input("http://127.0.0.1:54321/?success=false")

    def test_exchange_and_streamlabs_client_lifecycle(self):
        with patch.object(
            streamlabs_client.requests,
            "get",
            return_value=FakeResponse(200, {"success": True, "data": {"oauth_token": "tok_abc123"}}),
        ):
            tok = streamlabs_client.exchange_code_for_token(
                "http://127.0.0.1:54321/?success=true&code=code_1",
                "a" * 64,
            )
            self.assertEqual(tok, "tok_abc123")

        mock_session = MagicMock()
        mock_session.get.side_effect = [
            FakeResponse(
                200,
                {
                    "user": {"username": "sl_host"},
                    "application_status": {"status": "approved"},
                    "can_be_live": True,
                    "categories": [{"full_name": "Valorant", "game_mask_id": "444"}],
                },
            ),
            FakeResponse(
                200,
                {
                    "categories": [{"full_name": "Just Chatting", "game_mask_id": "777"}],
                },
            ),
        ]
        mock_session.post.side_effect = [
            FakeResponse(
                200,
                {
                    "id": "998877",
                    "rtmp": "rtmp://push.example/stage/",
                    "key": "stream-998877?sign=xyz",
                },
            ),
            FakeResponse(200, {"success": True}),
        ]

        client = streamlabs_client.StreamlabsClient("Bearer tok_abc123", session=mock_session)
        verify = client.verify_account()
        self.assertEqual(verify["username"], "sl_host")
        self.assertTrue(verify["can_stream"])

        cats = client.search_categories("A" * 40)
        self.assertEqual(cats[0]["game_mask_id"], "777")
        self.assertEqual(cats[-1]["full_name"], "Other")
        _, kwargs = mock_session.get.call_args
        self.assertEqual(len(kwargs["params"]["category"]), 25)

        started = client.start_stream("Mi Directo", category="777", audience_type="0")
        self.assertEqual(started["stream_id"], "998877")
        self.assertEqual(started["stream_url"], "rtmp://push.example/stage/stream-998877?sign=xyz")

        ended = client.end_stream(started["stream_id"])
        self.assertTrue(ended["success"])

    def test_streamlabs_auth_and_rate_limit_errors(self):
        mock_session = MagicMock()
        mock_session.get.side_effect = [
            FakeResponse(401, {"message": "Unauthorized"}),
            FakeResponse(429, {"message": "Too Many Requests"}),
        ]
        client = streamlabs_client.StreamlabsClient("tok_bad", session=mock_session)
        with self.assertRaises(streamlabs_client.StreamlabsAuthError):
            client.get_info()
        with self.assertRaises(streamlabs_client.StreamlabsRateLimitError):
            client.get_info()

    def test_heartbeat_interval_adapts_to_rapidapi_quota(self):
        self.assertEqual(
            tiktok_manager.compute_heartbeat_interval_sec({"limit": "7000", "remaining": "6700"}, env_base="20"),
            20,
        )
        self.assertEqual(
            tiktok_manager.compute_heartbeat_interval_sec({"limit": "7000", "remaining": "900"}, env_base="20"),
            30,
        )
        self.assertEqual(
            tiktok_manager.compute_heartbeat_interval_sec({"limit": "10000", "remaining": "1400"}, env_base="20"),
            30,
        )
        self.assertEqual(
            tiktok_manager.compute_heartbeat_interval_sec({"limit": "7000", "remaining": "150"}, env_base="20"),
            40,
        )
        self.assertEqual(
            tiktok_manager.compute_heartbeat_interval_sec({"limit": "7000", "remaining": "6700"}, env_base="99"),
            45,
        )

    def test_get_account_info_skips_dual_calls_when_disabled(self):
        calls = []

        def fake_signed_get(url, params=None, priority_region=""):
            calls.append((url, dict(params or {})))
            if url.endswith("passport/web/account/info/"):
                return {"data": {"username": "tester", "user_id_str": "123"}}
            if url.endswith("webcast/room/create_info/"):
                return {"data": {"live_scenario": {"enable_live_studio": True}}}
            if url.endswith("webcast/game/basic/create_info/"):
                return {"data": {"has_live_studio_login": True, "is_game_anchor": True}}
            if url.endswith("webcast/anchor_tool/threshold/check/"):
                return {"data": {"allowed": True, "days_to_reach": 0}}
            return {}

        fake = Stream.__new__(Stream)
        fake.s = MagicMock()
        fake.getServerUrl = lambda: "https://webcast.tiktok.com/"
        fake.getLiveStudioLatestVersion = lambda: "0.0.1"
        fake._signed_get_json = fake_signed_get

        res_fast = fake.getAccountInfo(include_dual=False)
        self.assertTrue(res_fast["can_go_live"])
        self.assertEqual(len(calls), 3)

        calls.clear()
        res_full = fake.getAccountInfo(include_dual=True)
        self.assertTrue(res_full["can_go_live"])
        self.assertEqual(len(calls), 5)


if __name__ == "__main__":
    unittest.main()
