// import

import { relations } from 'drizzle-orm';
import { int, sqliteTable, text } from 'drizzle-orm/sqlite-core';
import { mapToObj } from '../utils/rambo';

// fns

// shared

export const cardSpin = sqliteTable('card_spin', {
  id: int().primaryKey(),
  name: text({
    enum: ['nn', 'ne', 'se', 'ss', 'sw', 'nw'],
  }).notNull().unique(),
  spin: int().notNull().unique().$type<0 | 1 | 2 | 3 | 4 | 5 | 6>(),
});
export const cardSpinRel = relations(cardSpin, ({ many }) => ({
  // game_cards: many(packCard, { relationName: 'game_spin' }),
  // maze_cards: many(packCard, { relationName: 'maze_spin' }),
}));

export const cardColor = sqliteTable('card_color', {
  id: int().primaryKey(),
  name: text().notNull(),
  oklch_l: int().notNull(),
  oklch_c: int().notNull(),
  oklch_h: int().notNull(),
});
export const cardColorRel = relations(cardColor, ({ many }) => ({
  maze_chips: many(mazeChip),
  role_powers: many(rolePower),
}));
export type CardColor = typeof cardColor.$inferSelect;
export type CardColorIns = typeof cardColor.$inferInsert;

// game roles

export const role = sqliteTable('role', {
  id: int().primaryKey(),
  name: text().notNull(),
  canon: int({ mode: 'boolean' }).notNull().default(false),
  power_1_id: int().notNull().references(() => rolePower.id),
  power_2_id: int().notNull().references(() => rolePower.id),
});
export const roleRel = relations(role, ({ one, many }) => ({
  power_1: one(rolePower, {
    references: [rolePower.id],
    fields: [role.power_1_id],
  }),
  power_2: one(rolePower, {
    references: [rolePower.id],
    fields: [role.power_2_id],
  }),
  powers: one(rolePower, {
    references: [
      rolePower.id,
      rolePower.id,
    ],
    fields: [
      role.power_1_id,
      role.power_2_id,
    ],
  }),
  pack_cards: many(packCard),
}));

export const rolePower = sqliteTable('role_power', {
  id: int().primaryKey(),
  name: text().notNull(),
  blurb: text().notNull(),
  color_id: int().notNull().references(() => cardColor.id),
});
export const rolePowerRel = relations(rolePower, ({ one, many }) => ({
  color: one(cardColor, {
    references: [cardColor.id],
    fields: [rolePower.color_id],
  }),
  // roles: many(role, { relationName: 'powers' }),
}));
export type RolePower = typeof rolePower.$inferSelect;
export type RolePowerIns = typeof rolePower.$inferInsert;

// game maps

export const gameTile = sqliteTable('game_tile', {
  id: int().primaryKey(),
  name: text({
    enum: ['wall', 'loop', 'east', 'west', 'fork'],
  }).notNull().unique(),
  path_nn: int({ mode: 'boolean' }).notNull(),
  path_se: int({ mode: 'boolean' }).notNull(),
  path_sw: int({ mode: 'boolean' }).notNull(),
});
export const gameTileRel = relations(gameTile, ({ many }) => ({
  // game_cards: many(gameCard, { relationName: 'tiles' }),
}));
export type GameTile = typeof gameTile.$inferSelect;
export type GameTileIns = typeof gameTile.$inferInsert;

const gameTileEdges = ['tile_nn', 'tile_ne', 'tile_se', 'tile_ss', 'tile_sw', 'tile_nw'] as const;
export const gameCard = sqliteTable('game_card', {
  id: int().primaryKey(),
  // name: text().generatedAlwaysAs(() => sql``, { mode: 'stored' }),
  allowed: int({ mode: 'boolean' }).notNull(),
  tile_nn_id: int().notNull().references(() => gameTile.id),
  tile_ne_id: int().notNull().references(() => gameTile.id),
  tile_se_id: int().notNull().references(() => gameTile.id),
  tile_ss_id: int().notNull().references(() => gameTile.id),
  tile_sw_id: int().notNull().references(() => gameTile.id),
  tile_nw_id: int().notNull().references(() => gameTile.id),
});
export const gameCardRel = relations(gameCard, ({ one, many }) => ({
  ...mapToObj(gameTileEdges, item => one(gameTile, {
    references: [gameTile.id],
    fields: [gameCard[`${item}_id`]],
  })),
  tiles: one(gameTile, {
    references: [
      gameTile.id,
      gameTile.id,
      gameTile.id,
      gameTile.id,
      gameTile.id,
      gameTile.id,
    ],
    fields: [
      gameCard.tile_nn_id,
      gameCard.tile_ne_id,
      gameCard.tile_se_id,
      gameCard.tile_ss_id,
      gameCard.tile_sw_id,
      gameCard.tile_nw_id,
    ],
  }),
  pack_cards: many(packCard),
}));
export type GameCard = typeof gameCard.$inferSelect;
export type GameCardIns = typeof gameCard.$inferInsert;

