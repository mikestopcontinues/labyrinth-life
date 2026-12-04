#!/usr/bin/env -S npx tsx

import { db } from 'db';
import { pack } from './pack/pack';

const args = process.argv.slice(2);
const seedIdx = args.indexOf('--seed');
const seed = seedIdx >= 0 && args[seedIdx + 1] ? args[seedIdx + 1]! : 'canon-1';
const nameIdx = args.indexOf('--name');
const name = nameIdx >= 0 && args[nameIdx + 1] ? args[nameIdx + 1]! : 'Canonical Pack';

await pack(db, name, seed === 'canon-1', undefined, seed);
