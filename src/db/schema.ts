// import

import { relations } from 'drizzle-orm';
import { int, sqliteTable, text } from 'drizzle-orm/sqlite-core';
import { mapToObj } from 'utils/rambo';
import { edges, joints } from './utils';

// shared

export const cardSpinTable = sqliteTable('card_spin', {
  id: int().primaryKey(),
  name: text({ enum: edges }).notNull().unique(),
  spin: int().notNull().unique().$type<0 | 1 | 2 | 3 | 4 | 5>(),
});
export const cardSpinRel = relations(cardSpinTable, ({ many }) => ({
  // game_cards: many(packCardTable, { relationName: 'game_spin' }),
  // maze_cards: many(packCardTable, { relationName: 'maze_spin' }),
}));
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
  role_powers: many(rolePowerTable),
}));
export type CardColorTable = typeof cardColorTable;
export type CardColorSelect = typeof cardColorTable.$inferSelect;
export type CardColorInsert = typeof cardColorTable.$inferInsert;

// game roles

export const roleTable = sqliteTable('role', {
  id: int().primaryKey(),
  name: text().notNull(),
  canon: int({ mode: 'boolean' }).notNull().default(false),
  power_1_id: int().notNull().references(() => rolePowerTable.id),
  power_2_id: int().notNull().references(() => rolePowerTable.id),
});
export const roleRel = relations(roleTable, ({ one, many }) => ({
  power_1: one(rolePowerTable, {
    references: [rolePowerTable.id],
    fields: [roleTable.power_1_id],
  }),
  power_2: one(rolePowerTable, {
    references: [rolePowerTable.id],
    fields: [roleTable.power_2_id],
  }),
  powers: one(rolePowerTable, {
    references: [
      rolePowerTable.id,
      rolePowerTable.id,
    ],
    fields: [
      roleTable.power_1_id,
      roleTable.power_2_id,
    ],
  }),
  pack_cards: many(packCardTable),
}));
export type RoleTable = typeof roleTable;
export type RoleSelect = typeof roleTable.$inferSelect;
export type RoleInsert = typeof roleTable.$inferInsert;

export const rolePowerTable = sqliteTable('role_power', {
  id: int().primaryKey(),
  name: text().notNull(),
  blurb: text().notNull(),
  color_id: int().notNull().references(() => cardColorTable.id),
});
export const rolePowerRel = relations(rolePowerTable, ({ one, many }) => ({
  color: one(cardColorTable, {
    references: [cardColorTable.id],
    fields: [rolePowerTable.color_id],
  }),
  // roles: many(roleTable, { relationName: 'powers' }),
}));
export type RolePowerTable = typeof rolePowerTable;
export type RolePowerSelect = typeof rolePowerTable.$inferSelect;
export type RolePowerInsert = typeof rolePowerTable.$inferInsert;

// game maps

export const gameTileTable = sqliteTable('game_tile', {
  id: int().primaryKey(),
  name: text({
    enum: ['wall', 'loop', 'east', 'west', 'fork'],
  }).notNull().unique(),
  path_nn: int({ mode: 'boolean' }).notNull(),
  path_se: int({ mode: 'boolean' }).notNull(),
  path_sw: int({ mode: 'boolean' }).notNull(),
});
export const gameTileRel = relations(gameTileTable, ({ many }) => ({
  // game_cards: many(gameCardTable, { relationName: 'tiles' }),
}));
export type GameTileTable = typeof gameTileTable;
export type GameTileSelect = typeof gameTileTable.$inferSelect;
export type GameTileInsert = typeof gameTileTable.$inferInsert;

