import * as v from 'valibot';
import { AblationsPayloadSchema, type AblationsPayload } from '~/lib/domain/ablations';
import {
  DynamicPageResponseSchema,
  EnqueueEvaluateCustomRoleResponseSchema,
  EnqueueGenerateRoleIdeasResponseSchema,
  HumanRoleRaterBundleSchema,
  IconCandidatesForPowerSchema,
  IconStudioPayloadSchema,
  LoadedSweepDataSchema,
  OverviewPayloadSchema,
  PriorityBatchResponseSchema,
  PrioritySingleResponseSchema,
  RecordHumanRoleRatingResponseSchema,
  RoleStudioPayloadSchema,
  RulesCalibrationPayloadSchema,
  SaveRoleBrowserStateResponseSchema,
  SaveSweepConfigResponseSchema,
  UndoHumanRoleRatingResponseSchema,
  type IconCandidate,
  type IconStudioPayload,
  type LoadedSweepData,
  type OverviewPayload,
  type RoleStudioPayload,
  type RulesCalibrationPayload,
} from '~/lib/domain/apiSchemas';
import type { CanonicalTileLoops } from '~/lib/domain/deckTiles';
import type {
  CalibrationPoolDocument,
  HumanPpiCalibrationSummary,
  HumanRoleRatingEntry,
  HumanRoleRatingsStore,
} from '~/lib/domain/humanRoleRater';
import {
  RoleJobSchema,
  RoleJobsSnapshotSchema,
  type EvaluateCustomRoleJob,
  type EvaluateCustomRolePayload,
  type GenerateRoleIdeasJob,
  type RoleJob,
  type RoleJobsSnapshot,
} from '~/lib/domain/jobs';
import { RoleDeckHealthSchema, type RoleDeckHealthPayload } from '~/lib/domain/roleHealth';
import {
  AppliedTargetOverridesSchema,
  JointConfigDetailSchema,
  LoopsPayloadSchema,
  PriorityRequestSchema,
  ResolvedManifestSchema,
  RulesPayloadSchema,
  TunerNeighborhoodPayloadSchema,
  type AppliedTargetOverrides,
  type ConfigAxes,
  type DatasetEpoch,
  type DynamicPageSpec,
  type JointConfigDetail,
  type LoopsPayload,
  type PriorityRequest,
  type ResolvedManifest,
  type RulesPayload,
  type TunerNeighborhoodPayload,
} from '~/lib/domain/schemas';
import {
  SoloConfigDetailsResponseSchema,
  SoloDatasetPayloadSchema,
  SoloRulesReportSchema,
  type SoloConfigDetailsResponse,
  type SoloDatasetKey,
  type SoloDatasetPayload,
  type SoloRulesReport,
} from '~/lib/domain/soloSchemas';
import {
  SaveSoloSweepConfigResponseSchema,
  SoloCosmoSyncResponseSchema,
  SoloSweepConfigPayloadSchema,
  SoloTunerResponseSchema,
  type SaveSoloSweepConfigResponse,
  type SoloCosmoSyncResponse,
  type SoloSweepConfig,
  type SoloSweepConfigPayload,
  type SoloTunerResponse,
} from '~/lib/domain/soloTunerSchemas';
import type { SweepConfig } from '~/lib/domain/sweep';

export type {
  IconStudioPayload,
  LoadedSweepData,
  LoopsPayload,
  OverviewPayload,
  ResolvedManifest,
  RoleStudioPayload,
  RulesCalibrationPayload,
  RulesPayload,
  TunerNeighborhoodPayload,
};

function formatSchemaIssue(
  url: string,
  issues: readonly [v.BaseIssue<unknown>, ...v.BaseIssue<unknown>[]],
): string {
  const first = issues[0];
  const issuePath = first.path
    ?.map((seg) => String(seg.key))
    .filter((seg) => seg.length > 0)
    .join('.');
  const location = issuePath ? ` at ${issuePath}` : '';
  return `Invalid API response from ${url}${location}: ${first.message}`;
}

