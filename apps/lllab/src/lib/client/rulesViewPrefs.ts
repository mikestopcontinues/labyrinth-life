import * as v from 'valibot';
import { readStorage, writeStorage } from './persisted';

export const BoardFilterSchema = v.picklist(['all', 'open', 'pm18', 'pm9', 'pm0']);
export type BoardFilterValue = v.InferOutput<typeof BoardFilterSchema>;

export const AudienceLensSchema = v.picklist(['cqrBgg', 'probBgg750']);
export type AudienceLensPref = v.InferOutput<typeof AudienceLensSchema>;

const SHARED_PREFS_KEY = 'lllab-rules-view-prefs-v1';

const RulesViewPrefsSchema = v.object({
  boardFilter: v.optional(BoardFilterSchema),
  audienceLens: v.optional(AudienceLensSchema),
});

export interface RulesViewPrefs {
  readonly boardFilter: BoardFilterValue;
  readonly audienceLens: AudienceLensPref;
}

export const DEFAULT_RULES_VIEW_PREFS: RulesViewPrefs = {
  boardFilter: 'all',
  audienceLens: 'cqrBgg',
};

export function readRulesViewPrefs(): RulesViewPrefs {
  const saved = readStorage(SHARED_PREFS_KEY, v.nullable(RulesViewPrefsSchema), null);
  return {
    boardFilter: saved?.boardFilter ?? DEFAULT_RULES_VIEW_PREFS.boardFilter,
    audienceLens: saved?.audienceLens ?? DEFAULT_RULES_VIEW_PREFS.audienceLens,
  };
}

export function writeRulesViewPrefs(prefs: RulesViewPrefs): void {
  writeStorage(SHARED_PREFS_KEY, prefs);
}
