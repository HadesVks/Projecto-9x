const assert = require('node:assert/strict');
const { writeFile } = require('node:fs/promises');
const { chromium } = require(process.env.P9X_PLAYWRIGHT || 'playwright');

const base = process.env.P9X_URL || 'http://127.0.0.1:9091';
const workspaceTabs = {
  tiktok: ['platform-home', 'streams', 'war3d', 'roblox', 'monitors', 'discover', 'growth-autopilot', 'growth-series', 'growth-clips', 'alerts-core', 'alerts-rules', 'alerts-tts', 'accounts', 'analytics', 'vpn', 'warmup'],
  youtube: ['platform-home', 'streams', 'kids-shorts', 'roblox', 'monitors', 'discover', 'growth-clips', 'accounts', 'analytics'],
  facebook: ['platform-home', 'streams', 'facebook-reels', 'growth-clips', 'monitors', 'accounts', 'analytics'],
  system: ['accounts', 'streams', 'warmup', 'analytics', 'vpn'],
  voice: ['voice-studio']
};

async function checkFit(page, label) {
  const [overflow, offenders] = await page.evaluate(() => {
    const excess = Math.max(document.documentElement.scrollWidth, document.body.scrollWidth) - innerWidth;
    const names = excess > 1 ? Array.from(document.querySelectorAll('body *'))
      .filter(node => node.getBoundingClientRect().right > innerWidth + 1)
      .sort((a, b) => b.getBoundingClientRect().right - a.getBoundingClientRect().right)
      .slice(0, 8).map(node => {
        const rect = node.getBoundingClientRect();
        const nav = node.closest('nav');
        return [node.id || String(node.className) || node.tagName, Math.round(rect.x), Math.round(rect.right), nav?.id, getComputedStyle(node).visibility].join(':');
      }) : [];
    return [excess, names];
  });
  assert(overflow <= 1, `${label}: desbordamiento horizontal de ${overflow}px (${offenders.join(', ')})`);
}

