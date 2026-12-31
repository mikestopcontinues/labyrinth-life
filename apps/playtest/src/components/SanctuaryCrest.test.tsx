import {
  CANONICAL_ONLINE_RULESET,
  createGame,
  PLAYER_COLORS,
  type GameState,
} from '@lablife/engine';
import { render } from '@solidjs/web';
import { flush } from 'solid-js';
import { afterEach, describe, expect, it } from 'vitest';
import { SanctuaryCrest } from './SanctuaryCrest';
import { CardSvgGroup, STANDARD_CARD_LAYOUT } from '@lablife/ui';
import { getCardRolePrintText } from '../rulesetCardCopy';
import { computeShieldVisuals } from '../shieldVisuals';

const disposers: (() => void)[] = [];

afterEach(() => {
  while (disposers.length > 0) disposers.pop()?.();
});

describe('SanctuaryCrest', () => {
  it('renders an integrated cobalt crest and white shield on the anchor Role Hex peak and a dashed rim on ring neighbors', () => {
    const base = createGame({
      seed: 'sanctuary-crest-unit',
      players: [
        { name: 'You', control: 'human', color: PLAYER_COLORS[0]! },
        { name: 'Aria', control: 'easy', color: PLAYER_COLORS[1]! },
      ],
      ruleset: CANONICAL_ONLINE_RULESET,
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
          ...base.players[0]!,
          perimeterShieldCoord: { q: 0, r: 0 },
          perimeterShieldUntilTurn: 5,
          perimeterProtectsInhabitants: true,
        },
        base.players[1]!,
      ],
    };
    const visuals = computeShieldVisuals(state);
    expect(visuals.shieldedHexes.get('0,0')?.isAnchor).toBe(true);
    expect(visuals.shieldedHexes.get('1,0')?.isAnchor).toBe(false);

    const host = document.createElement('div');
    document.body.append(host);
    const card0 = state.cardsById[1]!;
    const card1 = state.cardsById[2]!;
    const dispose = render(
      () => (
        <svg viewBox="-120 -110 420 220" xmlns="http://www.w3.org/2000/svg">
          <defs>
            <clipPath id="sc-in">
              <path d={STANDARD_CARD_LAYOUT.innerMaskPath} />
            </clipPath>
            <clipPath id="sc-trim">
              <path d={STANDARD_CARD_LAYOUT.trimOuterPath} />
            </clipPath>
          </defs>
          <g transform="translate(0 0)" data-test-anchor="true">
            <CardSvgGroup
              roleText={getCardRolePrintText(card0)}
              powers={card0.powers}
              corridors={card0.tiles}
              roleSpin={card0.roleSpin}
              sharedClipPrefix="sc"
            />
            <SanctuaryCrest isAnchor={true} rotation={0} />
          </g>
          <g transform="translate(145 83.72)" data-test-neighbor="true">
            <CardSvgGroup
              roleText={getCardRolePrintText(card1)}
              powers={card1.powers}
              corridors={card1.tiles}
              roleSpin={card1.roleSpin}
              sharedClipPrefix="sc"
            />
            <SanctuaryCrest isAnchor={false} rotation={0} />
          </g>
        </svg>
      ),
      host,
    );
    disposers.push(() => {
      dispose();
      host.remove();
    });
    flush();

    const anchorGroup = host.querySelector('[data-test-anchor="true"]');
    const neighborGroup = host.querySelector('[data-test-neighbor="true"]');
    expect(anchorGroup?.querySelector('path[fill="#1e56a0"]')).not.toBeNull();
    expect(anchorGroup?.querySelector('path[fill="#ffffff"]')).not.toBeNull();
    expect(neighborGroup?.querySelector('path[stroke-dasharray="4.5 3.5"]')).not.toBeNull();
    expect(anchorGroup?.querySelector('circle')).toBeNull();
  });

  it('rotates with the card Role Hexagon across all 6 orientations (0..5)', () => {
    const rotations = [0, 1, 2, 3, 4, 5] as const;
    const host = document.createElement('div');
    document.body.append(host);
    const dispose = render(
      () => (
        <svg viewBox="-120 -110 240 220" xmlns="http://www.w3.org/2000/svg">
          {rotations.map((rot) => (
            <g data-test-rot={String(rot)}>
              <SanctuaryCrest isAnchor={true} rotation={rot} />
            </g>
          ))}
        </svg>
      ),
      host,
    );
    disposers.push(() => {
      dispose();
      host.remove();
    });
    flush();

    for (const rot of rotations) {
      const inner = host.querySelector(`[data-test-rot="${String(rot)}"] > g`);
      expect(inner).not.toBeNull();
      if (rot === 0) {
        expect(inner?.getAttribute('transform')).toBeNull();
      } else {
        expect(inner?.getAttribute('transform')).toBe(`rotate(${String(rot * 60)})`);
      }
    }
  });
});
