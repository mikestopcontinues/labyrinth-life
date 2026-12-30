import assert from 'node:assert/strict';
import * as v from 'valibot';
import {
  deckListSchema,
  deckSchema,
  errorBodySchema,
  generateSoloReplayJson,
  healthSchema,
  modelsListSchema,
  pollUntil,
  replayMetaSchema,
  replayRecordSchema,
  soloReplayRecordSchema,
} from './helpers';

export async function runCoreApiChecks(args: {
  readonly baseUrl: string;
  readonly expectedSchemaVersion: number;
  readonly fixtureBytes: Buffer;
}): Promise<void> {
  const { baseUrl, expectedSchemaVersion, fixtureBytes } = args;

  // 4. Static Assets + SPA routing
  const rootRes = await fetch(`${baseUrl}/`);
  assert.equal(rootRes.status, 200);
  assert.ok((await rootRes.text()).includes('<!doctype html>'));

  const playSpaRes = await fetch(`${baseUrl}/play?seed=worker-test`);
  assert.equal(playSpaRes.status, 200);
  assert.ok((await playSpaRes.text()).includes('<!doctype html>'));

  // 5. Health + Method Not Allowed
  const healthRes = await fetch(`${baseUrl}/api/health`);
  assert.equal(healthRes.status, 200);
  const health = v.parse(healthSchema, await healthRes.json());
  assert.equal(health.rulesetSchemaVersion, expectedSchemaVersion);

  const badMethod = await fetch(`${baseUrl}/api/health`, { method: 'DELETE' });
  assert.equal(badMethod.status, 405);
  assert.equal(badMethod.headers.get('allow'), 'GET');

  // 6. Decks: If-None-Match:* D1 existence check + Rust WASM generation + D1 cache hit + 304 + trimmed seed parity
  const wildcardUncachedRes = await fetch(`${baseUrl}/api/decks/workerd-wildcard-seed`, {
    headers: { 'If-None-Match': '*' },
  });
  assert.equal(wildcardUncachedRes.status, 200);
  const wildcardDeck = v.parse(deckSchema, await wildcardUncachedRes.json());
  assert.equal(wildcardDeck.source, 'generated');
  const wildcardCachedRes = await fetch(`${baseUrl}/api/decks/workerd-wildcard-seed`, {
    headers: { 'If-None-Match': '*' },
  });
  assert.equal(wildcardCachedRes.status, 304);

  const deck1Res = await fetch(`${baseUrl}/api/decks/workerd-seed-42`);
  assert.equal(deck1Res.status, 200);
  const deck1Etag = deck1Res.headers.get('etag');
  assert.ok(deck1Etag, 'Expected ETag header on /api/decks/:seed');
  assert.equal(deck1Res.headers.get('cache-control'), 'public, max-age=0, must-revalidate');
  const deck1 = v.parse(deckSchema, await deck1Res.json());
  assert.equal(deck1.seed, 'workerd-seed-42');
  assert.equal(deck1.source, 'generated');
  assert.equal(deck1.cards.length, 120);

  const deck2Res = await fetch(`${baseUrl}/api/decks/workerd-seed-42`);
  assert.equal(deck2Res.status, 200);
  assert.equal(deck2Res.headers.get('etag'), deck1Etag);
  const deck2 = v.parse(deckSchema, await deck2Res.json());
  assert.equal(deck2.source, 'store');
  assert.equal(deck2.specHash, deck1.specHash);
  assert.deepEqual(deck2.config, deck1.config);
  assert.equal(deck2.config.maxTries, 10);

  const deck304Res = await fetch(`${baseUrl}/api/decks/workerd-seed-42`, {
    headers: { 'If-None-Match': deck1Etag },
  });
  assert.equal(deck304Res.status, 304);
  assert.equal(await deck304Res.text(), '');
  assert.equal(deck304Res.headers.get('etag'), deck1Etag);
  assert.equal(deck304Res.headers.get('cache-control'), 'public, max-age=0, must-revalidate');

  const paddedDeck304Res = await fetch(`${baseUrl}/api/decks/%20workerd-seed-42%20`, {
    headers: { 'If-None-Match': deck1Etag },
  });
  assert.equal(paddedDeck304Res.status, 304);
  assert.equal(await paddedDeck304Res.text(), '');
  assert.equal(paddedDeck304Res.headers.get('etag'), deck1Etag);

  const listRes = await fetch(`${baseUrl}/api/decks`);
  assert.equal(listRes.status, 200);
  const listBody = v.parse(deckListSchema, await listRes.json());
  assert.equal(listBody.decks.length, 2);
  assert.equal(listBody.decks[0]?.seed, 'workerd-seed-42');

  const blankSeed = await fetch(`${baseUrl}/api/decks/%20%20`);
  assert.equal(blankSeed.status, 400);

  const oversizeSeed = await fetch(`${baseUrl}/api/decks/${'s'.repeat(129)}`);
  assert.equal(oversizeSeed.status, 400);

  // 7. Models: embedded manifest list + R2 streaming + 304 Not Modified + missing R2 object 404
  const modelsRes = await fetch(`${baseUrl}/api/models`);
  assert.equal(modelsRes.status, 200);
  const modelsBody = v.parse(modelsListSchema, await modelsRes.json());
  const activeModel = modelsBody.models.find((m) => m.id === 'mp.alphazero.active');
  assert.ok(activeModel, 'Expected mp.alphazero.active in /api/models');

  const modelBinRes = await fetch(`${baseUrl}/api/models/mp.alphazero.active`);
  assert.equal(modelBinRes.status, 200);
  assert.equal(modelBinRes.headers.get('cache-control'), 'public, max-age=0, must-revalidate');
  assert.equal(modelBinRes.headers.get('x-model-sha256'), activeModel.sha256);
  assert.equal(modelBinRes.headers.get('etag'), `"${activeModel.sha256}"`);
  const modelBytes = Buffer.from(await modelBinRes.arrayBuffer());
  assert.deepEqual(modelBytes, fixtureBytes);

  const model304Res = await fetch(`${baseUrl}/api/models/mp.alphazero.active`, {
    headers: { 'If-None-Match': `"${activeModel.sha256}"` },
  });
  assert.equal(model304Res.status, 304);
  assert.equal(await model304Res.text(), '');
  assert.equal(model304Res.headers.get('etag'), `"${activeModel.sha256}"`);
  assert.equal(model304Res.headers.get('cache-control'), 'public, max-age=0, must-revalidate');
  assert.equal(model304Res.headers.get('x-model-sha256'), activeModel.sha256);

  const missingModel = await fetch(`${baseUrl}/api/models/does-not-exist`);
  assert.equal(missingModel.status, 404);

  const missingModelWildcard = await fetch(`${baseUrl}/api/models/does-not-exist`, {
    headers: { 'If-None-Match': '*' },
  });
  assert.equal(missingModelWildcard.status, 404);

  // Version-pinned model returns immutable Cache-Control on both 200 and 304
  const v12Model = modelsBody.models.find((m) => m.id === 'mp.alphazero.v12');
  assert.ok(v12Model, 'Expected mp.alphazero.v12 in /api/models');
  const v12Res = await fetch(`${baseUrl}/api/models/mp.alphazero.v12`);
  assert.equal(v12Res.status, 200);
  assert.equal(v12Res.headers.get('cache-control'), 'public, max-age=31536000, immutable');
  assert.equal(v12Res.headers.get('etag'), `"${v12Model.sha256}"`);
  const v12304Res = await fetch(`${baseUrl}/api/models/mp.alphazero.v12`, {
    headers: { 'If-None-Match': `"${v12Model.sha256}"` },
  });
  assert.equal(v12304Res.status, 304);
  assert.equal(await v12304Res.text(), '');
  assert.equal(v12304Res.headers.get('cache-control'), 'public, max-age=31536000, immutable');

  // Manifest-registered model absent from R2 must return 404 on BOTH exact ETag and wildcard
  const unseededModel = modelsBody.models.find((m) => m.id === 'solo.alphazero.active');
  assert.ok(unseededModel, 'Expected solo.alphazero.active in /api/models');
  const unseededMatchRes = await fetch(`${baseUrl}/api/models/solo.alphazero.active`, {
    headers: { 'If-None-Match': `"${unseededModel.sha256}"` },
  });
  assert.equal(unseededMatchRes.status, 404);
  const unseededWildcardRes = await fetch(`${baseUrl}/api/models/solo.alphazero.active`, {
    headers: { 'If-None-Match': '*' },
  });
  assert.equal(unseededWildcardRes.status, 404);

  // 8. Replays: Playtest WireRulesetConfig normalization + 304 + duplicate INSERT OR IGNORE + Wave-B rejection + 413 cap
  const baseWireRuleset = {
    id: 'v8-kit1-double-crown',
    name: 'Kit #1',
    description: 'Playtest wire test',
    commandSteps: 5,
    matchPoints: 2,
    mismatchPoints: -1,
    deadEndPenalty: -1,
    allowNegativeScores: false,
    initialHandSize: 5,
    targetPointsByPlayerCount: { '2': 20, '3': 18 },
    connectivityMode: 'touched-only',
    reorientMustFlip: true,
    powerChainMode: 'no-repeat-power',
    maxChainDepth: null,
    commandCanWinOnOtherTurn: true,
    stealthScoring: 'all-entered',
    stealthAllowRevisitCard: true,
    deckExhaustionMode: 'reshuffle-then-sudden-death',
    voidOnEmptyDeck: 'keep-goal',
    greedChainLimit: null,
    deadlockMode: 'draw-tie',
    placementOverflowMode: 'replace-to-discard',
    infinitePlaymat: false,
    boardRadiusLimit: null,
    disabledPowers: [],
    marketMode: 'open2',
    creativityMode: 'board-or-market',
  };

  const replayPayloadBody = JSON.stringify({
    rulesetSchemaVersion: expectedSchemaVersion,
    seed: 'workerd-seed-42',
    playerCount: 3,
    targetPoints: 18,
    ruleset: baseWireRuleset,
    actions: [{ type: 'draft-market-card', marketIdx: 0 }],
  });

  const replayPost = await fetch(`${baseUrl}/api/replays`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: replayPayloadBody,
  });
  assert.equal(replayPost.status, 201);
  const replayMeta = v.parse(replayMetaSchema, await replayPost.json());
  assert.ok(replayMeta.id.startsWith('rpl-'));
  assert.equal(replayMeta.rulesetSchemaVersion, expectedSchemaVersion);
  assert.equal(replayMeta.actionCount, 1);

  const replayGet = await fetch(`${baseUrl}/api/replays/${replayMeta.id}`);
  assert.equal(replayGet.status, 200);
  const replayEtag = replayGet.headers.get('etag');
  assert.equal(replayEtag, `"${replayMeta.id}"`);
  assert.equal(replayGet.headers.get('cache-control'), 'public, max-age=31536000, immutable');
  const replayRecord = v.parse(replayRecordSchema, await replayGet.json());
  assert.equal(replayRecord.id, replayMeta.id);
  assert.equal(replayRecord.replay.ruleset.deck.market, 'open2');
  assert.equal(replayRecord.replay.ruleset.powers.creativity, 'board-or-market');
  const originalCreatedAt = replayRecord.createdAt;

  const replay304Res = await fetch(`${baseUrl}/api/replays/${replayMeta.id}`, {
    headers: { 'If-None-Match': replayEtag },
  });
  assert.equal(replay304Res.status, 304);
  assert.equal(await replay304Res.text(), '');
  assert.equal(replay304Res.headers.get('etag'), replayEtag);
  assert.equal(replay304Res.headers.get('cache-control'), 'public, max-age=31536000, immutable');

  const missingReplayWildcard = await fetch(`${baseUrl}/api/replays/rpl-0000000000000000`, {
    headers: { 'If-None-Match': '*' },
  });
  assert.equal(missingReplayWildcard.status, 404);

  // Duplicate POST /api/replays returns identical ID and preserves original createdAt in D1.
  await pollUntil(() => Date.now() > Date.parse(originalCreatedAt) + 1, {
    timeoutMs: 5_000,
    intervalMs: 5,
    label: 'wall clock to advance past original replay createdAt',
  });
  const dupReplayPost = await fetch(`${baseUrl}/api/replays`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: replayPayloadBody,
  });
  assert.equal(dupReplayPost.status, 201);
  const dupReplayMeta = v.parse(replayMetaSchema, await dupReplayPost.json());
  assert.equal(dupReplayMeta.id, replayMeta.id);

  const dupReplayGet = await fetch(`${baseUrl}/api/replays/${replayMeta.id}`);
  assert.equal(dupReplayGet.status, 200);
  const dupReplayRecord = v.parse(replayRecordSchema, await dupReplayGet.json());
  assert.equal(dupReplayRecord.createdAt, originalCreatedAt);

  // Negative replay paths: malformed JSON (400), rulesetSchemaVersion mismatch (400), illegal ruleset (400), oversize (413)
  const malformedReplayRes = await fetch(`${baseUrl}/api/replays`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: '{"rulesetSchemaVersion":',
  });
  assert.equal(malformedReplayRes.status, 400);
  v.parse(errorBodySchema, await malformedReplayRes.json());

  const schemaMismatchResults = await Promise.all(
    [expectedSchemaVersion - 1, expectedSchemaVersion + 1].map(async (badVersion) => {
      const res = await fetch(`${baseUrl}/api/replays`, {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({
          rulesetSchemaVersion: badVersion,
          seed: 'workerd-seed-42',
          playerCount: 3,
          targetPoints: 18,
          ruleset: baseWireRuleset,
          actions: [{ type: 'draft-market-card', marketIdx: 0 }],
        }),
      });
      return { badVersion, status: res.status, body: await res.json() };
    }),
  );
  for (const { badVersion, status, body } of schemaMismatchResults) {
    assert.equal(
      status,
      400,
      `Expected 400 for rulesetSchemaVersion=${String(badVersion)}, got ${String(status)}`,
    );
    const parsedErr = v.parse(errorBodySchema, body);
    assert.match(parsedErr.error, /schema|version/i);
  }

  const illegalReplay = await fetch(`${baseUrl}/api/replays`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({
      rulesetSchemaVersion: expectedSchemaVersion,
      seed: 'workerd-seed-42',
      playerCount: 3,
      targetPoints: 18,
      ruleset: { ...baseWireRuleset, marketMode: 'blind-deck' },
      actions: [],
    }),
  });
  assert.equal(illegalReplay.status, 400);

  const oversizeReplay = await fetch(`${baseUrl}/api/replays`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: 'x'.repeat(256 * 1024 + 32),
  });
  assert.equal(oversizeReplay.status, 413);

  // 8b. Playtest feedback additive D1 table: 404 miss, 400 invalid, 200 put + upsert + get, immutable replay preserved
  const missingFb = await fetch(`${baseUrl}/api/replays/${replayMeta.id}/feedback`);
  assert.equal(missingFb.status, 404);

  // Real D1 foreign-key guard returns 404 (never 500) for a nonexistent replay ID
  const missingReplayPut = await fetch(`${baseUrl}/api/replays/rpl-0000000000000000/feedback`, {
    method: 'PUT',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ funRating: 4, tensionRating: 3, clarityRating: 4 }),
  });
  assert.equal(missingReplayPut.status, 404);

  const badFb = await fetch(`${baseUrl}/api/replays/${replayMeta.id}/feedback`, {
    method: 'PUT',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ funRating: 0, tensionRating: 3, clarityRating: 4 }),
  });
  assert.equal(badFb.status, 400);

  const fbPut = await fetch(`${baseUrl}/api/replays/${replayMeta.id}/feedback`, {
    method: 'PUT',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({
      funRating: 5,
      tensionRating: 4,
      clarityRating: 4,
      notes: 'Super tight endgame loop.',
      rulesetSummary: 'Kit 1 · open2',
      urlSearch: '?mk=open-2',
    }),
  });
  assert.equal(fbPut.status, 200);
  assert.equal(fbPut.headers.get('cache-control'), 'no-store');
  const fbGet = await fetch(`${baseUrl}/api/replays/${replayMeta.id}/feedback`);
  assert.equal(fbGet.status, 200);
  const fbSchema = v.object({
    replayId: v.string(),
    funRating: v.number(),
    tensionRating: v.number(),
    clarityRating: v.number(),
    notes: v.string(),
    rulesetSummary: v.string(),
    urlSearch: v.string(),
    updatedAt: v.string(),
  });
  const fbRecord = v.parse(fbSchema, await fbGet.json());
  assert.equal(fbRecord.replayId, replayMeta.id);
  assert.equal(fbRecord.funRating, 5);
  assert.equal(fbRecord.notes, 'Super tight endgame loop.');

  // Second PUT exercises real D1 ON CONFLICT(replay_id) DO UPDATE upsert
  const fbUpsert = await fetch(`${baseUrl}/api/replays/${replayMeta.id}/feedback`, {
    method: 'PUT',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({
      funRating: 4,
      tensionRating: 5,
      clarityRating: 5,
      notes: 'Updated after second look.',
      rulesetSummary: 'Kit 1 · open2',
      urlSearch: '?mk=open-2',
    }),
  });
  assert.equal(fbUpsert.status, 200);
  const fbUpsertedRecord = v.parse(
    fbSchema,
    await (await fetch(`${baseUrl}/api/replays/${replayMeta.id}/feedback`)).json(),
  );
  assert.equal(fbUpsertedRecord.funRating, 4);
  assert.equal(fbUpsertedRecord.tensionRating, 5);
  assert.equal(fbUpsertedRecord.clarityRating, 5);
  assert.equal(fbUpsertedRecord.notes, 'Updated after second look.');

  // Immutable GET /api/replays/:id ETag stays unchanged after attaching feedback
  const replayStillImmutable = await fetch(`${baseUrl}/api/replays/${replayMeta.id}`, {
    headers: { 'If-None-Match': replayEtag },
  });
  assert.equal(replayStillImmutable.status, 304);

  // 8c. Solo replays: POST (201, srpl-*) + GET (200 + 304) + duplicate preserves createdAt + feedback round-trip + negative 400s
  const soloSample = generateSoloReplayJson('the-other-you-cross-twin', 'workerd-solo-seed', 2);
  assert.equal(soloSample.actionCount, 2);

  const soloPost = await fetch(`${baseUrl}/api/replays`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: soloSample.json,
  });
  assert.equal(soloPost.status, 201);
  const soloMeta = v.parse(replayMetaSchema, await soloPost.json());
  assert.match(soloMeta.id, /^srpl-[0-9a-f]{16}$/);
  assert.equal(soloMeta.rulesetSchemaVersion, expectedSchemaVersion);
  assert.equal(soloMeta.actionCount, 2);

  const soloGet = await fetch(`${baseUrl}/api/replays/${soloMeta.id}`);
  assert.equal(soloGet.status, 200);
  const soloEtag = soloGet.headers.get('etag');
  assert.equal(soloEtag, `"${soloMeta.id}"`);
  assert.equal(soloGet.headers.get('cache-control'), 'public, max-age=31536000, immutable');
  const soloRawBody: unknown = await soloGet.json();
  const soloRecord = v.parse(soloReplayRecordSchema, soloRawBody);
  assert.equal(soloRecord.id, soloMeta.id);
  assert.equal(soloRecord.replay.seed, 'workerd-solo-seed');
  assert.equal(soloRecord.replay.actions.length, 2);
  assert.equal('ruleset' in soloRecord.replay, false);
  assert.equal('playerCount' in soloRecord.replay, false);
  const soloCreatedAt = soloRecord.createdAt;

  const solo304 = await fetch(`${baseUrl}/api/replays/${soloMeta.id}`, {
    headers: { 'If-None-Match': soloEtag },
  });
  assert.equal(solo304.status, 304);
  assert.equal(await solo304.text(), '');

  await pollUntil(() => Date.now() > Date.parse(soloCreatedAt) + 1, {
    timeoutMs: 5_000,
    intervalMs: 5,
    label: 'wall clock to advance past solo replay createdAt',
  });
  const soloDupPost = await fetch(`${baseUrl}/api/replays`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: soloSample.json,
  });
  assert.equal(soloDupPost.status, 201);
  const soloDupMeta = v.parse(replayMetaSchema, await soloDupPost.json());
  assert.equal(soloDupMeta.id, soloMeta.id);
  const soloDupRecord = v.parse(
    soloReplayRecordSchema,
    await (await fetch(`${baseUrl}/api/replays/${soloMeta.id}`)).json(),
  );
  assert.equal(soloDupRecord.createdAt, soloCreatedAt);

  const soloFbPut = await fetch(`${baseUrl}/api/replays/${soloMeta.id}/feedback`, {
    method: 'PUT',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({
      funRating: 5,
      tensionRating: 4,
      clarityRating: 5,
      notes: 'Clean Twin Sightline pacing.',
      rulesetSummary: 'Twin Sightline · 1P Solo',
      urlSearch: '?mode=solo&solo=the-other-you-cross-twin',
    }),
  });
  assert.equal(soloFbPut.status, 200);
  const soloFbRecord = v.parse(
    fbSchema,
    await (await fetch(`${baseUrl}/api/replays/${soloMeta.id}/feedback`)).json(),
  );
  assert.equal(soloFbRecord.replayId, soloMeta.id);
  assert.equal(soloFbRecord.funRating, 5);
  assert.equal(soloFbRecord.notes, 'Clean Twin Sightline pacing.');

  // Syntactically valid SoloAction that is illegal at game start -> SoloSession::replay_from 400
  const badSoloActionObj = v.parse(v.record(v.string(), v.unknown()), JSON.parse(soloSample.json));
  badSoloActionObj.actions = ['PassSealedPlacement'];
  const badSoloActionRes = await fetch(`${baseUrl}/api/replays`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(badSoloActionObj),
  });
  assert.equal(badSoloActionRes.status, 400);
  const badSoloErr = v.parse(errorBodySchema, await badSoloActionRes.json());
  assert.match(badSoloErr.error, /illegal action/i);
}
