import type { JointConfigDetail } from '~/lib/domain/schemas';

/**
 * Resolves the detail object to render in `ConfigDossier`: returns `detail` when it matches
 * `recordKey`, retains `prev` ONLY while `detailPending` is `true` so page height stays stable
 * mid-click, and returns `null` once a missing/404/error fetch settles so stale data from a
 * previous config is never misattributed under the newly selected config's header.
 */
export function resolveDossierDisplayDetail(
  detail: JointConfigDetail | null | undefined,
  prev: JointConfigDetail | null | undefined,
  recordKey: string,
  detailPending: boolean | undefined,
): JointConfigDetail | null {
  if (detail && detail.key === recordKey) return detail;
  if (detailPending) return prev ?? null;
  return null;
}

/**
 * Returns `true` only while `detailPending` is active and the displayed detail does not yet
 * belong to `recordKey` (preventing stuck `aria-busy` once a missing/error fetch settles).
 */
export function isDossierDetailPending(
  displayDetail: JointConfigDetail | null,
  recordKey: string,
  detailPending: boolean | undefined,
): boolean {
  return Boolean(detailPending) && displayDetail?.key !== recordKey;
}
