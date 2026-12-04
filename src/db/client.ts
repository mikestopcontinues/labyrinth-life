// import

import assert from 'node:assert';
import { drizzle } from 'drizzle-orm/libsql';
import { createClient, type Client } from '@libsql/client';
import * as schema from './schema';

// types

type Schema = typeof schema;
export type DbClient = ReturnType<typeof drizzle<Schema, Client>> & {
  tables: Tables;
};

type Tables = {
  [K in keyof Schema as K extends `${infer Name}Table` ? Name : never]: Schema[K];
};

// fns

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

  engineDeck: schema.engineDeckTable,
};

export const createDbClient = (url: string): DbClient => {
  assert(url, 'DB_URL is required');

  const client = drizzle({
    schema,
    client: createClient({ url }),
  });

  return Object.assign(client, { tables: table });
};

// config

let defaultDb: DbClient | undefined;

export const getDb = (): DbClient => {
  defaultDb ??= createDbClient(process.env.DB_URL!);
  return defaultDb;
};

export const db: DbClient = new Proxy<DbClient>(
  // Empty proxy target; all property reads delegate lazily to `getDb()`.
  Object.create(null),
  {
    get(_target, prop, receiver) {
      const target = getDb();
      const value: unknown = Reflect.get(target, prop, receiver);
      return typeof value === 'function' ? (value.bind(target) as unknown) : value;
    },
  },
);
