<script lang="ts">
  import Check from '@lucide/svelte/icons/check';
  import type {
    SoloSweepConfig,
    SoloSweepStats,
    SoloWave6ModeMeta,
    SoloWave6SpaceMeta,
  } from '~/lib/domain/soloTunerSchemas';
  import { Badge, Button, Plate } from '~/ui';
  import styles from '../ProgressPage.module.css';

  const SCREEN_BUDGET_PRESETS = [6, 12, 18, 24] as const;
  const PROMOTE_BUDGET_PRESETS = [2, 4, 6, 8] as const;

  interface Props {
    readonly draft: SoloSweepConfig;
    readonly spaceMeta: SoloWave6SpaceMeta;
    readonly stats: SoloSweepStats;
    readonly disabled?: boolean;
    readonly onToggleMode: (modeId: string) => void;
    readonly onToggleAxisOption: (modeId: string, axisName: string, value: string) => void;
    readonly onUpdateSampler: (patch: Partial<SoloSweepConfig['sampler']>) => void;
  }

  let {
    draft,
    spaceMeta,
    stats,
    disabled = false,
    onToggleMode,
    onToggleAxisOption,
    onUpdateSampler,
  }: Props = $props();
</script>

{#snippet modeSection(mode: SoloWave6ModeMeta, activeCells: number, isEnabled: boolean)}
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
      <span style="font-size: 12px; color: var(--ink-muted);">{mode.shortDescription}</span>
    </div>

    <div class={styles.axisGrid}>
      {#each mode.axes as ax (ax.name)}
        <Plate class={[styles.axisCard, !isEnabled && styles.isDimmed]}>
          <header class={styles.axisHead}>
            <h3>{ax.label}</h3>
          </header>
          <div class={styles.optGrid}>
            {#each ax.options as opt (opt.value)}
              <button
                type="button"
                role="checkbox"
                aria-checked={
                  (draft.modes[mode.modeId]?.[ax.name] ?? []).includes(opt.value) ? 'true' : 'false'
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
                <span class={[styles.optHint, 'mono']}>{opt.hint}</span>
              </button>
            {/each}
          </div>
        </Plate>
      {/each}
    </div>
  </section>
{/snippet}

{#each spaceMeta.modes as mode (mode.modeId)}
  {@render modeSection(
    mode,
    stats.modeActiveCells[mode.modeId] ?? 0,
    draft.enabledModes.includes(mode.modeId),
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
  </div>
</section>
