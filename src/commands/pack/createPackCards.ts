// import

import { generateDeck, type RoleCandidate, type TileType } from '@labyrinth-life/engine';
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
import { indexBy } from 'utils/rambo';
import { unseeded, type Random, type UniqueItem } from 'utils/random';

// fns

/**
 * Canonical rotation-invariant signature for a 6-tile loop so spun `labyrinth-deck` outputs
 * match their exact canonical `game_card` row in SQLite.
 */
const canonicalLoopKey = (tiles: readonly TileType[]): string => {
  let best = '';
  for (let shift = 0; shift < 6; shift++) {
    const rotated = Array.from({ length: 6 }, (_, i) => tiles[(i + shift) % 6]!).join(',');
    if (!best || rotated < best) {
      best = rotated;
    }
  }
  return best;
};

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
  const powerById = indexBy(gamePowers, 'id');
  const tileById = indexBy(gameTiles, 'id');

  const gameCardByLoop = new Map<string, GameCardSelect>();
  for (const gc of gameCards) {
    if (!gc.allowed) continue;
    const loop: TileType[] = [
      tileById[gc.tile_nn_id]!.name,
      tileById[gc.tile_ne_id]!.name,
      tileById[gc.tile_se_id]!.name,
      tileById[gc.tile_ss_id]!.name,
      tileById[gc.tile_sw_id]!.name,
      tileById[gc.tile_nw_id]!.name,
    ];
    gameCardByLoop.set(canonicalLoopKey(loop), gc);
  }

  const rolePool: RoleCandidate[] = gameRoles.map((r) => ({
    id: String(r.id),
    powers: [powerById[r.power_1_id]!.name, powerById[r.power_2_id]!.name],
    name: r.name,
    canon: r.canon,
  }));

  const deckSeed = pack.seed ?? `pack-${pack.id}-${Math.floor(rng.float() * 1_000_000_000)}`;
  const generated = generateDeck({
    seed: deckSeed,
    powers: gamePowers.map((p) => p.name),
    rolePool,
    config: { maxDelta: 1, maxTries: 10 },
  });

  const packCards: PackCardInsert[] = [];
  let mazeCardSpins!: UniqueItem<CardSpinSelect>;
  let gameCardSpins!: UniqueItem<CardSpinSelect>;
  let gameRoleSpins!: UniqueItem<CardSpinSelect>;

  for (const [i, card] of generated.cards.entries()) {
    if (i % 6 === 0) {
      mazeCardSpins = rng.uniqueItem(cardSpins);
      gameCardSpins = rng.uniqueItem(cardSpins);
      gameRoleSpins = rng.uniqueItem(cardSpins);
    }

    const matchedGameCard = gameCardByLoop.get(canonicalLoopKey(card.tiles));
    if (!matchedGameCard) {
      throw new Error(`No matching allowed game_card row for generated loop on card ${card.id}`);
    }

    packCards.push({
      pack_id: pack.id,
      maze_card_id: mazeCards[i]!.id,
      game_card_id: matchedGameCard.id,
      game_role_id: Number(card.roleId),
      maze_card_spin_id: mazeCardSpins()!.id,
      game_card_spin_id: gameCardSpins()!.id,
      game_role_spin_id: gameRoleSpins()!.id,
    });
  }

  return packCards;
};
