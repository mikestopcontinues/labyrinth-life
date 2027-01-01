import { SoloSessionClient } from '@lablife/engine';
import { flushSync, mount } from 'svelte';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { buildSoloHudSummary, toSoloBoardViewState } from '../controllers/soloAdapters';
import { createMountRegistry } from '../test/mount';
import SoloHudStrip from './SoloHudStrip.svelte';

const registry = createMountRegistry();

afterEach(() => {
  registry.flushAll();
});

describe('SoloHudStrip', () => {
  it('renders all 3 Shadow Hunt goals inline with canonical Role names and power pills (no dropdown)', () => {
    const created = SoloSessionClient.create('shadow-hunt-clean', 'hud-strip-sh');
    expect(created.ok).toBe(true);
    if (!created.ok) return;
    try {
      const stRes = created.value.getState();
      expect(stRes.ok).toBe(true);
      if (!stRes.ok) return;

      const boardView = toSoloBoardViewState(stRes.value);
      const hud = buildSoloHudSummary(stRes.value);
      const onInspectCard = vi.fn();

      const host = registry.mountHost();
      const inst = mount(SoloHudStrip, {
        target: host,
        props: {
          title: hud.title,
          chips: hud.chips,
          openCards: hud.openCards,
          cardsById: boardView.cardsById,
          turn: stRes.value.turn,
          activeInspectCardId: hud.openCards[0]?.id ?? null,
          onInspectCard,
        },
      });
      flushSync();
      registry.track(inst, host);

      const goalButtons = host.querySelectorAll<HTMLButtonElement>('[data-solo-goal-pill]');
      expect(goalButtons).toHaveLength(3);
      expect(goalButtons[0]?.getAttribute('aria-pressed')).toBe('true');
      expect(goalButtons[1]?.getAttribute('aria-pressed')).toBe('false');

      for (const btn of goalButtons) {
        expect(btn.querySelectorAll('[data-goal-power]')).toHaveLength(2);
        expect(btn.title).not.toMatch(/\b[a-z-]+\/[a-z-]+\b/);
        expect(btn.textContent).not.toMatch(/\b[a-z-]+\/[a-z-]+\b/);
      }

      goalButtons[1]?.click();
      expect(onInspectCard).toHaveBeenCalledWith(hud.openCards[1]?.id, 'Goal 2');
    } finally {
      created.value.dispose();
    }
  });

  it('displays Twin Sightline split progress inline alongside both Twin goal pills', () => {
    const created = SoloSessionClient.create('the-other-you-cross-twin', 'hud-strip-twin');
    expect(created.ok).toBe(true);
    if (!created.ok) return;
    try {
      const stRes = created.value.getState();
      expect(stRes.ok).toBe(true);
      if (!stRes.ok) return;

      const boardView = toSoloBoardViewState(stRes.value);
      const hud = buildSoloHudSummary(stRes.value);

      const host = registry.mountHost();
      const inst = mount(SoloHudStrip, {
        target: host,
        props: {
          title: hud.title,
          chips: hud.chips,
          openCards: hud.openCards,
          cardsById: boardView.cardsById,
          turn: stRes.value.turn,
          onInspectCard: vi.fn(),
        },
      });
      flushSync();
      registry.track(inst, host);

      expect(host.textContent).toContain('A 0/5 · B 0/5');
      expect(host.querySelectorAll('[data-solo-goal-pill]')).toHaveLength(2);
    } finally {
      created.value.dispose();
    }
  });

  it('renders Shadow Hunt v7 Stalker persona pills and handles missing card definitions safely', () => {
    const created = SoloSessionClient.create('shadow-hunt', 'hud-strip-v7');
    expect(created.ok).toBe(true);
    if (!created.ok) return;
    try {
      const stRes = created.value.getState();
      expect(stRes.ok).toBe(true);
      if (!stRes.ok) return;

      const boardView = toSoloBoardViewState(stRes.value);
      const hud = buildSoloHudSummary(stRes.value);
      expect(hud.openCards.some((oc) => oc.kind === 'persona')).toBe(true);

      const host = registry.mountHost();
      const inst = mount(SoloHudStrip, {
        target: host,
        props: {
          title: hud.title,
          chips: hud.chips,
          openCards: [
            ...hud.openCards,
            { id: 9999, tag: 'Missing Card', shortTag: 'M', kind: 'goal' },
          ],
          cardsById: boardView.cardsById,
          turn: stRes.value.turn,
          onInspectCard: vi.fn(),
        },
      });
      flushSync();
      registry.track(inst, host);

      expect(host.querySelectorAll('[data-solo-goal-kind="persona"]')).toHaveLength(1);
      expect(host.textContent).toContain('Card #9999');
    } finally {
      created.value.dispose();
    }
  });
});
