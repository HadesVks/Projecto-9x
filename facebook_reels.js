import crypto from 'crypto';
import { EventEmitter } from 'events';
import fs from 'fs';
import path from 'path';
import { fileURLToPath } from 'url';
import { atomicWriteFileSync } from './utils.js';
import { generateTikTokClipPackAI } from './growth_studio.js';

const __filename = fileURLToPath(import.meta.url);
const __dirname = path.dirname(__filename);

const DEFAULT_STATE_PATH = path.join(__dirname, 'facebook_reels_state.json');
const GRAPH_API_VERSION = 'v25.0';
const GRAPH_API_BASE = `https://graph.facebook.com/${GRAPH_API_VERSION}`;

function localDateKey(d = new Date()) {
  const y = d.getFullYear();
  const m = String(d.getMonth() + 1).padStart(2, '0');
  const day = String(d.getDate()).padStart(2, '0');
  return `${y}-${m}-${day}`;
}

export async function verifyFacebookPage({ pageId, accessToken, fetchImpl = fetch } = {}) {
  const pid = String(pageId || '').trim();
  const token = String(accessToken || '').trim();
  if (!pid || !/^\d{5,30}$/.test(pid)) {
    throw new Error('Page ID de Facebook inválido (debe ser numérico).');
  }
  if (!token || token.length < 20) {
    throw new Error('Page Access Token de Facebook inválido o vacío.');
  }

  const url = `${GRAPH_API_BASE}/${encodeURIComponent(pid)}?fields=id,name,followers_count,fan_count,link&access_token=${encodeURIComponent(token)}`;
  const res = await fetchImpl(url, { method: 'GET', signal: AbortSignal.timeout(15000) });
  const data = await res.json().catch(() => ({}));
  if (!res.ok || data.error) {
    const errMsg = data?.error?.message || `HTTP ${res.status}`;
    return {
      ok: false,
      valid: false,
      error: `Graph API rechazó el token/Page ID: ${errMsg}`
    };
  }
  const followers = Number(data.followers_count ?? data.fan_count ?? 0) || 0;
  return {
    ok: true,
    valid: true,
    pageId: String(data.id || pid),
    pageName: String(data.name || ''),
    followersCount: followers,
    fanCount: Number(data.fan_count ?? 0) || 0,
    link: String(data.link || '')
  };
}

export async function exchangeForLongLivedUserToken({
  appId,
  appSecret,
  shortToken,
  fetchImpl = fetch
} = {}) {
  const cleanAppId = String(appId || '').replace(/[^0-9]/g, '').trim();
  const cleanSecret = String(appSecret || '').trim();
  const cleanToken = String(shortToken || '').trim();
  if (!cleanAppId || !/^\d{5,30}$/.test(cleanAppId)) {
    throw new Error('Meta App ID inválido (debe ser numérico).');
  }
  if (!cleanSecret || cleanSecret.length < 10) {
    throw new Error('Meta App Secret inválido o vacío.');
  }
  if (!cleanToken || cleanToken.length < 20) {
    throw new Error('El token de Facebook está vacío o es demasiado corto.');
  }

  const params = new URLSearchParams({
    grant_type: 'fb_exchange_token',
    client_id: cleanAppId,
    client_secret: cleanSecret,
    fb_exchange_token: cleanToken
  });
  const res = await fetchImpl(`${GRAPH_API_BASE}/oauth/access_token?${params.toString()}`, {
    method: 'GET',
    signal: AbortSignal.timeout(15000)
  });
  const data = await res.json().catch(() => ({}));
  if (!res.ok || data.error || !data.access_token) {
    throw new Error(`Meta rechazó el canje a token largo: ${data?.error?.message || `HTTP ${res.status}`}`);
  }
  return {
    ok: true,
    accessToken: String(data.access_token),
    tokenType: String(data.token_type || 'bearer'),
    expiresIn: Number(data.expires_in) || 0
  };
}

export async function discoverFacebookPages({ accessToken, fetchImpl = fetch } = {}) {
  const token = String(accessToken || '').trim();
  if (!token || token.length < 20) {
    throw new Error('Token de acceso inválido.');
  }

  const accUrl = `${GRAPH_API_BASE}/me/accounts?fields=id,name,access_token,followers_count,fan_count,link,tasks&limit=50&access_token=${encodeURIComponent(token)}`;
  const res = await fetchImpl(accUrl, { method: 'GET', signal: AbortSignal.timeout(15000) });
  const data = await res.json().catch(() => ({}));

  if (res.ok && !data.error && Array.isArray(data.data) && data.data.length > 0) {
    return data.data.map((p) => ({
      pageId: String(p.id || ''),
      pageName: String(p.name || 'Página Facebook'),
      accessToken: String(p.access_token || token),
      followersCount: Number(p.followers_count ?? p.fan_count ?? 0) || 0,
      fanCount: Number(p.fan_count ?? 0) || 0,
      link: String(p.link || ''),
      canPublish: !Array.isArray(p.tasks) || p.tasks.includes('CREATE_CONTENT') || p.tasks.includes('MANAGE')
    })).filter((p) => Boolean(p.pageId));
  }

  // Fallback si el usuario pegó directamente un Page Access Token (no un User Token)
  const meUrl = `${GRAPH_API_BASE}/me?fields=id,name,followers_count,fan_count,link&access_token=${encodeURIComponent(token)}`;
  const meRes = await fetchImpl(meUrl, { method: 'GET', signal: AbortSignal.timeout(15000) });
  const meData = await meRes.json().catch(() => ({}));
  if (meRes.ok && !meData.error && meData.id && (meData.followers_count !== undefined || meData.fan_count !== undefined || meData.link)) {
    return [{
      pageId: String(meData.id),
      pageName: String(meData.name || 'Página Facebook'),
      accessToken: token,
      followersCount: Number(meData.followers_count ?? meData.fan_count ?? 0) || 0,
      fanCount: Number(meData.fan_count ?? 0) || 0,
      link: String(meData.link || ''),
      canPublish: true
    }];
  }

  if (data?.error?.message) {
    throw new Error(`Meta API error al listar Páginas: ${data.error.message}`);
  }
  throw new Error('No se encontraron Páginas administradas por este token. Verifica los permisos pages_show_list, pages_read_engagement y pages_manage_posts.');
}

