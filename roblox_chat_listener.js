import { TikTokLiveConnection, WebcastEvent, ControlEvent } from 'tiktok-live-connector';

const target = String(process.argv[2] || '').trim().replace(/^@+/, '');
if (!target) {
  process.stdout.write(JSON.stringify({ type: 'error', error: 'Falta usuario TikTok destino.' }) + '\n');
  process.exit(1);
}
const connection = new TikTokLiveConnection(target, {
  processInitialData: false,
  enableExtendedGiftInfo: false,
  wsClientOptions: { handshakeTimeout: 12000 },
  webClientOptions: { timeout: { request: 12000 } }
});
let shuttingDown = false;
const shutdown = (code = 0) => {
  if (shuttingDown) return;
  shuttingDown = true;
  try { connection.removeAllListeners(); } catch {}
  try { connection.disconnect(); } catch {}
  process.exit(code);
};
process.on('SIGTERM', () => shutdown(0));
process.on('SIGINT', () => shutdown(0));
process.stdout.on('error', (err) => {
  if (err?.code === 'EPIPE') shutdown(0);
});
process.stdin.resume();
process.stdin.on('end', () => shutdown(0));
process.stdin.on('close', () => shutdown(0));
const send = (value) => {
  if (shuttingDown || !process.stdout.writable) return;
  try {
    process.stdout.write(JSON.stringify(value) + '\n');
  } catch {
    shutdown(0);
  }
};
const userInfo = (data) => {
  const user = data?.user || {};
  const name = user.displayId || user.uniqueId || data?.uniqueId || user.nickname || '';
  return { user: name, nickname: user.nickname || name,
    avatarUrl: user.profilePicture?.urlList?.[0] || user.avatarThumb?.urlList?.[0] || '' };
};
const combos = new Map();
connection.on(WebcastEvent.CHAT, (data) => send({
  type: 'chat', ...userInfo(data), text: String(data?.content ?? data?.comment ?? ''),
  msgId: String(data?.common?.msgId || '')
}));
connection.on(WebcastEvent.LIKE, (data) => send({
  type: 'like', ...userInfo(data), count: Math.max(1, Number(data?.count || data?.likeCount || 1))
}));
connection.on(WebcastEvent.FOLLOW, (data) => send({ type: 'follow', ...userInfo(data) }));
connection.on(WebcastEvent.MEMBER, (data) => send({ type: 'member', ...userInfo(data) }));
connection.on(WebcastEvent.ROOM_USER, (data) => send({
  type: 'viewers', count: Math.max(0, Number(data?.total ?? data?.totalUser ?? data?.viewerCount ?? 0))
}));
connection.on(WebcastEvent.GIFT, (data) => {
  const user = userInfo(data);
  const giftId = String(data?.giftId || data?.gift?.id || '');
  const count = Math.max(1, Number(data?.repeatCount || 1));
  const combo = Boolean(data?.gift?.combo);
  const key = [user.user, giftId, data?.groupId || 'streak'].join(':');
  const previous = combos.get(key) || 0;
  const delta = combo ? (count >= previous ? count - previous : count) : count;
  if (combo && !data?.repeatEnd) {
    combos.set(key, count);
    if (combos.size > 400) combos.delete(combos.keys().next().value);
  } else combos.delete(key);
  if (delta > 0) send({ type: 'gift', ...user, giftId,
    giftName: String(data?.gift?.name || data?.giftName || 'Gift'),
    coins: Math.max(1, Number(data?.gift?.diamondCount || data?.diamondCount || 1)),
    repeatCount: delta });
});
connection.on(ControlEvent.ERROR, (error) => console.error('WebSocket TikTok:', error?.message || 'error'));
connection.on(ControlEvent.DISCONNECTED, () => { send({ type: 'disconnected' }); shutdown(0); });
connection.on(WebcastEvent.STREAM_END, () => { send({ type: 'disconnected' }); shutdown(0); });
try {
  const state = await connection.connect();
  const roomId = String(state?.roomId ?? '').trim();
  if (!roomId) throw new Error('TikTok LIVE no devolvió el identificador de sala.');
  send({ type: 'connected', roomId });
} catch (error) {
  send({ type: 'error', error: String(error?.message || 'Error del conector TikTok').slice(0, 240) });
  shutdown(1);
}
