import { CANONICAL_ONLINE_RULESET, PLAYER_COLORS } from '@lablife/engine';
import { describe, expect, it } from 'vitest';
import { MpTableSessionAdapter, toHandPlayerView, toHistoryViewState } from './tableSessionAdapter';

describe('MpTableSessionAdapter & tabletop view projections', () => {
  it('wraps GameSessionClient behind the TableSessionAdapter seam and supports preview, rewind, geometry, and dispose', () => {
    const adapter = MpTableSessionAdapter.create({
      seed: 'adapter-seam-test',
      players: [
        { name: 'You', control: 'human', color: PLAYER_COLORS[0]! },
        { name: 'Aria', control: 'easy', color: PLAYER_COLORS[1]! },
      ],
      ruleset: CANONICAL_ONLINE_RULESET,
    });

    expect(adapter.kind).toBe('multiplayer');
    expect(adapter.isDisposed).toBe(false);
    expect(adapter.actionCount()).toBe(0);

    const initial = adapter.getState();
    const legal = adapter.legalActions();
    expect(legal.length).toBeGreaterThan(0);

    const preview = adapter.previewAction(legal[0]!);
    expect(preview.ok).toBe(true);
    expect(adapter.actionCount()).toBe(0);

    const previewNextLegal = adapter.previewLegalActions(legal[0]!);
    expect(previewNextLegal.length).toBeGreaterThan(0);

    const applied = adapter.applyAction(legal[0]!);
    expect(applied.ok).toBe(true);
    expect(adapter.actionCount()).toBe(1);

    const rewound = adapter.rewindTo(0);
    expect(rewound.phase).toEqual(initial.phase);
    expect(adapter.actionCount()).toBe(0);

    expect(adapter.toReplayJson()).toContain('adapter-seam-test');
    const aiAction = adapter.chooseAiAction('easy', 'adapter-ai-seed', 0);
    expect(aiAction).toBeDefined();

    // Board tiles query is empty before any card is placed
    expect(adapter.getAllBoardTiles()).toEqual([]);

    // Narrow view projections strip multiplayer-only state cleanly
    const histView = toHistoryViewState(initial);
    expect(histView.rulesetName).toBe(initial.ruleset.name);
    expect(histView.turn).toBe(initial.turn);
    expect(histView.events).toBe(initial.events);

    const handView = toHandPlayerView(initial.players[0]!);
    expect(handView).toEqual({
      id: initial.players[0]!.id,
      name: initial.players[0]!.name,
      hand: initial.players[0]!.hand,
      goalCardId: initial.players[0]!.goalCardId,
    });

    adapter.dispose();
    expect(adapter.isDisposed).toBe(true);
  });
});
