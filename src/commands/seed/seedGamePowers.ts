// import

import type { GamePowerSelect } from 'db';
import type { CardColorSelect, GamePowerInsert } from 'db';
import { cli } from 'utils/cli';

// fns

export const createGamePowers = (colors: CardColorSelect[]): GamePowerInsert[] => {
  const powers: GamePowerInsert[] = (
    [
      // do not sort
      { name: 'deviance', blurb: 'swap maze cards' },
      { name: 'charm', blurb: 'reorient other' },
      { name: 'philosophy', blurb: 'choose goal' },
      { name: 'brawn', blurb: 'move maze card' },
      { name: 'logic', blurb: 'rotate maze card' },
      { name: 'luck', blurb: 'replace hand' },
      { name: 'wit', blurb: 'use maze power' },
      { name: 'greed', blurb: 'play again' },
      { name: 'creativity', blurb: 'replace maze card' },
      { name: 'gusto', blurb: 'move again' },
      { name: 'know-how', blurb: 'remove maze card' },
      { name: 'command', blurb: 'move other' },
      { name: 'stealth', blurb: 'take shortcut' },
      { name: 'faith', blurb: 'use goal power' },
      { name: 'curiosity', blurb: 'reorient self' },
      { name: 'lust', blurb: 'use hand power' },
    ] as const
  ).map((raw, i): GamePowerInsert => {
    const color = colors[i]!;
    const power = {
      ...raw,
      color_id: color.id,
    };

    return power;
  });

  return powers;
};

export const printGamePower = (power: GamePowerSelect, color: CardColorSelect) => {
  return [power.name.padStart(10), cli.color(color, '■'), power.blurb].join(' ');
};
