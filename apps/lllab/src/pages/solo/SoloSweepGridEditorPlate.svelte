<script lang="ts">
  import Check from '@lucide/svelte/icons/check';
  import { formatOptionPerfTooltip, type SoloOptionPerfMap } from '~/lib/domain/optionPerfSchemas';
  import type {
    SoloSweepConfig,
    SoloSweepStats,
    SoloWave6ModeMeta,
    SoloWave6SpaceMeta,
  } from '~/lib/domain/soloTunerSchemas';
  import { Badge, Button, Plate, Select } from '~/ui';
  import styles from '../ProgressPage.module.css';
  import OptionPerfChip from '../progress/OptionPerfChip.svelte';

  const SCREEN_BUDGET_PRESETS = [6, 12, 18, 24] as const;
  const PROMOTE_BUDGET_PRESETS = [2, 4, 6, 8] as const;
  const MAX_CELL_GAMES_PRESETS = [0, 768, 1536, 3072, 6144] as const;

  interface Props {
    readonly draft: SoloSweepConfig;
    readonly spaceMeta: SoloWave6SpaceMeta;
    readonly stats: SoloSweepStats;
    readonly optionPerformance?: SoloOptionPerfMap;
    readonly disabled?: boolean;
    readonly onToggleMode: (modeId: string) => void;
    readonly onToggleAxisOption: (modeId: string, axisName: string, value: string) => void;
    readonly onUpdateSampler: (patch: Partial<SoloSweepConfig['sampler']>) => void;
    readonly onUpdateMaxCellGames?: (value: number | undefined) => void;
  }

  let {
    draft,
    spaceMeta,
    stats,
    optionPerformance = {},
    disabled = false,
    onToggleMode,
    onToggleAxisOption,
    onUpdateSampler,
    onUpdateMaxCellGames,
  }: Props = $props();

  const maxCellPresetValues = $derived.by(() => {
    const cur = draft.maxCellGames;
    if (cur === undefined || MAX_CELL_GAMES_PRESETS.some((p) => p === cur)) {
      return MAX_CELL_GAMES_PRESETS;
    }
    return [...MAX_CELL_GAMES_PRESETS, cur].toSorted((a, b) => a - b);
  });

  const hasOptionPerf = $derived(
    Object.values(optionPerformance).some((axes) => Object.keys(axes).length > 0),
  );
</script>

