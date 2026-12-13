# Design System Master File

> **LOGIC:** When building a specific page, first check `design-system/pages/[page-name].md`.
> If that file exists, its rules **override** this Master file.
> If not, strictly follow the rules below.

---

**Project:** Projecto 9x
**Generated:** 2026-11-16 21:19:48
**Category:** Smart Home/IoT Dashboard
**Token files:** `tokens.json` (W3C Design Tokens Community Group JSON).
**CSS variables:** `tokens.css` (`:root` custom properties).
Token files are master-level only; `--page` overrides do not emit tokens.
**Design Dials:** Variance 4/10 (Balanced / Modern) | Density 8/10 (Dense / Dashboard)

---

## Global Rules

### Color Palette

| Role | Hex | CSS Variable |
|------|-----|--------------|
| Primary | `#1E293B` | `--color-primary` |
| On Primary | `#FFFFFF` | `--color-on-primary` |
| Secondary | `#334155` | `--color-secondary` |
| On Secondary | `#FFFFFF` | `--color-on-secondary` |
| Accent/CTA | `#22C55E` | `--color-accent` |
| On Accent/CTA | `#0F172A` | `--color-on-accent` |
| Background | `#090D16` | `--bg-app` |
| Foreground | `#F8FAFC` | `--text-primary` |
| Card | `#111827` | `--bg-surface` |
| Card Foreground | `#F8FAFC` | `--text-primary` |
| Muted | `#172033` | `--bg-elevated` |
| Muted Foreground | `#94A3B8` | `--text-muted` |
| Secondary Accent | `#38BDF8` | `--accent-cyan` |
| Border | `#475569` | `--color-border` |
| Destructive | `#EF4444` | `--color-destructive` |
| On Destructive | `#000000` | `--color-on-destructive` |
| Ring | `#FFFFFF` | `--color-ring` |

**Color Notes:** Dark tech + status green

### Typography

