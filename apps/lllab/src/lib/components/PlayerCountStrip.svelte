<script lang="ts">
  import { verdictLabel } from '$lib/domain/cohorts';
  import { PLAYER_COUNT_COLORS } from '$lib/domain/ruleset';
  import type { JointRecord } from '$lib/domain/schemas';

  interface Props {
    record: JointRecord;
    baseline?: JointRecord | null;
  }

  let { record, baseline = null }: Props = $props();

  const cellByP = $derived(new Map(record.cells.map((c) => [c.p, c])));
  const baseCellByP = $derived(new Map((baseline?.cells ?? []).map((c) => [c.p, c])));
</script>

<div class="pstrip">
  <div class="pstrip-head">
    <span>Count</span>
    <span>BGG Poll (Best / Rec / Not)</span>
    <span class="num">Time</span>
    <span class="num">Wait</span>
    <span class="num">AI</span>
  </div>

  {#each record.audience.poll as row (row.p)}
    {@const cell = cellByP.get(row.p)}
    {@const bcell = baseCellByP.get(row.p)}
    {@const delta = cell && bcell ? cell.pm - bcell.pm : null}
    <div class="pstrip-row">
      <div class="p-id">
        <i class="p-swatch" style:background={PLAYER_COUNT_COLORS[row.p] ?? 'var(--ink-muted)'}></i>
        <span class="mono">{row.p}P</span>
        <span class="verdict">{verdictLabel(row.verdict)}</span>
      </div>

      <div
        class="poll-bar"
        role="img"
        aria-label="{row.p} players: {row.best.toFixed(0)}% best, {row.rec.toFixed(0)}% recommended, {row.notRec.toFixed(0)}% not recommended"
        title="Best {row.best.toFixed(1)}% · Rec {row.rec.toFixed(1)}% · Not Rec {row.notRec.toFixed(1)}%"
      >
        <span class="seg seg-best" style:width="{row.best}%"></span>
        <span class="seg seg-rec" style:width="{row.rec}%"></span>
        <span class="seg seg-not" style:width="{row.notRec}%"></span>
      </div>

      <span class="num mono small">{row.min}m</span>
      <span class="num mono small">{row.waitSec}s</span>
      <span class="num mono small">
        {#if cell}
          {cell.pm.toFixed(1)}
          {#if delta !== null && Math.abs(delta) >= 0.1}
            <span class={delta > 0 ? 'delta-pos' : 'delta-neg'}>
              ({delta > 0 ? '+' : '−'}{Math.abs(delta).toFixed(1)})
            </span>
          {/if}
        {:else}
          <span class="muted">—</span>
        {/if}
      </span>
    </div>
  {/each}

  <div class="pstrip-legend">
    <span><i class="lsw seg-best"></i> Best</span>
    <span><i class="lsw seg-rec"></i> Recommended</span>
    <span><i class="lsw seg-not"></i> Not rec</span>
  </div>
</div>

<style>
  .pstrip {
    display: grid;
    gap: 0;
  }

  .pstrip-head,
  .pstrip-row {
    display: grid;
    grid-template-columns: 72px minmax(52px, 1fr) 30px 36px 86px;
    align-items: center;
    gap: 6px;
    padding: 4px 0;
    min-width: 0;
  }

  .pstrip-head {
    font-family: var(--font-mono);
    font-size: 9.5px;
    text-transform: uppercase;
    letter-spacing: 0.05em;
    color: var(--ink-muted);
    border-bottom: 1px solid var(--border-strong);
  }

  .pstrip-row {
    border-bottom: 1px solid var(--border-subtle);
  }

  .pstrip-row:last-of-type {
    border-bottom: 0;
  }

  .p-id {
    display: flex;
    align-items: center;
    gap: 5px;
    font-size: 11.5px;
  }

  .p-swatch {
    width: 8px;
    height: 8px;
    border-radius: 1px;
    flex: none;
  }

  .verdict {
    font-size: 10px;
    color: var(--ink-muted);
  }

  .poll-bar {
    display: flex;
    height: 9px;
    background: var(--board-bg);
    border-radius: 1px;
    overflow: hidden;
  }

  .seg {
    height: 100%;
    display: block;
  }

  .seg-best {
    background: var(--accent-select);
  }
  .seg-rec {
    background: #8fa0a7;
  }
  .seg-not {
    background: #dce1e3;
  }

  .small {
    font-size: 11px;
  }

  .muted {
    color: var(--ink-subtle);
  }

  .pstrip-legend {
    display: flex;
    gap: 12px;
    padding-top: 6px;
    font-family: var(--font-mono);
    font-size: 9.5px;
    color: var(--ink-muted);
  }

  .pstrip-legend span {
    display: inline-flex;
    align-items: center;
    gap: 4px;
  }

  .lsw {
    display: inline-block;
    width: 8px;
    height: 8px;
    border-radius: 1px;
  }

  @media (max-width: 480px) {
    .pstrip-head,
    .pstrip-row {
      grid-template-columns: 60px minmax(44px, 1fr) 28px 62px;
    }

    .pstrip-head span:nth-child(4),
    .pstrip-row > span:nth-child(4) {
      display: none;
    }
  }
</style>
