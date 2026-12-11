import argparse
import base64
import io
import json
import time
import urllib.error
import urllib.request
import wave

parser = argparse.ArgumentParser(description="Prueba el contrato HTTP con datos aislados.")
parser.add_argument("--base-url", default="http://127.0.0.1:9091")
parser.add_argument("--cycles", type=int, default=1)
args = parser.parse_args()
if args.cycles < 1:
    parser.error("--cycles debe ser mayor que cero")

BASE = args.base_url.rstrip("/")

def fetch(path, *, method="GET", payload=None, expected=200):
    data = None if payload is None else json.dumps(payload).encode()
    headers = {} if payload is None else {"Content-Type": "application/json"}
    req = urllib.request.Request(BASE + path, data=data, headers=headers, method=method)
    try:
        response = urllib.request.urlopen(req, timeout=4)
    except urllib.error.HTTPError as error:
        response = error
    with response:
        assert response.status == expected, (path, response.status, response.read())
        data = response.read()
        if "application/json" in response.headers.get("Content-Type", ""):
            return json.loads(data)
        return data

def check_sse(path, expected):
    with urllib.request.urlopen(BASE + path, timeout=4) as response:
        assert response.headers.get_content_type() == "text/event-stream"
        assert response.readline().decode().strip() == f"event: {expected}"
        line = response.readline().decode()
        assert line.startswith("data: ")
        return json.loads(line[6:])

for attempt in range(40):
    try:
        assert fetch("/api/auth/status")["ok"]
        break
    except urllib.error.URLError:
        if attempt == 39:
            raise
        time.sleep(0.15)

assert b"<!doctype html>" in fetch("/")[:100].lower()
for asset in ("chart.umd.min.js", "gsap.min.js", "lucide.min.js"):
    assert len(fetch("/vendor/" + asset)) > 1_000
fetch("/vendor/package.json", expected=404)
bootstrap = fetch("/api/bootstrap")
assert bootstrap["presets"] == bootstrap["savedPresets"]
assert bootstrap["radar"] == bootstrap["radarCreators"]
assert bootstrap["liveSchedules"] == bootstrap["schedules"]
assert bootstrap["system"]["runtime"] == "rust"
assert bootstrap["tiktokTopics"][0]["id"] == "5"
assert bootstrap["qualityProfiles"]["480p30"]["bitrate"] == "1500k"
assert isinstance(bootstrap["alertSounds"], list)
assert isinstance(bootstrap["danceMusic"], list)
assert check_sse("/api/stream/events", "init")["danceStyles"] == bootstrap["danceStyles"]
assert check_sse("/api/overlay/events", "overlay_init")["ok"]

audio = io.BytesIO()
with wave.open(audio, "wb") as wav:
    wav.setparams((1, 2, 8_000, 0, "NONE", "not compressed"))
    wav.writeframes(b"\0\0" * 300)
data = audio.getvalue()
upload = {"filename": "Prueba de audio.WAV", "dataBase64": "data:audio/wav;base64," + base64.b64encode(data).decode()}
for _ in range(args.cycles):
    result = fetch("/api/dance-party/music", method="POST", payload=upload, expected=201)
    track = result["track"]
    path = "/api/dance-party/music/" + track["filename"]
    assert track in result["tracks"] and track["sizeBytes"] == len(data)
    assert fetch("/dance-music/" + track["filename"]) == data
    try:
        assert track in fetch("/api/dance-party/music")["tracks"]
        assert track in fetch("/api/bootstrap")["danceMusic"]
    finally:
        assert track not in fetch(path, method="DELETE")["tracks"]
fetch("/api/dance-party/music", method="POST", payload={**upload, "filename": "../bad.wav"}, expected=400)
fetch("/api/dance-party/music", method="POST", payload={**upload, "dataBase64": "not valid"}, expected=400)
fetch("/api/dance-party/music/default_club_128bpm.wav", method="DELETE", expected=400)
fetch("/api/dance-party/music/missing.wav", method="DELETE", expected=404)
print(f"OK: panel, bibliotecas web, bootstrap, SSE y {args.cycles} ciclos WAV.")
