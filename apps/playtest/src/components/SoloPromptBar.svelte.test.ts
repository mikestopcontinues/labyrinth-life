import type { WireSoloAction, WireSoloState } from '@lablife/contract';
import { SoloSessionClient } from '@lablife/engine';
import { flushSync, mount } from 'svelte';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { toSoloBoardViewState } from '../controllers/soloAdapters';
import { createMountRegistry } from '../test/mount';
import SoloPromptBar from './SoloPromptBar.svelte';

const registry = createMountRegistry();

const makeState = (preset: 'shadow-hunt' | 'usurpers-wake', seed: string): WireSoloState => {
  const res = SoloSessionClient.create(preset, seed);
  if (!res.ok) throw new Error(res.error.message);
  try {
    const st = res.value.getState();
    if (!st.ok) throw new Error(st.error.message);
    return st.value;
  } finally {
    res.value.dispose();
  }
};

const findButtonByText = (root: ParentNode, text: string | RegExp): HTMLButtonElement => {
  const btn = [...root.querySelectorAll('button')].find((b) =>
    typeof text === 'string' ? b.textContent?.trim() === text : text.test(b.textContent ?? ''),
  );
  if (!btn) throw new Error(`Button not found: ${String(text)}`);
  return btn;
};

afterEach(() => {
  registry.flushAll();
});

