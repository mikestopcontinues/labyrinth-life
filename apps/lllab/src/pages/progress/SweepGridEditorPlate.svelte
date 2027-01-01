<script lang="ts">
  import Check from '@lucide/svelte/icons/check';
  import { formatOptionPerfTooltip, type MultiOptionPerfMap } from '~/lib/domain/optionPerfSchemas';
  import { formatCompactAxisValue } from '~/lib/domain/ruleset';
  import {
    SWEEP_AXIS_META,
    TARGET_RANGE_MAX_BOUND,
    TARGET_RANGE_MIN_BOUND,
    type computeBoardWeightSplit,
    type computeSweepStats,
    type NonTargetSweepAxisKey,
    type SweepAxisMeta,
    type SweepConfig,
    type TargetRange,
  } from '~/lib/domain/sweep';
  import { Button, Plate, PowerSwatch } from '~/ui';
  import styles from '../ProgressPage.module.css';
  import OptionPerfChip from './OptionPerfChip.svelte';
  import { readAxisValues } from './progressCharts';

  const AXIS_GROUPS: readonly {
    readonly key: SweepAxisMeta['group'];
    readonly title: string;
  }[] = [
    { key: 'turn', title: 'Table & Movement' },
    { key: 'hazards', title: 'Hazards' },
    { key: 'void', title: 'Void Swap' },
    { key: 'powers', title: 'Powers' },
  ];

  const CAP_PRESETS = [36, 60, 120, 180, 240] as const;

  interface Props {
    readonly draft: SweepConfig;
    readonly stats: ReturnType<typeof computeSweepStats>;
    readonly targetRange: TargetRange;
    readonly boardWeights: ReturnType<typeof computeBoardWeightSplit>;
    readonly optionPerformance?: MultiOptionPerfMap;
    readonly onToggleAxisOption: (axis: NonTargetSweepAxisKey, value: string) => void;
    readonly onUpdateTargetRange: (
      patch: Partial<{ min: number; max: number; coarseStep: number }>,
    ) => void;
    readonly onUpdateSampler: (patch: Partial<SweepConfig['sampler']>) => void;
  }

  let {
    draft,
    stats,
    targetRange,
    boardWeights,
    optionPerformance = {},
    onToggleAxisOption,
    onUpdateTargetRange,
    onUpdateSampler,
  }: Props = $props();

  const hasOptionPerf = $derived(Object.keys(optionPerformance).length > 0);

  function isAxisDimmed(key: NonTargetSweepAxisKey): boolean {
    return (
      (key === 'sanctuary_mode' && !stats.usesSanctuaryMode) ||
      (key === 'luck' && !stats.usesLuck) ||
      (key === 'philosophy_mode' && !stats.usesPhilosophy)
    );
  }

  const rangeLeftPct = $derived(
    Math.max(
      0,
      Math.min(
        100,
        ((targetRange.min - TARGET_RANGE_MIN_BOUND) /
          (TARGET_RANGE_MAX_BOUND - TARGET_RANGE_MIN_BOUND)) *
          100,
      ),
    ),
  );

  const rangeWidthPct = $derived(
    Math.max(
      0,
      Math.min(
        100,
        ((Math.max(targetRange.min, targetRange.max) - targetRange.min) /
          (TARGET_RANGE_MAX_BOUND - TARGET_RANGE_MIN_BOUND)) *
          100,
      ),
    ),
  );

  const boardWeightSummary = $derived(
    boardWeights
      .map((w) => `${formatCompactAxisValue('board', w.board)} ${Math.round(w.pct)}%`)
      .join(' · '),
  );
</script>

