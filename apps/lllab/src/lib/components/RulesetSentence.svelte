<script lang="ts">
  import { Popover } from 'bits-ui';
  import { ChevronDown, Undo2, Pin, PinOff, Compass, Star, GitCommitHorizontal } from '@lucide/svelte';
  import {
    EDITABLE_AXES,
    formatAxisValue,
    formatCompactAxisValue,
    readAxisValue,
    type EditableAxisKey,
  } from '$lib/domain/ruleset';
  import {
    formatSigned,
    type DialLadderRow,
    type DeltaMetricKey,
    type LandscapeIndex,
  } from '$lib/domain/landscape';
  import type { JointRecord } from '$lib/domain/schemas';

  interface Props {
    record: JointRecord;
    baseline: JointRecord | null;
    ladder: readonly DialLadderRow[];
    index: LandscapeIndex;
    metric: DeltaMetricKey;
    canGoBack: boolean;
    onSelect: (key: string) => void;
    onBack: () => void;
    onTogglePin: () => void;
    onJumpGlobalBest: () => void;
    onJumpPareto: () => void;
    onJumpTopPeak: () => void;
  }

  let {
    record,
    baseline,
    ladder,
    metric,
    canGoBack,
    onSelect,
    onBack,
    onTogglePin,
    onJumpGlobalBest,
    onJumpPareto,
    onJumpTopPeak,
  }: Props = $props();

  const isPinned = $derived(baseline?.key === record.key);
  const higherIsBetter = $derived(metric !== 'lossPct' && metric !== 'teachMin');
  const decimals = $derived(metric === 'coalition' ? 3 : metric === 'teachMin' ? 2 : 1);

  const rowByAxis = $derived(new Map(ladder.map((r) => [r.axis, r])));

  function rowFor(axis: EditableAxisKey): DialLadderRow | undefined {
    return rowByAxis.get(axis);
  }
</script>

