(function () {
  'use strict';

  const TIKTOK_DOMAIN_RE = /(?:^|\.)(?:tiktok\.com|tiktokv\.com|tiktokv\.us|tiktokv\.eu|byteoversea\.com|bytedance\.com|musical\.ly|ibyteimg\.com|ttoverseaus\.net)$/i;
  const FOREIGN_PLATFORM_PATTERNS = [
    {
      platform: 'X / Twitter',
      domainRe: /(?:^|\.)(?:twitter\.com|x\.com)$/i,
      keys: ['auth_token', 'ct0', 'twid']
    },
    {
      platform: 'Facebook',
      domainRe: /(?:^|\.)facebook\.com$/i,
      keys: ['c_user', 'xs', 'datr']
    },
    {
      platform: 'Instagram',
      domainRe: /(?:^|\.)instagram\.com$/i,
      keys: ['ds_user_id', 'csrftoken', 'rur']
    },
    {
      platform: 'YouTube / Google',
      domainRe: /(?:^|\.)(?:youtube\.com|google\.com)$/i,
      keys: ['SAPISID', 'APISID', 'HSID', 'SSID']
    }
  ];

  const SESSION_KEYS = ['sessionid', 'sessionid_ss', 'sid_tt'];
  const RECOMMENDED_KEYS = ['ttwid', 'uid_tt', 'odin_tt', 'sid_guard'];
  const KNOWN_TIKTOK_KEYS = new Set([
    ...SESSION_KEYS,
    ...RECOMMENDED_KEYS,
    'uid_tt_ss',
    'sid_ucp_v1',
    'ssid_ucp_v1',
    'tt_target_idc',
    'tt-target-idc',
    'store-idc',
    'store-country-code',
    'tt_csrf_token',
    'cmpl_token',
    'passport_csrf_token',
    'msToken',
    's_v_web_id',
    'tt_chain_token'
  ]);

  const FORMAT_LABELS = {
    'json-array': 'JSON Array (Cookie-Editor / EditThisCookie)',
    'json-wrapped': 'JSON Objeto Envolvente',
    'json-single': 'JSON Cookie Individual',
    'json-map': 'JSON Diccionario (clave: valor)',
    'netscape': 'Netscape cookies.txt',
    'header': 'Header HTTP Cookie (clave=valor)'
  };

  function stripBomAndFences(raw) {
    let text = String(raw || '').replace(/^\uFEFF/, '').trim();
    const fenceMatch = text.match(/^```(?:json|txt|text|http|cookies?)?\s*([\s\S]*?)\s*```$/i);
    if (fenceMatch) {
      text = fenceMatch[1].trim();
    }
    return text;
  }

  function normalizeExpires(rawExpires) {
    if (rawExpires === undefined || rawExpires === null || rawExpires === '' || rawExpires === -1 || rawExpires === false) {
      return null;
    }
    const num = Number(rawExpires);
    if (!Number.isFinite(num) || num <= 0) {
      if (typeof rawExpires === 'string') {
        const parsedDate = Date.parse(rawExpires);
        if (Number.isFinite(parsedDate) && parsedDate > 0) {
          return Math.floor(parsedDate / 1000);
        }
      }
      return null;
    }
    // Milliseconds to seconds if > year 2286 in seconds
    if (num > 1e11) {
      return Math.floor(num / 1000);
    }
    return Math.floor(num);
  }

  function normalizeCookieEntry(item) {
    if (!item || typeof item !== 'object') return null;
    const name = String(item.name ?? item.key ?? item.Name ?? '').trim();
    if (!name) return null;
    const rawVal = item.value ?? item.val ?? item.Value ?? '';
    const value = rawVal === null || rawVal === undefined ? '' : String(rawVal).trim();
    const domain = String(item.domain ?? item.Domain ?? item.host ?? '').trim();
    const pathVal = String(item.path ?? item.Path ?? '/').trim() || '/';
    const secure = Boolean(item.secure ?? item.Secure ?? false);
    const httpOnly = Boolean(item.httpOnly ?? item.httponly ?? item.HttpOnly ?? false);
    const expires = normalizeExpires(
      item.expires ?? item.expirationDate ?? item.expiry ?? item.Expires ?? item.maxAge ?? null
    );
    return {
      name,
      value,
      domain,
      path: pathVal,
      secure,
      httpOnly,
      expires
    };
  }

  function parseNetscapeText(text) {
    const lines = text.split(/\r?\n/);
    const entries = [];
    for (let rawLine of lines) {
      let line = rawLine.trim();
      if (!line) continue;
      let httpOnly = false;
      if (/^#HttpOnly_/i.test(line)) {
        httpOnly = true;
        line = line.replace(/^#HttpOnly_/i, '');
      } else if (line.startsWith('#')) {
        continue;
      }
      const cols = line.split('\t');
      if (cols.length >= 7) {
        const domain = cols[0].trim();
        const pathVal = cols[2].trim() || '/';
        const secure = /^true$/i.test(cols[3].trim());
        const expires = normalizeExpires(cols[4].trim());
        const name = cols[5].trim();
        const value = cols.slice(6).join('\t').trim();
        if (name) {
          entries.push({
            name,
            value,
            domain,
            path: pathVal,
            secure,
            httpOnly,
            expires
          });
        }
      }
    }
    return entries;
  }

  function parseHeaderString(text) {
    let cleaned = text.trim();
    cleaned = cleaned.replace(/^cookie\s*:\s*/i, '');
    // Reject if it looks like multiline prose or HTML/script
    if (cleaned.startsWith('<') || cleaned.startsWith('{') || cleaned.startsWith('[')) {
      return [];
    }
    const parts = cleaned.split(/;|\r?\n/);
    const entries = [];
    const ignoredAttrs = new Set(['path', 'domain', 'expires', 'max-age', 'secure', 'httponly', 'samesite', 'priority']);
    for (const part of parts) {
      const seg = part.trim();
      if (!seg) continue;
      const eqIdx = seg.indexOf('=');
      if (eqIdx <= 0) continue;
      const name = seg.slice(0, eqIdx).trim();
      const value = seg.slice(eqIdx + 1).trim();
      if (!name || !/^[!#$%&'*+\-.^_`|~0-9A-Za-z]+$/.test(name)) continue;
      if (ignoredAttrs.has(name.toLowerCase())) continue;
      entries.push({
        name,
        value,
        domain: '.tiktok.com',
        path: '/',
        secure: true,
        httpOnly: false,
        expires: null
      });
    }
    return entries;
  }

  function parseRawEntries(rawInput) {
    if (Array.isArray(rawInput)) {
      const list = rawInput.map(normalizeCookieEntry).filter(Boolean);
      return { format: 'json-array', entries: list };
    }
    if (rawInput && typeof rawInput === 'object') {
      if (Array.isArray(rawInput.cookies)) {
        return { format: 'json-wrapped', entries: rawInput.cookies.map(normalizeCookieEntry).filter(Boolean) };
      }
      if (Array.isArray(rawInput.data)) {
        return { format: 'json-wrapped', entries: rawInput.data.map(normalizeCookieEntry).filter(Boolean) };
      }
      if (typeof rawInput.name === 'string' && 'value' in rawInput) {
        const single = normalizeCookieEntry(rawInput);
        return { format: 'json-single', entries: single ? [single] : [] };
      }
      const mapEntries = [];
      for (const [k, v] of Object.entries(rawInput)) {
        if (v !== null && typeof v !== 'object' && typeof v !== 'function') {
          mapEntries.push({
            name: String(k).trim(),
            value: String(v).trim(),
            domain: '.tiktok.com',
            path: '/',
            secure: true,
            httpOnly: false,
            expires: null
          });
        }
      }
      return { format: 'json-map', entries: mapEntries };
    }

    const text = stripBomAndFences(rawInput);
    if (!text) {
      return { format: null, entries: [], empty: true };
    }

    // 1. Try JSON first if it starts with [ or {
    if (text.startsWith('[') || text.startsWith('{')) {
      try {
        const parsed = JSON.parse(text);
        if (Array.isArray(parsed)) {
          return { format: 'json-array', entries: parsed.map(normalizeCookieEntry).filter(Boolean) };
        }
        if (parsed && typeof parsed === 'object') {
          if (Array.isArray(parsed.cookies)) {
            return { format: 'json-wrapped', entries: parsed.cookies.map(normalizeCookieEntry).filter(Boolean) };
          }
          if (Array.isArray(parsed.data)) {
            return { format: 'json-wrapped', entries: parsed.data.map(normalizeCookieEntry).filter(Boolean) };
          }
          if (typeof parsed.Cookie === 'string' || typeof parsed.cookie === 'string') {
            const hdr = parseHeaderString(parsed.Cookie || parsed.cookie);
            return { format: 'header', entries: hdr };
          }
          if (typeof parsed.name === 'string' && ('value' in parsed || 'val' in parsed)) {
            const single = normalizeCookieEntry(parsed);
            return { format: 'json-single', entries: single ? [single] : [] };
          }
          const mapEntries = [];
          for (const [k, v] of Object.entries(parsed)) {
            if (v !== null && typeof v !== 'object' && typeof v !== 'function') {
              mapEntries.push({
                name: String(k).trim(),
                value: String(v).trim(),
                domain: '.tiktok.com',
                path: '/',
                secure: true,
                httpOnly: false,
                expires: null
              });
            } else if (v && typeof v === 'object' && ('value' in v || 'Value' in v)) {
              const norm = normalizeCookieEntry({ ...v, name: v.name || k });
              if (norm) mapEntries.push(norm);
            }
          }
          return { format: 'json-map', entries: mapEntries };
        }
      } catch (err) {
        return {
          format: null,
          entries: [],
          syntaxError: `JSON malformado (${err.message})`
        };
      }
    }

    // 2. Try Netscape format (lines with 7 tab-separated columns)
    const netscapeEntries = parseNetscapeText(text);
    if (netscapeEntries.length > 0) {
      return { format: 'netscape', entries: netscapeEntries };
    }

    // 3. Try HTTP Cookie header / key=value pairs
    const headerEntries = parseHeaderString(text);
    if (headerEntries.length > 0) {
      return { format: 'header', entries: headerEntries };
    }

    return { format: null, entries: [] };
  }

  function isTikTokDomain(domain) {
    if (!domain) return true; // Keep cookies with empty domain (e.g. saved by Python requests jar or map)
    const clean = domain.replace(/^\.+/, '').toLowerCase();
    return TIKTOK_DOMAIN_RE.test(clean) || /tiktok|byteoversea|bytedance|musical\.ly/i.test(clean);
  }

  function detectForeignPlatform(entries) {
    const names = new Set(entries.map((c) => c.name));
    const domains = entries.map((c) => String(c.domain || '').replace(/^\.+/, '').toLowerCase()).filter(Boolean);

    for (const rule of FOREIGN_PLATFORM_PATTERNS) {
      const domainHits = domains.filter((d) => rule.domainRe.test(d)).length;
      const keyHits = rule.keys.filter((k) => names.has(k)).length;
      if (domainHits > 0 && domainHits === domains.length) {
        return rule.platform;
      }
      if (keyHits >= 2 && !SESSION_KEYS.some((k) => names.has(k))) {
        return rule.platform;
      }
    }
    return null;
  }

  function scoreCookieCandidate(cookie, nowSec) {
    let score = 0;
    if (cookie.value && cookie.value.length > 0) score += 100;
    if (cookie.expires === null || cookie.expires > nowSec) score += 50;
    const dom = String(cookie.domain || '').toLowerCase();
    if (dom === '.tiktok.com' || dom === 'tiktok.com' || dom === 'www.tiktok.com') {
      score += 20;
    } else if (dom.includes('tiktok')) {
      score += 10;
    } else if (dom === '') {
      score += 5;
    }
    if (cookie.expires && cookie.expires > nowSec) {
      score += Math.min(10, Math.floor((cookie.expires - nowSec) / (86400 * 30)));
    }
    return score;
  }

  function buildCookieMeta({
    format = null,
    formatLabel = '',
    totalParsed = 0,
    tiktokCount = 0,
    filteredOut = 0,
    hasSessionId = false,
    presentKeys = [],
    missingEssential = SESSION_KEYS.slice(),
    missingRecommended = RECOMMENDED_KEYS.slice(),
    expiredEssential = [],
    region = null,
    idc = null
  } = {}) {
    return {
      format,
      formatLabel,
      totalParsed,
      tiktokCount,
      filteredOut,
      hasSessionId,
      presentKeys,
      missingEssential,
      missingRecommended,
      expiredEssential,
      region,
      idc
    };
  }

  function buildParseFailure({
    format = null,
    formatLabel,
    error,
    cookies = [],
    warnings = [],
    meta = {},
    extra = {}
  }) {
    const resolvedLabel = formatLabel || (format ? (FORMAT_LABELS[format] || format) : 'Error');
    return {
      ok: false,
      ...extra,
      format,
      formatLabel: resolvedLabel,
      cookies,
      meta: buildCookieMeta({ format, formatLabel: resolvedLabel, ...meta }),
      warnings,
      error
    };
  }

  function parseTikTokCookiesInput(rawInput) {
    const nowSec = Math.floor(Date.now() / 1000);
    const parsed = parseRawEntries(rawInput);

    if (parsed.empty) {
      return buildParseFailure({
        formatLabel: 'Vacío',
        error: 'Debes pegar o subir las cookies de TikTok (.json o .txt).'
      });
    }

    if (parsed.syntaxError) {
      return buildParseFailure({
        formatLabel: 'Error de sintaxis',
        error: `No se pudo leer el contenido: ${parsed.syntaxError}`
      });
    }

    if (!parsed.entries || parsed.entries.length === 0) {
      return buildParseFailure({
        formatLabel: 'Formato no reconocido',
        error: 'Formato de cookies no reconocido. Acepta JSON (Cookie-Editor/EditThisCookie), Netscape (.txt) o cadena Cookie key=value.'
      });
    }

    const totalParsed = parsed.entries.length;
    const tiktokEntries = parsed.entries.filter((c) => isTikTokDomain(c.domain));
    const filteredOut = totalParsed - tiktokEntries.length;

    // Check if the user pasted cookies from another platform (e.g. X/Twitter or Facebook)
    if (tiktokEntries.length === 0) {
      const foreign = detectForeignPlatform(parsed.entries);
      const foreignMsg = foreign
        ? `Las cookies pegadas pertenecen a ${foreign}, no a TikTok.`
        : 'Ninguna de las cookies pertenece a dominios de TikTok (.tiktok.com).';
      return buildParseFailure({
        format: parsed.format,
        extra: { isForeignPlatform: Boolean(foreign), foreignPlatform: foreign },
        meta: { totalParsed, filteredOut },
        error: foreignMsg
      });
    }

    // Also check if domain was empty (e.g. header/map) and keys are exclusively from a foreign platform
    const foreignByKeys = detectForeignPlatform(tiktokEntries);
    if (foreignByKeys) {
      return buildParseFailure({
        format: parsed.format,
        extra: { isForeignPlatform: true, foreignPlatform: foreignByKeys },
        meta: { totalParsed, filteredOut: totalParsed },
        error: `Las cookies detectadas parecen ser de ${foreignByKeys} y no contienen sesión de TikTok.`
      });
    }

    // Deduplicate by cookie name keeping highest-scored candidate for Python dict compatibility,
    // while keeping distinct domain entries only if they aren't shadowing the primary value
    const bestByName = new Map();
    for (const c of tiktokEntries) {
      const existing = bestByName.get(c.name);
      if (!existing || scoreCookieCandidate(c, nowSec) >= scoreCookieCandidate(existing, nowSec)) {
        bestByName.set(c.name, c);
      }
    }

    // Build normalized array with best candidate per name placed last (so Python's dict loop & requests jar both get best value)
    const normalizedCookies = [];
    for (const [, cookie] of bestByName.entries()) {
      normalizedCookies.push({
        name: cookie.name,
        value: cookie.value,
        domain: cookie.domain || '.tiktok.com',
        path: cookie.path || '/',
        secure: Boolean(cookie.secure),
        httpOnly: Boolean(cookie.httpOnly),
        expires: cookie.expires
      });
    }

    const presentSessionKeys = SESSION_KEYS.filter((k) => {
      const c = bestByName.get(k);
      return c && c.value && c.value.length > 0;
    });
    const hasSessionId = presentSessionKeys.length > 0;

    const expiredEssential = SESSION_KEYS.filter((k) => {
      const c = bestByName.get(k);
      return c && c.value && c.expires !== null && c.expires > 0 && c.expires < nowSec;
    });

    const missingRecommended = RECOMMENDED_KEYS.filter((k) => {
      const c = bestByName.get(k);
      return !c || !c.value;
    });

    const presentImportantKeys = [...SESSION_KEYS, ...RECOMMENDED_KEYS].filter((k) => {
      const c = bestByName.get(k);
      return c && c.value && c.value.length > 0;
    });

    const regionCookie = bestByName.get('store-country-code');
    const idcCookie = bestByName.get('tt-target-idc') || bestByName.get('tt_target_idc') || bestByName.get('store-idc');
    const region = regionCookie && regionCookie.value ? regionCookie.value.toUpperCase() : null;
    const idc = idcCookie && idcCookie.value ? idcCookie.value : null;

    const warnings = [];
    if (filteredOut > 0) {
      warnings.push(`Se descartaron ${filteredOut} cookies de otros dominios ajenos a TikTok.`);
    }
    if (expiredEssential.length > 0 && expiredEssential.length === presentSessionKeys.length) {
      return buildParseFailure({
        format: parsed.format,
        cookies: normalizedCookies,
        warnings,
        meta: {
          totalParsed,
          tiktokCount: normalizedCookies.length,
          filteredOut,
          hasSessionId,
          presentKeys: presentImportantKeys,
          missingEssential: hasSessionId ? [] : SESSION_KEYS.slice(),
          missingRecommended,
          expiredEssential,
          region,
          idc
        },
        error: `Las cookies de sesión (${expiredEssential.join(', ')}) han expirado. Exporta cookies nuevas desde una sesión activa de TikTok.`
      });
    }

    if (!hasSessionId) {
      const hasAnyKnownKey = Array.from(bestByName.keys()).some((k) => KNOWN_TIKTOK_KEYS.has(k));
      const errDetail = hasAnyKnownKey
        ? 'Faltan las cookies de sesión autenticada (sessionid, sessionid_ss o sid_tt). Asegúrate de haber iniciado sesión en TikTok antes de exportar.'
        : 'No se encontró ninguna cookie de sesión de TikTok (sessionid, sid_tt, ttwid). Verifica que exportaste las cookies desde tiktok.com.';
      return buildParseFailure({
        format: parsed.format,
        cookies: normalizedCookies,
        warnings,
        meta: {
          totalParsed,
          tiktokCount: normalizedCookies.length,
          filteredOut,
          hasSessionId: false,
          presentKeys: presentImportantKeys,
          missingEssential: SESSION_KEYS.slice(),
          missingRecommended,
          expiredEssential,
          region,
          idc
        },
        error: errDetail
      });
    }

    if (missingRecommended.includes('ttwid')) {
      warnings.push('No se incluye "ttwid"; algunas llamadas web podrían requerirla.');
    }
    if (missingRecommended.includes('uid_tt')) {
      warnings.push('No se incluye "uid_tt"; se recomienda exportar todas las cookies de tiktok.com.');
    }

    const meta = buildCookieMeta({
      format: parsed.format,
      formatLabel: FORMAT_LABELS[parsed.format] || parsed.format,
      totalParsed,
      tiktokCount: normalizedCookies.length,
      filteredOut,
      hasSessionId: true,
      presentKeys: presentImportantKeys,
      missingEssential: [],
      missingRecommended,
      expiredEssential,
      region,
      idc
    });

    return {
      ok: true,
      format: parsed.format,
      formatLabel: FORMAT_LABELS[parsed.format] || parsed.format,
      cookies: normalizedCookies,
      meta,
      warnings,
      error: null
    };
  }

  function summarizeCookiesMeta(rawInput) {
    const res = parseTikTokCookiesInput(rawInput);
    return {
      ok: res.ok,
      ...res.meta,
      warnings: res.warnings,
      error: res.error
    };
  }

  globalThis.TikTokCookieParser = {
    parseTikTokCookiesInput,
    summarizeCookiesMeta
  };
})();
