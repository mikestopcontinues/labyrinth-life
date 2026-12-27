export type CanonicalIconPresetId = 'LOCKED_CANONICAL' | 'MIKE_WORKING' | 'CUSTOM';

export interface OverviewRoleTierCounts {
  readonly top_classic: number;
  readonly solid_keeper: number;
  readonly borderline: number;
  readonly iterate: number;
}

/**
 * Normalizes persisted icon preset IDs case- and delimiter-insensitively to match
 * `IconsPage.tsx`'s canonical `'LOCKED_CANONICAL' | 'MIKE_WORKING' | 'CUSTOM'` identifiers
 * (passing through ranked-set IDs unchanged).
 */
export function normalizeIconPresetId(raw: string | null | undefined): string {
  const trimmed = raw?.trim();
  if (!trimmed) return 'LOCKED_CANONICAL';
  const folded = trimmed.toUpperCase().replaceAll('-', '_');
  if (folded === 'LOCKED_CANONICAL') return 'LOCKED_CANONICAL';
  if (folded === 'MIKE_WORKING') return 'MIKE_WORKING';
  if (folded === 'CUSTOM') return 'CUSTOM';
  return trimmed;
}

/**
 * Human-readable label for a normalized icon preset ID, matching `IconsPage.tsx` and
 * resolving ranked-set IDs case-insensitively.
 */
export function formatIconPresetLabel(
  raw: string | null | undefined,
  rankedSets: readonly { readonly setId: string; readonly name: string }[] = [],
): string {
  const normalized = normalizeIconPresetId(raw);
  if (normalized === 'LOCKED_CANONICAL') return 'Production Default';
  if (normalized === 'MIKE_WORKING') return "Mike's Working 16";
  if (normalized === 'CUSTOM') return 'Custom Mix';
  const lowered = normalized.toLowerCase();
  const hit = rankedSets.find((s) => s.setId === normalized || s.setId.toLowerCase() === lowered);
  return hit?.name ?? normalized;
}

/**
 * Normalizes role quality tier counts from `lablife-labd` `audience_api.rs`
 * (`{ top_classic, solid_keeper, borderline, iterate }`), with fallback for raw audit keys.
 */
export function normalizeOverviewTierCounts(
  raw: Readonly<Record<string, number>> | null | undefined,
): OverviewRoleTierCounts | null {
  if (!raw) return null;
  const top_classic = raw.top_classic ?? 0;
  const solid_keeper = raw.solid_keeper ?? 0;
  const borderline = raw.borderline ?? raw.borderline_polish ?? 0;
  const iterate = raw.iterate ?? raw.consensus_iterate ?? 0;
  return { top_classic, solid_keeper, borderline, iterate };
}
