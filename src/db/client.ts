// import

import { drizzle } from 'drizzle-orm/libsql';
import { createClient } from '@libsql/client';

// config

export const db = drizzle({
  client: createClient({
    url: process.env.DB_URL!,
  }),
});
