// import

import type { LibSQLDatabase } from 'drizzle-orm/libsql';
import type { CardColor, rolePower, RolePowerIns } from './schema';
import { cli } from '../utils/cli';

// fns

const printRolePower = (power: RolePowerIns, color: CardColor) => {
  return [
    power.name.padStart(10),
    cli.color(color, '■'),
    power.blurb,
  ].join(' ');
};

const createRolePowers = (colors: CardColor[]): RolePowerIns[] => {
  const powers: RolePowerIns[] = [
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
  ].map((raw, i): RolePowerIns => {
    const color = colors[i]!;
    const power = {
      ...raw,
      color_id: color.id,
    };

    console.info(printRolePower(power, color));

    return power;
  });

  return powers;
};

// export

export const seedRolePowers = async (
  db: LibSQLDatabase,
  table: typeof rolePower,
  colors: CardColor[],
) => {
  return db.insert(table)
    .values(createRolePowers(colors))
    .returning();
};