// puzzle layouts

export const layout = sqliteTable('layout', {
  id: int().primaryKey(),
  name: text().notNull(),
  canon: int({ mode: 'boolean' }).notNull().default(false),
});
export const layoutRel = relations(layout, ({ many }) => ({
  layout_cards: many(layoutCard),
  mazes: many(maze),
}));

export const layoutEdges = ['card_nn', 'card_ne', 'card_se', 'card_ss', 'card_sw', 'card_nw'] as const;
export const layoutCard = sqliteTable('layout_card', {
  id: int().primaryKey(),
  layout_id: int().notNull().references(() => layout.id),
  entry: int({ mode: 'boolean' }).notNull().default(false),
  exit: int({ mode: 'boolean' }).notNull().default(false),
  card_nn_id: int(),
  card_ne_id: int(),
  card_se_id: int(),
  card_ss_id: int(),
  card_sw_id: int(),
  card_nw_id: int(),
});
export const layoutCardRel = relations(layoutCard, ({ one, many }) => ({
  layout: one(layout, {
    references: [layout.id],
    fields: [layoutCard.layout_id],
  }),
  layout_tiles: many(layoutTile),
  ...mapToObj(layoutEdges, item => one(layoutCard, {
    references: [layoutCard.id],
    fields: [layoutCard[`${item}_id`]],
  })),
  cards: one(layoutCard, {
    references: [
      layoutCard.id,
      layoutCard.id,
      layoutCard.id,
      layoutCard.id,
      layoutCard.id,
      layoutCard.id,
    ],
    fields: [
      layoutCard.card_nn_id,
      layoutCard.card_ne_id,
      layoutCard.card_se_id,
      layoutCard.card_ss_id,
      layoutCard.card_sw_id,
      layoutCard.card_nw_id,
    ],
  }),
  maze_cards: many(mazeCard),
}));

const layoutTileEdges = ['tile_nn', 'tile_ne', 'tile_se', 'tile_ss', 'tile_sw', 'tile_nw'] as const;
export const layoutTile = sqliteTable('layout_tile', {
  id: int().primaryKey(),
  card_id: int().notNull().references(() => layoutCard.id),
  entry: int({ mode: 'boolean' }).notNull().default(false),
  exit: int({ mode: 'boolean' }).notNull().default(false),
  tile_nn_id: int(),
  tile_ne_id: int(),
  tile_se_id: int(),
  tile_ss_id: int(),
  tile_sw_id: int(),
  tile_nw_id: int(),
});
export const layoutTileRel = relations(layoutTile, ({ one, many }) => ({
  card: one(layoutCard, {
    references: [layoutCard.id],
    fields: [layoutTile.card_id],
  }),
  ...mapToObj(layoutTileEdges, item => one(layoutTile, {
    references: [layoutTile.id],
    fields: [layoutTile[`${item}_id`]],
  })),
  tiles: one(layoutTile, {
    references: [
      layoutTile.id,
      layoutTile.id,
      layoutTile.id,
      layoutTile.id,
      layoutTile.id,
      layoutTile.id,
    ],
    fields: [
      layoutTile.tile_nn_id,
      layoutTile.tile_ne_id,
      layoutTile.tile_se_id,
      layoutTile.tile_ss_id,
      layoutTile.tile_sw_id,
      layoutTile.tile_nw_id,
    ],
  }),
  maze_tiles: many(mazeTile),
}));

// instance

export const maze = sqliteTable('maze', {
  id: int().primaryKey(),
  layout_id: int().notNull().references(() => layout.id),
  canon: int({ mode: 'boolean' }).notNull().default(false),
});
export const mazeRel = relations(maze, ({ one, many }) => ({
  layout: one(layout, {
    references: [layout.id],
    fields: [maze.layout_id],
  }),
  maze_cards: many(mazeCard),
}));

const chipEdges = ['chip_nw_nn', 'chip_nn_ne', 'chip_ne_se', 'chip_se_ss', 'chip_ss_sw', 'chip_sw_nw'] as const;
export const mazeCard = sqliteTable('maze_card', {
  id: int().primaryKey(),
  maze_id: int().notNull().references(() => maze.id),
  layout_card_id: int().notNull().references(() => layoutCard.id),
  chip_nw_nn_id: int().notNull().references(() => mazeChip.id),
  chip_nn_ne_id: int().notNull().references(() => mazeChip.id),
  chip_ne_se_id: int().notNull().references(() => mazeChip.id),
  chip_se_ss_id: int().notNull().references(() => mazeChip.id),
  chip_ss_sw_id: int().notNull().references(() => mazeChip.id),
  chip_sw_nw_id: int().notNull().references(() => mazeChip.id),
});
export const mazeCardRel = relations(mazeCard, ({ one, many }) => ({
  maze: one(maze, {
    references: [maze.id],
    fields: [mazeCard.maze_id],
  }),
  layout_card: one(layoutCard, {
    references: [layoutCard.id],
    fields: [mazeCard.layout_card_id],
  }),
  ...mapToObj(chipEdges, item => one(mazeChip, {
    references: [mazeChip.id],
    fields: [mazeCard[`${item}_id`]],
  })),
  chips: one(mazeChip, {
    references: [
      mazeChip.id,
      mazeChip.id,
      mazeChip.id,
      mazeChip.id,
      mazeChip.id,
      mazeChip.id,
    ],
    fields: [
      mazeCard.chip_nw_nn_id,
      mazeCard.chip_nn_ne_id,
      mazeCard.chip_ne_se_id,
      mazeCard.chip_se_ss_id,
      mazeCard.chip_ss_sw_id,
      mazeCard.chip_sw_nw_id,
    ],
    relationName: 'maze_cards',
  }),
  maze_tiles: many(mazeTile),
  pack_cards: many(packCard),
}));

