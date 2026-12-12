import json
import os
from pathlib import Path
import socket
import subprocess
import time
import urllib.error
import urllib.parse
import urllib.request

ROOT = Path(os.environ["P9X_ROOT"])

def request(path, method="GET", body=None, status=200):
    req = urllib.request.Request(
        "http://127.0.0.1:9091" + path,
        data=None if body is None else json.dumps(body).encode(),
        headers={"Content-Type": "application/json"},
        method=method,
    )
    try:
        result = urllib.request.urlopen(req, timeout=5)
    except urllib.error.HTTPError as error:
        result = error
    with result:
        assert result.status == status, (path, result.status, result.read())
        if "application/json" in result.headers.get("content-type", ""):
            return json.load(result)
        return result.read()

def wait_until(check):
    for _ in range(50):
        if check():
            return
        time.sleep(.1)
    raise AssertionError("Se agotó la espera")

oauth = "/api/kids-shorts/oauth"
channel = oauth + "/hades"
request(channel + "/verify", "POST", status=400)
app = request(oauth + "/app", "PUT", {"clientId":"synthetic-id","clientSecret":"synthetic-secret"})
assert app["googleApp"]["configured"]
assert "synthetic-secret" not in json.dumps(app)
updated = request(channel, "PUT", {"channelName":"Prueba","refreshToken":"synthetic-refresh"})
assert any(c["id"] == "hades" and c["connected"] for c in updated["channels"])
assert "synthetic-refresh" not in json.dumps(updated)
redirect = "http://127.0.0.1:9091/oauth/youtube/callback"
flow = request(channel + "/start", "POST", {"redirectUri":redirect})
query = urllib.parse.parse_qs(urllib.parse.urlparse(flow["authUrl"]).query)
assert query["redirect_uri"] == [redirect] and query["code_challenge_method"] == ["S256"]
wrong_channel = oauth + "/angel/exchange"
request(wrong_channel, "POST", {"codeOrUrl":redirect + "?code=synthetic&state=" + flow["state"]}, status=400)
request("/oauth/youtube/callback?code=synthetic&state=wrong", status=400)
request(channel, "PUT", {"clear":True})
request(channel + "/verify", "POST", status=400)

def ffmpeg(*args):
    return ["ffmpeg", "-nostdin", "-hide_banner", "-loglevel", "error", "-threads", "1", *args]

with socket.create_connection(("127.0.0.1", 19550), timeout=3) as ingest:
    wait_until(lambda: request("/api/roblox/ingest")["connected"])
    ts = subprocess.check_output(ffmpeg(
        "-f", "lavfi", "-i", "testsrc2=s=160x120:r=15", "-t", "1",
        "-c:v", "mpeg2video", "-f", "mpegts", "pipe:1",
    ), timeout=10)
    assert ts[0] == 0x47 and len(ts) % 188 == 0
    ingest.sendall(ts)
    time.sleep(1.1)
    ingest.sendall(ts)
    wait_until(lambda: request("/api/roblox/ingest")["kbps"] > 0)
wait_until(lambda: not request("/api/roblox/ingest")["connected"])

source = ROOT / "source.mp4"
subprocess.run(ffmpeg(
    "-f", "lavfi", "-i", "testsrc2=s=160x120:r=15", "-f", "lavfi", "-i", "sine=frequency=440",
    "-t", "4", "-c:v", "libx264", "-preset", "ultrafast", "-c:a", "aac", str(source),
), check=True, timeout=15)
target = "rtmp://127.0.0.1:19400/live"
received = ROOT / "received.flv"
with subprocess.Popen(ffmpeg("-listen", "1", "-i", target + "/sample", "-c", "copy", str(received))) as sink:
    try:
        time.sleep(.5)
        account = request("/api/accounts", "POST", {
            "name": "RTMP de pruebas", "platform": "custom", "authType": "rtmp",
            "rtmpServer": target, "streamKey": "sample",
        })["account"]
        started = request("/api/streams", "POST", {
            "accountId": account["id"], "sourceUrl": str(source),
            "mode": "restream", "quality": "480p30", "autoReconnect": False,
        })["stream"]
        try:
            assert sink.wait(timeout=35) == 0
        except subprocess.TimeoutExpired:
            raise AssertionError(request("/api/streams/" + started["id"] + "/logs")) from None
    finally:
        if sink.poll() is None:
            sink.terminate()
streams = json.loads(subprocess.check_output([
    "ffprobe", "-v", "error", "-show_entries", "stream=codec_type,codec_name,width,height",
    "-of", "json", str(received),
]))["streams"]
assert any(s["codec_name"] == "h264" and s["height"] in (480, 854) for s in streams), streams
assert any(s["codec_name"] == "aac" for s in streams), streams
print("OK: OAuth offline, ingesta Roblox MPEG-TS, y retransmisión RTMP H.264 + AAC.")

# Keep a real-time MPEG-TS publisher connected while the Roblox bridge forwards frames.
roblox_target = "rtmp://127.0.0.1:19401/live"
roblox_file = ROOT / "roblox.flv"
roblox_account = request("/api/accounts", "POST", {
    "name": "Roblox RTMP de pruebas", "platform": "custom", "authType": "rtmp",
    "rtmpServer": roblox_target, "streamKey": "sample",
})["account"]
with subprocess.Popen(ffmpeg("-listen", "1", "-i", roblox_target + "/sample",
                           "-t", "3", "-c", "copy", str(roblox_file))) as receiver:
    with subprocess.Popen(ffmpeg(
        "-re", "-stream_loop", "-1", "-i", str(source), "-c", "copy",
        "-f", "mpegts", "tcp://127.0.0.1:19550",
    )) as publisher:
        try:
            wait_until(lambda: request("/api/roblox/ingest")["connected"])
            request("/api/roblox/go-live", "POST", {
                "accountId": roblox_account["id"], "layout": "horizontal", "quality": "480p30",
            })
            try:
                assert receiver.wait(timeout=40) == 0
            except subprocess.TimeoutExpired:
                raise AssertionError(request("/api/roblox/ingest")) from None
        finally:
            try:
                request("/api/roblox/stop-live", "POST")
            finally:
                if receiver.poll() is None:
                    receiver.terminate()
                if publisher.poll() is None:
                    publisher.terminate()
roblox_streams = json.loads(subprocess.check_output([
    "ffprobe", "-v", "error", "-count_packets", "-show_entries",
    "stream=codec_name,width,height,nb_read_packets", "-of", "json", str(roblox_file),
]))["streams"]
assert any(
    s["codec_name"] == "h264" and s["width"] == 854 and s["height"] == 480
    and int(s.get("nb_read_packets", 0)) > 30 for s in roblox_streams
), roblox_streams
assert any(s["codec_name"] == "aac" and int(s.get("nb_read_packets", 0)) > 30 for s in roblox_streams)
print("OK: Roblox go-live → MPEG-TS → H.264/AAC → RTMP local.")
