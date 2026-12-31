import {
  CANONICAL_ONLINE_RULESET,
  createRuleset,
  INFINITE_PLAYMAT_RADIUS,
  RULESET_PRESETS,
  SOLO_PRESET_IDS,
} from '@lablife/engine';
import * as v from 'valibot';
import { describe, expect, test, vi } from 'vitest';
import { readResumeSummary, writeResumeSummary } from './prefs';
import {
  buildPlayersForOpponentMode,
  buildPlayersFromSearch,
  collectResolvedViolations,
  DEFAULT_RULESET,
  encodeNamesParam,
  getPlayConfigKey,
  inferUniformAiTier,
  parseAiDifficulty,
  parseAiSpeed,
  parseNamesParam,
  parsePlayerControl,
  playSearchSchema,
  resolveRulesetFromSearch,
  serializePlaySearch,
  toEdgeIdx,
} from './search';

describe('playtest URL search schemas & helpers', () => {
  test('parses valid compact /play URL params and falls back gracefully on invalid ones', () => {
    const valid = v.parse(playSearchSchema, {
      seed: '  deck-42  ',
      kit: 'kit3',
      bd: 'pm9',
      pu: 'optional',
      cm: 'canon3',
      players: '4',
      ai: 'az-club',
      target: '18',
      speed: 'fast',
      goals: '0',
    });

    expect(valid).toEqual({
      seed: 'deck-42',
      kit: 'kit3',
      bd: 'pm9',
      pu: 'optional',
      cm: 'canon3',
      players: 4,
      ai: 'az-club',
      target: 18,
      speed: 'fast',
      goals: false,
    });
    expect(valid.rx).toBeUndefined();
    expect(valid.seats).toBeUndefined();
    expect(valid.names).toBeUndefined();

    const invalid = v.parse(playSearchSchema, {
      seed: '   ',
      players: '99',
      ai: 'nonexistent',
      target: '1',
      speed: 'ludicrous',
      goals: 'maybe',
    });

    expect(invalid).toEqual({
      seed: undefined,
      players: undefined,
      ai: undefined,
      target: undefined,
      speed: undefined,
      goals: undefined,
    });
    expect(invalid.kit).toBeUndefined();
    expect(invalid.bd).toBeUndefined();
    expect(invalid.rx).toBeUndefined();
  });

  test('defaults to CANONICAL_ONLINE_RULESET and encodes compact Play Mat & kit alias URLs', () => {
    expect(DEFAULT_RULESET.id).toBe(CANONICAL_ONLINE_RULESET.id);

    const players = buildPlayersForOpponentMode(3, 'standard');
    expect(players.map((p) => p.control)).toEqual(['human', 'az-casual', 'az-casual']);

    const canonicalQuery = serializePlaySearch({
      seed: 'seed-1',
      ruleset: DEFAULT_RULESET,
      players,
      targetPoints: 20,
      speed: 'normal',
      goals: true,
    });
    expect(canonicalQuery.seed).toBe('seed-1');
    expect(canonicalQuery.kit).toBeUndefined();
    expect(canonicalQuery.bd).toBeUndefined();
    expect(canonicalQuery.rx).toBeUndefined();
    expect(canonicalQuery.players).toBeUndefined();
    expect(canonicalQuery.ai).toBeUndefined();

    const pmRuleset = createRuleset({
      ...DEFAULT_RULESET,
      infinitePlaymat: true,
      playmatRimMode: 'half9-loops',
      boardRadiusLimit: INFINITE_PLAYMAT_RADIUS,
      placementOverflowMode: 'replace-to-discard',
    });
    const pmQuery = serializePlaySearch({
      seed: 'seed-pm',
      ruleset: pmRuleset,
      basePreset: DEFAULT_RULESET,
      players,
      targetPoints: 20,
    });
    expect(pmQuery.bd).toBe('pm9');
    expect(pmQuery.kit).toBeUndefined();
    expect(pmQuery.rx).toBeUndefined();

    const resolvedPm = resolveRulesetFromSearch(v.parse(playSearchSchema, pmQuery));
    expect(resolvedPm.ruleset.infinitePlaymat).toBe(true);
    expect(resolvedPm.ruleset.playmatRimMode).toBe('half9-loops');
    expect(resolvedPm.policyValidation.ok).toBe(true);

    // Compact kit alias (`kit3`) resolves identically to full preset ID (`v8-kit3-max-bgg-open`)
    const kit3 = RULESET_PRESETS.find((r) => r.id === 'v8-kit3-max-bgg-open')!;
    const kit3Query = serializePlaySearch({
      seed: 'seed-k3',
      ruleset: kit3,
      basePreset: kit3,
      players,
      targetPoints: 20,
    });
    expect(kit3Query.kit).toBe('kit3');
    const resolvedShort = resolveRulesetFromSearch(v.parse(playSearchSchema, { kit: 'kit3' }));
    const resolvedFull = resolveRulesetFromSearch(
      v.parse(playSearchSchema, { kit: 'v8-kit3-max-bgg-open' }),
    );
    expect(resolvedShort.ruleset).toEqual(resolvedFull.ruleset);
    expect(resolvedShort.ruleset.knowHowMode).toBe('sanctuary');
    expect(resolvedShort.ruleset.optionalPower).toBe(true);

    // Older URLs overriding any of the 5 locked MP axes are locked back to canonical values
    const legacy = resolveRulesetFromSearch(
      v.parse(playSearchSchema, {
        seed: 'legacy-locked',
        de: 'sudden-death-only',
        kh: 'remove-and-draw',
        hz: 'canonical',
        pu: 'mandatory',
        to: 'move-first',
      }),
    );
    expect(legacy.ruleset).toMatchObject({
      deckExhaustionMode: 'reshuffle-then-sudden-death',
      knowHowMode: 'remove-only',
      mismatchPoints: 0,
      deadEndPenalty: -1,
      voidPoints: -1,
      optionalPower: true,
      turnOrderMode: 'choice-per-turn',
    });

    // Clamped basePreset prevents phantom diffs and leaked locked params across kit round-trips
    for (const kit of [undefined, 'kit1', 'kit2', 'kit3'] as const) {
      const resolved = resolveRulesetFromSearch(v.parse(playSearchSchema, { kit }));
      expect(resolved.ruleset).toEqual(resolved.basePreset);
      const reserialized = serializePlaySearch({
        seed: 'rt-seed',
        ruleset: resolved.ruleset,
        basePreset: resolved.basePreset,
        players,
        targetPoints: 20,
      });
      expect(reserialized.pu).toBeUndefined();
      expect(reserialized.to).toBeUndefined();
      expect(reserialized.hz).toBeUndefined();
      expect(reserialized.de).toBeUndefined();
      expect(reserialized.kh).toBeUndefined();
      expect(reserialized.rx).toBeUndefined();
    }

    // `ss=know-how&kh=remove-and-draw` keeps Know-How as Sanctuary while clamping rx=optionalPower:false
    const khSanctuary = resolveRulesetFromSearch(
      v.parse(playSearchSchema, {
        seed: 'kh-sanc-rt',
        ss: 'know-how',
        kh: 'remove-and-draw',
        rx: 'optionalPower:false',
      }),
    );
    expect(khSanctuary.ruleset.knowHowMode).toBe('sanctuary');
    expect(khSanctuary.ruleset.optionalPower).toBe(true);
    expect(khSanctuary.coherenceValidation.ok).toBe(true);
  });

  test('flags gated-off online variations explicitly when decoded from a shared URL', () => {
    const parsed = v.parse(playSearchSchema, {
      seed: 'gated-url',
      rx: 'sabotageCooldownTurns:2,placementOverflowMode:stack',
    });
    const resolved = resolveRulesetFromSearch(parsed);
    expect(resolved.policyValidation.ok).toBe(false);
    if (!resolved.policyValidation.ok) {
      expect(resolved.policyValidation.violations.map((x) => x.key).toSorted()).toEqual([
        'placementOverflowMode',
        'sabotageCooldownTurns',
      ]);
    }
  });

  test('round-trips mixed seat configurations and generates distinct config keys', () => {
    const parsed = v.parse(playSearchSchema, {
      seed: 'mix-1',
      players: '3',
      seats: 'human,az-club,human',
    });
    const players = buildPlayersFromSearch(parsed);
    expect(players.map((p) => p.control)).toEqual(['human', 'az-club', 'human']);

    const kit3 = RULESET_PRESETS.find((r) => r.id === 'v8-kit3-max-bgg-open')!;
    const key1 = getPlayConfigKey({
      seed: 'mix-1',
      ruleset: DEFAULT_RULESET,
      players,
      targetPoints: 20,
    });
    const key2 = getPlayConfigKey({
      seed: 'mix-1',
      ruleset: kit3,
      players,
      targetPoints: 20,
    });
    expect(key1).not.toBe(key2);
  });

  test('normalizes edge indices, AI/speed/control parsers, and pass-and-play serialization', () => {
    expect([0, 1, 2, 3, 4, 5, -1, 7].map(toEdgeIdx)).toEqual([0, 1, 2, 3, 4, 5, 5, 1]);
    expect(parseAiSpeed('fast')).toBe('fast');
    expect(parseAiSpeed('invalid', 'slow')).toBe('slow');
    expect(parseAiDifficulty('az-club')).toBe('az-club');
    expect(parseAiDifficulty('bogus', 'hard')).toBe('hard');
    expect(parsePlayerControl('human')).toBe('human');
    expect(parsePlayerControl('bogus', 'az-novice')).toBe('az-novice');

    const humanSeats = buildPlayersForOpponentMode(2, 'pass-and-play');
    expect(inferUniformAiTier(humanSeats)).toBeUndefined();
    const serialized = serializePlaySearch({
      seed: 'pnp-1',
      ruleset: DEFAULT_RULESET,
      players: humanSeats,
      targetPoints: 20,
      speed: 'paused',
      goals: false,
    });
    expect(serialized.seats).toBe('human,human');
    expect(serialized.speed).toBe('paused');
    expect(serialized.goals).toBe(false);
    expect(serialized.target).toBe(20);
  });

  test('preserves custom non-default player names safely in /play URL search params', () => {
    const basePlayers = buildPlayersForOpponentMode(3, 'standard');
    expect(encodeNamesParam(basePlayers)).toBeUndefined();

    const customPlayers = [
      { ...basePlayers[0]!, name: 'Mike, Sr.' },
      basePlayers[1]!, // stays default -> omitted slot
      { ...basePlayers[2]!, name: 'Captain %100' },
    ];
    const encoded = serializePlaySearch({
      seed: 'named-seed',
      ruleset: DEFAULT_RULESET,
      players: customPlayers,
      targetPoints: 20,
    });
    expect(encoded.names).toBe('Mike%2C%20Sr.,,Captain%20%25100');

    const parsed = v.parse(playSearchSchema, encoded);
    const restored = buildPlayersFromSearch(parsed);
    expect(restored.map((p) => p.name)).toEqual([
      'Mike, Sr.',
      basePlayers[1]!.name,
      'Captain %100',
    ]);

    // Malformed percent encoding and overlong names are bounded cleanly without throwing
    expect(parseNamesParam('%E0%A4%A,' + 'x'.repeat(60))).toEqual(['%E0%A4%A', 'x'.repeat(32)]);

    const keyDefault = getPlayConfigKey({
      seed: 'named-seed',
      ruleset: DEFAULT_RULESET,
      players: basePlayers,
      targetPoints: 20,
    });
    const keyNamed = getPlayConfigKey({
      seed: 'named-seed',
      ruleset: DEFAULT_RULESET,
      players: customPlayers,
      targetPoints: 20,
    });
    expect(keyNamed).not.toBe(keyDefault);
  });

  test('flags incoherent shared URL rulesets via coherenceValidation and collectResolvedViolations', () => {
    const dualSanctuary = resolveRulesetFromSearch(
      v.parse(playSearchSchema, { seed: 'bad-url-1', rx: 'knowHowMode:sanctuary' }),
    );
    expect(dualSanctuary.coherenceValidation.ok).toBe(false);
    expect(collectResolvedViolations(dualSanctuary).length).toBeGreaterThan(0);

    const luckSanctuary = resolveRulesetFromSearch(
      v.parse(playSearchSchema, { seed: 'bad-url-luck', rx: 'luckMode:sanctuary' }),
    );
    expect(luckSanctuary.coherenceValidation.ok).toBe(false);
    expect(collectResolvedViolations(luckSanctuary)[0]?.key).toBe('sanctuaryMode');

    const luckAndKnowHowSanctuary = resolveRulesetFromSearch(
      v.parse(playSearchSchema, {
        seed: 'bad-url-luck-kh',
        rx: 'luckMode:sanctuary,knowHowMode:sanctuary',
      }),
    );
    expect(luckAndKnowHowSanctuary.coherenceValidation.ok).toBe(false);
    expect(collectResolvedViolations(luckAndKnowHowSanctuary)[0]?.key).toBe('sanctuaryMode');

    const badCreativity = resolveRulesetFromSearch(
      v.parse(playSearchSchema, { seed: 'bad-url-2', cr: 'board-or-market' }),
    );
    expect(badCreativity.coherenceValidation.ok).toBe(false);
    expect(collectResolvedViolations(badCreativity)[0]?.key).toBe('creativityMode');

    const marketCrossroads = resolveRulesetFromSearch(
      v.parse(playSearchSchema, {
        seed: 'bad-url-3',
        mk: 'open-2',
        gs: 'crossroads3',
      }),
    );
    expect(marketCrossroads.coherenceValidation.ok).toBe(false);
    expect(collectResolvedViolations(marketCrossroads)[0]?.key).toBe('marketMode');

    const invalidOnly = resolveRulesetFromSearch(
      v.parse(playSearchSchema, {
        seed: 'bad-url-4',
        bd: 'bogus-board',
        rx: 'malformed-token,unknownKey:abc,optionalPower:maybe',
      }),
    );
    expect(invalidOnly.ruleset).toEqual(DEFAULT_RULESET);
    expect(invalidOnly.invalidTokens).toEqual([
      'bd=bogus-board',
      'malformed-token',
      'unknownKey:abc',
      'optionalPower:maybe',
    ]);
  });

  test('prevents pipe-delimited seed collisions in getPlayConfigKey and rejects non-decimal ints in search params', () => {
    const players = buildPlayersForOpponentMode(2, 'standard');
    const keyPipeSeed = getPlayConfigKey({
      seed: `a|${DEFAULT_RULESET.id}`,
      ruleset: DEFAULT_RULESET,
      players,
      targetPoints: 20,
    });
    const keyPlainSeed = getPlayConfigKey({
      seed: 'a',
      ruleset: createRuleset({ ...DEFAULT_RULESET, id: `${DEFAULT_RULESET.id}|canonical` }),
      players,
      targetPoints: 20,
    });
    expect(keyPipeSeed).not.toBe(keyPlainSeed);

    const badNums = v.parse(playSearchSchema, {
      players: '0x3',
      target: '1e1',
    });
    expect(badNums.players).toBeUndefined();
    expect(badNums.target).toBeUndefined();

    const blankNums = v.parse(playSearchSchema, {
      players: '',
      target: '   ',
    });
    expect(blankNums.players).toBeUndefined();
    expect(blankNums.target).toBeUndefined();
  });

  test('resumeSummarySchema only accepts /play or /play?... hrefs', () => {
    const storage = new Map<string, string>();
    vi.stubGlobal('window', {
      localStorage: {
        getItem: (k: string) => storage.get(k) ?? null,
        setItem: (k: string, val: string) => {
          storage.set(k, val);
        },
        removeItem: (k: string) => {
          storage.delete(k);
        },
      },
    });
    try {
      const base = {
        turn: 2,
        playerCount: 3,
        boardCount: 5,
        rulesetName: 'Canonical',
        updatedAt: 123456,
      };
      for (const goodHref of ['/play', '/play?seed=abc']) {
        writeResumeSummary({ ...base, href: goodHref });
        expect(readResumeSummary()?.href).toBe(goodHref);
      }
      for (const badHref of [
        '/playevil',
        '/play/subpath',
        '//evil.example/play',
        'https://x.test/play',
      ]) {
        storage.set('labyrinth-life.resume-game.v1', JSON.stringify({ ...base, href: badHref }));
        expect(readResumeSummary()).toBeNull();
      }
    } finally {
      vi.unstubAllGlobals();
    }
  });

  test('parses all 8 solo preset IDs and falls back cleanly on invalid solo values', () => {
    expect(SOLO_PRESET_IDS).toHaveLength(8);
    for (const id of SOLO_PRESET_IDS) {
      const parsed = v.parse(playSearchSchema, { mode: 'solo', solo: id });
      expect(parsed.mode).toBe('solo');
      expect(parsed.solo).toBe(id);
    }
    const invalid = v.parse(playSearchSchema, { mode: 'bogus', solo: 'not-a-preset' });
    expect(invalid.mode).toBeUndefined();
    expect(invalid.solo).toBeUndefined();
  });

  test('counts seed length in Unicode scalar values to match Rust Seed::new', () => {
    const emojis65 = '🦊'.repeat(65);
    expect(emojis65.length).toBe(130);
    expect(Array.from(emojis65)).toHaveLength(65);
    expect(v.parse(playSearchSchema, { seed: `  ${emojis65}  ` }).seed).toBe(emojis65);

    const emojis128 = '🦊'.repeat(128);
    expect(v.parse(playSearchSchema, { seed: emojis128 }).seed).toBe(emojis128);

    const emojis129 = '🦊'.repeat(129);
    expect(v.parse(playSearchSchema, { seed: emojis129 }).seed).toBeUndefined();
  });
});