export async function inspectFacebookToken({
  inputToken,
  appId = '',
  appSecret = '',
  fetchImpl = fetch
} = {}) {
  const tok = String(inputToken || '').trim();
  const cleanAppId = String(appId || '').replace(/[^0-9]/g, '').trim();
  const cleanSecret = String(appSecret || '').trim();
  if (!tok || tok.length < 20) {
    throw new Error('Token vacío o demasiado corto.');
  }

  if (cleanAppId && cleanSecret) {
    const appTok = `${cleanAppId}|${cleanSecret}`;
    const url = `${GRAPH_API_BASE}/debug_token?input_token=${encodeURIComponent(tok)}&access_token=${encodeURIComponent(appTok)}`;
    const res = await fetchImpl(url, { method: 'GET', signal: AbortSignal.timeout(15000) });
    const data = await res.json().catch(() => ({}));
    const d = data?.data;
    if (res.ok && d && !d.error) {
      return {
        ok: Boolean(d.is_valid),
        isValid: Boolean(d.is_valid),
        type: String(d.type || 'PAGE'),
        expiresAt: Number(d.expires_at ?? 0) || 0,
        neverExpires: Number(d.expires_at ?? 0) === 0,
        scopes: Array.isArray(d.scopes) ? d.scopes : [],
        appId: String(d.app_id || cleanAppId)
      };
    }
  }

  const meRes = await fetchImpl(`${GRAPH_API_BASE}/me?fields=id,name&access_token=${encodeURIComponent(tok)}`, {
    method: 'GET',
    signal: AbortSignal.timeout(15000)
  });
  const meData = await meRes.json().catch(() => ({}));
  if (!meRes.ok || meData.error) {
    return { ok: false, isValid: false, error: meData?.error?.message || `HTTP ${meRes.status}` };
  }
  return { ok: true, isValid: true, type: 'PAGE_OR_USER', expiresAt: null, neverExpires: null, scopes: [] };
}

/**
 * Meta Graph API v25.0 — 3-Phase Facebook Reels Publishing:
 * 1. POST /{page_id}/video_reels?upload_phase=start
 * 2. POST {upload_url} (Authorization: OAuth {token}, offset: 0, file_size, binary MP4)
 * 3. POST /{page_id}/video_reels?upload_phase=finish&video_state=PUBLISHED&description=...
 */
export async function publishFacebookReel({
  pageId,
  accessToken,
  videoPath,
  description = '',
  fetchImpl = fetch
} = {}) {
  const pid = String(pageId || '').trim();
  const token = String(accessToken || '').trim();
  if (!pid || !/^\d{5,30}$/.test(pid)) {
    throw new Error('Page ID de Facebook inválido.');
  }
  if (!token || token.length < 20) {
    throw new Error('Page Access Token de Facebook requerido para publicar Reels.');
  }
  if (!videoPath || !fs.existsSync(videoPath)) {
    throw new Error('Archivo MP4 del Reel no encontrado.');
  }

  const stat = fs.statSync(videoPath);
  if (!stat.isFile() || stat.size <= 0) {
    throw new Error('El archivo MP4 está vacío o no es un archivo válido.');
  }

  // Phase 1: Initialize upload session
  const startParams = new URLSearchParams({
    upload_phase: 'start',
    access_token: token
  });
  const startRes = await fetchImpl(`${GRAPH_API_BASE}/${encodeURIComponent(pid)}/video_reels`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/x-www-form-urlencoded' },
    body: startParams.toString(),
    signal: AbortSignal.timeout(25000)
  });
  const startData = await startRes.json().catch(() => ({}));
  if (!startRes.ok || !startData.video_id || !startData.upload_url) {
    throw new Error(`Facebook Reels fase 1 falló: ${startData?.error?.message || `HTTP ${startRes.status}`}`);
  }

  const videoId = String(startData.video_id);
  const uploadUrl = String(startData.upload_url);

  // Phase 2: Binary MP4 upload to rupload.facebook.com
  const fileBuffer = fs.readFileSync(videoPath);
  const uploadRes = await fetchImpl(uploadUrl, {
    method: 'POST',
    headers: {
      Authorization: `OAuth ${token}`,
      offset: '0',
      file_size: String(stat.size),
      'Content-Type': 'application/octet-stream'
    },
    body: fileBuffer,
    signal: AbortSignal.timeout(180000)
  });
  const uploadData = await uploadRes.json().catch(() => ({}));
  if (!uploadRes.ok || uploadData.error || uploadData.success === false) {
    throw new Error(`Facebook Reels fase 2 (subida binaria) falló: ${uploadData?.error?.message || uploadData?.debug_info?.message || `HTTP ${uploadRes.status}`}`);
  }

  // Phase 3: Finish & Publish Reel
  const finishParams = new URLSearchParams({
    upload_phase: 'finish',
    video_id: videoId,
    video_state: 'PUBLISHED',
    description: String(description || '').slice(0, 2200),
    access_token: token
  });
  const finishRes = await fetchImpl(`${GRAPH_API_BASE}/${encodeURIComponent(pid)}/video_reels`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/x-www-form-urlencoded' },
    body: finishParams.toString(),
    signal: AbortSignal.timeout(35000)
  });
  const finishData = await finishRes.json().catch(() => ({}));
  if (!finishRes.ok || finishData.error || finishData.success === false) {
    throw new Error(`Facebook Reels fase 3 (publicación) falló: ${finishData?.error?.message || `HTTP ${finishRes.status}`}`);
  }

  return {
    ok: true,
    status: 'published',
    videoId,
    pageId: pid,
    postId: String(finishData.post_id || videoId),
    publishedAt: new Date().toISOString()
  };
}

