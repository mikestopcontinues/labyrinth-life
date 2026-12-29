import { revalidate } from '@solidjs/router';
import { AlertTriangle, ArrowRight, Check, Cpu, RotateCcw, Save } from '@lucide/solid';
import type { EChartsCoreOption } from 'echarts/core';
import { createDeferred, createMemo, createSignal, For, Show, untrack } from 'solid-js';
import { saveSweepConfig } from '~/lib/client/api';
import { getLoopsQuery, getSweepQuery } from '~/lib/client/queries';
import { EChart } from '~/lib/components/EChart';
import { detectConvergenceRegimeShifts } from '~/lib/domain/convergence';
import {
  computeBoardWeightSplit,
  computeSweepStats,
  resolveTargetRange,
  SWEEP_AXIS_META,
  sweepConfigDraftEqual,
  type NonTargetSweepAxisKey,
  type SweepConfig,
} from '~/lib/domain/sweep';
import { paths } from '~/router';
import {
  Badge,
  type BadgeTone,
  Button,
  LinkButton,
  PageHeader,
  PageShell,
  Plate,
  PlateHeader,
} from '~/ui';
import { buildConvergenceChartOption, readAxisValues } from './progress/progressCharts';
import { SweepGridEditorPlate } from './progress/SweepGridEditorPlate';
import styles from './ProgressPage.module.css';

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
    const history = activeConvergenceLoop()?.convergenceHistory;
    if (!history || history.length < 2) return null;
    return buildConvergenceChartOption(history, convergenceShifts());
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

  function updateSampler(patch: Partial<SweepConfig['sampler']>) {
    setSavedBanner(null);
    setDraft((prev) => ({
      ...prev,
      sampler: { ...prev.sampler, ...patch },
    }));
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

  return (
    <PageShell>
      <PageHeader
        title="Multi Progress"
        actions={
          <>
            <LinkButton href={paths.rules()} variant="quiet">
              <span>Multi Rules</span>
              <ArrowRight size={12} strokeWidth={1.8} />
            </LinkButton>
            <Badge tone={syncBadge().badgeTone} title={syncBadge().detail}>
              {syncBadge().label}
            </Badge>
          </>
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

      <SweepGridEditorPlate
        draft={draft()}
        stats={stats()}
        targetRange={targetRange()}
        boardWeights={boardWeights()}
        onToggleAxisOption={toggleAxisOption}
        onUpdateTargetRange={updateTargetRange}
        onUpdateSampler={updateSampler}
      />
    </PageShell>
  );
}
