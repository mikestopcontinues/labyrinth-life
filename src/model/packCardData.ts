// import

import type { PackSelect, PackCardSelect, GameCardSelect, GameRoleSelect, GamePowerSelect, GameTileSelect, MazeCardSelect, MazeTileSelect, MazePathSelect, MazeChipSelect, CardSpinSelect, CardColorSelect, MazeSelect, LayoutCardSelect, LayoutTileSelect } from 'db';
import type { PackData } from '../model/packData';
import { ensure, once } from 'utils/rambo';

// types

export type GameTileLoop = [
  GameTileSelect, GameTileSelect, GameTileSelect,
  GameTileSelect, GameTileSelect, GameTileSelect,
];

export type MazeChipLoop = [
  MazeChipSelect, MazeChipSelect, MazeChipSelect,
  MazeChipSelect, MazeChipSelect, MazeChipSelect,
];

export type GamePower = GamePowerSelect & { color: CardColorSelect };
export type GamePowers = [GamePower, GamePower];

// class

export class PackCardData {
  readonly data: PackData;
  readonly packCardId: number;

  constructor(packCardId: number, data: PackData) {
    this.packCardId = packCardId;
    this.data = data;

    if (!data.packCardById.has(packCardId)) {
      throw new Error(`Pack card ${packCardId} not found`);
    }
  }

  get pack(): PackSelect {
    return this.data.pack;
  }

  get packCard(): PackCardSelect {
    return ensure(this.data.packCardById.get(this.packCardId));
  }

  get gameCard(): GameCardSelect {
    return ensure(this.data.gameCardById.get(this.packCard.game_card_id));
  }

  get gameCardSpin(): CardSpinSelect {
    return ensure(this.data.cardSpinById.get(this.packCard.game_card_spin_id));
  }

  get gameRole(): GameRoleSelect {
    return ensure(this.data.gameRoleById.get(this.packCard.game_role_id));
  }

  get gameRoleSpin(): CardSpinSelect {
    return ensure(this.data.cardSpinById.get(this.packCard.game_role_spin_id));
  }

  get gamePower1(): GamePower {
    const power = ensure(this.data.gamePowerById.get(this.gameRole.power_1_id));
    return {
      ...power,
      color: ensure(this.data.cardColorById.get(power.color_id)),
    };
  }

  get gamePower2(): GamePower {
    const power = ensure(this.data.gamePowerById.get(this.gameRole.power_2_id));
    return {
      ...power,
      color: ensure(this.data.cardColorById.get(power.color_id)),
    };
  }

  get gamePowers(): GamePowers {
    return [this.gamePower1, this.gamePower2];
  }

  get gameTiles(): GameTileLoop {
    const gameCard = this.gameCard;

    return [
      gameCard.tile_nn_id,
      gameCard.tile_ne_id,
      gameCard.tile_se_id,
      gameCard.tile_ss_id,
      gameCard.tile_sw_id,
      gameCard.tile_nw_id,
    ].map((tileId) => {
      return ensure(this.data.gameTileById.get(tileId));
    }) as GameTileLoop;
  }

  get maze(): MazeSelect {
    return ensure(this.data.maze);
  }

  get mazeCard(): MazeCardSelect {
    return ensure(this.data.mazeCardById.get(this.packCard.maze_card_id));
  }

  get layoutCard(): LayoutCardSelect {
    return ensure(this.data.layoutCardById.get(this.mazeCard.layout_card_id));
  }

  get layoutTileById(): Map<number, LayoutTileSelect> {
    return this.data.layoutTileById;
  }

  get mazeCardSpin(): CardSpinSelect {
    return ensure(this.data.cardSpinById.get(this.packCard.maze_card_spin_id));
  }

  get mazeCardChips(): MazeChipLoop {
    const mazeCard = this.mazeCard;

    return [
      mazeCard.chip_nw_nn_id,
      mazeCard.chip_nn_ne_id,
      mazeCard.chip_ne_se_id,
      mazeCard.chip_se_ss_id,
      mazeCard.chip_ss_sw_id,
      mazeCard.chip_sw_nw_id,
    ].map((chipId) => {
      return ensure(this.data.mazeChipById.get(chipId));
    }) as MazeChipLoop;
  }

  get cardColorById(): Map<number, CardColorSelect> {
    return this.data.cardColorById;
  };

  mazeCardTiles = once((): MazeTileSelect[] => {
    const mazeCard = this.mazeCard;

    return this.data.mazeTiles.filter((tile) => {
      return tile.maze_card_id === mazeCard.id;
    });
  });

  mazeCardPaths = once((): MazePathSelect[] => {
    const mazeTileIds = new Set(this.mazeCardTiles().map(tile => tile.id));

    return this.data.mazePaths.filter((path) => {
      return mazeTileIds.has(path.tile_1_id)
        || mazeTileIds.has(path.tile_2_id!);
    });
  });

  mazeCardPathsByTileId = once(() => {
    const map = new Map<number, Set<MazePathSelect>>();

    for (const path of this.mazeCardPaths()) {
      for (const tile of [path.tile_1_id, path.tile_2_id]) {
        if (!tile) continue;

        if (!map.has(tile)) {
          map.set(tile, new Set());
        }

        map.get(tile)!.add(path);
      }
    }

    return map;
  });
}
