// import

import {
  type PackSelect,
  type GameCardSelect,
  type GameRoleSelect,
  type MazeCardSelect,
  type CardSpinSelect,
  type PackCardInsert,
  type GameTileSelect,
  type GamePowerSelect,
} from 'db';
import { pairGameCardRoles } from 'game/pairGameCardRoles';
import { unseeded, type Random, type UniqueItem } from 'utils/random';

// fns

export const createPackCards = (
  pack: PackSelect,
  cardSpins: CardSpinSelect[],
  gameRoles: GameRoleSelect[],
  gamePowers: GamePowerSelect[],
  gameTiles: GameTileSelect[],
  gameCards: GameCardSelect[],
  mazeCards: MazeCardSelect[],
  rng: Random = unseeded,
): PackCardInsert[] => {
  const packCards: PackCardInsert[] = [];
  const roleCards = pairGameCardRoles(gameCards, gameRoles, gamePowers, gameTiles, {
    maxDelta: 1,
    maxTries: 10,
    rng,
  });

  let mazeCardSpins!: UniqueItem<CardSpinSelect>;
  let gameCardSpins!: UniqueItem<CardSpinSelect>;
  let gameRoleSpins!: UniqueItem<CardSpinSelect>;

  for (const [i, { role, card }] of roleCards.entries()) {
    if (i % 6 === 0) {
      mazeCardSpins = rng.uniqueItem(cardSpins);
      gameCardSpins = rng.uniqueItem(cardSpins);
      gameRoleSpins = rng.uniqueItem(cardSpins);
    }

    packCards.push({
      pack_id: pack.id,

      maze_card_id: mazeCards[i]!.id,
      game_card_id: card.id,
      game_role_id: role.id,

      maze_card_spin_id: mazeCardSpins()!.id,
      game_card_spin_id: gameCardSpins()!.id,
      game_role_spin_id: gameRoleSpins()!.id,
    });
  }

  return packCards;
};
