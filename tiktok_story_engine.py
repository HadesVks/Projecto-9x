#!/usr/bin/env python3
"""
tiktok_story_engine.py — Generador 100% exclusivo para TikTok (Projecto 9x)
Formato: Historias, Curiosidades y Misterios Gamer (Roblox / GTA / Minecraft)
- Independiente de YouTube Shorts (cero reciclaje).
- Voz neuronal HD vía voice_server.py (:5002) con timestamps palabra por palabra.
- Visuales oscuros cinematográficos 1080x1920 @ 30fps con partículas, barras de onda,
  cambios de escena y subtítulos dinámicos tipo TikTok sincronizados al audio.
- Mezcla de música Phonk/oscura ducked + loudnorm + remux sin metadatos.
"""
import argparse
import hashlib
import json
import math
import os
import random
import re
import signal
import subprocess
import tempfile
import time
from pathlib import Path

import numpy as np
import requests
from PIL import Image, ImageDraw, ImageFont

PROJECT_DIR = Path(__file__).resolve().parent
DATA_DIR = PROJECT_DIR / "data"
HISTORY_FILE = DATA_DIR / "tiktok_stories_history.json"


def _ffmpeg_bin() -> str:
    env_bin = os.environ.get("P9X_FFMPEG_BIN", "").strip()
    if env_bin:
        if Path(env_bin).is_file() and os.access(env_bin, os.X_OK):
            return env_bin
        raise FileNotFoundError(f"P9X_FFMPEG_BIN no existe o no es ejecutable: {env_bin}")
    for candidate in ("/usr/bin/ffmpeg", "/usr/local/bin/ffmpeg"):
        if Path(candidate).is_file() and os.access(candidate, os.X_OK):
            return candidate
    raise FileNotFoundError("FFmpeg no encontrado en /usr/bin/ffmpeg ni /usr/local/bin/ffmpeg")
MUSIC_DIR = PROJECT_DIR / "dance_party" / "music"

VOICE_SERVER_URL = os.getenv("P9X_VOICE_SERVER_URL", "http://127.0.0.1:5002/synthesize")
LLM_ENDPOINT = os.getenv("P9X_LLM_ENDPOINT", "http://127.0.0.1:11434/v1/chat/completions")

WIDTH = 1080
HEIGHT = 1920
FPS = 30

FONT_BOLD_CANDIDATES = [
    "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf",
    "/usr/share/fonts/truetype/liberation/LiberationSans-Bold.ttf",
]

PALETTES = {
    "roblox": {
        "badge": "MISTERIO ROBLOX",
        "bg_top": (12, 6, 24),
        "bg_bot": (32, 6, 18),
        "accent": (255, 56, 96),
        "highlight": (0, 240, 255),
        "grid": (90, 22, 55),
        "tags": ["#roblox", "#misteriosroblox", "#curiosidadesgamer", "#gaming"],
    },
    "gta": {
        "badge": "SECRETO GTA",
        "bg_top": (14, 8, 28),
        "bg_bot": (28, 14, 8),
        "accent": (255, 168, 38),
        "highlight": (255, 224, 71),
        "grid": (85, 45, 20),
        "tags": ["#gta5", "#misteriosgta", "#curiosidadesgamer", "#gaming"],
    },
    "minecraft": {
        "badge": "HISTORIA MINECRAFT",
        "bg_top": (6, 20, 16),
        "bg_bot": (10, 12, 26),
        "accent": (46, 232, 138),
        "highlight": (130, 255, 190),
        "grid": (18, 72, 50),
        "tags": ["#minecraft", "#misteriosminecraft", "#curiosidadesgamer", "#gaming"],
    },
}

VOICES = [
    ("qwen3:ryan", "+4%", "+0Hz"),
    ("qwen3:aiden:joy", "+5%", "+0Hz"),
    ("qwen3:vivian:joy", "+4%", "+0Hz"),
]