describe('SoloPromptBar', () => {
  it('renders blind Swap Goal button and Crossroads CardChoiceOption picker in choose-swap-goal', () => {
    const base = makeState('shadow-hunt', 'prompt-swap');
    const cardIds = Object.keys(base.cardsById).map(Number);
    const c1 = cardIds[0];
    const c2 = cardIds[1];
    const dispatched: WireSoloAction[] = [];

    const blindState: WireSoloState = {
      ...base,
      phase: { kind: 'choose-swap-goal', actor: { kind: 'primary' }, after: { kind: 'end-turn' } },
      crossroadsCards: [],
    };
    const blindView = toSoloBoardViewState(blindState);
    const hostBlind = registry.mountHost();
    const instBlind = mount(SoloPromptBar, {
      target: hostBlind,
      props: {
        state: blindState,
        cardsById: blindView.cardsById,
        legalActions: [
          { type: 'choose-swap-goal', swap: false },
          { type: 'choose-swap-goal', swap: true },
        ],
        selectedHandCardId: null,
        philosophySlots: [],
        selectedPhilosophySlot: 0,
        onSelectPhilosophySlot: () => {},
        errorMsg: null,
        hintLabel: null,
        hintLoading: false,
        onDispatch: (a: WireSoloAction) => dispatched.push(a),
        onHint: () => {},
        onRestart: () => {},
        onNewSeed: () => {},
        onExportReplay: () => {},
        onOpenFeedback: () => {},
      },
    });
    flushSync();
    registry.track(instBlind, hostBlind);

    findButtonByText(hostBlind, 'Swap Goal').click();
    expect(dispatched).toEqual([{ type: 'choose-swap-goal', swap: true }]);

    const crossroadsState: WireSoloState = {
      ...blindState,
      crossroadsCards: [c1, c2],
    };
    const hostCross = registry.mountHost();
    const instCross = mount(SoloPromptBar, {
      target: hostCross,
      props: {
        state: crossroadsState,
        cardsById: blindView.cardsById,
        legalActions: [
          { type: 'choose-swap-goal', swap: false },
          { type: 'choose-swap-goal', swap: true, cardId: c1 },
          { type: 'choose-swap-goal', swap: true, cardId: c2 },
        ],
        selectedHandCardId: null,
        philosophySlots: [],
        selectedPhilosophySlot: 0,
        onSelectPhilosophySlot: () => {},
        errorMsg: null,
        hintLabel: null,
        hintLoading: false,
        onDispatch: (a: WireSoloAction) => dispatched.push(a),
        onHint: () => {},
        onRestart: () => {},
        onNewSeed: () => {},
        onExportReplay: () => {},
        onOpenFeedback: () => {},
      },
    });
    flushSync();
    registry.track(instCross, hostCross);

    const choiceRegion = hostCross.querySelector('[aria-label="Crossroads goal options"]');
    expect(choiceRegion).not.toBeNull();
    const btns = choiceRegion!.querySelectorAll('button');
    expect(btns.length).toBe(2);
    btns[1].click();
    expect(dispatched[1]).toEqual({ type: 'choose-swap-goal', swap: true, cardId: c2 });
  });

  it('renders all simple resolve actions without truncating at 6 and supports philosophy slot tabs + New Seed', () => {
    const base = makeState('usurpers-wake', 'prompt-resolve');
    const view = toSoloBoardViewState(base);
    const onSelectSlot = vi.fn();
    const onNewSeed = vi.fn();
    const manyActs: readonly WireSoloAction[] = [
      { type: 'power-charm-hunter-dir', hunterIdx: 0, edge: 0 },
      { type: 'power-charm-hunter-dir', hunterIdx: 0, edge: 1 },
      { type: 'power-charm-hunter-dir', hunterIdx: 0, edge: 2 },
      { type: 'power-charm-hunter-dir', hunterIdx: 0, edge: 3 },
      { type: 'power-charm-hunter-dir', hunterIdx: 0, edge: 4 },
      { type: 'power-charm-hunter-dir', hunterIdx: 0, edge: 5 },
      { type: 'power-command-rival-place', slot: 0, swapOthers: false },
      { type: 'power-command-rival-place', slot: 0, swapOthers: true },
    ];
    const resolveState: WireSoloState = {
      ...base,
      phase: {
        kind: 'resolve-power',
        power: 'philosophy',
        sourceCardId: 0,
        isGreedBonus: false,
        greedDepth: 0,
      },
    };
    const hostResolve = registry.mountHost();
    const instResolve = mount(SoloPromptBar, {
      target: hostResolve,
      props: {
        state: resolveState,
        cardsById: view.cardsById,
        legalActions: manyActs,
        selectedHandCardId: null,
        philosophySlots: [0, 1, 2],
        selectedPhilosophySlot: 0,
        onSelectPhilosophySlot: onSelectSlot,
        errorMsg: null,
        hintLabel: null,
        hintLoading: false,
        onDispatch: () => {},
        onHint: () => {},
        onRestart: () => {},
        onNewSeed,
        onExportReplay: () => {},
        onOpenFeedback: () => {},
      },
    });
    flushSync();
    registry.track(instResolve, hostResolve);

    expect(findButtonByText(hostResolve, /Auditor → Slot 1 \(swap\)/)).toBeTruthy();
    expect(findButtonByText(hostResolve, /Turn Auditor → NW/)).toBeTruthy();
    findButtonByText(hostResolve, 'Market 3').click();
    expect(onSelectSlot).toHaveBeenCalledWith(2);

    const overState: WireSoloState = {
      ...base,
      phase: { kind: 'game-over', outcome: { kind: 'victory' } },
      outcome: { kind: 'victory' },
    };
    const hostOver = registry.mountHost();
    const instOver = mount(SoloPromptBar, {
      target: hostOver,
      props: {
        state: overState,
        cardsById: view.cardsById,
        legalActions: [],
        selectedHandCardId: null,
        philosophySlots: [],
        selectedPhilosophySlot: 0,
        onSelectPhilosophySlot: () => {},
        errorMsg: null,
        hintLabel: 'Hint: step forward',
        hintEngine: 'az',
        hintLoading: false,
        onDispatch: () => {},
        onHint: () => {},
        onRestart: () => {},
        onNewSeed,
        onExportReplay: () => {},
        onOpenFeedback: () => {},
      },
    });
    flushSync();
    registry.track(instOver, hostOver);

    expect(hostOver.querySelector('[data-hint-engine="az"]')?.textContent).toBe(
      'Hint: step forward',
    );
    findButtonByText(hostOver, 'New Seed').click();
    expect(onNewSeed).toHaveBeenCalledTimes(1);
  });
});
