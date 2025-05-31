#!/usr/bin/env -S npx tsx

import { db } from 'db';
import { ship } from './ship/ship';

await ship(db);
