import { revalidate } from '@solidjs/router';
import type { EChartsCoreOption } from 'echarts/core';
import { AlertTriangle, Check, Cpu, RotateCcw, Save } from '@lucide/solid';
import { createDeferred, createMemo, createSignal, For, Show, untrack } from 'solid-js';
import { cx } from '~/lib/client/cx';
import { getLoopsQuery, getSweepQuery } from '~/lib/client/queries';
import { EChart } from '~/lib/components/EChart';
import { detectConvergenceRegimeShifts, formatCompactConfigCount } from '~/lib/domain/convergence';
import { formatCompactAxisValue } from '~/lib/domain/ruleset';
import {
  computeBoardWeightSplit,
  computeSweepStats,
  resolveSweepChaptersMode,
  resolveSweepCreativityMode,
  resolveSweepFaithMode,
  resolveSweepFreshHex,
  resolveSweepGoalSwap,
  resolveSweepGreedReinvention,
  resolveSweepLastLapFinale,
  resolveSweepMarketMode,
  resolveSweepMidStridePlay,
  resolveSweepMoveSteps,
  resolveSweepPowerUse,
  resolveSweepSideHustleMode,
  resolveSweepTwoPlayerMode,
  resolveTargetRange,
  SWEEP_AXIS_META,
  sweepConfigDraftEqual,
  TARGET_RANGE_MAX_BOUND,
  TARGET_RANGE_MIN_BOUND,
  type NonTargetSweepAxisKey,
  type SweepAxes,
  type SweepAxisMeta,
  type SweepConfig,
} from '~/lib/domain/sweep';
import { saveSweepConfig } from '~/lib/client/api';
import {
  Badge,
  type BadgeTone,
  Button,
  PageHeader,
  PageShell,
  Plate,
  PlateHeader,
  PowerSwatch,
} from '~/ui';
import styles from './ProgressPage.module.css';

const AXIS_GROUPS: readonly {
  readonly key: SweepAxisMeta['group'];
  readonly num: string;
  readonly title: string;
}[] = [
  { key: 'turn', num: '#02', title: 'Board & Turn' },
  { key: 'hazards', num: '#03', title: 'Hazards' },
  { key: 'void', num: '#04', title: 'Void & Market' },
  { key: 'powers', num: '#05', title: 'Powers' },
];

const CAP_PRESETS = [36, 60, 120, 180, 240] as const;

function readAxisValues(axes: SweepAxes, axis: NonTargetSweepAxisKey): readonly string[] {
  switch (axis) {
    case 'move_steps':
      return resolveSweepMoveSteps(axes);
    case 'power_use':
      return resolveSweepPowerUse(axes);
    case 'fresh_hex':
      return resolveSweepFreshHex(axes);
    case 'goal_swap':
      return resolveSweepGoalSwap(axes);
    case 'market_mode':
      return resolveSweepMarketMode(axes);
    case 'chapters_mode':
      return resolveSweepChaptersMode(axes);
    case 'side_hustle_mode':
      return resolveSweepSideHustleMode(axes);
    case 'greed_reinvention':
      return resolveSweepGreedReinvention(axes);
    case 'last_lap_finale':
      return resolveSweepLastLapFinale(axes);
    case 'mid_stride_play':
      return resolveSweepMidStridePlay(axes);
    case 'creativity_mode':
      return resolveSweepCreativityMode(axes);
    case 'faith_mode':
      return resolveSweepFaithMode(axes);
    case 'two_player_mode':
      return resolveSweepTwoPlayerMode(axes);
    default:
      return axes[axis];
  }
}

