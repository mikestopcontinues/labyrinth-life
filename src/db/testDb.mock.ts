// import

import { createRequire } from 'node:module';
import { createDbClient, type DbClient } from './client';
import * as schema from './schema';

// types

type DrizzleKitApi = {
  pushSQLiteSchema: (
    imports: Record<string, unknown>,
    drizzleInstance: DbClient,
  ) => Promise<{ statementsToExecute: string[] }>;
};

// vars

const require = createRequire(import.meta.url);
const { pushSQLiteSchema } = require('drizzle-kit/api') as DrizzleKitApi;
let cachedDdl: string[] | undefined;

// fns

export const createTestDb = async (): Promise<DbClient> => {
  const db = createDbClient(':memory:');

  if (!cachedDdl) {
    const pushed = await pushSQLiteSchema(schema, db);
    cachedDdl = pushed.statementsToExecute;
  }

  await db.$client.batch(cachedDdl, 'write');

  return db;
};
