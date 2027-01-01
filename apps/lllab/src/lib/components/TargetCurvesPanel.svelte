<script lang="ts">
  import type { ECElementEvent, EChartsCoreOption } from 'echarts/core';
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
  import { Badge, Button, LowConfMark, Plate, PlateHeader } from '~/ui/svelte';
  import EChart from './EChart.svelte';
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

  interface Props {
    readonly record: JointRecord;
    readonly detail: JointConfigDetail | null | undefined;
    readonly detailPending?: boolean;
    readonly overrides?: TargetOverrideMap;
    readonly onChangeTarget?: (players: number, target: number) => void;
    readonly onApplyMonotonic?: () => void;
    readonly onResetOverrides?: () => void;
    readonly pendingPriorityKeys?: ReadonlySet<string>;
    readonly requestingCellKeys?: ReadonlySet<string>;
    readonly gpuQueueError?: string | null;
    readonly onRequestGpuTest?: (players: number, target: number, cellKey?: string) => void;
    readonly onRequestAllGpuTests?: (
      cells: readonly {
        readonly players: number;
        readonly target: number;
        readonly cellKey?: string;
      }[],
    ) => void;
    readonly plateNumber?: string;
  }

  let {
    record,
    detail,
    detailPending = false,
    overrides,
    onChangeTarget,
    onApplyMonotonic,
    onResetOverrides,
    pendingPriorityKeys,
    requestingCellKeys,
    gpuQueueError,
    onRequestGpuTest,
    onRequestAllGpuTests,
    plateNumber,
  }: Props = $props();

  let prevDetail: JointConfigDetail | null = null;
  const displayDetail = $derived.by(() => {
    const next = resolveTargetCurvesDisplayDetail(detail, prevDetail, record.key, detailPending);
    prevDetail = next;
    return next;
  });

  const isCurvesPending = $derived(isTargetCurvesPending(displayDetail, record.key, detailPending));
  const curves = $derived(displayDetail?.targetCurves ?? []);
  const targetOpt = $derived(
    resolveTargetCurvesDisplayTargetOpt(displayDetail, record.key, record.bayes?.targetOpt),
  );
  const activeOverrides = $derived<TargetOverrideMap>(overrides ?? {});
  const byPlayer = $derived(groupTargetCurvesByPlayer(curves));

  const posteriors = $derived.by<ReadonlyMap<number, PlayerTargetPosterior>>(() => {
    const out = new Map<number, PlayerTargetPosterior>();
    for (const post of displayDetail?.targetPosteriors ?? []) {
      out.set(post.players, post);
    }
    return out;
  });

  const optPointByPlayer = $derived(resolveOptPointByPlayer(byPlayer, targetOpt));
  const inspectedTargetByPlayer = $derived(
    resolveInspectedTargetByPlayer(optPointByPlayer, activeOverrides),
  );
  const gpuSummary = $derived(
    summarizeGpuEligibility({
      recordKey: record.key,
      byPlayer,
      optPointByPlayer,
      inspectedTargetByPlayer,
      pendingPriorityKeys,
      requestingCellKeys,
    }),
  );
  const hasAnyOverride = $derived(hasAnyTargetOverride(activeOverrides, optPointByPlayer));
  const boundHitLabels = $derived(formatBoundHitLabels(targetOpt));
  const monotonicDiffers = $derived(
    Boolean(targetOpt && !targetsEqual(targetOpt.optimal, targetOpt.monotonic)),
  );
  const monotonicJointDelta = $derived(
    computeMonotonicJointDelta(targetOpt, byPlayer, optPointByPlayer),
  );
  const overrideJointDelta = $derived(
    computeOverrideJointDelta(hasAnyOverride, byPlayer, optPointByPlayer, inspectedTargetByPlayer),
  );

  function stepPlayerTarget(p: number, delta: number): void {
    if (
      !isTargetCurvesActionAllowed({
        isPending: isCurvesPending,
        hasHandler: Boolean(onChangeTarget),
      })
    ) {
      return;
    }
    const pts = byPlayer.get(p) ?? [];
    const nextTarget = computeSteppedTarget(pts, inspectedTargetByPlayer.get(p), delta);
    if (nextTarget !== null) onChangeTarget?.(p, nextTarget);
  }

  const chartOption = $derived<EChartsCoreOption>(
    buildTargetCurvesChartOption({
      curves,
      inspectedTargetByPlayer,
      optPointByPlayer,
      posteriors,
    }),
  );

  function handlePointClick(params: ECElementEvent): void {
    if (
      !isTargetCurvesActionAllowed({
        isPending: isCurvesPending,
        hasHandler: Boolean(onChangeTarget),
      })
    ) {
      return;
    }
    const clicked = extractClickedTargetPoint(params);
    if (clicked) onChangeTarget?.(clicked.players, clicked.target);
  }

  const playerCards = $derived(
    PLAYERS.map((p, pIdx) => {
      const pts = byPlayer.get(p) ?? [];
      const optPt = optPointByPlayer.get(p) ?? null;
      const post = posteriors.get(p) ?? null;
      const curT = inspectedTargetByPlayer.get(p) ?? optPt?.target ?? 18;
      const curPt = pts.find((pt) => pt.target === curT) ?? optPt;
      const isOverridden = Boolean(optPt && curT !== optPt.target);
      const cellQueueKey = curPt?.cellKey ?? `${record.key}|${p}p|${curPt?.target ?? curT}`;
      return {
        p,
        optPt,
        post,
        curT,
        curPt,
        isAtMin: pts.length === 0 || curT <= pts[0]!.target,
        isAtMax: pts.length === 0 || curT >= pts.at(-1)!.target,
        isOverridden,
        atBound: Boolean(targetOpt?.atBounds[pIdx]),
        isQueued: Boolean(pendingPriorityKeys?.has(cellQueueKey)),
        isRequesting: Boolean(requestingCellKeys?.has(cellQueueKey)),
        dJoint: curPt && optPt ? curPt.jointP - optPt.jointP : 0,
        dPm: curPt && optPt ? curPt.pm - optPt.pm : 0,
        dTurns: curPt && optPt ? curPt.turns - optPt.turns : 0,
      };
    }),
  );
