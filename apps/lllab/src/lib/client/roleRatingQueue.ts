import type { HumanPpiCalibrationSummary, HumanRoleRatingEntry } from '~/lib/domain/humanRoleRater';

export interface RoleRatingWriteInput {
  readonly raterName: string;
  readonly roleKey: string;
  readonly cardId: string;
  readonly flatName: string;
  readonly rating1To5: number;
  readonly responseMs: number;
}

export interface RoleRatingWriteCallbacks {
  readonly persist: (input: RoleRatingWriteInput) => Promise<{
    readonly entry: HumanRoleRatingEntry;
    readonly summary?: HumanPpiCalibrationSummary;
  }>;
  readonly onOptimistic: (compoundKey: string, entry: HumanRoleRatingEntry) => void;
  readonly onCommitted: (
    compoundKey: string,
    entry: HumanRoleRatingEntry,
    isLatest: boolean,
    summary?: HumanPpiCalibrationSummary,
  ) => void;
  readonly onRollback: (
    compoundKey: string,
    roleKey: string,
    restoredEntry: HumanRoleRatingEntry | undefined,
    restoredSessionRating: number | undefined,
    errorMessage: string,
    isCurrentSession: boolean,
  ) => void;
  readonly onPendingDelta: (delta: 1 | -1) => void;
}

export interface RoleRatingWriteQueue {
  readonly resetSession: () => void;
  readonly enqueue: (entry: HumanRoleRatingEntry, persistToDisk: boolean) => Promise<void>;
}

/**
 * Serializes human role rating mutations per `(raterSlug, roleKey)` so rapid edits
 * (`3 -> Backspace -> 5`) strictly reach disk in order, tracks per-key monotonic sequences,
 * and rolls back optimistic + session state cleanly when the latest write for a key fails.
 */
export function createRoleRatingWriteQueue(
  callbacks: RoleRatingWriteCallbacks,
): RoleRatingWriteQueue {
  const keySeq = new Map<string, number>();
  const keyChains = new Map<string, Promise<void>>();
  const confirmedEntries = new Map<string, HumanRoleRatingEntry>();
  const confirmedSessionRatings = new Map<string, number>();
  let sessionEpoch = 0;

  function resetSession(): void {
    sessionEpoch += 1;
    confirmedSessionRatings.clear();
  }

  function enqueue(entry: HumanRoleRatingEntry, persistToDisk: boolean): Promise<void> {
    const compoundKey = `${entry.raterSlug}::${entry.roleKey}`;
    const seq = (keySeq.get(compoundKey) ?? 0) + 1;
    keySeq.set(compoundKey, seq);
    const writeSessionEpoch = sessionEpoch;

    callbacks.onOptimistic(compoundKey, entry);

    if (!persistToDisk) {
      return Promise.resolve();
    }

    callbacks.onPendingDelta(1);
    const prior = keyChains.get(compoundKey) ?? Promise.resolve();

    const run = async (): Promise<void> => {
      try {
        const res = await callbacks.persist({
          raterName: entry.raterName,
          roleKey: entry.roleKey,
          cardId: entry.cardId,
          flatName: entry.flatName,
          rating1To5: entry.rating1To5,
          responseMs: entry.responseMs ?? 0,
        });
        confirmedEntries.set(compoundKey, res.entry);
        if (writeSessionEpoch === sessionEpoch) {
          confirmedSessionRatings.set(compoundKey, res.entry.rating1To5);
        }
        const isLatest = keySeq.get(compoundKey) === seq;
        callbacks.onCommitted(compoundKey, res.entry, isLatest, res.summary);
      } catch (err: unknown) {
        const isLatest = keySeq.get(compoundKey) === seq;
        if (isLatest) {
          const message =
            err instanceof Error && err.message.trim().length > 0
              ? err.message
              : 'Failed to save rating to disk.';
          const restoredEntry = confirmedEntries.get(compoundKey);
          const isCurrentSession = writeSessionEpoch === sessionEpoch;
          const restoredSessionRating = isCurrentSession
            ? confirmedSessionRatings.get(compoundKey)
            : undefined;
          callbacks.onRollback(
            compoundKey,
            entry.roleKey,
            restoredEntry,
            restoredSessionRating,
            message,
            isCurrentSession,
          );
        }
      } finally {
        callbacks.onPendingDelta(-1);
      }
    };

    const nextChain = prior.then(run, run);
    keyChains.set(compoundKey, nextChain);
    void nextChain.finally(() => {
      if (keyChains.get(compoundKey) === nextChain) {
        keyChains.delete(compoundKey);
      }
    });
    return nextChain;
  }

  return { resetSession, enqueue };
}