# Banco inicial curado de historias/misterios/curiosidades 100% enfocadas a retención en TikTok
STORY_BANK = [
    {
        "id": "rbx_john_doe_2017",
        "game": "roblox",
        "title": "El día que Roblox casi colapsa por John Doe",
        "hook": "El 18 de marzo de 2017 millones de jugadores tuvieron miedo de abrir Roblox.",
        "body": "Todo empezó con un rumor: la cuenta de prueba John Doe, creada en 2005 por los propios fundadores, iba a hackear el juego entero. Miles de cuentas se vaciaron por pánico y el tráfico rompió récords. Al final era solo una cuenta interna sin uso, pero quedó como el mito más famoso de Roblox.",
        "question": "¿Tú estabas jugando Roblox ese día o ni lo conocías?",
    },
    {
        "id": "gta_monte_gordo",
        "game": "gta",
        "title": "El fantasma real que solo aparece a las 11 PM en GTA 5",
        "hook": "Si subes al Monte Gordo en GTA 5 a las once de la noche, verás algo que no debería estar ahí.",
        "body": "Sobre una roca aparece la silueta de Jolene Cranley-Evans mirando al vacío. Si te acercas desaparece, pero deja escrita una palabra en la piedra: Jock, el nombre de su esposo y candidato político. Rockstar confirmó así un crimen oculto dentro del juego que casi ningún jugador resolvió completo.",
        "question": "¿Alguna vez fuiste a buscar este fantasma en GTA 5?",
    },
    {
        "id": "mc_disco_11",
        "game": "minecraft",
        "title": "El mensaje escondido dentro del Disco 11 de Minecraft",
        "hook": "El Disco 11 de Minecraft dura exactamente un minuto con once segundos y guarda un secreto inquietante.",
        "body": "Si pasas su audio por un espectrograma, al final aparecen dibujados la cara de Steve y los números 12418. En realidad es la firma del compositor C418, pero la grabación de pasos corriendo y respiración agitada creó una de las teorías más oscuras de toda la comunidad.",
        "question": "¿Cuál es el sonido más raro que has escuchado en una cueva de Minecraft?",
    },
    {
        "id": "rbx_1x1x1x1",
        "game": "roblox",
        "title": "La verdad detrás del hacker 1x1x1x1 en Roblox",
        "hook": "Durante años los jugadores de Roblox juraron que 1x1x1x1 era un hacker capaz de borrar el servidor.",
        "body": "La historia nació en los foros oficiales y muchos afirmaban haberlo visto en partidas privadas. Tiempo después Shedletsky, ex director creativo de Roblox, confesó la verdad: la cuenta la creó él mismo para probar errores de seguridad y alimentar el misterio entre los jugadores.",
        "question": "¿Creías que 1x1x1x1 era un hacker real o ya sabías la verdad?",
    },
    {
        "id": "gta_infinito_8",
        "game": "gta",
        "title": "El misterio sin resolver del Infinito 8 en GTA 5",
        "hook": "En el desierto de GTA 5 hay mensajes pintados en las paredes que pocos jugadores se detuvieron a leer.",
        "body": "Todos hablan del número ocho y de ocho víctimas escondidas. Si sigues las pistas desde la casa quemada hasta una celda en la prisión y luego buceas al norte del mapa, encuentras los ocho restos en el fondo del mar. Es uno de los secretos más oscuros que diseñó Rockstar.",
        "question": "¿Conocías el caso del Infinito 8 o te acabas de enterar?",
    },
    {
        "id": "mc_far_lands",
        "game": "minecraft",
        "title": "El muro imposible al final del mundo de Minecraft",
        "hook": "En las versiones antiguas de Minecraft, si caminabas doce millones de bloques, el mundo se rompía por completo.",
        "body": "El terreno dejaba de generarse normal y se levantaban murallas gigantes llenas de cuevas infinitas llamadas las Far Lands. No era un bioma secreto, sino un fallo matemático del generador de ruido. Un jugador real caminó durante años en directo solo para llegar hasta ellas.",
        "question": "¿Sabías que existían las Far Lands antes del borde actual?",
    },
    {
        "id": "rbx_guest_666",
        "game": "roblox",
        "title": "Por qué Roblox eliminó a los Guests y nació Guest 666",
        "hook": "Antes podías jugar Roblox sin crear cuenta, pero una leyenda oscura se adueñó de esos perfiles.",
        "body": "Los jugadores sin registro aparecían como Guests con un número al final. La comunidad inventó que Guest 666 tenía permisos de administrador y podía entrar a cualquier servidor para expulsar a todos. En 2017 Roblox eliminó el sistema de invitados, pero el mito jamás murió.",
        "question": "¿Llegaste a jugar como Guest en Roblox o eres de la nueva generación?",
    },
    {
        "id": "gta_ciudad_bajo_mapa",
        "game": "gta",
        "title": "La ciudad secreta escondida en el cielo de GTA San Andreas",
        "hook": "En GTA San Andreas existe un pedazo entero de Liberty City flotando en el cielo fuera del mapa.",
        "body": "Rockstar solo lo construyó para una misión corta en la nieve, pero nunca lo borró del mundo. Con un truco de jetpack dentro de un gimnasio podías atravesar el techo y volar hasta esa ciudad oculta, aunque casi todo el suelo era falso y caías al vacío.",
        "question": "¿Alguna vez intentaste llegar a Liberty City en GTA San Andreas?",
    },
    {
        "id": "mc_herobrine_origen",
        "game": "minecraft",
        "title": "Cómo una imagen editada creó al personaje más temido de Minecraft",
        "hook": "Herobrine nunca existió en el código de Minecraft, pero asustó a millones durante más de diez años.",
        "body": "Todo nació en 2010 con una captura borrosa de un Steve con ojos blancos en la niebla. El rumor creció tanto que Mojang empezó a escribir en cada actualización: Herobrine eliminado, solo para bromear con la comunidad y mantener viva la leyenda.",
        "question": "¿De pequeño creíste que Herobrine podía aparecer en tu mundo?",
    },
    {
        "id": "rbx_doors_codigo",
        "game": "roblox",
        "title": "El detalle en Roblox Doors que te salva de Figure sin correr",
        "hook": "La mayoría de jugadores muere en la biblioteca de Roblox Doors por cometer un solo error.",
        "body": "Figure es completamente ciego y solo reacciona al sonido y al ritmo cardíaco dentro de los armarios. Si te agachas desde el primer segundo y escuchas el sonido brillante de los libros, puedes pasar a centímetros de él sin que te detecte ni una sola vez.",
        "question": "¿Hasta qué puerta has logrado llegar en Roblox Doors?",
    },
    {
        "id": "gta_monte_chiliad",
        "game": "gta",
        "title": "El mural del Monte Chiliad que volvió locos a los fans de GTA 5",
        "hook": "Durante más de diez años millones de jugadores intentaron descifrar el mural del Monte Chiliad en GTA 5.",
        "body": "El dibujo mostraba un ovni, un huevo y un jetpack escondidos dentro de la montaña. Al completar el juego al cien por ciento, a las tres de la mañana con lluvia aparece un ovni real sobre la cima, pero el resto era un adelanto de un DLC cancelado que terminó en GTA Online.",
        "question": "¿Crees que GTA 6 traerá un misterio más grande que el Monte Chiliad?",
    },
    {
        "id": "mc_warden_ciego",
        "game": "minecraft",
        "title": "Por qué el Warden de Minecraft no está hecho para ser derrotado",
        "hook": "El Warden tiene más vida que el Dragón del End y el Wither juntos, y hay una razón detrás.",
        "body": "Mojang diseñó las Ciudades Antiguas como un nivel de terror puro. El Warden no te da ningún botín valioso al morir porque el objetivo nunca fue pelear contra él, sino moverte en silencio usando lana para que sus sensores de vibración no te escuchen.",
        "question": "¿Alguna vez derrotaste al Warden en supervivencia o prefieres evitarlo?",
    },
]


