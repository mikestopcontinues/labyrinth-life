// import
import { defineConfig } from 'drizzle-kit';

// export

export default defineConfig({
  dialect: 'sqlite',
  schema: './src/db/schema.ts',
  out: './drizzle',

  dbCredentials: {
    url: process.env.DB_URL!,
  },

  migrations: {
    table: 'migrations',
  },

  introspect: {
    casing: 'camel',
  },
});
