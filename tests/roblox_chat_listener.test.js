import test from 'node:test';
import assert from 'node:assert/strict';
import { EventEmitter } from 'node:events';
import { WebcastEvent, ControlEvent } from 'tiktok-live-connector';
import { BoundedDeduplicator, createRoomListener } from '../roblox_chat_listener.js';

class MockTikTokConnection extends EventEmitter {
  constructor(target, opts, roomId = '990011') {
    super();
    this.target = target;
    this.opts = opts;
    this.roomId = roomId;
    this.disconnected = false;
  }

  async connect() {
    return { roomId: this.roomId };
  }

  disconnect() {
    this.disconnected = true;
  }
}

test('BoundedDeduplicator enforces TTL expiration and ring-buffer cap', () => {
  let now = 1000;
  const dedup = new BoundedDeduplicator({ maxEntries: 16, ttlMs: 5000, nowFn: () => now });
  assert.equal(dedup.hasOrRecord('chat:1'), false);
  assert.equal(dedup.hasOrRecord('chat:1'), true);

  // After TTL expires, the same key is accepted again.
  now += 6000;
  assert.equal(dedup.hasOrRecord('chat:1'), false);

  for (let i = 0; i < 40; i += 1) {
    dedup.hasOrRecord(`k:${i}`);
  }
  assert.ok(dedup.size <= 16, `expected bounded size <= 16, got ${dedup.size}`);
});

test('createRoomListener deduplicates chat/gifts across reconnects, preserves real combos, and cleans up listeners', async () => {
  const created = [];
  const emitted = [];

  const listener = createRoomListener('@sala_alpha', {
    maxReconnects: 1,
    reconnectDelayMs: 30,
    signApiKey: 'room-alpha-key',
    onEvent: (ev) => emitted.push(ev),
    connectionFactory: (target, opts) => {
      const conn = new MockTikTokConnection(target, opts, `room-${created.length + 1}`);
      created.push(conn);
      return conn;
    }
  });

  await listener.connect();
  assert.equal(created.length, 1);
  assert.equal(created[0].opts.signApiKey, 'room-alpha-key');

  const conn1 = created[0];
  // Chat + duplicate chat
  const chatPayload = {
    user: { uniqueId: 'viewer1', nickname: 'Viewer One' },
    comment: 'hola mundo',
    common: { msgId: 'chat-42' }
  };
  conn1.emit(WebcastEvent.CHAT, chatPayload);
  conn1.emit(WebcastEvent.CHAT, chatPayload);

  // Combo gift progression (2 -> duplicate 2 -> 5 end -> duplicate 5 end)
  conn1.emit(WebcastEvent.GIFT, {
    user: { uniqueId: 'gifter1', nickname: 'Gifter' },
    giftId: '5655',
    gift: { id: '5655', name: 'Rose', diamondCount: 1, combo: true },
    groupId: 'grp-1',
    repeatCount: 2,
    repeatEnd: false
  });
  conn1.emit(WebcastEvent.GIFT, {
    user: { uniqueId: 'gifter1', nickname: 'Gifter' },
    giftId: '5655',
    gift: { id: '5655', name: 'Rose', diamondCount: 1, combo: true },
    groupId: 'grp-1',
    repeatCount: 2,
    repeatEnd: false
  });

  // Simulate abrupt socket drop -> automatic reconnect
  conn1.emit(ControlEvent.DISCONNECTED);
  assert.equal(conn1.disconnected, true);
  assert.equal(conn1.listenerCount(WebcastEvent.CHAT), 0, 'old connection listeners must be cleaned');
  assert.equal(conn1.listenerCount(WebcastEvent.GIFT), 0, 'old connection gift listeners must be cleaned');

  // Wait for reconnect timer
  await new Promise((r) => setTimeout(r, 90));
  assert.equal(created.length, 2, 'should have reconnected once');

  const conn2 = created[1];
  // Replayed chat & gift step after reconnect must be dropped (0 duplicates)
  conn2.emit(WebcastEvent.CHAT, chatPayload);
  conn2.emit(WebcastEvent.GIFT, {
    user: { uniqueId: 'gifter1', nickname: 'Gifter' },
    giftId: '5655',
    gift: { id: '5655', name: 'Rose', diamondCount: 1, combo: true },
    groupId: 'grp-1',
    repeatCount: 2,
    repeatEnd: false
  });
  // Real combo continuation (repeatCount 5 -> delta 3) must pass
  conn2.emit(WebcastEvent.GIFT, {
    user: { uniqueId: 'gifter1', nickname: 'Gifter' },
    giftId: '5655',
    gift: { id: '5655', name: 'Rose', diamondCount: 1, combo: true },
    groupId: 'grp-1',
    repeatCount: 5,
    repeatEnd: true
  });

  listener.stop('test_done');
  assert.equal(conn2.disconnected, true);
  assert.equal(conn2.listenerCount(WebcastEvent.CHAT), 0);

  const chats = emitted.filter((e) => e.type === 'chat');
  const gifts = emitted.filter((e) => e.type === 'gift');
  const reconnects = emitted.filter((e) => e.type === 'reconnecting');

  assert.equal(chats.length, 1, 'chat must be delivered exactly once across reconnect');
  assert.equal(reconnects.length, 1, 'reconnecting event must be emitted');
  assert.equal(gifts.length, 2, 'combo gift should deliver initial 2 and delta 3');
  assert.equal(gifts[0].repeatCount, 2);
  assert.equal(gifts[1].repeatCount, 3);
});

test('two concurrent rooms stay isolated with independent signApiKey and deduplicators', async () => {
  const seenOpts = [];
  const eventsA = [];
  const eventsB = [];

  const roomA = createRoomListener('room_a', {
    signApiKey: 'key-A',
    onEvent: (e) => eventsA.push(e),
    connectionFactory: (t, opts) => {
      seenOpts.push({ t, key: opts.signApiKey });
      return new MockTikTokConnection(t, opts, '1001');
    }
  });
  const roomB = createRoomListener('room_b', {
    signApiKey: 'key-B',
    onEvent: (e) => eventsB.push(e),
    connectionFactory: (t, opts) => {
      seenOpts.push({ t, key: opts.signApiKey });
      return new MockTikTokConnection(t, opts, '2002');
    }
  });

  const { connection: cA } = await roomA.connect();
  const { connection: cB } = await roomB.connect();

  // Same msgId in two different rooms must not cross-suppress.
  cA.emit(WebcastEvent.CHAT, { user: { uniqueId: 'u1' }, comment: 'hi A', common: { msgId: 'same-1' } });
  cB.emit(WebcastEvent.CHAT, { user: { uniqueId: 'u2' }, comment: 'hi B', common: { msgId: 'same-1' } });

  roomA.stop('done');
  roomB.stop('done');

  assert.deepEqual(seenOpts, [
    { t: 'room_a', key: 'key-A' },
    { t: 'room_b', key: 'key-B' }
  ]);
  assert.equal(eventsA.filter((e) => e.type === 'chat').length, 1);
  assert.equal(eventsB.filter((e) => e.type === 'chat').length, 1);
});