def _pick_font(size: int) -> ImageFont.FreeTypeFont:
    for path in FONT_BOLD_CANDIDATES:
        if os.path.exists(path):
            return ImageFont.truetype(path, size)
    return ImageFont.load_default()


def _load_history() -> list:
    try:
        if HISTORY_FILE.exists():
            data = json.loads(HISTORY_FILE.read_text(encoding="utf-8"))
            if isinstance(data, list):
                return data
    except Exception:
        pass
    return []


def _save_history(entries: list):
    DATA_DIR.mkdir(parents=True, exist_ok=True)
    tmp = HISTORY_FILE.with_suffix(".json.tmp")
    tmp.write_text(json.dumps(entries[-80:], ensure_ascii=False, indent=2), encoding="utf-8")
    os.replace(tmp, HISTORY_FILE)


def _generate_llm_story(used_titles: list) -> dict | None:
    """Genera una historia/curiosidad gamer nueva vía llama-server local si se agotó el banco."""
    game = random.choice(["roblox", "gta", "minecraft"])
    game_label = {"roblox": "Roblox", "gta": "GTA 5 / GTA San Andreas", "minecraft": "Minecraft"}[game]
    avoid = ", ".join(used_titles[-12:])
    prompt = (
        f"Escribe un guion corto para TikTok en español neutro sobre un misterio real, curiosidad o secreto poco conocido de {game_label}. "
        f"Evita repetir estos temas: {avoid}. "
        "Responde SOLO con JSON válido con las claves: title (max 65 chars), hook (1 frase impactante de 10-18 palabras), "
        "body (2 o 3 frases claras, 40-55 palabras, sin relleno), question (1 pregunta corta para generar comentarios, sin pedir seguidores ni likes)."
    )
    try:
        resp = requests.post(
            LLM_ENDPOINT,
            json={
                "model": "local",
                "messages": [
                    {"role": "system", "content": "Eres guionista viral de TikTok gaming. Respondes solo JSON limpio."},
                    {"role": "user", "content": prompt},
                ],
                "temperature": 0.85,
                "max_tokens": 350,
            },
            timeout=25,
        )
        if resp.status_code != 200:
            return None
        content = resp.json()["choices"][0]["message"]["content"]
        m = re.search(r"\{[\s\S]*\}", content)
        if not m:
            return None
        parsed = json.loads(m.group(0))
        title = str(parsed.get("title") or "").strip()[:75]
        hook = str(parsed.get("hook") or "").strip()
        body = str(parsed.get("body") or "").strip()
        question = str(parsed.get("question") or "").strip()
        if len(title) < 10 or len(hook) < 20 or len(body) < 60 or len(question) < 10:
            return None
        sid = f"ai_{game}_{hashlib.md5(title.encode('utf-8')).hexdigest()[:8]}"
        return {"id": sid, "game": game, "title": title, "hook": hook, "body": body, "question": question}
    except Exception:
        return None


