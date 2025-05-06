#!/usr/bin/env -S npx tsx

import { db } from 'db';
import { seed } from './seed/seed';

await seed(db);