export default function ProgressPage() {
  const loopsData = createDeferred(() => getLoopsQuery());
  const sweepData = createDeferred(() => getSweepQuery());

  const [localDraft, setLocalDraft] = createSignal<SweepConfig | null>(null);
  const [saving, setSaving] = createSignal(false);
  const [saveError, setSaveError] = createSignal<string | null>(null);
  const [savedBanner, setSavedBanner] = createSignal<string | null>(null);

  const activeConvergenceLoop = createMemo(() => {
    const loops = loopsData().loops;
    if (!loops) return null;
    const sorted = loops.loops.toSorted((a, b) => b.loop - a.loop);
    return sorted.find((l) => l.convergenceHistory && l.convergenceHistory.length >= 2) ?? null;
  });

  const convergenceShifts = createMemo(() => {
    const history = activeConvergenceLoop()?.convergenceHistory;
    if (!history || history.length < 2) return [];
    return detectConvergenceRegimeShifts(history);
  });

  const notedConvergenceShifts = createMemo(() =>
    convergenceShifts().filter((s) => s.eventNote !== null),
  );

  const convergenceOption = createMemo<EChartsCoreOption | null>(() => {
    const loop = activeConvergenceLoop();
    const history = loop?.convergenceHistory;
    if (!history || history.length < 2) return null;
    const shifts = convergenceShifts();
    const shiftByIndex = new Map(shifts.map((s) => [s.index, s]));
    const xLabels = history.map((pt) => `#${pt.iteration}`);
    const markLineData = shifts.map((s) => {
      const isRightEdge = s.index >= history.length - 12;
      const isNoted = s.eventNote !== null;
      return {
        xAxis: s.index,
        lineStyle: {
          color: isNoted ? '#8a4f1f' : '#98a2a8',
          type: 'dashed' as const,
          width: isNoted ? 1.3 : 1,
          opacity: isNoted ? 0.85 : 0.55,
        },
        label: {
          show: isNoted,
          formatter: s.shortLabel,
          position: 'end' as const,
          rotate: 0,
          align: isRightEdge ? ('right' as const) : ('center' as const),
          distance: 6,
          color: '#7a4c00',
          backgroundColor: '#f6efe2',
          borderColor: '#d9c5a3',
          borderWidth: 1,
          borderRadius: 2,
          padding: [2, 5],
          fontFamily: 'ui-monospace, SFMono-Regular, Menlo, monospace',
          fontSize: 10,
        },
      };
    });

    return {
      animation: false,
      grid: { left: 54, right: 54, top: 38, bottom: 38 },
      tooltip: {
        trigger: 'axis',
        backgroundColor: '#ffffff',
        borderColor: '#1a1e1d',
        borderWidth: 1,
        confine: true,
        textStyle: { color: '#1a1e1d', fontFamily: 'ui-monospace, monospace', fontSize: 11 },
        formatter: (raw: unknown) => {
          const arr = Array.isArray(raw) ? raw : [];
          const first = arr[0];
          const idx =
            typeof first === 'object' &&
            first !== null &&
            'dataIndex' in first &&
            typeof first.dataIndex === 'number'
              ? first.dataIndex
              : -1;
          const pt = idx >= 0 ? history[idx] : null;
          if (!pt) return '';
          const shift = shiftByIndex.get(idx);
          const gridLine =
            shift &&
            shift.prevMeasuredConfigs !== null &&
            shift.prevMeasuredConfigs !== pt.measuredConfigs
              ? `<br/>Active Grid: <strong>${formatCompactConfigCount(shift.prevMeasuredConfigs)} → ${formatCompactConfigCount(pt.measuredConfigs)}</strong> configs`
              : `<br/>Active Grid: ${pt.measuredConfigs.toLocaleString('en-US')} configs`;
          const noteLine = shift?.eventNote
            ? `<div style="margin-top:6px;padding:4px 6px;background:#f6efe2;border-left:2px solid #8a4f1f;color:#1a1e1d;font-family:system-ui,sans-serif;font-size:11px;max-width:300px;white-space:normal;line-height:1.35;">${shift.eventNote}</div>`
            : '';
          return `<strong>Round #${pt.iteration}</strong><br/>Coverage: <strong>${pt.paretoHypervolume.toFixed(2)}</strong><br/>Combined: <strong>${pt.topJoint5.toFixed(2)}</strong> [${pt.topJoint5Ci90[0].toFixed(2)}, ${pt.topJoint5Ci90[1].toFixed(2)}]<br/>Top AI: ${pt.topEb5.toFixed(2)}${gridLine}${noteLine}`;
        },
      },
      xAxis: {
        type: 'category',
        name: 'Round',
        nameLocation: 'middle',
        nameGap: 24,
        nameTextStyle: { fontFamily: 'ui-monospace, monospace', fontSize: 10.5, color: '#5a605e' },
        data: xLabels,
        axisLabel: { fontFamily: 'ui-monospace, monospace', fontSize: 10.5, color: '#5a605e' },
      },
      yAxis: [
        {
          type: 'value',
          splitLine: { lineStyle: { color: '#ecefed' } },
          axisLabel: { fontFamily: 'ui-monospace, monospace', fontSize: 10.5, color: '#1b5e7a' },
        },
        {
          type: 'value',
          scale: true,
          splitLine: { show: false },
          axisLabel: { fontFamily: 'ui-monospace, monospace', fontSize: 10.5, color: '#8a4f1f' },
        },
      ],
      series: [
        {
          name: 'Coverage',
          type: 'line',
          yAxisIndex: 0,
          data: history.map((pt) => Number(pt.paretoHypervolume.toFixed(2))),
          symbolSize: 4,
          showSymbol: false,
          lineStyle: { color: '#1b5e7a', width: 2 },
          itemStyle: { color: '#1b5e7a' },
          markLine:
            markLineData.length > 0
              ? {
                  silent: true,
                  animation: false,
                  symbol: ['none', 'none'],
                  data: markLineData,
                }
              : undefined,
        },
        {
          name: 'Combined',
          type: 'line',
          yAxisIndex: 1,
          data: history.map((pt) => Number(pt.topJoint5.toFixed(2))),
          symbolSize: 4,
          showSymbol: false,
          lineStyle: { color: '#8a4f1f', width: 2 },
          itemStyle: { color: '#8a4f1f' },
        },
      ],
    };
  });

  const serverConfig = createMemo(() => sweepData().config);
  const status = createMemo(() => sweepData().status);
  const draft = createMemo(() => localDraft() ?? serverConfig());
  const targetRange = createMemo(() => resolveTargetRange(draft()));

  function setDraft(next: SweepConfig | ((prev: SweepConfig) => SweepConfig)) {
    setLocalDraft((prev) => {
      const base = prev ?? structuredClone(untrack(() => serverConfig()));
      return typeof next === 'function' ? next(base) : next;
    });
  }

  const isDirty = createMemo(() => {
    const local = localDraft();
    if (!local) return false;
    return !sweepConfigDraftEqual(local, serverConfig());
  });

  const stats = createMemo(() => computeSweepStats(draft()));
  const boardWeights = createMemo(() =>
    computeBoardWeightSplit(draft().axes.board, draft().sampler.openWeight),
  );

  const runningGridSize = createMemo(() => status()?.activeGridSize ?? null);
  const gridDelta = createMemo(() => {
    const running = runningGridSize();
    if (running === null) return null;
    return stats().totalConfigs - running;
  });

  const syncBadge = createMemo<{
    tone: 'live' | 'pending' | 'dirty' | 'idle' | 'error';
    badgeTone: BadgeTone;
    label: string;
    detail: string;
  }>(() => {
    if (isDirty()) {
      return {
        tone: 'dirty',
        badgeTone: 'caution',
        label: 'Unsaved edits',
        detail: 'Click Save & Apply to send this grid to the GPU daemon.',
      };
    }
    const st = status();
    if (!st) {
      return {
        tone: 'idle',
        badgeTone: 'neutral',
        label: 'Config saved',
        detail: 'Waiting for GPU daemon telemetry (sweep-status.json).',
      };
    }
    if (st.status === 'error') {
      return {
        tone: 'error',
        badgeTone: 'caution',
        label: 'Daemon error',
        detail: st.warning ?? st.lastBatchSummary,
      };
    }
    const cfgAt = Date.parse(serverConfig().updatedAt);
    const appliedAt = Date.parse(st.configUpdatedAt);
    const isApplied =
      Number.isFinite(cfgAt) && Number.isFinite(appliedAt)
        ? appliedAt >= cfgAt - 1000
        : st.configUpdatedAt === serverConfig().updatedAt;
    if (!isApplied) {
      return {
        tone: 'pending',
        badgeTone: 'caution',
        label: 'Pending next batch (~3–6m)',
        detail: `Saved config will hot-reload automatically at the end of batch #${st.iteration}.`,
      };
    }
    return {
      tone: 'live',
      badgeTone: 'accent',
      label: st.status === 'running' ? 'Live on GPU' : `GPU ${st.status}`,
      detail: st.lastBatchSummary,
    };
  });

  const gridDeltaBadge = createMemo<{ tone: BadgeTone; label: string } | null>(() => {
    const delta = gridDelta();
    const running = runningGridSize();
    if (delta === null || running === null) return null;
    if (delta === 0) return { tone: 'neutral', label: 'Matches GPU' };
    return {
      tone: delta > 0 ? 'caution' : 'accent',
      label: `${delta > 0 ? '+' : '−'}${Math.abs(delta).toLocaleString()} vs GPU (${running.toLocaleString()})`,
    };
  });

  function updateAxes(
    axis: NonTargetSweepAxisKey,
    updater: (prev: readonly string[]) => readonly string[],
  ) {
    setSavedBanner(null);
    setSaveError(null);
    setDraft((prev) => ({
      ...prev,
      axes: {
        ...prev.axes,
        [axis]: updater(readAxisValues(prev.axes, axis)),
      },
    }));
  }

  function toggleAxisOption(axis: NonTargetSweepAxisKey, value: string) {
    updateAxes(axis, (list) => {
      if (list.includes(value)) {
        return list.filter((v) => v !== value);
      }
      const meta = SWEEP_AXIS_META.find((m) => m.key === axis);
      const order = meta ? meta.options.map((o) => o.value) : [];
      const next = [...list, value];
      next.sort((a, b) => order.indexOf(a) - order.indexOf(b));
      return next;
    });
  }

  function updateTargetRange(patch: Partial<{ min: number; max: number; coarseStep: number }>) {
    setSavedBanner(null);
    setSaveError(null);
    setDraft((prev) => {
      const cur = resolveTargetRange(prev);
      const nextMin =
        patch.min !== undefined && Number.isFinite(patch.min) ? Math.round(patch.min) : cur.min;
      const nextMax =
        patch.max !== undefined && Number.isFinite(patch.max) ? Math.round(patch.max) : cur.max;
      const nextStep =
        patch.coarseStep !== undefined && Number.isFinite(patch.coarseStep)
          ? Math.max(1, Math.min(10, Math.round(patch.coarseStep)))
          : cur.coarseStep;
      return {
        ...prev,
        targetRange: {
          min: nextMin,
          max: nextMax,
          coarseStep: nextStep,
        },
      };
    });
  }

  function resetDraft() {
    setSavedBanner(null);
    setSaveError(null);
    setLocalDraft(null);
  }

  async function handleSave() {
    if (saving() || stats().validationErrors.length > 0) return;
    setSaving(true);
    setSaveError(null);
    setSavedBanner(null);
    try {
      const res = await saveSweepConfig({
        ...draft(),
        constraints: { requireCoherent: true },
      });
      setLocalDraft(null);
      revalidate(getSweepQuery.key);
      setSavedBanner(
        `Saved ${res.totalConfigs.toLocaleString()} rulesets — GPU daemon will hot-reload on the next batch.`,
      );
    } catch (err) {
      setSaveError(err instanceof Error ? err.message : String(err));
    } finally {
      setSaving(false);
    }
  }

  function renderAxisCard(meta: SweepAxisMeta) {
    const selected = () => readAxisValues(draft().axes, meta.key);
    const isDimmed = () =>
      (meta.key === 'sanctuary_mode' && !stats().usesSanctuaryMode) ||
      (meta.key === 'know_how_override' && !stats().usesKnowHow) ||
      (meta.key === 'goal_swap' && !stats().usesGoalSwap) ||
      (meta.key === 'luck' && !stats().usesLuck) ||
      (meta.key === 'creativity_mode' && !stats().usesCreativityMode);

    return (
      <Plate class={cx(styles.axisCard, isDimmed() && styles.isDimmed)}>
        <header class={styles.axisHead}>
          <h3>{meta.label}</h3>
        </header>

        <Show when={isDimmed()}>
          <div class={styles.dimBanner}>
            {meta.key === 'sanctuary_mode'
              ? 'Applies when Sanctuary replaces Know-How, Luck, or Deviance.'
              : meta.key === 'goal_swap'
                ? 'Applies when Void = Optional goal swap.'
                : meta.key === 'luck'
                  ? 'Applies when Sanctuary does not replace Luck.'
                  : meta.key === 'creativity_mode'
                    ? 'Applies when Open Market (2 or 3) is active.'
                    : 'Applies when Know-How remains in the deck.'}
          </div>
        </Show>

        <div class={styles.optGrid}>
          <For each={meta.options}>
            {(opt) => {
              const checked = () => selected().includes(opt.value);
              return (
                <button
                  type="button"
                  role="checkbox"
                  aria-checked={checked() ? 'true' : 'false'}
                  class={cx(styles.optTile, checked() && styles.isChecked)}
                  onClick={() => toggleAxisOption(meta.key, opt.value)}
                >
                  <span class={styles.optCheck} aria-hidden="true">
                    <Show when={checked()}>
                      <Check size={11} strokeWidth={2.4} />
                    </Show>
                  </span>
                  <span class={styles.optLabel}>
                    <Show when={opt.swatch}>{(sw) => <PowerSwatch color={sw()} />}</Show>
                    <span>{opt.label}</span>
                  </span>
                  <span class={`${styles.optHint} mono`}>{opt.hint}</span>
                </button>
              );
            }}
          </For>
        </div>
      </Plate>
    );
  }

  return (
    <PageShell>
      <PageHeader
        title="Progress"
        actions={
          <Badge tone={syncBadge().badgeTone} title={syncBadge().detail}>
            {syncBadge().label}
          </Badge>
        }
      />

      <Plate class={styles.impactBar} aria-label="Live sweep impact summary">
        <div class={styles.impactMain}>
          <div class={styles.impactStat}>
            <span class="eyebrow">Active Permutations</span>
            <div class={`${styles.bigCount} mono`}>
              <strong>{stats().totalConfigs.toLocaleString()}</strong>
              <span class={styles.subCount}>
                rulesets · {stats().totalCells.toLocaleString()} cells
              </span>
              <Show when={gridDeltaBadge()}>
                {(badge) => <Badge tone={badge().tone}>{badge().label}</Badge>}
              </Show>
            </div>
          </div>

          <Show when={status()}>
            {(st) => (
              <div class={`${styles.telemetryInline} mono`}>
                <Cpu size={13} strokeWidth={1.8} />
                <span>
                  Batch #{st().iteration} ·{' '}
                  <strong>
                    {st().measuredConfigs.toLocaleString()}/{st().activeGridSize.toLocaleString()}
                  </strong>{' '}
                  tested · <strong>{Math.round(st().evalsPerSec).toLocaleString()}</strong> evals/s
                  · <strong>{st().totalGames.toLocaleString()}</strong> games
                </span>
              </div>
            )}
          </Show>

          <div class={styles.impactActions}>
            <Button disabled={!isDirty() || saving()} onClick={resetDraft}>
              <RotateCcw size={13} strokeWidth={1.8} />
              <span>Reset</span>
            </Button>
            <Button
              variant="primary"
              disabled={saving() || !isDirty() || stats().validationErrors.length > 0}
              onClick={() => void handleSave()}
            >
              <Save size={13} strokeWidth={1.8} />
              <span>{saving() ? 'Saving…' : 'Save & Apply to GPU'}</span>
            </Button>
          </div>
        </div>

        <Show when={stats().validationErrors.length > 0}>
          <div class={`${styles.alertStrip} ${styles.isBlocked}`}>
            <AlertTriangle size={14} strokeWidth={2} />
            <span>{stats().validationErrors[0]}</span>
          </div>
        </Show>

        <Show when={saveError()}>
          {(err) => (
            <div class={`${styles.alertStrip} ${styles.isBlocked}`}>
              <AlertTriangle size={14} strokeWidth={2} />
              <span>{err()}</span>
            </div>
          )}
        </Show>

        <Show when={savedBanner()}>
          {(msg) => (
            <div class={`${styles.alertStrip} ${styles.isSaved}`}>
              <Check size={14} strokeWidth={2.2} />
              <span>{msg()}</span>
            </div>
          )}
        </Show>
      </Plate>

      <Show when={activeConvergenceLoop() && convergenceOption()}>
        <Plate>
          <PlateHeader
            number="#01"
            title="Search Convergence"
            controls={
              <div class={`${styles.convLegend} mono`}>
                <span class={styles.legendItem}>
                  <i class={`${styles.legendLine} ${styles.isCov}`} />
                  Coverage
                </span>
                <span class={styles.legendItem}>
                  <i class={`${styles.legendLine} ${styles.isComb}`} />
                  Combined
                </span>
                <Show when={convergenceShifts().length > 0}>
                  <span class={styles.legendItem}>
                    <i class={`${styles.legendLine} ${styles.isShift}`} />
                    Grid shift
                  </span>
                </Show>
              </div>
            }
          />
          <div class={styles.chartPad}>
            <EChart
              option={convergenceOption()!}
              height="270px"
              ariaLabel="Search convergence chart showing frontier coverage, combined score, and active grid shifts over rounds"
            />
          </div>
          <Show when={notedConvergenceShifts().length > 0}>
            <ul class={styles.regimeList} aria-label="Active grid regime changes">
              <For each={notedConvergenceShifts()} keyed={(s) => s.iteration}>
                {(s) => (
                  <li class={styles.regimeItem}>
                    <span class={`${styles.regimeRound} mono`}>#{s().iteration}</span>
                    <Badge tone={s().direction === 'narrowed' ? 'caution' : 'accent'}>
                      {s().shortLabel}
                    </Badge>
                    <span class={styles.regimeNote}>{s().eventNote}</span>
                  </li>
                )}
              </For>
            </ul>
          </Show>
        </Plate>
      </Show>

      <For each={AXIS_GROUPS}>
        {(group) => {
          const axesInGroup = () => SWEEP_AXIS_META.filter((m) => m.group === group.key);
          return (
            <section class={styles.groupSection}>
              <div class={styles.groupHead}>
                <span class={`mono ${styles.groupNum}`}>{group.num}</span>
                <h2>{group.title}</h2>
              </div>
              <div class={styles.axisGrid}>
                <For each={axesInGroup()}>{(meta) => renderAxisCard(meta)}</For>
              </div>
            </section>
          );
        }}
      </For>

      <section class={styles.groupSection}>
        <div class={styles.groupHead}>
          <span class={`mono ${styles.groupNum}`}>#06</span>
          <h2>Endgame</h2>
        </div>

        <div class={styles.pacingGrid}>
          <For each={SWEEP_AXIS_META.filter((m) => m.group === 'endgame')}>
            {(meta) => renderAxisCard(meta)}
          </For>

          <Plate class={styles.axisCard}>
            <header class={styles.axisHead}>
              <h3>Point Target Search</h3>
            </header>

            <div class={styles.targetRangeBody}>
              <div class={styles.targetRangeInputs}>
                <label class={styles.rangeField}>
                  <span class="mono">
                    Min ({TARGET_RANGE_MIN_BOUND}–{TARGET_RANGE_MAX_BOUND})
                  </span>
                  <input
                    id="sweep-target-min"
                    name="targetRangeMin"
                    type="number"
                    min={TARGET_RANGE_MIN_BOUND}
                    max={TARGET_RANGE_MAX_BOUND}
                    value={targetRange().min}
                    onInput={(e) => updateTargetRange({ min: Number(e.currentTarget.value) })}
                  />
                </label>

                <label class={styles.rangeField}>
                  <span class="mono">
                    Max ({TARGET_RANGE_MIN_BOUND}–{TARGET_RANGE_MAX_BOUND})
                  </span>
                  <input
                    id="sweep-target-max"
                    name="targetRangeMax"
                    type="number"
                    min={TARGET_RANGE_MIN_BOUND}
                    max={TARGET_RANGE_MAX_BOUND}
                    value={targetRange().max}
                    onInput={(e) => updateTargetRange({ max: Number(e.currentTarget.value) })}
                  />
                </label>

                <label class={styles.rangeField}>
                  <span class="mono">Step</span>
                  <input
                    id="sweep-target-step"
                    name="targetRangeCoarseStep"
                    type="number"
                    min={1}
                    max={10}
                    value={targetRange().coarseStep}
                    onInput={(e) =>
                      updateTargetRange({ coarseStep: Number(e.currentTarget.value) })
                    }
                  />
                </label>
              </div>

              <div class={styles.rangeTrackWrap} aria-hidden="true">
                <div class={styles.rangeTrack}>
                  <span
                    class={styles.rangeSpan}
                    style={{
                      left: `${Math.max(0, Math.min(100, ((targetRange().min - TARGET_RANGE_MIN_BOUND) / (TARGET_RANGE_MAX_BOUND - TARGET_RANGE_MIN_BOUND)) * 100))}%`,
                      width: `${Math.max(0, Math.min(100, ((Math.max(targetRange().min, targetRange().max) - targetRange().min) / (TARGET_RANGE_MAX_BOUND - TARGET_RANGE_MIN_BOUND)) * 100))}%`,
                    }}
                  />
                </div>
                <div class={`${styles.rangeTicks} mono`}>
                  <span>{TARGET_RANGE_MIN_BOUND}</span>
                  <span>15</span>
                  <span>25</span>
                  <span>35</span>
                  <span>{TARGET_RANGE_MAX_BOUND}</span>
                </div>
              </div>
            </div>
          </Plate>
        </div>
      </section>

      <section class={styles.groupSection}>
        <div class={styles.groupHead}>
          <span class={`mono ${styles.groupNum}`}>#07</span>
          <h2>Sampler &amp; GPU Budget</h2>
        </div>

        <div class={styles.samplerGrid}>
          <Plate class={styles.axisCard}>
            <div class={styles.samplerRowHead}>
              <h3>Sample Cap per Player Count</h3>
              <span class="mono">
                <strong>{draft().sampler.maxCellN}</strong> games
              </span>
            </div>
            <div class={styles.capRow}>
              <For each={CAP_PRESETS}>
                {(cap) => (
                  <Button
                    active={draft().sampler.maxCellN === cap}
                    onClick={() => {
                      setSavedBanner(null);
                      setDraft((prev) => ({
                        ...prev,
                        sampler: { ...prev.sampler, maxCellN: cap },
                      }));
                    }}
                  >
                    {cap}g
                  </Button>
                )}
              </For>
              <input
                id="sweep-max-cell-n"
                type="number"
                min={12}
                max={360}
                step={6}
                class={styles.smallNum}
                aria-label="Custom sample cap per player count"
                value={draft().sampler.maxCellN}
                onInput={(e) => {
                  const val = Math.max(
                    12,
                    Math.min(360, Math.round(Number(e.currentTarget.value) || 12)),
                  );
                  setSavedBanner(null);
                  setDraft((prev) => ({
                    ...prev,
                    sampler: { ...prev.sampler, maxCellN: val },
                  }));
                }}
              />
            </div>
          </Plate>

          <Plate class={styles.axisCard}>
            <div class={styles.samplerRowHead}>
              <h3>Frontier vs. Uniform Coverage</h3>
              <span class="mono">
                <strong>{Math.round(draft().sampler.frontierAlpha * 100)}%</strong> frontier ·{' '}
                <strong>{Math.round((1 - draft().sampler.frontierAlpha) * 100)}%</strong> uniform
              </span>
            </div>
            <input
              id="sweep-frontier-alpha"
              type="range"
              min={0}
              max={1}
              step={0.05}
              class={styles.slider}
              value={draft().sampler.frontierAlpha}
              onInput={(e) => {
                const val = Number(e.currentTarget.value);
                setSavedBanner(null);
                setDraft((prev) => ({
                  ...prev,
                  sampler: { ...prev.sampler, frontierAlpha: Number(val.toFixed(2)) },
                }));
              }}
            />
          </Plate>

          <Plate class={styles.axisCard}>
            <div class={styles.samplerRowHead}>
              <h3>Open Table vs. Play Mats Share</h3>
              <span class="mono">
                {boardWeights()
                  .map((w) => `${formatCompactAxisValue('board', w.board)} ${Math.round(w.pct)}%`)
                  .join(' · ')}
              </span>
            </div>
            <input
              id="sweep-open-weight"
              type="range"
              min={0.1}
              max={0.9}
              step={0.02}
              class={styles.slider}
              disabled={!draft().axes.board.includes('open') || draft().axes.board.length <= 1}
              value={draft().sampler.openWeight}
              onInput={(e) => {
                const val = Number(e.currentTarget.value);
                setSavedBanner(null);
                setDraft((prev) => ({
                  ...prev,
                  sampler: { ...prev.sampler, openWeight: Number(val.toFixed(2)) },
                }));
              }}
            />
          </Plate>
        </div>
      </section>
    </PageShell>
  );
}
