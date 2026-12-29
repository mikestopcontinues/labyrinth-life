import { describe, expect, it } from 'vitest';
import type { HumanRoleRatingEntry } from '~/lib/domain/humanRoleRater';
import { createRoleRatingWriteQueue, type RoleRatingWriteInput } from './roleRatingQueue';

function makeEntry(roleKey: string, rating1To5: number, ratedAt: string): HumanRoleRatingEntry {
  return {
    raterName: 'Mike',
    raterSlug: 'mike',
    roleKey,
    cardId: 'base-001',
    flatName: 'crossword constructor',
    rating1To5,
    responseMs: 800,
    ratedAt,
  };
}

describe('createRoleRatingWriteQueue', () => {
  it('serializes writes per (raterSlug, roleKey) so rapid 3 -> 5 updates arrive on disk in strict order', async () => {
    const dispatched: number[] = [];
    const resolvers: Array<() => void> = [];
    const optimistic: Record<string, HumanRoleRatingEntry> = {};
    const sessionRated: Record<string, number> = {};
    let pending = 0;

    const queue = createRoleRatingWriteQueue({
      persist: (input: RoleRatingWriteInput) => {
        dispatched.push(input.rating1To5);
        return new Promise((resolve) => {
          resolvers.push(() =>
            resolve({
              entry: makeEntry(
                input.roleKey,
                input.rating1To5,
                `2026-12-28T00:00:0${input.rating1To5}Z`,
              ),
            }),
          );
        });
      },
      onOptimistic: (ck, entry) => {
        optimistic[ck] = entry;
        sessionRated[entry.roleKey] = entry.rating1To5;
      },
      onCommitted: (ck, entry, isLatest) => {
        if (isLatest) optimistic[ck] = entry;
      },
      onRollback: () => {
        throw new Error('unexpected rollback');
      },
      onPendingDelta: (d) => {
        pending += d;
      },
    });

    const p1 = queue.enqueue(makeEntry('base-001::a', 3, '2026-12-28T00:00:01Z'), true);
    const p2 = queue.enqueue(makeEntry('base-001::a', 5, '2026-12-28T00:00:02Z'), true);

    await Promise.resolve();
    // Second write MUST wait until first write settles!
    expect(dispatched).toEqual([3]);
    expect(pending).toBe(2);
    expect(optimistic['mike::base-001::a']?.rating1To5).toBe(5);

    // First write completes -> does NOT clobber UI's optimistic 5, and now dispatches 5
    resolvers[0]!();
    await p1;
    expect(optimistic['mike::base-001::a']?.rating1To5).toBe(5);
    expect(dispatched).toEqual([3, 5]);
    expect(pending).toBe(1);

    resolvers[1]!();
    await p2;
    expect(pending).toBe(0);
    expect(optimistic['mike::base-001::a']?.rating1To5).toBe(5);
    expect(optimistic['mike::base-001::a']?.ratedAt).toBe('2026-12-28T00:00:05Z');
    expect(sessionRated['base-001::a']).toBe(5);
  });

  it('rolls back optimistic and session state cleanly on failure, restoring last confirmed value when present', async () => {
    const optimistic: Record<string, HumanRoleRatingEntry> = {};
    const sessionRated: Record<string, number> = {};
    let lastError: string | null = null;
    const outcomes: Array<'ok' | 'fail'> = ['fail', 'ok', 'fail', 'fail', 'ok'];
    let callIdx = 0;

    const queue = createRoleRatingWriteQueue({
      persist: (input) => {
        const mode = outcomes[callIdx++] ?? 'ok';
        if (mode === 'fail') {
          return Promise.reject(new Error(`disk failed for ${input.rating1To5}`));
        }
        return Promise.resolve({
          entry: makeEntry(input.roleKey, input.rating1To5, '2026-12-28T00:01:00Z'),
        });
      },
      onOptimistic: (ck, entry) => {
        optimistic[ck] = entry;
        sessionRated[entry.roleKey] = entry.rating1To5;
        lastError = null;
      },
      onCommitted: (ck, entry, isLatest) => {
        if (isLatest) optimistic[ck] = entry;
      },
      onRollback: (ck, roleKey, restoredEntry, restoredSessionRating, msg) => {
        lastError = msg;
        if (restoredEntry) optimistic[ck] = restoredEntry;
        else delete optimistic[ck];
        if (restoredSessionRating !== undefined) sessionRated[roleKey] = restoredSessionRating;
        else delete sessionRated[roleKey];
      },
      onPendingDelta: () => {},
    });

    // 1. Initial write fails -> deletes optimistic + sessionRated entries completely
    await queue.enqueue(makeEntry('base-001::a', 4, '2026-12-28T00:00:01Z'), true);
    expect(optimistic['mike::base-001::a']).toBeUndefined();
    expect(sessionRated['base-001::a']).toBeUndefined();
    expect(lastError).toBe('disk failed for 4');

    // 2. Write 3 succeeds, then write 5 fails -> rolls back cleanly to confirmed 3!
    await queue.enqueue(makeEntry('base-001::a', 3, '2026-12-28T00:00:02Z'), true);
    expect(optimistic['mike::base-001::a']?.rating1To5).toBe(3);
    expect(sessionRated['base-001::a']).toBe(3);

    await queue.enqueue(makeEntry('base-001::a', 5, '2026-12-28T00:00:03Z'), true);
    expect(optimistic['mike::base-001::a']?.rating1To5).toBe(3);
    expect(sessionRated['base-001::a']).toBe(3);
    expect(lastError).toBe('disk failed for 5');

    // 3. Stale first write fails while newer write succeeds -> stale failure is ignored!
    const pFail = queue.enqueue(makeEntry('base-002::b', 2, '2026-12-28T00:00:04Z'), true);
    const pOk = queue.enqueue(makeEntry('base-002::b', 5, '2026-12-28T00:00:05Z'), true);
    await Promise.all([pFail, pOk]);
    expect(optimistic['mike::base-002::b']?.rating1To5).toBe(5);
    expect(sessionRated['base-002::b']).toBe(5);
    expect(lastError).toBeNull();

    // 4. Non-persisted mode (e.g. webdriver) skips disk write, and resetSession clears session history
    queue.resetSession();
    await queue.enqueue(makeEntry('base-003::c', 4, '2026-12-28T00:00:06Z'), false);
    expect(optimistic['mike::base-003::c']?.rating1To5).toBe(4);
    expect(callIdx).toBe(5);
  });
});
