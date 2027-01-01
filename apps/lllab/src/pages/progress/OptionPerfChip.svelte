<script lang="ts">
  import {
    formatOptionDelta,
    formatOptionPerfAria,
    formatOptionPerfTooltip,
    formatOptionSe,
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

  const deltaText = $derived(formatOptionDelta(entry));
  const seText = $derived(formatOptionSe(entry));
  const tooltip = $derived(formatOptionPerfTooltip(entry, family, isSolo));
  const ariaNote = $derived(formatOptionPerfAria(entry));
</script>

<span
  class={[
    styles.chip,
    'mono',
    entry.confidence === 'high' && styles.isHigh,
    entry.confidence === 'moderate' && styles.isModerate,
    entry.confidence === 'low' && styles.isLow,
    entry.confidence === 'untested' && styles.isUntested,
    className,
  ]}
  title={tooltip}
  data-confidence={entry.confidence}
>
  <span class={styles.delta} aria-hidden="true">{deltaText}</span>
  {#if seText}
    <span class={styles.se} aria-hidden="true">{seText}</span>
  {/if}
  <span class={styles.srOnly}>({ariaNote})</span>
</span>
