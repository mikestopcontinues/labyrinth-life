import fs from 'node:fs/promises';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { check, conform, init } from 'everystate';
import { beforeAll, describe, expect, test } from 'vitest';
import { chooseAiAction, createAiRng } from './ai';
import { PLAYER_COLORS } from './deck';
import { applyAction, createGame, getActingPlayerIndex } from './engine';
import { RULESET_PRESETS } from './ruleset';
import {
  formatTraceJsonl,
  mapActionToSpec,
  recordGameTrace,
  toSpecObservation,
  type SpecObservation,
} from './trace';
import type { GameAction, GameState, PlayerConfig, RulesetConfig } from './types';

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
      {
        seed: 'conform-5p-canonical-open3-lastlap',
        playerCount: 5,
        ruleset: {
          turnOrderMode: 'choice-per-turn' as const,
          marketMode: 'open3' as const,
          lastLapFinale: true,
          voidBehavior: 'optional-swap' as const,
          matchPoints: 3,
          mismatchPoints: 0,
          deadEndPenalty: -1,
          voidPoints: -1,
        },
        targetPoints: 12,
      },
      {
        seed: 'conform-6p-playmat-overdrive',
        playerCount: 6,
        ruleset: {
          ...playmatPreset,
          turnOrderMode: 'choice-per-turn' as const,
          overdriveMode: 'lower-target-by-two' as const,
          deckExhaustionMode: 'reshuffle-discard' as const,
          lastLapFinale: true,
          matchPoints: 3,
          mismatchPoints: 0,
          deadEndPenalty: -1,
          voidPoints: -1,
        },
        targetPoints: 10,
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

  test('LabyrinthLife: small-deck exhaustive check passes and conform negative controls reject illegal phase jumps and card conservation leaks', async () => {
    const smallSpec = await loadSpec('LabyrinthLife', 'LabyrinthLifeSmall');
    const exhaustiveRes = check(smallSpec);
    expect(exhaustiveRes.result.status).toBe('ok');
    expect(exhaustiveRes.result.distinct).toBeGreaterThan(1000);

    const spec = await loadSpec('LabyrinthLife');
    const traceRes = recordGameTrace({
      seed: 'conform-negative-controls',
      playerCount: 2,
      difficulty: 'medium',
      targetPoints: 8,
    });
    expect(traceRes.ok).toBe(true);
    if (!traceRes.ok) return;
    const baseline = traceRes.value.observations;
    expect(baseline.length).toBeGreaterThan(10);

    // Baseline conforms cleanly with action labels on every step after Init
    expect(baseline.slice(1).every((obs) => typeof obs.action === 'string')).toBe(true);
    const baselineConf = conform({ ...spec, trace: formatTraceJsonl(baseline) });
    expect(baselineConf.status).toBe('conforms');

    // Negative control 1: illegal phase jump (setup-goal -> move, skipping setup-place & setup-explorer)
    const illegalJumpTrace: SpecObservation[] = [
      baseline[0]!,
      {
        action: 'SetupGoal',
        state: {
          ...baseline[1]!.state,
          phase: 'move',
        },
      },
    ];
    const jumpConf = conform({ ...spec, trace: formatTraceJsonl(illegalJumpTrace) });
    expect(jumpConf.status).toBe('mismatch');

    // Negative control 2: illegal action label for a valid state (e.g. PlayCard during setup-goal)
    const illegalActionTrace: SpecObservation[] = [
      baseline[0]!,
      {
        action: 'PlayCard',
        state: baseline[1]!.state,
      },
    ];
    const actionConf = conform({ ...spec, trace: formatTraceJsonl(illegalActionTrace) });
    expect(actionConf.status).toBe('mismatch');

    // Negative control 3: card conservation leak (drop 1 card from deckCount)
    const leakIdx = baseline.findIndex((obs, idx) => idx > 0 && obs.state.deckCount > 0);
    expect(leakIdx).toBeGreaterThan(0);
    const leakedTrace = baseline.slice(0, leakIdx + 1).map((obs, idx) =>
      idx === leakIdx
        ? {
            ...obs,
            state: {
              ...obs.state,
              deckCount: obs.state.deckCount - 1,
            },
          }
        : obs,
    );
    const leakConf = conform({ ...spec, trace: formatTraceJsonl(leakedTrace) });
    expect(leakConf.status).not.toBe('conforms');
    expect(['mismatch', 'invariant']).toContain(leakConf.status);
  });

  test('LabyrinthLife: step-level invariants hold and conform across 5P/6P, Overdrive, LastLapFinale, OpenMarket, and TwinExplorers', async () => {
    const spec = await loadSpec('LabyrinthLife');

    const runCheckedTrace = (options: {
      readonly seed: string;
      readonly playerCount: number;
      readonly targetPoints: number;
      readonly ruleset: Partial<RulesetConfig>;
      readonly maxSteps?: number;
      readonly onStep?: (state: GameState, obs: SpecObservation, action?: GameAction) => void;
    }) => {
      const players: PlayerConfig[] = Array.from({ length: options.playerCount }, (_, i) => ({
        name: `P${i + 1}`,
        control: 'medium',
        color: PLAYER_COLORS[i % PLAYER_COLORS.length]!,
      }));
      let state = createGame({
        seed: options.seed,
        players,
        targetPoints: options.targetPoints,
        ruleset: options.ruleset,
      });
      const rng = createAiRng(`inv:${options.seed}`);
      const firstObs = toSpecObservation(state);
      const observations: SpecObservation[] = [firstObs];
      const actions: GameAction[] = [];
      options.onStep?.(state, firstObs);

      const maxSteps = options.maxSteps ?? 1800;
      for (let i = 0; i < maxSteps && state.phase.kind !== 'game-over'; i++) {
        const actor = getActingPlayerIndex(state);
        const control = state.players[actor]?.control ?? 'medium';
        const action = chooseAiAction(state, control === 'human' ? 'medium' : control, rng);
        const next = applyAction(state, action);
        expect(next.ok).toBe(true);
        if (!next.ok) break;
        actions.push(action);
        state = next.value;
        const obs = toSpecObservation(state, mapActionToSpec(action));
        observations.push(obs);
        options.onStep?.(state, obs, action);
      }

      const seatCount = state.players.length;
      const caseSpec =
        seatCount === 2
          ? spec
          : {
              ...spec,
              config: spec.config.replace('NumPlayers = 2', `NumPlayers = ${seatCount}`),
            };
      const conf = conform({
        ...caseSpec,
        trace: formatTraceJsonl(observations),
      });
      expect(conf.status).toBe('conforms');
      expect(conf.matched).toBe(observations.length);
      return { observations, actions, finalState: state };
    };

    // 1. 5P OpenMarket (open3) + LastLapFinale invariants
    let prevFinalRound5p = false;
    let sawMarketDraft5p = false;
    const res5p = runCheckedTrace({
      seed: '5p-open3-lastlap-v2',
      playerCount: 5,
      targetPoints: 12,
      ruleset: {
        turnOrderMode: 'choice-per-turn',
        marketMode: 'open3',
        creativityMode: 'board-or-market',
        lastLapFinale: true,
        voidBehavior: 'optional-swap',
        matchPoints: 3,
        mismatchPoints: 0,
        deadEndPenalty: -1,
        voidPoints: -1,
      },
      onStep: (st, obs, act) => {
        expect(st.players).toHaveLength(5);
        expect(obs.state.totalCards).toBe(120);
        const marketLen = st.marketCards?.length ?? 0;
        expect(marketLen).toBeLessThanOrEqual(3);
        expect(st.crossroadsCards?.length ?? 0).toBe(0);
        expect(obs.state.faceUpSupplyCount).toBe(marketLen);
        if (prevFinalRound5p) {
          expect(st.finalRoundTriggered).toBe(true);
        }
        prevFinalRound5p = Boolean(st.finalRoundTriggered);
        if (act?.type === 'draft-market-card') sawMarketDraft5p = true;
      },
    });
    expect(sawMarketDraft5p).toBe(true);
    expect(prevFinalRound5p).toBe(true);
    expect(res5p.finalState.phase.kind).toBe('game-over');
    if (
      res5p.finalState.phase.kind === 'game-over' &&
      res5p.finalState.phase.reasonKind === 'target-reached'
    ) {
      expect(res5p.finalState.finalRoundTriggered).toBe(true);
      expect(res5p.finalState.activePlayerIndex).toBe(4);
      expect(res5p.finalState.phase.winnerIds).toHaveLength(1);
      const maxScore = Math.max(...res5p.finalState.players.map((p) => p.score));
      const winSeat = res5p.finalState.phase.winnerIds[0]!;
      expect(res5p.finalState.players[winSeat]?.score).toBe(maxScore);
    }

    // 2. 6P PlayMat + OpenMarket (open2) + Overdrive (lower-target-by-two) invariants
    const playmatPreset = RULESET_PRESETS.find((r) => r.id === 'infinite-playmat')!;
    let prevReshuffles6p = 0;
    let sawOverdriveActive6p = false;
    let sawMarketDraft6p = false;
    const res6p = runCheckedTrace({
      seed: 'inv-6p-playmat-open2-overdrive',
      playerCount: 6,
      targetPoints: 18,
      ruleset: {
        ...playmatPreset,
        turnOrderMode: 'choice-per-turn',
        marketMode: 'open2',
        overdriveMode: 'lower-target-by-two',
        deckExhaustionMode: 'reshuffle-discard',
        voidBehavior: 'optional-swap',
        matchPoints: 3,
        mismatchPoints: 0,
        deadEndPenalty: -1,
        voidPoints: -1,
      },
      onStep: (st, obs, act) => {
        expect(st.players).toHaveLength(6);
        expect(obs.state.totalCards).toBe(120);
        expect(st.marketCards?.length ?? 0).toBeLessThanOrEqual(2);
        expect(st.crossroadsCards?.length ?? 0).toBe(0);
        expect(obs.state.faceUpSupplyCount).toBe(st.marketCards?.length ?? 0);
        const reshuffles = st.reshuffles ?? 0;
        expect(reshuffles).toBeGreaterThanOrEqual(prevReshuffles6p);
        prevReshuffles6p = reshuffles;
        if (reshuffles > 0) sawOverdriveActive6p = true;
        if (act?.type === 'draft-market-card') sawMarketDraft6p = true;
      },
    });
    expect(sawOverdriveActive6p).toBe(true);
    expect(sawMarketDraft6p).toBe(true);
    expect(res6p.finalState.phase.kind).toBe('game-over');
    if (
      res6p.finalState.phase.kind === 'game-over' &&
      res6p.finalState.phase.reasonKind === 'target-reached'
    ) {
      const effectiveTarget = Math.max(1, res6p.finalState.targetPoints - 2);
      const winnerId = res6p.finalState.phase.winnerIds[0]!;
      expect(res6p.finalState.players[winnerId]?.score).toBeGreaterThanOrEqual(effectiveTarget);
      expect(res6p.finalState.phase.reason).toContain(`target ${effectiveTarget}`);
    }

    // 3. Overdrive (bonus-match-point) reshuffle invariant on high target
    let prevReshufflesOd = 0;
    let sawBonusMatchPoint = false;
    const resOd = runCheckedTrace({
      seed: 'inv-overdrive-bonus-match',
      playerCount: 3,
      targetPoints: 24,
      ruleset: {
        turnOrderMode: 'choice-per-turn',
        overdriveMode: 'bonus-match-point',
        deckExhaustionMode: 'reshuffle-discard',
        voidBehavior: 'optional-swap',
        matchPoints: 3,
        mismatchPoints: 0,
        deadEndPenalty: -1,
        voidPoints: -1,
      },
      onStep: (st, obs) => {
        expect(obs.state.totalCards).toBe(120);
        const reshuffles = st.reshuffles ?? 0;
        expect(reshuffles).toBeGreaterThanOrEqual(prevReshufflesOd);
        prevReshufflesOd = reshuffles;
        for (const ev of st.events.slice(-4)) {
          if (reshuffles > 0 && ev.pointsDelta === 4) {
            sawBonusMatchPoint = true;
          }
          if (typeof ev.pointsDelta === 'number') {
            expect(ev.pointsDelta).toBeLessThanOrEqual(reshuffles > 0 ? 4 : 3);
          }
        }
      },
    });
    expect(resOd.finalState.phase.kind).toBe('game-over');
    expect(prevReshufflesOd).toBeGreaterThan(0);
    expect(sawBonusMatchPoint).toBe(true);

    // 4. TwinExplorers (min & sum) + LastLapFinale + OpenMarket team invariants
    for (const mode of ['twin-explorers-min', 'twin-explorers-sum'] as const) {
      let prevFinalRoundTwin = false;
      const twinRes = runCheckedTrace({
        seed: `inv-${mode}-lastlap`,
        playerCount: 2,
        targetPoints: mode === 'twin-explorers-min' ? 9 : 18,
        ruleset: {
          turnOrderMode: 'choice-per-turn',
          twoPlayerMode: mode,
          marketMode: 'open3',
          lastLapFinale: true,
          voidBehavior: 'optional-swap',
          matchPoints: 3,
          mismatchPoints: 0,
          deadEndPenalty: -1,
          voidPoints: -1,
        },
        onStep: (st, obs) => {
          expect(st.isTwinExplorers).toBe(true);
          expect(st.players).toHaveLength(4);
          expect(obs.state.totalCards).toBe(120);
          expect(st.marketCards?.length ?? 0).toBeLessThanOrEqual(3);
          if (prevFinalRoundTwin) {
            expect(st.finalRoundTriggered).toBe(true);
          }
          prevFinalRoundTwin = Boolean(st.finalRoundTriggered);
        },
      });
      expect(twinRes.finalState.phase.kind).toBe('game-over');
      if (twinRes.finalState.phase.kind === 'game-over') {
        const winners = [...twinRes.finalState.phase.winnerIds].toSorted((a, b) => a - b);
        if (winners.length > 0) {
          const isValidTeamUnion =
            JSON.stringify(winners) === '[0,2]' ||
            JSON.stringify(winners) === '[1,3]' ||
            JSON.stringify(winners) === '[0,1,2,3]';
          expect(isValidTeamUnion).toBe(true);
        }
        if (twinRes.finalState.phase.reasonKind === 'target-reached' && winners.length === 2) {
          expect(twinRes.finalState.finalRoundTriggered).toBe(true);
          expect(twinRes.finalState.activePlayerIndex).toBe(3);
          const a = twinRes.finalState.players[winners[0]!]!.score;
          const b = twinRes.finalState.players[winners[1]!]!.score;
          const teamScore = mode === 'twin-explorers-min' ? Math.min(a, b) : a + b;
          expect(teamScore).toBeGreaterThanOrEqual(twinRes.finalState.targetPoints);
        }
      }
    }
  });
});
