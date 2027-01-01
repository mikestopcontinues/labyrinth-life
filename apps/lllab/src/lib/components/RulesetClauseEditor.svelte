<script lang="ts">
  import ChevronDown from '@lucide/svelte/icons/chevron-down';
  import { Popover } from 'bits-ui';
  import { formatSigned, type DialLadderRow } from '~/lib/domain/landscape';
  import {
    EDITABLE_AXES,
    formatAxisValue,
    formatCompactAxisValue,
    readRecordAxisValue,
    type EditableAxisKey,
  } from '~/lib/domain/ruleset';
  import type { DatasetEpoch, JointRecord } from '~/lib/domain/schemas';
  import { LowConfMark, PowerSwatch } from '~/ui/svelte';
  import styles from './RulesetSentence.module.css';

  interface Props {
    readonly axis: EditableAxisKey;
    readonly compact?: boolean;
    readonly record: JointRecord;
    readonly row: DialLadderRow | undefined;
    readonly epoch?: DatasetEpoch;
    readonly higherIsBetter: boolean;
    readonly decimals: number;
    readonly onSelect: (key: string) => void;
  }

  let {
    axis,
    compact = false,
    record,
    row,
    epoch,
    higherIsBetter,
    decimals,
    onSelect,
  }: Props = $props();

  let open = $state(false);

  const descriptor = $derived(EDITABLE_AXES.find((a) => a.key === axis));
  const val = $derived(readRecordAxisValue(record, axis));
  const swatch = $derived(descriptor?.powerSwatch?.(val) ?? null);
  const displayText = $derived(
    compact ? formatCompactAxisValue(axis, val) : formatAxisValue(axis, val),
  );

  const items = $derived.by(() =>
    (row?.values ?? []).map((item) => {
      const isEstimated = item.confidence === 'estimated';
      const isLowConf = item.confidence === 'low' || isEstimated;
      const good =
        item.delta !== null &&
        Math.abs(item.delta) > 0.001 &&
        (higherIsBetter ? item.delta > 0 : item.delta < 0);
      const bad =
        item.delta !== null &&
        Math.abs(item.delta) > 0.001 &&
        (higherIsBetter ? item.delta < 0 : item.delta > 0);
      const tooltip = isEstimated
        ? 'Low confidence — predicted from similar rulesets (0 games played yet). Click to preview or wait for more games.'
        : item.confidence === 'low' && item.record
          ? `Low confidence — only ${item.record.ai.avgN} games tested so far. Wait for more games before locking.`
          : undefined;
      return { item, isEstimated, isLowConf, good, bad, tooltip };
    }),
  );
</script>

<Popover.Root bind:open>
  <Popover.Trigger
    class={styles.clauseBtn}
    aria-label={`${descriptor?.label ?? axis}: ${displayText}`}
    title={`${descriptor?.label ?? axis} — ${descriptor?.description ?? ''}`}
  >
    {#if swatch}
      <PowerSwatch color={swatch} />
    {/if}
    <span>{displayText}</span>
    <ChevronDown size={11} strokeWidth={1.9} aria-hidden="true" />
  </Popover.Trigger>
  <Popover.Portal>
    <Popover.Content class="ll-popover" side="bottom" align="start" sideOffset={6}>
      <div class={styles.popHead}>
        <span class="eyebrow">{descriptor?.label ?? axis}</span>
        <span class={styles.popDesc}>{descriptor?.description}</span>
      </div>
      <div class={styles.popList}>
        {#each items as entry (entry.item.value)}
          {#if entry.item.observed && entry.item.record}
            <button
              type="button"
              class={[styles.popItem, entry.item.isCurrent && styles.isCur]}
              title={entry.tooltip}
              onclick={() => {
                onSelect(entry.item.record!.key);
                open = false;
              }}
            >
              <span class={styles.popName}>
                {formatAxisValue(axis, entry.item.value)}
                {#if !entry.item.record.coherent || !entry.item.record.okAll}
                  <span class={styles.popFlag}>filtered</span>
                {/if}
              </span>
              <span class={[styles.popMeta, 'mono']}>
                {#if entry.item.isCurrent}
                  current
                {:else if entry.item.delta !== null}
                  {#if entry.isLowConf}
                    <LowConfMark title={entry.tooltip} />{' '}
                  {/if}
                  <span class={[entry.good && 'delta-pos', entry.bad && 'delta-neg']}>
                    {formatSigned(entry.item.delta, decimals)}
                  </span>
                  {entry.isEstimated ? ' · 0g' : ` · ${entry.item.record.ai.avgN}g`}
                {/if}
              </span>
            </button>
          {:else}
            <div
              class={[styles.popItem, styles.isUnsim]}
              title={
                epoch === 'mp'
                  ? 'Not included in the active search grid'
                  : 'Not tested from this ruleset'
              }
            >
              <span>{formatAxisValue(axis, entry.item.value)}</span>
              <span class="mono">{epoch === 'mp' ? 'not in grid' : 'not tested'}</span>
            </div>
          {/if}
        {/each}
      </div>
    </Popover.Content>
  </Popover.Portal>
</Popover.Root>
