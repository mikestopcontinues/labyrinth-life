import {
  CANONICAL_ONLINE_RULESET,
  createRuleset,
  INFINITE_PLAYMAT_RADIUS,
  RULESET_PRESETS,
} from '@labyrinth-life/engine';
import * as v from 'valibot';
import { describe, expect, test } from 'vitest';
import {
  buildPlayersForOpponentMode,
  buildPlayersFromSearch,
  DEFAULT_RULESET,
  getPlayConfigKey,
  inferUniformAiTier,
  labSearchSchema,
  parseAiDifficulty,
  parseAiSpeed,
  parsePlayerControl,
  playSearchSchema,
  resolveRulesetFromSearch,
  serializePlaySearch,
  toEdgeIdx,
} from './search';

describe('playtest URL search schemas & helpers', () => {
  test('parses valid /play URL params and falls back gracefully on invalid ones', () => {
    const valid = v.parse(playSearchSchema, {
      seed: '  deck-42  ',
      kit: 'v8-kit3-max-bgg-open',
      rules: 'optionalPower:true,stepsPerMove:6',
      playmat: '1',
      players: '4',
      ai: 'az-club',
      target: '18',
      speed: 'fast',
      goals: '0',
    });

    expect(valid).toEqual({
      seed: 'deck-42',
      kit: 'v8-kit3-max-bgg-open',
      rules: 'optionalPower:true,stepsPerMove:6',
      playmat: true,
      players: 4,
      ai: 'az-club',
      seats: undefined,
      target: 18,
      speed: 'fast',
      goals: false,
    });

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
      kit: undefined,
      rules: undefined,
      playmat: undefined,
      players: undefined,
      ai: undefined,
      seats: undefined,
      target: undefined,
      speed: undefined,
      goals: undefined,
    });
  });

  test('defaults to CANONICAL_ONLINE_RULESET and encodes clean Play Mat / custom rule URLs', () => {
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
    expect(canonicalQuery).toEqual({
      seed: 'seed-1',
      kit: undefined,
      playmat: undefined,
      rules: undefined,
      players: undefined,
      ai: undefined,
      seats: undefined,
      target: undefined,
      speed: undefined,
      goals: undefined,
    });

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
    expect(pmQuery.playmat).toBe(true);
    expect(pmQuery.rules).toBeUndefined();

    const resolvedPm = resolveRulesetFromSearch(v.parse(playSearchSchema, pmQuery));
    expect(resolvedPm.ruleset.infinitePlaymat).toBe(true);
    expect(resolvedPm.ruleset.playmatRimMode).toBe('half9-loops');
    expect(resolvedPm.policyValidation.ok).toBe(true);
  });

  test('flags gated-off online variations explicitly when decoded from a shared URL', () => {
    const parsed = v.parse(playSearchSchema, {
      seed: 'gated-url',
      rules: 'sabotageCooldownTurns:2,placementOverflowMode:stack',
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

  test('parses /lab search params cleanly', () => {
    const parsed = v.parse(labSearchSchema, {
      games: '12',
      players: '2',
      ai: 'az-novice',
      a: 'v8-kit1-double-crown',
      b: 'v8-kit2-simpler-ring',
    });
    expect(parsed).toEqual({
      games: 12,
      players: 2,
      ai: 'az-novice',
      a: 'v8-kit1-double-crown',
      b: 'v8-kit2-simpler-ring',
    });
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
});
