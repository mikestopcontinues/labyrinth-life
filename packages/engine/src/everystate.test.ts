import fs from 'node:fs/promises';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { check, conform, init } from 'everystate';
import { beforeAll, describe, expect, test } from 'vitest';
import { RULESET_PRESETS } from './ruleset';
import { formatTraceJsonl, recordGameTrace } from './trace';

const here = path.dirname(fileURLToPath(import.meta.url));
const specDir = path.resolve(here, '../../../spec');

const loadSpec = async (name: string, cfgName = name) => {
  const [tla, cfg] = await Promise.all([
    fs.readFile(path.join(specDir, `${name}.tla`), 'utf8'),
    fs.readFile(path.join(specDir, `${cfgName}.cfg`), 'utf8'),
  ]);
  return { root: name, modules: { [name]: tla }, config: cfg };
};

beforeAll(async () => {
  await init();
});

describe('everystate formal TLA+ verification', () => {
  test('PowerChains: canonical repeats-vanish rule passes exhaustively (chainDepth <= 4) while naive PDF rules violate BoundedChain', async () => {
    const guarded = await loadSpec('PowerChains');
    const guardedRes = check(guarded);
    expect(guardedRes.result.status).toBe('ok');
    expect(guardedRes.result.distinct).toBeGreaterThan(100);

    const naive = await loadSpec('PowerChains', 'PowerChainsNaive');
    const naiveRes = check(naive);
    expect(naiveRes.result.status).toBe('invariant');
    expect(naiveRes.result.name).toBe('BoundedChain');
  });

  test('DeckExhaustion: canonical reshuffle-discard and guarded Sudden Death pass exhaustively while naive PDF rules violate NoEmptyArmageddonLoop', async () => {
    const canonical = await loadSpec('DeckExhaustion');
    const canonicalRes = check(canonical);
    expect(canonicalRes.result.status).toBe('ok');
    expect(canonicalRes.result.distinct).toBeGreaterThan(20);

    const suddenDeath = await loadSpec('DeckExhaustion', 'DeckExhaustionSuddenDeath');
    const sdRes = check(suddenDeath);
    expect(sdRes.result.status).toBe('ok');
    expect(sdRes.result.distinct).toBeGreaterThan(100);

    const naive = await loadSpec('DeckExhaustion', 'DeckExhaustionNaive');
    const naiveRes = check(naive);
    expect(naiveRes.result.status).toBe('invariant');
    expect(naiveRes.result.name).toBe('NoEmptyArmageddonLoop');
  });

  test('LabyrinthLife: spec simulates cleanly and real headless traces conform across Canonical, Infinite Play Mat, and PDF Classic', async () => {
    const spec = await loadSpec('LabyrinthLife');
    const simRes = check({
      ...spec,
      simulate: { traces: 100, depth: 80, seed: 42 },
    });
    expect(simRes.result.status).toBe('ok');

    const playmatPreset = RULESET_PRESETS.find((r) => r.id === 'infinite-playmat')!;
    const pdfClassicPreset = RULESET_PRESETS.find((r) => r.id === 'sudden-death-armageddon')!;

    const cases = [
      { seed: 'conform-canonical', playerCount: 2, ruleset: undefined, targetPoints: 12 },
      { seed: 'conform-playmat', playerCount: 2, ruleset: playmatPreset, targetPoints: 12 },
      { seed: 'conform-classic', playerCount: 2, ruleset: pdfClassicPreset, targetPoints: 12 },
      {
        seed: 'conform-v7-play-then-move',
        playerCount: 2,
        ruleset: {
          turnOrderMode: 'play-then-move' as const,
          luckMode: 'draw2-keep3' as const,
          matchPoints: 3,
        },
        targetPoints: 14,
      },
      {
        seed: 'conform-v10-draw2-pick1',
        playerCount: 2,
        ruleset: {
          turnOrderMode: 'play-then-move' as const,
          luckMode: 'top-deck-power' as const,
          commandMode: 'hijack-score' as const,
          commandSteps: 3,
          optionalPower: true,
          voidBehavior: 'optional-swap' as const,
          goalSwapMode: 'draw2-pick1' as const,
          freshHexMode: 'once-per-turn' as const,
          matchPoints: 3,
          mismatchPoints: 0,
          deadEndPenalty: -1,
          voidPoints: -1,
        },
        targetPoints: 24,
      },
      {
        seed: 'conform-v10-crossroads3-no-reshuffle',
        playerCount: 2,
        ruleset: {
          turnOrderMode: 'choice-per-turn' as const,
          luckMode: 'draw3-keep3' as const,
          knowHowMode: 'sanctuary' as const,
          sanctuaryMode: 'perimeter-and-inhabitants' as const,
          deckExhaustionMode: 'sudden-death-only' as const,
          voidBehavior: 'optional-swap' as const,
          goalSwapMode: 'crossroads3' as const,
          freshHexMode: 'exclude-turn-start' as const,
          hazardMoveMode: 'ricochet-walls-stop-void' as const,
          matchPoints: 3,
          mismatchPoints: 0,
          deadEndPenalty: -1,
          voidPoints: -1,
        },
        targetPoints: 24,
      },
      {
        seed: 'conform-3p-crossroads3',
        playerCount: 3,
        ruleset: {
          turnOrderMode: 'choice-per-turn' as const,
          voidBehavior: 'optional-swap' as const,
          goalSwapMode: 'crossroads3' as const,
          matchPoints: 3,
          mismatchPoints: 0,
          deadEndPenalty: -1,
          voidPoints: -1,
        },
        targetPoints: 18,
      },
      {
        seed: 'conform-4p-sanctuary-deviance',
        playerCount: 4,
        ruleset: {
          turnOrderMode: 'play-then-move' as const,
          devianceMode: 'sanctuary' as const,
          sanctuaryMode: 'self-and-perimeter' as const,
          knowHowMode: 'remove-and-draw' as const,
          luckMode: 'draw2-keep3' as const,
          matchPoints: 3,
          mismatchPoints: 0,
          deadEndPenalty: -1,
          voidPoints: -1,
        },
        targetPoints: 16,
      },
      {
        seed: 'conform-v12-open3-chapters',
        playerCount: 3,
        ruleset: {
          turnOrderMode: 'choice-per-turn' as const,
          marketMode: 'open3' as const,
          creativityMode: 'board-or-market' as const,
          faithMode: 'table-goal-fallback' as const,
          chaptersMode: 'midlife-50' as const,
          greedReinvention: true,
          sideHustleMode: 'luck-only' as const,
          lastLapFinale: true,
          voidBehavior: 'optional-swap' as const,
          matchPoints: 3,
          mismatchPoints: 0,
          deadEndPenalty: -1,
          voidPoints: -1,
        },
        targetPoints: 16,
      },
      {
        seed: 'conform-v12-twin-explorers',
        playerCount: 2,
        ruleset: {
          turnOrderMode: 'choice-per-turn' as const,
          marketMode: 'open2' as const,
          twoPlayerMode: 'twin-explorers-min' as const,
          chaptersMode: 'three-act-33-66' as const,
          voidBehavior: 'optional-swap' as const,
          matchPoints: 3,
          mismatchPoints: 0,
          deadEndPenalty: -1,
          voidPoints: -1,
        },
        targetPoints: 14,
      },
      {
        seed: 'conform-v12-twin-sum-midstride-greed',
        playerCount: 2,
        ruleset: {
          twoPlayerMode: 'twin-explorers-sum' as const,
          midStridePlay: true,
          sideHustleMode: 'greed-only' as const,
          overdriveMode: 'lower-target-by-two' as const,
          deckExhaustionMode: 'reshuffle-discard' as const,
          voidBehavior: 'optional-swap' as const,
          matchPoints: 3,
          mismatchPoints: 0,
          deadEndPenalty: -1,
          voidPoints: -1,
        },
        targetPoints: 14,
      },
      {
        seed: 'conform-v12-allcards-overdrive-midstride',
        playerCount: 2,
        ruleset: {
          connectivityMode: 'all-cards' as const,
          overdriveMode: 'bonus-match-point' as const,
          midStridePlay: true,
          sideHustleMode: 'greed-only' as const,
          deckExhaustionMode: 'reshuffle-discard' as const,
          optionalPower: true,
          matchPoints: 3,
          mismatchPoints: 0,
          deadEndPenalty: -1,
          voidPoints: -1,
        },
        targetPoints: 12,
      },
    ];

    for (const c of cases) {
      const { observations, finalState } = recordGameTrace({
        seed: c.seed,
        playerCount: c.playerCount,
        difficulty: 'medium',
        targetPoints: c.targetPoints,
        ruleset: c.ruleset,
      });
      const jsonl = formatTraceJsonl(observations);
      const seatCount = finalState.players.length;
      const caseSpec =
        seatCount === 2
          ? spec
          : {
              ...spec,
              config: spec.config.replace('NumPlayers = 2', `NumPlayers = ${seatCount}`),
            };
      const conf = conform({
        ...caseSpec,
        trace: jsonl,
      });
      expect(conf.status).toBe('conforms');
      expect(conf.matched).toBe(observations.length);
    }
  });
});