async function apiJson<TSchema extends v.BaseSchema<unknown, unknown, v.BaseIssue<unknown>>>(
  url: string,
  schema: TSchema,
  init?: RequestInit,
): Promise<v.InferOutput<TSchema>> {
  const headers = new Headers(init?.headers);
  headers.set('Accept', 'application/json');
  if (init?.body !== undefined && !headers.has('Content-Type')) {
    headers.set('Content-Type', 'application/json');
  }
  const res = await fetch(url, {
    ...init,
    headers,
  });
  if (!res.ok) {
    let msg = `API ${res.status}: ${url}`;
    try {
      const errBody: unknown = await res.json();
      if (
        errBody &&
        typeof errBody === 'object' &&
        'error' in errBody &&
        typeof errBody.error === 'string'
      ) {
        msg = errBody.error;
      }
    } catch {
      // Fall back to status message when body is not JSON
    }
    throw new Error(msg);
  }
  const data: unknown = await res.json();
  const parsed = v.safeParse(schema, data);
  if (!parsed.success) {
    throw new Error(formatSchemaIssue(url, parsed.issues));
  }
  return parsed.output;
}

export interface EnqueuePriorityInput {
  readonly axes: ConfigAxes;
  readonly players: number;
  readonly target: number;
  readonly minGames?: number;
}

export interface RoleHealthRequestInput {
  readonly chosenOption: Readonly<Record<string, number>>;
  readonly chosenFlatName: Readonly<Record<string, string>>;
  readonly customPrint: Readonly<Record<string, string>>;
}

const ConfigDetailsRecordSchema = v.record(v.string(), JointConfigDetailSchema);
const PriorityRequestListSchema = v.array(PriorityRequestSchema);
const NullableRoleJobSchema = v.nullable(RoleJobSchema);
const NullableRoleDeckHealthSchema = v.nullable(RoleDeckHealthSchema);
const NullableSoloRulesReportSchema = v.nullable(SoloRulesReportSchema);

export function fetchManifest(): Promise<ResolvedManifest> {
  return apiJson('/api/manifest', ResolvedManifestSchema);
}

export function fetchRulesData(epoch: DatasetEpoch | null = null): Promise<RulesPayload> {
  const qs = epoch ? `?epoch=${encodeURIComponent(epoch)}` : '';
  return apiJson(`/api/rules${qs}`, RulesPayloadSchema);
}

export function fetchRulesCalibrationData(): Promise<RulesCalibrationPayload> {
  return apiJson('/api/rules/calibration', RulesCalibrationPayloadSchema);
}

export function fetchConfigDetails(
  keys: readonly string[],
  _epoch: DatasetEpoch | null = null,
): Promise<Record<string, JointConfigDetail>> {
  return apiJson('/api/rules/details', ConfigDetailsRecordSchema, {
    method: 'POST',
    body: JSON.stringify({ keys }),
  });
}

export function fetchTunerNeighborhood(
  focusKeys: readonly string[],
  _epoch: DatasetEpoch | null = null,
): Promise<TunerNeighborhoodPayload> {
  return apiJson('/api/rules/tuner', TunerNeighborhoodPayloadSchema, {
    method: 'POST',
    body: JSON.stringify({ focusKeys }),
  });
}

export function evaluateTargetOverrides(
  key: string,
  overrides: Readonly<Record<string, number>>,
): Promise<AppliedTargetOverrides> {
  return apiJson('/api/rules/target-overrides', AppliedTargetOverridesSchema, {
    method: 'POST',
    body: JSON.stringify({ key, overrides }),
  });
}

export function fetchPriorityRequests(): Promise<readonly PriorityRequest[]> {
  return apiJson('/api/priority', PriorityRequestListSchema);
}

export function submitPriorityTargetRequest(input: EnqueuePriorityInput): Promise<{
  readonly request: PriorityRequest;
  readonly deduplicated: boolean;
  readonly pendingCount: number;
}> {
  return apiJson('/api/priority', PrioritySingleResponseSchema, {
    method: 'POST',
    body: JSON.stringify(input),
  });
}

