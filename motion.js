/*
 * Projecto 9x — Motion Engine (anime.js v3.2.2)
 * GPU-safe transitions (transform & opacity only), strict lifecycle cleanup,
 * anti-flicker polling guard, background tab pause, and prefers-reduced-motion compliance.
 */
(function initProjecto9xMotion(global) {
  'use strict';

  const channels = new Map();
  const revealedLists = new Set();
  const MAX_STAGGER_NODES = 12;
  let feedbackBound = false;

  const EASING = {
    out: 'cubicBezier(0.22, 1, 0.36, 1)',
    snappy: 'cubicBezier(0.16, 1, 0.3, 1)',
    gentle: 'easeOutQuad'
  };

  function getAnime() {
    return typeof global.anime === 'function' ? global.anime : null;
  }

  function isReducedMotion() {
    try {
      return Boolean(global.matchMedia && global.matchMedia('(prefers-reduced-motion: reduce)').matches);
    } catch {
      return false;
    }
  }

  function isHiddenTab() {
    return typeof document !== 'undefined' && document.visibilityState === 'hidden';
  }

  function toNodeList(target) {
    if (!target) return [];
    if (typeof target === 'string') {
      return Array.from(document.querySelectorAll(target));
    }
    if (typeof Element !== 'undefined' && target instanceof Element) return [target];
    if (typeof target.length === 'number') {
      return Array.from(target).filter((n) => typeof Element !== 'undefined' && n instanceof Element);
    }
    return [];
  }

  function clearInlineMotion(nodes) {
    for (const node of nodes) {
      if (!node || !node.style) continue;
      node.style.opacity = '';
      node.style.transform = '';
      node.style.willChange = '';
    }
  }

  function setWillChange(nodes, active) {
    const val = active ? 'transform, opacity' : '';
    for (const node of nodes) {
      if (node && node.style) node.style.willChange = val;
    }
  }

  function cancelChannel(name) {
    const entry = channels.get(name);
    if (!entry) return;
    const anime = getAnime();
    if (anime && typeof anime.remove === 'function' && entry.nodes.length) {
      try {
        anime.remove(entry.nodes);
      } catch {}
    }
    if (entry.instance && typeof entry.instance.pause === 'function') {
      try {
        entry.instance.pause();
      } catch {}
    }
    clearInlineMotion(entry.nodes);
    channels.delete(name);
  }

  function cancelAll() {
    for (const key of Array.from(channels.keys())) {
      cancelChannel(key);
    }
  }

  function filterVisible(nodes, limit = MAX_STAGGER_NODES) {
    const visible = [];
    for (const node of nodes) {
      if (!node || !node.isConnected) continue;
      if (node.hasAttribute('hidden')) continue;
      const style = global.getComputedStyle ? global.getComputedStyle(node) : null;
      if (style && (style.display === 'none' || style.visibility === 'hidden')) continue;
      visible.push(node);
      if (visible.length >= limit) break;
    }
    return visible;
  }

  function canAnimate() {
    return Boolean(getAnime()) && !isReducedMotion() && !isHiddenTab();
  }

  function animateHomeOverview(rootSelector = '#view-hub') {
    cancelChannel('home');
    const root = typeof rootSelector === 'string' ? document.querySelector(rootSelector) : rootSelector;
    if (!root) return null;

    const hero = filterVisible(root.querySelectorAll('.cmd-hero'), 1);
    const kpis = filterVisible(root.querySelectorAll('.cmd-kpi-card'), 6);
    const platforms = filterVisible(root.querySelectorAll('.cmd-platform-card'), 4);
    const panels = filterVisible(root.querySelectorAll('.cmd-ops-card, .cmd-quick-strip, .vs-hub-banner'), 6);
    const allNodes = [...hero, ...kpis, ...platforms, ...panels];

    if (!allNodes.length) return null;
    if (!canAnimate()) {
      clearInlineMotion(allNodes);
      return null;
    }

    const anime = getAnime();
    setWillChange(allNodes, true);

    const tl = anime.timeline({
      easing: EASING.out,
      complete: () => {
        clearInlineMotion(allNodes);
        if (channels.get('home')?.instance === tl) {
          channels.delete('home');
        }
      }
    });

    if (hero.length) {
      tl.add({
        targets: hero,
        opacity: [0, 1],
        translateY: [8, 0],
        duration: 200
      });
    }

    if (kpis.length) {
      tl.add({
        targets: kpis,
        opacity: [0, 1],
        translateY: [10, 0],
        scale: [0.985, 1],
        duration: 210,
        delay: anime.stagger(28)
      }, hero.length ? '-=140' : 0);
    }

    if (platforms.length) {
      tl.add({
        targets: platforms,
        opacity: [0, 1],
        translateY: [12, 0],
        duration: 220,
        delay: anime.stagger(35)
      }, '-=150');
    }

    if (panels.length) {
      tl.add({
        targets: panels,
        opacity: [0, 1],
        translateY: [10, 0],
        duration: 200,
        delay: anime.stagger(30)
      }, '-=150');
    }

    channels.set('home', { instance: tl, nodes: allNodes });
    return tl;
  }

  function animateViewTransition(containerTarget, cardSelector) {
    cancelChannel('view');
    cancelChannel('subpanel');
    const containerNodes = filterVisible(toNodeList(containerTarget), 2);
    const cardNodes = cardSelector ? filterVisible(toNodeList(cardSelector), MAX_STAGGER_NODES) : [];
    const combined = Array.from(new Set([...containerNodes, ...cardNodes]));
    if (!combined.length) return null;

    if (!canAnimate()) {
      clearInlineMotion(combined);
      return null;
    }

    const anime = getAnime();
    setWillChange(combined, true);

    const tl = anime.timeline({
      easing: EASING.snappy,
      complete: () => {
        clearInlineMotion(combined);
        if (channels.get('view')?.instance === tl) {
          channels.delete('view');
        }
      }
    });

    if (containerNodes.length) {
      tl.add({
        targets: containerNodes,
        opacity: [0, 1],
        translateY: [8, 0],
        duration: 190
      });
    }

    if (cardNodes.length) {
      tl.add({
        targets: cardNodes,
        opacity: [0, 1],
        translateY: [10, 0],
        duration: 220,
        delay: anime.stagger(28)
      }, containerNodes.length ? '-=130' : 0);
    }

    channels.set('view', { instance: tl, nodes: combined });
    return tl;
  }

  function animateSubpanel(panelTarget, itemSelector = '.card') {
    cancelChannel('subpanel');
    const panels = filterVisible(toNodeList(panelTarget), 2);
    const items = [];
    for (const panel of panels) {
      if (itemSelector) {
        items.push(...filterVisible(panel.querySelectorAll(itemSelector), 8));
      }
    }
    const targets = items.length ? items : panels;
    if (!targets.length) return null;

    if (!canAnimate()) {
      clearInlineMotion(targets);
      return null;
    }

    const anime = getAnime();
    setWillChange(targets, true);
    const inst = anime({
      targets,
      opacity: [0, 1],
      translateY: [8, 0],
      duration: 200,
      delay: targets.length > 1 ? anime.stagger(26) : 0,
      easing: EASING.snappy,
      complete: () => {
        clearInlineMotion(targets);
        if (channels.get('subpanel')?.instance === inst) {
          channels.delete('subpanel');
        }
      }
    });

    channels.set('subpanel', { instance: inst, nodes: targets });
    return inst;
  }

  function animateCards(selector, channel = 'cards') {
    cancelChannel(channel);
    const nodes = filterVisible(toNodeList(selector), MAX_STAGGER_NODES);
    if (!nodes.length) return null;

    if (!canAnimate()) {
      clearInlineMotion(nodes);
      return null;
    }

    const anime = getAnime();
    setWillChange(nodes, true);

    const inst = anime({
      targets: nodes,
      opacity: [0, 1],
      translateY: [10, 0],
      duration: 220,
      delay: anime.stagger(28),
      easing: EASING.out,
      complete: () => {
        clearInlineMotion(nodes);
        if (channels.get(channel)?.instance === inst) {
          channels.delete(channel);
        }
      }
    });

    channels.set(channel, { instance: inst, nodes });
    return inst;
  }

  /*
   * Animates a dynamic list container only on its first non-empty reveal,
   * preventing flicker on periodic SSE/polling re-renders.
   */
  function animateListOnce(key, selector) {
    if (!key) return null;
    const nodes = filterVisible(toNodeList(selector), MAX_STAGGER_NODES);
    if (!nodes.length) return null;
    if (revealedLists.has(key)) {
      return null;
    }
    revealedLists.add(key);
    return animateCards(nodes, `list:${key}`);
  }

  function resetListReveal(key) {
    if (key) revealedLists.delete(key);
    else revealedLists.clear();
  }

  function animateDrawer(target) {
    cancelChannel('drawer');
    const nodes = filterVisible(toNodeList(target), 2);
    if (!nodes.length) return null;
    if (!canAnimate()) {
      clearInlineMotion(nodes);
      return null;
    }

    const anime = getAnime();
    setWillChange(nodes, true);
    const inst = anime({
      targets: nodes,
      opacity: [0, 1],
      translateY: [-6, 0],
      duration: 180,
      easing: EASING.out,
      complete: () => {
        clearInlineMotion(nodes);
        if (channels.get('drawer')?.instance === inst) {
          channels.delete('drawer');
        }
      }
    });
    channels.set('drawer', { instance: inst, nodes });
    return inst;
  }

  function animateModalOpen(cardTarget) {
    cancelChannel('modal');
    const nodes = toNodeList(cardTarget);
    if (!nodes.length) return null;

    if (!canAnimate()) {
      clearInlineMotion(nodes);
      return null;
    }

    const anime = getAnime();
    setWillChange(nodes, true);
    const inst = anime({
      targets: nodes,
      opacity: [0, 1],
      translateY: [12, 0],
      scale: [0.97, 1],
      duration: 210,
      easing: EASING.snappy,
      complete: () => {
        clearInlineMotion(nodes);
        if (channels.get('modal')?.instance === inst) {
          channels.delete('modal');
        }
      }
    });

    channels.set('modal', { instance: inst, nodes });
    return inst;
  }

  function animateStatusFeedback(target) {
    const nodes = filterVisible(toNodeList(target), 1);
    if (!nodes.length) return null;
    if (!canAnimate()) {
      clearInlineMotion(nodes);
      return null;
    }

    cancelChannel('status');
    const anime = getAnime();
    setWillChange(nodes, true);
    const inst = anime({
      targets: nodes,
      opacity: [0.55, 1],
      translateY: [-4, 0],
      duration: 180,
      easing: EASING.out,
      complete: () => {
        clearInlineMotion(nodes);
        if (channels.get('status')?.instance === inst) {
          channels.delete('status');
        }
      }
    });
    channels.set('status', { instance: inst, nodes });
    return inst;
  }

  function pulseElement(target) {
    const nodes = filterVisible(toNodeList(target), 1);
    if (!nodes.length) return null;
    if (!canAnimate()) return null;

    cancelChannel('pulse');
    const anime = getAnime();
    setWillChange(nodes, true);
    const inst = anime({
      targets: nodes,
      scale: [1, 1.028, 1],
      duration: 200,
      easing: EASING.gentle,
      complete: () => {
        clearInlineMotion(nodes);
        if (channels.get('pulse')?.instance === inst) {
          channels.delete('pulse');
        }
      }
    });
    channels.set('pulse', { instance: inst, nodes });
    return inst;
  }

  function bindInteractiveFeedback() {
    if (feedbackBound || typeof document === 'undefined') return;
    feedbackBound = true;

    const INTERACTIVE_SEL = [
      '.btn-primary',
      '.btn-accent-sm',
      '.cmd-quick-btn',
      '.cmd-chip-btn',
      '.plat-pill-btn',
      '.tab-btn',
      '.sys-pill-btn',
      '.ks-subtab',
      '.subtab-btn',
      '.war3d-mode-tile',
      '.war3d-pos-btn',
      '.kind-btn'
    ].join(', ');

    document.addEventListener('pointerdown', (e) => {
      if (!canAnimate()) return;
      const btn = e.target?.closest?.(INTERACTIVE_SEL);
      if (!btn || btn.disabled) return;
      const anime = getAnime();
      anime.remove(btn);
      anime({
        targets: btn,
        scale: 0.975,
        duration: 85,
        easing: 'easeOutQuad'
      });
    }, { passive: true });

    const release = (e) => {
      const btn = e.target?.closest?.(INTERACTIVE_SEL);
      if (!btn) return;
      if (!canAnimate()) {
        btn.style.transform = '';
        return;
      }
      const anime = getAnime();
      anime.remove(btn);
      anime({
        targets: btn,
        scale: 1,
        duration: 140,
        easing: EASING.out,
        complete: () => {
          btn.style.transform = '';
        }
      });
    };

    document.addEventListener('pointerup', release, { passive: true });
    document.addEventListener('pointercancel', release, { passive: true });

    // Pause/cleanup animations when tab goes to background (prevents stray rAF)
    document.addEventListener('visibilitychange', () => {
      if (document.visibilityState === 'hidden') {
        cancelAll();
      }
    });

    try {
      const mq = global.matchMedia?.('(prefers-reduced-motion: reduce)');
      if (mq && typeof mq.addEventListener === 'function') {
        mq.addEventListener('change', (ev) => {
          if (ev.matches) cancelAll();
        });
      }
    } catch {}
  }

  global.Projecto9xMotion = {
    version: '1.1.0',
    getEngineVersion() {
      return getAnime()?.version || null;
    },
    isReducedMotion,
    animateHomeOverview,
    animateViewTransition,
    animateSubpanel,
    animateCards,
    animateListOnce,
    resetListReveal,
    animateDrawer,
    animateModalOpen,
    animateStatusFeedback,
    pulseElement,
    bindInteractiveFeedback,
    cancelChannel,
    cancelAll,
    getActiveChannels() {
      return Array.from(channels.keys());
    }
  };
})(typeof window !== 'undefined' ? window : globalThis);
