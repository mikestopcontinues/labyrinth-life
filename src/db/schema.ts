// import

import { relations } from 'drizzle-orm';
import { index, int, real, sqliteTable, text, uniqueIndex } from 'drizzle-orm/sqlite-core';
import { mapToObj } from 'utils/rambo';
import {
  chipKeys,
  edgeTypes,
  gamePowerNames,
  edgeKeys,
  gameTileNames,
  mazeChipShapes,
  mazeChipStyles,
  edges,
  tileKeys,
} from './constants';

// shared

export const cardSpinTable = sqliteTable('card_spin', {
  id: int().primaryKey(),
  name: text({ enum: edges }).notNull().unique(),
  spin: int().notNull().unique().$type<0 | 1 | 2 | 3 | 4 | 5>(),
});
export const cardSpinRel = relations(cardSpinTable, () => ({}));
export type CardSpinTable = typeof cardSpinTable;
export type CardSpinSelect = typeof cardSpinTable.$inferSelect;
export type CardSpinInsert = typeof cardSpinTable.$inferInsert;

export const cardColorTable = sqliteTable('card_color', {
  id: int().primaryKey(),
  name: text().notNull(),
  oklch_l: int().notNull(),
  oklch_c: int().notNull(),
  oklch_h: int().notNull(),
});
export const cardColorRel = relations(cardColorTable, ({ many }) => ({
  maze_chips: many(mazeChipTable),
  game_powers: many(gamePowerTable),
}));
export type CardColorTable = typeof cardColorTable;
export type CardColorSelect = typeof cardColorTable.$inferSelect;
export type CardColorInsert = typeof cardColorTable.$inferInsert;

// game side

export const gameRoleTable = sqliteTable(
  'game_role',
  {
    id: int().primaryKey(),
    name: text().notNull(),
    canon: int({ mode: 'boolean' }).notNull().default(false),
    power_1_id: int()
      .notNull()
      .references(() => gamePowerTable.id),
    power_2_id: int()
      .notNull()
      .references(() => gamePowerTable.id),
  },
  (t) => {
    return [
      index('game_role_power_1_id_idx').on(t.power_1_id),
      index('game_role_power_2_id_idx').on(t.power_2_id),
    ];
  },
);
export const roleRel = relations(gameRoleTable, ({ one, many }) => ({
  game_power_1: one(gamePowerTable, {
    references: [gamePowerTable.id],
    fields: [gameRoleTable.power_1_id],
  }),
  game_power_2: one(gamePowerTable, {
    references: [gamePowerTable.id],
    fields: [gameRoleTable.power_2_id],
  }),
  game_powers: one(gamePowerTable, {
    references: [gamePowerTable.id, gamePowerTable.id],
    fields: [gameRoleTable.power_1_id, gameRoleTable.power_2_id],
  }),
  pack_cards: many(packCardTable),
}));
export type GameRoleTable = typeof gameRoleTable;
export type GameRoleSelect = typeof gameRoleTable.$inferSelect;
export type GameRoleInsert = typeof gameRoleTable.$inferInsert;

export const gamePowerTable = sqliteTable(
  'game_power',
  {
    id: int().primaryKey(),
    name: text({ enum: gamePowerNames }).notNull(),
    blurb: text().notNull(),
    color_id: int()
      .notNull()
      .references(() => cardColorTable.id),
  },
  (t) => {
    return [
      uniqueIndex('game_power_name_idx').on(t.name),
      index('game_power_color_id_idx').on(t.color_id),
    ];
  },
);
export const gamePowerRel = relations(gamePowerTable, ({ one }) => ({
  color: one(cardColorTable, {
    references: [cardColorTable.id],
    fields: [gamePowerTable.color_id],
  }),
}));
export type GamePowerTable = typeof gamePowerTable;
export type GamePowerSelect = typeof gamePowerTable.$inferSelect;
export type GamePowerInsert = typeof gamePowerTable.$inferInsert;

