import { pathToFileURL } from 'node:url';
import { TikTokLiveConnection, WebcastEvent, ControlEvent } from 'tiktok-live-connector';

/**
 * Bounded TTL + ring-buffer deduplicator per room.
 * Prevents duplicate chat/gift delivery across reconnects without unbounded memory growth.
 */
export class BoundedDeduplicator {
  constructor({ maxEntries = 2000, ttlMs = 120_000, nowFn = () => Date.now() } = {}) {
    this.maxEntries = Math.max(16, Number(maxEntries) || 2000);
    this.ttlMs = Math.max(1000, Number(ttlMs) || 120_000);
    this.nowFn = nowFn;
    this.seen = new Map();
  }

  hasOrRecord(key) {
    if (!key) return false;
    const now = this.nowFn();
    const prev = this.seen.get(key);
    if (prev !== undefined && now - prev < this.ttlMs) {
      return true;
    }
    if (prev !== undefined) {
      this.seen.delete(key);
    }
    this.seen.set(key, now);
    if (this.seen.size > this.maxEntries) {
      // Prune expired first, then oldest insertion (ring-buffer eviction).
      for (const [k, ts] of this.seen) {
        if (now - ts >= this.ttlMs || this.seen.size > this.maxEntries) {
          this.seen.delete(k);
        }
        if (this.seen.size <= this.maxEntries) break;
      }
    }
    return false;
  }

  get size() {
    return this.seen.size;
  }
}

export function extractUserInfo(data) {
  const user = data?.user || {};
  const name = user.displayId || user.uniqueId || data?.uniqueId || user.nickname || '';
  return {
    user: name,
    nickname: user.nickname || name,
    avatarUrl: user.profilePicture?.urlList?.[0] || user.avatarThumb?.urlList?.[0] || ''
  };
}

/**
 * Create an isolated, deduplicated, reconnect-capable TikTok LIVE room listener.
 * Never mutates global signer configuration; all credentials/options stay scoped to the instance.
 */