export const mazeChipShapes = ['circle', 'triangle', 'square', 'hexagon'] as const;
export const mazeChipStyles = ['solid', 'outline'] as const;
export const mazeChip = sqliteTable('maze_chip', {
  id: int().primaryKey(),
  shape: text({ enum: mazeChipShapes }).notNull(),
  style: text({ enum: mazeChipStyles }).notNull(),
  color_id: int().notNull().references(() => cardColor.id),
});
export const mazeChipRel = relations(mazeChip, ({ one, many }) => ({
  color: one(cardColor, {
    references: [cardColor.id],
    fields: [mazeChip.color_id],
  }),
  // maze_cards: many(mazeCard, { relationName: 'chips' }),
}));
export type MazeChip = typeof mazeChip.$inferSelect;
export type MazeChipIns = typeof mazeChip.$inferInsert;

const mazeTileEdges = ['tile_nn', 'tile_ne', 'tile_se', 'tile_ss', 'tile_sw', 'tile_nw'] as const;
export const mazeTile = sqliteTable('maze_tile', {
  id: int().primaryKey(),
  maze_card_id: int().notNull().references(() => mazeCard.id),
  layout_tile_id: int().notNull().references(() => layoutTile.id),
  entry: int({ mode: 'boolean' }).notNull().default(false),
  exit: int({ mode: 'boolean' }).notNull().default(false),
  tile_nn_id: int(),
  tile_ne_id: int(),
  tile_se_id: int(),
  tile_ss_id: int(),
  tile_sw_id: int(),
  tile_nw_id: int(),
});
export const mazeTileRel = relations(mazeTile, ({ one }) => ({
  maze_card: one(mazeCard, {
    references: [mazeCard.id],
    fields: [mazeTile.maze_card_id],
  }),
  layout_tile: one(layoutTile, {
    references: [layoutTile.id],
    fields: [mazeTile.layout_tile_id],
  }),
  ...mapToObj(mazeTileEdges, item => one(mazeTile, {
    references: [mazeTile.id],
    fields: [mazeTile[`${item}_id`]],
  })),
  tiles: one(mazeTile, {
    references: [
      mazeTile.id,
      mazeTile.id,
      mazeTile.id,
      mazeTile.id,
      mazeTile.id,
      mazeTile.id,
    ],
    fields: [
      mazeTile.tile_nn_id,
      mazeTile.tile_ne_id,
      mazeTile.tile_se_id,
      mazeTile.tile_ss_id,
      mazeTile.tile_sw_id,
      mazeTile.tile_nw_id,
    ],
  }),
}));

// packs

export const pack = sqliteTable('pack', {
  id: int().primaryKey(),
  name: text().notNull(),
  canon: int({ mode: 'boolean' }).notNull().default(false),
});
export const packRel = relations(pack, ({ many }) => ({
  pack_cards: many(packCard),
}));

export const packCard = sqliteTable('pack_card', {
  id: int().primaryKey(),
  canon: int({ mode: 'boolean' }).notNull().default(false),
  pack_id: int().notNull().references(() => pack.id),
  role_id: int().notNull().references(() => role.id),
  game_card_id: int().notNull().references(() => gameCard.id),
  maze_card_id: int().notNull().references(() => mazeCard.id),
  game_spin_id: int().notNull().references(() => cardSpin.id),
  maze_spin_id: int().notNull().references(() => cardSpin.id),
});
export const packCardRel = relations(packCard, ({ one }) => ({
  pack: one(pack, {
    references: [pack.id],
    fields: [packCard.pack_id],
  }),
  role: one(role, {
    references: [role.id],
    fields: [packCard.role_id],
  }),
  game_card: one(gameCard, {
    references: [gameCard.id],
    fields: [packCard.game_card_id],
  }),
  game_spin: one(cardSpin, {
    references: [cardSpin.id],
    fields: [packCard.game_spin_id],
  }),
  maze_card: one(mazeCard, {
    references: [mazeCard.id],
    fields: [packCard.maze_card_id],
  }),
  maze_spin: one(cardSpin, {
    references: [cardSpin.id],
    fields: [packCard.maze_spin_id],
  }),
}));