export function submitPriorityTargetRequests(inputs: readonly EnqueuePriorityInput[]): Promise<{
  readonly requests: readonly PriorityRequest[];
  readonly addedCount: number;
  readonly deduplicatedCount: number;
  readonly pendingCount: number;
}> {
  return apiJson('/api/priority/batch', PriorityBatchResponseSchema, {
    method: 'POST',
    body: JSON.stringify(inputs),
  });
}

export function fetchLoopsData(): Promise<LoopsPayload> {
  return apiJson('/api/loops', LoopsPayloadSchema);
}

export function fetchOverviewData(configKey: string | null = null): Promise<OverviewPayload> {
  const qs = configKey ? `?configKey=${encodeURIComponent(configKey)}` : '';
  return apiJson(`/api/overview${qs}`, OverviewPayloadSchema);
}

export function fetchRoleStudioData(): Promise<RoleStudioPayload> {
  return apiJson('/api/roles/studio', RoleStudioPayloadSchema);
}

export function evaluateRoleDeckHealth(
  input: RoleHealthRequestInput,
): Promise<RoleDeckHealthPayload | null> {
  return apiJson('/api/roles/health', NullableRoleDeckHealthSchema, {
    method: 'POST',
    body: JSON.stringify(input),
  });
}

export function fetchHumanRoleRaterData(): Promise<{
  readonly pool: CalibrationPoolDocument | null;
  readonly store: HumanRoleRatingsStore;
  readonly summary: HumanPpiCalibrationSummary;
  readonly canonicalTileLoops?: CanonicalTileLoops | null;
}> {
  return apiJson('/api/roles/rater', HumanRoleRaterBundleSchema);
}

export function recordHumanRoleRating(input: unknown): Promise<{
  readonly store: HumanRoleRatingsStore;
  readonly entry: HumanRoleRatingEntry;
  readonly summary: HumanPpiCalibrationSummary;
}> {
  return apiJson('/api/roles/rater', RecordHumanRoleRatingResponseSchema, {
    method: 'POST',
    body: JSON.stringify(input),
  });
}

export function undoHumanRoleRating(input: unknown): Promise<{
  readonly store: HumanRoleRatingsStore;
  readonly summary: HumanPpiCalibrationSummary;
}> {
  return apiJson('/api/roles/rater', UndoHumanRoleRatingResponseSchema, {
    method: 'DELETE',
    body: JSON.stringify(input),
  });
}

export function fetchIconStudioData(
  initialPower: string | null = null,
): Promise<IconStudioPayload> {
  const qs = initialPower ? `?power=${encodeURIComponent(initialPower)}` : '';
  return apiJson(`/api/icons/studio${qs}`, IconStudioPayloadSchema);
}

export function fetchIconCandidatesForPower(power: string): Promise<{
  readonly power: string;
  readonly candidates: readonly IconCandidate[];
}> {
  return apiJson(
    `/api/icons/candidates/${encodeURIComponent(power)}`,
    IconCandidatesForPowerSchema,
  );
}

export function fetchDynamicPage(slug: string): Promise<{ readonly spec: DynamicPageSpec | null }> {
  return apiJson(`/api/pages/${encodeURIComponent(slug)}`, DynamicPageResponseSchema);
}

export function fetchSweepData(): Promise<LoadedSweepData> {
  return apiJson('/api/sweep', LoadedSweepDataSchema);
}

export function saveSweepConfig(config: unknown): Promise<{
  readonly ok: true;
  readonly config: SweepConfig;
  readonly totalConfigs: number;
}> {
  return apiJson('/api/sweep', SaveSweepConfigResponseSchema, {
    method: 'POST',
    body: JSON.stringify(config),
  });
}

export function saveRoleExplorerBrowserState(
  payload: unknown,
): Promise<{ ok: true; skippedEmpty?: boolean; skippedClobber?: boolean; path?: string }> {
  return apiJson('/api/roles/browser-state', SaveRoleBrowserStateResponseSchema, {
    method: 'POST',
    body: JSON.stringify(payload),
  });
}

