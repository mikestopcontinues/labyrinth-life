<script lang="ts">
  import ChevronDown from '@lucide/svelte/icons/chevron-down';
  import { Popover } from 'bits-ui';
  import styles from '~/lib/components/RulesetSentence.module.css';
  import { formatSoloSigned2 } from '~/lib/domain/soloCharts';
  import type { SoloTunerAxis, SoloTunerOption } from '~/lib/domain/soloTunerSchemas';
  import { LowConfMark } from '~/ui/svelte';
  import type { SoloTunerMetric } from './soloTunerTypes';

  interface Props {
    readonly axis: SoloTunerAxis;
    readonly metric: SoloTunerMetric;
    readonly onSelectOption: (axisName: string, opt: SoloTunerOption) => void;
  }

  let { axis, metric, onSelectOption }: Props = $props();

  let open = $state(false);

  function fidelityLabel(fidelity: 'high' | 'screen' | 'surrogate' | undefined): string {
    if (fidelity === 'high') return 'High';
    if (fidelity === 'screen') return 'Screen';
    return 'Est';
  }

  const currentOpt = $derived(axis.options.find((o) => o.value === axis.currentValue));
  const displayLabel = $derived(currentOpt?.label ?? axis.currentValue);
  const isOffGrid = $derived(
    currentOpt !== undefined && currentOpt.coherent && !currentOpt.activeInSweep,
  );

  const optionViews = $derived(
    axis.options.map((opt) => {
      const isSurr = opt.fidelity === 'surrogate';
      const delta =
        metric === 'soloBgg' ? (opt.deltaSoloBgg ?? null) : (opt.deltaSoloScore ?? null);
      const sd = metric === 'soloBgg' ? opt.soloBggSd : opt.soloScoreSd;
      const good = delta !== null && delta > 0.005;
      const bad = delta !== null && delta < -0.005;
      const tooltip = isSurr
        ? `Predicted from similar rulesets (0g tested yet, ±${(sd ?? 0).toFixed(metric === 'soloBgg' ? 2 : 1)} SD)`
        : opt.hint;
      return { opt, isSurr, delta, sd, good, bad, tooltip };
    }),
  );
</script>

<Popover.Root bind:open>
  <Popover.Trigger
    class={[styles.clauseBtn, isOffGrid && styles.clauseBtnOverridden].filter(Boolean).join(' ')}
    aria-label={`${axis.label}: ${displayLabel}`}
    title={`${axis.label} — ${axis.description}`}
  >
    <span>{displayLabel}</span>
    <ChevronDown size={11} strokeWidth={1.9} aria-hidden="true" />
  </Popover.Trigger>
  <Popover.Portal>
    <Popover.Content class="ll-popover" side="bottom" align="start" sideOffset={6}>
      <div class={styles.popHead}>
        <span class="eyebrow">{axis.label}</span>
        <span class={styles.popDesc}>{axis.description}</span>
      </div>
      <div class={styles.popList}>
        {#each optionViews as entry (entry.opt.value)}
          {#if entry.opt.coherent}
            <button
              type="button"
              class={[styles.popItem, entry.opt.isCurrent && styles.isCur]}
              title={entry.tooltip}
              onclick={() => {
                onSelectOption(axis.name, entry.opt);
                open = false;
              }}
            >
              <span class={styles.popName}>
                <span>{entry.opt.label}</span>
                {#if !entry.opt.activeInSweep}
                  <span class={styles.popFlag}>off grid</span>
                {/if}
              </span>
              <span class={[styles.popMeta, 'mono']}>
                {#if entry.opt.isCurrent}
                  current
                {:else if entry.delta !== null}
                  {#if entry.isSurr}
                    <LowConfMark title="Surrogate estimate (0g)" />{' '}
                  {/if}
                  <span class={[entry.good && 'delta-pos', entry.bad && 'delta-neg']}>
                    {formatSoloSigned2(entry.delta)}
                  </span>
                  {entry.isSurr
                    ? ` ±${(entry.sd ?? 0).toFixed(metric === 'soloBgg' ? 2 : 1)} · 0g`
                    : ` · ${fidelityLabel(entry.opt.fidelity)}`}
                {/if}
              </span>
            </button>
          {:else}
            <div
              class={[styles.popItem, styles.isUnsim]}
              title={entry.opt.forbiddenReason ?? 'Incompatible with current rules'}
            >
              <span>{entry.opt.label}</span>
              <span class="mono">incompatible</span>
            </div>
          {/if}
        {/each}
      </div>
    </Popover.Content>
  </Popover.Portal>
</Popover.Root>
