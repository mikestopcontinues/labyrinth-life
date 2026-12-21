import { getDefaultTargetPoints, RULESET_PRESETS } from '@labyrinth-life/engine';
import * as v from 'valibot';
import { describe, expect, test } from 'vitest';
import {
  buildPlayersFromSearch,
  labSearchSchema,
  playtestSearchSchema,
  resolveRulesetPreset,
  serializePlaytestSearch,
  toEdgeIdx,
} from './search';

describe('playtest URL search schemas and helpers', () => {
  test('parses valid playtest search params via StandardSchemaV1 / Valibot', () => {
    const parsed = v.parse(playtestSearchSchema, {
      seed: '  deck-42  ',
      kit: 'v8-kit2-simpler-ring',
      players: '4',
      ai: 'az-club',
      target: '18',
      speed: 'fast',
      goals: 'false',
    });

    expect(parsed).toEqual({
      seed: 'deck-42',
      kit: 'v8-kit2-simpler-ring',
      players: 4,
      ai: 'az-club',
      seats: undefined,
      target: 18,
      speed: 'fast',
      goals: false,
    });

    const players = buildPlayersFromSearch(parsed);
    expect(players).toHaveLength(4);
    expect(players[0]?.control).toBe('human');
    expect(players.slice(1).every((p) => p.control === 'az-club')).toBe(true);
    expect(resolveRulesetPreset(parsed.kit).id).toBe('v8-kit2-simpler-ring');
  });

  test('falls back cleanly per field when individual search params are malformed', () => {
    const parsed = v.parse(playtestSearchSchema, {
      seed: 'valid-seed',
      players: '999',
      ai: 'not-a-tier',
      target: 'abc',
      speed: 'ludicrous',
    });

    expect(parsed.seed).toBe('valid-seed');
    expect(parsed.players).toBeUndefined();
    expect(parsed.ai).toBeUndefined();
    expect(parsed.target).toBeUndefined();
    expect(parsed.speed).toBeUndefined();
  });

  test('serializes uniform AI games concisely and custom lineups via seats', () => {
    const kit = RULESET_PRESETS[0]!;
    const uniformPlayers = buildPlayersFromSearch({
      seed: 's1',
      kit: kit.id,
      players: 3,
      ai: 'az-novice',
      seats: undefined,
      target: undefined,
      speed: undefined,
      goals: undefined,
    });

    const compact = serializePlaytestSearch({
      seed: 's1',
      ruleset: kit,
      players: uniformPlayers,
      targetPoints: getDefaultTargetPoints(3, kit),
      speed: 'normal',
      goals: true,
    });
    expect(compact).toEqual({
      seed: 's1',
      kit: kit.id,
      players: 3,
      ai: 'az-novice',
      seats: undefined,
      target: undefined,
      speed: undefined,
      goals: undefined,
    });

    const mixedPlayers = buildPlayersFromSearch({
      seed: 's2',
      kit: kit.id,
      players: undefined,
      ai: undefined,
      seats: 'human,medium,az-expert',
      target: undefined,
      speed: undefined,
      goals: undefined,
    });
    const mixed = serializePlaytestSearch({
      seed: 's2',
      ruleset: kit,
      players: mixedPlayers,
      targetPoints: 25,
      speed: 'paused',
      goals: false,
    });
    expect(mixed).toEqual({
      seed: 's2',
      kit: kit.id,
      players: 3,
      ai: undefined,
      seats: 'human,medium,az-expert',
      target: 25,
      speed: 'paused',
      goals: false,
    });
  });

  test('parses Balance Lab search params and normalizes edge indices', () => {
    const lab = v.parse(labSearchSchema, {
      games: '16',
      players: '2',
      ai: 'az-casual',
      a: 'v8-kit1-double-crown',
      b: 'v8-kit1-playmat-pm9',
    });
    expect(lab).toEqual({
      games: 16,
      players: 2,
      ai: 'az-casual',
      a: 'v8-kit1-double-crown',
      b: 'v8-kit1-playmat-pm9',
    });

    expect(toEdgeIdx(-1)).toBe(5);
    expect(toEdgeIdx(6)).toBe(0);
    expect(toEdgeIdx(8)).toBe(2);
  });
});