export const gameTileTable = sqliteTable('game_tile', {
  id: int().primaryKey(),
  name: text({ enum: gameTileNames }).notNull().unique(),
  path_nn: int({ mode: 'boolean' }).notNull(),
  path_se: int({ mode: 'boolean' }).notNull(),
  path_sw: int({ mode: 'boolean' }).notNull(),
});
export const gameTileRel = relations(gameTileTable, () => ({}));
export type GameTileTable = typeof gameTileTable;
export type GameTileSelect = typeof gameTileTable.$inferSelect;
export type GameTileInsert = typeof gameTileTable.$inferInsert;

export const gameCardTable = sqliteTable(
  'game_card',
  {
    id: int().primaryKey(),
    // name: text().generatedAlwaysAs(() => sql``, { mode: 'stored' }),
    allowed: int({ mode: 'boolean' }).notNull(),
    ...mapToObj(
      tileKeys.map((tileKey) => `${tileKey}_id` as const),
      () => {
        return int()
          .notNull()
          .references(() => gameTileTable.id);
      },
    ),
  },
  (t) => {
    return tileKeys.map((tileKey) => {
      return index(`game_card_${tileKey}_id_idx`).on(t[`${tileKey}_id`]);
    });
  },
);
export const gameCardRel = relations(gameCardTable, ({ one, many }) => ({
  ...mapToObj(tileKeys, (item) =>
    one(gameTileTable, {
      references: [gameTileTable.id],
      fields: [gameCardTable[`${item}_id`]],
    }),
  ),
  tiles: one(gameTileTable, {
    references: [
      gameTileTable.id,
      gameTileTable.id,
      gameTileTable.id,
      gameTileTable.id,
      gameTileTable.id,
      gameTileTable.id,
    ],
    fields: [
      gameCardTable.tile_nn_id,
      gameCardTable.tile_ne_id,
      gameCardTable.tile_se_id,
      gameCardTable.tile_ss_id,
      gameCardTable.tile_sw_id,
      gameCardTable.tile_nw_id,
    ],
  }),
  pack_cards: many(packCardTable),
}));
export type GameCardTable = typeof gameCardTable;
export type GameCardSelect = typeof gameCardTable.$inferSelect;
export type GameCardInsert = typeof gameCardTable.$inferInsert;

// puzzle layouts

export const layoutTable = sqliteTable('layout', {
  id: int().primaryKey(),
  name: text().notNull(),
  canon: int({ mode: 'boolean' }).notNull().default(false),
});
export const layoutRel = relations(layoutTable, ({ many }) => ({
  layout_cards: many(layoutCardTable),
  mazes: many(mazeTable),
}));
export type LayoutTable = typeof layoutTable;
export type LayoutSelect = typeof layoutTable.$inferSelect;
export type LayoutInsert = typeof layoutTable.$inferInsert;

export const layoutCardTable = sqliteTable(
  'layout_card',
  {
    id: int().primaryKey(),
    layout_id: int()
      .notNull()
      .references(() => layoutTable.id),
    qrs_q: int().notNull(),
    qrs_r: int().notNull(),
    qrs_s: int().notNull(),
    ...mapToObj(edgeKeys, () => {
      return text({ enum: edgeTypes });
    }),
  },
  (t) => {
    return [index('layout_card_layout_id_idx').on(t.layout_id)];
  },
);
export const layoutCardRel = relations(layoutCardTable, ({ one, many }) => ({
  layout: one(layoutTable, {
    references: [layoutTable.id],
    fields: [layoutCardTable.layout_id],
  }),
  maze_cards: many(mazeCardTable),
}));
export type LayoutCardTable = typeof layoutCardTable;
export type LayoutCardSelect = typeof layoutCardTable.$inferSelect;
export type LayoutCardInsert = typeof layoutCardTable.$inferInsert;