export class FacebookReelsStudio extends EventEmitter {
  constructor({
    store,
    growth = null,
    statePath = DEFAULT_STATE_PATH,
    enableScheduler = true,
    fetchImpl = fetch
  } = {}) {
    super();
    this.store = store;
    this.growth = growth;
    this.statePath = statePath;
    this.appConfigPath = path.join(path.dirname(statePath), 'facebook_app_config.json');
    this.fetchImpl = fetchImpl;
    this._discoveredCache = new Map();
    this._isDestroyed = false;
    this._busy = false;
    this._schedTimer = null;
    this.data = this._loadState();

    if (enableScheduler) {
      this._schedTimer = setInterval(() => this._autopilotTick(), 60000);
      this._schedTimer.unref();
    }
  }

  _readAppConfig() {
    try {
      if (fs.existsSync(this.appConfigPath)) {
        const parsed = JSON.parse(fs.readFileSync(this.appConfigPath, 'utf-8'));
        return {
          appId: String(parsed?.appId || '').replace(/[^0-9]/g, '').trim(),
          appSecret: String(parsed?.appSecret || '').trim()
        };
      }
    } catch {}
    return { appId: '', appSecret: '' };
  }

  getAppSummary() {
    const cfg = this._readAppConfig();
    return {
      configured: Boolean(cfg.appId && cfg.appSecret),
      appId: cfg.appId,
      hasAppSecret: Boolean(cfg.appSecret)
    };
  }

  saveMetaAppConfig({ appId = '', appSecret = '', clear = false } = {}) {
    if (clear) {
      if (fs.existsSync(this.appConfigPath)) {
        try { fs.unlinkSync(this.appConfigPath); } catch {}
      }
      this._log('info', 'Meta App', 'Credenciales de Meta App eliminadas.');
      this.emitState();
      return this.getAppSummary();
    }
    const prev = this._readAppConfig();
    const nextId = String(appId || '').replace(/[^0-9]/g, '').trim() || prev.appId;
    let nextSec = String(appSecret || '').trim();
    if (!nextSec || nextSec.includes('****')) nextSec = prev.appSecret;
    if (!nextId || !/^\d{5,30}$/.test(nextId)) {
      throw new Error('Meta App ID inválido (debe ser numérico).');
    }
    if (!nextSec || nextSec.length < 10) {
      throw new Error('Meta App Secret inválido.');
    }
    atomicWriteFileSync(this.appConfigPath, JSON.stringify({ appId: nextId, appSecret: nextSec }, null, 2));
    try { fs.chmodSync(this.appConfigPath, 0o600); } catch {}
    this._log('info', 'Meta App', `Meta App ${nextId} guardada de forma segura.`);
    this.emitState();
    return this.getAppSummary();
  }

  _pruneDiscoveredCache() {
    const cutoff = Date.now() - 15 * 60 * 1000;
    for (const [k, v] of this._discoveredCache.entries()) {
      if (!v || v.createdAt < cutoff) this._discoveredCache.delete(k);
    }
  }

