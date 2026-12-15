import { describe, it } from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const ROOT = path.resolve(__dirname, '..');
const PUB = path.join(ROOT, 'public');

function readPub(name) {
  return fs.readFileSync(path.join(PUB, name), 'utf8');
}

describe('Phase 1 P0 UI/UX Production Fixes', () => {
  it('elimina promesas no sustentadas y diferencia tokens en Facebook Conectar página', () => {
    const html = readPub('index.html');
    const fbJs = readPub('facebook_ui.js');
    const appJs = readPub('app.js');

    // No unsupported promises in Facebook Connect wizard / Reels notice
    assert.doesNotMatch(html, /Conectar Página de Facebook en 1 Clic/i);
    assert.doesNotMatch(html, /Nunca Expira/i);
    assert.doesNotMatch(html, /Sin riesgo de bot/i);
    assert.doesNotMatch(html, /Token Permanente en 1 Clic/i);

    // Distinct flows & token reveal controls
    assert.match(html, /Conectar para Reels/);
    assert.match(appJs, /Configurar Live/);
    assert.match(html, /data-toggle-pw="fbShortTokenInput"[^>]*aria-label="Mostrar token temporal"/);
    assert.match(html, /data-toggle-pw="accFbAccessToken"[^>]*aria-label="Mostrar token de página"/);

    // Reels blocks "Solo Facebook Live" and separates Draft vs Schedule vs Auto-publish
    assert.match(fbJs, /Esta página solo está conectada para Live/);
    assert.match(fbJs, /Conectar página para Reels/);
    assert.match(html, /id="fbSaveDraftBtn"[^>]*>Guardar borrador</);
    assert.match(html, /id="fbCampEnabled"[\s\S]{0,120}Activar programación/);
    assert.match(html, /id="fbCampAutoPublish"[\s\S]{0,120}Publicar automáticamente/);
    assert.match(html, /id="fbScheduleSummary"/);
    assert.match(fbJs, /pulsa "Crear campaña" o "Guardar borrador"/);
  });

  it('unifica terminología TikTok, estados por función en Inicio y elimina 0/0 o undefined/undefined', () => {
    const hubJs = readPub('hub_ui.js');
    const growthJs = readPub('growth_ui.js');
    const html = readPub('index.html');

    // No contradictory generic status or "ciclo seco" / "Piloto Automático 0→1K"
    assert.doesNotMatch(hubJs, /Un ciclo seco/);
    assert.doesNotMatch(hubJs, /Piloto Automático 0→1K/);
    assert.match(hubJs, /Simular sin publicar/);
    assert.match(hubJs, /Preparación de cuentas \(Warmup\)/);
    assert.match(hubJs, /Campaña de contenido con meta de seguidores/);
    assert.match(hubJs, /Pausa programada/);
    assert.match(hubJs, /Configurar directo/);
    assert.match(hubJs, /Reels: falta conectar página/);
    assert.match(hubJs, /Live: falta clave/);
    assert.match(hubJs, /Shorts: en pausa/);
    assert.match(hubJs, /Meta no configurada/);
    assert.match(growthJs, /Meta no configurada/);
    assert.match(growthJs, /Simular sin publicar/);
    assert.match(growthJs, /Pausa programada 48h/);
    assert.match(html, /Preparación de cuentas \(Warmup\)/);
  });

  it('corrige monitor vacío compartido de Pista 3D, Dance Party (7 escenas, radiogroup, sin 0x0) y scroll-margin', () => {
    const html = readPub('index.html');
    const appJs = readPub('app.js');
    const hubJs = readPub('hub_ui.js');
    const css = readPub('style.css');

    // Consistent 7 scenes count (no 4 Modos mismatch)
    assert.doesNotMatch(hubJs, /4 Modos 3D/);
    assert.match(hubJs, /7 escenas interactivas/);
    assert.match(html, /7 escenas interactivas/);

    // Radiogroup semantics + Ver vista previa adjacent + no 1x1 dummy svg img
    assert.match(html, /id="dpModeGrid"[^>]*role="radiogroup"/);
    const radioTiles = html.match(/class="war3d-mode-tile[^"]*"[^>]*role="radio"[^>]*aria-checked="/g) || [];
    assert.equal(radioTiles.length, 7, 'Debe haber exactamente 7 escenas con role="radio" y aria-checked');
    assert.match(html, /id="dpPreview3dBtn"[^>]*>Ver vista previa</);
    assert.match(html, /id="dpPreview3dImg"\s+hidden/);
    assert.doesNotMatch(html, /id="dpPreview3dImg"[^>]*data:image\/svg\+xml/);

    // Dynamic empty monitor messages for restream vs dance_party
    assert.match(appJs, /Elige una escena y abre la vista previa\./);
    assert.match(appJs, /Pega el enlace de origen\./);

    // Scroll reset & scroll-margin-top for fixed header clearance
    assert.match(hubJs, /function resetViewportScroll/);
    assert.match(css, /scroll-margin-top:\s*96px/);
  });

  it('corrige atajo OAuth de YouTube a Canales de YouTube y Biblioteca vacía sin output/', () => {
    const appJs = readPub('app.js');
    const ksJs = readPub('kids_shorts_ui.js');
    const html = readPub('index.html');

    assert.doesNotMatch(appJs, /Abrir Kids Shorts OAuth2/);
    assert.match(appJs, /data-open-platform="youtube" data-open-tab="kids-shorts" data-ks-subview="channels">Conectar canal para Shorts</);
    assert.match(html, /id="ksChannelsHeading" tabindex="-1"/);
    assert.doesNotMatch(ksJs, /renderizados en output\//);
    assert.match(ksJs, /Crear primer Short/);
    assert.match(ksJs, /focusHeader/);
  });

  it('preserva los 7 IDs DOM de Roblox Live Capture y overlay.html libre de anime.js', () => {
    const html = readPub('index.html');
    const overlay = readPub('overlay.html');
    for (const id of [
      'rbxMusicStyleSelect',
      'rbxApplyStyleBtn',
      'rbxRobloxSoundIdInput',
      'rbxRobloxSoundVolInput',
      'rbxPlayRobloxSoundBtn',
      'rbxStopRobloxSoundBtn',
      'rbxRobloxSoundStatus'
    ]) {
      assert.match(html, new RegExp(`id="${id}"`), `Falta ID DOM de Roblox: ${id}`);
    }
    assert.doesNotMatch(overlay, /anime(\.min)?\.js/i);
  });

  it('cubre correcciones P1 de navegación por tareas, Roblox, Clips/24-7, Alertas/OBS, Voz, Warmup, YouTube y Facebook', () => {
    const html = readPub('index.html');
    const hubJs = readPub('hub_ui.js');
    const appJs = readPub('app.js');
    const rbxJs = readPub('roblox_ui.js');
    const proJs = readPub('pro_ui.js');
    const wuJs = readPub('warmup_ui.js');
    const ksJs = readPub('kids_shorts_ui.js');
    const fbJs = readPub('facebook_ui.js');
    const css = readPub('style.css');

    // Navigation by tasks & consistent Volver al estudio
    assert.match(html, /id="pcbBackToStudioBtn"/);
    assert.match(hubJs, /Volver al estudio \$\{cfg\.name\}/);
    assert.match(html, /<div class="nav-group-label">Contenido<\/div>/);
    assert.match(html, /<div class="nav-group-label">Directos<\/div>/);
    assert.match(html, /<div class="nav-group-label">Resultados<\/div>/);
    assert.match(html, /Almacenamiento/);

    // Roblox P1
    assert.match(rbxJs, /Captura no detectada/);
    assert.match(html, /id="rbxStopLiveHint"[^>]*>No hay una emisión activa</);
    assert.match(html, /id="rbxWebNextBtn"[^>]*>Siguiente pista</);
    assert.match(html, /data-rbx-stage="next">Siguiente escenario</);
    assert.match(html, /Descargar capturadora para Windows/);

    // Clips / C-Drama / 24-7 / Discover
    assert.match(html, /Convertir videos largos en clips/);
    assert.match(html, /Crear clips de este video/);
    assert.match(html, /Recortar video vertical/);
    assert.match(html, /id="growthRenderClipBtn"[^>]*>Exportar clip</);
    assert.match(html, /id="saveMonitorPausedBtn"[\s\S]{0,240}Guardar regla en pausa/);
    assert.match(html, /id="saveMonitorBtn"[\s\S]{0,240}Activar regla/);
    assert.match(html, /id="monRuleSummary"/);
    assert.match(html, /id="discoverLookupBtn"[^>]*>Buscar por canal</);

    // GIFs, Co-Host, Voz IA, Warmup, Alertas/OBS, Horarios/VPN
    assert.match(html, /id="alRulesSubtabs"/);
    assert.match(html, /Biblioteca de GIFs/);
    assert.match(html, /Reglas del chat/);
    assert.match(appJs, /Seleccionar GIF/);
    assert.match(html, /Crear audio con IA/);
    assert.match(html, /Voz interactiva para directos/);
    assert.match(html, /id="ttsPreviewLocalBtn"[\s\S]{0,240}Reproducir prueba/);
    assert.match(html, /id="ttsSpeakNowBtn"[\s\S]{0,240}Hablar en el directo/);
    assert.match(proJs, /syncTtsLiveAvailability/);
    assert.match(html, /Autorización requerida:/);
    assert.match(html, /id="warmupSaveHoursBtn"[^>]*>Guardar ajustes generales</);
    assert.match(wuJs, /Guardar ajustes de esta cuenta/);
    assert.match(wuJs, /Simular sesión/);
    assert.match(html, /id="alTestAllBtn"[^>]*>Probar alerta predeterminada</);
    assert.match(html, /id="alRunCustomTestBtn"[^>]*>Simular este mensaje</);
    assert.match(html, /id="alCopyOverlayUrlBtn"[^>]*>Copiar enlace para OBS</);
    assert.match(html, /id="alOpenOverlayLink"[^>]*>Abrir vista previa del overlay</);
    assert.match(appJs, /Copia manual requerida/);
    assert.match(html, /for="alOverlayUrlInput"/);
    assert.match(html, /id="anModeTabs"/);
    assert.match(html, /Programar directos/);
    assert.match(html, /Ver resultados/);
    assert.match(html, /id="schedTimezoneHint"/);
    assert.match(html, /Comprobar horarios ahora/);
    assert.match(html, /VPN \(Solo TikTok\)/);

    // YouTube Shorts & Facebook P1
    assert.match(html, /id="ksKpiNext"[^>]*>Sin envío programado</);
    assert.match(ksJs, /Sin envío programado/);
    assert.match(html, /data-ks-view="remotion">Crear con IA</);
    assert.match(html, /id="ksProduceOnlyBtn"[\s\S]{0,240}Producir Short/);
    assert.match(html, /id="ksProduceNowBtn"[\s\S]{0,240}Publicar Short/);
    assert.match(html, /id="ksDiscardSettingsBtn"[\s\S]{0,240}Descartar cambios/);
    assert.match(ksJs, /Quitar hora/);
    assert.doesNotMatch(html, /Protección Anti-Bot/);
    assert.doesNotMatch(html, /Jitter humano diario/);
    assert.match(fbJs, /Crear o elegir un clip/);

    // Accessibility & mobile touch targets
    assert.match(css, /min-height:\s*44px/);
  });
});
