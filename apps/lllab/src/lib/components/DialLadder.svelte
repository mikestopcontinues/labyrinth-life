<script lang="ts">
  import type { DialLadderRow, DeltaMetricKey } from '$lib/domain/landscape';
  import { formatSigned } from '$lib/domain/landscape';
  import { formatCompactAxisValue } from '$lib/domain/ruleset';

  interface Props {
    rows: readonly DialLadderRow[];
    metric: DeltaMetricKey;
    onSelect: (key: string) => void;
    onHover?: (key: string | null) => void;
  }

  let { rows, metric, onSelect, onHover }: Props = $props();

  const higherIsBetter = $derived(metric !== 'lossPct' && metric !== 'teachMin');

  const decimals = $derived(metric === 'coalition' ? 3 : metric === 'teachMin' ? 2 : 1);

  const extent = $derived.by(() => {
    let maxAbs = metric === 'coalition' ? 0.06 : metric === 'teachMin' ? 0.6 : 1.8;
    for (const row of rows) {
      for (const v of row.values) {
        if (v.delta === null) continue;
        const abs = Math.abs(v.delta);
        if (abs > maxAbs) maxAbs = abs;
      }
    }
    return maxAbs * 1.15;
  });

  function xPct(delta: number): number {
    return 50 + (delta / extent) * 44;
  }

  function isPositiveDelta(delta: number): boolean {
    return higherIsBetter ? delta > 0 : delta < 0;
  }

  function dodgeOffsets(values: DialLadderRow['values']): Map<string, number> {
    const pts = values
      .filter((v) => !v.isCurrent && v.observed && v.delta !== null)
      .map((v) => ({ val: v.value, x: xPct(v.delta!) }))
      .sort((a, b) => a.x - b.x);
    const out = new Map<string, number>();
    const placed: { x: number; y: number }[] = [];
    const lanes = [0, -9, 9, -15, 15];
    for (const p of pts) {
      let chosen = 0;
      for (const lane of lanes) {
        const collision = placed.some((q) => Math.abs(q.x - p.x) < 3.6 && Math.abs(q.y - lane) < 6);
        if (!collision) {
          chosen = lane;
          break;
        }
      }
      placed.push({ x: p.x, y: chosen });
      out.set(p.val, chosen);
    }
    return out;
  }
</script>

