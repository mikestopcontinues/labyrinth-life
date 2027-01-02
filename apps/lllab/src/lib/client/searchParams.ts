import { goto } from '$app/navigation';
import { HUE_PAIRED_ORDER } from '@lablife/ui';
import * as v from 'valibot';
import { AblationSortKeySchema } from '~/lib/domain/ablations';
import type { DatasetEpoch } from '~/lib/domain/schemas';
import { SoloDatasetKeySchema, type SoloDatasetKey } from '~/lib/domain/solo';

const DELTA_METRIC_VALUES = ['eb5', 'cqrBgg', 'lossPct', 'teachMin', 'jointScore'] as const;

const RulesSearchSchema = v.object({
  key: v.optional(v.string()),
  base: v.optional(v.string()),
  epoch: v.optional(v.picklist(['mp'])),
  delta: v.optional(v.picklist(DELTA_METRIC_VALUES)),
  board: v.optional(v.picklist(['all', 'open', 'pm18'])),
  hazardMove: v.optional(v.picklist(['all', 'stop', 'ricochet'])),
  minN: v.optional(v.string()),
  activeSweep: v.optional(v.literal('1')),
  targets: v.optional(v.string()),
});

export type RulesSearch = v.InferOutput<typeof RulesSearchSchema>;

const RoleSearchSchema = v.object({
  focus: v.optional(v.string()),
  filter: v.optional(
    v.picklist(['all', 'bottom15', 'queued', 'edited', 'unedited', 'top_classic']),
  ),
  ontology: v.optional(v.string()),
  worldLayer: v.optional(v.string()),
  register: v.optional(v.string()),
  comedicDevice: v.optional(v.string()),
  humanDomain: v.optional(v.string()),
  stem: v.optional(v.string()),
  sort: v.optional(
    v.picklist(['weakest', 'strongest', 'grok_low', 'fable_low', 'punch_low', 'id']),
  ),
  view: v.optional(v.picklist(['grid', 'table'])),
});

export type RoleSearch = v.InferOutput<typeof RoleSearchSchema>;

const RoleRateSearchSchema = v.object({
  rater: v.optional(v.string()),
});

export type RoleRateSearch = v.InferOutput<typeof RoleRateSearchSchema>;

const IconSearchSchema = v.object({
  power: v.optional(v.string()),
  set: v.optional(v.string()),
});

export type IconSearch = v.InferOutput<typeof IconSearchSchema>;

const SoloSearchSchema = v.object({
  db: v.optional(SoloDatasetKeySchema),
  archetype: v.optional(v.string()),
  config: v.optional(v.string()),
  cell: v.optional(v.string()),
  base: v.optional(v.string()),
});

export type SoloSearch = v.InferOutput<typeof SoloSearchSchema>;

const AblationsSearchSchema = v.object({
  exp: v.optional(v.string()),
  variant: v.optional(v.string()),
  board: v.optional(v.string()),
  sort: v.optional(AblationSortKeySchema),
});

export type AblationsSearch = v.InferOutput<typeof AblationsSearchSchema>;

type SearchParamsLike = Pick<URLSearchParams, 'entries'>;

function toEntriesObject(input: SearchParamsLike | string): Record<string, string> {
  const params = typeof input === 'string' ? new URLSearchParams(input) : input;
  const raw: Record<string, string> = {};
  for (const [key, value] of params.entries()) {
    raw[key] = value;
  }
  return raw;
}

function parseSearchWithFallback<
  TSchema extends v.BaseSchema<unknown, unknown, v.BaseIssue<unknown>>,
>(
  schema: TSchema,
  input: SearchParamsLike | string,
  fallback: v.InferOutput<TSchema>,
): v.InferOutput<TSchema> {
  const parsed = v.safeParse(schema, toEntriesObject(input));
  return parsed.success ? parsed.output : fallback;
}

