import { beforeAll, describe, expect, it } from 'vitest';
import {
  DEFAULT_SOLO_MODEL_SLOT,
  getRustSoloModePresets,
  hasSoloModelSlot,
  initEngine,
  lastSoloWeightLoadError,
  loadSoloModelSlot,
  SOLO_MODE_PRESETS,
  SoloSessionClient,
} from './index';

describe('SoloSessionClient WASM bridge', () => {
  beforeAll(async () => {
    await initEngine();
  });

  it('matches Rust solo preset metadata verbatim across all 8 playable presets', () => {
    const rustPresets = getRustSoloModePresets();
    expect(rustPresets.ok).toBe(true);
    if (!rustPresets.ok) return;
    expect(rustPresets.value).toHaveLength(8);
    expect(rustPresets.value).toEqual(SOLO_MODE_PRESETS);
  });

  it('creates, steps, emits events, rejects illegal actions, rewinds, and round-trips replays for all 8 presets', () => {
    for (const preset of SOLO_MODE_PRESETS) {
      const created = SoloSessionClient.create(preset.id, `engine-solo-${preset.id}`);
      expect(created.ok).toBe(true);
      if (!created.ok) continue;
      const client = created.value;

      const initial = client.getState();
      expect(initial.ok).toBe(true);
      if (!initial.ok) continue;
      expect(initial.value.presetId).toBe(preset.id);
      expect(initial.value.targetPoints).toBe(preset.targetPoints);
      expect(Object.keys(initial.value.cardsById).length).toBe(120);
      expect(initial.value.events[0]?.kind).toBe('game-start');
      expect(initial.value.mode.archetype).toBe(preset.archetype);
      if (initial.value.mode.archetype === 'the-other-you') {
        expect(initial.value.mode.goalQuotaEach).toBe(
          preset.id === 'the-other-you-cross-twin' ? 5 : 4,
        );
      }

      const inv0 = client.validateInvariants();
      expect(inv0).toEqual({ ok: true, value: [] });

      // Illegal action rejected with Result error while keeping actionCount unchanged.
      const illegal = client.applyAction({ type: 'power-gusto' });
      expect(illegal.ok).toBe(false);
      expect(client.actionCount()).toBe(0);

      // Step 5 legal actions using each preset's recommended hint engine.
      for (let i = 0; i < 5 && !client.isGameOver(); i++) {
        const hint = client.chooseHintAction(
          preset.recommendedHintEngine,
          `${preset.id}-${String(i)}`,
          16,
        );
        expect(hint.ok).toBe(true);
        if (!hint.ok) break;
        const legal = client.legalActions();
        expect(legal.ok).toBe(true);
        if (legal.ok) {
          expect(legal.value.length).toBeGreaterThan(0);
        }
        const next = client.applyAction(hint.value);
        expect(next.ok).toBe(true);
        if (!next.ok) break;
        // Cached 120-card dictionary merged transparently onto slim WASM snapshots.
        expect(Object.keys(next.value.cardsById).length).toBe(120);
        expect(next.value.actionCount).toBe(i + 1);
      }

      const steps = client.actionCount();
      expect(steps).toBeGreaterThanOrEqual(1);

      const eventsRes = client.events();
      expect(eventsRes.ok).toBe(true);
      if (eventsRes.ok) {
        expect(eventsRes.value.length).toBeGreaterThanOrEqual(1);
      }

      const replayRes = client.toReplayJson();
      expect(replayRes.ok).toBe(true);
      if (replayRes.ok) {
        const restoredRes = SoloSessionClient.fromReplay(replayRes.value);
        expect(restoredRes.ok).toBe(true);
        if (restoredRes.ok) {
          expect(restoredRes.value.actionCount()).toBe(steps);
          const restoredState = restoredRes.value.getState();
          const origState = client.getState();
          expect(restoredState.ok && origState.ok).toBe(true);
          if (restoredState.ok && origState.ok) {
            expect(restoredState.value.presetId).toBe(preset.id);
            expect(restoredState.value.turn).toBe(origState.value.turn);
            expect(restoredState.value.phase).toEqual(origState.value.phase);
            expect(restoredState.value.board).toEqual(origState.value.board);
          }
          restoredRes.value.dispose();
        }
      }

      // Invalid rewind bounds return Err cleanly.
      expect(client.rewindTo(-1).ok).toBe(false);
      expect(client.rewindTo(steps + 5).ok).toBe(false);

      const rewound = client.rewindTo(0);
      expect(rewound.ok).toBe(true);
      expect(client.actionCount()).toBe(0);
      if (rewound.ok) {
        expect(rewound.value.turn).toBe(initial.value.turn);
        expect(Object.keys(rewound.value.cardsById).length).toBe(120);
      }

      client.dispose();
      expect(client.isDisposed).toBe(true);
      expect(client.actionCount()).toBe(0);
      expect(client.isGameOver()).toBe(true);
      expect(client.getState().ok).toBe(false);
      expect(client.legalActions().ok).toBe(false);
      expect(client.applyAction({ type: 'power-gusto' }).ok).toBe(false);
      expect(client.rewindTo(0).ok).toBe(false);
      expect(client.events().ok).toBe(false);
      expect(client.toReplayJson().ok).toBe(false);
      expect(client.validateInvariants().ok).toBe(false);
      expect(client.chooseHintAction().ok).toBe(false);
    }
  });

  it('rejects unknown presets, bad replays, unknown difficulties, and corrupt solo weights', () => {
    expect(SoloSessionClient.create('nonexistent-mode' as 'shadow-hunt', 'seed').ok).toBe(false);
    expect(SoloSessionClient.fromReplay('{not json').ok).toBe(false);

    const created = SoloSessionClient.create('shadow-hunt', 'bad-hint-seed');
    expect(created.ok).toBe(true);
    if (created.ok) {
      expect(created.value.chooseHintAction('bogus' as 'greedy').ok).toBe(false);
      expect(created.value.rewindTo(2 ** 32).ok).toBe(false);
      created.value.dispose();
    }

    expect(hasSoloModelSlot(DEFAULT_SOLO_MODEL_SLOT)).toBe(false);
    expect(() =>
      loadSoloModelSlot(DEFAULT_SOLO_MODEL_SLOT, new Uint8Array([1, 2, 3, 4])),
    ).toThrow();
    expect(lastSoloWeightLoadError()).not.toBeNull();
    expect(hasSoloModelSlot(DEFAULT_SOLO_MODEL_SLOT)).toBe(false);
  });
});
