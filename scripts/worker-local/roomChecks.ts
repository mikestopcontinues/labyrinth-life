import assert from 'node:assert/strict';
import * as v from 'valibot';
import {
  closeWsAndWait,
  nextWsMessage,
  parseJsonString,
  roomEventsListSchema,
  roomJoinResponseSchema,
  roomSnapshotSchema,
  sendWsUpgradeRequest,
  waitForRoomAfterWsClose,
  wsAuthOkFrameSchema,
  wsErrorFrameSchema,
  wsFrameSchema,
  wsSeatJoinedFrameSchema,
} from './helpers';

export async function runRoomCoreChecks(args: {
  readonly baseUrl: string;
  readonly port: number;
  readonly logs: readonly string[];
}): Promise<void> {
  const { baseUrl, port, logs } = args;

  // 9. Durable Object GameRoom: per-seat Bearer-token auth + SQLite RPC + 2 concurrent WebSockets + pagination + bounds
  const missingRoom = await fetch(`${baseUrl}/api/rooms/smoke-room`);
  assert.equal(missingRoom.status, 404);

  const initRoom = await fetch(`${baseUrl}/api/rooms/smoke-room`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ seed: 'room-seed-1', maxPlayers: 2 }),
  });
  assert.equal(initRoom.status, 201);
  const roomSnap0 = v.parse(roomSnapshotSchema, await initRoom.json());
  assert.equal(roomSnap0.roomId, 'smoke-room');
  assert.equal(roomSnap0.actionSeq, 0);

  const dupInit = await fetch(`${baseUrl}/api/rooms/smoke-room`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ seed: 'room-seed-1', maxPlayers: 2 }),
  });
  assert.equal(dupInit.status, 409);

  const join1 = await fetch(`${baseUrl}/api/rooms/smoke-room/events`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ type: 'join', playerName: 'Mike' }),
  });
  assert.equal(join1.status, 200);
  assert.equal(join1.headers.get('cache-control'), 'no-store');
  const seat0Auth = v.parse(roomJoinResponseSchema, await join1.json());
  assert.equal(seat0Auth.seatIndex, 0);
  assert.equal(seat0Auth.snapshot.seats.length, 1);

  const dupJoin = await fetch(`${baseUrl}/api/rooms/smoke-room/events`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ type: 'join', playerName: '  Mike  ' }),
  });
  assert.equal(dupJoin.status, 409);

  const longNameJoin = await fetch(`${baseUrl}/api/rooms/smoke-room/events`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ type: 'join', playerName: 'A'.repeat(65) }),
  });
  assert.equal(longNameJoin.status, 400);

  const join2 = await fetch(`${baseUrl}/api/rooms/smoke-room/events`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ type: 'join', playerName: 'Aria' }),
  });
  assert.equal(join2.status, 200);
  assert.equal(join2.headers.get('cache-control'), 'no-store');
  const seat1Auth = v.parse(roomJoinResponseSchema, await join2.json());
  assert.equal(seat1Auth.seatIndex, 1);
  assert.notEqual(seat1Auth.seatToken, seat0Auth.seatToken);

  const joinFull = await fetch(`${baseUrl}/api/rooms/smoke-room/events`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ type: 'join', playerName: 'Extra' }),
  });
  assert.equal(joinFull.status, 409);

  // Zero token leakage on GET /api/rooms/:id
  const snapTextBeforeWs = await (await fetch(`${baseUrl}/api/rooms/smoke-room`)).text();
  assert.ok(!snapTextBeforeWs.includes(seat0Auth.seatToken), 'seat0 token leaked in room snapshot');
  assert.ok(!snapTextBeforeWs.includes(seat1Auth.seatToken), 'seat1 token leaked in room snapshot');

  // Reject seat tokens in WS URL query parameters & bad pre-auth headers, accept valid pre-auth
  const queryTokenWsRes = await sendWsUpgradeRequest(
    port,
    `/api/rooms/smoke-room/ws?token=${encodeURIComponent(seat0Auth.seatToken)}`,
  );
  assert.equal(queryTokenWsRes.status, 400);
  assert.equal(queryTokenWsRes.upgraded, false);

  const badPreAuthHeaderRes = await sendWsUpgradeRequest(port, '/api/rooms/smoke-room/ws', {
    Authorization: 'Bearer not-a-valid-token',
  });
  assert.equal(badPreAuthHeaderRes.status, 401);
  assert.equal(badPreAuthHeaderRes.upgraded, false);

  const wrongPreAuthTokenRes = await sendWsUpgradeRequest(port, '/api/rooms/smoke-room/ws', {
    Authorization: `Bearer ${seat1Auth.seatToken}`,
    'X-Seat-Index': '0',
  });
  assert.equal(wrongPreAuthTokenRes.status, 403);
  assert.equal(wrongPreAuthTokenRes.upgraded, false);

  const validPreAuthRes = await sendWsUpgradeRequest(port, '/api/rooms/smoke-room/ws', {
    Authorization: `Bearer ${seat0Auth.seatToken}`,
    'X-Seat-Index': '0',
  });
  assert.equal(validPreAuthRes.status, 101);
  assert.equal(validPreAuthRes.upgraded, true);

  // HTTP auth matrix for submit-action, leave, reconnect (401 missing, 403 wrong seat / forged / unknown seat)
  const authMatrixEvents = [
    { type: 'submit-action', seatIndex: 0, action: { type: 'step-move' } },
    { type: 'leave', seatIndex: 0 },
    { type: 'reconnect', seatIndex: 0 },
  ] as const;
  const authMatrixResults = await Promise.all(
    authMatrixEvents.map(async (evt) => {
      const body = JSON.stringify(evt);
      const [noAuth, wrongSeatToken, forgedToken] = await Promise.all([
        fetch(`${baseUrl}/api/rooms/smoke-room/events`, {
          method: 'POST',
          headers: { 'Content-Type': 'application/json' },
          body,
        }),
        fetch(`${baseUrl}/api/rooms/smoke-room/events`, {
          method: 'POST',
          headers: {
            'Content-Type': 'application/json',
            Authorization: `Bearer ${seat1Auth.seatToken}`,
          },
          body,
        }),
        fetch(`${baseUrl}/api/rooms/smoke-room/events`, {
          method: 'POST',
          headers: {
            'Content-Type': 'application/json',
            Authorization: 'Bearer forged-token-0000000000000000000000000000000',
          },
          body,
        }),
      ]);
      return { eventType: evt.type, noAuth, wrongSeatToken, forgedToken };
    }),
  );
  for (const { eventType, noAuth, wrongSeatToken, forgedToken } of authMatrixResults) {
    assert.equal(noAuth.status, 401, `Expected 401 without Authorization for ${eventType}`);
    assert.equal(wrongSeatToken.status, 403, `Expected 403 for cross-seat token on ${eventType}`);
    assert.equal(forgedToken.status, 403, `Expected 403 for forged token on ${eventType}`);
  }

  // Unknown seat with wrong/other-seat token must return 403 (do not leak seat existence)
  const unknownSeatWithTokenRes = await fetch(`${baseUrl}/api/rooms/smoke-room/events`, {
    method: 'POST',
    headers: {
      'Content-Type': 'application/json',
      Authorization: `Bearer ${seat0Auth.seatToken}`,
    },
    body: JSON.stringify({
      type: 'submit-action',
      seatIndex: 9,
      action: { type: 'step-move' },
    }),
  });
  assert.equal(unknownSeatWithTokenRes.status, 403);

  // Authenticated leave + reconnect succeed with HTTP 200
  const leaveOk = await fetch(`${baseUrl}/api/rooms/smoke-room/events`, {
    method: 'POST',
    headers: {
      'Content-Type': 'application/json',
      Authorization: `Bearer ${seat1Auth.seatToken}`,
    },
    body: JSON.stringify({ type: 'leave', seatIndex: 1 }),
  });
  assert.equal(leaveOk.status, 200);

  const reconnectOk = await fetch(`${baseUrl}/api/rooms/smoke-room/events`, {
    method: 'POST',
    headers: {
      'Content-Type': 'application/json',
      Authorization: `Bearer ${seat1Auth.seatToken}`,
    },
    body: JSON.stringify({ type: 'reconnect', seatIndex: 1 }),
  });
  assert.equal(reconnectOk.status, 200);

  // Attach 2 concurrent WebSocket clients (both start as read-only spectators)
  const ws1 = new WebSocket(`ws://127.0.0.1:${String(port)}/api/rooms/smoke-room/ws`);
  const ws1InitPromise = nextWsMessage(ws1);
  const ws2 = new WebSocket(`ws://127.0.0.1:${String(port)}/api/rooms/smoke-room/ws`);
  const ws2InitPromise = nextWsMessage(ws2);
  const [ws1InitRaw, ws2InitRaw] = await Promise.all([ws1InitPromise, ws2InitPromise]);

  assert.ok(!ws1InitRaw.includes(seat0Auth.seatToken), 'seat0 token leaked in WS init');
  assert.ok(!ws1InitRaw.includes(seat1Auth.seatToken), 'seat1 token leaked in WS init');
  const firstFrame1 = parseJsonString(wsFrameSchema, ws1InitRaw);
  const firstFrame2 = parseJsonString(wsFrameSchema, ws2InitRaw);
  assert.equal(firstFrame1.type, 'room-snapshot');
  assert.equal(firstFrame1.snapshot.seats.length, 2);
  assert.equal(firstFrame1.snapshot.actionSeq, 0);
  assert.equal(firstFrame2.type, 'room-snapshot');
  assert.equal(firstFrame2.snapshot.seats.length, 2);
  assert.equal(firstFrame2.snapshot.actionSeq, 0);

  // Spectator socket (ws2) attempting submit-action gets 401 room-error
  const spectatorActionPromise = nextWsMessage(ws2);
  ws2.send(
    JSON.stringify({
      type: 'submit-action',
      seatIndex: 0,
      action: { type: 'step-move' },
    }),
  );
  const spectatorErr = parseJsonString(wsErrorFrameSchema, await spectatorActionPromise);
  assert.equal(spectatorErr.status, 401);

  // ws1 bad auth fails with 403 room-error and does NOT grant seat access
  const ws1BadAuthPromise = nextWsMessage(ws1);
  ws1.send(
    JSON.stringify({
      type: 'auth',
      seatIndex: 0,
      seatToken: 'wrong-seat-token-value',
    }),
  );
  const ws1BadAuth = parseJsonString(wsErrorFrameSchema, await ws1BadAuthPromise);
  assert.equal(ws1BadAuth.status, 403);

  // ws1 valid auth upgrades socket to seat 0 with private auth-ok reply
  const ws1AuthOkPromise = nextWsMessage(ws1);
  ws1.send(
    JSON.stringify({
      type: 'auth',
      seatIndex: 0,
      seatToken: seat0Auth.seatToken,
    }),
  );
  const ws1AuthOkRaw = await ws1AuthOkPromise;
  assert.ok(!ws1AuthOkRaw.includes(seat0Auth.seatToken), 'auth-ok should not echo seatToken');
  const ws1AuthOk = parseJsonString(wsAuthOkFrameSchema, ws1AuthOkRaw);
  assert.equal(ws1AuthOk.seatIndex, 0);
  assert.equal(ws1AuthOk.snapshot.actionSeq, 0);

  // Cross-seat action from ws1 (seat 0 attempting seat 1) rejected with 403 room-error
  const ws1CrossSeatPromise = nextWsMessage(ws1);
  ws1.send(
    JSON.stringify({
      type: 'submit-action',
      seatIndex: 1,
      action: { type: 'step-move' },
    }),
  );
  const ws1CrossSeatErr = parseJsonString(wsErrorFrameSchema, await ws1CrossSeatPromise);
  assert.equal(ws1CrossSeatErr.status, 403);

  // Event #1 submitted by authenticated seat 0 via ws1 broadcasts room-snapshot to BOTH ws1 and spectator ws2
  const ws1Broadcast1 = nextWsMessage(ws1);
  const ws2Broadcast1 = nextWsMessage(ws2);
  ws1.send(
    JSON.stringify({
      type: 'submit-action',
      seatIndex: 0,
      action: { type: 'step-move' },
    }),
  );
  const [b1Raw, b2Raw] = await Promise.all([ws1Broadcast1, ws2Broadcast1]);
  assert.ok(!b1Raw.includes(seat0Auth.seatToken) && !b1Raw.includes(seat1Auth.seatToken));
  assert.ok(!b2Raw.includes(seat0Auth.seatToken) && !b2Raw.includes(seat1Auth.seatToken));
  const broadcastFrame1 = parseJsonString(wsFrameSchema, b1Raw);
  const broadcastFrame2 = parseJsonString(wsFrameSchema, b2Raw);
  assert.equal(broadcastFrame1.type, 'room-snapshot');
  assert.equal(broadcastFrame1.snapshot.actionSeq, 1);
  assert.equal(broadcastFrame2.type, 'room-snapshot');
  assert.equal(broadcastFrame2.snapshot.actionSeq, 1);

  const persistedAfter1Res = await fetch(`${baseUrl}/api/rooms/smoke-room`);
  assert.equal(persistedAfter1Res.status, 200);
  const persistedAfter1 = v.parse(roomSnapshotSchema, await persistedAfter1Res.json());
  assert.equal(persistedAfter1.actionSeq, 1);

  // Event #2 submitted via authenticated HTTP POST /api/rooms/:id/events (seat 1) broadcasts to BOTH ws1 and ws2
  const ws1Broadcast2 = nextWsMessage(ws1);
  const ws2Broadcast2 = nextWsMessage(ws2);
  const httpActionRes = await fetch(`${baseUrl}/api/rooms/smoke-room/events`, {
    method: 'POST',
    headers: {
      'Content-Type': 'application/json',
      Authorization: `Bearer ${seat1Auth.seatToken}`,
    },
    body: JSON.stringify({
      type: 'submit-action',
      seatIndex: 1,
      action: { type: 'end-turn', turn: 2 },
    }),
  });
  assert.equal(httpActionRes.status, 200);
  const httpActionSnap = v.parse(roomSnapshotSchema, await httpActionRes.json());
  assert.equal(httpActionSnap.actionSeq, 2);

  const [httpB1Raw, httpB2Raw] = await Promise.all([ws1Broadcast2, ws2Broadcast2]);
  assert.ok(!httpB1Raw.includes(seat0Auth.seatToken) && !httpB1Raw.includes(seat1Auth.seatToken));
  assert.ok(!httpB2Raw.includes(seat0Auth.seatToken) && !httpB2Raw.includes(seat1Auth.seatToken));
  const httpBroadcast1 = parseJsonString(wsFrameSchema, httpB1Raw);
  const httpBroadcast2 = parseJsonString(wsFrameSchema, httpB2Raw);
  assert.equal(httpBroadcast1.type, 'room-snapshot');
  assert.equal(httpBroadcast1.snapshot.actionSeq, 2);
  assert.equal(httpBroadcast2.type, 'room-snapshot');
  assert.equal(httpBroadcast2.snapshot.actionSeq, 2);

  // Oversized WebSocket frame (>16 KiB) must be rejected with status 413 before WASM/SQLite
  const oversizeWsPromise = nextWsMessage(ws1);
  ws1.send('x'.repeat(16 * 1024 + 64));
  const oversizeWsFrame = parseJsonString(wsErrorFrameSchema, await oversizeWsPromise);
  assert.equal(oversizeWsFrame.status, 413);

  // Malformed JSON over WebSocket must be rejected cleanly with status 400
  const badJsonWsPromise = nextWsMessage(ws1);
  ws1.send('{malformed-json');
  const badJsonWsFrame = parseJsonString(wsErrorFrameSchema, await badJsonWsPromise);
  assert.equal(badJsonWsFrame.status, 400);

  // Close ws1 with no close code (1005) and ws2 with 1000; webSocketClose must not throw TypeError
  await Promise.all([closeWsAndWait(ws1), closeWsAndWait(ws2, 1000, 'done')]);
  await waitForRoomAfterWsClose(baseUrl, 'smoke-room', [ws1, ws2], 2);

  // WebSocket join flow in a fresh room (private seat-joined to joiner, token-free room-snapshot to spectator)
  const initWsRoom = await fetch(`${baseUrl}/api/rooms/ws-join-room`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ seed: 'ws-join-seed', maxPlayers: 2 }),
  });
  assert.equal(initWsRoom.status, 201);

  const wsJoiner = new WebSocket(`ws://127.0.0.1:${String(port)}/api/rooms/ws-join-room/ws`);
  const wsSpec = new WebSocket(`ws://127.0.0.1:${String(port)}/api/rooms/ws-join-room/ws`);
  await Promise.all([nextWsMessage(wsJoiner), nextWsMessage(wsSpec)]);

  const joinerReplyPromise = nextWsMessage(wsJoiner);
  const specJoinBroadcastPromise = nextWsMessage(wsSpec);
  wsJoiner.send(JSON.stringify({ type: 'join', playerName: 'Nova' }));
  const [joinerReplyRaw, specJoinBroadcastRaw] = await Promise.all([
    joinerReplyPromise,
    specJoinBroadcastPromise,
  ]);
  const joinerReply = parseJsonString(wsSeatJoinedFrameSchema, joinerReplyRaw);
  assert.equal(joinerReply.seatIndex, 0);
  assert.equal(joinerReply.snapshot.seats.length, 1);
  assert.ok(
    !specJoinBroadcastRaw.includes(joinerReply.seatToken),
    'WS join leaked seatToken to spectator broadcast',
  );
  const specJoinFrame = parseJsonString(wsFrameSchema, specJoinBroadcastRaw);
  assert.equal(specJoinFrame.type, 'room-snapshot');
  assert.equal(specJoinFrame.snapshot.seats.length, 1);

  // Already-bound socket cannot join a second seat (409)
  const dupWsJoinPromise = nextWsMessage(wsJoiner);
  wsJoiner.send(JSON.stringify({ type: 'join', playerName: 'SecondSeat' }));
  const dupWsJoinErr = parseJsonString(wsErrorFrameSchema, await dupWsJoinPromise);
  assert.equal(dupWsJoinErr.status, 409);

  // Bound WS joiner can immediately submit-action for seat 0
  const wsJoinAct1 = nextWsMessage(wsJoiner);
  const wsSpecAct1 = nextWsMessage(wsSpec);
  wsJoiner.send(
    JSON.stringify({
      type: 'submit-action',
      seatIndex: 0,
      action: { type: 'step-move' },
    }),
  );
  const [wsJoinAct1Raw, wsSpecAct1Raw] = await Promise.all([wsJoinAct1, wsSpecAct1]);
  assert.equal(parseJsonString(wsFrameSchema, wsJoinAct1Raw).snapshot.actionSeq, 1);
  assert.equal(parseJsonString(wsFrameSchema, wsSpecAct1Raw).snapshot.actionSeq, 1);
  await Promise.all([closeWsAndWait(wsJoiner, 1000, 'done'), closeWsAndWait(wsSpec, 1000, 'done')]);
  await waitForRoomAfterWsClose(baseUrl, 'ws-join-room', [wsJoiner, wsSpec], 1);

  const combinedLogs = logs.join('');
  assert.ok(
    !combinedLogs.includes('Invalid WebSocket close code'),
    `Unexpected WebSocket close error in workerd logs:\n${combinedLogs}`,
  );
  assert.ok(
    !combinedLogs.includes(seat0Auth.seatToken) &&
      !combinedLogs.includes(seat1Auth.seatToken) &&
      !combinedLogs.includes(joinerReply.seatToken),
    'Seat token leaked into workerd logs',
  );

  // Room events pagination, blank/invalid afterSeq & limit validation, zero token leakage, and oversized HTTP bodies
  const blankAfterSeqRes = await fetch(`${baseUrl}/api/rooms/smoke-room/events?afterSeq=`);
  assert.equal(blankAfterSeqRes.status, 400);

  const negativeAfterSeqRes = await fetch(`${baseUrl}/api/rooms/smoke-room/events?afterSeq=-1`);
  assert.equal(negativeAfterSeqRes.status, 400);

  const badLimits = ['', '%20', '0', '-1', '2001', '1.5', 'abc'] as const;
  const badLimitResults = await Promise.all(
    badLimits.map(async (badLimit) => ({
      badLimit,
      res: await fetch(`${baseUrl}/api/rooms/smoke-room/events?afterSeq=0&limit=${badLimit}`),
    })),
  );
  for (const { badLimit, res } of badLimitResults) {
    assert.equal(
      res.status,
      400,
      `Expected 400 for invalid limit=${badLimit}, got ${String(res.status)}`,
    );
  }

  const allEventsRes = await fetch(`${baseUrl}/api/rooms/smoke-room/events`);
  assert.equal(allEventsRes.status, 200);
  const allEventsRaw = await allEventsRes.text();
  assert.ok(!allEventsRaw.includes(seat0Auth.seatToken), 'seat0 token leaked in events list');
  assert.ok(!allEventsRaw.includes(seat1Auth.seatToken), 'seat1 token leaked in events list');
  const allEvents = parseJsonString(roomEventsListSchema, allEventsRaw);
  assert.equal(allEvents.roomId, 'smoke-room');
  assert.equal(allEvents.actionSeq, 2);
  assert.equal(allEvents.hasMore, false);
  assert.equal(allEvents.actions.length, 2);
  assert.equal(allEvents.actions[0]?.seq, 1);
  assert.equal(allEvents.actions[1]?.seq, 2);

  const limitedPage1Res = await fetch(`${baseUrl}/api/rooms/smoke-room/events?afterSeq=0&limit=1`);
  assert.equal(limitedPage1Res.status, 200);
  const limitedPage1 = v.parse(roomEventsListSchema, await limitedPage1Res.json());
  assert.equal(limitedPage1.actionSeq, 2);
  assert.equal(limitedPage1.hasMore, true);
  assert.equal(limitedPage1.actions.length, 1);
  assert.equal(limitedPage1.actions[0]?.seq, 1);

  const pagedEventsRes = await fetch(`${baseUrl}/api/rooms/smoke-room/events?afterSeq=1&limit=10`);
  assert.equal(pagedEventsRes.status, 200);
  const pagedEvents = v.parse(roomEventsListSchema, await pagedEventsRes.json());
  assert.equal(pagedEvents.actionSeq, 2);
  assert.equal(pagedEvents.hasMore, false);
  assert.equal(pagedEvents.actions.length, 1);
  assert.equal(pagedEvents.actions[0]?.seq, 2);
  assert.equal(pagedEvents.actions[0]?.seatIndex, 1);
  assert.deepEqual(pagedEvents.actions[0]?.action, { type: 'end-turn', turn: 2 });

  const exactBoundaryRes = await fetch(`${baseUrl}/api/rooms/smoke-room/events?afterSeq=1&limit=1`);
  assert.equal(exactBoundaryRes.status, 200);
  const exactBoundary = v.parse(roomEventsListSchema, await exactBoundaryRes.json());
  assert.equal(exactBoundary.hasMore, false);
  assert.equal(exactBoundary.actions.length, 1);
  assert.equal(exactBoundary.actions[0]?.seq, 2);

  const unauthUnknownSeatRes = await fetch(`${baseUrl}/api/rooms/smoke-room/events`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({
      type: 'submit-action',
      seatIndex: 9,
      action: { type: 'step-move' },
    }),
  });
  assert.equal(unauthUnknownSeatRes.status, 401);

  const oversizeRoomEventRes = await fetch(`${baseUrl}/api/rooms/smoke-room/events`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: 'x'.repeat(16 * 1024 + 64),
  });
  assert.equal(oversizeRoomEventRes.status, 413);

  const oversizeRoomInitRes = await fetch(`${baseUrl}/api/rooms/oversize-room`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: 'x'.repeat(16 * 1024 + 64),
  });
  assert.equal(oversizeRoomInitRes.status, 413);

  const persistedSnapRes = await fetch(`${baseUrl}/api/rooms/smoke-room`);
  assert.equal(persistedSnapRes.status, 200);
  assert.equal(persistedSnapRes.headers.get('cache-control'), 'no-store');
  const persistedSnapRaw = await persistedSnapRes.text();
  assert.ok(!persistedSnapRaw.includes(seat0Auth.seatToken));
  assert.ok(!persistedSnapRaw.includes(seat1Auth.seatToken));
  const persistedSnap = parseJsonString(roomSnapshotSchema, persistedSnapRaw);
  assert.equal(persistedSnap.actionSeq, 2);
}
