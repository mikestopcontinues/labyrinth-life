// import

import type { LibSQLDatabase } from 'drizzle-orm/libsql';
import type { rolePower, RolePowerIns } from './schema';
import { ansiHue, colors } from './colors';

// fns

const printRolePower = (power: RolePowerIns) => {
  return [
    power.name.padStart(10),
    ansiHue(power.hue)('■'),
    power.blurb,
  ].join(' ');
};

const createRolePowers = (): RolePowerIns[] => {
  const powers: RolePowerIns[] = [
    { hue: 0, name: 'charm', blurb: 'reorient other' },
    { hue: 0, name: 'deviance', blurb: 'swap maze cards' },
    { hue: 0, name: 'philosophy', blurb: 'choose goal' },
    { hue: 0, name: 'brawn', blurb: 'move maze card' },
    { hue: 0, name: 'logic', blurb: 'rotate maze card' },
    { hue: 0, name: 'luck', blurb: 'replace hand' },
    { hue: 0, name: 'wit', blurb: 'use maze power' },
    { hue: 0, name: 'greed', blurb: 'play again' },
    { hue: 0, name: 'gusto', blurb: 'move again' },
    { hue: 0, name: 'creativity', blurb: 'replace maze card' },
    { hue: 0, name: 'know-how', blurb: 'remove maze card' },
    { hue: 0, name: 'command', blurb: 'move other' },
    { hue: 0, name: 'stealth', blurb: 'take shortcut' },
    { hue: 0, name: 'curiosity', blurb: 'reorient self' },
    { hue: 0, name: 'faith', blurb: 'use goal power' },
    { hue: 0, name: 'lust', blurb: 'use hand power' },
  ];

  powers.forEach((power, i) => {
    power.hue = colors[i]!;
  });

  console.info(powers.map(printRolePower).join('\n'));

  return powers;
};

// export

export const seedRolePowers = async (
  db: LibSQLDatabase,
  table: typeof rolePower,
) => {
  return db.insert(table)
    .values(createRolePowers())
    .returning();
};