- **Heading & Body Font:** IBM Plex Sans
- **Monospace / Telemetry Font:** JetBrains Mono
- **Mood:** dashboard, data, analytics, broadcast operations, precise
- **Google Fonts:** [IBM Plex Sans + JetBrains Mono](https://fonts.googleapis.com/css2?family=IBM+Plex+Sans:wght@400;500;600;700&family=JetBrains+Mono:wght@400;500;600&display=swap)

**CSS Import:**
```css
@import url('https://fonts.googleapis.com/css2?family=Fira+Code:wght@400;500;600;700&family=Fira+Sans:wght@300;400;500;600;700&display=swap');
```

### Spacing Variables

*Density: 8/10 — Dense / Dashboard*

| Token | Value | Usage |
|-------|-------|-------|
| `--space-xs` | `2px` / `0.125rem` | Tight gaps |
| `--space-sm` | `4px` / `0.25rem` | Icon gaps, inline spacing |
| `--space-md` | `8px` / `0.5rem` | Standard padding |
| `--space-lg` | `12px` / `0.75rem` | Section padding |
| `--space-xl` | `16px` / `1rem` | Large gaps |
| `--space-2xl` | `24px` / `1.5rem` | Section margins |
| `--space-3xl` | `32px` / `2rem` | Hero padding |

### Shadow Depths

| Level | Value | Usage |
|-------|-------|-------|
| `--shadow-sm` | `0 1px 2px rgba(0,0,0,0.05)` | Subtle lift |
| `--shadow-md` | `0 4px 6px rgba(0,0,0,0.1)` | Cards, buttons |
| `--shadow-lg` | `0 10px 15px rgba(0,0,0,0.1)` | Modals, dropdowns |
| `--shadow-xl` | `0 20px 25px rgba(0,0,0,0.15)` | Hero images, featured cards |

---

## Component Specs

### Buttons

```css
/* Primary Button */
.btn-primary {
  background: #22C55E;
  color: #0F172A;
  padding: 12px 24px;
  border-radius: 8px;
  font-weight: 600;
  transition: all 200ms ease;
  cursor: pointer;
}

.btn-primary:hover {
  opacity: 0.9;
  transform: translateY(-1px);
}

/* Secondary Button */
.btn-secondary {
  background: transparent;
  color: #F8FAFC;
  border: 2px solid #1E293B;
  padding: 12px 24px;
  border-radius: 8px;
  font-weight: 600;
  transition: all 200ms ease;
  cursor: pointer;
}
```

### Cards

```css
.card {
  background: #0F172A;
  border-radius: 12px;
  padding: 24px;
  box-shadow: var(--shadow-md);
  transition: all 200ms ease;
  cursor: pointer;
}

.card:hover {
  box-shadow: var(--shadow-lg);
  transform: translateY(-2px);
}
```

### Inputs

```css
.input {
  padding: 12px 16px;
  border: 1px solid #E2E8F0;
  border-radius: 8px;
  font-size: 16px;
  transition: border-color 200ms ease;
}

.input:focus {
  border-color: #1E293B;
  outline: none;
  box-shadow: 0 0 0 3px #1E293B20;
}
```

### Modals

```css
.modal-overlay {
  background: rgba(0, 0, 0, 0.5);
  backdrop-filter: blur(4px);
}

.modal {
  background: white;
  border-radius: 16px;
  padding: 32px;
  box-shadow: var(--shadow-xl);
  max-width: 500px;
  width: 90%;
}
```

---

## Style Guidelines

**Style:** Glassmorphism

**Keywords:** Frosted glass, transparent, blurred background, layered, vibrant background, light source, depth, multi-layer

**Best For:** Modern SaaS, financial dashboards, high-end corporate, lifestyle apps, modal overlays, navigation

**Key Effects:** Backdrop blur (10-20px), subtle border (1px solid rgba white 0.2), light reflection, Z-depth

### Page Pattern

**Pattern Name:** Real-Time / Operations Landing

- **Conversion Strategy:** Offer a demo or sandbox and show trust signals. Label telemetry as live only when backed by a current source, with update time and stale state. Provide pause/hide or update-frequency controls for tickers and previews, stop offscreen/hidden work, support keyboard controls, and render a static final snapshot under reduced motion.
- **CTA Placement:** Primary CTA in nav + After metrics
- **Section Order:** Hero (product + live preview or status) > Key metrics/indicators > How it works > CTA (Start trial / Contact)

---

## Anti-Patterns (Do NOT Use)

- ❌ Slow updates
- ❌ No automation

### Additional Forbidden Patterns

- ❌ **Emojis as icons** — Use SVG icons (Heroicons, Lucide, Simple Icons)
- ❌ **Missing cursor:pointer** — All clickable elements must have cursor:pointer
- ❌ **Layout-shifting hovers** — Avoid scale transforms that shift layout
- ❌ **Low contrast text** — Maintain 4.5:1 minimum contrast ratio
- ❌ **Instant state changes** — Always use transitions (150-300ms)
- ❌ **Invisible focus states** — Focus states must be visible for a11y

---

## Pre-Delivery Checklist

Before delivering any UI code, verify:

- [ ] No emojis used as icons (use SVG instead)
- [ ] All icons from consistent icon set (Heroicons/Lucide)
- [ ] `cursor-pointer` on all clickable elements
- [ ] Hover states with smooth transitions (150-300ms)
- [ ] Light mode: text contrast 4.5:1 minimum
- [ ] Focus states visible for keyboard navigation
- [ ] `prefers-reduced-motion` respected
- [ ] Responsive: 375px, 768px, 1024px, 1440px
- [ ] No content hidden behind fixed navbars
- [ ] No horizontal scroll on mobile

## Panel operativo

`public/studio.css` define los tokens operativos del panel. Las superficies usan índigo pizarra. El acento lavanda indica acción principal, selección y foco. IBM Plex Sans se usa para lectura y JetBrains Mono para telemetría.

- Inicio organiza las entradas de TikTok, YouTube y Facebook. La navegación lateral agrupa Directos, Growth y producción, Alertas y Overlay, y Cuentas y sistema.
- La navegación móvil usa el mismo conjunto de controles en un menú lateral. Los formularios ajustan sus filas al ancho disponible y mantienen objetivos táctiles de 44 px.
- Los estados de carga, error y ausencia de datos aparecen junto a la operación. Warmup presenta la ruta solicitada, la verificada y los contadores en una lista de definición.
- El documento OBS se sirve con su propia hoja de estilos.

## Vistas y contratos de presentación

| Área | Vistas y controles | Resultado que explica la interfaz |
| --- | --- | --- |
| Inicio y resúmenes | TikTok, YouTube, Facebook, voz y sistema | Entrada a las operaciones y estado disponible por plataforma |
| Emisión | Directos, siete estilos de Dance Party, captura Roblox, monitores y descubrimiento | Vista previa, señal recibida, preparación y salida activa |
| Growth | Campañas, series C-Drama, cortes e historial | Ingesta y render en cola, vista previa, publicación separada |
| Shorts | Resumen, Remotion, programación, videos, canales y Radar | Dependencias, trabajo en curso, archivo producido y estado del canal |
| Reels | Páginas, campañas e historial | Preparación del borrador y resultado de publicación |
| Alertas | Chat y OBS, GIFs y reglas, TTS y Co-Host | Recurso aplicado, evento de prueba y salida audible |
| Sistema | Cuentas, Warmup, analítica, horarios, VPN y seguridad | Sesión, ruta solicitada y efectiva, configuración guardada y acciones pendientes |
| Acceso | Desbloqueo y configuración del PIN | Acceso y validación de sesión antes de solicitar datos privados |

Las guías de vista se definen en `public/hub_ui.js` con iconos del sprite inline de `public/index.html`. Las descripciones indican qué cambia al ejecutar una acción. Un trabajo en cola conserva ese estado hasta que el servidor confirma su resultado.
