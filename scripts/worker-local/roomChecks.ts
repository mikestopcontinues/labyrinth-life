import assert from 'node:assert/strict';
import * as v from 'valibot';
import {
  closeWsAndWait,
  getRoomLegalActions,
  nextWsMessage,
  parseJsonString,
  pollUntil,
  roomEventsListSchema,
  roomInitResponseSchema,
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
}): Promise<string> {
  const { baseUrl, port, logs } = args;

  // 9. Durable Object GameRoom: invite-secret + per-seat auth + lablife-rules authority + WS Origin + disconnect tracking
  const missingRoom = await fetch(`${baseUrl}/api/rooms/smoke-room`);
  assert.equal(missingRoom.status, 404);

  const initRoom = await fetch(`${baseUrl}/api/rooms/smoke-room`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ seed: 'room-seed-1', maxPlayers: 2, playerName: 'Mike' }),
  });
  assert.equal(initRoom.status, 201);
  assert.equal(initRoom.headers.get('cache-control'), 'no-store');
  const created = v.parse(roomInitResponseSchema, await initRoom.json());
  const inviteToken = created.inviteToken;
  assert.equal(created.snapshot.roomId, 'smoke-room');
  assert.equal(created.snapshot.actionSeq, 0);
  assert.equal(created.snapshot.seats.length, 1);
  assert.equal(created.seatIndex, 0);
  assert.ok(created.seatToken, 'Expected host seatToken on atomic room create');
  const seat0Token = created.seatToken;

  const dupInit = await fetch(`${baseUrl}/api/rooms/smoke-room`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ seed: 'room-seed-1', maxPlayers: 2 }),
  });
  assert.equal(dupInit.status, 409);

  // Room snapshot & events reads require invite secret or valid seat Bearer token (401/403 otherwise)
  assert.equal((await fetch(`${baseUrl}/api/rooms/smoke-room`)).status, 401);
  assert.equal(
    (
      await fetch(`${baseUrl}/api/rooms/smoke-room`, {
        headers: { 'X-Room-Invite': 'wrong-invite-secret' },
      })
    ).status,
    403,
  );
  assert.equal((await fetch(`${baseUrl}/api/rooms/smoke-room/events`)).status, 401);
  assert.equal(
    (
      await fetch(`${baseUrl}/api/rooms/smoke-room/events`, {
        headers: { Authorization: 'Bearer wrong-token' },
      })
    ).status,
    403,
  );

  // Joining open seats requires invite secret (401 missing, 403 wrong / seat token)
  assert.equal(
    (
      await fetch(`${baseUrl}/api/rooms/smoke-room/events`, {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ type: 'join', playerName: 'Aria' }),
      })
    ).status,
    401,
  );
  assert.equal(
    (
      await fetch(`${baseUrl}/api/rooms/smoke-room/events`, {
        method: 'POST',
        headers: { 'Content-Type': 'application/json', 'X-Room-Invite': 'wrong-invite' },
        body: JSON.stringify({ type: 'join', playerName: 'Aria' }),
      })
    ).status,
    403,
  );

  const dupJoin = await fetch(`${baseUrl}/api/rooms/smoke-room/events`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json', 'X-Room-Invite': inviteToken },
    body: JSON.stringify({ type: 'join', playerName: '  Mike  ' }),
  });
  assert.equal(dupJoin.status, 409);

  const longNameJoin = await fetch(`${baseUrl}/api/rooms/smoke-room/events`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json', 'X-Room-Invite': inviteToken },
    body: JSON.stringify({ type: 'join', playerName: 'A'.repeat(65) }),
  });
  assert.equal(longNameJoin.status, 400);

  const join2 = await fetch(`${baseUrl}/api/rooms/smoke-room/events`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json', 'X-Room-Invite': inviteToken },
    body: JSON.stringify({ type: 'join', playerName: 'Aria' }),
  });
  assert.equal(join2.status, 200);
  assert.equal(join2.headers.get('cache-control'), 'no-store');
  const seat1Auth = v.parse(roomJoinResponseSchema, await join2.json());
  assert.equal(seat1Auth.seatIndex, 1);
  assert.notEqual(seat1Auth.seatToken, seat0Token);

  const joinFull = await fetch(`${baseUrl}/api/rooms/smoke-room/events`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json', 'X-Room-Invite': inviteToken },
    body: JSON.stringify({ type: 'join', playerName: 'Extra' }),
  });
  assert.equal(joinFull.status, 409);

  // Zero secret/token leakage on authorized GET /api/rooms/:id
  const snapTextBeforeWs = await (
    await fetch(`${baseUrl}/api/rooms/smoke-room`, {
      headers: { Authorization: `Bearer ${seat0Token}` },
    })
  ).text();
  assert.ok(!snapTextBeforeWs.includes(inviteToken), 'inviteToken leaked in room snapshot');
  assert.ok(!snapTextBeforeWs.includes(seat0Token), 'seat0 token leaked in room snapshot');
  assert.ok(!snapTextBeforeWs.includes(seat1Auth.seatToken), 'seat1 token leaked in room snapshot');

  // WebSocket Origin validation (403 on mismatched cross-origin; 101 on same-origin & local loopback)
  const badOriginWsRes = await sendWsUpgradeRequest(port, '/api/rooms/smoke-room/ws', {
    Origin: 'https://evil.example',
  });
  assert.equal(badOriginWsRes.status, 403);
  assert.equal(badOriginWsRes.upgraded, false);

  const loopbackOriginWsRes = await sendWsUpgradeRequest(port, '/api/rooms/smoke-room/ws', {
    Origin: 'http://localhost:4173',
    'X-Room-Invite': inviteToken,
  });
  assert.equal(loopbackOriginWsRes.status, 101);
  assert.equal(loopbackOriginWsRes.upgraded, true);

  // Reject secrets/tokens in WS URL query parameters & bad pre-auth headers, accept valid pre-auth
  const queryTokenWsRes = await sendWsUpgradeRequest(
    port,
    `/api/rooms/smoke-room/ws?token=${encodeURIComponent(seat0Token)}`,
  );
  assert.equal(queryTokenWsRes.status, 400);
  const queryInviteWsRes = await sendWsUpgradeRequest(
    port,
    `/api/rooms/smoke-room/ws?invite=${encodeURIComponent(inviteToken)}`,
  );
  assert.equal(queryInviteWsRes.status, 400);

  const badPreAuthHeaderRes = await sendWsUpgradeRequest(port, '/api/rooms/smoke-room/ws', {
    Authorization: 'Bearer not-a-valid-token',
    'X-Seat-Index': '0',
  });
  assert.equal(badPreAuthHeaderRes.status, 403);
  const missingBearerSeatRes = await sendWsUpgradeRequest(port, '/api/rooms/smoke-room/ws', {
    'X-Seat-Index': '0',
  });
  assert.equal(missingBearerSeatRes.status, 401);

  const wrongPreAuthTokenRes = await sendWsUpgradeRequest(port, '/api/rooms/smoke-room/ws', {
    Authorization: `Bearer ${seat1Auth.seatToken}`,
    'X-Seat-Index': '0',
  });
  assert.equal(wrongPreAuthTokenRes.status, 403);

  const validPreAuthRes = await sendWsUpgradeRequest(port, '/api/rooms/smoke-room/ws', {
    Origin: `http://127.0.0.1:${String(port)}`,
    Authorization: `Bearer ${seat0Token}`,
    'X-Seat-Index': '0',
  });
  assert.equal(validPreAuthRes.status, 101);

  // Wait for destroyed pre-auth WS socket to trigger webSocketClose -> seat 0 connected: false
  await pollUntil(
    async () => {
      const res = await fetch(`${baseUrl}/api/rooms/smoke-room`, {
        headers: { 'X-Room-Invite': inviteToken },
      });
      if (!res.ok) return false;
      const snap = v.parse(roomSnapshotSchema, await res.json());
      return snap.seats[0]?.connected === false ? snap : false;
    },
    { timeoutMs: 5_000, intervalMs: 25, label: 'seat 0 disconnect after pre-auth WS close' },
  );

  // Compute real canonical legal actions from lablife-rules for room-seed-1 (2P)
  const legalAction0 = getRoomLegalActions('room-seed-1', 2, [])[0];
  assert.ok(legalAction0 !== undefined, 'Expected legal SetupGoal action for seat 0');
  const legalAction1 = getRoomLegalActions('room-seed-1', 2, [legalAction0])[0];
  assert.ok(legalAction1 !== undefined, 'Expected legal SetupGoal action for seat 1');

  // Disconnected seat 0 MUST be rejected (409) when attempting submit-action via HTTP!
  const disconnectedActRes = await fetch(`${baseUrl}/api/rooms/smoke-room/events`, {
    method: 'POST',
    headers: {
      'Content-Type': 'application/json',
      Authorization: `Bearer ${seat0Token}`,
    },
    body: JSON.stringify({ type: 'submit-action', seatIndex: 0, action: legalAction0 }),
  });
  assert.equal(disconnectedActRes.status, 409);

  // Reconnect seat 0 via HTTP
  assert.equal(
    (
      await fetch(`${baseUrl}/api/rooms/smoke-room/events`, {
        method: 'POST',
        headers: { 'Content-Type': 'application/json', Authorization: `Bearer ${seat0Token}` },
        body: JSON.stringify({ type: 'reconnect', seatIndex: 0 }),
      })
    ).status,
    200,
  );

  // HTTP auth matrix for submit-action, leave, reconnect (401 missing, 403 wrong seat / forged / invite-only)
  const authMatrixEvents = [
    { type: 'submit-action', seatIndex: 0, action: legalAction0 },
    { type: 'leave', seatIndex: 0 },
    { type: 'reconnect', seatIndex: 0 },
  ] as const;
  const authMatrixResults = await Promise.all(
    authMatrixEvents.map(async (evt) => {
      const body = JSON.stringify(evt);
      const [noAuth, wrongSeatToken, forgedToken, inviteOnly] = await Promise.all([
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
        fetch(`${baseUrl}/api/rooms/smoke-room/events`, {
          method: 'POST',
          headers: {
            'Content-Type': 'application/json',
            Authorization: `Bearer ${inviteToken}`,
          },
          body,
        }),
      ]);
      return { eventType: evt.type, noAuth, wrongSeatToken, forgedToken, inviteOnly };
    }),
  );
  for (const { eventType, noAuth, wrongSeatToken, forgedToken, inviteOnly } of authMatrixResults) {
    assert.equal(noAuth.status, 401, `Expected 401 without Authorization for ${eventType}`);
    assert.equal(wrongSeatToken.status, 403, `Expected 403 for cross-seat token on ${eventType}`);
    assert.equal(forgedToken.status, 403, `Expected 403 for forged token on ${eventType}`);
    assert.equal(inviteOnly.status, 403, `Expected 403 for invite token on seat ${eventType}`);
  }

  // Rules authority via HTTP: illegal action -> 400, wrong turn (seat 1 on seat 0's turn) -> 409
  const illegalHttpRes = await fetch(`${baseUrl}/api/rooms/smoke-room/events`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json', Authorization: `Bearer ${seat0Token}` },
    body: JSON.stringify({ type: 'submit-action', seatIndex: 0, action: 'DeclinePower' }),
  });
  assert.equal(illegalHttpRes.status, 400);

  const wrongTurnHttpRes = await fetch(`${baseUrl}/api/rooms/smoke-room/events`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json', Authorization: `Bearer ${seat1Auth.seatToken}` },
    body: JSON.stringify({ type: 'submit-action', seatIndex: 1, action: legalAction0 }),
  });
  assert.equal(wrongTurnHttpRes.status, 409);

  // Attach 2 concurrent WebSocket clients (both start as pending unauthenticated; zero initial snapshot leak)
  const ws1 = new WebSocket(`ws://127.0.0.1:${String(port)}/api/rooms/smoke-room/ws`);
  const ws2 = new WebSocket(`ws://127.0.0.1:${String(port)}/api/rooms/smoke-room/ws`);
  await Promise.all([
    new Promise<void>((res, rej) => {
      ws1.addEventListener('open', () => res(), { once: true });
      ws1.addEventListener('error', () => rej(new Error('ws1 open failed')), { once: true });
    }),
    new Promise<void>((res, rej) => {
      ws2.addEventListener('open', () => res(), { once: true });
      ws2.addEventListener('error', () => rej(new Error('ws2 open failed')), { once: true });
    }),
  ]);

  // Pending socket (ws2) attempting submit-action gets 401 room-error
  const pendingActionPromise = nextWsMessage(ws2);
  ws2.send(JSON.stringify({ type: 'submit-action', seatIndex: 0, action: legalAction0 }));
  assert.equal(parseJsonString(wsErrorFrameSchema, await pendingActionPromise).status, 401);

  // Authenticate ws2 with room invite secret -> receives auth-ok + snapshot (zero tokens leaked)
  const ws2InviteAuthPromise = nextWsMessage(ws2);
  ws2.send(JSON.stringify({ type: 'auth', inviteToken }));
  const ws2InviteRaw = await ws2InviteAuthPromise;
  assert.ok(!ws2InviteRaw.includes(inviteToken) && !ws2InviteRaw.includes(seat0Token));
  const ws2InviteOk = parseJsonString(wsAuthOkFrameSchema, ws2InviteRaw);
  assert.equal(ws2InviteOk.seatIndex, null);
  assert.equal(ws2InviteOk.snapshot.actionSeq, 0);

  // ws1 bad auth fails with 403, then valid seat 0 auth upgrades ws1 with private auth-ok
  const ws1BadAuthPromise = nextWsMessage(ws1);
  ws1.send(JSON.stringify({ type: 'auth', seatIndex: 0, seatToken: 'wrong-seat-token-value' }));
  assert.equal(parseJsonString(wsErrorFrameSchema, await ws1BadAuthPromise).status, 403);

  const ws1AuthOkPromise = nextWsMessage(ws1);
  ws1.send(JSON.stringify({ type: 'auth', seatIndex: 0, seatToken: seat0Token }));
  const ws1AuthOkRaw = await ws1AuthOkPromise;
  assert.ok(!ws1AuthOkRaw.includes(seat0Token));
  const ws1AuthOk = parseJsonString(wsAuthOkFrameSchema, ws1AuthOkRaw);
  assert.equal(ws1AuthOk.seatIndex, 0);

  // Cross-seat action & malformed action over WS rejected cleanly
  const ws1CrossSeatPromise = nextWsMessage(ws1);
  ws1.send(JSON.stringify({ type: 'submit-action', seatIndex: 1, action: legalAction0 }));
  assert.equal(parseJsonString(wsErrorFrameSchema, await ws1CrossSeatPromise).status, 403);

  const ws1IllegalPromise = nextWsMessage(ws1);
  ws1.send(JSON.stringify({ type: 'submit-action', seatIndex: 0, action: { type: 'step-move' } }));
  assert.equal(parseJsonString(wsErrorFrameSchema, await ws1IllegalPromise).status, 400);

  // Event #1: legal SetupGoal submitted by seat 0 via ws1 broadcasts to BOTH ws1 and invited ws2
  const ws1Broadcast1 = nextWsMessage(ws1);
  const ws2Broadcast1 = nextWsMessage(ws2);
  ws1.send(JSON.stringify({ type: 'submit-action', seatIndex: 0, action: legalAction0 }));
  const [b1Raw, b2Raw] = await Promise.all([ws1Broadcast1, ws2Broadcast1]);
  assert.ok(!b1Raw.includes(seat0Token) && !b1Raw.includes(inviteToken));
  assert.equal(parseJsonString(wsFrameSchema, b1Raw).snapshot.actionSeq, 1);
  assert.equal(parseJsonString(wsFrameSchema, b2Raw).snapshot.actionSeq, 1);

  // Event #2: legal SetupGoal submitted by seat 1 via HTTP broadcasts to BOTH ws1 and ws2
  const ws1Broadcast2 = nextWsMessage(ws1);
  const ws2Broadcast2 = nextWsMessage(ws2);
  const httpActionRes = await fetch(`${baseUrl}/api/rooms/smoke-room/events`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json', Authorization: `Bearer ${seat1Auth.seatToken}` },
    body: JSON.stringify({ type: 'submit-action', seatIndex: 1, action: legalAction1 }),
  });
  assert.equal(httpActionRes.status, 200);
  assert.equal(v.parse(roomSnapshotSchema, await httpActionRes.json()).actionSeq, 2);

  const [httpB1Raw, httpB2Raw] = await Promise.all([ws1Broadcast2, ws2Broadcast2]);
  assert.equal(parseJsonString(wsFrameSchema, httpB1Raw).snapshot.actionSeq, 2);
  assert.equal(parseJsonString(wsFrameSchema, httpB2Raw).snapshot.actionSeq, 2);

  // Oversized (>16 KiB) & malformed WS frames rejected cleanly
  const oversizeWsPromise = nextWsMessage(ws1);
  ws1.send('x'.repeat(16 * 1024 + 64));
  assert.equal(parseJsonString(wsErrorFrameSchema, await oversizeWsPromise).status, 413);

  const badJsonWsPromise = nextWsMessage(ws1);
  ws1.send('{malformed-json');
  assert.equal(parseJsonString(wsErrorFrameSchema, await badJsonWsPromise).status, 400);

  // Closing ws1 (seat 0, no close code 1005) broadcasts seat 0 connected: false to ws2!
  const disconnectBroadcastPromise = nextWsMessage(ws2);
  await closeWsAndWait(ws1);
  const disconnectFrame = parseJsonString(wsFrameSchema, await disconnectBroadcastPromise);
  assert.equal(disconnectFrame.type, 'room-snapshot');
  assert.equal(disconnectFrame.snapshot.seats[0]?.connected, false);

  await closeWsAndWait(ws2, 1000, 'done');
  const afterCloseSnap = await waitForRoomAfterWsClose(
    baseUrl,
    'smoke-room',
    [ws1, ws2],
    2,
    inviteToken,
  );
  assert.equal(afterCloseSnap.seats[0]?.connected, false);

  // WebSocket join flow in a fresh room gated by inviteToken
  const initWsRoom = await fetch(`${baseUrl}/api/rooms/ws-join-room`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ seed: 'ws-join-seed', maxPlayers: 2 }),
  });
  assert.equal(initWsRoom.status, 201);
  const wsRoomCreated = v.parse(roomInitResponseSchema, await initWsRoom.json());

  const wsJoiner = new WebSocket(`ws://127.0.0.1:${String(port)}/api/rooms/ws-join-room/ws`);
  const wsSpec = new WebSocket(`ws://127.0.0.1:${String(port)}/api/rooms/ws-join-room/ws`);
  await Promise.all([
    new Promise<void>((res, rej) => {
      wsJoiner.addEventListener('open', () => res(), { once: true });
      wsJoiner.addEventListener('error', () => rej(new Error('wsJoiner open failed')), {
        once: true,
      });
    }),
    new Promise<void>((res, rej) => {
      wsSpec.addEventListener('open', () => res(), { once: true });
      wsSpec.addEventListener('error', () => rej(new Error('wsSpec open failed')), { once: true });
    }),
  ]);
  const specAuthOkP = nextWsMessage(wsSpec);
  wsSpec.send(JSON.stringify({ type: 'auth', inviteToken: wsRoomCreated.inviteToken }));
  assert.equal(parseJsonString(wsAuthOkFrameSchema, await specAuthOkP).seatIndex, null);

  // Uninvited WS join without inviteToken fails with 401
  const uninvitedJoinP = nextWsMessage(wsJoiner);
  wsJoiner.send(JSON.stringify({ type: 'join', playerName: 'Nova' }));
  assert.equal(parseJsonString(wsErrorFrameSchema, await uninvitedJoinP).status, 401);

  const joinerReplyPromise = nextWsMessage(wsJoiner);
  const specJoinBroadcastPromise = nextWsMessage(wsSpec);
  wsJoiner.send(
    JSON.stringify({ type: 'join', playerName: 'Nova', inviteToken: wsRoomCreated.inviteToken }),
  );
  const [joinerReplyRaw, specJoinBroadcastRaw] = await Promise.all([
    joinerReplyPromise,
    specJoinBroadcastPromise,
  ]);
  const joinerReply = parseJsonString(wsSeatJoinedFrameSchema, joinerReplyRaw);
  assert.equal(joinerReply.seatIndex, 0);
  assert.ok(!specJoinBroadcastRaw.includes(joinerReply.seatToken));
  assert.ok(!specJoinBroadcastRaw.includes(wsRoomCreated.inviteToken));

  // Already-bound socket cannot join a second seat (409)
  const dupWsJoinPromise = nextWsMessage(wsJoiner);
  wsJoiner.send(
    JSON.stringify({
      type: 'join',
      playerName: 'SecondSeat',
      inviteToken: wsRoomCreated.inviteToken,
    }),
  );
  assert.equal(parseJsonString(wsErrorFrameSchema, await dupWsJoinPromise).status, 409);

  // Bound WS joiner submits real legal SetupGoal for seat 0
  const wsJoinLegal0 = getRoomLegalActions('ws-join-seed', 2, [])[0];
  const wsJoinAct1 = nextWsMessage(wsJoiner);
  const wsSpecAct1 = nextWsMessage(wsSpec);
  wsJoiner.send(JSON.stringify({ type: 'submit-action', seatIndex: 0, action: wsJoinLegal0 }));
  const [wsJoinAct1Raw, wsSpecAct1Raw] = await Promise.all([wsJoinAct1, wsSpecAct1]);
  assert.equal(parseJsonString(wsFrameSchema, wsJoinAct1Raw).snapshot.actionSeq, 1);
  assert.equal(parseJsonString(wsFrameSchema, wsSpecAct1Raw).snapshot.actionSeq, 1);
  await Promise.all([closeWsAndWait(wsJoiner, 1000, 'done'), closeWsAndWait(wsSpec, 1000, 'done')]);
  await waitForRoomAfterWsClose(
    baseUrl,
    'ws-join-room',
    [wsJoiner, wsSpec],
    1,
    wsRoomCreated.inviteToken,
  );

  // Pagination & query param bounds on authorized GET /api/rooms/smoke-room/events
  assert.equal(
    (
      await fetch(`${baseUrl}/api/rooms/smoke-room/events?afterSeq=`, {
        headers: { 'X-Room-Invite': inviteToken },
      })
    ).status,
    400,
  );
  assert.equal(
    (
      await fetch(`${baseUrl}/api/rooms/smoke-room/events?afterSeq=-1`, {
        headers: { 'X-Room-Invite': inviteToken },
      })
    ).status,
    400,
  );

  const allEventsRes = await fetch(`${baseUrl}/api/rooms/smoke-room/events`, {
    headers: { 'X-Room-Invite': inviteToken },
  });
  assert.equal(allEventsRes.status, 200);
  const allEventsRaw = await allEventsRes.text();
  assert.ok(!allEventsRaw.includes(inviteToken) && !allEventsRaw.includes(seat0Token));
  const allEvents = parseJsonString(roomEventsListSchema, allEventsRaw);
  assert.equal(allEvents.actionSeq, 2);
  assert.equal(allEvents.actions.length, 2);

  const pagedEventsRes = await fetch(`${baseUrl}/api/rooms/smoke-room/events?afterSeq=1&limit=10`, {
    headers: { Authorization: `Bearer ${seat1Auth.seatToken}` },
  });
  assert.equal(pagedEventsRes.status, 200);
  const pagedEvents = v.parse(roomEventsListSchema, await pagedEventsRes.json());
  assert.equal(pagedEvents.actions.length, 1);
  assert.equal(pagedEvents.actions[0]?.seq, 2);
  assert.deepEqual(pagedEvents.actions[0]?.action, legalAction1);

  assert.equal(
    (
      await fetch(`${baseUrl}/api/rooms/smoke-room/events`, {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: 'x'.repeat(16 * 1024 + 64),
      })
    ).status,
    413,
  );

  const combinedLogs = logs.join('');
  assert.ok(!combinedLogs.includes('Invalid WebSocket close code'));
  assert.ok(
    !combinedLogs.includes(inviteToken) &&
      !combinedLogs.includes(seat0Token) &&
      !combinedLogs.includes(seat1Auth.seatToken) &&
      !combinedLogs.includes(joinerReply.seatToken),
    'Room secret or seat token leaked into workerd logs',
  );

  return inviteToken;
}
