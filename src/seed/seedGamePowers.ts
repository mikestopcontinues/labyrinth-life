// import

import type { DbClient } from 'db';
import type { CardColorSelect, GamePowerTable, GamePowerInsert } from 'db';
import { cli } from 'utils/cli';

// fns

const printGamePower = (power: GamePowerInsert, color: CardColorSelect) => {
  return [
    power.name.padStart(10),
    cli.color(color, '■'),
    power.blurb,
  ].join(' ');
};

const createGamePowers = (colors: CardColorSelect[]): GamePowerInsert[] => {
  const powers: GamePowerInsert[] = [
    { name: 'charm', blurb: 'reorient other' },
    { name: 'deviance', blurb: 'swap maze cards' },
    { name: 'philosophy', blurb: 'choose goal' },
    { name: 'brawn', blurb: 'move maze card' },
    { name: 'logic', blurb: 'rotate maze card' },
    { name: 'luck', blurb: 'replace hand' },
    { name: 'wit', blurb: 'use maze power' },
    { name: 'greed', blurb: 'play again' },
    { name: 'gusto', blurb: 'move again' },
    { name: 'creativity', blurb: 'replace maze card' },
    { name: 'know-how', blurb: 'remove maze card' },
    { name: 'command', blurb: 'move other' },
    { name: 'stealth', blurb: 'take shortcut' },
    { name: 'curiosity', blurb: 'reorient self' },
    { name: 'faith', blurb: 'use goal power' },
    { name: 'lust', blurb: 'use hand power' },
  ].map((raw, i): GamePowerInsert => {
    const color = colors[i]!;
    const power = {
      ...raw,
      color_id: color.id,
    };

    console.info(printGamePower(power, color));

    return power;
  });

  return powers;
};

// export

export const seedGamePowers = async (
  db: DbClient,
  table: GamePowerTable,
  colors: CardColorSelect[],
) => {
  return db.insert(table)
    .values(createGamePowers(colors))
    .returning();
};
