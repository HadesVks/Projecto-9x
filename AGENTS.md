# Projecto-9x

## Arquitectura y operación

- `Cargo.toml` define el workspace Rust. `crates/p9x-server/src/main.rs` configura el router Axum, SSE y los estáticos de `public/`.
- Las rutas de dominio están en `crates/p9x-server/src/routes_core.rs`, `crates/p9x-server/src/routes_content.rs` y `crates/p9x-server/src/routes_interactive.rs`.
- Mantén acíclicas las dependencias entre crates. Define los contratos en el crate consumidor y conecta sus implementaciones en `crates/p9x-server/src/state.rs`.
- Conserva las claves existentes y los campos desconocidos al cambiar modelos persistidos. Usa las escrituras atómicas de `p9x-core`.
- `public/app.js` coordina la sesión y los módulos web. `public/overlay.html` contiene el cliente OBS.
- `crates/p9x-dance/src/worker.rs` implementa los estilos. `tests/` contiene las pruebas Node del código legado.

## Servicio y Git

- `p9x-app` es el servicio systemd. Sirve `public/` desde el árbol activo. Guarda un respaldo y obtén confirmación explícita antes de reiniciar producción o rotar la VPN. Conserva la compatibilidad con las operaciones y flags permitidos por `p9x-vpnd`.
- Mantén `hades:hades` en los archivos modificados. El corte de Warmup dejó el PID 241027 y el respaldo local en `target/p9x-pre-warmup-20261212T114906/`.
- Revisa el índice y la procedencia de los cambios antes de preparar commits. El árbol contiene trabajo anterior, archivos nuevos y artefactos de compilación en `target/`.

## Verificación

Ejecuta las comprobaciones como `hades` en una copia aislada. Para compilar fuera del checkout, usa un directorio propio bajo `/var/tmp`. Usa las dependencias de `package-lock.json` para Node. Incluye los assets de `dance_party/assets/sfx/` para la suite Node. Mantén las pruebas que cargan datos reales fuera de la ejecución aislada.

```bash
export RUSTUP_HOME=/usr/local/rustup
export PATH="/usr/local/cargo/bin:$PATH"

cargo check --locked --workspace -j 2
cargo clippy --locked --workspace -j 2 -- -D warnings
cargo test --locked --workspace -j 2 -- --skip test_load_real_ --skip test_router_builds_against_real_repo
node --test tests/*.test.js
```

Los filtros excluyen siete pruebas `test_load_real_*` y una que construye el router con el repositorio de producción. Usa fixtures aislados para comprobar los contratos sin datos ni sesiones reales.

## Contratos de producción

- OBS admite `/overlay`, `/overlay/{stream_id}` y `/overlay.html`. Verifica el cuerpo HTML, `Cache-Control: no-cache, must-revalidate`, el modo `?embed=1` y la recepción de `overlay_init` desde `GET /api/overlay/events`.
- `public/vtuber_ui.js` carga los perfiles después del arranque autenticado del panel. Sin sesión, la UI solicita el PIN.
- Dance Party admite `faction_war`, `arena_royale`, `king_duel`, `spinner_clash`, `club_plaza`, `goku_live` y `vtuber_flow`. Comprueba la selección y el render de cada estilo.
- Growth carga las sugerencias en el formulario y persiste el cooldown. Comprueba el DOM y una lectura posterior del estado.

- Lives responde `202 Accepted` a `POST /api/streams`. El estado pasa de `starting` a `running` cuando ffmpeg informa un frame de salida positivo. Comprueba el evento SSE `stream_status` y el estado posterior.
- El importador Netscape de `public/cookie_parser.js` reconoce el prefijo `#HttpOnly_` y conserva el atributo `httpOnly`.
- La publicación manual de clips de Growth y YouTube tiene handlers propios. Verifica el resultado de la publicación además de la respuesta HTTP.

## Warmup

- `crates/p9x-interactive/src/warmup.rs` hereda `autopilot.useVpn` solo si es booleano. El selector explícito de la cuenta tiene prioridad. La ruta efectiva debe coincidir con la seleccionada o la ejecución falla sin fallback.
- `crates/p9x-stealth/src/cdp.rs` usa perfiles persistentes de Chromium por ruta canónica de sesión. Cada directorio tiene permisos `0700` y un lock exclusivo impide el uso simultáneo.
- `public/warmup_ui.js` muestra acciones encontradas, intentadas y confirmadas. Las confirmaciones se basan en efectos observables en el DOM. La UI muestra la ruta solicitada y la efectiva de la última ejecución.

## Contratos de la rama de desarrollo

- C-Drama devuelve `202` al iniciar la ingesta. Consulta el progreso y el resultado en `GET /api/growth/cdrama/series`. La vista previa produce un MP4 sin marcar la parte como publicada.
- Growth encola el render y el ciclo manual con `202`. Consulta `growth_clip_job` y el estado de la campaña. Un ciclo seco produce un clip sin publicar. La comprobación de sesión y la auditoría necesitan una respuesta verificable de TikTok Studio.
- Kids Shorts usa el motor externo de tendencias para actualizar el catálogo y descargar personajes. La UI consume el catálogo persistido y el estado de instalación.
- Alertas manuales requiere abrir un WebSocket de TikTok LIVE. Las metas LIVE requieren un directo TikTok activo, una sesión válida y confirmación del servicio remoto.
- El tick manual usa el mismo planificador que el tick periódico. El reinicio de tráfico VPN establece una nueva referencia de los contadores del túnel sin reiniciar el servicio.
- Conserva los controles de la UI y presenta el mensaje de la API ante dependencias ausentes, errores de servicios externos o conflictos. Las pruebas aisladas usan archivos y sockets de fixtures.
