// import

import { CANONICAL_THEME, type ResolvedTheme } from '@labyrinth-life/engine';
import type { GamePowerSelect, GameRoleInsert } from 'db';

// fns

export const createGameRoles = (
  gamePowers: GamePowerSelect[],
  theme: ResolvedTheme = CANONICAL_THEME,
): GameRoleInsert[] => {
  const powers = new Map<string, GamePowerSelect>(gamePowers.map((p) => [p.name, p]));

  return theme.content.rolePool.flatMap((role): GameRoleInsert[] => {
    const p1 = powers.get(role.powers[0]);
    const p2 = powers.get(role.powers[1]);
    if (!p1 || !p2) {
      return [];
    }
    return [
      {
        canon: role.canon,
        power_1_id: p1.id,
        power_2_id: p2.id,
        name: role.name,
      },
    ];
  });
};