  async exchangeAndDiscoverPages({ appId = '', appSecret = '', token = '', skipExchange = false } = {}) {
    const cleanToken = String(token || '').trim();
    if (!cleanToken || cleanToken.length < 20) {
      throw new Error('Pega el Token temporal generado en Graph API Explorer o tu System User Token.');
    }

    const reqId = String(appId || '').replace(/[^0-9]/g, '').trim();
    const reqSec = String(appSecret || '').trim();
    if (reqId && reqSec && !reqSec.includes('****')) {
      this.saveMetaAppConfig({ appId: reqId, appSecret: reqSec });
    }
    const appCfg = this._readAppConfig();
    const useAppId = reqId || appCfg.appId;
    const useAppSec = (reqSec && !reqSec.includes('****')) ? reqSec : appCfg.appSecret;

    let finalToken = cleanToken;
    let exchangedLongLived = false;
    let expiresIn = 0;
    let prefetchedPages = null;

    if (!skipExchange && useAppId && useAppSec) {
      try {
        const ex = await exchangeForLongLivedUserToken({
          appId: useAppId,
          appSecret: useAppSec,
          shortToken: cleanToken,
          fetchImpl: this.fetchImpl
        });
        finalToken = ex.accessToken;
        exchangedLongLived = true;
        expiresIn = ex.expiresIn;
      } catch (exErr) {
        // Si el usuario pegó un System User / Page Token que ya no requiere exchange, intentar descubrir directamente
        try {
          const directPages = await discoverFacebookPages({ accessToken: cleanToken, fetchImpl: this.fetchImpl });
          if (directPages.length === 0) throw exErr;
          prefetchedPages = directPages;
        } catch {
          throw exErr;
        }
      }
    }

    const pages = prefetchedPages || await discoverFacebookPages({ accessToken: finalToken, fetchImpl: this.fetchImpl });
    let tokenInfo = null;
    if (pages[0]?.accessToken) {
      try {
        tokenInfo = await inspectFacebookToken({
          inputToken: pages[0].accessToken,
          appId: useAppId,
          appSecret: useAppSec,
          fetchImpl: this.fetchImpl
        });
      } catch {}
    }

    this._pruneDiscoveredCache();
    const discoveryToken = crypto.randomBytes(16).toString('hex');
    const permanentConfirmed = Boolean(tokenInfo?.neverExpires === true || (exchangedLongLived && pages.some((p) => p.accessToken !== finalToken)));
    this._discoveredCache.set(discoveryToken, {
      createdAt: Date.now(),
      exchangedLongLived: exchangedLongLived || permanentConfirmed,
      tokenInfo,
      pages
    });

    const existingFb = (this.store?.listAccountsSafe?.() || []).filter((a) => a.platform === 'facebook');
    const byPageId = new Map(existingFb.map((a) => [String(a.fbPageId || ''), a]));

    return {
      ok: true,
      discoveryToken,
      exchangedLongLived: exchangedLongLived || permanentConfirmed,
      expiresIn,
      tokenInfo,
      pages: pages.map((p) => {
        const existing = byPageId.get(p.pageId);
        return {
          pageId: p.pageId,
          pageName: p.pageName,
          followersCount: p.followersCount,
          fanCount: p.fanCount,
          link: p.link,
          canPublish: p.canPublish,
          permanentToken: Boolean(tokenInfo?.neverExpires === true || exchangedLongLived),
          alreadyConnected: Boolean(existing),
          existingAccountId: existing?.id || ''
        };
      })
    };
  }

  connectDiscoveredPage({ discoveryToken = '', pageId = '', name = '', streamKey = '' } = {}) {
    this._pruneDiscoveredCache();
    const cached = this._discoveredCache.get(String(discoveryToken || '').trim());
    if (!cached) {
      throw new Error('La lista de Páginas expiró. Pulsa "Detectar Páginas" nuevamente.');
    }
    const cleanPid = String(pageId || '').replace(/[^0-9]/g, '').trim();
    const found = cached.pages.find((p) => p.pageId === cleanPid);
    if (!found) {
      throw new Error('La Página seleccionada no coincide con las descubiertas.');
    }
    if (!this.store) {
      throw new Error('AccountStore no disponible.');
    }

    const existing = (this.store.listAccountsSafe() || []).find(
      (a) => a.platform === 'facebook' && a.fbPageId === cleanPid
    );
    const label = String(name || found.pageName || `Página ${cleanPid}`).trim();
    const cleanKey = String(streamKey || '').trim();

    let savedAcc;
    if (existing) {
      savedAcc = this.store.updateAccount(existing.id, {
        name: label,
        fbPageId: cleanPid,
        fbAccessToken: found.accessToken,
        ...(cleanKey ? { streamKey: cleanKey } : {})
      });
    } else {
      savedAcc = this.store.createAccount({
        name: label,
        platform: 'facebook',
        fbPageId: cleanPid,
        fbAccessToken: found.accessToken,
        streamKey: cleanKey
      });
    }

    const statusBadge = (cached.exchangedLongLived || cached.tokenInfo?.neverExpires)
      ? `Token Permanente · ${found.followersCount} seg.`
      : `Página OK · ${found.followersCount} seg.`;
    this.store.updateAccountMeta(savedAcc.id, {
      verified: true,
      fbPageName: found.pageName,
      followersCount: found.followersCount,
      statusText: statusBadge
    });

    this._log('ok', label, `Página conectada (${cleanPid}, ${found.followersCount} seguidores).`);
    this.emitState();

    const accounts = this.store.listAccountsSafe();
    return {
      ok: true,
      account: accounts.find((a) => a.id === savedAcc.id) || savedAcc,
      accounts
    };
  }