export function listRoleJobs(limit = 40): Promise<RoleJobsSnapshot> {
  return apiJson(
    `/api/roles/jobs?limit=${encodeURIComponent(String(limit))}`,
    RoleJobsSnapshotSchema,
  );
}

export function enqueueEvaluateCustomRole(input: EvaluateCustomRolePayload): Promise<{
  readonly job: EvaluateCustomRoleJob;
  readonly deduplicated: boolean;
}> {
  return apiJson('/api/roles/jobs/eval', EnqueueEvaluateCustomRoleResponseSchema, {
    method: 'POST',
    body: JSON.stringify(input),
  });
}

export function enqueueGenerateRoleIdeas(input: {
  readonly cardIds: readonly string[];
  readonly ideasPerCard?: number;
  readonly activeFlatNamesByCard?: Record<string, string>;
}): Promise<{
  readonly job: GenerateRoleIdeasJob;
  readonly deduplicated: boolean;
}> {
  return apiJson('/api/roles/jobs/generate', EnqueueGenerateRoleIdeasResponseSchema, {
    method: 'POST',
    body: JSON.stringify(input),
  });
}

export function cancelRoleJob(jobId: string): Promise<RoleJob | null> {
  return apiJson(`/api/roles/jobs/${encodeURIComponent(jobId)}/cancel`, NullableRoleJobSchema, {
    method: 'POST',
  });
}

export function fetchSoloData(dataset: SoloDatasetKey | null = null): Promise<SoloDatasetPayload> {
  const qs = dataset ? `?dataset=${encodeURIComponent(dataset)}` : '';
  return apiJson(`/api/solo${qs}`, SoloDatasetPayloadSchema);
}

export function fetchSoloConfigDetails(
  dataset: SoloDatasetKey,
  configId: string,
): Promise<SoloConfigDetailsResponse> {
  const qs = `?dataset=${encodeURIComponent(dataset)}&configId=${encodeURIComponent(configId)}`;
  return apiJson(`/api/solo/config-details${qs}`, SoloConfigDetailsResponseSchema);
}

export function fetchSoloRulesReport(): Promise<SoloRulesReport | null> {
  return apiJson('/api/solo/rules-report', NullableSoloRulesReportSchema);
}

export interface SoloTunerRequestInput {
  readonly dataset?: SoloDatasetKey | null;
  readonly modeId?: string;
  readonly axes?: Readonly<Record<string, string>>;
  readonly cellKey?: string;
  readonly configId?: string;
  readonly baselineCellKey?: string;
  readonly baselineConfigId?: string;
}

export function evaluateSoloTuner(input: SoloTunerRequestInput): Promise<SoloTunerResponse> {
  return apiJson('/api/solo/tuner', SoloTunerResponseSchema, {
    method: 'POST',
    body: JSON.stringify({
      dataset: input.dataset ?? undefined,
      modeId: input.modeId,
      axes: input.axes,
      cellKey: input.cellKey,
      configId: input.configId,
      baselineCellKey: input.baselineCellKey,
      baselineConfigId: input.baselineConfigId,
    }),
  });
}

export function fetchSoloSweepConfig(
  dataset: SoloDatasetKey | null = null,
): Promise<SoloSweepConfigPayload> {
  const qs = dataset ? `?dataset=${encodeURIComponent(dataset)}` : '';
  return apiJson(`/api/solo/sweep-config${qs}`, SoloSweepConfigPayloadSchema);
}

export function saveSoloSweepConfig(config: SoloSweepConfig): Promise<SaveSoloSweepConfigResponse> {
  return apiJson('/api/solo/sweep-config', SaveSoloSweepConfigResponseSchema, {
    method: 'POST',
    body: JSON.stringify(config),
  });
}

export function syncSoloFromCosmo(): Promise<SoloCosmoSyncResponse> {
  return apiJson('/api/solo/sync-cosmo', SoloCosmoSyncResponseSchema, {
    method: 'POST',
  });
}

export function fetchAblationsData(): Promise<AblationsPayload> {
  return apiJson('/api/ablations', AblationsPayloadSchema);
}
