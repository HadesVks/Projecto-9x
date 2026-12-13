# Projecto-9x

## Arquitectura y operación

- `Cargo.toml` define el workspace Rust. `crates/p9x-server/src/main.rs` configura el router Axum, SSE y los estáticos de `public/`.
- Las rutas de dominio están en `crates/p9x-server/src/routes_core.rs`, `crates/p9x-server/src/routes_content.rs` y `crates/p9x-server/src/routes_interactive.rs`.
- `public/app.js` coordina la sesión y los módulos web. `public/overlay.html` contiene el cliente OBS.
- `crates/p9x-dance/src/worker.rs` implementa los estilos. `tests/` contiene las pruebas Node del código legado.
- Consulta `AGENT.md` para los detalles operativos. Para ejecutar las pruebas, usa los límites y el aislamiento descritos aquí.

## Servicio y Git

- `p9x-app` es el servicio systemd. Sirve `public/` desde el árbol activo. Guarda un respaldo y obtén confirmación explícita antes de reiniciarlo.
- Mantén `hades:hades` en los archivos modificados. El respaldo del último corte está identificado por la etiqueta local `p9x-pre-fase2b-20261212T004923`.
- Revisa el índice y la procedencia de los cambios antes de preparar commits. El árbol contiene trabajo anterior, archivos nuevos y artefactos de compilación en `target/`.
- Distingue el árbol de trabajo, el historial de Git y el binario desplegado. El alias OBS y la aserción de siete estilos están incorporados al árbol de trabajo. La migración completa todavía contiene archivos fuera del commit de consolidación.

## Verificación

Ejecuta las comprobaciones como `hades` en una copia aislada. Incluye los assets de `dance_party/assets/sfx/` para la suite Node. Mantén las pruebas que cargan datos reales fuera de la ejecución aislada.

```bash
export RUSTUP_HOME=/usr/local/rustup
export PATH="/usr/local/cargo/bin:$PATH"

cargo check --locked --workspace -j 2
cargo clippy --locked --workspace -j 2 -- -D warnings
cargo test --locked --workspace -j 2 -- --skip test_load_real_ --skip test_router_builds_against_real_repo
node --test tests/*.test.js
```

La copia candidata de release pasó 92 pruebas Rust con ocho excluidas. La suite Node pasó 45 de 45 en el árbol de trabajo con la aserción de siete estilos aplicada.

## Contratos de producción

- OBS admite `/overlay`, `/overlay/{stream_id}` y `/overlay.html`. Verifica el cuerpo HTML, `Cache-Control: no-cache, must-revalidate`, el modo `?embed=1` y la recepción de `overlay_init` desde `GET /api/overlay/events`.
- `public/vtuber_ui.js` carga los perfiles después del arranque autenticado del panel. Sin sesión, la UI solicita el PIN.
- Dance Party admite `faction_war`, `arena_royale`, `king_duel`, `spinner_clash`, `club_plaza`, `goku_live` y `vtuber_flow`. Comprueba la selección y el render de cada estilo. La lista secundaria en `crates/p9x-stream/src/engine.rs` todavía conserva identificadores antiguos en este árbol.
- Growth carga las sugerencias en el formulario y persiste el cooldown. Comprueba el DOM y una lectura posterior del estado.

## Rutas pendientes con HTTP 501

Mantén visibles y operables sus controles. La UI muestra «Función pendiente de migración» y el detalle del servidor.

| Método y ruta | Operación |
| --- | --- |
| `POST /api/growth/cdrama/series` | Ingesta de series |
| `POST /api/growth/cdrama/series/{id}/preview` | Vista previa de C-Drama |
| `POST /api/growth/targets/{id}/verify` | Verificar perfil |
| `POST /api/growth/targets/sync-all-followers` | Sincronizar seguidores de todas las campañas |
| `POST /api/growth/targets/{id}/sync-followers` | Sincronizar seguidores de una campaña |
| `POST /api/growth/targets/{id}/autopilot/run-now` | Ejecutar autopilot de inmediato |
| `POST /api/growth/targets/{id}/check-upload-session` | Comprobar sesión de publicación |
| `POST /api/growth/targets/{id}/audit-fyp` | Auditar FYP |
| `POST /api/growth/funnel/apply-live` | Aplicar funnel a directos activos |
| `POST /api/growth/clips/render` | Encolar render de clips |
| `POST /api/growth/clips/{id}/upload` | Publicar clip de Growth |
| `POST /api/youtube/clips/{id}/upload` | Publicar clip en YouTube |
| `GET /api/kids-shorts/trending-characters` | Listar personajes en tendencia |
| `POST /api/kids-shorts/trending-characters/sync` | Sincronizar personajes |
| `POST /api/kids-shorts/characters/download` | Descargar personajes |
| `POST /api/alerts/connect` | Conectar chat manualmente |
| `POST /api/streams/{id}/live-goal` | Actualizar meta nativa de TikTok LIVE |
| `POST /api/vpn/reset-traffic` | Reiniciar contadores VPN |
| `POST /api/schedules/tick` | Ejecutar planificador manualmente |
