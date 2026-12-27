import {
  CANONICAL_ONLINE_RULESET,
  createGame,
  createRuleset,
  PLAYER_COLORS,
  validateRulesetCoherence,
  type GameAction,
  type GameState,
} from '@lablife/engine';
import { describe, expect, it } from 'vitest';
import {
  appendHistoryEntry,
  appendHistorySequence,
  findLegalDevianceAction,
  getDevianceTargetableKeys,
  getEffectiveTargetPoints,
  getLogicalPlayerCount,
  getTwinTeamSummaries,
  MAX_HISTORY_STEPS,
  resolveCoherentRulePatch,
  reuseImmutableCardsById,
  shouldIgnoreGlobalShortcut,
  sliceHistoryAndActions,
  type HistoryEntry,
} from './playHelpers';

const makeBaseState = (overrides: Partial<GameState> = {}): GameState => {
  const base = createGame({
    seed: 'helper-unit-seed',
    players: [
      { name: 'You', control: 'human', color: PLAYER_COLORS[0]! },
      { name: 'Aria', control: 'easy', color: PLAYER_COLORS[1]! },
    ],
    ruleset: CANONICAL_ONLINE_RULESET,
  });
  return { ...base, ...overrides };
};

describe('playHelpers', () => {
  it('slices recordedActions accurately past MAX_HISTORY_STEPS = 160', () => {
    const baseState = makeBaseState();
    let history: HistoryEntry[] = [];
    const actions: GameAction[] = [];

    // Push 200 single steps (exceeds MAX_HISTORY_STEPS = 160)
    for (let i = 0; i < 200; i += 1) {
      const action: GameAction = { type: 'step-move' };
      history = appendHistoryEntry(history, { ...baseState, turn: i }, actions.length);
      actions.push(action);
    }

    expect(history).toHaveLength(MAX_HISTORY_STEPS);
    expect(history[0]?.actionCount).toBe(40);
    expect(history[MAX_HISTORY_STEPS - 1]?.actionCount).toBe(199);

    // Undo one step from step 200 -> 199 recorded actions remain
    const undoOne = sliceHistoryAndActions(history, actions, history.length - 1);
    expect(undoOne?.nextHistory).toHaveLength(MAX_HISTORY_STEPS - 1);
    expect(undoOne?.nextActions).toHaveLength(199);
    expect(undoOne?.targetState.turn).toBe(199);

    // Branch from earliest retained snapshot -> 40 recorded actions remain (NOT 0!)
    const branchEarliest = sliceHistoryAndActions(history, actions, 0);
    expect(branchEarliest?.nextHistory).toHaveLength(0);
    expect(branchEarliest?.nextActions).toHaveLength(40);
    expect(branchEarliest?.targetState.turn).toBe(40);

    // Sequence helper preserves monotonically increasing action counts
    const seqHistory = appendHistorySequence(history, [
      { state: { ...baseState, turn: 200 }, actionCount: 200 },
      { state: { ...baseState, turn: 201 }, actionCount: 201 },
    ]);
    expect(seqHistory).toHaveLength(MAX_HISTORY_STEPS);
    expect(seqHistory[seqHistory.length - 1]?.actionCount).toBe(201);
  });

  it('reports logical player count 2 under Twin Explorers (4 physical seats)', () => {
    const standard = makeBaseState();
    expect(getLogicalPlayerCount(standard)).toBe(2);

    const twinState = createGame({
      seed: 'twin-count-seed',
      players: [
        { name: 'You', control: 'human', color: PLAYER_COLORS[0]! },
        { name: 'Aria', control: 'easy', color: PLAYER_COLORS[1]! },
      ],
      ruleset: createRuleset({
        ...CANONICAL_ONLINE_RULESET,
        twoPlayerMode: 'twin-explorers-min',
      }),
    });
    expect(twinState.players).toHaveLength(4);
    expect(twinState.isTwinExplorers).toBe(true);
    expect(getLogicalPlayerCount(twinState)).toBe(2);
  });

  it('computes effective Overdrive target and Twin Explorer team aggregate scores', () => {
    const base = makeBaseState({
      targetPoints: 20,
      ruleset: createRuleset({
        ...CANONICAL_ONLINE_RULESET,
        overdriveMode: 'lower-target-by-two',
      }),
      reshuffles: 0,
    });
    expect(getEffectiveTargetPoints(base)).toBe(20);
    expect(getEffectiveTargetPoints({ ...base, reshuffles: 1 })).toBe(18);
    expect(getEffectiveTargetPoints({ ...base, targetPoints: 2, reshuffles: 1 })).toBe(1);

    const twinMin = createGame({
      seed: 'twin-score-min',
      players: [
        { name: 'P1', control: 'human', color: PLAYER_COLORS[0]! },
        { name: 'P2', control: 'easy', color: PLAYER_COLORS[1]! },
      ],
      ruleset: createRuleset({
        ...CANONICAL_ONLINE_RULESET,
        twoPlayerMode: 'twin-explorers-min',
      }),
    });
    const scoredMin: GameState = {
      ...twinMin,
      players: twinMin.players.map((p, i) => ({ ...p, score: [9, 6, 4, 8][i]! })),
    };
    const minTeams = getTwinTeamSummaries(scoredMin);
    expect(minTeams).not.toBeNull();
    expect(minTeams?.[0].mode).toBe('min');
    expect(minTeams?.[0].aggregateScore).toBe(4); // min(9, 4)
    expect(minTeams?.[1].aggregateScore).toBe(6); // min(6, 8)

    const scoredSum: GameState = {
      ...scoredMin,
      ruleset: createRuleset({
        ...CANONICAL_ONLINE_RULESET,
        twoPlayerMode: 'twin-explorers-sum',
      }),
    };
    const sumTeams = getTwinTeamSummaries(scoredSum);
    expect(sumTeams?.[0].mode).toBe('sum');
    expect(sumTeams?.[0].aggregateScore).toBe(13); // 9 + 4
    expect(sumTeams?.[1].aggregateScore).toBe(14); // 6 + 8
  });

  it('auto-clears conflicting Sanctuary, Market, GoalSwap, and Creativity settings coherently', () => {
    // 1. Sanctuary slot switches: deviance -> know-how -> luck -> deviance
    let rs = CANONICAL_ONLINE_RULESET; // devianceMode: 'sanctuary'
    rs = createRuleset({ ...rs, ...resolveCoherentRulePatch(rs, 'knowHowMode', 'sanctuary') });
    expect(rs.knowHowMode).toBe('sanctuary');
    expect(rs.devianceMode).toBe('swap-cards');
    expect(validateRulesetCoherence(rs)).toEqual({ ok: true });

    rs = createRuleset({ ...rs, ...resolveCoherentRulePatch(rs, 'luckMode', 'sanctuary') });
    expect(rs.luckMode).toBe('sanctuary');
    expect(rs.knowHowMode).toBe('remove-only');
    expect(validateRulesetCoherence(rs)).toEqual({ ok: true });

    rs = createRuleset({ ...rs, ...resolveCoherentRulePatch(rs, 'devianceMode', 'sanctuary') });
    expect(rs.devianceMode).toBe('sanctuary');
    expect(rs.luckMode).toBe('draw3-keep3');
    expect(validateRulesetCoherence(rs)).toEqual({ ok: true });

    // 2. Crossroads3 -> OpenMarket clears Crossroads3
    rs = createRuleset({ ...rs, goalSwapMode: 'crossroads3', marketMode: 'blind-deck' });
    rs = createRuleset({ ...rs, ...resolveCoherentRulePatch(rs, 'marketMode', 'open3') });
    expect(rs.marketMode).toBe('open3');
    expect(rs.goalSwapMode).toBe('blind-top');
    expect(validateRulesetCoherence(rs)).toEqual({ ok: true });

    // 3. Creativity board-or-market -> setting marketMode blind-deck resets creativityMode
    rs = createRuleset({
      ...rs,
      ...resolveCoherentRulePatch(rs, 'creativityMode', 'board-or-market'),
    });
    expect(rs.creativityMode).toBe('board-or-market');
    rs = createRuleset({ ...rs, ...resolveCoherentRulePatch(rs, 'marketMode', 'blind-deck') });
    expect(rs.marketMode).toBe('blind-deck');
    expect(rs.creativityMode).toBe('board-only');
    expect(validateRulesetCoherence(rs)).toEqual({ ok: true });

    // 4. Enabling creativityMode board-or-market under Crossroads3 enables open2 and clears Crossroads3
    rs = createRuleset({ ...rs, goalSwapMode: 'crossroads3', marketMode: 'blind-deck' });
    rs = createRuleset({
      ...rs,
      ...resolveCoherentRulePatch(rs, 'creativityMode', 'board-or-market'),
    });
    expect(rs.marketMode).toBe('open2');
    expect(rs.goalSwapMode).toBe('blind-top');
    expect(validateRulesetCoherence(rs)).toEqual({ ok: true });

    // 5. Re-enabling Crossroads3 under OpenMarket + board-or-market clears both cleanly
    rs = createRuleset({ ...rs, ...resolveCoherentRulePatch(rs, 'goalSwapMode', 'crossroads3') });
    expect(rs.goalSwapMode).toBe('crossroads3');
    expect(rs.marketMode).toBe('blind-deck');
    expect(rs.creativityMode).toBe('board-only');
    expect(validateRulesetCoherence(rs)).toEqual({ ok: true });
  });

  it('filters Deviance targetable board keys strictly to legal pairs once key1 is chosen', () => {
    const actions: GameAction[] = [
      { type: 'power-deviance', keyA: '0,0', keyB: '1,0', rotationA: 0, rotationB: 0 },
      { type: 'power-deviance', keyA: '1,0', keyB: '0,1', rotationA: 0, rotationB: 0 },
    ];

    expect([...getDevianceTargetableKeys(actions, null)].toSorted()).toEqual(['0,0', '0,1', '1,0']);
    // Selecting 0,0: ONLY 1,0 forms a legal pair (NOT 0,1!)
    expect([...getDevianceTargetableKeys(actions, '0,0')]).toEqual(['1,0']);
    // Selecting 1,0: both 0,0 and 0,1 form legal pairs
    expect([...getDevianceTargetableKeys(actions, '1,0')].toSorted()).toEqual(['0,0', '0,1']);

    expect(findLegalDevianceAction(actions, '0,0', '1,0')).toBeDefined();
    expect(findLegalDevianceAction(actions, '1,0', '0,0')).toBeDefined();
    expect(findLegalDevianceAction(actions, '0,0', '0,1')).toBeUndefined();
  });

  it('guards global keyboard shortcuts against modifiers, defaultPrevented, and interactive controls', () => {
    expect(
      shouldIgnoreGlobalShortcut({
        key: 'Escape',
        code: 'Escape',
        defaultPrevented: true,
        metaKey: true,
        ctrlKey: false,
        altKey: false,
        target: null,
      }),
    ).toBe(false);

    expect(
      shouldIgnoreGlobalShortcut({
        key: 'h',
        code: 'KeyH',
        defaultPrevented: true,
        metaKey: false,
        ctrlKey: false,
        altKey: false,
        target: null,
      }),
    ).toBe(true);

    expect(
      shouldIgnoreGlobalShortcut({
        key: 'r',
        code: 'KeyR',
        defaultPrevented: false,
        metaKey: true,
        ctrlKey: false,
        altKey: false,
        target: null,
      }),
    ).toBe(true);

    expect(
      shouldIgnoreGlobalShortcut({
        key: ' ',
        code: 'Space',
        defaultPrevented: false,
        metaKey: false,
        ctrlKey: false,
        altKey: false,
        target: null,
      }),
    ).toBe(false);
  });

  it('reuses canonical cardsById reference across deserialized WASM states', () => {
    const base = makeBaseState();
    const clonedCards = { ...base.cardsById };
    const deserialized: GameState = { ...base, turn: 5, cardsById: clonedCards };

    const normalized = reuseImmutableCardsById(deserialized, base.cardsById);
    expect(normalized.cardsById).toBe(base.cardsById);
    expect(normalized.turn).toBe(5);
    expect(reuseImmutableCardsById(normalized, base.cardsById)).toBe(normalized);
  });
});
