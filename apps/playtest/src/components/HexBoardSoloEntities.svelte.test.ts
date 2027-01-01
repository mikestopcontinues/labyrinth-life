import { SoloSessionClient } from '@lablife/engine';
import { flushSync, mount } from 'svelte';
import { afterEach, describe, expect, it } from 'vitest';
import { buildSoloBoardEntities, toSoloBoardViewState } from '../controllers/soloAdapters';
import { createMountRegistry } from '../test/mount';
import HexBoardSoloEntities from './HexBoardSoloEntities.svelte';

const registry = createMountRegistry();

afterEach(() => {
  registry.flushAll();
});

describe('HexBoardSoloEntities', () => {
  it('centers the Shadow on its Role Hex, draws the full-row sightline, and marks lethal cards with skull crests', () => {
    const created = SoloSessionClient.create('shadow-hunt-clean', 'entities-sh-test');
    expect(created.ok).toBe(true);
    if (!created.ok) return;
    try {
      const stRes = created.value.getState();
      expect(stRes.ok).toBe(true);
      if (!stRes.ok) return;

      const boardView = toSoloBoardViewState(stRes.value);
      const entities = buildSoloBoardEntities(stRes.value);

      const host = registry.mountHost();
      const svg = document.createElementNS('http://www.w3.org/2000/svg', 'svg');
      host.appendChild(svg);
      const inst = mount(HexBoardSoloEntities, {
        target: svg,
        props: {
          board: boardView.board,
          cardsById: boardView.cardsById,
          entities,
          activeEntityId: null,
        },
      });
      flushSync();
      registry.track(inst, host);

      const hunter = svg.querySelector('[data-solo-token="hunter"]');
      expect(hunter).not.toBeNull();
      expect(hunter?.getAttribute('data-solo-token-centered')).toBe('true');

      const beam = svg.querySelector('[data-sightline-beam="gaze-0"]');
      expect(beam).not.toBeNull();
      expect(beam?.getAttribute('data-sightline-length')).toBe('2');

      const dangerHexes = svg.querySelectorAll('[data-danger-hex]');
      expect(dangerHexes.length).toBe(entities.dangerCoords.length);
      expect(dangerHexes.length).toBeGreaterThanOrEqual(2);
    } finally {
      created.value.dispose();
    }
  });

  it('switches the Shadow token to corridor tile positioning while actively Command-moving', () => {
    const created = SoloSessionClient.create('shadow-hunt-clean', 'entities-sh-cmd');
    expect(created.ok).toBe(true);
    if (!created.ok) return;
    try {
      const stRes = created.value.getState();
      expect(stRes.ok).toBe(true);
      if (!stRes.ok) return;

      const cmdState = {
        ...stRes.value,
        phase: {
          kind: 'move' as const,
          actor: { kind: 'hunter' as const, index: 0 },
          stepsRemaining: 5,
          moveKind: { kind: 'command' as const, ignoreHazards: true },
          after: { kind: 'end-turn' as const },
          startCoord: { q: 0, r: 0 },
          hitHazardThisMove: false,
          enteredOtherHexThisMove: false,
        },
      };
      const boardView = toSoloBoardViewState(cmdState);
      const entities = buildSoloBoardEntities(cmdState);

      const host = registry.mountHost();
      const svg = document.createElementNS('http://www.w3.org/2000/svg', 'svg');
      host.appendChild(svg);
      const inst = mount(HexBoardSoloEntities, {
        target: svg,
        props: {
          board: boardView.board,
          cardsById: boardView.cardsById,
          entities,
          activeEntityId: 'hunter-0',
        },
      });
      flushSync();
      registry.track(inst, host);

      const hunter = svg.querySelector('[data-solo-token="hunter"]');
      expect(hunter).not.toBeNull();
      expect(hunter?.getAttribute('data-solo-token-centered')).toBeNull();
      expect(hunter?.getAttribute('data-solo-token-active')).toBe('true');
    } finally {
      created.value.dispose();
    }
  });

  it('renders empty-gap sightline stubs, stunned opacity, and centered Patron/Auditor tokens cleanly', () => {
    const ptRes = SoloSessionClient.create('patron-tour-dual-lens', 'entities-pt-test');
    const uwRes = SoloSessionClient.create('usurpers-wake-clean', 'entities-uw-test');
    expect(ptRes.ok && uwRes.ok).toBe(true);
    if (!ptRes.ok || !uwRes.ok) return;
    try {
      const ptSt = ptRes.value.getState();
      const uwSt = uwRes.value.getState();
      if (!ptSt.ok || !uwSt.ok) return;

      const ptBoard = toSoloBoardViewState(ptSt.value);
      const ptEntities = buildSoloBoardEntities(ptSt.value);
      const uwEntities = buildSoloBoardEntities(uwSt.value);

      const host = registry.mountHost();
      const svg = document.createElementNS('http://www.w3.org/2000/svg', 'svg');
      host.appendChild(svg);
      const inst = mount(HexBoardSoloEntities, {
        target: svg,
        props: {
          board: ptBoard.board,
          cardsById: ptBoard.cardsById,
          entities: {
            tokens: [...ptEntities.tokens, ...uwEntities.tokens],
            beams: [
              ...ptEntities.beams.map((b) => ({ ...b, coords: [], stunned: true })),
              ...uwEntities.beams,
            ],
            dangerCoords: [],
          },
          activeEntityId: null,
        },
      });
      flushSync();
      registry.track(inst, host);

      expect(
        svg.querySelector('[data-solo-token="patron"]')?.getAttribute('data-solo-token-centered'),
      ).toBe('true');
      expect(
        svg.querySelector('[data-solo-token="rival"]')?.getAttribute('data-solo-token-centered'),
      ).toBe('true');
      expect(
        svg
          .querySelector('[data-sightline-beam="patron-beam-0"]')
          ?.getAttribute('data-sightline-length'),
      ).toBe('0');
      expect(svg.querySelectorAll('[data-danger-hex]')).toHaveLength(0);
    } finally {
      ptRes.value.dispose();
      uwRes.value.dispose();
    }
  });
});
