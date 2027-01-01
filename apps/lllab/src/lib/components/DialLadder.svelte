<script lang="ts">
  import { OPTIONAL_SWEEP_AXIS_KEYS } from '@lablife/contract';
  import {
    classifyConfidence,
    formatSigned,
    resolveDialLadderDisplayState,
    type DeltaMetricKey,
    type DialLadderDisplayState,
    type DialLadderRow,
  } from '~/lib/domain/landscape';
  import { formatCompactAxisValue, RULE_CATEGORIES } from '~/lib/domain/ruleset';
  import { LowConfMark } from '~/ui/svelte';
  import styles from './DialLadder.module.css';

  interface Props {
    readonly rows: readonly DialLadderRow[];
    readonly metric: DeltaMetricKey;
    readonly pending?: boolean;
    readonly onSelect: (key: string) => void;
    readonly onHover?: (key: string | null) => void;
  }

  let { rows, metric, pending = false, onSelect, onHover }: Props = $props();

  const V10_OPTIONAL_AXES = new Set<string>(OPTIONAL_SWEEP_AXIS_KEYS);

  const higherIsBetter = $derived(metric !== 'lossPct' && metric !== 'teachMin');
  const decimals = $derived(metric === 'cqrBgg' ? 3 : metric === 'teachMin' ? 2 : 1);

  let prevState: DialLadderDisplayState | undefined;
  const displayState = $derived.by(() => {
    const next = resolveDialLadderDisplayState(prevState, rows, metric, pending);
    prevState = next;
    return next;
  });

  const visibleRows = $derived(
    displayState.rows.filter((row) => {
      if (
        row.axis === 'target_offset' &&
        row.currentValue === 'opt' &&
        !row.values.some((v) => !v.isCurrent && v.observed)
      ) {
        return false;
      }
      if (V10_OPTIONAL_AXES.has(row.axis) && !row.values.some((v) => !v.isCurrent && v.observed)) {
        return false;
      }
      return true;
    }),
  );

  const extent = $derived.by(() => {
    let maxAbs = metric === 'cqrBgg' ? 0.06 : metric === 'teachMin' ? 0.6 : 1.8;
    for (const row of visibleRows) {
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
      .toSorted((a, b) => a.x - b.x);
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

  function computeBestDelta(be: DialLadderRow['bestEdge']): number {
    if (!be) return 0;
    switch (metric) {
      case 'eb5':
        return be.dEb5;
      case 'cqrBgg':
        return be.dCqrBgg;
      case 'lossPct':
        return be.dLoss;
      case 'teachMin':
        return be.dTeach;
      case 'jointScore':
        return be.dJoint;
      default: {
        const exhaustive: never = metric;
        return exhaustive;
      }
    }
  }

  const groupedRows = $derived.by(() => {
    const byAxis = new Map(visibleRows.map((r) => [r.axis, r]));
    return RULE_CATEGORIES.map((cat) => ({
      key: cat.key,
      label: cat.label,
      rows: cat.axes
        .map((axis) => byAxis.get(axis))
        .filter((r): r is DialLadderRow => r !== undefined)
        .map((row) => {
          const missingValues = row.values.filter((v) => !v.observed);
          const activeCount = row.values.length - missingValues.length;
          const yOffsets = dodgeOffsets(row.values);
          const dots = row.values
            .filter((v) => !v.isCurrent && v.observed && v.record && v.delta !== null)
            .map((item) => {
              const delta = item.delta!;
              const rec = item.record!;
              const pos = isPositiveDelta(delta);
              const good = Math.abs(delta) > 0.001 && pos;
              const bad = Math.abs(delta) > 0.001 && !pos;
              const isEstimated = item.confidence === 'estimated';
              const isLow = item.confidence === 'low';
              const isLowConf = isEstimated || isLow;
              const isGhost = !rec.coherent || !rec.okAll;
              const confNote = isEstimated
                ? 'low confidence · predicted (0 games)'
                : isLow
                  ? `low confidence · ${rec.ai.avgN} games`
                  : `${rec.ai.avgN} games`;
              return {
                value: item.value,
                recKey: rec.key,
                good,
                bad,
                isLowConf,
                isGhost,
                isBest: row.bestEdge?.toValue === item.value,
                leftPct: xPct(delta),
                topOffset: yOffsets.get(item.value) ?? 0,
                opacity: isLowConf ? 0.95 : rec.ai.avgN >= 120 ? 1 : 0.85,
                title: `${row.label} → ${formatCompactAxisValue(row.axis, item.value)} (${formatSigned(delta, decimals)}, ${confNote}${isGhost ? ', filtered out' : ''})`,
              };
            });
          const bestDelta = computeBestDelta(row.bestEdge);
          const bestConf = row.bestEdge ? classifyConfidence(row.bestEdge.target) : null;
          return {
            row,
            activeCount,
            missingValues,
            hasAlternatives: dots.length > 0,
            dots,
            bestDelta,
            bestConf,
            bestPos: isPositiveDelta(bestDelta) && Math.abs(bestDelta) > 0.001,
            bestNeg: !isPositiveDelta(bestDelta) && Math.abs(bestDelta) > 0.001,
          };
        }),
    })).filter((g) => g.rows.length > 0);
  });
</script>

<div class={styles.ladder}>
  <div class={styles.ladderAxis}>
    <span>Rule</span>
    <span class={styles.axisCur}>Current</span>
    <div class={styles.axisScale}>
      <span class="mono">{formatSigned(-extent, decimals === 3 ? 2 : 1)}</span>
      <span class="mono">0</span>
      <span class="mono">{formatSigned(extent, decimals === 3 ? 2 : 1)}</span>
    </div>
    <span class={styles.axisBest}>Best swap</span>
  </div>

  {#each groupedRows as group (group.key)}
    <div class={['eyebrow', styles.catHeader]}>{group.label}</div>
    {#each group.rows as item (item.row.axis)}
      <div class={[styles.ladderRow, !item.hasAlternatives && styles.isSparse]}>
        <div class={styles.rowLabel}>
          <span>{item.row.shortLabel}</span>
          {#if item.missingValues.length > 0}
            <span
              class={[styles.sparseCount, 'mono']}
              title={`${item.missingValues.length} untested options`}
            >
              {item.activeCount}/{item.row.values.length}
            </span>
          {/if}
        </div>

        <div class={[styles.rowCur, 'mono']}>
          {formatCompactAxisValue(item.row.axis, item.row.currentValue)}
        </div>

        <div class={styles.rowTrack}>
          <div class={styles.zeroLine}></div>

          {#if item.missingValues.length > 0}
            <span
              class={styles.unsimTicks}
              role="img"
              aria-label={`${item.missingValues.length} unsimulated values`}
            >
              {#each item.missingValues as mv (mv.value)}
                <i
                  class={styles.emptyTick}
                  title={`Not tested: ${item.row.label} → ${formatCompactAxisValue(item.row.axis, mv.value)}`}
                ></i>
              {/each}
            </span>
          {/if}

          <span
            class={[styles.dot, styles.dotOrigin]}
            style:left="50%"
            title={`Current: ${item.row.label} = ${item.row.currentValue}`}
          ></span>

          {#each item.dots as dot (dot.value)}
            <button
              type="button"
              class={[
                styles.dot,
                styles.dotBtn,
                !dot.isLowConf && dot.good && styles.isGood,
                !dot.isLowConf && dot.bad && styles.isBad,
                dot.isLowConf && styles.isLowConf,
                dot.isGhost && styles.isGhost,
                dot.isBest && styles.isBest,
              ]}
              style:left={`${dot.leftPct}%`}
              style:top={`calc(50% + ${dot.topOffset}px)`}
              style:opacity={dot.opacity}
              title={dot.title}
              onclick={() => onSelect(dot.recKey)}
              onmouseenter={() => onHover?.(dot.recKey)}
              onmouseleave={() => onHover?.(null)}
            >
              <span class={styles.srOnly}>Set {item.row.label} to {dot.value}</span>
            </button>
          {/each}
        </div>

        <div class={styles.rowBest}>
          {#if item.row.bestEdge}
            <button
              type="button"
              class={styles.bestLink}
              title={
                item.bestConf === 'estimated'
                  ? 'Low confidence — predicted from similar rulesets (0 games tested yet)'
                  : item.bestConf === 'low'
                    ? `Low confidence — only ${item.row.bestEdge.target.ai.avgN} games tested so far`
                    : undefined
              }
              onclick={() => onSelect(item.row.bestEdge!.target.key)}
            >
              <span class={styles.bestVal}>
                {formatCompactAxisValue(item.row.axis, item.row.bestEdge.toValue)}
              </span>
              <span class={styles.bestNumWrap}>
                {#if item.bestConf !== 'confident'}
                  <LowConfMark />
                {/if}
                <span class={['mono', item.bestPos && 'delta-pos', item.bestNeg && 'delta-neg']}>
                  {formatSigned(item.bestDelta, decimals)}
                </span>
              </span>
            </button>
          {:else}
            <span class={['mono', styles.mutedDash]}>—</span>
          {/if}
        </div>
      </div>
    {/each}
  {/each}
</div>