  async inspectStoredAccount(accountId) {
    const rawAcc = this.store?.getAccountRaw(accountId);
    if (!rawAcc || rawAcc.platform !== 'facebook') {
      throw new Error('Cuenta de Facebook no encontrada.');
    }
    if (!rawAcc.fbPageId || !rawAcc.fbAccessToken) {
      throw new Error('Esta cuenta aún no tiene Page ID ni Token configurado.');
    }
    const pageInfo = await verifyFacebookPage({
      pageId: rawAcc.fbPageId,
      accessToken: rawAcc.fbAccessToken,
      fetchImpl: this.fetchImpl
    });
    if (!pageInfo.ok) {
      this.store.updateAccountMeta(rawAcc.id, {
        verified: false,
        statusText: pageInfo.error || 'Token rechazado'
      });
      this.emitState();
      throw new Error(pageInfo.error || 'Meta rechazó el token.');
    }

    const appCfg = this._readAppConfig();
    let tokenInfo = null;
    try {
      tokenInfo = await inspectFacebookToken({
        inputToken: rawAcc.fbAccessToken,
        appId: appCfg.appId,
        appSecret: appCfg.appSecret,
        fetchImpl: this.fetchImpl
      });
    } catch {}

    const permTxt = tokenInfo?.neverExpires ? ' (Token Permanente)' : '';
    const statusText = `Página OK · ${pageInfo.followersCount} seg.${permTxt}`;
    this.store.updateAccountMeta(rawAcc.id, {
      verified: true,
      fbPageName: pageInfo.pageName,
      followersCount: pageInfo.followersCount,
      statusText
    });
    this.emitState();
    const accounts = this.store.listAccountsSafe();
    return {
      ok: true,
      pageInfo,
      tokenInfo,
      statusText,
      account: accounts.find((a) => a.id === rawAcc.id),
      accounts
    };
  }

  _loadState() {
    const defaults = {
      campaigns: [],
      publishHistory: [],
      activityLogs: []
    };
    try {
      if (fs.existsSync(this.statePath)) {
        const parsed = JSON.parse(fs.readFileSync(this.statePath, 'utf-8'));
        return {
          campaigns: Array.isArray(parsed.campaigns) ? parsed.campaigns : [],
          publishHistory: Array.isArray(parsed.publishHistory) ? parsed.publishHistory : [],
          activityLogs: Array.isArray(parsed.activityLogs) ? parsed.activityLogs : []
        };
      }
    } catch {}
    return defaults;
  }

  _saveState() {
    atomicWriteFileSync(this.statePath, JSON.stringify(this.data, null, 2));
  }

  _log(level, accountLabel, message) {
    this.data.activityLogs.unshift({
      ts: new Date().toISOString(),
      level,
      account: String(accountLabel || 'Facebook'),
      message: String(message || '').slice(0, 320)
    });
    if (this.data.activityLogs.length > 80) this.data.activityLogs.length = 80;
    this._saveState();
  }

  _normalizeCampaign(raw = {}, prev = null) {
    const base = prev || {};
    const id = base.id || `fb-camp-${Date.now().toString(36)}-${crypto.randomBytes(2).toString('hex')}`;
    const accountId = String(raw.accountId ?? base.accountId ?? '').trim();
    if (!accountId) throw new Error('Selecciona una cuenta/Página de Facebook.');
    const acc = this.store?.getAccountRaw(accountId);
    if (!acc || acc.platform !== 'facebook') {
      throw new Error('La cuenta seleccionada no es de Facebook.');
    }

    const goalFollowers = Math.max(100, Math.min(10_000_000, Number(raw.goalFollowers ?? base.goalFollowers ?? 10000) || 10000));
    const curFollowers = Number(raw.currentFollowers ?? base.currentFollowers ?? acc.followersCount ?? 0) || 0;

    return {
      id,
      accountId,
      name: String(raw.name ?? base.name ?? acc.name).trim().slice(0, 80) || acc.name,
      pageId: acc.fbPageId || '',
      niche: String(raw.niche ?? base.niche ?? 'entretenimiento').trim(),
      topicQuery: String(raw.topicQuery ?? base.topicQuery ?? '').trim().slice(0, 120),
      goalFollowers,
      currentFollowers: curFollowers,
      lastFollowersSyncAt: base.lastFollowersSyncAt || null,
      enabled: raw.enabled !== undefined ? Boolean(raw.enabled) : Boolean(base.enabled),
      autoPublish: raw.autoPublish !== undefined ? Boolean(raw.autoPublish) : (base.autoPublish !== false),
      videosPerDay: Math.max(1, Math.min(12, Number(raw.videosPerDay ?? base.videosPerDay ?? 3) || 3)),
      intervalMin: Math.max(30, Math.min(720, Number(raw.intervalMin ?? base.intervalMin ?? 180) || 180)),
      activeStartHour: (() => {
        const v = Number(raw.activeStartHour ?? base.activeStartHour ?? 9);
        return Number.isFinite(v) ? Math.max(0, Math.min(23, Math.floor(v))) : 9;
      })(),
      activeEndHour: (() => {
        const v = Number(raw.activeEndHour ?? base.activeEndHour ?? 22);
        return Number.isFinite(v) ? Math.max(0, Math.min(23, Math.floor(v))) : 22;
      })(),
      clipDurationSec: Math.max(10, Math.min(60, Number(raw.clipDurationSec ?? base.clipDurationSec ?? 22) || 22)),
      quality: ['720p30', '1080p30'].includes(raw.quality) ? raw.quality : (base.quality || '720p30'),
      uploadsToday: base.uploadsToday || 0,
      uploadsTodayDate: base.uploadsTodayDate || '',
      totalPublished: base.totalPublished || 0,
      nextRunAt: raw.nextRunAt !== undefined ? raw.nextRunAt : (base.nextRunAt || null),
      lastRunAt: base.lastRunAt || null,
      lastError: raw.lastError !== undefined ? String(raw.lastError || '') : (base.lastError || ''),
      status: (raw.enabled !== undefined ? Boolean(raw.enabled) : Boolean(base.enabled)) ? 'waiting' : 'paused',
      createdAt: base.createdAt || new Date().toISOString()
    };
  }

