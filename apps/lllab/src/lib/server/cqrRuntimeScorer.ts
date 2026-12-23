import 'server-only';
import { existsSync, readFileSync, statSync } from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import {
  evaluateCqrRuleset,
  parseAndValidateCqrModelV3,
  type SerializedBggCqrModelV3,
} from '@labyrinth-life/audience';
import type { JointRecord } from '~/lib/domain/schemas';
import { getAudienceDataDir, getDataDir, safeResolve } from './dataRoot';

export const BGG_CQR_RUNTIME_FILENAME = 'bgg-cqr-runtime-model.json';

export type SerializedBggCqrRuntimeModel = SerializedBggCqrModelV3;

export interface CqrRecordEvaluation {
  readonly cqrBgg: number;
  readonly cqrCatalogBgg: number;
  readonly cqrExecDelta: number;
  readonly cqr80: [number, number];
  readonly cqr90: [number, number];
  readonly probBgg750: number;
  readonly probBgg785: number;
  readonly bggNorm100: number;
}

const round2 = (val: number): number => Math.round(val * 100) / 100;

const serverDir = path.dirname(fileURLToPath(import.meta.url));
const repoTrackedAudienceDir = path.resolve(serverDir, '../../../../../data/audience');

export function scoreJointRecordCqr(
  rec: JointRecord,
  model: SerializedBggCqrRuntimeModel,
): CqrRecordEvaluation {
  const isSurrogate = rec.bayes?.source === 'surrogate' || rec.ai.avgN === 0;
  const res = evaluateCqrRuleset(model, rec.axes, rec.ai, rec.audience, {
    isSurrogate,
    avgN: rec.ai.avgN,
    surrogateBggCi90: rec.bayes?.bggCi90,
  });
  if (!res.ok) {
    throw new Error(`CQR v3 evaluation rejected record "${rec.key}": ${res.error}`);
  }
  return {
    cqrBgg: res.value.cqrBgg,
    cqrCatalogBgg: res.value.cqrCatalogBgg,
    cqrExecDelta: res.value.cqrExecDelta,
    cqr80: res.value.cqr80,
    cqr90: res.value.cqr90,
    probBgg750: res.value.probBgg750,
    probBgg785: res.value.probBgg785,
    bggNorm100: res.value.bggNorm100,
  };
}

let cachedModelEntry: {
  readonly path: string;
  readonly mtimeMs: number;
  readonly model: SerializedBggCqrRuntimeModel;
} | null = null;

export function getLoadedCqrRuntimeModel(
  overridePath?: string,
): SerializedBggCqrRuntimeModel | null {
  const candidates = overridePath
    ? [overridePath]
    : [
        safeResolve(getDataDir(), `audience/${BGG_CQR_RUNTIME_FILENAME}`),
        safeResolve(getDataDir(), BGG_CQR_RUNTIME_FILENAME),
        safeResolve(repoTrackedAudienceDir, BGG_CQR_RUNTIME_FILENAME),
        safeResolve(getAudienceDataDir(), BGG_CQR_RUNTIME_FILENAME),
      ].filter((p): p is string => p !== null);

  for (const fullPath of candidates) {
    if (!existsSync(fullPath)) continue;
    const st = statSync(fullPath);
    if (
      cachedModelEntry &&
      cachedModelEntry.path === fullPath &&
      cachedModelEntry.mtimeMs === st.mtimeMs
    ) {
      return cachedModelEntry.model;
    }
    const raw: unknown = JSON.parse(readFileSync(fullPath, 'utf8'));
    const validated = parseAndValidateCqrModelV3(raw);
    if (!validated.ok) {
      throw new Error(`Invalid CQR v3 runtime model at "${fullPath}": ${validated.error}`);
    }
    cachedModelEntry = {
      path: fullPath,
      mtimeMs: st.mtimeMs,
      model: validated.value,
    };
    return validated.value;
  }
  return null;
}

export function enrichRecordWithCqr(
  rec: JointRecord,
  model: SerializedBggCqrRuntimeModel | null = getLoadedCqrRuntimeModel(),
): JointRecord {
  if (!model) return rec;
  const cqr = scoreJointRecordCqr(rec, model);
  const jointScore = round2(0.55 * rec.ai.eb246 + 0.45 * cqr.bggNorm100);
  const has5p = rec.ai.eb5 !== undefined || rec.jointScore5p !== undefined;
  const jointScore5p = has5p
    ? round2(0.55 * (rec.ai.eb5 ?? rec.ai.eb246) + 0.45 * cqr.bggNorm100)
    : undefined;

  return {
    ...rec,
    jointScore,
    ...(jointScore5p !== undefined ? { jointScore5p } : {}),
    audience: {
      ...rec.audience,
      bggNorm100: cqr.bggNorm100,
      cqrBgg: cqr.cqrBgg,
      cqrCatalogBgg: cqr.cqrCatalogBgg,
      cqrExecDelta: cqr.cqrExecDelta,
      cqr80: cqr.cqr80,
      cqr90: cqr.cqr90,
      probBgg750: cqr.probBgg750,
      probBgg785: cqr.probBgg785,
    },
  };
}
