<script lang="ts">
  import {
    confidenceBarsFilled,
    formatOptionDelta,
    formatOptionPerfAria,
    formatOptionPerfTooltip,
    optionPerfTone,
    type OptionFamilyPerf,
    type OptionPerfEntry,
  } from '~/lib/domain/optionPerfSchemas';
  import styles from './OptionPerfChip.module.css';

  interface Props {
    readonly entry: OptionPerfEntry;
    readonly family: OptionFamilyPerf;
    readonly isSolo?: boolean;
    readonly class?: string;
  }

  let { entry, family, isSolo = false, class: className }: Props = $props();

  const tone = $derived(optionPerfTone(entry));
  const deltaText = $derived(formatOptionDelta(entry));
  const filledBars = $derived(confidenceBarsFilled(entry.confidence));
  const tooltip = $derived(formatOptionPerfTooltip(entry, family, isSolo));
  const ariaNote = $derived(formatOptionPerfAria(entry));
</script>

<span
  class={[
    styles.chip,
    'mono',
    tone === 'pos' && styles.isPos,
    tone === 'neg' && styles.isNeg,
    tone === 'neutral' && styles.isNeutral,
    tone === 'untested' && styles.isUntested,
    className,
  ]}
  title={tooltip}
  data-confidence={entry.confidence}
  data-tone={tone}
>
  <span aria-hidden="true">{deltaText}</span>
  <svg
    class={styles.bars}
    width="12"
    height="10"
    viewBox="0 0 12 10"
    aria-hidden="true"
    focusable="false"
  >
    <rect
      x="0.5"
      y="6"
      width="2.5"
      height="3.5"
      rx="0.5"
      fill={filledBars >= 1 ? 'currentColor' : undefined}
      class={filledBars < 1 ? styles.barEmpty : undefined}
    />
    <rect
      x="4.75"
      y="3.5"
      width="2.5"
      height="6"
      rx="0.5"
      fill={filledBars >= 2 ? 'currentColor' : undefined}
      class={filledBars < 2 ? styles.barEmpty : undefined}
    />
    <rect
      x="9"
      y="0.5"
      width="2.5"
      height="9"
      rx="0.5"
      fill={filledBars >= 3 ? 'currentColor' : undefined}
      class={filledBars < 3 ? styles.barEmpty : undefined}
    />
  </svg>
  <span class={styles.srOnly}>({ariaNote})</span>
</span>
