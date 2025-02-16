// import

import type { LibSQLDatabase } from 'drizzle-orm/libsql';
import type { rolePower } from './schema';

// export

export const seedRolePowers = async (
  db: LibSQLDatabase,
  table: typeof rolePower,
) => {
  return db.insert(table).values([
    { name: 'philosophy', blurb: 'choose goal', hue: 25 },
    { name: 'brawn', blurb: 'move maze card', hue: 45 },
    { name: 'logic', blurb: 'rotate maze card', hue: 59 },
    { name: 'luck', blurb: 'replace hand', hue: 69 },
    { name: 'wit', blurb: 'use maze power', hue: 92 },
    { name: 'greed', blurb: 'play again', hue: 125 },
    { name: 'gusto', blurb: 'move again', hue: 128 },
    { name: 'creativity', blurb: 'replace maze card', hue: 173 },
    { name: 'know-how', blurb: 'remove maze card', hue: 210 },
    { name: 'command', blurb: 'move other', hue: 217 },
    { name: 'stealth', blurb: 'take shortcut', hue: 260 },
    { name: 'curiosity', blurb: 'reorient self', hue: 279 },
    { name: 'faith', blurb: 'use goal power', hue: 315 },
    { name: 'lust', blurb: 'use hand power', hue: 327 },
    { name: 'charm', blurb: 'reorient other', hue: 340 },
    { name: 'deviance', blurb: 'swap maze cards', hue: 357 },
    // { name: 'void', blurb: '???', hue: 0 },
  ]).returning();
};
