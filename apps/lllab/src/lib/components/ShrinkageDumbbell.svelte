<script lang="ts">
  import type { PeakEntry } from '$lib/domain/landscape';

  interface Props {
    peaks: readonly PeakEntry[];
    selectedKey: string;
    onSelect: (key: string) => void;
  }

  let { peaks, selectedKey, onSelect }: Props = $props();

  const bounds = $derived.by(() => {
    let lo = Infinity;
    let hi = -Infinity;
    for (const p of peaks) {
      lo = Math.min(lo, p.record.ai.eb246, p.record.ai.raw);
      hi = Math.max(hi, p.record.ai.eb246, p.record.ai.raw);
    }
    const pad = Math.max(0.8, (hi - lo) * 0.12);
    return { lo: Math.floor((lo - pad) * 2) / 2, hi: Math.ceil((hi + pad) * 2) / 2 };
  });

  function xPct(val: number): number {
    return ((val - bounds.lo) / Math.max(0.1, bounds.hi - bounds.lo)) * 100;
  }
</script>

<div class="dumbbell-list">
  <div class="db-head">
    <span>Local peak (ranked by EB246)</span>
    <div class="db-scale mono">
      <span>{bounds.lo.toFixed(1)}</span>
      <span>Raw ○ → EB246 ●</span>
      <span>{bounds.hi.toFixed(1)}</span>
    </div>
    <span class="num">N</span>
    <span class="num">EB / Raw</span>
  </div>

  {#each peaks as entry (entry.record.key)}
    {@const r = entry.record}
    {@const left = Math.min(xPct(r.ai.eb246), xPct(r.ai.raw))}
    {@const width = Math.abs(xPct(r.ai.eb246) - xPct(r.ai.raw))}
    {@const active = r.key === selectedKey}
    <button
      type="button"
      class="db-row"
      class:is-active={active}
      onclick={() => onSelect(r.key)}
    >
      <div class="db-label">
        <span class="db-title">{r.label}</span>
        <span class="db-flags">
          {#if entry.isGlobal}
            <span class="mark-tag mark-tag-select">Global</span>
          {:else}
            <span class="mark-tag">Peak</span>
          {/if}
          {#if entry.unconfirmed}
            <span class="mark-tag mark-tag-caution">Unconfirmed</span>
          {/if}
          {#if r.tags.length > 0}
            <span class="tag-txt mono">{r.tags.join(' ')}</span>
          {/if}
        </span>
      </div>

      <div class="db-track">
        <span class="bar" style:left="{left}%" style:width="{Math.max(0.5, width)}%"></span>
        <span class="pt pt-raw" style:left="{xPct(r.ai.raw)}%" title="Raw {r.ai.raw.toFixed(2)}"></span>
        <span
          class="pt pt-eb"
          class:is-global={entry.isGlobal}
          style:left="{xPct(r.ai.eb246)}%"
          title="EB246 {r.ai.eb246.toFixed(2)}"
        ></span>
      </div>

      <span class="num db-n" class:is-low={entry.unconfirmed}>{r.ai.avgN}</span>
      <span class="num db-vals">
        <strong>{r.ai.eb246.toFixed(2)}</strong>
        <span class="raw-val">/ {r.ai.raw.toFixed(1)}</span>
      </span>
    </button>
  {/each}
</div>

<style>
  .dumbbell-list {
    display: grid;
    padding: 6px 16px 12px;
  }

  .db-head,
  .db-row {
    display: grid;
    grid-template-columns: minmax(220px, 1.45fr) minmax(140px, 1fr) 44px 104px;
    align-items: center;
    gap: 12px;
  }

  .db-head {
    padding: 6px 4px;
    border-bottom: 1px solid var(--border-strong);
    font-family: var(--font-mono);
    font-size: 10px;
    text-transform: uppercase;
    letter-spacing: 0.06em;
    color: var(--ink-muted);
  }

  .db-scale {
    display: flex;
    justify-content: space-between;
  }

  .db-row {
    width: 100%;
    padding: 7px 4px;
    border: 0;
    border-bottom: 1px solid var(--border-subtle);
    background: transparent;
    text-align: left;
    cursor: pointer;
  }

  .db-row:hover {
    background: var(--surface-soft);
  }

  .db-row.is-active {
    background: var(--accent-select-soft);
  }

  .db-row:last-child {
    border-bottom: 0;
  }

  .db-label {
    display: grid;
    gap: 2px;
    min-width: 0;
  }

  .db-title {
    font-size: 12px;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .db-flags {
    display: flex;
    align-items: center;
    gap: 5px;
  }

  .tag-txt {
    font-size: 10px;
    color: var(--ink-subtle);
  }

  .db-track {
    position: relative;
    height: 16px;
  }

  .bar {
    position: absolute;
    top: 50%;
    height: 2px;
    transform: translateY(-50%);
    background: var(--ink-muted);
  }

  .pt {
    position: absolute;
    top: 50%;
    transform: translate(-50%, -50%);
    border-radius: 50%;
  }

  .pt-raw {
    width: 8px;
    height: 8px;
    background: var(--surface);
    border: 1.5px solid var(--ink-muted);
  }

  .pt-eb {
    width: 9px;
    height: 9px;
    background: var(--surface);
    border: 2px solid var(--ink-primary);
  }

  .pt-eb.is-global {
    background: var(--accent-select);
    border-color: var(--accent-select);
  }

  .db-n {
    font-size: 11.5px;
    color: var(--ink-muted);
  }

  .db-n.is-low {
    color: var(--accent-caution);
    font-weight: 600;
  }

  .db-vals {
    font-size: 11.5px;
  }

  .raw-val {
    color: var(--ink-subtle);
  }

  @media (max-width: 780px) {
    .db-head,
    .db-row {
      grid-template-columns: 1fr 90px;
    }
    .db-scale,
    .db-track,
    .db-n {
      display: none;
    }
  }
</style>