{#snippet modeSection(
  mode: SoloWave6ModeMeta,
  activeCells: number,
  isEnabled: boolean,
  showPerfLegend: boolean,
)}
  {const modePerf = $derived(optionPerformance[mode.modeId])}
  <section class={styles.groupSection} aria-label={`${mode.label} continuous testing rules`}>
    <div class={styles.groupHead} style="justify-content: space-between;">
      <div style="display: flex; align-items: center; gap: 10px; flex-wrap: wrap;">
        <label
          style="display: inline-flex; align-items: center; gap: 8px; cursor: pointer; font-weight: 600;"
        >
          <input
            type="checkbox"
            role="switch"
            aria-checked={isEnabled ? 'true' : 'false'}
            aria-label={`Enable ${mode.label} in continuous testing`}
            {disabled}
            checked={isEnabled}
            onchange={() => onToggleMode(mode.modeId)}
          />
          <h2 style="margin: 0;">{mode.label}</h2>
        </label>
        <Badge tone={isEnabled ? 'accent' : 'caution'}>
          {isEnabled ? `${activeCells.toLocaleString()} cells` : 'Paused'}
        </Badge>
        <span class="mono" style="font-size: 11px; color: var(--ink-muted);">
          / {mode.totalCoherentCells.toLocaleString()} max
        </span>
      </div>
      {#if showPerfLegend}
        <span class={[styles.perfLegend, 'mono']}>
          ± pts vs family avg (±SE) · hover for peak &amp; P(best)
        </span>
      {:else}
        <span style="font-size: 12px; color: var(--ink-muted);">{mode.shortDescription}</span>
      {/if}
    </div>

    <div class={styles.axisGrid}>
      {#each mode.axes as ax (ax.name)}
        {const familyPerf = $derived(modePerf?.[ax.name])}
        <Plate class={[styles.axisCard, !isEnabled && styles.isDimmed]}>
          <header class={styles.axisHead}>
            <h3>{ax.label}</h3>
            {#if familyPerf && familyPerf.spread >= 0.05}
              <span
                class={[styles.axisSpread, 'mono']}
                title={`Adjusted ${familyPerf.metricLabel} spread between best and worst tested option (${familyPerf.totalMeasured.toLocaleString()} cells)`}
              >
                Δ {familyPerf.spread.toFixed(1)}
              </span>
            {/if}
          </header>
          <div class={styles.optGrid}>
            {#each ax.options as opt (opt.value)}
              {const optPerf = $derived(familyPerf?.options[opt.value])}
              <button
                type="button"
                role="checkbox"
                aria-checked={
                  (draft.modes[mode.modeId]?.[ax.name] ?? []).includes(opt.value) ? 'true' : 'false'
                }
                title={
                  familyPerf && optPerf
                    ? formatOptionPerfTooltip(optPerf, familyPerf, true)
                    : undefined
                }
                {disabled}
                class={[
                  styles.optTile,
                  (draft.modes[mode.modeId]?.[ax.name] ?? []).includes(opt.value) &&
                    styles.isChecked,
                ]}
                onclick={() => onToggleAxisOption(mode.modeId, ax.name, opt.value)}
              >
                <span class={styles.optCheck} aria-hidden="true">
                  {#if (draft.modes[mode.modeId]?.[ax.name] ?? []).includes(opt.value)}
                    <Check size={11} strokeWidth={2.4} />
                  {/if}
                </span>
                <span class={styles.optLabel}><span>{opt.label}</span></span>
                {#if familyPerf && optPerf}
                  <OptionPerfChip
                    entry={optPerf}
                    family={familyPerf}
                    isSolo
                    class={styles.optPerf}
                  />
                {/if}
                <span class={[styles.optHint, 'mono']}>{opt.hint}</span>
              </button>
            {/each}
          </div>
        </Plate>
      {/each}
    </div>
  </section>
{/snippet}

{#each spaceMeta.modes as mode, modeIdx (mode.modeId)}
  {@render modeSection(
    mode,
    stats.modeActiveCells[mode.modeId] ?? 0,
    draft.enabledModes.includes(mode.modeId),
    modeIdx === 0 && hasOptionPerf,
  )}
{/each}

<section class={styles.groupSection} aria-label="Explorer budget and balance">
  <div class={styles.groupHead}>
    <h2>Explorer Budget &amp; Balance</h2>
  </div>

  <div class={styles.samplerGrid}>
    <Plate class={styles.axisCard}>
      <div class={styles.samplerRowHead}>
        <h3>Frontier vs. Uniform Coverage</h3>
        <span class="mono">
          <strong>{Math.round(draft.sampler.frontierAlpha * 100)}%</strong> frontier ·{' '}
          <strong>{Math.round((1 - draft.sampler.frontierAlpha) * 100)}%</strong> uniform
        </span>
      </div>
      <input
        id="solo-sweep-frontier-alpha"
        type="range"
        min={0}
        max={1}
        step={0.05}
        {disabled}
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
        <h3>Screen Batch Size</h3>
        <span class="mono"><strong>{draft.sampler.screenBudget}</strong> cells / batch</span>
      </div>
      <div class={styles.capRow}>
        {#each SCREEN_BUDGET_PRESETS as n (n)}
          <Button
            active={draft.sampler.screenBudget === n}
            {disabled}
            onclick={() => onUpdateSampler({ screenBudget: n })}
          >
            {n}
          </Button>
        {/each}
      </div>
    </Plate>

    <Plate class={styles.axisCard}>
      <div class={styles.samplerRowHead}>
        <h3>Promote Batch Size</h3>
        <span class="mono">
          <strong>{draft.sampler.promoteBudget}</strong> high-fidelity / batch
        </span>
      </div>
      <div class={styles.capRow}>
        {#each PROMOTE_BUDGET_PRESETS as n (n)}
          <Button
            active={draft.sampler.promoteBudget === n}
            {disabled}
            onclick={() => onUpdateSampler({ promoteBudget: n })}
          >
            {n}
          </Button>
        {/each}
      </div>
    </Plate>

    {#if onUpdateMaxCellGames}
      <Plate class={styles.axisCard}>
        <div class={styles.samplerRowHead}>
          <h3>Max Games / Cell</h3>
          <span class="mono">
            {draft.maxCellGames === undefined
              ? 'Runner default'
              : draft.maxCellGames === 0
                ? 'Uncapped'
                : `${draft.maxCellGames.toLocaleString()}g cap`}
          </span>
        </div>
        <Select
          id="solo-sweep-max-cell-games"
          name="maxCellGames"
          aria-label="Maximum games per cell"
          {disabled}
          value={draft.maxCellGames === undefined ? '' : String(draft.maxCellGames)}
          onchange={(e) => {
            const raw = e.currentTarget.value;
            onUpdateMaxCellGames(raw === '' ? undefined : Number(raw));
          }}
        >
          <option value="">Runner default</option>
          {#each maxCellPresetValues as cap (cap)}
            <option value={String(cap)}>
              {cap === 0 ? 'Uncapped (keep doubling)' : `${cap.toLocaleString()} games/cell`}
            </option>
          {/each}
        </Select>
      </Plate>
    {/if}
  </div>
</section>
