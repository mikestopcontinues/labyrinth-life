// import

import type { GamePowerSelect } from 'db';
import type { CardColorSelect, GamePowerInsert } from 'db';
import { cli } from 'utils/cli';

// fns

export const createGamePowers = (
  colors: CardColorSelect[]
): GamePowerInsert[] => {
  const powers: GamePowerInsert[] = ([
    { name: 'brawn', blurb: 'move maze card' },
    { name: 'charm', blurb: 'reorient other' },
    { name: 'command', blurb: 'move other' },
    { name: 'creativity', blurb: 'replace maze card' },
    { name: 'curiosity', blurb: 'reorient self' },
    { name: 'deviance', blurb: 'swap maze cards' },
    { name: 'faith', blurb: 'use goal power' },
    { name: 'greed', blurb: 'play again' },
    { name: 'gusto', blurb: 'move again' },
    { name: 'know-how', blurb: 'remove maze card' },
    { name: 'logic', blurb: 'rotate maze card' },
    { name: 'luck', blurb: 'replace hand' },
    { name: 'lust', blurb: 'use hand power' },
    { name: 'philosophy', blurb: 'choose goal' },
    { name: 'stealth', blurb: 'take shortcut' },
    { name: 'wit', blurb: 'use maze power' },
  ] as const).map((raw, i): GamePowerInsert => {
    const color = colors[i]!;
    const power = {
      ...raw,
      color_id: color.id,
    };

    return power;
  });

  return powers;
};

export const printGamePower = (
  power: GamePowerSelect,
  color: CardColorSelect,
) => {
  return [
    power.name.padStart(10),
    cli.color(color, '■'),
    power.blurb,
  ].join(' ');
};
