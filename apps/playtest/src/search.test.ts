import {
  CANONICAL_RULESET,
  createRuleset,
  RULESET_PRESETS,
  SOLO_PRESET_IDS,
} from '@lablife/engine';
import * as v from 'valibot';
import { describe, expect, test, vi } from 'vitest';
import { readResumeSummary, writeResumeSummary } from './prefs';
import {
  buildPlayersForOpponentMode,
  buildPlayersFromSearch,
  DEFAULT_RULESET,
  encodeNamesParam,
  findMatchingPresetId,
  getPlayConfigKey,
  inferUniformAiTier,
  MAX_TARGET_POINTS,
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
  test('parses valid compact /play URL params across all 14 v13 axes and falls back cleanly on invalid ones', () => {
    const valid = v.parse(playSearchSchema, {
      seed: '  deck-42  ',
      kit: 'v13-pm18-canonical',
      bd: 'pm18',
      hm: 'ricochet',
      fh: 'bonus',
      gs: 'draw1-pick-hand',
      ss: 'know-how',
      sm: 'self-or-card',
      lk: 'draw2-keep3',
      ph: 'keep-goal-hand',
      cm: 'canon5',
      st: 'local-teleport',
      ca: 'peek-and-swap',
      ch: 'three-act-33-66',
      sh: 'enabled',
      gr: 'false',
      players: '4',
      ai: 'az-club',
      target: String(MAX_TARGET_POINTS),
      speed: 'fast',
      goals: '0',
    });

    expect(valid).toEqual({
      seed: 'deck-42',
      kit: 'v13-pm18-canonical',
      bd: 'pm18',
      hm: 'ricochet',
      fh: 'bonus',
      gs: 'draw1-pick-hand',
      ss: 'know-how',
      sm: 'self-or-card',
      lk: 'draw2-keep3',
      ph: 'keep-goal-hand',
      cm: 'canon5',
      st: 'local-teleport',
      ca: 'peek-and-swap',
      ch: 'three-act-33-66',
      sh: 'enabled',
      gr: 'false',
      players: 4,
      ai: 'az-club',
      target: MAX_TARGET_POINTS,
      speed: 'fast',
      goals: false,
    });
    expect(valid.seats).toBeUndefined();
    expect(valid.names).toBeUndefined();

    const invalid = v.parse(playSearchSchema, {
      seed: '   ',
      players: '99',
      ai: 'nonexistent',
      target: String(MAX_TARGET_POINTS + 1),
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
  });

  test('defaults to CANONICAL_RULESET and round-trips compact v13 presets and axis diffs', () => {
    expect(DEFAULT_RULESET).toEqual(CANONICAL_RULESET);
    expect(MAX_TARGET_POINTS).toBe(50);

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
    expect(canonicalQuery.players).toBeUndefined();
    expect(canonicalQuery.ai).toBeUndefined();

    const pmPreset = RULESET_PRESETS.find((r) => r.id === 'v13-pm18-canonical')!;
    const pmQuery = serializePlaySearch({
      seed: 'seed-pm',
      ruleset: pmPreset.spec,
      basePresetId: RULESET_PRESETS[0].id,
      players,
      targetPoints: 20,
    });
    expect(pmQuery.bd).toBe('pm18');
    expect(pmQuery.kit).toBeUndefined();

    const resolvedPm = resolveRulesetFromSearch(v.parse(playSearchSchema, pmQuery));
    expect(resolvedPm.ruleset.board).toBe('pm18');
    expect(resolvedPm.invalidTokens).toEqual([]);

    const singleCard = RULESET_PRESETS.find((r) => r.id === 'v13-single-card-sanctuary')!;
    const singleCardQuery = serializePlaySearch({
      seed: 'seed-sc',
      ruleset: singleCard.spec,
      basePresetId: singleCard.id,
      players,
      targetPoints: 20,
    });
    expect(singleCardQuery.kit).toBe('v13-single-card-sanctuary');
    expect(singleCardQuery.sm).toBeUndefined();
    expect(findMatchingPresetId(singleCard.spec)).toBe('v13-single-card-sanctuary');

    const resolvedSc = resolveRulesetFromSearch(
      v.parse(playSearchSchema, { kit: 'v13-single-card-sanctuary' }),
    );
    expect(resolvedSc.ruleset).toEqual(singleCard.spec);
    expect(resolvedSc.ruleset.defense).toEqual({
      slot: 'know-how',
      sanctuary: 'self-or-card',
      luck: 'draw3-keep3',
      philosophy: 'discard-blind-top',
    });

    // Every preset round-trips with zero phantom axis diffs
    for (const preset of RULESET_PRESETS) {
      const resolved = resolveRulesetFromSearch(v.parse(playSearchSchema, { kit: preset.id }));
      expect(resolved.ruleset).toEqual(preset.spec);
      expect(resolved.baseSpec).toEqual(preset.spec);
      expect(resolved.invalidTokens).toEqual([]);
      const reserialized = serializePlaySearch({
        seed: 'rt-seed',
        ruleset: resolved.ruleset,
        basePresetId: resolved.basePresetId,
        players,
        targetPoints: preset.targetPointsByPlayerCount[3] ?? 20,
      });
      expect(reserialized.bd).toBeUndefined();
      expect(reserialized.sm).toBeUndefined();
      expect(reserialized.ss).toBeUndefined();
      expect(reserialized.cm).toBeUndefined();
      expect(reserialized.ca).toBeUndefined();
    }
  });

  test('reports invalid axis tokens cleanly while preserving canonical fallback values', () => {
    const resolved = resolveRulesetFromSearch(
      v.parse(playSearchSchema, {
        seed: 'bad-url-tokens',
        bd: 'pm9',
        st: 'invalid-stealth',
        cm: 'canon5',
      }),
    );
    expect(resolved.ruleset.board).toBe('open');
    expect(resolved.ruleset.stealth).toBe('white-only');
    expect(resolved.ruleset.command).toBe('canon5');
    expect(resolved.invalidTokens).toContain('bd=pm9');
    expect(resolved.invalidTokens).toContain('st=invalid-stealth');
  });

  test('round-trips mixed seat configurations and generates distinct config keys', () => {
    const parsed = v.parse(playSearchSchema, {
      seed: 'mix-1',
      players: '3',
      seats: 'human,az-club,human',
    });
    const players = buildPlayersFromSearch(parsed);
    expect(players.map((p) => p.control)).toEqual(['human', 'az-club', 'human']);

    const sc = RULESET_PRESETS.find((r) => r.id === 'v13-single-card-sanctuary')!;
    const key1 = getPlayConfigKey({
      seed: 'mix-1',
      ruleset: DEFAULT_RULESET,
      players,
      targetPoints: 20,
    });
    const key2 = getPlayConfigKey({
      seed: 'mix-1',
      ruleset: sc.spec,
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
      { ...basePlayers[0], name: 'Mike, Sr.' },
      basePlayers[1],
      { ...basePlayers[2], name: 'Captain %100' },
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
    expect(restored.map((p) => p.name)).toEqual(['Mike, Sr.', basePlayers[1].name, 'Captain %100']);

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

  test('prevents pipe-delimited seed collisions in getPlayConfigKey and rejects non-decimal ints in search params', () => {
    const players = buildPlayersForOpponentMode(2, 'standard');
    const keyPipeSeed = getPlayConfigKey({
      seed: 'a|v13-open-canonical',
      ruleset: DEFAULT_RULESET,
      players,
      targetPoints: 20,
    });
    const keyPlainSeed = getPlayConfigKey({
      seed: 'a',
      ruleset: createRuleset({ command: 'canon5' }),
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

  test('round-trips gs=keep-goal-hand cleanly across URL schema, serializer, and resolver', () => {
    const players = buildPlayersForOpponentMode(2, 'standard');
    const keepGoalRuleset = createRuleset({ goalSwap: 'keep-goal-hand' });
    const parsed = v.parse(playSearchSchema, { seed: 'void-kgh', gs: 'keep-goal-hand' });
    expect(parsed.gs).toBe('keep-goal-hand');

    const resolved = resolveRulesetFromSearch(parsed);
    expect(resolved.ruleset.goalSwap).toBe('keep-goal-hand');
    expect(resolved.invalidTokens).toEqual([]);

    const serialized = serializePlaySearch({
      seed: 'void-kgh',
      ruleset: keepGoalRuleset,
      basePresetId: RULESET_PRESETS[0].id,
      players,
      targetPoints: 20,
    });
    expect(serialized.gs).toBe('keep-goal-hand');

    const roundtripped = resolveRulesetFromSearch(v.parse(playSearchSchema, serialized));
    expect(roundtripped.ruleset).toEqual(keepGoalRuleset);
    expect(roundtripped.invalidTokens).toEqual([]);
  });
});
