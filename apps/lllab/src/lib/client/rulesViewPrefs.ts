import * as v from 'valibot';
import { readStorage, writeStorage } from './persisted';

export const BoardFilterSchema = v.picklist(['all', 'open', 'pm18', 'pm9']);
export type BoardFilterValue = v.InferOutput<typeof BoardFilterSchema>;

const SHARED_PREFS_KEY = 'lllab-rules-view-prefs-v1';

const RulesViewPrefsSchema = v.object({
  boardFilter: v.optional(BoardFilterSchema),
});

export interface RulesViewPrefs {
  readonly boardFilter: BoardFilterValue;
}

export const DEFAULT_RULES_VIEW_PREFS: RulesViewPrefs = {
  boardFilter: 'all',
};

export function readRulesViewPrefs(): RulesViewPrefs {
  const saved = readStorage(SHARED_PREFS_KEY, v.nullable(RulesViewPrefsSchema), null);
  return {
    boardFilter: saved?.boardFilter ?? DEFAULT_RULES_VIEW_PREFS.boardFilter,
  };
}

export function writeRulesViewPrefs(prefs: RulesViewPrefs): void {
  writeStorage(SHARED_PREFS_KEY, prefs);
}
