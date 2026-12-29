import assert from 'node:assert/strict';
import * as v from 'valibot';
import {
  closeWsAndWait,
  collectWsUntil,
  errorBodySchema,
  getRoomLegalActions,
  nextWsMessage,
  parseJsonString,
  roomInitResponseSchema,
  roomSnapshotSchema,
  sendWsUpgradeRequest,
  waitForRoomAfterWsClose,
  wsAuthOkFrameSchema,
  wsErrorFrameSchema,
  wsFrameSchema,
  wsSeatJoinedFrameSchema,
  wsTypeOnlySchema,
} from './helpers';

function isTerminalJoinReply(raw: string): boolean {
  const msgType = parseJsonString(wsTypeOnlySchema, raw).type;
  return msgType === 'seat-joined' || msgType === 'room-error';
}

function openWs(url: string): Promise<WebSocket> {
  return new Promise((resolve, reject) => {
    const ws = new WebSocket(url);
    ws.addEventListener('open', () => resolve(ws), { once: true });
    ws.addEventListener('error', () => reject(new Error(`WebSocket open failed: ${url}`)), {
      once: true,
    });
  });
}

export async function runRoomRaceAndNegativeChecks(args: {
  readonly baseUrl: string;
  readonly port: number;
  readonly logs: readonly string[];
  readonly smokeRoomInvite: string;
}): Promise<void> {
  const { baseUrl, port, logs, smokeRoomInvite } = args;

  // Cross-origin room creation rejected with 403
  const crossOriginCreate = await fetch(`${baseUrl}/api/rooms/cross-origin-room`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json', Origin: 'https://evil.example' },
    body: JSON.stringify({ seed: 's1', maxPlayers: 2 }),
  });
  assert.equal(crossOriginCreate.status, 403);

  // Strict afterSeq parsing rejects scientific/hex/signed numbers
  const badAfterSeqResponses = await Promise.all(
    ['1e2', '0x10', '+5'].map((badAfterSeq) =>
      fetch(`${baseUrl}/api/rooms/smoke-room/events?afterSeq=${encodeURIComponent(badAfterSeq)}`, {
        headers: { 'X-Room-Invite': smokeRoomInvite },
      }),
    ),
  );
  for (const badAfterSeqRes of badAfterSeqResponses) {
    assert.equal(badAfterSeqRes.status, 400);
    assert.equal(badAfterSeqRes.headers.get('cache-control'), 'no-store');
  }

  // Uninitialized room WS upgrade fails with 404; any *token*/*secret*/*invite* query param fails with 400
  assert.equal((await sendWsUpgradeRequest(port, '/api/rooms/uninit-room/ws')).status, 404);
  assert.equal(
    (await sendWsUpgradeRequest(port, '/api/rooms/smoke-room/ws?seat_token=leaked')).status,
    400,
  );
  assert.equal(
    (await sendWsUpgradeRequest(port, '/api/rooms/smoke-room/ws?room_secret=leaked')).status,
    400,
  );

  // Concurrent WS join TOCTOU guard: two back-to-back joins on one invited WS cannot double-join
  const initRaceRes = await fetch(`${baseUrl}/api/rooms/race-room`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ seed: 'race-seed-1', maxPlayers: 2 }),
  });
  assert.equal(initRaceRes.status, 201);
  const raceCreated = v.parse(roomInitResponseSchema, await initRaceRes.json());

  const raceWs = await openWs(`ws://127.0.0.1:${String(port)}/api/rooms/race-room/ws`);
  const raceAuthP = nextWsMessage(raceWs);
  raceWs.send(JSON.stringify({ type: 'auth', inviteToken: raceCreated.inviteToken }));
  assert.equal(parseJsonString(wsAuthOkFrameSchema, await raceAuthP).seatIndex, null);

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

  const raceReplySchema = v.object({ type: v.string(), status: v.optional(v.number()) });
  const parsedRaceReplies = raceReplies.map((raw) => parseJsonString(raceReplySchema, raw));
  assert.equal(parsedRaceReplies.filter((m) => m.type === 'seat-joined').length, 1);
  assert.equal(
    parsedRaceReplies.filter((m) => m.type === 'room-error' && m.status === 409).length,
    1,
  );
  const raceSnapRes = await fetch(`${baseUrl}/api/rooms/race-room`, {
    headers: { 'X-Room-Invite': raceCreated.inviteToken },
  });
  assert.equal(raceSnapRes.status, 200);
  assert.equal(v.parse(roomSnapshotSchema, await raceSnapRes.json()).seats.length, 1);

  // Two independent WebSockets racing concurrently for the final open seat in a 2P room
  const initFinalRaceRes = await fetch(`${baseUrl}/api/rooms/final-seat-race-room`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({
      seed: 'final-seat-race-seed',
      maxPlayers: 2,
      playerName: 'HostSeat0',
    }),
  });
  assert.equal(initFinalRaceRes.status, 201);
  const finalRaceCreated = v.parse(roomInitResponseSchema, await initFinalRaceRes.json());
  assert.equal(finalRaceCreated.seatIndex, 0);
  assert.ok(finalRaceCreated.seatToken);
  const hostSeat0Token = finalRaceCreated.seatToken;

  // Host seat 0 plays turn 0 so turn advances cleanly to seat 1
  const legalTurn0 = getRoomLegalActions('final-seat-race-seed', 2, [])[0];
  const legalTurn1 = getRoomLegalActions('final-seat-race-seed', 2, [legalTurn0])[0];
  assert.equal(
    (
      await fetch(`${baseUrl}/api/rooms/final-seat-race-room/events`, {
        method: 'POST',
        headers: { 'Content-Type': 'application/json', Authorization: `Bearer ${hostSeat0Token}` },
        body: JSON.stringify({ type: 'submit-action', seatIndex: 0, action: legalTurn0 }),
      })
    ).status,
    200,
  );

  const [wsA, wsB] = await Promise.all([
    openWs(`ws://127.0.0.1:${String(port)}/api/rooms/final-seat-race-room/ws`),
    openWs(`ws://127.0.0.1:${String(port)}/api/rooms/final-seat-race-room/ws`),
  ]);
  const [authAP, authBP] = [nextWsMessage(wsA), nextWsMessage(wsB)];
  wsA.send(JSON.stringify({ type: 'auth', inviteToken: finalRaceCreated.inviteToken }));
  wsB.send(JSON.stringify({ type: 'auth', inviteToken: finalRaceCreated.inviteToken }));
  await Promise.all([authAP, authBP]);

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
  assert.equal(winners.length, 1);
  assert.equal(losers.length, 1);

  const winner = winners[0];
  const loser = losers[0];
  assert.ok(winner !== undefined && loser !== undefined);
  const winnerFrame = parseJsonString(wsSeatJoinedFrameSchema, winner.result.matched);
  const loserFrame = parseJsonString(wsErrorFrameSchema, loser.result.matched);
  assert.equal(winnerFrame.seatIndex, 1);
  assert.notEqual(winnerFrame.seatToken, hostSeat0Token);
  assert.equal(loserFrame.status, 409);

  for (const rawFrame of loser.result.all) {
    assert.ok(!rawFrame.includes(winnerFrame.seatToken) && !rawFrame.includes(hostSeat0Token));
  }

  // Loser socket remains an invited read-only observer (401 on submit-action), while winner plays legalTurn1
  const loserActionPromise = nextWsMessage(loser.ws);
  loser.ws.send(JSON.stringify({ type: 'submit-action', seatIndex: 1, action: legalTurn1 }));
  assert.equal(parseJsonString(wsErrorFrameSchema, await loserActionPromise).status, 401);

  const winnerActPromise = nextWsMessage(winner.ws);
  const loserBroadcastPromise = nextWsMessage(loser.ws);
  winner.ws.send(JSON.stringify({ type: 'submit-action', seatIndex: 1, action: legalTurn1 }));
  const [winnerActRaw, loserBroadcastRaw] = await Promise.all([
    winnerActPromise,
    loserBroadcastPromise,
  ]);
  assert.equal(parseJsonString(wsFrameSchema, winnerActRaw).snapshot.actionSeq, 2);
  assert.equal(parseJsonString(wsFrameSchema, loserBroadcastRaw).snapshot.actionSeq, 2);

  await Promise.all([
    closeWsAndWait(wsA, 1000, 'final race done'),
    closeWsAndWait(wsB, 1000, 'final race done'),
  ]);
  await waitForRoomAfterWsClose(
    baseUrl,
    'final-seat-race-room',
    [wsA, wsB],
    2,
    finalRaceCreated.inviteToken,
  );

  // Negative HTTP room paths: malformed JSON (400) and invalid/traversal room IDs (400/404)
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
  v.parse(errorBodySchema, await badInitJsonRes.json());
  assert.equal(badEventJsonRes.status, 400);
  v.parse(errorBodySchema, await badEventJsonRes.json());

  const invalidRoomIdPaths = [
    '/api/rooms/..%2F..%2Fetc',
    '/api/rooms/a..b',
    '/api/rooms/room%2Fsub',
    '/api/rooms/bad%20room!',
    '/api/rooms/%E0%A4%A',
    `/api/rooms/${'r'.repeat(65)}`,
  ] as const;
  for (const badPath of invalidRoomIdPaths) {
    // oxlint-disable-next-line no-await-in-loop
    const res = await fetch(`${baseUrl}${badPath}`);
    assert.equal(res.status, 400, `Expected 400 for ${badPath}`);
    assert.equal(res.headers.get('cache-control'), 'no-store');
  }

  for (const badRoute of [
    '/api/rooms/%2e%2e',
    '/api/rooms/',
    '/api/rooms/smoke-room/events/extra',
    '/api/rooms/smoke-room/unknown',
  ]) {
    // oxlint-disable-next-line no-await-in-loop
    const res = await fetch(`${baseUrl}${badRoute}`);
    assert.equal(res.status, 404, `Expected 404 for ${badRoute}`);
  }

  const finalLogs = logs.join('');
  assert.ok(!finalLogs.includes('Invalid WebSocket close code'));
  assert.ok(
    !finalLogs.includes(hostSeat0Token) &&
      !finalLogs.includes(winnerFrame.seatToken) &&
      !finalLogs.includes(finalRaceCreated.inviteToken),
    'Concurrent WS race secrets leaked into workerd logs',
  );

  assert.equal((await fetch(`${baseUrl}/api/does-not-exist`)).status, 404);
}