export function createRoomListener(target, options = {}) {
  const cleanTarget = String(target || '').trim().replace(/^@+/, '');
  const send = typeof options.onEvent === 'function' ? options.onEvent : () => {};
  const onLogError = typeof options.onErrorLog === 'function'
    ? options.onErrorLog
    : (msg) => console.error(msg);
  const maxReconnects = Math.max(0, Number(options.maxReconnects ?? 0));
  const reconnectDelayMs = Math.max(20, Number(options.reconnectDelayMs ?? 1500));
  const dedup = new BoundedDeduplicator({
    maxEntries: options.dedupMaxEntries ?? 2000,
    ttlMs: options.dedupTtlMs ?? 120_000,
    nowFn: options.nowFn
  });
  const combos = new Map();

  // Per-room isolated connection options (never mutate global SignConfig).
  const perRoomOptions = {
    processInitialData: false,
    enableExtendedGiftInfo: false,
    wsClientOptions: { handshakeTimeout: 12000 },
    webClientOptions: { timeout: { request: 12000 } },
    ...(options.signApiKey ? { signApiKey: options.signApiKey } : {}),
    ...(options.connectionOptions || {})
  };

  const connectionFactory = typeof options.connectionFactory === 'function'
    ? options.connectionFactory
    : (t, opts) => new TikTokLiveConnection(t, opts);

  let activeConnection = null;
  let shuttingDown = false;
  let reconnectTimer = null;
  let reconnectAttempts = 0;

  const detachConnection = (conn) => {
    if (!conn) return;
    try { conn.removeAllListeners(); } catch {}
    try { conn.disconnect(); } catch {}
  };

  const stop = (reason = 'manual') => {
    if (shuttingDown) return;
    shuttingDown = true;
    if (reconnectTimer) {
      clearTimeout(reconnectTimer);
      reconnectTimer = null;
    }
    detachConnection(activeConnection);
    activeConnection = null;
    if (typeof options.onShutdown === 'function') {
      options.onShutdown(reason);
    }
  };

  const bindEvents = (conn) => {
    const msgIdOf = (data) => String(data?.common?.msgId || data?.msgId || '').trim();

    conn.on(WebcastEvent.CHAT, (data) => {
      if (conn !== activeConnection || shuttingDown) return;
      const msgId = msgIdOf(data);
      if (msgId && dedup.hasOrRecord(`chat:${msgId}`)) return;
      send({
        type: 'chat',
        ...extractUserInfo(data),
        text: String(data?.content ?? data?.comment ?? ''),
        msgId
      });
    });

    conn.on(WebcastEvent.LIKE, (data) => {
      if (conn !== activeConnection || shuttingDown) return;
      const msgId = msgIdOf(data);
      if (msgId && dedup.hasOrRecord(`like:${msgId}`)) return;
      send({
        type: 'like',
        ...extractUserInfo(data),
        count: Math.max(1, Number(data?.count || data?.likeCount || 1)),
        msgId
      });
    });

    conn.on(WebcastEvent.FOLLOW, (data) => {
      if (conn !== activeConnection || shuttingDown) return;
      const msgId = msgIdOf(data);
      if (msgId && dedup.hasOrRecord(`follow:${msgId}`)) return;
      send({ type: 'follow', ...extractUserInfo(data), msgId });
    });

    conn.on(WebcastEvent.MEMBER, (data) => {
      if (conn !== activeConnection || shuttingDown) return;
      const msgId = msgIdOf(data);
      if (msgId && dedup.hasOrRecord(`member:${msgId}`)) return;
      send({ type: 'member', ...extractUserInfo(data), msgId });
    });

    conn.on(WebcastEvent.ROOM_USER, (data) => {
      if (conn !== activeConnection || shuttingDown) return;
      send({
        type: 'viewers',
        count: Math.max(0, Number(data?.total ?? data?.totalUser ?? data?.viewerCount ?? 0))
      });
    });

    conn.on(WebcastEvent.GIFT, (data) => {
      if (conn !== activeConnection || shuttingDown) return;
      const user = extractUserInfo(data);
      const giftId = String(data?.giftId || data?.gift?.id || '');
      const count = Math.max(1, Number(data?.repeatCount || 1));
      const combo = Boolean(data?.gift?.combo || data?.giftType === 1);
      const repeatEnd = Boolean(data?.repeatEnd);
      const groupId = String(data?.groupId || 'streak');
      const msgId = msgIdOf(data);

      // Deduplicate identical gift/combo frame (by msgId or deterministic combo tuple).
      const dedupKey = msgId
        ? `gift:msg:${msgId}`
        : `gift:${user.user}:${giftId}:${groupId}:${count}:${repeatEnd ? 'end' : 'step'}`;
      if (dedup.hasOrRecord(dedupKey)) return;

      const comboKey = [user.user, giftId, groupId].join(':');
      const previous = combos.get(comboKey) || 0;
      let delta;
      if (combo) {
        if (count < previous) {
          // Stale out-of-order combo packet after reconnect; ignore.
          return;
        }
        delta = count - previous;
      } else {
        delta = count;
      }

      if (combo && !repeatEnd) {
        combos.set(comboKey, count);
        if (combos.size > 400) combos.delete(combos.keys().next().value);
      } else {
        combos.delete(comboKey);
      }

      if (delta > 0) {
        send({
          type: 'gift',
          ...user,
          giftId,
          giftName: String(data?.gift?.name || data?.giftName || 'Gift'),
          coins: Math.max(1, Number(data?.gift?.diamondCount || data?.diamondCount || 1)),
          repeatCount: delta,
          msgId
        });
      }
    });

    conn.on(ControlEvent.ERROR, (error) => {
      if (conn !== activeConnection || shuttingDown) return;
      onLogError(`WebSocket TikTok (${cleanTarget}): ${error?.message || 'error'}`);
    });

    const handleDisconnect = (reason) => {
      if (conn !== activeConnection || shuttingDown) return;
      detachConnection(conn);
      activeConnection = null;
      if (reason !== 'stream_end' && reconnectAttempts < maxReconnects) {
        reconnectAttempts += 1;
        send({ type: 'reconnecting', attempt: reconnectAttempts, reason });
        reconnectTimer = setTimeout(() => {
          reconnectTimer = null;
          if (!shuttingDown) {
            connect().catch((err) => {
              send({
                type: 'error',
                error: String(err?.message || 'Error reconectando TikTok').slice(0, 240)
              });
              send({ type: 'disconnected', reason: 'reconnect_failed' });
              stop('reconnect_failed');
            });
          }
        }, reconnectDelayMs);
        return;
      }
      send({ type: 'disconnected', reason });
      stop(reason);
    };

    conn.on(ControlEvent.DISCONNECTED, () => handleDisconnect('disconnected'));
    conn.on(WebcastEvent.STREAM_END, () => handleDisconnect('stream_end'));
  };

  const connect = async () => {
    if (!cleanTarget) {
      throw new Error('Falta usuario TikTok destino.');
    }
    if (shuttingDown) {
      throw new Error('Listener detenido.');
    }
    if (activeConnection) {
      detachConnection(activeConnection);
      activeConnection = null;
    }
    const conn = connectionFactory(cleanTarget, perRoomOptions);
    activeConnection = conn;
    bindEvents(conn);
    const state = await conn.connect();
    const roomId = String(state?.roomId ?? '').trim();
    if (!roomId) {
      detachConnection(conn);
      activeConnection = null;
      throw new Error('TikTok LIVE no devolvió el identificador de sala.');
    }
    reconnectAttempts = 0;
    send({ type: 'connected', roomId });
    return { roomId, connection: conn };
  };

  return {
    connect,
    stop,
    getActiveConnection: () => activeConnection,
    getDedupSize: () => dedup.size
  };
}