async function run() {
  const browser = await chromium.launch({
    executablePath: process.env.P9X_CHROMIUM,
    ...(process.getuid?.() === 0 ? { args: ['--no-sandbox'] } : {})
  });
  try {
    for (const [width, height] of [[1440, 900], [390, 844]]) {
      const page = await browser.newPage({ viewport: { width, height }, reducedMotion: 'reduce', isMobile: width === 390, hasTouch: width === 390 });
      page.setDefaultTimeout(6000);
      const errors = [];
      let profileReads = 0;
      page.on('request', request => {
        if (new URL(request.url()).pathname === '/api/vtuber/profiles') profileReads++;
      });
      page.on('pageerror', error => errors.push(error.message));
      page.on('response', response => {
        if (response.url().startsWith(base + '/') && response.status() >= 400) {
          errors.push(`${response.status()} ${new URL(response.url()).pathname}`);
        }
      });
      const home = await page.goto(base, { waitUntil: 'domcontentloaded' });
      assert.match(home.headers()['cache-control'], /no-cache/);
      const auth = await page.request.get(base + '/api/auth/status');
      if ((await auth.json()).pinEnabled) {
        assert(process.env.P9X_PANEL_PIN, 'P9X_PANEL_PIN requerido por la instancia');
        await page.locator('#pinLockModal').waitFor({ state: 'visible' });
        assert.equal(profileReads, 0, 'VTuber antes de desbloquear el panel');
        await checkFit(page, 'Desbloqueo por PIN');
        await page.locator('#pinUnlockInput').fill(process.env.P9X_PANEL_PIN);
        await page.locator('#pinUnlockBtn').click();
        await page.locator('#pinLockModal').waitFor({ state: 'hidden' });
      }
      await page.waitForFunction(() => document.documentElement.dataset.backend === 'rust');
      await checkFit(page, 'Inicio');
      if (width === 1440 && process.env.P9X_SCREENSHOTS) {
        const inventory = await page.evaluate(() => {
          const describe = element => ({
            type: element.localName,
            id: element.id || null,
            label: element.getAttribute('aria-label') || element.labels?.[0]?.textContent?.trim() ||
              (['button', 'summary'].includes(element.localName) ? element.textContent.trim() : null)
          });
          const controls = 'button, summary, input:not([type="hidden"]), select, textarea';
          return Array.from(document.querySelectorAll('.tab-panel, [role="dialog"]'), region => ({
            id: region.id,
            forms: Array.from(region.querySelectorAll('form'), form => form.id || null),
            controls: Array.from(region.querySelectorAll(controls), describe)
          }));
        });
        await writeFile(`${process.env.P9X_SCREENSHOTS}/inventario-panel.json`, JSON.stringify(inventory, null, 2) + '\n');
      }
      await page.locator('#pinBtn').click();
      await page.locator('#pinConfigModal').waitFor({ state: 'visible' });
      await checkFit(page, 'Configuración de PIN');
      await page.locator('#pinCloseModalBtn').click();
      await page.locator('#pinConfigModal').waitFor({ state: 'hidden' });
      let views = 0;
      for (const [platform, tabs] of Object.entries(workspaceTabs)) {
        for (const tab of tabs) {
          const label = `${platform}/${tab}`;
          await page.evaluate(([p, t]) => window.Projecto9xHub.openPlatform(p, t), [platform, tab]);
          await checkFit(page, label);
          assert.equal(await page.locator('.tab-panel.active').count(), 1, label);
          if (tab !== 'platform-home') {
            assert(await page.locator('#toolGuideBanner h1').isVisible(), label);
            assert((await page.locator('#toolGuideBanner p').textContent()).trim().length > 24, label);
            const intro = await page.locator('#toolGuideBanner').boundingBox();
            const panel = await page.locator('.tab-panel.active').boundingBox();
            if (panel?.height > 0) assert(intro.y + intro.height <= panel.y + 1, label + ': guía y contenido superpuestos');
          }
          views++;
        }
      }
      await page.evaluate(() => window.Projecto9xHub.openPlatform('youtube', 'kids-shorts'));
      for (const tab of await page.locator('[data-ks-view]').all()) {
        const key = await tab.getAttribute('data-ks-view');
        await tab.click();
        assert.equal(await tab.getAttribute('aria-current'), 'true', key);
        await checkFit(page, 'Kids Shorts / ' + key);
      }
      await page.evaluate(() => window.Projecto9xHub.openPlatform('tiktok', 'war3d'));
      const styles = await page.locator('#dpStyleSelect option').evaluateAll(options => options.map(option => option.value));
      assert.deepEqual(styles.sort(), ['arena_royale', 'club_plaza', 'faction_war', 'goku_live', 'king_duel', 'spinner_clash', 'vtuber_flow']);
      for (const style of styles) {
        await page.locator(`[data-war-style="${style}"]`).click();
        assert.equal(await page.locator('#dpStyleSelect').inputValue(), style);
        await checkFit(page, 'Dance Party / ' + style);
      }
      await page.evaluate(() => window.Projecto9xHub.openPlatform('system', 'warmup'));
      await page.locator('#warmupStatusFeedback').evaluate(node => {
        node.textContent = 'No se pudo actualizar el estado. ' + 'dependencia-no-disponible-'.repeat(14);
      });
      await checkFit(page, 'Warmup / fallo largo');
      if (process.env.P9X_SCREENSHOTS) {
        await page.evaluate(() => window.Projecto9xHub.openPlatform('tiktok', 'streams'));
        await page.evaluate(() => window.scrollTo(0, 0));
        await page.screenshot({ path: `${process.env.P9X_SCREENSHOTS}/panel-${width}.png`, animations: 'disabled' });
      }
      for (const path of ['/overlay?embed=1', '/overlay.html']) {
        const response = await page.goto(base + path, { waitUntil: 'domcontentloaded' });
        assert.equal(response.status(), 200);
        assert.match(response.headers()['cache-control'], /no-cache/);
        await page.waitForFunction(() => document.querySelector('#statusBadge')?.textContent.includes('Overlay listo'));
        await checkFit(page, path);
      }
      assert.deepEqual(errors, [], `${width} × ${height}`);
      console.log(`${width} × ${height}: ${views} rutas, 6 vistas Shorts, 7 estilos y 2 rutas OBS`);
      await page.close();
    }
  } finally {
    await browser.close();
  }
}

run().catch(error => {
  console.error(error.message);
  process.exitCode = 1;
});
