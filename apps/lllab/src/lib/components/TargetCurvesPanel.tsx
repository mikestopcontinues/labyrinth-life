import type { ECElementEvent, EChartsCoreOption } from 'echarts/core';
import { createMemo, For, Show } from 'solid-js';
import { cx } from '~/lib/client/cx';
import {
  isTargetCurvesActionAllowed,
  isTargetCurvesPending,
  resolveTargetCurvesDisplayDetail,
  resolveTargetCurvesDisplayTargetOpt,
} from '~/lib/client/targetCurvesState';
import { formatSigned } from '~/lib/domain/landscape';
import type { JointConfigDetail, JointRecord, PlayerTargetPosterior } from '~/lib/domain/schemas';
import {
  formatTargetVector,
  monotonicDirectionLabel,
  targetsEqual,
  type TargetOverrideMap,
} from '~/lib/domain/targetOverrides';
import { Badge, Button, LowConfMark, Plate, PlateHeader } from '~/ui';
import { EChart } from './EChart';
import {
  buildTargetCurvesChartOption,
  computeMonotonicJointDelta,
  computeOverrideJointDelta,
  computeSteppedTarget,
  CURVE_COLORS,
  extractClickedTargetPoint,
  formatBoundHitLabels,
  groupTargetCurvesByPlayer,
  hasAnyTargetOverride,
  PLAYERS,
  resolveInspectedTargetByPlayer,
  resolveOptPointByPlayer,
  summarizeGpuEligibility,
} from './targetCurvesCharts';
import styles from './TargetCurvesPanel.module.css';

export interface TargetCurvesPanelProps {
  record: JointRecord;
  detail: JointConfigDetail | null | undefined;
  detailPending?: boolean;
  overrides?: TargetOverrideMap;
  onChangeTarget?: (players: number, target: number) => void;
  onApplyMonotonic?: () => void;
  onResetOverrides?: () => void;
  pendingPriorityKeys?: ReadonlySet<string>;
  requestingCellKeys?: ReadonlySet<string>;
  gpuQueueError?: string | null;
  onRequestGpuTest?: (players: number, target: number, cellKey?: string) => void;
  onRequestAllGpuTests?: (
    cells: readonly {
      readonly players: number;
      readonly target: number;
      readonly cellKey?: string;
    }[],
  ) => void;
  plateNumber?: string;
}