// CLI entrypoint (when spawned directly by p9x-server / routes_interactive.rs).
const isMain = process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href;
if (isMain) {
  const target = String(process.argv[2] || '').trim().replace(/^@+/, '');
  if (!target) {
    process.stdout.write(JSON.stringify({ type: 'error', error: 'Falta usuario TikTok destino.' }) + '\n');
    process.exit(1);
  }

  let exited = false;
  const exitOnce = (code = 0) => {
    if (exited) return;
    exited = true;
    process.exit(code);
  };

  const sendLine = (value) => {
    if (exited || !process.stdout.writable) return;
    try {
      process.stdout.write(JSON.stringify(value) + '\n');
    } catch {
      listener.stop('stdout_error');
      exitOnce(0);
    }
  };

  const listener = createRoomListener(target, {
    maxReconnects: Number(process.env.P9X_CHAT_MAX_RECONNECTS || 0),
    reconnectDelayMs: Number(process.env.P9X_CHAT_RECONNECT_DELAY_MS || 1500),
    signApiKey: process.env.P9X_ROOM_SIGN_API_KEY || undefined,
    onEvent: sendLine,
    onShutdown: (reason) => exitOnce(reason === 'error' || reason === 'reconnect_failed' ? 1 : 0)
  });

  process.on('SIGTERM', () => { listener.stop('sigterm'); exitOnce(0); });
  process.on('SIGINT', () => { listener.stop('sigint'); exitOnce(0); });
  process.stdout.on('error', (err) => {
    if (err?.code === 'EPIPE') {
      listener.stop('epipe');
      exitOnce(0);
    }
  });
  process.stdin.resume();
  process.stdin.on('end', () => { listener.stop('stdin_end'); exitOnce(0); });
  process.stdin.on('close', () => { listener.stop('stdin_close'); exitOnce(0); });

  listener.connect().catch((error) => {
    sendLine({ type: 'error', error: String(error?.message || 'Error del conector TikTok').slice(0, 240) });
    listener.stop('error');
    exitOnce(1);
  });
}