def pick_story(preferred_game: str = "") -> dict:
    history = _load_history()
    used_ids = {str(h.get("id") or "") for h in history}
    used_titles = [str(h.get("title") or "") for h in history if h.get("title")]

    candidates = [
        s for s in STORY_BANK
        if s["id"] not in used_ids and (not preferred_game or s["game"] == preferred_game)
    ]
    if candidates:
        return random.choice(candidates)

    llm_story = _generate_llm_story(used_titles)
    if llm_story:
        return llm_story

    # Si se agotó el banco y LLM no respondió, reciclar el más antiguo
    pool = [s for s in STORY_BANK if not preferred_game or s["game"] == preferred_game] or STORY_BANK
    return random.choice(pool)


def synthesize_narration(full_text: str, out_wav: Path) -> tuple[float, list]:
    voice_name, rate, pitch = random.choice(VOICES)
    resp = requests.post(
        VOICE_SERVER_URL,
        json={
            "text": full_text,
            "voice": voice_name,
            "output_path": str(out_wav),
            "split_segments": False,
            "rate": rate,
            "pitch": pitch,
            "volume": "+4%",
        },
        timeout=60,
    )
    resp.raise_for_status()
    data = resp.json()
    duration = float(data.get("duration") or 0.0)
    timings = data.get("word_timings") or []
    if duration <= 1.0 or not out_wav.exists():
        raise RuntimeError(f"TTS inválido: {data}")
    return duration, timings


