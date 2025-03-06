// import

import { drizzle } from 'drizzle-orm/libsql';
import { createClient, type Client } from '@libsql/client';
import * as schema from './schema';

// types

type Schema = typeof schema;
export type DbClient = ReturnType<typeof drizzle<Schema, Client>>;

// config

export const db = drizzle<Schema, Client>({
  client: createClient({
    url: process.env.DB_URL!,
  }),
});
