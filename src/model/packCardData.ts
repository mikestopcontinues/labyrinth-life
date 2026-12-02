// import

import type {
  PackSelect,
  PackCardSelect,
  GameCardSelect,
  GameRoleSelect,
  GamePowerSelect,
  GameTileSelect,
  MazeCardSelect,
  MazeTileSelect,
  MazePathSelect,
  MazeChipSelect,
  CardSpinSelect,
  CardColorSelect,
  MazeSelect,
  LayoutCardSelect,
  LayoutTileSelect,
} from 'db';
import type { PackData } from './packData';
import { ensure, once } from 'utils/rambo';

// types

export type GameTileLoop = [
  GameTileSelect,
  GameTileSelect,
  GameTileSelect,
  GameTileSelect,
  GameTileSelect,
  GameTileSelect,
];

export type MazeChipLoop = [
  MazeChipSelect,
  MazeChipSelect,
  MazeChipSelect,
  MazeChipSelect,
  MazeChipSelect,
  MazeChipSelect,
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
    const byId = this.data.gameTileById;

    return [
      ensure(byId.get(gameCard.tile_nn_id)),
      ensure(byId.get(gameCard.tile_ne_id)),
      ensure(byId.get(gameCard.tile_se_id)),
      ensure(byId.get(gameCard.tile_ss_id)),
      ensure(byId.get(gameCard.tile_sw_id)),
      ensure(byId.get(gameCard.tile_nw_id)),
    ];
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
    const byId = this.data.mazeChipById;

    return [
      ensure(byId.get(mazeCard.chip_nw_nn_id)),
      ensure(byId.get(mazeCard.chip_nn_ne_id)),
      ensure(byId.get(mazeCard.chip_ne_se_id)),
      ensure(byId.get(mazeCard.chip_se_ss_id)),
      ensure(byId.get(mazeCard.chip_ss_sw_id)),
      ensure(byId.get(mazeCard.chip_sw_nw_id)),
    ];
  }

  get cardColorById(): Map<number, CardColorSelect> {
    return this.data.cardColorById;
  }

  mazeCardTiles = once((): MazeTileSelect[] => {
    return this.data.mazeTilesByCardId.get(this.mazeCard.id) ?? [];
  });

  mazeCardPaths = once((): MazePathSelect[] => {
    const paths = new Set<MazePathSelect>();

    for (const tile of this.mazeCardTiles()) {
      const tilePaths = this.data.mazePathsByTileId.get(tile.id);
      if (!tilePaths) continue;
      for (const path of tilePaths) {
        paths.add(path);
      }
    }

    return [...paths];
  });

  mazeCardPathsByTileId = once((): Map<number, Set<MazePathSelect>> => {
    const map = new Map<number, Set<MazePathSelect>>();

    for (const tile of this.mazeCardTiles()) {
      const tilePaths = this.data.mazePathsByTileId.get(tile.id);
      if (tilePaths) {
        map.set(tile.id, tilePaths);
      }
    }

    return map;
  });
}