def _build_subtitle_chunks(full_text: str, duration: float, word_timings: list) -> list:
    """Agrupa palabras en bloques cortos de 2-3 palabras sincronizados al audio."""
    words = []
    if isinstance(word_timings, list) and len(word_timings) >= 4:
        for w in word_timings:
            txt = str(w.get("word") or w.get("text") or "").strip()
            st = float(w.get("start") or 0.0)
            en = float(w.get("end") or (st + 0.25))
            if txt:
                words.append({"text": txt, "start": st, "end": max(en, st + 0.08)})
    if not words:
        raw_words = [w for w in full_text.split() if w.strip()]
        step = max(0.18, (duration - 0.3) / max(1, len(raw_words)))
        for idx, txt in enumerate(raw_words):
            st = idx * step
            words.append({"text": txt, "start": st, "end": min(duration, st + step)})

    chunks = []
    i = 0
    while i < len(words):
        grp = words[i:i + 3]
        if len(grp) == 3 and sum(len(x["text"]) for x in grp) > 20:
            grp = words[i:i + 2]
        chunks.append({
            "words": grp,
            "start": grp[0]["start"],
            "end": grp[-1]["end"],
        })
        i += len(grp)
    return chunks


def _pick_music_track() -> Path | None:
    preferred = [
        "URBAN_Fired_Up_Phonk.mp3",
        "mwmohwgi_Step_Back_-_1nonly.mp3",
        "EDM_Freakshow_Bounce.mp3",
        "DEMBOW_Alerta_Viral.mp3",
    ]
    for name in preferred:
        p = MUSIC_DIR / name
        if p.exists():
            return p
    if MUSIC_DIR.exists():
        tracks = sorted(MUSIC_DIR.glob("*.mp3"))
        if tracks:
            return random.choice(tracks)
    return None


def _make_base_gradient(top_rgb, bot_rgb) -> np.ndarray:
    y = np.linspace(0.0, 1.0, HEIGHT, dtype=np.float32)[:, None]
    arr = np.zeros((HEIGHT, WIDTH, 3), dtype=np.float32)
    for c in range(3):
        arr[:, :, c] = top_rgb[c] * (1.0 - y) + bot_rgb[c] * y
    # Viñeta radial oscura para look cinematográfico
    yy, xx = np.ogrid[:HEIGHT, :WIDTH]
    cy, cx = HEIGHT * 0.48, WIDTH * 0.5
    dist = np.sqrt(((xx - cx) / (WIDTH * 0.72)) ** 2 + ((yy - cy) / (HEIGHT * 0.62)) ** 2)
    vignette = np.clip(1.0 - 0.55 * (dist ** 2), 0.35, 1.0).astype(np.float32)
    arr *= vignette[:, :, None]
    return arr.astype(np.uint8)


def _wrap_text(draw: ImageDraw.ImageDraw, text: str, font: ImageFont.FreeTypeFont, max_w: int) -> list[str]:
    words = text.split()
    lines = []
    cur = []
    for w in words:
        test = " ".join(cur + [w])
        bbox = draw.textbbox((0, 0), test, font=font)
        if (bbox[2] - bbox[0]) <= max_w or not cur:
            cur.append(w)
        else:
            lines.append(" ".join(cur))
            cur = [w]
    if cur:
        lines.append(" ".join(cur))
    return lines


def _draw_outlined_text(draw, xy, text, font, fill, outline=(0, 0, 0), stroke=6):
    x, y = xy
    draw.text((x, y), text, font=font, fill=fill, stroke_width=stroke, stroke_fill=outline)


