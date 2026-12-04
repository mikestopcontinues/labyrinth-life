// import

import {
  CANONICAL_THEME,
  getPowerMetaMap,
  POWER_NAMES,
  type ResolvedTheme,
} from '@labyrinth-life/engine';
import type { CardColorSelect, GamePowerInsert, GamePowerSelect } from 'db';
import { cli } from 'utils/cli';

// fns

export const createGamePowers = (
  colors: CardColorSelect[],
  theme: ResolvedTheme = CANONICAL_THEME,
): GamePowerInsert[] => {
  const metaMap = getPowerMetaMap(theme);
  return POWER_NAMES.map((name, i): GamePowerInsert => {
    const color = colors[i]!;
    return {
      name,
      blurb: metaMap[name].blurb,
      color_id: color.id,
    };
  });
};

export const printGamePower = (power: GamePowerSelect, color: CardColorSelect) => {
  return [power.name.padStart(10), cli.color(color, '■'), power.blurb].join(' ');
};
