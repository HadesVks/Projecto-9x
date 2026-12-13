# TikTok Cookies para Projecto 9x (v3.0 — Rust)

Para habilitar la creación automática de salas en TikTok LIVE, la firma SEI, el warmup orgánico y la subida automatizada mediante el motor nativo de Rust (`projecto-9x`), guarda las cookies exportadas desde tu navegador (por ejemplo, con la extensión **Cookie-Editor** en formato JSON, o también en formato Netscape / Header).

## Ubicación de Cookies

- **Multi-cuenta (recomendado):** Registra o importa las cookies directamente desde el dashboard web (`Cuentas de Emisión`), lo que las almacena aisladas por cuenta en:
  `tiktok/accounts/<account_id>/cookies.json`
- **Archivo global / legado:** `tiktok/cookies/tiktok_cookies.json` (soportado por `p9x-core::AppPaths` y los subcomandos CLI).

## Cookies Esenciales

El motor (`p9x-core`, `p9x-tiktok` y `p9x-stealth`) requiere al menos:
- `sessionid`
- `ttwid`
- `sid_guard`
- `sid_tt`

## Verificación por CLI (`projecto-9x`)

```bash
# Verificar sesión de TikTok Live (creación de sala / perfil)
./target/release/projecto-9x tiktok --cookies tiktok/accounts/<id>/cookies.json --info

# Verificar sesión de TikTok Studio para subida de videos vía CDP
./target/release/projecto-9x upload-tiktok --cookies tiktok/accounts/<id>/cookies.json --handle <usuario> --check
```

> **Nota de seguridad:** Nunca subas archivos `cookies.json` ni `tiktok_cookies.json` a Git. En producción bajo HADES, asegúrate de que los archivos pertenezcan a `hades:hades`.
