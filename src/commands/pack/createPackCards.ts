// import

import { type PackSelect, type GameCardSelect, type GameRoleSelect, type MazeCardSelect, type CardSpinSelect, PACK_CARDS, type PackCardInsert, type GameTileSelect, type GamePowerSelect } from 'db';
import { pairGameCardRoles } from 'game/pairGameCardRoles';
import { unseeded } from 'utils/random';

// fns

export const createPackCards = (
  pack: PackSelect,
  cardSpins: CardSpinSelect[],
  gameRoles: GameRoleSelect[],
  gamePowers: GamePowerSelect[],
  gameTiles: GameTileSelect[],
  gameCards: GameCardSelect[],
  mazeCards: MazeCardSelect[],
): PackCardInsert[] => {
  const packCards: PackCardInsert[] = [];
  const roleCards = pairGameCardRoles(gameCards, gameRoles, gamePowers, gameTiles);

  let mazeCardSpins = unseeded.uniqueItem(cardSpins);
  let gameCardSpins = unseeded.uniqueItem(cardSpins);
  let gameRoleSpins = unseeded.uniqueItem(cardSpins);

  for (const [i, { role, card }] of roleCards.entries()) {
    packCards.push({
      pack_id: pack.id,

      maze_card_id: mazeCards[i]!.id,
      game_card_id: card.id,
      game_role_id: role.id,

      maze_card_spin_id: mazeCardSpins()!.id,
      game_card_spin_id: gameCardSpins()!.id,
      game_role_spin_id: gameRoleSpins()!.id,
    });

    if (i !== PACK_CARDS - 1 && i % 6 === 5) {
      mazeCardSpins = unseeded.uniqueItem(cardSpins);
      gameCardSpins = unseeded.uniqueItem(cardSpins);
      gameRoleSpins = unseeded.uniqueItem(cardSpins);
    }
  }

  return packCards;
};