{#snippet clauseEditor(axis: EditableAxisKey, prefix?: string, compact?: boolean)}
  {@const row = rowFor(axis)}
  {@const val = readAxisValue(record.axes, axis)}
  {@const descriptor = EDITABLE_AXES.find((a) => a.key === axis)}
  {@const swatch = descriptor?.powerSwatch?.(val) ?? null}
  <Popover.Root>
    <Popover.Trigger class="clause-btn" title={descriptor?.description}>
      {#if prefix}<span class="clause-pre">{prefix}</span>{/if}
      {#if swatch}<i class="power-swatch" style:background={swatch}></i>{/if}
      <span class="clause-val">
        {compact ? formatCompactAxisValue(axis, val) : formatAxisValue(axis, val)}
      </span>
      <ChevronDown size={11} strokeWidth={1.9} />
    </Popover.Trigger>
    <Popover.Portal>
      <Popover.Content class="ll-popover" sideOffset={6} align="start">
        <div class="pop-head">
          <span class="eyebrow">{descriptor?.label ?? axis}</span>
          <span class="pop-desc">{descriptor?.description}</span>
        </div>
        <div class="pop-list">
          {#each row?.values ?? [] as item (item.value)}
            {#if item.observed && item.record}
              {@const good =
                item.delta !== null &&
                Math.abs(item.delta) > 0.001 &&
                (higherIsBetter ? item.delta > 0 : item.delta < 0)}
              {@const bad =
                item.delta !== null &&
                Math.abs(item.delta) > 0.001 &&
                (higherIsBetter ? item.delta < 0 : item.delta > 0)}
              <button
                type="button"
                class="pop-item"
                class:is-cur={item.isCurrent}
                onclick={() => onSelect(item.record!.key)}
              >
                <span class="pop-name">
                  {formatAxisValue(axis, item.value)}
                  {#if !item.record.coherent || !item.record.okAll}
                    <span class="pop-flag">excl</span>
                  {/if}
                </span>
                <span class="pop-meta mono">
                  {#if item.isCurrent}
                    current
                  {:else if item.delta !== null}
                    <span class:delta-pos={good} class:delta-neg={bad}>
                      {formatSigned(item.delta, decimals)}
                    </span>
                    · N={item.record.ai.avgN}
                  {/if}
                </span>
              </button>
            {:else}
              <div class="pop-item is-unsim">
                <span>{formatAxisValue(axis, item.value)}</span>
                <span class="mono">unsimulated</span>
              </div>
            {/if}
          {/each}
        </div>
      </Popover.Content>
    </Popover.Portal>
  </Popover.Root>
{/snippet}

<section class="sentence-bar plate" aria-label="Active ruleset controls">
  <div class="clause-grid">
    <div class="clause-row">
      <span class="eyebrow row-tag">Structure</span>
      {@render clauseEditor('board', 'Board')}
      {@render clauseEditor('turn_order', 'Turn')}
      {@render clauseEditor('hazards', 'Hazards', true)}
      {@render clauseEditor('void_rule', 'Void')}
      {@render clauseEditor('hazard_move', 'Hit')}
    </div>
    <div class="clause-row">
      <span class="eyebrow row-tag">Powers</span>
      {@render clauseEditor('luck', 'Luck')}
      {@render clauseEditor('sanctuary_slot', 'Sanc')}
      {@render clauseEditor('sanctuary_mode', 'Scope')}
      {@render clauseEditor('command', 'Cmd')}
      {@render clauseEditor('know_how_override', 'KH')}
      {@render clauseEditor('deck_exhaustion', 'Deck')}
      {@render clauseEditor('target_offset', 'Target', true)}
    </div>
  </div>

  <div class="command-row">
    <div class="cmd-group">
      <button type="button" class="btn" onclick={onJumpGlobalBest}>
        <Star size={12} strokeWidth={1.8} />
        <span>Global best</span>
      </button>
      <button type="button" class="btn" onclick={onJumpTopPeak}>
        <Compass size={12} strokeWidth={1.8} />
        <span>Top local peak</span>
      </button>
      <button type="button" class="btn" onclick={onJumpPareto}>
        <GitCommitHorizontal size={12} strokeWidth={1.8} />
        <span>Best joint Pareto</span>
      </button>
    </div>

    <div class="cmd-group">
      <button
        type="button"
        class="btn"
        class:btn-baseline={isPinned}
        onclick={onTogglePin}
      >
        {#if isPinned}
          <PinOff size={12} strokeWidth={1.8} />
          <span>Unpin baseline</span>
        {:else}
          <Pin size={12} strokeWidth={1.8} />
          <span>{baseline ? 'Replace baseline' : 'Pin as baseline'}</span>
        {/if}
      </button>

      <button
        type="button"
        class="btn"
        disabled={!canGoBack}
        onclick={onBack}
        title="Step back (Backspace)"
      >
        <Undo2 size={12} strokeWidth={1.8} />
        <span>Back</span>
      </button>
    </div>
  </div>
</section>

<style>
  .sentence-bar {
    position: sticky;
    top: 0;
    z-index: 25;
    padding: 10px 14px 9px;
    display: grid;
    gap: 8px;
  }

  .clause-grid {
    display: grid;
    gap: 6px;
  }

  .clause-row {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 6px;
  }

  .row-tag {
    width: 66px;
    flex: none;
  }

  .clause-row :global(.clause-btn) {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    height: 28px;
    padding: 0 7px 0 8px;
    background: var(--surface-soft);
    border: 1px solid var(--border-strong);
    border-radius: var(--radius);
    font-size: 12px;
    font-weight: 600;
    line-height: 1;
    cursor: pointer;
    transition: border-color 110ms ease, background-color 110ms ease;
  }

  .clause-row :global(.clause-btn:hover) {
    background: var(--accent-select-soft);
    border-color: var(--accent-select);
    color: var(--accent-select);
  }

  .clause-row :global(.clause-pre) {
    font-family: var(--font-mono);
    font-weight: 500;
    color: var(--ink-muted);
    font-size: 10px;
    text-transform: uppercase;
    letter-spacing: 0.04em;
  }

  .command-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    flex-wrap: wrap;
    padding-top: 8px;
    border-top: 1px solid var(--border-subtle);
  }

  .cmd-group {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-wrap: wrap;
  }

  :global(.pop-head) {
    display: grid;
    gap: 3px;
    padding: 2px 4px 8px;
    border-bottom: 1px solid var(--border-subtle);
    margin-bottom: 4px;
  }

  :global(.pop-desc) {
    font-size: 11px;
    line-height: 1.35;
    color: var(--ink-muted);
  }

  :global(.pop-list) {
    display: grid;
    gap: 2px;
    max-height: 280px;
    overflow-y: auto;
  }

  :global(.pop-item) {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    padding: 5px 6px;
    border: 0;
    border-radius: var(--radius);
    background: transparent;
    font-size: 12px;
    text-align: left;
    cursor: pointer;
  }

  :global(.pop-item:hover:not(.is-unsim)) {
    background: var(--surface-soft);
  }

  :global(.pop-item.is-cur) {
    background: var(--accent-select-soft);
    font-weight: 600;
  }

  :global(.pop-item.is-unsim) {
    color: var(--ink-subtle);
    cursor: default;
    font-size: 11px;
  }

  :global(.pop-name) {
    display: inline-flex;
    align-items: center;
    gap: 6px;
  }

  :global(.pop-flag) {
    font-family: var(--font-mono);
    font-size: 9.5px;
    padding: 0 3px;
    border: 1px solid var(--border-strong);
    color: var(--ink-muted);
  }

  :global(.pop-meta) {
    font-size: 10.5px;
    color: var(--ink-muted);
    white-space: nowrap;
  }

  @media (max-width: 900px) {
    .sentence-bar {
      position: static;
    }
  }

  @media (max-width: 640px) {
    .row-tag {
      width: 100%;
    }
  }
</style>
