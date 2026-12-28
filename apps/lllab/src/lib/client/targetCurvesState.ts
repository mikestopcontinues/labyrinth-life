import type { JointConfigDetail, TargetOpt } from '~/lib/domain/schemas';
import { isDossierDetailPending, resolveDossierDisplayDetail } from './configDetails';

/**
 * Resolves which `JointConfigDetail` `TargetCurvesPanel` should display:
 * returns `detail` when it matches `recordKey`, retains `prev` ONLY while
 * `detailPending` is `true` so ECharts stays mounted mid-click, and clears
 * to `null` once a missing/error fetch settles so stale curves never latch.
 */
export function resolveTargetCurvesDisplayDetail(
  detail: JointConfigDetail | null | undefined,
  prev: JointConfigDetail | null | undefined,
  recordKey: string,
  detailPending: boolean | undefined,
): JointConfigDetail | null {
  return resolveDossierDisplayDetail(detail, prev, recordKey, detailPending);
}

/**
 * Returns `true` while `detailPending` is active and the displayed curves
 * belong to a different config than `recordKey`.
 */
export function isTargetCurvesPending(
  displayDetail: JointConfigDetail | null,
  recordKey: string,
  detailPending: boolean | undefined,
): boolean {
  return isDossierDetailPending(displayDetail, recordKey, detailPending);
}

/**
 * Resolves the `TargetOpt` shown alongside the curves: uses the selected record's
 * `targetOpt` only when `displayDetail` matches `recordKey`, keeping the summary bar
 * aligned with the displayed curves during transient pending transitions.
 */
export function resolveTargetCurvesDisplayTargetOpt(
  displayDetail: JointConfigDetail | null,
  recordKey: string,
  recordBayesTargetOpt: TargetOpt | null | undefined,
): TargetOpt | null {
  if (displayDetail && displayDetail.key === recordKey) {
    return displayDetail.targetOpt ?? recordBayesTargetOpt ?? null;
  }
  return displayDetail?.targetOpt ?? null;
}

/**
 * Gates all target-curve mutations (steppers, chart point clicks, monotonic apply,
 * override reset, and GPU priority queue submissions) whenever curves are pending
 * so users can never submit newly selected Config B axes paired with stale Config A targets.
 */
export function isTargetCurvesActionAllowed(args: {
  readonly isPending: boolean;
  readonly hasHandler: boolean;
  readonly isBusy?: boolean;
  readonly atEdge?: boolean;
}): boolean {
  if (args.isPending || !args.hasHandler) return false;
  if (args.isBusy || args.atEdge) return false;
  return true;
}
