<div align="center">

# ⚡ Projecto 9x (v3.0) — Rust-Native Multi-Stream, Interactive Live & Content Automation Engine
### Plataforma Autónoma Multi-Cuenta en Rust con GPU Intel VAAPI, Proxy SEI In-Process y Aislamiento VPN

[![Rust](https://img.shields.io/badge/Rust-Edition%202024%20(1.100+)-orange.svg)](https://www.rust-lang.org/)
[![Tokio + Axum](https://img.shields.io/badge/Runtime-Tokio%20%2B%20Axum%200.8-blue.svg)](https://tokio.rs/)
[![FFmpeg](https://img.shields.io/badge/FFmpeg-7.1%20Intel%20VAAPI-green.svg)](https://ffmpeg.org/)
[![Workspace](https://img.shields.io/badge/Cargo%20Workspace-8%20Crates-purple.svg)](#-arquitectura-del-workspace-8-crates)
[![License](https://img.shields.io/badge/License-MIT-brightgreen.svg)](LICENSE)

*Sistema autónomo multi-cuenta (**v3.0 — 100% migrado a Rust**) compilado en un único binario nativo (`projecto-9x`). Orquesta retransmisión en vivo 24/7 con aceleración hardware Intel VAAPI, Proxy SEI H.264/HEVC in-process, motores interactivos en tiempo real (Dance Party 2D/3D, Goku Host, VTuber Flow, Roblox Bridge, Alertas y TTS Co-Host), automatización anti-detección por CDP directo y producción automatizada de contenido corto (C-Drama, Growth Studio, Kids Shorts, Facebook Reels y Remotion Studio).*

---

</div>

## 🌟 Novedades de la v3.0 (Migración Completa a Rust)

- **Binario único de alto rendimiento (`projecto-9x`):** Sustituye los ~61,000 LOC heredados de Node.js y Python por un workspace Cargo de **8 crates** con concurrencia nativa `tokio` y servidor HTTP/SSE `axum 0.8`.
- **100% compatibilidad de API y datos:** Preserva intacto el dashboard web (`public/`), más de **160 endpoints REST**, los dos canales SSE (`/api/stream/events` y `/api/overlay/events`) y la persistencia lossless de todos los JSON de producción (`config.json`, `live_analytics.json`, `roblox_*.json`, `data/*`, `tiktok/accounts/*`).
- **Proxy SEI H.264/HEVC y Webcast nativos (`p9x-tiktok`):** Inyección de NALU SEI tipo 100 (`XFrameSign`) y cliente TikTok Webcast Protobuf (`prost` + `tokio-tungstenite`) en memoria, eliminando subprocesos Python y Node.js por slot.
- **Renderer 2D/3D RGBA en proceso (`p9x-dance`):** Motor `tiny-skia` + `ab_glyph` + `hound` con instrucciones AVX2 que genera frames `720x1280` RGBA directo al `stdin` de FFmpeg para *Club Plaza*, *Faction War*, *Arena Royale*, *King Duel*, *Spinner Clash*, *Goku Host* y *VTuber Flow*.
- **Stealth CDP directo (`p9x-stealth`):** Cliente Chrome DevTools Protocol sobre WebSocket sin WebDriver ni fugas de `Runtime.enable` para uploads a TikTok/YouTube, warmup orgánico con trayectorias Bézier y Google Flow.
- **Remotion Studio híbrido (`p9x-content` + `remotion_studio/`):** Toda la orquestación IA (storyboard LLM, QA en español, Qwen3-TTS, alineación Whisper, BGM procedural con sidechain ducking y QA visual) corre en Rust (`p9x-content::remotion_ai_engine`), manteniendo únicamente las composiciones React/TSX y `render_suspense_pack.mjs` como paso final de renderizado headless.

---

## 🏗️ Arquitectura del Workspace (8 Crates)

El repositorio sigue un grafo acíclico estricto (DAG) sin dependencias circulares:

```text
                       ┌──────────────────┐
                       │     p9x-core     │  Tipos, Config lossless, EventBus, Auth, VPN IPC, LLM/TTS
                       └────────┬─────────┘
          ┌─────────────────────┼─────────────────────┐
          ▼                     ▼                     ▼
  ┌───────────────┐     ┌───────────────┐     ┌───────────────┐
  │  p9x-stealth  │     │   p9x-dance   │     │  p9x-tiktok   │
  │ HTTP + CDP    │     │ 2D/3D RGBA +  │     │ Webcast WS,   │
  │ Uploaders/    │     │ War/Goku/SFX/ │     │ Signers, PKCE,│
  │ Warmup/Flow   │     │ VTuber Flow   │     │ SEI Proxy     │
  └───────┬───────┘     └───────┬───────┘     └───────┬───────┘
          │                     │                     │
          │         ┌───────────┼───────────┐         │
          │         ▼           ▼           ▼         │
          │   ┌───────────┐ ┌───────────────┐ ┌───────────┐
          │   │p9x-stream │ │p9x-interactive│ │p9x-content│
          │   │ FFmpeg/   │ │ Alerts, Roblox│ │ Growth,   │
          │   │ VAAPI,    │ │ TTS Co-Host,  │ │ C-Drama,  │
          │   │ Scrapers  │ │ Warmup Engine │ │ FB, Kids, │
          │   │ & Monitor │ │               │ │ Remotion  │
          │   └─────┬─────┘ └───────┬───────┘ └─────┬─────┘
          └─────────┴───────────────┼───────────────┘
                                    ▼
                        ┌───────────────────────┐
                        │      p9x-server       │  Binario `projecto-9x`
                        │ Axum 160+ rutas + SSE │  + CLI nativo (`clap`)
                        │ + 8 montajes + Sched. │
                        └───────────────────────┘
```

| Crate | Responsabilidad Principal |
| :--- | :--- |
| `p9x-core` | Errores (`P9xError`), rutas canónicas (`AppPaths`), `AccountStore`, `LiveAnalyticsStore`, `SafetyMonitor`, `VtuberStore`, `RapidApiQuotaStore`, `LiveScheduler`, `WindowsLauncher`, `EventBus`, `VpnManager` (Unix socket), `LlmClient` (`:11434`) y `TtsClient` (`:5002`). |
| `p9x-stealth` | Cliente HTTP anti-detección (`StealthHttpClient`), driver CDP directo (`StealthBrowser`), `tiktok_uploader`, `tiktok_warmup`, `youtube_uploader` y `google_flow`. |
| `p9x-tiktok` | Cifrado `log_encrypt`, `device_gen`, `domain_routing` (TNC v4/NTP), `signers` (RapidAPI + Passport SDK), `xframe_sign`, `streamlabs` (PKCE), `sei_proxy` (FLV + H.264/HEVC SEI 100 en `:19350–19449`), `headless`, `manager` y `webcast` (WS + Protobuf). |
| `p9x-dance` | `canvas` (`tiny-skia`/`ab_glyph`), `war_renderer_3d`, `war_engine`, `war_sfx` (21 SFX 44.1kHz), `goku_host`, `vtuber_flow`, `roblox_widget` y `worker` (pipe RGBA + PNG preview). |
| `p9x-stream` | `engine` (`StreamManager`, pipeline Intel VAAPI / `libx264` + `drawtext`, watchdog 45s), `audio_mixer` (PCM16 44.1kHz), `channel_monitor` (24/7), `youtube_scraper`, `dailymotion` y `youtube_analytics`. |
| `p9x-interactive` | `alerts` (`AlertEngine` + `AlertFeeder` RGBA), `roblox` (`RobloxBridge` + Streamlabs Socket.IO v3), `tts_cohost` (`LiveTtsCoHost`) y `warmup` (`WarmupEngine`). |
| `p9x-content` | `growth` (`GrowthStudio`), `cdrama` (`CdramaEngine`), `suspense`, `clip_dub_sfx`, `story`, `facebook` (Meta Graph API v25.0), `kids_shorts` (OAuth2 PKCE) y `remotion_ai_engine` / `remotion_bridge`. |
| `p9x-server` | Binario `projecto-9x`: cableado de traits entre crates (`state.rs`), middleware PIN/HMAC (`auth.rs`), SSE + telemetría Linux `/proc` y `/sys` + schedulers (`sse.rs`), 160+ rutas (`routes_*.rs`) y CLI (`cli.rs`). |

---

## ⚙️ Perfil de Hardware y Optimización (HADES)

El proyecto está afinado para el servidor **HADES** (Debian 13 `trixie` `x86_64`, Linux `x64v3-xanmod`):

- **CPU:** Intel Core i5-8250U (4c/8t, AVX2 + FMA3, arquitectura `x86-64-v3`).
- **GPU Hardware Video:** Intel UHD Graphics 620 (`/dev/dri/renderD128`) para decodificación y codificación `h264_vaapi` (con fallback automático a `libx264`). El usuario del servicio (`hades`) requiere pertenecer a los grupos `video` y `render`.
- **Compilación y Linker (`.cargo/config.toml` + `Cargo.toml`):**
  - Linker rápido: `-C link-arg=-fuse-ld=lld` (`ld.lld`).
  - Vectorización nativa: `-C target-cpu=x86-64-v3`.
  - Perfil `[profile.release]`: `opt-level = 3`, `lto = "thin"`, `codegen-units = 1`, `panic = "abort"`, `strip = true`.
- **Servicios Locales Integrados:**
  - `llama-manager` en `http://127.0.0.1:11434` (copy viral, chat IA, storyboards, QA).
  - `kokoro-voice-server` / Qwen3-TTS en `http://127.0.0.1:5002` (co-host TTS, doblaje, narración).

---

## 🚀 Compilación, Pruebas y Ejecución

### Prerrequisitos del Sistema
- Toolchain Rust (`rustc` / `cargo` / `clippy` 1.100+, edición 2024) instalada globalmente en `/usr/local/rustup` y `/usr/local/cargo/bin`.
- Dependencias nativas: `build-essential`, `pkg-config`, `cmake`, `lld`, `libssl-dev`, `libsqlite3-dev`, `ffmpeg` (con soporte VAAPI y `libfreetype`), `yt-dlp`.
- Chromium / Playwright Chromium (ej. `/home/hades/.cache/ms-playwright/chromium-*/chrome-linux64/chrome`) para automatización CDP en `p9x-stealth`.
- Node.js (solo requerido si se invoca el renderizador TSX final de `remotion_studio/`).

### Comandos de Desarrollo y Release

En HADES, exporta siempre la ruta del toolchain del sistema (manteniendo `CARGO_HOME` por usuario):

```bash
export RUSTUP_HOME=/usr/local/rustup
export PATH="/usr/local/cargo/bin:$PATH"

# Verificación estricta con Clippy (0 warnings)
cargo clippy --workspace -- -D warnings

# Suite completa de pruebas del workspace (92 tests)
cargo test --workspace

# Compilar binario optimizado de producción
cargo build --release --bin projecto-9x

# Ejecutar servidor HTTP/SSE en puerto personalizado (staging)
PORT=9091 ./target/release/projecto-9x serve
```

> **Nota sobre `/tmp` en compilaciones paralelas:** En HADES `/tmp` es `tmpfs` (~3.9 GiB). Si ejecutas múltiples compilaciones en paralelo, usa `CARGO_TARGET_DIR=/var/tmp/...` o el `target/` estándar en disco.

---

## 💻 Subcomandos CLI (`projecto-9x`)

El binario unificado reemplaza tanto a `server.js` como a todos los scripts CLI de Python:

| Subcomando | Descripción |
| :--- | :--- |
| `projecto-9x` / `projecto-9x serve [--port <PORT>]` | Inicia el servidor HTTP/SSE, schedulers en segundo plano y dashboard web (puerto por defecto `9090` o variable `PORT`). |
| `projecto-9x tiktok <args...>` | Gestor nativo de TikTok Live (reemplazo drop-in de `tiktok/tiktok_manager.py` compatible con `p9x-vpnd`). |
| `projecto-9x warmup <args...>` | Motor de warmup orgánico vía CDP (reemplazo drop-in de `tiktok/tiktok_warmup.py` compatible con `p9x-vpnd`). |
| `projecto-9x upload-tiktok <args...>` | Subida y verificación de sesión/posts en TikTok Studio vía CDP (`--check`, `--inspect`, `--dry-run`, etc.). |
| `projecto-9x upload-youtube <args...>` | Subida y verificación de sesión en YouTube Studio vía CDP (`--check`, privacidad, tags). |
| `projecto-9x google-flow <args...>` | Generación, descarga y normalización FFmpeg de clips con Google Flow (Veo/Imagen). |
| `projecto-9x dance [--style <STYLE>] [--lang <LANG>] [--preview-out <PNG>]` | Renderiza un frame PNG de vista previa del motor Dance Party (`arena_royale`, `faction_war`, `king_duel`, `spinner_clash`, `goku_host`, `vtuber_flow`, etc.). |

---

## 🛡️ Despliegue en Producción: Systemd + VPN Netns

Projecto 9x corre en producción gestionado por **systemd** (no por PM2) y acoplado a un espacio de nombres de red aislado (`p9x-vpn`) para tráfico TikTok/OpenVPN:

| Unidad Systemd | Rol |
| :--- | :--- |
| `p9x-netns.service` | Ejecuta `/usr/local/sbin/p9x-netns-setup`: crea el netns `p9x-vpn`, mountns aislado (`/run/p9x-etc/mntns`), par veth `10.200.9.1/30` ↔ `10.200.9.2/30` y desactiva IPv6 dentro del namespace. |
| `p9x-openvpn.service` | Vinculado a `p9x-netns.service`: levanta el túnel `tun-p9x` dentro de `p9x-vpn` con el perfil activo (`/etc/openvpn/proton-p9x/proton-p9x.conf`). |
| `p9x-vpnd.service` | Daemon privilegiado (`/usr/local/sbin/p9x-vpnd`) con API HTTP/1.1 sobre Unix socket `/run/p9x-vpnd/ctl.sock` (`0660 root:hades`). Expone control de VPN (`/status`, `/netdev`, `/exit-ip`, `/start`, `/stop`, `/restart`, `/import`, `/activate`, `/delete`, `/credentials`, `/logs`) y ejecuta operaciones TikTok/Warmup dentro del netns mediante `/usr/local/sbin/p9x-vpn-exec`. |
| `p9x-app.service` | Servicio principal (`User=hades`, `Group=hades`, `SupplementaryGroups=video render`, `PORT=9090`, `P9X_USE_VPN=1`, `LimitNOFILE=65536`). Ejecuta `target/release/projecto-9x serve` tras las unidades de red y VPN. |

```bash
# Inspección y control de producción
sudo systemctl status p9x-app.service p9x-vpnd.service p9x-openvpn.service p9x-netns.service
journalctl -u p9x-app.service -f
```

---

## 🌐 Superficie HTTP, SSE y Frontend

- **Dashboard Web (`public/`):** Servido directamente desde `/` (`index.html`, `overlay.html`, `app.js`, `style.css`, módulos `*_ui.js`), junto con `/vendor/:asset` y 8 montajes estáticos (`/alerts-assets/gifs`, `/alerts-assets/sounds`, `/alerts-assets/tts`, `/dance-music`, `/dance-gifts`, `/clips-assets`, `/kids-shorts-videos`, `/remotion-qa-stills`).
- **Autenticación:** Middleware de PIN (`scrypt`) + cookie de sesión `p9x_session` firmada con HMAC-SHA256 (`HttpOnly`, `SameSite=Lax`). Rutas públicas permitidas sin sesión: `/api/auth/*`, `/api/overlay/events`, `/api/roblox/poll`, `/api/roblox/avatar` y `/oauth/youtube/callback`.
- **160+ Endpoints REST:** Cubren cuentas/Streamlabs, streams multi-slot/donaciones/Dance Party, VTuber, monitores 24/7 y descubrimiento YouTube/Radar, VPN/watchdog, analíticas en vivo/CSV, schedules, alertas, Roblox Bridge, TTS/Voice Studio, Warmup, Growth Studio/C-Drama, Kids Shorts/YouTube OAuth/Remotion y Facebook Reels.
- **Streams SSE en Tiempo Real (keepalive cada 20s):**
  - `GET /api/stream/events` — Emite `event: init` y retransmite los eventos del bus principal (`stream_*`, `system`, `monitors`, `alerts_*`, `roblox_*`, `tts_*`, `vpn_*`, `warmup_*`, `growth_*`, `facebook_state`, `kids_shorts_*`, `remotion_studio_state`, `safety_*`, `analytics_updated`, `schedules_updated`).
  - `GET /api/overlay/events` — Emite `event: overlay_init` y eventos de overlay (`alert_trigger`, `alert_clear`, `alerts_overlay_config`, `tts_speak`) para OBS / fuentes navegador.
- **Nota Híbrida (`remotion_studio/`):** Las composiciones React/TSX en `remotion_studio/src/` y el script `remotion_studio/render_suspense_pack.mjs` se conservan como motor final de renderizado de video headless invocado por `p9x-content::remotion_ai_engine` mediante `tokio::process::Command`.

---

## 📄 Licencia

Distribuido bajo licencia **MIT**.
