// import

import { type DbClient, type PackSelect, type PackCardSelect, type PackCardTable, type GameCardSelect, type GameRoleSelect, type MazeCardSelect, type CardSpinSelect, PACK_CARDS, type PackCardInsert, type GameTileSelect, type GamePowerSelect } from 'db';
import { pairGameCardRoles } from 'game/pairGameCardRoles';
import { unseeded } from 'utils/random';

// fns

const createPackCards = (
  pack: PackSelect,
  gameCards: GameCardSelect[],
  mazeCards: MazeCardSelect[],
  gameRoles: GameRoleSelect[],
  spins: CardSpinSelect[],
  gameTiles: GameTileSelect[],
  gamePowers: GamePowerSelect[],
): PackCardInsert[] => {
  const packCards: PackCardInsert[] = [];
  const roleCards = pairGameCardRoles(gameCards, gameRoles, gamePowers, gameTiles);

  let mazeCardSpins = unseeded.uniqueItem(spins);
  let gameCardSpins = unseeded.uniqueItem(spins);
  let gameRoleSpins = unseeded.uniqueItem(spins);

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
      mazeCardSpins = unseeded.uniqueItem(spins);
      gameCardSpins = unseeded.uniqueItem(spins);
      gameRoleSpins = unseeded.uniqueItem(spins);
    }
  }

  return packCards;
};

// export

export const seedPackCards = async (
  db: DbClient,
  table: PackCardTable,
  pack: PackSelect,
  gameCards: GameCardSelect[],
  mazeCards: MazeCardSelect[],
  gameRoles: GameRoleSelect[],
  spins: CardSpinSelect[],
  gameTiles: GameTileSelect[],
  gamePowers: GamePowerSelect[],
): Promise<PackCardSelect[]> => {
  return db.insert(table)
    .values(createPackCards(pack, gameCards, mazeCards, gameRoles, spins, gameTiles, gamePowers))
    .returning()
    .all();
};