export const layoutTileTable = sqliteTable('layout_tile', {
  id: int().primaryKey(),
  design: text({ enum: ['full', 'hollow'] }).notNull(),
  qrs_q: int().notNull(),
  qrs_r: int().notNull(),
  qrs_s: int().notNull(),
});
export const layoutTileRel = relations(layoutTileTable, () => ({}));
export type LayoutTileTable = typeof layoutTileTable;
export type LayoutTileSelect = typeof layoutTileTable.$inferSelect;
export type LayoutTileInsert = typeof layoutTileTable.$inferInsert;

// instance

export const mazeTable = sqliteTable(
  'maze',
  {
    id: int().primaryKey(),
    layout_id: int()
      .notNull()
      .references(() => layoutTable.id),
    canon: int({ mode: 'boolean' }).notNull().default(false),
  },
  (t) => {
    return [index('maze_layout_id_idx').on(t.layout_id)];
  },
);
export const mazeRel = relations(mazeTable, ({ one, many }) => ({
  layout: one(layoutTable, {
    references: [layoutTable.id],
    fields: [mazeTable.layout_id],
  }),
  maze_cards: many(mazeCardTable),
}));
export type MazeTable = typeof mazeTable;
export type MazeSelect = typeof mazeTable.$inferSelect;
export type MazeInsert = typeof mazeTable.$inferInsert;

export const mazeCardTable = sqliteTable(
  'maze_card',
  {
    id: int().primaryKey(),
    maze_id: int()
      .notNull()
      .references(() => mazeTable.id),
    layout_card_id: int()
      .notNull()
      .references(() => layoutCardTable.id),
    chip_nw_nn_id: int()
      .notNull()
      .references(() => mazeChipTable.id),
    chip_nn_ne_id: int()
      .notNull()
      .references(() => mazeChipTable.id),
    chip_ne_se_id: int()
      .notNull()
      .references(() => mazeChipTable.id),
    chip_se_ss_id: int()
      .notNull()
      .references(() => mazeChipTable.id),
    chip_ss_sw_id: int()
      .notNull()
      .references(() => mazeChipTable.id),
    chip_sw_nw_id: int()
      .notNull()
      .references(() => mazeChipTable.id),
    logo_spin: int().notNull().default(0).$type<0 | 1 | 2 | 3 | 4 | 5>(),
  },
  (t) => {
    return [
      index('maze_card_maze_id_idx').on(t.maze_id),
      index('maze_card_layout_card_id_idx').on(t.layout_card_id),
      ...chipKeys.map((chipKey) => {
        return index(`maze_card_${chipKey}_id_idx`).on(t[`${chipKey}_id`]);
      }),
    ];
  },
);
export const mazeCardRel = relations(mazeCardTable, ({ one, many }) => ({
  maze: one(mazeTable, {
    references: [mazeTable.id],
    fields: [mazeCardTable.maze_id],
  }),
  layout_card: one(layoutCardTable, {
    references: [layoutCardTable.id],
    fields: [mazeCardTable.layout_card_id],
  }),
  ...mapToObj(chipKeys, (item) =>
    one(mazeChipTable, {
      references: [mazeChipTable.id],
      fields: [mazeCardTable[`${item}_id`]],
    }),
  ),
  chips: one(mazeChipTable, {
    references: [
      mazeChipTable.id,
      mazeChipTable.id,
      mazeChipTable.id,
      mazeChipTable.id,
      mazeChipTable.id,
      mazeChipTable.id,
    ],
    fields: [
      mazeCardTable.chip_nw_nn_id,
      mazeCardTable.chip_nn_ne_id,
      mazeCardTable.chip_ne_se_id,
      mazeCardTable.chip_se_ss_id,
      mazeCardTable.chip_ss_sw_id,
      mazeCardTable.chip_sw_nw_id,
    ],
    relationName: 'maze_cards',
  }),
  maze_tiles: many(mazeTileTable),
  pack_cards: many(packCardTable),
}));
export type MazeCardTable = typeof mazeCardTable;
export type MazeCardSelect = typeof mazeCardTable.$inferSelect;
export type MazeCardInsert = typeof mazeCardTable.$inferInsert;