export function TargetCurvesPanel(props: TargetCurvesPanelProps) {
  // Retain the previous target curves ONLY while a newly selected config's curves are
  // actively fetching so ECharts never collapses mid-click; clear immediately once a
  // missing/error fetch settles so stale previous-config curves never latch.
  const displayDetail = createMemo<JointConfigDetail | null>((prev) =>
    resolveTargetCurvesDisplayDetail(props.detail, prev, props.record.key, props.detailPending),
  );
  const isCurvesPending = createMemo(() =>
    isTargetCurvesPending(displayDetail(), props.record.key, props.detailPending),
  );
  const curves = createMemo(() => displayDetail()?.targetCurves ?? []);
  const targetOpt = createMemo(() =>
    resolveTargetCurvesDisplayTargetOpt(
      displayDetail(),
      props.record.key,
      props.record.bayes?.targetOpt,
    ),
  );
  const activeOverrides = createMemo<TargetOverrideMap>(() => props.overrides ?? {});

  const byPlayer = createMemo(() => groupTargetCurvesByPlayer(curves()));

  const posteriors = createMemo<ReadonlyMap<number, PlayerTargetPosterior>>(() => {
    const out = new Map<number, PlayerTargetPosterior>();
    for (const post of displayDetail()?.targetPosteriors ?? []) {
      out.set(post.players, post);
    }
    return out;
  });

  const optPointByPlayer = createMemo(() => resolveOptPointByPlayer(byPlayer(), targetOpt()));

  const inspectedTargetByPlayer = createMemo(() =>
    resolveInspectedTargetByPlayer(optPointByPlayer(), activeOverrides()),
  );

  const gpuSummary = createMemo(() =>
    summarizeGpuEligibility({
      recordKey: props.record.key,
      byPlayer: byPlayer(),
      optPointByPlayer: optPointByPlayer(),
      inspectedTargetByPlayer: inspectedTargetByPlayer(),
      pendingPriorityKeys: props.pendingPriorityKeys,
      requestingCellKeys: props.requestingCellKeys,
    }),
  );

  const hasAnyOverride = createMemo(() =>
    hasAnyTargetOverride(activeOverrides(), optPointByPlayer()),
  );

  const boundHitLabels = createMemo(() => formatBoundHitLabels(targetOpt()));

  const monotonicDiffers = createMemo(() => {
    const opt = targetOpt();
    if (!opt) return false;
    return !targetsEqual(opt.optimal, opt.monotonic);
  });

  const monotonicJointDelta = createMemo(() =>
    computeMonotonicJointDelta(targetOpt(), byPlayer(), optPointByPlayer()),
  );

  const overrideJointDelta = createMemo(() =>
    computeOverrideJointDelta(
      hasAnyOverride(),
      byPlayer(),
      optPointByPlayer(),
      inspectedTargetByPlayer(),
    ),
  );

  function stepPlayerTarget(p: number, delta: number) {
    if (
      !isTargetCurvesActionAllowed({
        isPending: isCurvesPending(),
        hasHandler: Boolean(props.onChangeTarget),
      })
    ) {
      return;
    }
    const pts = byPlayer().get(p) ?? [];
    const nextTarget = computeSteppedTarget(pts, inspectedTargetByPlayer().get(p), delta);
    if (nextTarget !== null) props.onChangeTarget?.(p, nextTarget);
  }

  const chartOption = createMemo<EChartsCoreOption>(() =>
    buildTargetCurvesChartOption({
      curves: curves(),
      inspectedTargetByPlayer: inspectedTargetByPlayer(),
      optPointByPlayer: optPointByPlayer(),
      posteriors: posteriors(),
    }),
  );

  function handlePointClick(params: ECElementEvent) {
    if (
      !isTargetCurvesActionAllowed({
        isPending: isCurvesPending(),
        hasHandler: Boolean(props.onChangeTarget),
      })
    ) {
      return;
    }
    const clicked = extractClickedTargetPoint(params);
    if (clicked) {
      props.onChangeTarget?.(clicked.players, clicked.target);
    }
  }

  return (
    <Show when={curves().length > 0}>
      <Plate id="tuner-target-curves" aria-label="Per-player-count point target confidence curves">
        <PlateHeader number={props.plateNumber ?? '#02'} title="Point Target Confidence" />

        <div
          class={cx(styles.body, isCurvesPending() && styles.isPendingBody)}
          aria-busy={isCurvesPending() ? 'true' : undefined}
        >
          <div class={styles.summaryBar}>
            <Show when={targetOpt()}>
              {(opt) => (
                <>
                  <div class={styles.pillGroup}>
                    <span class="eyebrow">Optimal T*</span>
                    <span class={`mono ${styles.vecVal}`}>
                      {formatTargetVector(opt().optimal, ' / ')}
                    </span>
                    <span class={`mono ${styles.rangeHint}`}>
                      range {opt().range[0]}–{opt().range[1]}
                    </span>
                  </div>

                  <div class={styles.pillGroup}>
                    <span class="eyebrow">
                      Monotonic ({monotonicDirectionLabel(opt().monotonic)})
                    </span>
                    <span class={`mono ${styles.vecVal}`}>
                      {monotonicDiffers()
                        ? formatTargetVector(opt().monotonic, ' / ')
                        : 'Matches optimal'}
                    </span>
                    <Show when={monotonicDiffers() && props.onApplyMonotonic}>
                      <Button
                        disabled={isCurvesPending()}
                        onClick={() => {
                          if (!isCurvesPending()) props.onApplyMonotonic?.();
                        }}
                        title="Apply the highest-scoring monotonic rulebook target schedule (either non-increasing or non-decreasing)"
                      >
                        Apply monotonic
                        <Show when={monotonicJointDelta() !== null}>
                          {' '}
                          ({formatSigned(monotonicJointDelta()!, 2)})
                        </Show>
                      </Button>
                    </Show>
                  </div>
                </>
              )}
            </Show>

            <Show when={boundHitLabels().length > 0}>
              <Badge
                tone="caution"
                title="Optimal target landed on the edge of the search range — widen Point Target Search Range in Sweep Designer if you want to explore beyond it."
              >
                Bound hit: {boundHitLabels().join(', ')}
              </Badge>
            </Show>

            <Show when={hasAnyOverride() && props.onResetOverrides}>
              <div class={styles.overrideBanner}>
                <span class="mono">
                  Override active
                  <Show when={overrideJointDelta() !== null}>
                    {' '}
                    (Δ Joint{' '}
                    <strong class={(overrideJointDelta() ?? 0) >= 0 ? 'delta-pos' : 'delta-neg'}>
                      {formatSigned(overrideJointDelta()!, 2)}
                    </strong>
                    )
                  </Show>
                </span>
                <Button
                  disabled={isCurvesPending()}
                  onClick={() => {
                    if (!isCurvesPending()) props.onResetOverrides?.();
                  }}
                >
                  Reset to T*
                </Button>
              </div>
            </Show>
          </div>

          <div class={styles.chartWrap}>
            <div class={styles.legendBar}>
              <div class={styles.legendRow} aria-label="Player count line legend">
                <For each={PLAYERS}>
                  {(p) => {
                    const post = () => posteriors().get(p);
                    return (
                      <span class={styles.legendItem}>
                        <i class={styles.legendLine} style={{ background: CURVE_COLORS[p] }} />
                        <span class="mono">
                          <strong>{p}P</strong>
                          <Show when={post()}>
                            {(po) => (
                              <span class={styles.legendCi}>
                                {' '}
                                ({po().ci90[0]}–{po().ci90[1]})
                              </span>
                            )}
                          </Show>
                        </span>
                      </span>
                    );
                  }}
                </For>
              </div>
            </div>
            <EChart
              option={chartOption()}
              height="300px"
              ariaLabel="Point target confidence bell curves across 2 to 5 players"
              onPointClick={handlePointClick}
            />
          </div>

          <Show
            when={
              props.onRequestGpuTest &&
              (gpuSummary().eligibleCount > 0 ||
                gpuSummary().queuedCount > 0 ||
                Boolean(props.gpuQueueError))
            }
          >
            <div class={styles.gpuQueueBar} role="status" aria-live="polite">
              <div class={styles.gpuQueueInfo}>
                <Show
                  when={gpuSummary().queuedCount > 0}
                  fallback={
                    <span class="mono">
                      {gpuSummary().requestingCount > 0
                        ? `Queueing ${gpuSummary().requestingCount} target${gpuSummary().requestingCount === 1 ? '' : 's'} for GPU…`
                        : `${gpuSummary().eligibleCount} player count${gpuSummary().eligibleCount === 1 ? '' : 's'} under 16 measured games`}
                    </span>
                  }
                >
                  <span class={styles.gpuQueueLive}>
                    <i class={styles.gpuPulseDot} aria-hidden="true" />
                    <strong class="mono">
                      {gpuSummary().queuedCount}
                      {gpuSummary().eligibleCount > 0 ? `/${gpuSummary().eligibleCount}` : ''}{' '}
                      queued for GPU
                    </strong>
                    <span class={styles.gpuQueueHint}>
                      picked up on the next batch (~15–25s) · updates automatically
                    </span>
                  </span>
                </Show>
                <Show when={props.gpuQueueError}>
                  {(errMsg) => <span class={styles.gpuErrorText}>{errMsg()}</span>}
                </Show>
              </div>
              <Show when={props.onRequestAllGpuTests && gpuSummary().unqueued.length >= 2}>
                <Button
                  class={styles.gpuBatchBtn}
                  disabled={
                    !isTargetCurvesActionAllowed({
                      isPending: isCurvesPending(),
                      hasHandler: Boolean(props.onRequestAllGpuTests),
                      isBusy: gpuSummary().requestingCount > 0,
                    })
                  }
                  onClick={() => {
                    if (
                      isTargetCurvesActionAllowed({
                        isPending: isCurvesPending(),
                        hasHandler: Boolean(props.onRequestAllGpuTests),
                        isBusy: gpuSummary().requestingCount > 0,
                      })
                    ) {
                      props.onRequestAllGpuTests?.(gpuSummary().unqueued);
                    }
                  }}
                  title="Queue 16 real GPU games for every unqueued player count below"
                >
                  {gpuSummary().requestingCount > 0
                    ? 'Queueing…'
                    : `Test all ${gpuSummary().unqueued.length} on GPU (16g)`}
                </Button>
              </Show>
            </div>
          </Show>

          <div class={styles.cardsGrid} aria-label="Per-player-count target inspector">
            <For each={PLAYERS}>
              {(p, pIdx) => {
                const pts = () => byPlayer().get(p) ?? [];
                const optPt = () => optPointByPlayer().get(p) ?? null;
                const post = () => posteriors().get(p) ?? null;
                const curT = () => inspectedTargetByPlayer().get(p) ?? optPt()?.target ?? 18;
                const curPt = () => pts().find((pt) => pt.target === curT()) ?? optPt();
                const isAtMin = () => {
                  const list = pts();
                  return list.length === 0 || curT() <= list[0]!.target;
                };
                const isAtMax = () => {
                  const list = pts();
                  return list.length === 0 || curT() >= list.at(-1)!.target;
                };
                const isOverridden = () => {
                  const o = optPt();
                  return Boolean(o && curT() !== o.target);
                };
                const atBound = () => Boolean(targetOpt()?.atBounds[pIdx()]);
                const cellQueueKey = () =>
                  curPt()?.cellKey ?? `${props.record.key}|${p}p|${curPt()?.target ?? curT()}`;
                const isQueued = () => Boolean(props.pendingPriorityKeys?.has(cellQueueKey()));
                const isRequesting = () => Boolean(props.requestingCellKeys?.has(cellQueueKey()));

                return (
                  <div class={cx(styles.pCard, isOverridden() && styles.pCardOverridden)}>
                    <div class={styles.pCardHead}>
                      <span class={styles.pLabel}>
                        <i class={styles.pDot} style={{ background: CURVE_COLORS[p] }} />
                        <strong class="mono">{p}P</strong>
                      </span>
                      <div class={styles.pBadges}>
                        <Show when={isOverridden()} fallback={<Badge tone="accent">T*</Badge>}>
                          <Badge>Override</Badge>
                        </Show>
                        <Show when={atBound()}>
                          <Badge tone="caution" title="Optimal target hit search bound">
                            Bound
                          </Badge>
                        </Show>
                      </div>
                    </div>

                    <Show
                      when={props.onChangeTarget}
                      fallback={<div class={`mono ${styles.staticVal}`}>{curT()} pts</div>}
                    >
                      <div class={styles.stepper}>
                        <button
                          type="button"
                          class={styles.stepBtn}
                          disabled={
                            !isTargetCurvesActionAllowed({
                              isPending: isCurvesPending(),
                              hasHandler: Boolean(props.onChangeTarget),
                              atEdge: isAtMin(),
                            })
                          }
                          onClick={() => stepPlayerTarget(p, -1)}
                          aria-label={`Decrease ${p}P target`}
                        >
                          −
                        </button>
                        <span class={`mono ${styles.stepVal}`}>{curT()} pts</span>
                        <button
                          type="button"
                          class={styles.stepBtn}
                          disabled={
                            !isTargetCurvesActionAllowed({
                              isPending: isCurvesPending(),
                              hasHandler: Boolean(props.onChangeTarget),
                              atEdge: isAtMax(),
                            })
                          }
                          onClick={() => stepPlayerTarget(p, 1)}
                          aria-label={`Increase ${p}P target`}
                        >
                          +
                        </button>
                      </div>
                    </Show>

                    <Show when={curPt()}>
                      {(pt) => {
                        const dJoint = () => (optPt() ? pt().jointP - optPt()!.jointP : 0);
                        const dPm = () => (optPt() ? pt().pm - optPt()!.pm : 0);
                        const dTurns = () => (optPt() ? pt().turns - optPt()!.turns : 0);
                        return (
                          <>
                            <dl class={styles.statList}>
                              <Show when={post()}>
                                {(po) => (
                                  <div class={styles.statRow}>
                                    <dt title="90% credible range for the optimal point target and probability within ±1 pt">
                                      90% Target
                                    </dt>
                                    <dd class="mono">
                                      <Show when={po().confidenceLevel === 'low'}>
                                        <LowConfMark title="Wide target posterior — low confidence in exact point total" />{' '}
                                      </Show>
                                      <strong>
                                        {po().ci90[0]}–{po().ci90[1]}
                                      </strong>{' '}
                                      <span class={styles.rangeHint}>
                                        ({(po().withinOneProb * 100).toFixed(0)}% ±1)
                                      </span>
                                    </dd>
                                  </div>
                                )}
                              </Show>
                              <div class={styles.statRow}>
                                <dt>Joint</dt>
                                <dd class="mono">
                                  <strong>{pt().jointP.toFixed(2)}</strong>
                                  <Show when={isOverridden() && Math.abs(dJoint()) >= 0.01}>
                                    {' '}
                                    <span class={dJoint() >= 0 ? 'delta-pos' : 'delta-neg'}>
                                      {formatSigned(dJoint(), 2)}
                                    </span>
                                  </Show>
                                </dd>
                              </div>
                              <div class={styles.statRow}>
                                <dt>AI</dt>
                                <dd class="mono">
                                  {pt().pm.toFixed(1)}
                                  <Show when={isOverridden() && Math.abs(dPm()) >= 0.05}>
                                    {' '}
                                    <span class={dPm() >= 0 ? 'delta-pos' : 'delta-neg'}>
                                      {formatSigned(dPm(), 1)}
                                    </span>
                                  </Show>
                                </dd>
                              </div>
                              <div class={styles.statRow}>
                                <dt>Turns</dt>
                                <dd class="mono">
                                  {pt().turns.toFixed(1)}
                                  <Show when={isOverridden() && Math.abs(dTurns()) >= 0.1}>
                                    {' '}
                                    <span class="delta-flat">{formatSigned(dTurns(), 1)}</span>
                                  </Show>
                                </dd>
                              </div>
                              <div class={styles.statRow}>
                                <dt>Sample</dt>
                                <dd class="mono">
                                  <Show when={pt().n === 0}>
                                    <LowConfMark title="Surrogate prediction" />{' '}
                                  </Show>
                                  {pt().n > 0 ? `${pt().n} games` : 'predicted'}
                                </dd>
                              </div>
                            </dl>

                            <Show when={pt().n < 16 && props.onRequestGpuTest}>
                              <div class={styles.gpuActionRow}>
                                <Show
                                  when={isQueued()}
                                  fallback={
                                    <Button
                                      class={styles.gpuBtn}
                                      disabled={
                                        !isTargetCurvesActionAllowed({
                                          isPending: isCurvesPending(),
                                          hasHandler: Boolean(props.onRequestGpuTest),
                                          isBusy: isRequesting(),
                                        })
                                      }
                                      onClick={() => {
                                        if (
                                          isTargetCurvesActionAllowed({
                                            isPending: isCurvesPending(),
                                            hasHandler: Boolean(props.onRequestGpuTest),
                                            isBusy: isRequesting(),
                                          })
                                        ) {
                                          props.onRequestGpuTest?.(p, pt().target, pt().cellKey);
                                        }
                                      }}
                                      title="Queue 16 real GPU games for this exact player count & point target (~15–25s)"
                                    >
                                      {isRequesting() ? 'Queueing…' : 'Test on GPU (16g)'}
                                    </Button>
                                  }
                                >
                                  <Badge
                                    class={styles.gpuQueued}
                                    title="Queued in priority-requests.json — picked up at the start of the next GPU batch (~15–25s)"
                                  >
                                    <i class={styles.gpuPulseDot} aria-hidden="true" />
                                    Queued for GPU ✓
                                  </Badge>
                                </Show>
                              </div>
                            </Show>
                          </>
                        );
                      }}
                    </Show>
                  </div>
                );
              }}
            </For>
          </div>
        </div>
      </Plate>
    </Show>
  );
}
