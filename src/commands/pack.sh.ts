#!/usr/bin/env -S npx tsx

import { db } from 'db';
import { pack } from './pack/pack';

await pack(db, 'Canonical Pack', true);