  upsertCampaign(payload = {}, existingId = null) {
    const id = existingId || payload.id || null;
    const idx = id ? this.data.campaigns.findIndex((c) => c.id === id) : -1;
    let saved;
    if (idx !== -1) {
      saved = this._normalizeCampaign(payload, this.data.campaigns[idx]);
      if (saved.enabled && !saved.nextRunAt) saved.nextRunAt = new Date().toISOString();
      this.data.campaigns[idx] = saved;
    } else {
      saved = this._normalizeCampaign(payload, null);
      if (saved.enabled && !saved.nextRunAt) saved.nextRunAt = new Date().toISOString();
      this.data.campaigns.unshift(saved);
    }
    this._saveState();
    this._log('info', saved.name, `Campaña Facebook Reels guardada (piloto=${saved.enabled ? 'ON' : 'PAUSA'}, ${saved.videosPerDay}/día).`);
    this.emitState();
    return saved;
  }

  deleteCampaign(id) {
    const idx = this.data.campaigns.findIndex((c) => c.id === id);
    if (idx === -1) throw new Error('Campaña Facebook no encontrada.');
    const [removed] = this.data.campaigns.splice(idx, 1);
    this._saveState();
    this._log('info', removed.name, 'Campaña Facebook eliminada.');
    this.emitState();
    return { deleted: true, id };
  }

  deleteCampaignsByAccount(accountId) {
    const accId = String(accountId || '').trim();
    if (!accId || !Array.isArray(this.data.campaigns)) return [];
    const removed = [];
    this.data.campaigns = this.data.campaigns.filter((c) => {
      if (c.accountId === accId) {
        removed.push(c);
        return false;
      }
      return true;
    });
    if (removed.length > 0) {
      this._saveState();
      for (const c of removed) {
        this._log('info', c.name, 'Campaña Facebook eliminada al borrar la cuenta vinculada.');
      }
      this.emitState();
    }
    return removed.map((c) => c.id);
  }

  async syncPageFollowers(campaignId) {
    const camp = this.data.campaigns.find((c) => c.id === campaignId);
    if (!camp) throw new Error('Campaña Facebook no encontrada.');
    const acc = this.store.getAccountRaw(camp.accountId);
    if (!acc || !acc.fbPageId || !acc.fbAccessToken) {
      throw new Error('Configura el Page ID y Page Access Token en esta cuenta de Facebook primero.');
    }
    const info = await verifyFacebookPage({
      pageId: acc.fbPageId,
      accessToken: acc.fbAccessToken,
      fetchImpl: this.fetchImpl
    });
    if (!info.ok) throw new Error(info.error);

    camp.currentFollowers = info.followersCount;
    camp.lastFollowersSyncAt = new Date().toISOString();
    camp.lastError = '';
    this.store.updateAccountMeta?.(acc.id, {
      followersCount: info.followersCount,
      verified: true,
      statusText: `Página OK (${info.followersCount} seg.)`
    });
    this._saveState();
    this._log('ok', camp.name, `Seguidores sincronizados: ${info.followersCount.toLocaleString()} (meta ${camp.goalFollowers.toLocaleString()}).`);
    this.emitState();
    return info;
  }

