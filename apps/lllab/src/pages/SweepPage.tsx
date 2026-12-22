import * as Collapsible from '@kobalte/core/collapsible';
import { revalidate } from '@solidjs/router';
import {
  AlertTriangle,
  Check,
  ChevronRight,
  Cpu,
  Plus,
  RotateCcw,
  Save,
  Trash2,
} from '@lucide/solid';
import {
  createDeferred,
  createEffect,
  createMemo,
  createSignal,
  For,
  Show,
  untrack,
} from 'solid-js';
import { cx } from '~/lib/client/cx';
import { getSweepQuery } from '~/lib/client/queries';
import { PlateHeader } from '~/lib/components/PlateHeader';
import { formatCompactAxisValue } from '~/lib/domain/ruleset';
import {
  BUILTIN_LADDER_IDS,
  computeBoardWeightSplit,
  computeSweepStats,
  DEFAULT_SWEEP_CONFIG,
  estimateCoverageTimeline,
  makeCustomLadder,
  SWEEP_AXIS_META,
  SWEEP_PRESETS,
  sweepConfigDraftEqual,
  type NonTargetSweepAxisKey,
  type SweepAxisMeta,
  type SweepConfig,
} from '~/lib/domain/sweep';
import { saveSweepConfig } from '~/lib/server/rpc';
import styles from './SweepPage.module.css';

const AXIS_GROUPS: readonly {
  readonly key: SweepAxisMeta['group'];
  readonly num: string;
  readonly title: string;
  readonly caption: string;
}[] = [
  {
    key: 'structure',
    num: '#01',
    title: 'Board & Turn Structure',
    caption: 'Choose which physical boards and turn-order rules stay in the search grid.',
  },
  {
    key: 'hazards',
    num: '#02',
    title: 'Hazards, Voids & Movement',
    caption: 'Toggle penalty profiles, Void goal rules, and wall/Void bounce behavior.',
  },
  {
    key: 'powers',
    num: '#03',
    title: 'Power Variants',
    caption: 'Select Luck, Sanctuary, Know-How, and Command rules to keep testing.',
  },
];

const CAP_PRESETS = [36, 60, 120, 180, 240] as const;