export const mazeTileTable = sqliteTable(
  'maze_tile',
  {
    id: int().primaryKey(),
    maze_card_id: int()
      .notNull()
      .references(() => mazeCardTable.id),
    layout_tile_id: int()
      .notNull()
      .references(() => layoutTileTable.id),
    qrs_q: int().notNull(),
    qrs_r: int().notNull(),
    qrs_s: int().notNull(),
  },
  (t) => {
    return [index('maze_tile_maze_card_id_idx').on(t.maze_card_id)];
  },
);
export const mazeTileRel = relations(mazeTileTable, ({ one, many }) => ({
  maze_card: one(mazeCardTable, {
    references: [mazeCardTable.id],
    fields: [mazeTileTable.maze_card_id],
  }),
  layout_tile: one(layoutTileTable, {
    references: [layoutTileTable.id],
    fields: [mazeTileTable.layout_tile_id],
  }),
  maze_paths: many(mazePathTable, {
    relationName: 'tiles',
  }),
}));
export type MazeTileTable = typeof mazeTileTable;
export type MazeTileSelect = typeof mazeTileTable.$inferSelect;
export type MazeTileInsert = typeof mazeTileTable.$inferInsert;

export const mazePathTable = sqliteTable(
  'maze_path',
  {
    id: int().primaryKey(),
    tile_1_id: int()
      .notNull()
      .references(() => mazeTileTable.id),
    tile_2_id: int().references(() => mazeTileTable.id),
  },
  (t) => {
    return [
      index('maze_path_tile_1_id_idx').on(t.tile_1_id),
      index('maze_path_tile_2_id_idx').on(t.tile_2_id),
    ];
  },
);
export const mazePathRel = relations(mazePathTable, ({ one }) => ({
  tile_1: one(mazeTileTable, {
    references: [mazeTileTable.id],
    fields: [mazePathTable.tile_1_id],
  }),
  tile_2: one(mazeTileTable, {
    references: [mazeTileTable.id],
    fields: [mazePathTable.tile_2_id],
  }),
  tiles: one(mazeTileTable, {
    references: [mazeTileTable.id, mazeTileTable.id],
    fields: [mazePathTable.tile_1_id, mazePathTable.tile_2_id],
  }),
}));
export type MazePathTable = typeof mazePathTable;
export type MazePathSelect = typeof mazePathTable.$inferSelect;
export type MazePathInsert = typeof mazePathTable.$inferInsert;

export const mazeChipTable = sqliteTable(
  'maze_chip',
  {
    id: int().primaryKey(),
    shape: text({ enum: mazeChipShapes }).notNull(),
    style: text({ enum: mazeChipStyles }).notNull(),
    color_id: int()
      .notNull()
      .references(() => cardColorTable.id),
  },
  (t) => {
    return [
      uniqueIndex('maze_chip_shape_style_color_id_idx').on(t.shape, t.style, t.color_id),
      index('maze_chip_color_id_idx').on(t.color_id),
    ];
  },
);
export const mazeChipRel = relations(mazeChipTable, ({ one }) => ({
  color: one(cardColorTable, {
    references: [cardColorTable.id],
    fields: [mazeChipTable.color_id],
  }),
}));
export type MazeChipTable = typeof mazeChipTable;
export type MazeChipSelect = typeof mazeChipTable.$inferSelect;
export type MazeChipInsert = typeof mazeChipTable.$inferInsert;

// packs

/**
 * A pack is a single instance of Labyrinth Life. There is one "canon" pack, which is the default set of cards. The rest are custom packs.
 */
export const packTable = sqliteTable(
  'pack',
  {
    id: int().primaryKey(),
    name: text().notNull(),
    canon: int({ mode: 'boolean' }).notNull().default(false),
    seed: text(),
  },
  (t) => [uniqueIndex('pack_seed_idx').on(t.seed)],
);
export const packRel = relations(packTable, ({ many }) => ({
  pack_cards: many(packCardTable),
}));
export type PackTable = typeof packTable;
export type PackSelect = typeof packTable.$inferSelect;
export type PackInsert = typeof packTable.$inferInsert;

