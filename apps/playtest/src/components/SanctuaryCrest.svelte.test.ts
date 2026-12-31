import { STANDARD_CARD_LAYOUT } from '@lablife/contract';
import { CANONICAL_RULESET, createGame, PLAYER_COLORS, type GameState } from '@lablife/engine';
import { CardSvgGroup } from '@lablife/ui/svelte';
import { flushSync, mount } from 'svelte';
import { afterEach, describe, expect, it } from 'vitest';
import { getCardRolePrintText } from '../rulesetCardCopy';
import { computeShieldVisuals } from '../shieldVisuals';
import { createMountRegistry } from '../test/mount';
import SanctuaryCrest from './SanctuaryCrest.svelte';

const SVG_NS = 'http://www.w3.org/2000/svg';
const registry = createMountRegistry();

afterEach(() => {
  registry.flushAll();
});

describe('SanctuaryCrest', () => {
  it('renders an integrated cobalt crest and white shield on the anchor Role Hex peak and a dashed rim on ring neighbors', () => {
    const base = createGame({
      seed: 'sanctuary-crest-unit',
      players: [
        { name: 'You', control: 'human', color: PLAYER_COLORS[0] },
        { name: 'Aria', control: 'easy', color: PLAYER_COLORS[1] },
      ],
      ruleset: CANONICAL_RULESET,
    });
    const state: GameState = {
      ...base,
      turn: 2,
      board: {
        '0,0': { cardId: 1, coord: { q: 0, r: 0 }, rotation: 0, underStack: [] },
        '1,0': { cardId: 2, coord: { q: 1, r: 0 }, rotation: 0, underStack: [] },
      },
      players: [
        {
          ...base.players[0],
          perimeterShieldCoord: { q: 0, r: 0 },
          perimeterShieldUntilTurn: 5,
        },
        base.players[1],
      ],
    };
    const visuals = computeShieldVisuals(state);
    expect(visuals.shieldedHexes.get('0,0')?.isAnchor).toBe(true);
    expect(visuals.shieldedHexes.get('1,0')?.isAnchor).toBe(false);

    const svg = document.createElementNS(SVG_NS, 'svg');
    svg.setAttribute('viewBox', '-120 -110 420 220');
    const defs = document.createElementNS(SVG_NS, 'defs');
    const cpIn = document.createElementNS(SVG_NS, 'clipPath');
    cpIn.setAttribute('id', 'sc-in');
    const pIn = document.createElementNS(SVG_NS, 'path');
    pIn.setAttribute('d', STANDARD_CARD_LAYOUT.innerMaskPath);
    cpIn.append(pIn);
    const cpTrim = document.createElementNS(SVG_NS, 'clipPath');
    cpTrim.setAttribute('id', 'sc-trim');
    const pTrim = document.createElementNS(SVG_NS, 'path');
    pTrim.setAttribute('d', STANDARD_CARD_LAYOUT.trimOuterPath);
    cpTrim.append(pTrim);
    defs.append(cpIn, cpTrim);
    svg.append(defs);

    const anchorGroup = document.createElementNS(SVG_NS, 'g');
    anchorGroup.setAttribute('transform', 'translate(0 0)');
    anchorGroup.setAttribute('data-test-anchor', 'true');
    const neighborGroup = document.createElementNS(SVG_NS, 'g');
    neighborGroup.setAttribute('transform', 'translate(145 83.72)');
    neighborGroup.setAttribute('data-test-neighbor', 'true');
    svg.append(anchorGroup, neighborGroup);
    document.body.append(svg);

    const card0 = state.cardsById[1];
    const card1 = state.cardsById[2];
    const instA1 = mount(CardSvgGroup, {
      target: anchorGroup,
      props: {
        roleText: getCardRolePrintText(card0),
        powers: card0.powers,
        corridors: card0.tiles,
        roleSpin: card0.roleSpin,
        sharedClipPrefix: 'sc',
      },
    });
    const instA2 = mount(SanctuaryCrest, {
      target: anchorGroup,
      props: { isAnchor: true, rotation: 0 },
    });
    const instN1 = mount(CardSvgGroup, {
      target: neighborGroup,
      props: {
        roleText: getCardRolePrintText(card1),
        powers: card1.powers,
        corridors: card1.tiles,
        roleSpin: card1.roleSpin,
        sharedClipPrefix: 'sc',
      },
    });
    const instN2 = mount(SanctuaryCrest, {
      target: neighborGroup,
      props: { isAnchor: false, rotation: 0 },
    });
    flushSync();
    registry.track(instA1, svg);
    registry.track(instA2, svg);
    registry.track(instN1, svg);
    registry.track(instN2, svg);

    expect(anchorGroup.querySelector('path[fill="#1e56a0"]')).not.toBeNull();
    expect(anchorGroup.querySelector('path[fill="#ffffff"]')).not.toBeNull();
    expect(neighborGroup.querySelector('path[stroke-dasharray="4.5 3.5"]')).not.toBeNull();
    expect(anchorGroup.querySelector('circle')).toBeNull();
  });

  it('rotates with the card Role Hexagon across all 6 orientations (0..5)', () => {
    const rotations = [0, 1, 2, 3, 4, 5] as const;
    const svg = document.createElementNS(SVG_NS, 'svg');
    svg.setAttribute('viewBox', '-120 -110 240 220');
    document.body.append(svg);

    for (const rot of rotations) {
      const g = document.createElementNS(SVG_NS, 'g');
      g.setAttribute('data-test-rot', String(rot));
      svg.append(g);
      const inst = mount(SanctuaryCrest, {
        target: g,
        props: { isAnchor: true, rotation: rot },
      });
      registry.track(inst, svg);
    }
    flushSync();

    for (const rot of rotations) {
      const inner = svg.querySelector(`[data-test-rot="${String(rot)}"] > g`);
      expect(inner).not.toBeNull();
      if (rot === 0) {
        expect(inner?.getAttribute('transform')).toBeNull();
      } else {
        expect(inner?.getAttribute('transform')).toBe(`rotate(${String(rot * 60)})`);
      }
    }
  });
});