  async uploadClipToFacebook(clipId, { accountId, description = '' } = {}) {
    if (!this.growth) throw new Error('Fábrica de clips 9:16 no disponible.');
    const clips = this.growth.listClips();
    const clip = clips.find((c) => c.id === clipId);
    if (!clip) throw new Error('Clip MP4 no encontrado.');
    const safeFile = path.basename(String(clip.filename || '').trim());
    const videoPath = path.join(__dirname, 'growth_clips', safeFile);
    if (!safeFile || !fs.existsSync(videoPath)) throw new Error('Archivo MP4 del clip ya no existe en disco.');

    const acc = this.store.getAccountRaw(accountId);
    if (!acc || acc.platform !== 'facebook') {
      throw new Error('Selecciona una cuenta de Facebook válida.');
    }
    if (!acc.fbPageId || !acc.fbAccessToken) {
      throw new Error('Esta cuenta de Facebook no tiene Page ID + Page Access Token configurado (añádelo en Cuentas Facebook).');
    }

    const clipTagsText = Array.isArray(clip.hashtags)
      ? clip.hashtags.filter(Boolean).join(' ')
      : String(clip.hashtags || '').trim();
    const finalDesc = String(description || `${clip.caption || clip.hookText || clip.sourceTitle || 'Reel viral'}\n\n${clipTagsText || '#reels #viral #fyp'}`).trim();
    this._log('info', acc.name, `Subiendo Reel a Facebook Page ${acc.fbPageId}...`);
    const pub = await publishFacebookReel({
      pageId: acc.fbPageId,
      accessToken: acc.fbAccessToken,
      videoPath,
      description: finalDesc,
      fetchImpl: this.fetchImpl
    });

    this.data.publishHistory.unshift({
      id: `fbpub-${Date.now().toString(36)}`,
      accountId: acc.id,
      accountName: acc.name,
      pageId: acc.fbPageId,
      clipId: clip.id,
      filename: clip.filename,
      videoId: pub.videoId,
      postId: pub.postId,
      description: finalDesc.slice(0, 180),
      publishedAt: pub.publishedAt
    });
    if (this.data.publishHistory.length > 100) this.data.publishHistory.length = 100;
    this._saveState();
    this._log('ok', acc.name, `Reel publicado en Facebook (Video ID: ${pub.videoId}).`);
    this.emitState();
    return pub;
  }

  async runCampaignNow(campaignId) {
    if (this._busy) throw new Error('Ya hay una publicación de Facebook Reels en ejecución.');
    if (!this.growth) throw new Error('Fábrica de clips 9:16 no disponible.');
    const camp = this.data.campaigns.find((c) => c.id === campaignId);
    if (!camp) throw new Error('Campaña Facebook no encontrada.');
    const acc = this.store.getAccountRaw(camp.accountId);
    if (!acc || acc.platform !== 'facebook') throw new Error('Cuenta Facebook no encontrada.');

    this._busy = true;
    camp.status = 'running';
    camp.lastError = '';
    this.emitState();

    try {
      const query = camp.topicQuery || `${camp.niche} viral shorts`;
      let items = [];
      if (typeof this.growth.searchYouTubeClips === 'function') {
        items = await this.growth.searchYouTubeClips(query, { shortOnly: true, limit: 12 });
      } else if (typeof this.growth.discovery?.searchVideos === 'function') {
        const res = await this.growth.discovery.searchVideos({ keyword: query, shortOnly: true, limit: 12 });
        items = Array.isArray(res?.items) ? res.items : [];
      } else {
        throw new Error('Servicio de búsqueda YouTube no disponible para Facebook Reels.');
      }
      const usedUrls = new Set(this.data.publishHistory.map((p) => p.sourceUrl).filter(Boolean));
      const candidate = items.find((it) => it.watch_url && !usedUrls.has(it.watch_url)) || items[0];
      if (!candidate?.watch_url) {
        throw new Error(`No se encontraron videos fuente para "${query}".`);
      }

      const aiPack = await generateTikTokClipPackAI({
        sourceTitle: candidate.title || query,
        niche: camp.niche,
        targetHandle: acc.name,
        aiTone: 'viral'
      }).catch(() => ({
        hookText: 'MIRA HASTA EL FINAL',
        caption: `${candidate.title || 'Increíble momento'} — Síguenos para más`,
        hashtags: ['#reels', `#${camp.niche}`, '#viral', '#fyp']
      }));
      const aiHook = aiPack.hookText || aiPack.hook || 'NO TE PIERDAS ESTO';
      const aiTagsArr = Array.isArray(aiPack.hashtags)
        ? aiPack.hashtags.filter(Boolean)
        : String(aiPack.hashtags || '#reels #viral').split(/\s+/).filter(Boolean);
      const aiTagsText = aiTagsArr.join(' ') || '#reels #viral';

      this._log('info', camp.name, `Renderizando Reel 9:16 desde YouTube: ${(candidate.title || '').slice(0, 60)}...`);
      const rendered = await new Promise((resolve, reject) => {
        let settled = false;
        let jobId = null;
        const earlyUpdates = new Map();
        const cleanup = () => {
          clearTimeout(timeoutId);
          this.growth.off('growth_clip_job', onUpdate);
        };
        const finish = (err, clip) => {
          if (settled) return;
          settled = true;
          cleanup();
          if (err) reject(err);
          else resolve(clip);
        };
        const handleUpdate = (u) => {
          if (!u) return;
          if (u.status === 'ready') finish(null, u.clip);
          else if (u.status === 'error') finish(new Error(u.error || 'Error renderizando Reel 9:16'));
        };
        const onUpdate = (u) => {
          if (!u?.id) return;
          if (!jobId) {
            if (u.status === 'ready' || u.status === 'error') earlyUpdates.set(u.id, u);
            return;
          }
          if (u.id !== jobId) return;
          handleUpdate(u);
        };
        const timeoutId = setTimeout(() => {
          finish(new Error('Timeout (300s) esperando renderizado del Reel 9:16'));
        }, 300000);
        if (typeof timeoutId.unref === 'function') timeoutId.unref();

        this.growth.on('growth_clip_job', onUpdate);
        Promise.resolve().then(() => this.growth.startClipRenderJob({
          sourceUrl: candidate.watch_url,
          sourceTitle: candidate.title || '',
          targetHandle: acc.name,
          niche: camp.niche,
          startSec: 0,
          durationSec: camp.clipDurationSec || 22,
          quality: camp.quality || '720p30',
          mode: 'vertical_blur',
          hookText: aiHook,
          caption: aiPack.caption || candidate.title || '',
          hashtags: aiTagsArr,
          progressBar: true,
          antiDuplicate: true,
          loudnorm: true
        })).then((job) => {
          if (settled) return;
          jobId = job?.id || null;
          if (!jobId) {
            finish(new Error('GrowthStudio no devolvió un ID de trabajo válido.'));
            return;
          }
          if (job.status === 'ready') finish(null, job.clip);
          else if (job.status === 'error') finish(new Error(job.error || 'Error renderizando Reel 9:16'));
          else if (earlyUpdates.has(jobId)) handleUpdate(earlyUpdates.get(jobId));
          earlyUpdates.clear();
        }).catch((err) => finish(err));
      });

      const today = localDateKey();
      if (camp.uploadsTodayDate !== today) {
        camp.uploadsTodayDate = today;
        camp.uploadsToday = 0;
      }
      let pubRes = { status: 'rendered_only' };
      if (camp.autoPublish && acc.fbPageId && acc.fbAccessToken && rendered?.id) {
        pubRes = await this.uploadClipToFacebook(rendered.id, {
          accountId: acc.id,
          description: `${aiPack.caption || candidate.title || ''}\n\n${aiTagsText}`
        });
        if (this.data.publishHistory[0]) {
          this.data.publishHistory[0].sourceUrl = candidate.watch_url;
        }
        camp.uploadsToday += 1;
        camp.totalPublished = (camp.totalPublished || 0) + 1;
      } else {
        camp.uploadsToday += 1;
        this._log('warn', camp.name, 'Reel 9:16 listo en galería (configura Page ID + Token o activa Auto-Publicar para subir a Facebook).');
      }

      camp.lastRunAt = new Date().toISOString();
      camp.nextRunAt = new Date(Date.now() + (camp.intervalMin || 180) * 60000).toISOString();
      camp.status = camp.enabled ? 'waiting' : 'paused';
      this._saveState();
      this.emitState();
      return { ok: true, clip: rendered, publish: pubRes };
    } catch (err) {
      camp.lastError = err.message;
      camp.status = camp.enabled ? 'error' : 'paused';
      camp.nextRunAt = new Date(Date.now() + 30 * 60000).toISOString();
      this._saveState();
      this._log('error', camp.name, err.message);
      this.emitState();
      throw err;
    } finally {
      this._busy = false;
    }
  }

