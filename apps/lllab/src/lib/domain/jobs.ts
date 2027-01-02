import * as v from 'valibot';

const RoleJobStatusSchema = v.picklist(['queued', 'running', 'succeeded', 'failed', 'cancelled']);
export type RoleJobStatus = v.InferOutput<typeof RoleJobStatusSchema>;

const RoleJobProgressSchema = v.object({
  phase: v.string(),
  phaseLabel: v.string(),
  completedUnits: v.number(),
  totalUnits: v.number(),
});

const EvaluateCustomRolePayloadSchema = v.object({
  cardId: v.pipe(v.string(), v.regex(/^base-\d{3}$/)),
  customText: v.pipe(v.string(), v.trim(), v.minLength(1), v.maxLength(140)),
});
export type EvaluateCustomRolePayload = v.InferOutput<typeof EvaluateCustomRolePayloadSchema>;

const GenerateRoleIdeasPayloadSchema = v.object({
  cardIds: v.pipe(
    v.array(v.pipe(v.string(), v.regex(/^base-\d{3}$/))),
    v.minLength(1),
    v.maxLength(120),
  ),
  ideasPerCard: v.pipe(v.number(), v.integer(), v.minValue(1), v.maxValue(12)),
  activeFlatNamesByCard: v.optional(v.record(v.string(), v.string())),
});

/** Raw per-model 1-10 scores; `grok` and `carbon` are omitted on the active 3-model live panel. */
export const RoleModelScoresSchema = v.object({
  grok: v.optional(v.number()),
  fable: v.number(),
  astra: v.number(),
  carbon: v.optional(v.number()),
  decision2: v.number(),
});

/** Per-critic short notes; pruned judges (`grok`, `carbon`) are omitted on live 3-model evals. */
export const RoleNotesSchema = v.object({
  grok: v.optional(v.string()),
  fable: v.optional(v.string()),
  astra: v.optional(v.string()),
  carbon: v.optional(v.string()),
});

const SavedCustomRoleOptionSchema = v.object({
  optionNumber: v.number(),
  isOriginal: v.boolean(),
  isCoordinateAscentOptimal: v.optional(v.boolean()),
  isPriorSuggestion: v.optional(v.boolean()),
  isUserCustom: v.optional(v.boolean()),
  mechanism: v.optional(v.string()),
  authorModel: v.optional(v.string()),
  flatName: v.string(),
  printName: v.string(),
  minClearanceMm: v.number(),
  composite100: v.number(),
  deltaVsOriginal100: v.number(),
  meanPunch10: v.number(),
  meanAppeal10: v.number(),
  raw10: RoleModelScoresSchema,
  notes: RoleNotesSchema,
  punchNote: v.optional(v.string()),
});

const FormattedCustomRoleSchema = v.object({
  flatName: v.string(),
  printName: v.string(),
  minClearanceMm: v.number(),
  lineCount: v.number(),
  preservedExplicitLineBreaks: v.boolean(),
});

const EvaluateCustomRoleResultSchema = v.object({
  cardId: v.string(),
  savedOption: SavedCustomRoleOptionSchema,
  formatted: FormattedCustomRoleSchema,
  elapsedMs: v.number(),
  optionCountOnCard: v.number(),
});

const GenerateRoleIdeasResultSchema = v.object({
  cardsUpdated: v.number(),
  ideasAddedTotal: v.number(),
  addedByCard: v.optional(v.record(v.string(), v.number())),
  elapsedMs: v.optional(v.number()),
});

const BaseRoleJobFields = {
  id: v.string(),
  status: RoleJobStatusSchema,
  priority: v.number(),
  progress: v.nullable(RoleJobProgressSchema),
  error: v.nullable(v.string()),
  workerPid: v.nullable(v.number()),
  createdAt: v.string(),
  startedAt: v.nullable(v.string()),
  updatedAt: v.string(),
  finishedAt: v.nullable(v.string()),
};

export const EvaluateCustomRoleJobSchema = v.object({
  ...BaseRoleJobFields,
  kind: v.literal('evaluate_custom_role'),
  payload: EvaluateCustomRolePayloadSchema,
  result: v.nullable(EvaluateCustomRoleResultSchema),
});
export type EvaluateCustomRoleJob = v.InferOutput<typeof EvaluateCustomRoleJobSchema>;

export const GenerateRoleIdeasJobSchema = v.object({
  ...BaseRoleJobFields,
  kind: v.literal('generate_role_ideas'),
  payload: GenerateRoleIdeasPayloadSchema,
  result: v.nullable(GenerateRoleIdeasResultSchema),
});
export type GenerateRoleIdeasJob = v.InferOutput<typeof GenerateRoleIdeasJobSchema>;

export const RoleJobSchema = v.variant('kind', [
  EvaluateCustomRoleJobSchema,
  GenerateRoleIdeasJobSchema,
]);
export type RoleJob = v.InferOutput<typeof RoleJobSchema>;

const WorkerStatusSchema = v.object({
  alive: v.boolean(),
  pid: v.nullable(v.number()),
  startedAt: v.nullable(v.string()),
  heartbeatAt: v.nullable(v.string()),
  currentJobId: v.nullable(v.string()),
});

export const RoleJobsSnapshotSchema = v.object({
  worker: WorkerStatusSchema,
  jobs: v.array(RoleJobSchema),
});
export type RoleJobsSnapshot = v.InferOutput<typeof RoleJobsSnapshotSchema>;

export function isActiveJobStatus(status: RoleJobStatus): boolean {
  return status === 'queued' || status === 'running';
}