<div class="ladder">
  <div class="ladder-axis">
    <span class="axis-name">Axis</span>
    <span class="axis-cur">Current</span>
    <div class="axis-scale">
      <span class="mono">{formatSigned(-extent, decimals === 3 ? 2 : 1)}</span>
      <span class="mono zero-label">0</span>
      <span class="mono">{formatSigned(extent, decimals === 3 ? 2 : 1)}</span>
    </div>
    <span class="axis-best">Best 1-edit</span>
  </div>

  {#each rows as row (row.axis)}
    {@const activeCount = row.values.filter((v) => v.observed).length}
    {@const missingCount = row.values.length - activeCount}
    {@const hasAlternatives = row.values.some((v) => !v.isCurrent && v.observed)}
    {@const yOffsets = dodgeOffsets(row.values)}
    <div class="ladder-row" class:is-sparse={!hasAlternatives}>
      <div class="row-label">
        <span>{row.shortLabel}</span>
        {#if missingCount > 0}
          <span class="sparse-count mono" title="{missingCount} unsimulated values">
            {activeCount}/{row.values.length}
          </span>
        {/if}
      </div>

      <div class="row-cur mono">{formatCompactAxisValue(row.axis, row.currentValue)}</div>

      <div class="row-track">
        <div class="zero-line"></div>

        {#if missingCount > 0}
          <span class="unsim-ticks" aria-label="{missingCount} unsimulated values">
            {#each row.values.filter((v) => !v.observed) as mv (mv.value)}
              <i
                class="empty-tick"
                title="Unsimulated: {row.label} → {formatCompactAxisValue(row.axis, mv.value)}"
              ></i>
            {/each}
          </span>
        {/if}

        <span
          class="dot dot-origin"
          style:left="50%"
          title="Current: {row.label} = {row.currentValue}"
        ></span>

        {#each row.values as item (item.value)}
          {#if !item.isCurrent && item.observed && item.record && item.delta !== null}
            {@const pos = isPositiveDelta(item.delta)}
            {@const good = Math.abs(item.delta) > 0.001 && pos}
            {@const bad = Math.abs(item.delta) > 0.001 && !pos}
            {@const op = item.record.ai.avgN >= 120 ? 1 : item.record.ai.avgN >= 36 ? 0.78 : 0.48}
            {@const isGhost = !item.record.coherent || !item.record.okAll}
            {@const isBest = row.bestEdge?.toValue === item.value}
            <button
              type="button"
              class="dot dot-btn"
              class:is-good={good}
              class:is-bad={bad}
              class:is-ghost={isGhost}
              class:is-best={isBest}
              style:left="{xPct(item.delta)}%"
              style:top="calc(50% + {yOffsets.get(item.value) ?? 0}px)"
              style:opacity={op}
              title="{row.label} → {formatCompactAxisValue(row.axis, item.value)} ({formatSigned(item.delta, decimals)}, N={item.record.ai.avgN}{isGhost ? ', excluded' : ''})"
              onclick={() => onSelect(item.record!.key)}
              onmouseenter={() => onHover?.(item.record!.key)}
              onmouseleave={() => onHover?.(null)}
            >
              <span class="sr-only">
                Set {row.label} to {item.value}
              </span>
            </button>
          {/if}
        {/each}
      </div>

      <div class="row-best">
        {#if row.bestEdge}
          {@const d =
            metric === 'eb246'
              ? row.bestEdge.dEb
              : metric === 'raw'
                ? row.bestEdge.dRaw
                : metric === 'coalition'
                  ? row.bestEdge.dBgg
                  : metric === 'lossPct'
                    ? row.bestEdge.dLoss
                    : metric === 'teachMin'
                      ? row.bestEdge.dTeach
                      : row.bestEdge.dJoint}
          <button
            type="button"
            class="best-link"
            onclick={() => onSelect(row.bestEdge!.target.key)}
          >
            <span class="best-val">{formatCompactAxisValue(row.axis, row.bestEdge.toValue)}</span>
            <span
              class="mono"
              class:delta-pos={isPositiveDelta(d) && Math.abs(d) > 0.001}
              class:delta-neg={!isPositiveDelta(d) && Math.abs(d) > 0.001}
            >
              {formatSigned(d, decimals)}
            </span>
          </button>
        {:else}
          <span class="mono muted-dash">—</span>
        {/if}
      </div>
    </div>
  {/each}
</div>

<style>
  .ladder {
    display: grid;
    padding: 8px 16px 12px;
  }

  .ladder-axis,
  .ladder-row {
    display: grid;
    grid-template-columns: 98px 94px 1fr 176px;
    align-items: center;
    gap: 12px;
  }

  .ladder-axis {
    padding-bottom: 6px;
    border-bottom: 1px solid var(--border-strong);
    font-family: var(--font-mono);
    font-size: 10px;
    text-transform: uppercase;
    letter-spacing: 0.06em;
    color: var(--ink-muted);
  }

  .axis-scale {
    display: flex;
    justify-content: space-between;
  }

  .axis-best {
    text-align: right;
  }

  .ladder-row {
    min-height: 36px;
    border-bottom: 1px solid var(--border-subtle);
  }

  .ladder-row:last-child {
    border-bottom: 0;
  }

  .ladder-row.is-sparse {
    color: var(--ink-subtle);
  }

  .row-label {
    display: flex;
    align-items: center;
    justify-content: space-between;
    font-size: 12px;
    font-weight: 500;
  }

  .sparse-count {
    font-size: 9.5px;
    color: var(--ink-subtle);
  }

  .row-cur {
    font-size: 11px;
    color: var(--ink-muted);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .row-track {
    position: relative;
    height: 32px;
  }

  .zero-line {
    position: absolute;
    left: 50%;
    top: 2px;
    bottom: 2px;
    width: 1px;
    background: var(--border-strong);
  }

  .unsim-ticks {
    position: absolute;
    right: 2px;
    top: 50%;
    transform: translateY(-50%);
    display: flex;
    gap: 2px;
  }

  .empty-tick {
    display: block;
    width: 2px;
    height: 6px;
    border: 1px solid var(--border-subtle);
  }

  .dot {
    position: absolute;
    top: 50%;
    transform: translate(-50%, -50%);
    border-radius: 50%;
  }

  .dot-origin {
    width: 6px;
    height: 6px;
    background: var(--ink-primary);
    z-index: 2;
  }

  .dot-btn {
    width: 10px;
    height: 10px;
    padding: 0;
    border: 1.5px solid var(--ink-primary);
    background: var(--surface);
    cursor: pointer;
    z-index: 3;
    transition: transform 90ms ease;
  }

  .dot-btn:hover {
    transform: translate(-50%, -50%) scale(1.38);
    z-index: 5;
  }

  .dot-btn.is-good {
    background: var(--delta-pos);
    border-color: var(--delta-pos);
  }

  .dot-btn.is-bad {
    background: var(--delta-neg);
    border-color: var(--delta-neg);
  }

  .dot-btn.is-ghost {
    background: var(--surface);
    border-style: dashed;
  }

  .dot-btn.is-best {
    box-shadow: 0 0 0 2px var(--surface), 0 0 0 3px var(--ink-primary);
    z-index: 4;
  }

  .row-best {
    text-align: right;
  }

  .best-link {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 2px 5px;
    border: 1px solid transparent;
    border-radius: var(--radius);
    background: transparent;
    font-size: 11px;
    cursor: pointer;
    max-width: 100%;
  }

  .best-link:hover {
    border-color: var(--border-strong);
    background: var(--surface-soft);
  }

  .best-val {
    color: var(--ink-muted);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    max-width: 112px;
  }

  .muted-dash {
    color: var(--ink-subtle);
  }

  .sr-only {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip-path: inset(50%);
  }

  @media (max-width: 760px) {
    .ladder {
      padding: 8px 10px 10px;
    }
    .ladder-axis,
    .ladder-row {
      grid-template-columns: 68px 1fr 94px;
      gap: 8px;
    }
    .axis-cur,
    .row-cur {
      display: none;
    }
    .best-val {
      max-width: 58px;
    }
  }
</style>
