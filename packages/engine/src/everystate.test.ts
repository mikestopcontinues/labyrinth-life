import fs from 'node:fs/promises';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import type { RulesetSpec } from '@lablife/contract';
import { check, conform, init } from 'everystate';
import { beforeAll, describe, expect, test } from 'vitest';
import { chooseAiAction, createAiRng } from './ai';
import { PLAYER_COLORS } from './deck';
import { applyAction, createGame, getActingPlayerIndex } from './engine';
import {
  formatTraceJsonl,
  mapActionToSpec,
  recordGameTrace,
  toSpecObservation,
  type SpecObservation,
} from './trace';
import type { GameState, PlayerConfig } from './types';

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

  test('LabyrinthLife v13: spec simulates cleanly and real headless traces conform across 2P–6P and new phases', async () => {
    const spec = await loadSpec('LabyrinthLife');
    const simRes = check({
      ...spec,
      simulate: { traces: 100, depth: 80, seed: 42 },
    });
    expect(simRes.result.status).toBe('ok');

    const cases: readonly {
      readonly seed: string;
      readonly playerCount: number;
      readonly targetPoints: number;
      readonly ruleset?: Partial<RulesetSpec>;
    }[] = [
      { seed: 'conform-v13-open', playerCount: 2, targetPoints: 14 },
      { seed: 'conform-v13-pm18', playerCount: 2, targetPoints: 14, ruleset: { board: 'pm18' } },
      {
        seed: 'conform-v13-card-sanctuary',
        playerCount: 3,
        targetPoints: 14,
        ruleset: {
          defense: {
            slot: 'know-how',
            sanctuary: 'self-or-card',
            luck: 'draw3-keep3',
            philosophy: 'discard-draw2-pick1',
          },
          charm: 'flip-and-peek',
          chapters: 'midlife-50',
        },
      },
      {
        seed: 'conform-v13-peek-swap-keep-goal',
        playerCount: 2,
        targetPoints: 14,
        ruleset: {
          goalSwap: 'draw1-pick-hand',
          charm: 'peek-and-swap',
          stealth: 'local-teleport',
          defense: {
            slot: 'know-how',
            sanctuary: 'self-and-card',
            luck: 'draw2-keep3',
            philosophy: 'keep-goal-hand',
          },
          chapters: 'three-act-33-66',
          sideHustle: 'greed-only',
        },
      },
      {
        seed: 'conform-v13-luck-sanctuary',
        playerCount: 4,
        targetPoints: 12,
        ruleset: {
          board: 'pm18',
          hazardMove: 'ricochet',
          freshHex: 'once-per-turn',
          defense: {
            slot: 'luck',
            sanctuary: 'card-only',
            philosophy: 'discard-draw1-hand',
          },
          command: 'canon5',
          sideHustle: 'know-how-only',
        },
      },
      {
        seed: 'conform-v13-5p-chapters',
        playerCount: 5,
        targetPoints: 12,
        ruleset: {
          charm: 'peek-and-swap',
          goalSwap: 'blind-top',
          chapters: 'late-twist-66',
          sideHustle: 'luck-only',
        },
      },
      {
        seed: 'conform-v13-6p-pm18',
        playerCount: 6,
        targetPoints: 10,
        ruleset: {
          board: 'pm18',
          stealth: 'white-or-same-card',
          defense: {
            slot: 'philosophy',
            sanctuary: 'self-or-card',
            luck: 'replace-hand',
          },
        },
      },
    ];

    for (const c of cases) {
      const traceRes = recordGameTrace({
        seed: c.seed,
        playerCount: c.playerCount,
        difficulty: 'medium',
        targetPoints: c.targetPoints,
        ruleset: c.ruleset,
      });
      expect(traceRes.ok).toBe(true);
      if (!traceRes.ok) continue;
      const { observations, finalState } = traceRes.value;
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

  test('LabyrinthLife v13: small-deck exhaustive check passes and conform negative controls reject illegal phase jumps and card leaks', async () => {
    const smallSpec = await loadSpec('LabyrinthLife', 'LabyrinthLifeSmall');
    const exhaustiveRes = check(smallSpec);
    expect(exhaustiveRes.result.status).toBe('ok');
    expect(exhaustiveRes.result.distinct).toBeGreaterThan(1000);

    const spec = await loadSpec('LabyrinthLife');
    const traceRes = recordGameTrace({
      seed: 'conform-negative-controls-v13',
      playerCount: 2,
      difficulty: 'medium',
      targetPoints: 8,
    });
    expect(traceRes.ok).toBe(true);
    if (!traceRes.ok) return;
    const baseline = traceRes.value.observations;
    expect(baseline.length).toBeGreaterThan(10);

    expect(baseline.slice(1).every((obs) => typeof obs.action === 'string')).toBe(true);
    const baselineConf = conform({ ...spec, trace: formatTraceJsonl(baseline) });
    expect(baselineConf.status).toBe('conforms');

    // Negative control 1: illegal phase jump (setup-goal -> move)
    const illegalJumpTrace: SpecObservation[] = [
      baseline[0]!,
      {
        action: 'SetupGoal',
        state: { ...baseline[1]!.state, phase: 'move' },
      },
    ];
    expect(conform({ ...spec, trace: formatTraceJsonl(illegalJumpTrace) }).status).toBe('mismatch');

    // Negative control 2: illegal action label for a valid state
    const illegalActionTrace: SpecObservation[] = [
      baseline[0]!,
      {
        action: 'PlayCard',
        state: baseline[1]!.state,
      },
    ];
    expect(conform({ ...spec, trace: formatTraceJsonl(illegalActionTrace) }).status).toBe(
      'mismatch',
    );

    // Negative control 3: card conservation leak
    const leakIdx = baseline.findIndex((obs, idx) => idx > 0 && obs.state.deckCount > 0);
    expect(leakIdx).toBeGreaterThan(0);
    const leakedTrace = baseline.slice(0, leakIdx + 1).map((obs, idx) =>
      idx === leakIdx
        ? {
            ...obs,
            state: { ...obs.state, deckCount: obs.state.deckCount - 1 },
          }
        : obs,
    );
    const leakConf = conform({ ...spec, trace: formatTraceJsonl(leakedTrace) });
    expect(leakConf.status).not.toBe('conforms');
    expect(['mismatch', 'invariant']).toContain(leakConf.status);
  });

  test('LabyrinthLife v13: step-level card conservation holds across PeekAndSwap and KeepGoalHand', async () => {
    const spec = await loadSpec('LabyrinthLife');
    const players: PlayerConfig[] = [
      { name: 'P1', control: 'medium', color: PLAYER_COLORS[0]! },
      { name: 'P2', control: 'medium', color: PLAYER_COLORS[1]! },
    ];
    let state: GameState = createGame({
      seed: 'v13-conservation-step-check',
      players,
      targetPoints: 16,
      ruleset: {
        charm: 'peek-and-swap',
        goalSwap: 'draw1-pick-hand',
        defense: {
          slot: 'know-how',
          sanctuary: 'self-or-card',
          luck: 'draw3-keep3',
          philosophy: 'keep-goal-hand',
        },
        chapters: 'three-act-33-66',
      },
    });
    const rng = createAiRng('v13-cons-rng');
    const observations: SpecObservation[] = [toSpecObservation(state)];
    for (let i = 0; i < 600 && state.phase.kind !== 'game-over'; i++) {
      const actor = getActingPlayerIndex(state);
      const control = state.players[actor]?.control ?? 'medium';
      const action = chooseAiAction(state, control === 'human' ? 'medium' : control, rng);
      const next = applyAction(state, action);
      expect(next.ok).toBe(true);
      if (!next.ok) break;
      state = next.value;
      const obs = toSpecObservation(state, mapActionToSpec(action, state));
      expect(obs.state.totalCards).toBe(120);
      observations.push(obs);
    }
    const conf = conform({ ...spec, trace: formatTraceJsonl(observations) });
    expect(conf.status).toBe('conforms');
    expect(conf.matched).toBe(observations.length);
  });

  test('LabyrinthLife v13: Void GoalSwap keep-goal-hand conserves cards and conforms across ChooseVoidGoal -> PickGoalFromHand', async () => {
    const spec = await loadSpec('LabyrinthLife');
    const players: PlayerConfig[] = [
      { name: 'P1', control: 'medium', color: PLAYER_COLORS[0]! },
      { name: 'P2', control: 'medium', color: PLAYER_COLORS[1]! },
    ];
    let sawVoidSwapToHand = false;

    for (let seedIdx = 0; seedIdx < 16 && !sawVoidSwapToHand; seedIdx++) {
      let state: GameState = createGame({
        seed: `v13-void-keep-goal-hand-${String(seedIdx)}`,
        players,
        targetPoints: 18,
        ruleset: {
          board: 'pm18',
          goalSwap: 'keep-goal-hand',
          defense: {
            slot: 'know-how',
            sanctuary: 'self-or-perim',
            luck: 'draw3-keep3',
            philosophy: 'discard-blind-top',
          },
        },
      });
      const rng = createAiRng(`v13-void-kgh-rng-${String(seedIdx)}`);
      const observations: SpecObservation[] = [toSpecObservation(state)];
      for (let i = 0; i < 600 && state.phase.kind !== 'game-over'; i++) {
        const prevPhase = state.phase.kind;
        const actor = getActingPlayerIndex(state);
        const control = state.players[actor]?.control ?? 'medium';
        const action =
          prevPhase === 'choose-void-goal'
            ? ({ type: 'choose-void-goal', swapGoal: true } as const)
            : chooseAiAction(state, control === 'human' ? 'medium' : control, rng);
        const next = applyAction(state, action);
        expect(next.ok).toBe(true);
        if (!next.ok) break;
        const nextPhaseKind: GameState['phase']['kind'] = next.value.phase.kind;
        state = next.value;
        if (prevPhase === 'choose-void-goal' && nextPhaseKind === 'pick-goal-from-hand') {
          sawVoidSwapToHand = true;
        }
        const obs = toSpecObservation(state, mapActionToSpec(action, state));
        expect(obs.state.totalCards).toBe(120);
        observations.push(obs);
      }
      const conf = conform({ ...spec, trace: formatTraceJsonl(observations) });
      expect(conf.status).toBe('conforms');
      expect(conf.matched).toBe(observations.length);
    }

    expect(sawVoidSwapToHand).toBe(true);
  });
});