const gameTileEdges = edges.map(edge => `tile_${edge}` as const);
export const gameCardTable = sqliteTable('game_card', {
  id: int().primaryKey(),
  // name: text().generatedAlwaysAs(() => sql``, { mode: 'stored' }),
  allowed: int({ mode: 'boolean' }).notNull(),
  tile_nn_id: int().notNull().references(() => gameTileTable.id),
  tile_ne_id: int().notNull().references(() => gameTileTable.id),
  tile_se_id: int().notNull().references(() => gameTileTable.id),
  tile_ss_id: int().notNull().references(() => gameTileTable.id),
  tile_sw_id: int().notNull().references(() => gameTileTable.id),
  tile_nw_id: int().notNull().references(() => gameTileTable.id),
});
export const gameCardRel = relations(gameCardTable, ({ one, many }) => ({
  ...mapToObj(gameTileEdges, item => one(gameTileTable, {
    references: [gameTileTable.id],
    fields: [gameCardTable[`${item}_id`]],
  })),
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

export const layoutCardTable = sqliteTable('layout_card', {
  id: int().primaryKey(),
  layout_id: int().notNull().references(() => layoutTable.id),
  qrs_q: int().notNull(),
  qrs_r: int().notNull(),
  qrs_s: int().notNull(),
  edge_nn: text({ enum: ['entry', 'exit'] }),
  edge_ne: text({ enum: ['entry', 'exit'] }),
  edge_se: text({ enum: ['entry', 'exit'] }),
  edge_ss: text({ enum: ['entry', 'exit'] }),
  edge_sw: text({ enum: ['entry', 'exit'] }),
  edge_nw: text({ enum: ['entry', 'exit'] }),
});
export const layoutCardRel = relations(layoutCardTable, ({ one, many }) => ({
  layout: one(layoutTable, {
    references: [layoutTable.id],
    fields: [layoutCardTable.layout_id],
  }),
  layout_tiles: many(layoutTileTable),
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
export const layoutTileRel = relations(layoutTileTable, ({ one }) => ({}));
export type LayoutTileTable = typeof layoutTileTable;
export type LayoutTileSelect = typeof layoutTileTable.$inferSelect;
export type LayoutTileInsert = typeof layoutTileTable.$inferInsert;

// instance

export const mazeTable = sqliteTable('maze', {
  id: int().primaryKey(),
  layout_id: int().notNull().references(() => layoutTable.id),
  canon: int({ mode: 'boolean' }).notNull().default(false),
});
export const mazeRel = relations(mazeTable, ({ one, many }) => ({
  layoutTable: one(layoutTable, {
    references: [layoutTable.id],
    fields: [mazeTable.layout_id],
  }),
  maze_cards: many(mazeCardTable),
}));
export type MazeTable = typeof mazeTable;
export type MazeSelect = typeof mazeTable.$inferSelect;
export type MazeInsert = typeof mazeTable.$inferInsert;

const chipEdges = joints.map(joint => `chip_${joint}` as const);
export const mazeCardTable = sqliteTable('maze_card', {
  id: int().primaryKey(),
  maze_id: int().notNull().references(() => mazeTable.id),
  layout_card_id: int().notNull().references(() => layoutCardTable.id),
  chip_nw_nn_id: int().notNull().references(() => mazeChipTable.id),
  chip_nn_ne_id: int().notNull().references(() => mazeChipTable.id),
  chip_ne_se_id: int().notNull().references(() => mazeChipTable.id),
  chip_se_ss_id: int().notNull().references(() => mazeChipTable.id),
  chip_ss_sw_id: int().notNull().references(() => mazeChipTable.id),
  chip_sw_nw_id: int().notNull().references(() => mazeChipTable.id),
});
export const mazeCardRel = relations(mazeCardTable, ({ one, many }) => ({
  mazeTable: one(mazeTable, {
    references: [mazeTable.id],
    fields: [mazeCardTable.maze_id],
  }),
  layout_card: one(layoutCardTable, {
    references: [layoutCardTable.id],
    fields: [mazeCardTable.layout_card_id],
  }),
  ...mapToObj(chipEdges, item => one(mazeChipTable, {
    references: [mazeChipTable.id],
    fields: [mazeCardTable[`${item}_id`]],
  })),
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

// export const mazeCardTileTable = sqliteTable('maze_card_tile', {
//   id: int().primaryKey(),
//   maze_card_id: int().notNull().references(() => mazeCardTable.id),
//   edge: text({ enum: ['entry', 'exit'] }),
//   qrs_q: int().notNull(),
//   qrs_r: int().notNull(),
//   qrs_s: int().notNull(),
// });
// export const mazeCardTileRel = relations(mazeCardTileTable, ({ one, many }) => ({
//   maze_card: one(mazeCardTable, {
//     references: [mazeCardTable.id],
//     fields: [mazeCardTileTable.maze_card_id],
//   }),
//   maze_edges: many(mazeCardEdgeTable, { relationName: 'tiles' }),
// }));
// export type MazeCardTileTable = typeof mazeCardTileTable;
// export type MazeCardTileSelect = typeof mazeCardTileTable.$inferSelect;
// export type MazeCardTileInsert = typeof mazeCardTileTable.$inferInsert;

// export const mazeCardEdgeTable = sqliteTable('maze_card_edge', {
//   id: int().primaryKey(),
//   tile_1_id: int().notNull().references(() => mazeCardTileTable.id),
//   tile_2_id: int().notNull().references(() => mazeCardTileTable.id),
// });
// export const mazeCardEdgeRel = relations(mazeCardEdgeTable, ({ one }) => ({
//   tile_1: one(mazeCardTileTable, {
//     references: [mazeCardTileTable.id],
//     fields: [mazeCardEdgeTable.tile_1_id],
//   }),
//   tile_2: one(mazeCardTileTable, {
//     references: [mazeCardTileTable.id],
//     fields: [mazeCardEdgeTable.tile_2_id],
//   }),
//   tiles: one(mazeCardTileTable, {
//     references: [
//       mazeCardTileTable.id,
//       mazeCardTileTable.id,
//     ],
//     fields: [
//       mazeCardEdgeTable.tile_1_id,
//       mazeCardEdgeTable.tile_2_id,
//     ],
//   }),
// }));
// export type MazeCardEdgeTable = typeof mazeCardEdgeTable;
// export type MazeCardEdgeSelect = typeof mazeCardEdgeTable.$inferSelect;
// export type MazeCardEdgeInsert = typeof mazeCardEdgeTable.$inferInsert;

export const mazeTileTable = sqliteTable('maze_tile', {
  id: int().primaryKey(),
  maze_card_id: int().notNull().references(() => mazeCardTable.id),
  entry: int({ mode: 'boolean' }).notNull().default(false),
  exit: int({ mode: 'boolean' }).notNull().default(false),
  qrs_q: int().notNull(),
  qrs_r: int().notNull(),
  qrs_s: int().notNull(),
  path_nn: int({ mode: 'boolean' }),
  path_ne: int({ mode: 'boolean' }),
  path_se: int({ mode: 'boolean' }),
  path_ss: int({ mode: 'boolean' }),
  path_sw: int({ mode: 'boolean' }),
  path_nw: int({ mode: 'boolean' }),
});
export const mazeTileRel = relations(mazeTileTable, ({ one }) => ({
  maze_card: one(mazeCardTable, {
    references: [mazeCardTable.id],
    fields: [mazeTileTable.maze_card_id],
  }),
}));
export type MazeTileTable = typeof mazeTileTable;
export type MazeTileSelect = typeof mazeTileTable.$inferSelect;
export type MazeTileInsert = typeof mazeTileTable.$inferInsert;

export const mazeChipShapes = ['circle', 'triangle', 'square', 'hexagon'] as const;
export const mazeChipStyles = ['solid', 'outline'] as const;
export const mazeChipTable = sqliteTable('maze_chip', {
  id: int().primaryKey(),
  shape: text({ enum: mazeChipShapes }).notNull(),
  style: text({ enum: mazeChipStyles }).notNull(),
  color_id: int().notNull().references(() => cardColorTable.id),
});
export const mazeChipRel = relations(mazeChipTable, ({ one, many }) => ({
  color: one(cardColorTable, {
    references: [cardColorTable.id],
    fields: [mazeChipTable.color_id],
  }),
  // maze_cards: many(mazeCardTable, { relationName: 'chips' }),
}));
export type MazeChipTable = typeof mazeChipTable;
export type MazeChipSelect = typeof mazeChipTable.$inferSelect;
export type MazeChipInsert = typeof mazeChipTable.$inferInsert;

// packs

/**
 * A pack is a single instance of Labyrinth Life. There is one "canon" pack, which is the default set of cards. The rest are custom packs.
 */
export const packTable = sqliteTable('pack', {
  id: int().primaryKey(),
  name: text().notNull(),
  canon: int({ mode: 'boolean' }).notNull().default(false),
});
export const packRel = relations(packTable, ({ many }) => ({
  pack_cards: many(packCardTable),
}));
export type PackTable = typeof packTable;
export type PackSelect = typeof packTable.$inferSelect;
export type PackInsert = typeof packTable.$inferInsert;

/**
 * A pack card is a single card in a pack. It has a game-side and a maze-side. The maze- and game-side cards are spun.
 */
export const packCardTable = sqliteTable('pack_card', {
  id: int().primaryKey(),
  pack_id: int().notNull().references(() => packTable.id),
  role_id: int().notNull().references(() => roleTable.id),
  game_card_id: int().notNull().references(() => gameCardTable.id),
  maze_card_id: int().notNull().references(() => mazeCardTable.id),
  game_spin_id: int().notNull().references(() => cardSpinTable.id),
  maze_spin_id: int().notNull().references(() => cardSpinTable.id),
});
export const packCardRel = relations(packCardTable, ({ one }) => ({
  pack: one(packTable, {
    references: [packTable.id],
    fields: [packCardTable.pack_id],
  }),
  roleTable: one(roleTable, {
    references: [roleTable.id],
    fields: [packCardTable.role_id],
  }),
  game_card: one(gameCardTable, {
    references: [gameCardTable.id],
    fields: [packCardTable.game_card_id],
  }),
  game_spin: one(cardSpinTable, {
    references: [cardSpinTable.id],
    fields: [packCardTable.game_spin_id],
  }),
  maze_card: one(mazeCardTable, {
    references: [mazeCardTable.id],
    fields: [packCardTable.maze_card_id],
  }),
  maze_spin: one(cardSpinTable, {
    references: [cardSpinTable.id],
    fields: [packCardTable.maze_spin_id],
  }),
}));
export type PackCardTable = typeof packCardTable;
export type PackCardSelect = typeof packCardTable.$inferSelect;
export type PackCardInsert = typeof packCardTable.$inferInsert;
