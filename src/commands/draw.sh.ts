#!/usr/bin/env -S npx tsx

import { db } from 'db';
import { draw } from './draw/draw';

await draw(db, 1);