</script>

{#if curves.length > 0}
  <Plate id="tuner-target-curves" aria-label="Per-player-count point target confidence curves">
    <PlateHeader number={plateNumber} title="Point Target Confidence" />

    <div
      class={[styles.body, isCurvesPending && styles.isPendingBody]}
      aria-busy={isCurvesPending ? 'true' : undefined}
    >
      <div class={styles.summaryBar}>
        {#if targetOpt}
          <div class={styles.pillGroup}>
            <span class="eyebrow">Optimal T*</span>
            <span class={['mono', styles.vecVal]}>
              {formatTargetVector(targetOpt.optimal, ' / ')}
            </span>
            <span class={['mono', styles.rangeHint]}>
              range {targetOpt.range[0]}–{targetOpt.range[1]}
            </span>
          </div>

          <div class={styles.pillGroup}>
            <span class="eyebrow">Monotonic ({monotonicDirectionLabel(targetOpt.monotonic)})</span>
            <span class={['mono', styles.vecVal]}>
              {monotonicDiffers
                ? formatTargetVector(targetOpt.monotonic, ' / ')
                : 'Matches optimal'}
            </span>
            {#if monotonicDiffers && onApplyMonotonic}
              <Button
                disabled={isCurvesPending}
                onclick={() => {
                  if (!isCurvesPending) onApplyMonotonic();
                }}
                title="Apply the highest-scoring monotonic rulebook target schedule (either non-increasing or non-decreasing)"
              >
                Apply monotonic{monotonicJointDelta !== null
                  ? ` (${formatSigned(monotonicJointDelta, 2)})`
                  : ''}
              </Button>
            {/if}
          </div>
        {/if}

        {#if boundHitLabels.length > 0}
          <Badge
            tone="caution"
            title="Optimal target landed on the edge of the search range — widen Point Target Search Range in Sweep Designer if you want to explore beyond it."
          >
            Bound hit: {boundHitLabels.join(', ')}
          </Badge>
        {/if}

        {#if hasAnyOverride && onResetOverrides}
          <div class={styles.overrideBanner}>
            <span class="mono">
              Override active
              {#if overrideJointDelta !== null}
                {' '}(Δ Joint
                <strong class={overrideJointDelta >= 0 ? 'delta-pos' : 'delta-neg'}>
                  {formatSigned(overrideJointDelta, 2)}
                </strong>)
              {/if}
            </span>
            <Button
              disabled={isCurvesPending}
              onclick={() => {
                if (!isCurvesPending) onResetOverrides();
              }}
            >
              Reset to T*
            </Button>
          </div>
        {/if}
      </div>

      <div class={styles.chartWrap}>
        <div class={styles.legendBar}>
          <div class={styles.legendRow} aria-label="Player count line legend">
            {#each PLAYERS as p (p)}
              <span class={styles.legendItem}>
                <i
                  class={styles.legendLine}
                  style:background={CURVE_COLORS[p]}
                  aria-hidden="true"
                ></i>
                <span class="mono">
                  <strong>{p}P</strong>
                  {#if posteriors.get(p)}
                    <span class={styles.legendCi}>
                      {' '}({posteriors.get(p)!.ci90[0]}–{posteriors.get(p)!.ci90[1]})
                    </span>
                  {/if}
                </span>
              </span>
            {/each}
          </div>
        </div>
        <EChart
          option={chartOption}
          height="300px"
          ariaLabel="Point target confidence bell curves across 2 to 5 players"
          onPointClick={handlePointClick}
        />
      </div>

      {#if
        onRequestGpuTest &&
        (gpuSummary.eligibleCount > 0 || gpuSummary.queuedCount > 0 || Boolean(gpuQueueError))
      }
        <div class={styles.gpuQueueBar} role="status" aria-live="polite">
          <div class={styles.gpuQueueInfo}>
            {#if gpuSummary.queuedCount > 0}
              <span class={styles.gpuQueueLive}>
                <i class={styles.gpuPulseDot} aria-hidden="true"></i>
                <strong class="mono">
                  {gpuSummary.queuedCount}{gpuSummary.eligibleCount > 0
                    ? `/${gpuSummary.eligibleCount}`
                    : ''}
                  queued for GPU
                </strong>
                <span class={styles.gpuQueueHint}>
                  picked up on the next batch (~15–25s) · updates automatically
                </span>
              </span>
            {:else}
              <span class="mono">
                {gpuSummary.requestingCount > 0
                  ? `Queueing ${gpuSummary.requestingCount} target${gpuSummary.requestingCount === 1 ? '' : 's'} for GPU…`
                  : `${gpuSummary.eligibleCount} player count${gpuSummary.eligibleCount === 1 ? '' : 's'} under 16 measured games`}
              </span>
            {/if}
            {#if gpuQueueError}
              <span class={styles.gpuErrorText}>{gpuQueueError}</span>
            {/if}
          </div>
          {#if onRequestAllGpuTests && gpuSummary.unqueued.length >= 2}
            <Button
              class={styles.gpuBatchBtn}
              disabled={
                !isTargetCurvesActionAllowed({
                  isPending: isCurvesPending,
                  hasHandler: Boolean(onRequestAllGpuTests),
                  isBusy: gpuSummary.requestingCount > 0,
                })
              }
              onclick={() => {
                if (
                  isTargetCurvesActionAllowed({
                    isPending: isCurvesPending,
                    hasHandler: Boolean(onRequestAllGpuTests),
                    isBusy: gpuSummary.requestingCount > 0,
                  })
                ) {
                  onRequestAllGpuTests(gpuSummary.unqueued);
                }
              }}
              title="Queue 16 real GPU games for every unqueued player count below"
            >
              {gpuSummary.requestingCount > 0
                ? 'Queueing…'
                : `Test all ${gpuSummary.unqueued.length} on GPU (16g)`}
            </Button>
          {/if}
        </div>
      {/if}

      <div class={styles.cardsGrid} aria-label="Per-player-count target inspector">
        {#each playerCards as card (card.p)}
          <div class={[styles.pCard, card.isOverridden && styles.pCardOverridden]}>
            <div class={styles.pCardHead}>
              <span class={styles.pLabel}>
                <i
                  class={styles.pDot}
                  style:background={CURVE_COLORS[card.p]}
                  aria-hidden="true"
                ></i>
                <strong class="mono">{card.p}P</strong>
              </span>
              <div class={styles.pBadges}>
                {#if card.isOverridden}
                  <Badge>Override</Badge>
                {:else}
                  <Badge tone="accent">T*</Badge>
                {/if}
                {#if card.atBound}
                  <Badge tone="caution" title="Optimal target hit search bound">Bound</Badge>
                {/if}
              </div>
            </div>

            {#if onChangeTarget}
              <div class={styles.stepper}>
                <button
                  type="button"
                  class={styles.stepBtn}
                  disabled={
                    !isTargetCurvesActionAllowed({
                      isPending: isCurvesPending,
                      hasHandler: Boolean(onChangeTarget),
                      atEdge: card.isAtMin,
                    })
                  }
                  onclick={() => stepPlayerTarget(card.p, -1)}
                  aria-label={`Decrease ${card.p}P target`}
                >
                  −
                </button>
                <span class={['mono', styles.stepVal]}>{card.curT} pts</span>
                <button
                  type="button"
                  class={styles.stepBtn}
                  disabled={
                    !isTargetCurvesActionAllowed({
                      isPending: isCurvesPending,
                      hasHandler: Boolean(onChangeTarget),
                      atEdge: card.isAtMax,
                    })
                  }
                  onclick={() => stepPlayerTarget(card.p, 1)}
                  aria-label={`Increase ${card.p}P target`}
                >
                  +
                </button>
              </div>
            {:else}
              <div class={['mono', styles.staticVal]}>{card.curT} pts</div>
            {/if}

            {#if card.curPt}
              <dl class={styles.statList}>
                {#if card.post}
                  <div class={styles.statRow}>
                    <dt
                      title="90% credible range for the optimal point target and probability within ±1 pt"
                    >
                      90% Target
                    </dt>
                    <dd class="mono">
                      {#if card.post.confidenceLevel === 'low'}
                        <LowConfMark
                          title="Wide target posterior — low confidence in exact point total"
                        />{' '}
                      {/if}
                      <strong>{card.post.ci90[0]}–{card.post.ci90[1]}</strong>{' '}
                      <span class={styles.rangeHint}>
                        ({(card.post.withinOneProb * 100).toFixed(0)}% ±1)
                      </span>
                    </dd>
                  </div>
                {/if}
                <div class={styles.statRow}>
                  <dt>Joint</dt>
                  <dd class="mono">
                    <strong>{card.curPt.jointP.toFixed(2)}</strong>
                    {#if card.isOverridden && Math.abs(card.dJoint) >= 0.01}
                      {' '}
                      <span class={card.dJoint >= 0 ? 'delta-pos' : 'delta-neg'}>
                        {formatSigned(card.dJoint, 2)}
                      </span>
                    {/if}
                  </dd>
                </div>
                <div class={styles.statRow}>
                  <dt>AI</dt>
                  <dd class="mono">
                    {card.curPt.pm.toFixed(1)}
                    {#if card.isOverridden && Math.abs(card.dPm) >= 0.05}
                      {' '}
                      <span class={card.dPm >= 0 ? 'delta-pos' : 'delta-neg'}>
                        {formatSigned(card.dPm, 1)}
                      </span>
                    {/if}
                  </dd>
                </div>
                <div class={styles.statRow}>
                  <dt>Turns</dt>
                  <dd class="mono">
                    {card.curPt.turns.toFixed(1)}
                    {#if card.isOverridden && Math.abs(card.dTurns) >= 0.1}
                      {' '}
                      <span class="delta-flat">{formatSigned(card.dTurns, 1)}</span>
                    {/if}
                  </dd>
                </div>
                <div class={styles.statRow}>
                  <dt>Sample</dt>
                  <dd class="mono">
                    {#if card.curPt.n === 0}
                      <LowConfMark title="Surrogate prediction" />{' '}
                    {/if}
                    {card.curPt.n > 0 ? `${card.curPt.n} games` : 'predicted'}
                  </dd>
                </div>
              </dl>

              {#if card.curPt.n < 16 && onRequestGpuTest}
                <div class={styles.gpuActionRow}>
                  {#if card.isQueued}
                    <Badge
                      class={styles.gpuQueued}
                      title="Queued in priority-requests.json — picked up at the start of the next GPU batch (~15–25s)"
                    >
                      <i class={styles.gpuPulseDot} aria-hidden="true"></i>
                      Queued for GPU ✓
                    </Badge>
                  {:else}
                    <Button
                      class={styles.gpuBtn}
                      disabled={
                        !isTargetCurvesActionAllowed({
                          isPending: isCurvesPending,
                          hasHandler: Boolean(onRequestGpuTest),
                          isBusy: card.isRequesting,
                        })
                      }
                      onclick={() => {
                        if (
                          isTargetCurvesActionAllowed({
                            isPending: isCurvesPending,
                            hasHandler: Boolean(onRequestGpuTest),
                            isBusy: card.isRequesting,
                          })
                        ) {
                          onRequestGpuTest(card.p, card.curPt!.target, card.curPt!.cellKey);
                        }
                      }}
                      title="Queue 16 real GPU games for this exact player count & point target (~15–25s)"
                    >
                      {card.isRequesting ? 'Queueing…' : 'Test on GPU (16g)'}
                    </Button>
                  {/if}
                </div>
              {/if}
            {/if}
          </div>
        {/each}
      </div>
    </div>
  </Plate>
{/if}