{#snippet axisCard(meta: SweepAxisMeta)}
  {const familyPerf = $derived(optionPerformance[meta.key])}
  <Plate class={[styles.axisCard, isAxisDimmed(meta.key) && styles.isDimmed]}>
    <header class={styles.axisHead}>
      <h3>{meta.label}</h3>
      {#if familyPerf && familyPerf.spread >= 0.05}
        <span
          class={[styles.axisSpread, 'mono']}
          title={`Adjusted ${familyPerf.metricLabel} spread between best and worst tested option (${familyPerf.totalMeasured.toLocaleString()} configs)`}
        >
          Δ {familyPerf.spread.toFixed(1)}
        </span>
      {/if}
    </header>

    {#if isAxisDimmed(meta.key)}
      <div class={styles.dimBanner}>
        {meta.key === 'sanctuary_mode'
          ? 'Applies when Sanctuary replaces Know-How, Luck, or Philosophy.'
          : meta.key === 'luck'
            ? 'Applies when Sanctuary does not replace Luck.'
            : 'Applies when Sanctuary does not replace Philosophy.'}
      </div>
    {/if}

    <div class={styles.optGrid}>
      {#each meta.options as opt (opt.value)}
        {const optPerf = $derived(familyPerf?.options[opt.value])}
        <button
          type="button"
          role="checkbox"
          aria-checked={readAxisValues(draft.axes, meta.key).includes(opt.value) ? 'true' : 'false'}
          title={
            familyPerf && optPerf ? formatOptionPerfTooltip(optPerf, familyPerf, false) : undefined
          }
          class={[
            styles.optTile,
            readAxisValues(draft.axes, meta.key).includes(opt.value) && styles.isChecked,
          ]}
          onclick={() => onToggleAxisOption(meta.key, opt.value)}
        >
          <span class={styles.optCheck} aria-hidden="true">
            {#if readAxisValues(draft.axes, meta.key).includes(opt.value)}
              <Check size={11} strokeWidth={2.4} />
            {/if}
          </span>
          <span class={styles.optLabel}>
            {#if opt.swatch}
              <PowerSwatch color={opt.swatch} />
            {/if}
            <span>{opt.label}</span>
          </span>
          {#if familyPerf && optPerf}
            <OptionPerfChip entry={optPerf} family={familyPerf} class={styles.optPerf} />
          {/if}
          <span class={[styles.optHint, 'mono']}>{opt.hint}</span>
        </button>
      {/each}
    </div>
  </Plate>
{/snippet}

{#each AXIS_GROUPS as group, groupIdx (group.key)}
  <section class={styles.groupSection}>
    <div class={styles.groupHead}>
      <h2>{group.title}</h2>
      {#if groupIdx === 0 && hasOptionPerf}
        <span class={[styles.perfLegend, 'mono']}>
          ± pts vs family avg · bars = confidence · hover for SE &amp; peak
        </span>
      {/if}
    </div>
    <div class={styles.axisGrid}>
      {#each SWEEP_AXIS_META.filter((m) => m.group === group.key) as meta (meta.key)}
        {@render axisCard(meta)}
      {/each}
    </div>
  </section>
{/each}

<section class={styles.groupSection}>
  <div class={styles.groupHead}>
    <h2>Endgame</h2>
  </div>

  <div class={styles.pacingGrid}>
    {#each SWEEP_AXIS_META.filter((m) => m.group === 'endgame') as meta (meta.key)}
      {@render axisCard(meta)}
    {/each}

    <Plate class={styles.axisCard}>
      <header class={styles.axisHead}>
        <h3>Point Target Search</h3>
      </header>

      <div class={styles.targetRangeBody}>
        <div class={styles.targetRangeInputs}>
          <label class={styles.rangeField}>
            <span class="mono">Min ({TARGET_RANGE_MIN_BOUND}–{TARGET_RANGE_MAX_BOUND})</span>
            <input
              id="sweep-target-min"
              name="targetRangeMin"
              type="number"
              min={TARGET_RANGE_MIN_BOUND}
              max={TARGET_RANGE_MAX_BOUND}
              value={targetRange.min}
              oninput={(e) => onUpdateTargetRange({ min: Number(e.currentTarget.value) })}
            />
          </label>

          <label class={styles.rangeField}>
            <span class="mono">Max ({TARGET_RANGE_MIN_BOUND}–{TARGET_RANGE_MAX_BOUND})</span>
            <input
              id="sweep-target-max"
              name="targetRangeMax"
              type="number"
              min={TARGET_RANGE_MIN_BOUND}
              max={TARGET_RANGE_MAX_BOUND}
              value={targetRange.max}
              oninput={(e) => onUpdateTargetRange({ max: Number(e.currentTarget.value) })}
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
              value={targetRange.coarseStep}
              oninput={(e) => onUpdateTargetRange({ coarseStep: Number(e.currentTarget.value) })}
            />
          </label>
        </div>

        <div class={styles.rangeTrackWrap} aria-hidden="true">
          <div class={styles.rangeTrack}>
            <span
              class={styles.rangeSpan}
              style:left={`${rangeLeftPct}%`}
              style:width={`${rangeWidthPct}%`}
            ></span>
          </div>
          <div class={[styles.rangeTicks, 'mono']}>
            <span>{TARGET_RANGE_MIN_BOUND}</span>
            <span>15</span>
            <span>25</span>
            <span>34</span>
            <span>{TARGET_RANGE_MAX_BOUND}</span>
          </div>
        </div>
      </div>
    </Plate>
  </div>
</section>

<section class={styles.groupSection}>
  <div class={styles.groupHead}>
    <h2>Sampler &amp; GPU Budget</h2>
  </div>

  <div class={styles.samplerGrid}>
    <Plate class={styles.axisCard}>
      <div class={styles.samplerRowHead}>
        <h3>Sample Cap per Player Count</h3>
        <span class="mono"><strong>{draft.sampler.maxCellN}</strong> games</span>
      </div>
      <div class={styles.capRow}>
        {#each CAP_PRESETS as cap (cap)}
          <Button
            active={draft.sampler.maxCellN === cap}
            onclick={() => onUpdateSampler({ maxCellN: cap })}
          >
            {cap}g
          </Button>
        {/each}
        <input
          id="sweep-max-cell-n"
          type="number"
          min={12}
          max={360}
          step={6}
          class={styles.smallNum}
          aria-label="Custom sample cap per player count"
          value={draft.sampler.maxCellN}
          oninput={(e) => {
            const val = Math.max(
              12,
              Math.min(360, Math.round(Number(e.currentTarget.value) || 12)),
            );
            onUpdateSampler({ maxCellN: val });
          }}
        />
      </div>
    </Plate>

    <Plate class={styles.axisCard}>
      <div class={styles.samplerRowHead}>
        <h3>Frontier vs. Uniform Coverage</h3>
        <span class="mono">
          <strong>{Math.round(draft.sampler.frontierAlpha * 100)}%</strong> frontier ·{' '}
          <strong>{Math.round((1 - draft.sampler.frontierAlpha) * 100)}%</strong> uniform
        </span>
      </div>
      <input
        id="sweep-frontier-alpha"
        type="range"
        min={0}
        max={1}
        step={0.05}
        class={styles.slider}
        aria-label="Frontier vs. uniform coverage share"
        value={draft.sampler.frontierAlpha}
        oninput={(e) => {
          const val = Number(e.currentTarget.value);
          onUpdateSampler({ frontierAlpha: Number(val.toFixed(2)) });
        }}
      />
    </Plate>

    <Plate class={styles.axisCard}>
      <div class={styles.samplerRowHead}>
        <h3>Open Table vs. Play Mats Share</h3>
        <span class="mono">{boardWeightSummary}</span>
      </div>
      <input
        id="sweep-open-weight"
        type="range"
        min={0.1}
        max={0.9}
        step={0.02}
        class={styles.slider}
        aria-label="Open Table vs. Play Mats share"
        disabled={!draft.axes.board.includes('open') || draft.axes.board.length <= 1}
        value={draft.sampler.openWeight}
        oninput={(e) => {
          const val = Number(e.currentTarget.value);
          onUpdateSampler({ openWeight: Number(val.toFixed(2)) });
        }}
      />
    </Plate>
  </div>
</section>
