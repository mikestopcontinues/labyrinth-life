import { mkdtemp, readFile, rm } from 'node:fs/promises';
import os from 'node:os';
import path from 'node:path';
import { afterEach, describe, expect, it } from 'vitest';
import {
  deleteHumanRoleRating,
  HUMAN_ROLE_RATINGS_BAK_FILENAME,
  HUMAN_ROLE_RATINGS_FILENAME,
  loadHumanRoleRatingsStore,
  saveHumanRoleRating,
} from './humanRoleRaterStore';

const tmpDirs: string[] = [];

afterEach(async () => {
  await Promise.all(tmpDirs.splice(0).map((d) => rm(d, { recursive: true, force: true })));
});

describe('humanRoleRaterStore', () => {
  it('serializes rapid concurrent writes without losing ratings and writes rolling .bak.json', async () => {
    const dir = await mkdtemp(path.join(os.tmpdir(), 'lllab-role-rater-'));
    tmpDirs.push(dir);

    await Promise.all([
      saveHumanRoleRating(
        {
          raterName: 'Mike',
          roleKey: 'base-001::first',
          cardId: 'base-001',
          flatName: 'first',
          rating1To5: 5,
          responseMs: 650,
        },
        dir,
      ),
      saveHumanRoleRating(
        {
          raterName: 'Mike',
          roleKey: 'base-002::second',
          cardId: 'base-002',
          flatName: 'second',
          rating1To5: 3,
          responseMs: 900,
        },
        dir,
      ),
      saveHumanRoleRating(
        {
          raterName: 'Alvaro',
          roleKey: 'base-001::first',
          cardId: 'base-001',
          flatName: 'first',
          rating1To5: 4,
          responseMs: 1100,
        },
        dir,
      ),
    ]);

    const store = await loadHumanRoleRatingsStore(dir);
    expect(store.ratings).toHaveLength(3);

    const bakRaw = await readFile(
      path.join(dir, 'audience', HUMAN_ROLE_RATINGS_BAK_FILENAME),
      'utf8',
    );
    const bakJson = JSON.parse(bakRaw) as { ratings: unknown[] };
    expect(bakJson.ratings.length).toBe(2);

    const afterDelete = await deleteHumanRoleRating(
      { raterName: 'Mike', roleKey: 'base-002::second' },
      dir,
    );
    expect(afterDelete.store.ratings).toHaveLength(2);

    const liveRaw = await readFile(path.join(dir, 'audience', HUMAN_ROLE_RATINGS_FILENAME), 'utf8');
    expect(JSON.parse(liveRaw).ratings).toHaveLength(2);
  });
});