  _autopilotTick() {
    if (this._isDestroyed || this._busy) return;
    const now = new Date();
    const hour = now.getHours();
    const today = localDateKey(now);
    const nowMs = now.getTime();

    for (const camp of this.data.campaigns) {
      if (!camp.enabled) continue;
      const inHours = camp.activeStartHour <= camp.activeEndHour
        ? (hour >= camp.activeStartHour && hour <= camp.activeEndHour)
        : (hour >= camp.activeStartHour || hour <= camp.activeEndHour);
      if (!inHours) continue;

      const uploadsToday = camp.uploadsTodayDate === today ? (camp.uploadsToday || 0) : 0;
      if (uploadsToday >= (camp.videosPerDay || 3)) continue;

      const nextMs = Date.parse(camp.nextRunAt || 0) || 0;
      if (nextMs > nowMs) continue;

      this.runCampaignNow(camp.id).catch(() => {});
      break;
    }
  }

  getStateSnapshot() {
    const fbAccounts = (this.store?.listAccountsSafe?.() || []).filter((a) => a.platform === 'facebook');
    const today = localDateKey();
    const publishedToday = this.data.publishHistory.filter((p) => {
      if (!p.publishedAt) return false;
      const d = new Date(p.publishedAt);
      return Number.isFinite(d.getTime()) && localDateKey(d) === today;
    }).length;
    return {
      busy: this._busy,
      metaApp: this.getAppSummary(),
      accounts: fbAccounts,
      campaigns: this.data.campaigns.map((c) => ({ ...c })),
      publishHistory: this.data.publishHistory.slice(0, 40),
      activityLogs: this.data.activityLogs.slice(0, 40),
      summary: {
        accountsCount: fbAccounts.length,
        connectedPages: fbAccounts.filter((a) => a.hasFbToken && a.fbPageId).length,
        activeAutopilots: this.data.campaigns.filter((c) => c.enabled).length,
        totalFollowers: fbAccounts.reduce((acc, a) => acc + (Number(a.followersCount) || 0), 0),
        publishedToday,
        totalPublished: this.data.publishHistory.length
      }
    };
  }

  emitState() {
    if (!this._isDestroyed) {
      this.emit('facebook_state', this.getStateSnapshot());
    }
  }

  destroy() {
    this._isDestroyed = true;
    this._discoveredCache.clear();
    if (this._schedTimer) {
      clearInterval(this._schedTimer);
      this._schedTimer = null;
    }
    this.removeAllListeners();
  }
}