/**
 * Persisted game-engine deck permutation keyed by seed so re-running or recalling a seed
 * loads the exact balanced deck directly from SQLite.
 */
export const engineDeckTable = sqliteTable(
  'engine_deck',
  {
    id: int().primaryKey(),
    seed: text().notNull(),
    spec_hash: text().notNull(),
    powers_json: text().notNull(),
    max_delta: int().notNull(),
    span_value: real().notNull(),
    exit_value: real().notNull(),
    power_value_delta: real().notNull(),
    cards_json: text().notNull(),
    created_at: text().notNull(),
  },
  (t) => [uniqueIndex('engine_deck_seed_spec_idx').on(t.seed, t.spec_hash)],
);
export const engineDeckRel = relations(engineDeckTable, () => ({}));
export type EngineDeckTable = typeof engineDeckTable;
export type EngineDeckSelect = typeof engineDeckTable.$inferSelect;
export type EngineDeckInsert = typeof engineDeckTable.$inferInsert;

/**
 * A pack card is a single card in a pack. It has a game-side and a maze-side. The maze- and game-side cards are spun.
 */
export const packCardTable = sqliteTable(
  'pack_card',
  {
    id: int().primaryKey(),
    pack_id: int()
      .notNull()
      .references(() => packTable.id),
    game_role_id: int()
      .notNull()
      .references(() => gameRoleTable.id),
    game_card_id: int()
      .notNull()
      .references(() => gameCardTable.id),
    maze_card_id: int()
      .notNull()
      .references(() => mazeCardTable.id),
    game_role_spin_id: int()
      .notNull()
      .references(() => cardSpinTable.id),
    game_card_spin_id: int()
      .notNull()
      .references(() => cardSpinTable.id),
    maze_card_spin_id: int()
      .notNull()
      .references(() => cardSpinTable.id),
  },
  (t) => {
    return [
      index('pack_card_pack_id_idx').on(t.pack_id),
      index('pack_card_game_role_id_idx').on(t.game_role_id),
      index('pack_card_game_card_id_idx').on(t.game_card_id),
      index('pack_card_maze_card_id_idx').on(t.maze_card_id),
      index('pack_card_game_role_spin_id_idx').on(t.game_role_spin_id),
      index('pack_card_game_card_spin_id_idx').on(t.game_card_spin_id),
      index('pack_card_maze_card_spin_id_idx').on(t.maze_card_spin_id),
    ];
  },
);
export const packCardRel = relations(packCardTable, ({ one }) => ({
  pack: one(packTable, {
    references: [packTable.id],
    fields: [packCardTable.pack_id],
  }),

  game_role: one(gameRoleTable, {
    references: [gameRoleTable.id],
    fields: [packCardTable.game_role_id],
  }),
  game_card: one(gameCardTable, {
    references: [gameCardTable.id],
    fields: [packCardTable.game_card_id],
  }),
  maze_card: one(mazeCardTable, {
    references: [mazeCardTable.id],
    fields: [packCardTable.maze_card_id],
  }),

  game_role_spin: one(cardSpinTable, {
    references: [cardSpinTable.id],
    fields: [packCardTable.game_role_spin_id],
  }),
  game_card_spin: one(cardSpinTable, {
    references: [cardSpinTable.id],
    fields: [packCardTable.game_card_spin_id],
  }),
  maze_card_spin: one(cardSpinTable, {
    references: [cardSpinTable.id],
    fields: [packCardTable.maze_card_spin_id],
  }),
}));
export type PackCardTable = typeof packCardTable;
export type PackCardSelect = typeof packCardTable.$inferSelect;
export type PackCardInsert = typeof packCardTable.$inferInsert;