def render_story_video(story: dict, out_mp4: Path) -> dict:
    palette = PALETTES.get(story["game"], PALETTES["roblox"])
    full_narration = f"{story['hook']} {story['body']} {story['question']}"

    with tempfile.TemporaryDirectory(prefix="p9x_ttstory_") as tmpdir:
        tmp = Path(tmpdir)
        voice_wav = tmp / "voice.wav"
        voice_dur, word_timings = synthesize_narration(full_narration, voice_wav)
        total_dur = max(12.0, voice_dur + 0.8)
        total_frames = int(math.ceil(total_dur * FPS))
        chunks = _build_subtitle_chunks(full_narration, voice_dur, word_timings)

        base_bg = _make_base_gradient(palette["bg_top"], palette["bg_bot"])
        rng = np.random.default_rng(int(hashlib.md5(story["id"].encode()).hexdigest()[:8], 16))
        num_particles = 42
        px = rng.uniform(0, WIDTH, num_particles)
        py = rng.uniform(0, HEIGHT, num_particles)
        p_speed = rng.uniform(18, 65, num_particles)
        p_size = rng.integers(3, 9, num_particles)

        font_badge = _pick_font(34)
        font_title = _pick_font(56)
        font_sub = _pick_font(78)
        font_small = _pick_font(32)

        raw_video = tmp / "video_only.mp4"
        use_vaapi = os.path.exists("/dev/dri/renderD128")
        if use_vaapi:
            ff_cmd = [
                _ffmpeg_bin(), "-y", "-v", "error",
                "-f", "rawvideo", "-vcodec", "rawvideo",
                "-pix_fmt", "rgb24", "-s", f"{WIDTH}x{HEIGHT}", "-r", str(FPS),
                "-i", "pipe:0",
                "-vaapi_device", "/dev/dri/renderD128",
                "-vf", "format=nv12,hwupload",
                "-c:v", "h264_vaapi", "-b:v", "4500k", "-maxrate", "5500k",
                "-r", str(FPS), "-g", str(FPS * 2),
                str(raw_video),
            ]
        else:
            ff_cmd = [
                _ffmpeg_bin(), "-y", "-v", "error",
                "-f", "rawvideo", "-vcodec", "rawvideo",
                "-pix_fmt", "rgb24", "-s", f"{WIDTH}x{HEIGHT}", "-r", str(FPS),
                "-i", "pipe:0",
                "-c:v", "libx264", "-preset", "veryfast", "-crf", "20",
                "-pix_fmt", "yuv420p", "-r", str(FPS), "-g", str(FPS * 2),
                str(raw_video),
            ]

        proc = subprocess.Popen(ff_cmd, stdin=subprocess.PIPE, start_new_session=True)
        accent = palette["accent"]
        highlight = palette["highlight"]
        grid_col = palette["grid"]

        # Pre-calcular líneas del título superior
        dummy = ImageDraw.Draw(Image.new("RGB", (WIDTH, 200)))
        title_lines = _wrap_text(dummy, story["title"].upper(), font_title, WIDTH - 140)[:3]

        try:
            for f in range(total_frames):
                t = f / FPS
                progress = min(1.0, t / total_dur)

                img = Image.fromarray(base_bg, mode="RGB")
                draw = ImageDraw.Draw(img)

                # Rejilla perspectiva animada sutil en la parte inferior
                offset_y = int((t * 48) % 90)
                for gy in range(1180 + offset_y, HEIGHT, 90):
                    draw.line([(0, gy), (WIDTH, gy)], fill=grid_col, width=2)
                for gx in range(0, WIDTH + 1, 135):
                    draw.line([(gx, 1180), (gx, HEIGHT)], fill=grid_col, width=1)

                # Partículas flotantes luminosas
                for idx in range(num_particles):
                    cur_y = (py[idx] - t * p_speed[idx]) % HEIGHT
                    cur_x = (px[idx] + math.sin(t * 1.3 + idx) * 18) % WIDTH
                    sz = int(p_size[idx])
                    col = highlight if idx % 3 == 0 else accent
                    draw.ellipse([cur_x - sz, cur_y - sz, cur_x + sz, cur_y + sz], fill=col)

                # Pulso de energía lateral / marco superior
                pulse = int(12 + 8 * math.sin(t * 5.0))
                draw.rectangle([48, 195, WIDTH - 48, 199], fill=accent)

                # Badge superior (categoría)
                badge_txt = palette["badge"]
                bb = draw.textbbox((0, 0), badge_txt, font=font_badge)
                bw = (bb[2] - bb[0]) + 56
                bx0 = (WIDTH - bw) // 2
                draw.rounded_rectangle([bx0, 120, bx0 + bw, 178], radius=24, fill=accent)
                draw.text((bx0 + 28, 130), badge_txt, font=font_badge, fill=(10, 10, 14))

                # Título del misterio en zona segura superior
                ty = 230
                for line in title_lines:
                    lb = draw.textbbox((0, 0), line, font=font_title)
                    lw = lb[2] - lb[0]
                    _draw_outlined_text(draw, ((WIDTH - lw) // 2, ty), line, font_title, fill=(245, 245, 250), stroke=5)
                    ty += 68

                # Subtítulos dinámicos sincronizados al centro (zona segura TikTok)
                active_chunk = None
                for ch in chunks:
                    if ch["start"] - 0.05 <= t <= ch["end"] + 0.15:
                        active_chunk = ch
                        break
                if active_chunk:
                    words = active_chunk["words"]
                    # Medir ancho total del bloque para centrarlo
                    space_w = 24
                    widths = []
                    for w in words:
                        wb = draw.textbbox((0, 0), w["text"].upper(), font=font_sub)
                        widths.append(wb[2] - wb[0])
                    total_w = sum(widths) + space_w * (len(words) - 1)
                    if total_w > WIDTH - 110:
                        # Dibujar en 2 líneas si es muy ancho
                        mid = max(1, len(words) // 2)
                        rows = [words[:mid], words[mid:]]
                    else:
                        rows = [words]

                    sub_y = 890 if len(rows) == 1 else 840
                    for row in rows:
                        r_widths = [
                            (lambda b: b[2] - b[0])(draw.textbbox((0, 0), w["text"].upper(), font=font_sub))
                            for w in row
                        ]
                        row_w = sum(r_widths) + space_w * (len(row) - 1)
                        cx = (WIDTH - row_w) // 2
                        for w, rw in zip(row, r_widths):
                            is_active = w["start"] - 0.03 <= t <= w["end"] + 0.08
                            color = highlight if is_active else (255, 255, 255)
                            y_bump = -8 if is_active else 0
                            _draw_outlined_text(
                                draw,
                                (cx, sub_y + y_bump),
                                w["text"].upper(),
                                font_sub,
                                fill=color,
                                outline=(0, 0, 0),
                                stroke=9,
                            )
                            cx += rw + space_w
                        sub_y += 102

                # Visualizador de ondas de audio animado en zona inferior segura
                bars = 26
                bar_w = 14
                bar_gap = 12
                total_bars_w = bars * bar_w + (bars - 1) * bar_gap
                bx_start = (WIDTH - total_bars_w) // 2
                base_bar_y = 1495
                for b in range(bars):
                    wave = abs(math.sin(t * 7.5 + b * 0.45)) * abs(math.cos(t * 3.1 - b * 0.25))
                    bh = int(16 + wave * (95 if t < voice_dur else 22))
                    bx = bx_start + b * (bar_w + bar_gap)
                    col = highlight if b % 2 == 0 else accent
                    draw.rounded_rectangle([bx, base_bar_y - bh, bx + bar_w, base_bar_y + bh // 3], radius=6, fill=col)

                # Barra de progreso superior/inferior limpia
                bar_x0, bar_x1, bar_y0 = 90, WIDTH - 90, 1580
                draw.rounded_rectangle([bar_x0, bar_y0, bar_x1, bar_y0 + 12], radius=6, fill=(45, 45, 60))
                fill_x = int(bar_x0 + (bar_x1 - bar_x0) * progress)
                draw.rounded_rectangle([bar_x0, bar_y0, max(bar_x0 + 12, fill_x), bar_y0 + 12], radius=6, fill=highlight)

                # Indicador discreto de lectura (sin pedir follows ni likes)
                if progress > 0.78:
                    hint = "¿Qué opinas de esta historia?"
                    hb = draw.textbbox((0, 0), hint, font=font_small)
                    hw = hb[2] - hb[0]
                    _draw_outlined_text(draw, ((WIDTH - hw) // 2, 1620 - pulse // 4), hint, font_small, fill=(235, 235, 245), stroke=4)

                proc.stdin.write(img.tobytes())
        finally:
            if proc.stdin:
                try:
                    proc.stdin.close()
                except Exception:
                    pass
            try:
                ret = proc.wait(timeout=30)
            except subprocess.TimeoutExpired:
                try:
                    os.killpg(proc.pid, signal.SIGKILL)
                except OSError:
                    proc.kill()
                ret = proc.wait(timeout=5)
        if ret != 0 or not raw_video.exists():
            raise RuntimeError(f"FFmpeg falló renderizando video base (rc={ret})")

        # Mezclar narración + música Phonk ducked + loudnorm + remux limpio sin metadatos
        music_path = _pick_music_track()
        out_mp4.parent.mkdir(parents=True, exist_ok=True)
        if music_path:
            mix_cmd = [
                _ffmpeg_bin(), "-y", "-v", "error",
                "-i", str(raw_video),
                "-i", str(voice_wav),
                "-stream_loop", "-1", "-i", str(music_path),
                "-filter_complex",
                f"[1:a]aformat=sample_rates=44100:channel_layouts=stereo,volume=1.15[v];"
                f"[2:a]aformat=sample_rates=44100:channel_layouts=stereo,volume=0.14,afade=t=in:d=0.6,afade=t=out:st={max(1.0, total_dur - 1.2):.2f}:d=1.2[m];"
                f"[v][m]amix=inputs=2:duration=first:dropout_transition=2,loudnorm=I=-15:TP=-1.5:LRA=11[aout]",
                "-map", "0:v:0", "-map", "[aout]",
                "-c:v", "copy", "-c:a", "aac", "-b:a", "160k", "-ar", "44100", "-ac", "2",
                "-shortest", "-map_metadata", "-1", "-map_chapters", "-1", "-movflags", "+faststart",
                str(out_mp4),
            ]
        else:
            mix_cmd = [
                _ffmpeg_bin(), "-y", "-v", "error",
                "-i", str(raw_video),
                "-i", str(voice_wav),
                "-map", "0:v:0", "-map", "1:a:0",
                "-c:v", "copy", "-c:a", "aac", "-b:a", "160k", "-ar", "44100", "-ac", "2",
                "-shortest", "-map_metadata", "-1", "-map_chapters", "-1", "-movflags", "+faststart",
                str(out_mp4),
            ]
        subprocess.run(mix_cmd, check=True, timeout=60)

    # Registrar en historial para no repetir historias
    history = _load_history()
    history.append({
        "id": story["id"],
        "game": story["game"],
        "title": story["title"],
        "created_at": time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime()),
    })
    _save_history(history)

    return {
        "ok": True,
        "id": story["id"],
        "game": story["game"],
        "title": story["title"],
        "question": story["question"],
        "caption": f"{story['title']} — {story['question']}".strip()[:175],
        "hashtags": palette["tags"],
        "video_path": str(out_mp4),
        "duration": round(total_dur, 1),
    }


def main():
    parser = argparse.ArgumentParser(description="Generador exclusivo de Historias/Misterios Gamer para TikTok")
    parser.add_argument("--out", required=True, help="Ruta de salida del MP4")
    parser.add_argument("--game", default="", choices=["", "roblox", "gta", "minecraft"], help="Juego opcional")
    args = parser.parse_args()

    story = pick_story(preferred_game=args.game)
    res = render_story_video(story, Path(args.out))
    print(json.dumps(res, ensure_ascii=False))


if __name__ == "__main__":
    main()
