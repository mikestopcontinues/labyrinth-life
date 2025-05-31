// import

import { drizzle } from 'drizzle-orm/libsql';
import { createClient, type Client } from '@libsql/client';
import * as schema from './schema';
import assert from 'assert';

// types

type Schema = typeof schema;
export type DbClient = ReturnType<typeof drizzle<Schema, Client>> & {
  tables: Tables;
};

type Tables = {
  [
  K in keyof Schema as K extends string ?
    K extends `${infer K}Table` ? K : never :
    never
  ]: Schema[K]
};

// vars

const dbUrl = process.env.DB_URL!;
assert(dbUrl, 'DB_URL is required');

// config

export const db = drizzle<Schema, Client>({
  schema,
  client: createClient({ url: dbUrl }),
}) as DbClient;

export const table: Tables = {
  pack: schema.packTable,
  packCard: schema.packCardTable,

  gameCard: schema.gameCardTable,
  gamePower: schema.gamePowerTable,
  gameRole: schema.gameRoleTable,
  gameTile: schema.gameTileTable,

  layout: schema.layoutTable,
  layoutCard: schema.layoutCardTable,
  layoutTile: schema.layoutTileTable,

  maze: schema.mazeTable,
  mazeCard: schema.mazeCardTable,
  mazeChip: schema.mazeChipTable,
  mazePath: schema.mazePathTable,
  mazeTile: schema.mazeTileTable,

  cardColor: schema.cardColorTable,
  cardSpin: schema.cardSpinTable,
};
db.tables = table;