export default function SweepPage() {
  const data = createDeferred(() => getSweepQuery());

  const [draft, setDraft] = createSignal<SweepConfig>(DEFAULT_SWEEP_CONFIG);
  const [initialized, setInitialized] = createSignal(false);
  const [saving, setSaving] = createSignal(false);
  const [saveError, setSaveError] = createSignal<string | null>(null);
  const [savedBanner, setSavedBanner] = createSignal<string | null>(null);
  const [samplerOpen, setSamplerOpen] = createSignal(false);

  // Custom target ladder inputs
  const [t2, setT2] = createSignal(24);
  const [t3, setT3] = createSignal(20);
  const [t4, setT4] = createSignal(18);
  const [t5, setT5] = createSignal(16);
  const [t6, setT6] = createSignal(15);
  const [customNote, setCustomNote] = createSignal('');

  const serverConfig = createMemo(() => data().config);
  const status = createMemo(() => data().status);

  const isDirty = createMemo(() => {
    if (!initialized()) return false;
    return !sweepConfigDraftEqual(draft(), serverConfig());
  });

  // Seed draft from disk once, and keep synced with disk whenever user has no unsaved edits.
  createEffect(
    () => serverConfig(),
    (cfg) => {
      if (untrack(() => !initialized() || !isDirty())) {
        setDraft(structuredClone(cfg));
        setInitialized(true);
      }
    },
  );

  const stats = createMemo(() => computeSweepStats(draft()));
  const timeline = createMemo(() =>
    estimateCoverageTimeline(
      stats().totalConfigs,
      draft().sampler.maxCellN,
      status()?.gamesPerSec ?? null,
    ),
  );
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
    label: string;
    detail: string;
  }>(() => {
    if (isDirty()) {
      return {
        tone: 'dirty',
        label: 'Unsaved edits',
        detail: 'Click Save & Apply to send this grid to the GPU daemon.',
      };
    }
    const st = status();
    if (!st) {
      return {
        tone: 'idle',
        label: 'Config saved',
        detail: 'Waiting for GPU daemon telemetry (sweep-status.json).',
      };
    }
    if (st.status === 'error') {
      return {
        tone: 'error',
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
        label: 'Pending next batch (~3–6m)',
        detail: `Saved config will hot-reload automatically at the end of batch #${st.iteration}.`,
      };
    }
    return {
      tone: 'live',
      label: st.status === 'running' ? 'Live on GPU' : `GPU ${st.status}`,
      detail: st.lastBatchSummary,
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
        [axis]: updater(prev.axes[axis]),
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

  function setAxisValues(axis: NonTargetSweepAxisKey, values: readonly string[]) {
    updateAxes(axis, () => [...values]);
  }

  function toggleLadder(ladderId: string) {
    setSavedBanner(null);
    setSaveError(null);
    setDraft((prev) => {
      const cur = prev.axes.target_ladders;
      const next = cur.includes(ladderId)
        ? cur.filter((id) => id !== ladderId)
        : [...cur, ladderId];
      return {
        ...prev,
        axes: { ...prev.axes, target_ladders: next },
      };
    });
  }

  function handleAddCustomLadder(ev: SubmitEvent) {
    ev.preventDefault();
    const ladder = makeCustomLadder(
      { '2': t2(), '3': t3(), '4': t4(), '5': t5(), '6': t6() },
      customNote(),
    );
    setSavedBanner(null);
    setSaveError(null);
    setDraft((prev) => {
      const exists = prev.targetLadders.some((l) => l.id === ladder.id);
      const nextLadders = exists ? prev.targetLadders : [...prev.targetLadders, ladder];
      const nextSelected = prev.axes.target_ladders.includes(ladder.id)
        ? prev.axes.target_ladders
        : [...prev.axes.target_ladders, ladder.id];
      return {
        ...prev,
        targetLadders: nextLadders,
        axes: { ...prev.axes, target_ladders: nextSelected },
      };
    });
    setCustomNote('');
  }

  function removeCustomLadder(ladderId: string) {
    if (BUILTIN_LADDER_IDS.has(ladderId)) return;
    setSavedBanner(null);
    setSaveError(null);
    setDraft((prev) => ({
      ...prev,
      targetLadders: prev.targetLadders.filter((l) => l.id !== ladderId),
      axes: {
        ...prev.axes,
        target_ladders: prev.axes.target_ladders.filter((id) => id !== ladderId),
      },
    }));
  }

  function applyPreset(presetId: string) {
    const preset = SWEEP_PRESETS.find((p) => p.id === presetId);
    if (!preset) return;
    setSavedBanner(null);
    setSaveError(null);
    setDraft((prev) => preset.apply(prev));
  }

  function resetDraft() {
    setSavedBanner(null);
    setSaveError(null);
    setDraft(structuredClone(serverConfig()));
  }

  async function handleSave() {
    if (saving() || stats().validationErrors.length > 0) return;
    setSaving(true);
    setSaveError(null);
    setSavedBanner(null);
    try {
      const res = await saveSweepConfig(draft());
      setDraft(structuredClone(res.config));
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
    const selected = () => draft().axes[meta.key] as readonly string[];
    const isDimmed = () =>
      (meta.key === 'sanctuary_mode' && !stats().usesSanctuaryMode) ||
      (meta.key === 'know_how_override' && !stats().usesKnowHow);

    return (
      <article class={cx('plate', styles.axisCard, isDimmed() && styles.isDimmed)}>
        <header class={styles.axisHead}>
          <div class={styles.axisTitleRow}>
            <h3>{meta.label}</h3>
            <span class={`mono ${styles.axisCount}`}>
              {selected().length} / {meta.options.length}
            </span>
          </div>
          <p class={styles.axisDesc}>{meta.description}</p>
          <div class={styles.axisQuick}>
            <button
              type="button"
              class={styles.miniBtn}
              onClick={() =>
                setAxisValues(
                  meta.key,
                  meta.options.map((o) => o.value),
                )
              }
            >
              All
            </button>
            <button
              type="button"
              class={styles.miniBtn}
              onClick={() => setAxisValues(meta.key, meta.coreValues)}
            >
              Core
            </button>
            <button
              type="button"
              class={styles.miniBtn}
              onClick={() => setAxisValues(meta.key, [selected()[0] ?? meta.options[0]!.value])}
            >
              Only 1
            </button>
          </div>
        </header>

        <Show when={isDimmed()}>
          <div class={styles.dimBanner}>
            {meta.key === 'sanctuary_mode'
              ? 'Inactive while Sanctuary Slot only includes None — applies when Sanctuary replaces Know-How or Deviance.'
              : 'Inactive while Sanctuary replaces Know-How exclusively — applies when None or Deviance is selected.'}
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
                  <span class={styles.optText}>
                    <span class={styles.optLabel}>
                      <Show when={opt.swatch}>
                        {(sw) => <i class="power-swatch" style={{ background: sw() }} />}
                      </Show>
                      <span>{opt.label}</span>
                    </span>
                    <span class={`${styles.optHint} mono`}>{opt.hint}</span>
                  </span>
                </button>
              );
            }}
          </For>
        </div>

        <Show when={meta.key === 'void_rule'}>
          <div class={styles.coherenceBox}>
            <label class={styles.coherenceToggle}>
              <input
                id="sweep-require-coherent"
                name="requireCoherent"
                type="checkbox"
                checked={draft().constraints.requireCoherent}
                onChange={(e) => {
                  const next = e.currentTarget.checked;
                  setSavedBanner(null);
                  setSaveError(null);
                  setDraft((prev) => ({
                    ...prev,
                    constraints: { ...prev.constraints, requireCoherent: next },
                  }));
                }}
              />
              <span>
                <strong>Auto-exclude invalid 0-pt Void + optional swap combos</strong>
                <span class={`mono ${styles.coherenceNote}`}>
                  {stats().excludedIncoherentPairs > 0
                    ? `skipping ${stats().excludedIncoherentPairs} invalid pair${stats().excludedIncoherentPairs === 1 ? '' : 's'}`
                    : '0 skipped under current hazard picks'}
                </span>
              </span>
            </label>
          </div>
        </Show>
      </article>
    );
  }

  return (
    <div class={styles.sweepPage}>
      <header class={styles.pageHead}>
        <div class={styles.headLeft}>
          <h1 class={styles.pageTitle}>Sweep Designer</h1>
          <span
            class={cx(
              'mark-tag',
              syncBadge().tone === 'live' && 'mark-tag-select',
              (syncBadge().tone === 'pending' ||
                syncBadge().tone === 'dirty' ||
                syncBadge().tone === 'error') &&
                'mark-tag-caution',
            )}
            title={syncBadge().detail}
          >
            {syncBadge().label}
          </span>
        </div>

        <div class={styles.presetRow}>
          <span class="eyebrow">Presets</span>
          <For each={SWEEP_PRESETS}>
            {(p) => (
              <button
                type="button"
                class="btn"
                title={p.description}
                onClick={() => applyPreset(p.id)}
              >
                {p.label}
              </button>
            )}
          </For>
        </div>
      </header>

      <section class={`plate ${styles.impactBar}`} aria-label="Live sweep impact summary">
        <div class={styles.impactMain}>
          <div class={styles.impactStat}>
            <span class="eyebrow">Active Permutations</span>
            <div class={`${styles.bigCount} mono`}>
              <strong>{stats().totalConfigs.toLocaleString()}</strong>
              <span class={styles.subCount}>
                rulesets · {stats().totalCells.toLocaleString()} player-count cells
              </span>
              <Show when={gridDelta() !== null}>
                <span
                  class={cx(
                    'mark-tag',
                    gridDelta() === 0
                      ? ''
                      : gridDelta()! > 0
                        ? 'mark-tag-caution'
                        : 'mark-tag-select',
                  )}
                >
                  {gridDelta() === 0
                    ? 'Matches GPU'
                    : `${gridDelta()! > 0 ? '+' : '−'}${Math.abs(gridDelta()!).toLocaleString()} vs GPU (${runningGridSize()!.toLocaleString()})`}
                </span>
              </Show>
            </div>
          </div>

          <div class={styles.timelineGroup}>
            <span class="eyebrow">
              Estimated Coverage ({timeline().gamesPerSec.toFixed(1)} games/s
              {timeline().usingFallbackRate ? ' est.' : ' live'})
            </span>
            <div class={`${styles.timelineCells} mono`}>
              <span title="12 paired games per player count across every ruleset">
                Rough (12g): <strong>{timeline().roughMap}</strong>
              </span>
              <span title="36 paired games per player count across every ruleset">
                Solid (36g): <strong>{timeline().solidConf}</strong>
              </span>
              <span title={`Full cap (${draft().sampler.maxCellN} games per player count)`}>
                Cap ({draft().sampler.maxCellN}g): <strong>{timeline().fullCap}</strong>
              </span>
            </div>
          </div>

          <div class={styles.impactActions}>
            <button
              type="button"
              class="btn"
              disabled={!isDirty() || saving()}
              onClick={resetDraft}
            >
              <RotateCcw size={13} strokeWidth={1.8} />
              <span>Reset</span>
            </button>
            <button
              type="button"
              class="btn btn-active"
              disabled={saving() || !isDirty() || stats().validationErrors.length > 0}
              onClick={() => void handleSave()}
            >
              <Save size={13} strokeWidth={1.8} />
              <span>{saving() ? 'Saving…' : 'Save & Apply to GPU'}</span>
            </button>
          </div>
        </div>

        <Show when={status()}>
          {(st) => (
            <div class={`${styles.telemetryRow} mono`}>
              <Cpu size={13} strokeWidth={1.8} />
              <span>
                GPU Batch #{st().iteration} ·{' '}
                <strong>
                  {st().measuredConfigs.toLocaleString()}/{st().activeGridSize.toLocaleString()}
                </strong>{' '}
                rulesets tested · <strong>{Math.round(st().evalsPerSec).toLocaleString()}</strong>{' '}
                evals/s · <strong>{st().totalGames.toLocaleString()}</strong> games (
                {st().walCellCount.toLocaleString()} cached cells)
              </span>
            </div>
          )}
        </Show>

        <Show when={stats().guardrail !== 'ok'}>
          <div
            class={cx(
              styles.alertStrip,
              stats().guardrail === 'massive'
                ? styles.isSaved
                : stats().guardrail === 'heavy'
                  ? styles.isHeavy
                  : styles.isCaution,
            )}
          >
            <AlertTriangle size={14} strokeWidth={2} />
            <span>
              {stats().guardrail === 'massive'
                ? `Lazy Bayesian Surrogate mode active — explores ${stats().totalConfigs.toLocaleString()} permutations in O(1) memory without full-grid enumeration. GPU timeline shows full-coverage estimates; frontier sampling focuses on top contenders first.`
                : stats().guardrail === 'heavy'
                  ? `Large grid (>15,000 rulesets): full uniform coverage will take longer; frontier-weighted sampling will still prioritize promising rulesets first.`
                  : `Broad grid (>5,000 rulesets): expect rough map coverage in ~${timeline().roughMap}.`}
            </span>
          </div>
        </Show>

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

        <p class={styles.walNote}>
          Turning options off never deletes already-simulated games — the log keeps every completed
          cell and reuses it automatically if you re-enable that option later.
        </p>
      </section>

      <For each={AXIS_GROUPS}>
        {(group) => {
          const axesInGroup = () => SWEEP_AXIS_META.filter((m) => m.group === group.key);
          return (
            <section class={styles.groupSection}>
              <div class={styles.groupHead}>
                <span class={`mono ${styles.groupNum}`}>{group.num}</span>
                <h2>{group.title}</h2>
                <span class={styles.groupCap}>{group.caption}</span>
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
          <span class={`mono ${styles.groupNum}`}>#04</span>
          <h2>Pacing &amp; Point Targets</h2>
          <span class={styles.groupCap}>
            Select empty-deck rules and fixed or auto-scaled 2P–6P winning point curves.
          </span>
        </div>

        <div class={styles.pacingGrid}>
          {renderAxisCard(SWEEP_AXIS_META.find((m) => m.key === 'deck_exhaustion')!)}

          <article class={`plate ${styles.axisCard}`}>
            <header class={styles.axisHead}>
              <div class={styles.axisTitleRow}>
                <h3>Point Target Ladders (2P / 3P / 4P / 5P / 6P)</h3>
                <span class={`mono ${styles.axisCount}`}>
                  {draft().axes.target_ladders.length} / {draft().targetLadders.length}
                </span>
              </div>
              <p class={styles.axisDesc}>
                Winning score targets across player counts. Check any built-in curves or add custom
                5-number ladders below.
              </p>
              <div class={styles.axisQuick}>
                <button
                  type="button"
                  class={styles.miniBtn}
                  onClick={() => {
                    setSavedBanner(null);
                    setDraft((prev) => ({
                      ...prev,
                      axes: {
                        ...prev.axes,
                        target_ladders: prev.targetLadders.map((l) => l.id),
                      },
                    }));
                  }}
                >
                  All
                </button>
                <button
                  type="button"
                  class={styles.miniBtn}
                  onClick={() => {
                    setSavedBanner(null);
                    setDraft((prev) => ({
                      ...prev,
                      axes: {
                        ...prev.axes,
                        target_ladders: ['2p24-3p20-4p18-5p16-6p15'],
                      },
                    }));
                  }}
                >
                  Core (v9 base)
                </button>
              </div>
            </header>

            <div class={styles.ladderList}>
              <For each={draft().targetLadders}>
                {(ladder) => {
                  const checked = () => draft().axes.target_ladders.includes(ladder.id);
                  const isCustom = !BUILTIN_LADDER_IDS.has(ladder.id);
                  return (
                    <div class={cx(styles.ladderRow, checked() && styles.isChecked)}>
                      <button
                        type="button"
                        role="checkbox"
                        aria-checked={checked() ? 'true' : 'false'}
                        class={styles.ladderToggle}
                        onClick={() => toggleLadder(ladder.id)}
                      >
                        <span class={styles.optCheck} aria-hidden="true">
                          <Show when={checked()}>
                            <Check size={11} strokeWidth={2.4} />
                          </Show>
                        </span>
                        <span class={styles.ladderInfo}>
                          <strong>{ladder.label}</strong>
                          <span class={`mono ${styles.optHint}`}>
                            {ladder.mode === 'fixed'
                              ? ladder.id
                              : `auto (${ladder.autoOffset ?? 0})`}
                          </span>
                        </span>
                      </button>
                      <Show when={isCustom}>
                        <button
                          type="button"
                          class={styles.delLadderBtn}
                          aria-label={`Remove custom ladder ${ladder.label}`}
                          title="Remove custom ladder"
                          onClick={() => removeCustomLadder(ladder.id)}
                        >
                          <Trash2 size={13} strokeWidth={1.8} />
                        </button>
                      </Show>
                    </div>
                  );
                }}
              </For>
            </div>

            <form class={styles.customForm} onSubmit={handleAddCustomLadder}>
              <span class="eyebrow">Add custom 2P–6P ladder (7–36 pts)</span>
              <div class={styles.customInputs}>
                <label class={styles.numField}>
                  <span class="mono">2P</span>
                  <input
                    type="number"
                    min={7}
                    max={36}
                    value={t2()}
                    onInput={(e) => setT2(Number(e.currentTarget.value))}
                  />
                </label>
                <label class={styles.numField}>
                  <span class="mono">3P</span>
                  <input
                    type="number"
                    min={7}
                    max={36}
                    value={t3()}
                    onInput={(e) => setT3(Number(e.currentTarget.value))}
                  />
                </label>
                <label class={styles.numField}>
                  <span class="mono">4P</span>
                  <input
                    type="number"
                    min={7}
                    max={36}
                    value={t4()}
                    onInput={(e) => setT4(Number(e.currentTarget.value))}
                  />
                </label>
                <label class={styles.numField}>
                  <span class="mono">5P</span>
                  <input
                    type="number"
                    min={7}
                    max={36}
                    value={t5()}
                    onInput={(e) => setT5(Number(e.currentTarget.value))}
                  />
                </label>
                <label class={styles.numField}>
                  <span class="mono">6P</span>
                  <input
                    type="number"
                    min={7}
                    max={36}
                    value={t6()}
                    onInput={(e) => setT6(Number(e.currentTarget.value))}
                  />
                </label>
                <input
                  type="text"
                  class={styles.noteInput}
                  placeholder="Optional note (e.g. tight endgame)"
                  value={customNote()}
                  onInput={(e) => setCustomNote(e.currentTarget.value)}
                />
                <button type="submit" class="btn btn-active">
                  <Plus size={13} strokeWidth={2} />
                  <span>Add ladder</span>
                </button>
              </div>
            </form>
          </article>
        </div>
      </section>

      <section class="plate">
        <Collapsible.Root open={samplerOpen()} onOpenChange={setSamplerOpen}>
          <Collapsible.Trigger class={styles.samplerTrigger}>
            <div class={styles.samplerHeadLeft}>
              <ChevronRight
                size={14}
                strokeWidth={2}
                class={cx(styles.chev, samplerOpen() && styles.isOpen)}
              />
              <PlateHeader
                number="#05"
                title="Sampler & GPU Budget"
                caption={`Cap ${draft().sampler.maxCellN} games/count · ${Math.round(draft().sampler.frontierAlpha * 100)}% frontier / ${Math.round((1 - draft().sampler.frontierAlpha) * 100)}% uniform · ${draft().sampler.batchGames.toLocaleString()} games/batch`}
              />
            </div>
          </Collapsible.Trigger>

          <Collapsible.Content class={styles.samplerBody}>
            <div class={styles.samplerGrid}>
              <div class={styles.samplerCard}>
                <div class={styles.samplerRowHead}>
                  <span class="eyebrow">Sample Cap per Player Count</span>
                  <span class="mono">
                    <strong>{draft().sampler.maxCellN}</strong> games max
                  </span>
                </div>
                <p class={styles.axisDesc}>
                  Stops sampling a ruleset once every player count hits this cap so GPU time shifts
                  to untested areas.
                </p>
                <div class={styles.capRow}>
                  <For each={CAP_PRESETS}>
                    {(cap) => (
                      <button
                        type="button"
                        class={cx('btn', draft().sampler.maxCellN === cap && 'btn-active')}
                        onClick={() => {
                          setSavedBanner(null);
                          setDraft((prev) => ({
                            ...prev,
                            sampler: { ...prev.sampler, maxCellN: cap },
                          }));
                        }}
                      >
                        {cap}g
                      </button>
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
              </div>

              <div class={styles.samplerCard}>
                <div class={styles.samplerRowHead}>
                  <span class="eyebrow">Frontier Focus vs. Uniform Coverage</span>
                  <span class="mono">
                    <strong>{Math.round(draft().sampler.frontierAlpha * 100)}%</strong> frontier ·{' '}
                    <strong>{Math.round((1 - draft().sampler.frontierAlpha) * 100)}%</strong>{' '}
                    uniform
                  </span>
                </div>
                <p class={styles.axisDesc}>
                  0% spreads games evenly across every ruleset; 100% concentrates on top trade-offs.
                </p>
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
              </div>

              <div class={styles.samplerCard}>
                <div class={styles.samplerRowHead}>
                  <span class="eyebrow">Open Table vs. Play Mats Share</span>
                  <span class="mono">
                    {boardWeights()
                      .map(
                        (w) => `${formatCompactAxisValue('board', w.board)} ${Math.round(w.pct)}%`,
                      )
                      .join(' · ')}
                  </span>
                </div>
                <p class={styles.axisDesc}>
                  GPU budget share reserved for Open Table when both Open Table and Play Mats are
                  active (remaining share splits evenly across active Play Mats).
                </p>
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
              </div>

              <div class={styles.samplerCard}>
                <div class={styles.samplerRowHead}>
                  <span class="eyebrow">Batch Size</span>
                  <span class="mono">
                    <strong>{draft().sampler.batchGames.toLocaleString()}</strong> games / batch
                  </span>
                </div>
                <p class={styles.axisDesc}>
                  Games simulated before each atomic save &amp; hot-reload check (600–3,600).
                </p>
                <input
                  id="sweep-batch-games"
                  type="range"
                  min={600}
                  max={3600}
                  step={100}
                  class={styles.slider}
                  value={draft().sampler.batchGames}
                  onInput={(e) => {
                    const val = Number(e.currentTarget.value);
                    setSavedBanner(null);
                    setDraft((prev) => ({
                      ...prev,
                      sampler: { ...prev.sampler, batchGames: val },
                    }));
                  }}
                />
              </div>
            </div>
          </Collapsible.Content>
        </Collapsible.Root>
      </section>
    </div>
  );
}