export function parseRulesSearch(input: SearchParamsLike | string): RulesSearch {
  const raw = toEntriesObject(input);
  const parsed = v.safeParse(RulesSearchSchema, raw);
  if (parsed.success) return parsed.output;
  // Fall back field-by-field so one malformed param never drops valid deep links.
  const out: {
    key?: string;
    base?: string;
    epoch?: 'mp';
    delta?: RulesSearch['delta'];
    board?: RulesSearch['board'];
    hazardMove?: RulesSearch['hazardMove'];
    minN?: string;
    activeSweep?: '1';
    targets?: string;
  } = {};
  if (raw.key) out.key = raw.key;
  if (raw.base) out.base = raw.base;
  if (raw.epoch === 'mp') out.epoch = 'mp';
  const delta = v.safeParse(v.picklist(DELTA_METRIC_VALUES), raw.delta);
  if (delta.success) out.delta = delta.output;
  const board = v.safeParse(v.picklist(['all', 'open', 'pm18']), raw.board);
  if (board.success) out.board = board.output;
  const hazardMove = v.safeParse(v.picklist(['all', 'stop', 'ricochet']), raw.hazardMove);
  if (hazardMove.success) out.hazardMove = hazardMove.output;
  if (raw.minN) out.minN = raw.minN;
  if (raw.activeSweep === '1') out.activeSweep = '1';
  if (raw.targets) out.targets = raw.targets;
  return out;
}

export function parseRoleSearch(input: SearchParamsLike | string): RoleSearch {
  return parseSearchWithFallback(RoleSearchSchema, input, {});
}

export function parseRoleRateSearch(input: SearchParamsLike | string): RoleRateSearch {
  return parseSearchWithFallback(RoleRateSearchSchema, input, {});
}

export function parseIconSearch(input: SearchParamsLike | string): IconSearch {
  return parseSearchWithFallback(IconSearchSchema, input, {});
}

export function parseSoloSearch(input: SearchParamsLike | string): SoloSearch {
  return parseSearchWithFallback(SoloSearchSchema, input, {});
}

export function parseAblationsSearch(input: SearchParamsLike | string): AblationsSearch {
  return parseSearchWithFallback(AblationsSearchSchema, input, {});
}

export function parseSoloDbSearch(input: SearchParamsLike | string): SoloDatasetKey | null {
  const raw = toEntriesObject(input).db;
  const parsed = v.safeParse(SoloDatasetKeySchema, raw);
  return parsed.success ? parsed.output : null;
}

export function parseEpochSearch(input: SearchParamsLike | string): DatasetEpoch | null {
  const raw = toEntriesObject(input).epoch;
  return raw === 'mp' ? raw : null;
}

export function parseIconPowerSearch(input: SearchParamsLike | string): string | null {
  const raw = toEntriesObject(input).power;
  return raw && HUE_PAIRED_ORDER.includes(raw) ? raw : null;
}

/**
 * Clones `url.search` cleanly before applying `patch` (never mutates SvelteKit's readonly
 * `page.url.searchParams`). Entries set to `null`, `undefined`, or `''` are deleted.
 */
export function buildUpdatedSearchHref(
  url: Pick<URL, 'pathname' | 'search' | 'hash'>,
  patch: Readonly<Record<string, string | null | undefined>>,
): string {
  const next = new URLSearchParams(url.search);
  for (const [key, value] of Object.entries(patch)) {
    if (value === undefined || value === null || value === '') {
      next.delete(key);
    } else {
      next.set(key, value);
    }
  }
  const qs = next.toString();
  return qs.length > 0 ? `${url.pathname}?${qs}${url.hash}` : `${url.pathname}${url.hash}`;
}

/**
 * User-triggered URL search-param update via SvelteKit 3 `goto` (`replace: true, reset: false`).
 * Never invoke from `$effect`.
 */
export function updateSearchParams(
  url: Pick<URL, 'pathname' | 'search' | 'hash'>,
  patch: Readonly<Record<string, string | null | undefined>>,
  options?: { readonly replace?: boolean; readonly reset?: boolean },
): Promise<void> {
  const href = buildUpdatedSearchHref(url, patch);
  return goto(href, {
    replace: options?.replace ?? true,
    reset: options?.reset ?? false,
  });
}
