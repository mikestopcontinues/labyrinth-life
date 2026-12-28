import assert from 'node:assert/strict';
import * as v from 'valibot';
import {
  closeWsAndWait,
  collectWsUntil,
  errorBodySchema,
  nextWsMessage,
  parseJsonString,
  roomJoinResponseSchema,
  roomSnapshotSchema,
  sendWsUpgradeRequest,
  waitForRoomAfterWsClose,
  wsErrorFrameSchema,
  wsFrameSchema,
  wsSeatJoinedFrameSchema,
  wsTypeOnlySchema,
} from './helpers';

function isTerminalJoinReply(raw: string): boolean {
  const msgType = parseJsonString(wsTypeOnlySchema, raw).type;
  return msgType === 'seat-joined' || msgType === 'room-error';
}

export async function runRoomRaceAndNegativeChecks(args: {
  readonly baseUrl: string;
  readonly port: number;
  readonly logs: readonly string[];
}): Promise<void> {
  const { baseUrl, port, logs } = args;

  // Strict afterSeq parsing rejects scientific/hex/signed numbers
  const badAfterSeqResponses = await Promise.all(
    ['1e2', '0x10', '+5'].map((badAfterSeq) =>
      fetch(`${baseUrl}/api/rooms/smoke-room/events?afterSeq=${encodeURIComponent(badAfterSeq)}`),
    ),
  );
  for (const badAfterSeqRes of badAfterSeqResponses) {
    assert.equal(badAfterSeqRes.status, 400);
    assert.equal(badAfterSeqRes.headers.get('cache-control'), 'no-store');
  }

  // Uninitialized room WS upgrade must fail with 404; any *token* query param must fail with 400
  assert.equal((await sendWsUpgradeRequest(port, '/api/rooms/uninit-room/ws')).status, 404);
  assert.equal(
    (await sendWsUpgradeRequest(port, '/api/rooms/smoke-room/ws?seat_token=leaked')).status,
    400,
  );

  // Concurrent WS join TOCTOU guard: two back-to-back joins on one spectator WS cannot double-join
  const initRaceRes = await fetch(`${baseUrl}/api/rooms/race-room`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ seed: 'race-seed-1', maxPlayers: 2 }),
  });
  assert.equal(initRaceRes.status, 201);
  assert.equal(initRaceRes.headers.get('cache-control'), 'no-store');

  const raceWs = new WebSocket(`ws://127.0.0.1:${String(port)}/api/rooms/race-room/ws`);
  const raceInitRaw = await nextWsMessage(raceWs);
  assert.equal(parseJsonString(wsFrameSchema, raceInitRaw).type, 'room-snapshot');

  const raceReplies: string[] = [];
  const twoReplies = new Promise<void>((resolve, reject) => {
    const timer = setTimeout(() => reject(new Error('race WS replies timeout')), 5_000);
    const onMsg = (ev: MessageEvent) => {
      raceReplies.push(typeof ev.data === 'string' ? ev.data : String(ev.data));
      if (raceReplies.length === 2) {
        clearTimeout(timer);
        raceWs.removeEventListener('message', onMsg);
        resolve();
      }
    };
    raceWs.addEventListener('message', onMsg);
  });
  raceWs.send(JSON.stringify({ type: 'join', playerName: 'Alice' }));
  raceWs.send(JSON.stringify({ type: 'join', playerName: 'Bob' }));
  await twoReplies;
  await closeWsAndWait(raceWs, 1000, 'race done');

  const raceReplySchema = v.object({
    type: v.string(),
    status: v.optional(v.number()),
  });
  const parsedRaceReplies = raceReplies.map((raw) => parseJsonString(raceReplySchema, raw));
  assert.equal(
    parsedRaceReplies.filter((m) => m.type === 'seat-joined').length,
    1,
    `Expected exactly 1 seat-joined from concurrent WS joins, got ${JSON.stringify(parsedRaceReplies)}`,
  );
  assert.equal(
    parsedRaceReplies.filter((m) => m.type === 'room-error' && m.status === 409).length,
    1,
    `Expected exactly 1 409 room-error from concurrent WS joins, got ${JSON.stringify(parsedRaceReplies)}`,
  );
  const raceSnapRes = await fetch(`${baseUrl}/api/rooms/race-room`);
  assert.equal(raceSnapRes.status, 200);
  const raceSnap = v.parse(roomSnapshotSchema, await raceSnapRes.json());
  assert.equal(raceSnap.seats.length, 1);

  // Two independent WebSockets racing concurrently for the final open seat in a 2P room
  const initFinalRaceRes = await fetch(`${baseUrl}/api/rooms/final-seat-race-room`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ seed: 'final-seat-race-seed', maxPlayers: 2 }),
  });
  assert.equal(initFinalRaceRes.status, 201);
  assert.equal(initFinalRaceRes.headers.get('cache-control'), 'no-store');

  const hostJoinRes = await fetch(`${baseUrl}/api/rooms/final-seat-race-room/events`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ type: 'join', playerName: 'HostSeat0' }),
  });
  assert.equal(hostJoinRes.status, 200);
  const hostSeat0Auth = v.parse(roomJoinResponseSchema, await hostJoinRes.json());
  assert.equal(hostSeat0Auth.seatIndex, 0);
  assert.equal(hostSeat0Auth.snapshot.seats.length, 1);

  const wsA = new WebSocket(`ws://127.0.0.1:${String(port)}/api/rooms/final-seat-race-room/ws`);
  const wsB = new WebSocket(`ws://127.0.0.1:${String(port)}/api/rooms/final-seat-race-room/ws`);
  const [wsAInitRaw, wsBInitRaw] = await Promise.all([nextWsMessage(wsA), nextWsMessage(wsB)]);
  assert.equal(parseJsonString(wsFrameSchema, wsAInitRaw).snapshot.seats.length, 1);
  assert.equal(parseJsonString(wsFrameSchema, wsBInitRaw).snapshot.seats.length, 1);

  const replyAPromise = collectWsUntil(wsA, isTerminalJoinReply);
  const replyBPromise = collectWsUntil(wsB, isTerminalJoinReply);

  wsA.send(JSON.stringify({ type: 'join', playerName: 'RacerA' }));
  wsB.send(JSON.stringify({ type: 'join', playerName: 'RacerB' }));

  const [resA, resB] = await Promise.all([replyAPromise, replyBPromise]);
  const contenders = [
    { label: 'RacerA', ws: wsA, result: resA },
    { label: 'RacerB', ws: wsB, result: resB },
  ] as const;

  const winners = contenders.filter(
    (c) => parseJsonString(wsTypeOnlySchema, c.result.matched).type === 'seat-joined',
  );
  const losers = contenders.filter(
    (c) => parseJsonString(wsTypeOnlySchema, c.result.matched).type === 'room-error',
  );
  assert.equal(
    winners.length,
    1,
    `Expected exactly 1 seat-joined winner across concurrent sockets, got A=${resA.matched} B=${resB.matched}`,
  );
  assert.equal(
    losers.length,
    1,
    `Expected exactly 1 room-error loser across concurrent sockets, got A=${resA.matched} B=${resB.matched}`,
  );

  const winner = winners[0];
  const loser = losers[0];
  assert.ok(winner !== undefined && loser !== undefined);
  const winnerFrame = parseJsonString(wsSeatJoinedFrameSchema, winner.result.matched);
  const loserFrame = parseJsonString(wsErrorFrameSchema, loser.result.matched);
  assert.equal(winnerFrame.seatIndex, 1);
  assert.equal(winnerFrame.snapshot.seats.length, 2);
  assert.notEqual(winnerFrame.seatToken, hostSeat0Auth.seatToken);
  assert.equal(loserFrame.status, 409);

  for (const rawFrame of loser.result.all) {
    assert.ok(
      !rawFrame.includes(winnerFrame.seatToken) && !rawFrame.includes(hostSeat0Auth.seatToken),
      'Concurrent WS race leaked seatToken to losing socket',
    );
  }

  const finalRaceSnapRes = await fetch(`${baseUrl}/api/rooms/final-seat-race-room`);
  assert.equal(finalRaceSnapRes.status, 200);
  const finalRaceSnapRaw = await finalRaceSnapRes.text();
  assert.ok(
    !finalRaceSnapRaw.includes(winnerFrame.seatToken) &&
      !finalRaceSnapRaw.includes(hostSeat0Auth.seatToken),
    'Concurrent WS race leaked seatToken into room snapshot',
  );
  const finalRaceSnap = parseJsonString(roomSnapshotSchema, finalRaceSnapRaw);
  assert.equal(finalRaceSnap.seats.length, 2);
  assert.deepEqual(
    finalRaceSnap.seats.map((s) => ({ seatIndex: s.seatIndex, playerName: s.playerName })),
    [
      { seatIndex: 0, playerName: 'HostSeat0' },
      { seatIndex: 1, playerName: winner.label },
    ],
  );

  // Loser socket remains an unauthenticated spectator (401), while winner socket can act as seat 1
  const loserActionPromise = nextWsMessage(loser.ws);
  loser.ws.send(
    JSON.stringify({
      type: 'submit-action',
      seatIndex: 1,
      action: { type: 'step-move' },
    }),
  );
  const loserActionErr = parseJsonString(wsErrorFrameSchema, await loserActionPromise);
  assert.equal(loserActionErr.status, 401);

  const winnerActPromise = nextWsMessage(winner.ws);
  const loserBroadcastPromise = nextWsMessage(loser.ws);
  winner.ws.send(
    JSON.stringify({
      type: 'submit-action',
      seatIndex: 1,
      action: { type: 'step-move' },
    }),
  );
  const [winnerActRaw, loserBroadcastRaw] = await Promise.all([
    winnerActPromise,
    loserBroadcastPromise,
  ]);
  assert.equal(parseJsonString(wsFrameSchema, winnerActRaw).snapshot.actionSeq, 1);
  assert.equal(parseJsonString(wsFrameSchema, loserBroadcastRaw).snapshot.actionSeq, 1);

  await Promise.all([
    closeWsAndWait(wsA, 1000, 'final race done'),
    closeWsAndWait(wsB, 1000, 'final race done'),
  ]);
  await waitForRoomAfterWsClose(baseUrl, 'final-seat-race-room', [wsA, wsB], 1);

  // Negative HTTP room paths: malformed JSON bodies (400) and invalid / path-traversal room IDs (400/404)
  const [badInitJsonRes, badEventJsonRes] = await Promise.all([
    fetch(`${baseUrl}/api/rooms/bad-json-room`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: '{not-valid-json',
    }),
    fetch(`${baseUrl}/api/rooms/smoke-room/events`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: '{not-valid-json',
    }),
  ]);
  assert.equal(badInitJsonRes.status, 400);
  assert.equal(badInitJsonRes.headers.get('cache-control'), 'no-store');
  v.parse(errorBodySchema, await badInitJsonRes.json());
  assert.equal(badEventJsonRes.status, 400);
  assert.equal(badEventJsonRes.headers.get('cache-control'), 'no-store');
  v.parse(errorBodySchema, await badEventJsonRes.json());

  const invalidRoomIdPaths = [
    '/api/rooms/..%2F..%2Fetc',
    '/api/rooms/a..b',
    '/api/rooms/room%2Fsub',
    '/api/rooms/bad%20room!',
    '/api/rooms/%E0%A4%A',
    `/api/rooms/${'r'.repeat(65)}`,
  ] as const;
  const invalidRoomIdResults = await Promise.all(
    invalidRoomIdPaths.map(async (badPath) => {
      const res = await fetch(`${baseUrl}${badPath}`);
      return {
        badPath,
        status: res.status,
        cacheControl: res.headers.get('cache-control'),
      };
    }),
  );
  for (const { badPath, status, cacheControl } of invalidRoomIdResults) {
    assert.equal(
      status,
      400,
      `Expected 400 for invalid/traversal room path ${badPath}, got ${String(status)}`,
    );
    assert.equal(cacheControl, 'no-store');
  }

  const postTraversalRoomRes = await fetch(`${baseUrl}/api/rooms/..%2Fescape`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ seed: 's1', maxPlayers: 2 }),
  });
  assert.equal(postTraversalRoomRes.status, 400);
  assert.equal(postTraversalRoomRes.headers.get('cache-control'), 'no-store');

  const invalidRoomRouteResults = await Promise.all(
    [
      '/api/rooms/%2e%2e',
      '/api/rooms/',
      '/api/rooms/smoke-room/events/extra',
      '/api/rooms/smoke-room/unknown',
    ].map(async (badPath) => ({
      badPath,
      res: await fetch(`${baseUrl}${badPath}`),
    })),
  );
  for (const { badPath, res } of invalidRoomRouteResults) {
    assert.equal(
      res.status,
      404,
      `Expected 404 for invalid room route ${badPath}, got ${String(res.status)}`,
    );
  }

  const finalLogs = logs.join('');
  assert.ok(
    !finalLogs.includes('Invalid WebSocket close code'),
    `Unexpected WebSocket close error in workerd logs:\n${finalLogs}`,
  );
  assert.ok(
    !finalLogs.includes(hostSeat0Auth.seatToken) && !finalLogs.includes(winnerFrame.seatToken),
    'Concurrent WS race seat token leaked into workerd logs',
  );

  const unknownApi = await fetch(`${baseUrl}/api/does-not-exist`);
  assert.equal(unknownApi.status, 404);
}
