import { createMemo, For, Show } from 'solid-js';
import { cx } from '~/lib/client/cx';
import {
  classifyConfidence,
  formatSigned,
  resolveDialLadderDisplayState,
  type DeltaMetricKey,
  type DialLadderDisplayState,
  type DialLadderRow,
} from '~/lib/domain/landscape';
import { formatCompactAxisValue, RULE_CATEGORIES } from '~/lib/domain/ruleset';
import { LowConfMark } from '~/ui';
import styles from './DialLadder.module.css';

export interface DialLadderProps {
  rows: readonly DialLadderRow[];
  metric: DeltaMetricKey;
  pending?: boolean;
  onSelect: (key: string) => void;
  onHover?: (key: string | null) => void;
}

const V10_OPTIONAL_AXES = new Set([
  'move_steps',
  'power_use',
  'fresh_hex',
  'goal_swap',
  'market_mode',
  'chapters_mode',
  'side_hustle_mode',
  'greed_reinvention',
  'last_lap_finale',
  'mid_stride_play',
  'creativity_mode',
  'faith_mode',
  'two_player_mode',
]);

export function DialLadder(props: DialLadderProps) {
  const higherIsBetter = createMemo(
    () => props.metric !== 'lossPct' && props.metric !== 'teachMin',
  );
  const decimals = createMemo(() =>
    props.metric === 'cqrBgg' ? 3 : props.metric === 'teachMin' ? 2 : 1,
  );

  // Keep the previous ladder rows mounted while an uncached config's 1-edit neighborhood
  // fetches from `/api/rules/tuner`, preventing V10 optional axes from collapsing mid-click.
  // Track `props.metric` alongside `props.pending` and `props.rows` so delta-metric switches
  // are never ignored while pending and settling `pending` to `false` always reveals live rows.
  const displayState = createMemo<DialLadderDisplayState>((prev) =>
    resolveDialLadderDisplayState(prev, props.rows, props.metric, Boolean(props.pending)),
  );
  const displayRows = createMemo(() => displayState().rows);

  const visibleRows = createMemo(() =>
    displayRows().filter((row) => {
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

  const groupedRows = createMemo(() => {
    const byAxis = new Map(visibleRows().map((r) => [r.axis, r]));
    return RULE_CATEGORIES.map((cat) => ({
      key: cat.key,
      label: cat.label,
      rows: cat.axes
        .map((axis) => byAxis.get(axis))
        .filter((r): r is DialLadderRow => r !== undefined),
    })).filter((g) => g.rows.length > 0);
  });

  const extent = createMemo(() => {
    let maxAbs = props.metric === 'cqrBgg' ? 0.06 : props.metric === 'teachMin' ? 0.6 : 1.8;
    for (const row of visibleRows()) {
      for (const v of row.values) {
        if (v.delta === null) continue;
        const abs = Math.abs(v.delta);
        if (abs > maxAbs) maxAbs = abs;
      }
    }
    return maxAbs * 1.15;
  });

  const xPct = (delta: number): number => 50 + (delta / extent()) * 44;
  const isPositiveDelta = (delta: number): boolean => (higherIsBetter() ? delta > 0 : delta < 0);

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

  return (
    <div class={styles.ladder}>
      <div class={styles.ladderAxis}>
        <span>Rule</span>
        <span class={styles.axisCur}>Current</span>
        <div class={styles.axisScale}>
          <span class="mono">{formatSigned(-extent(), decimals() === 3 ? 2 : 1)}</span>
          <span class="mono">0</span>
          <span class="mono">{formatSigned(extent(), decimals() === 3 ? 2 : 1)}</span>
        </div>
        <span class={styles.axisBest}>Best swap</span>
      </div>

      <For each={groupedRows()} keyed={(g) => g.key}>
        {(group) => (
          <>
            <div class={`eyebrow ${styles.catHeader}`}>{group().label}</div>
            <For each={group().rows} keyed={(r) => r.axis}>
              {(row) => {
                const activeCount = createMemo(() => row().values.filter((v) => v.observed).length);
                const missingValues = createMemo(() => row().values.filter((v) => !v.observed));
                const missingCount = () => missingValues().length;
                const hasAlternatives = createMemo(() =>
                  row().values.some((v) => !v.isCurrent && v.observed),
                );
                const yOffsets = createMemo(() => dodgeOffsets(row().values));

                const bestDelta = createMemo(() => {
                  const be = row().bestEdge;
                  if (!be) return 0;
                  switch (props.metric) {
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
                      const exhaustive: never = props.metric;
                      return exhaustive;
                    }
                  }
                });

                return (
                  <div class={cx(styles.ladderRow, !hasAlternatives() && styles.isSparse)}>
                    <div class={styles.rowLabel}>
                      <span>{row().shortLabel}</span>
                      <Show when={missingCount() > 0}>
                        <span
                          class={`${styles.sparseCount} mono`}
                          title={`${missingCount()} untested options`}
                        >
                          {activeCount()}/{row().values.length}
                        </span>
                      </Show>
                    </div>

                    <div class={`${styles.rowCur} mono`}>
                      {formatCompactAxisValue(row().axis, row().currentValue)}
                    </div>

                    <div class={styles.rowTrack}>
                      <div class={styles.zeroLine} />

                      <Show when={missingCount() > 0}>
                        <span
                          class={styles.unsimTicks}
                          aria-label={`${missingCount()} unsimulated values`}
                        >
                          <For each={missingValues()} keyed={(mv) => mv.value}>
                            {(mv) => (
                              <i
                                class={styles.emptyTick}
                                title={`Not tested: ${row().label} → ${formatCompactAxisValue(row().axis, mv().value)}`}
                              />
                            )}
                          </For>
                        </span>
                      </Show>

                      <span
                        class={`${styles.dot} ${styles.dotOrigin}`}
                        style={{ left: '50%' }}
                        title={`Current: ${row().label} = ${row().currentValue}`}
                      />

                      <For each={row().values} keyed={(v) => v.value}>
                        {(item) => {
                          const visibleItem = () => {
                            const cur = item();
                            return !cur.isCurrent &&
                              cur.observed &&
                              cur.record &&
                              cur.delta !== null
                              ? cur
                              : null;
                          };
                          return (
                            <Show when={visibleItem()}>
                              {(it) => {
                                const delta = () => it().delta!;
                                const rec = () => it().record!;
                                const pos = () => isPositiveDelta(delta());
                                const good = () => Math.abs(delta()) > 0.001 && pos();
                                const bad = () => Math.abs(delta()) > 0.001 && !pos();
                                const isEstimated = () => it().confidence === 'estimated';
                                const isLow = () => it().confidence === 'low';
                                const isLowConf = () => isEstimated() || isLow();
                                const op = () =>
                                  isLowConf() ? 0.95 : rec().ai.avgN >= 120 ? 1 : 0.85;
                                const isGhost = () => !rec().coherent || !rec().okAll;
                                const isBest = () => row().bestEdge?.toValue === it().value;
                                const confNote = () =>
                                  isEstimated()
                                    ? 'low confidence · predicted (0 games)'
                                    : isLow()
                                      ? `low confidence · ${rec().ai.avgN} games`
                                      : `${rec().ai.avgN} games`;
                                return (
                                  <button
                                    type="button"
                                    class={cx(
                                      styles.dot,
                                      styles.dotBtn,
                                      !isLowConf() && good() && styles.isGood,
                                      !isLowConf() && bad() && styles.isBad,
                                      isLowConf() && styles.isLowConf,
                                      isGhost() && styles.isGhost,
                                      isBest() && styles.isBest,
                                    )}
                                    style={{
                                      left: `${xPct(delta())}%`,
                                      top: `calc(50% + ${yOffsets().get(it().value) ?? 0}px)`,
                                      opacity: op(),
                                    }}
                                    title={`${row().label} → ${formatCompactAxisValue(row().axis, it().value)} (${formatSigned(delta(), decimals())}, ${confNote()}${isGhost() ? ', filtered out' : ''})`}
                                    onClick={() => props.onSelect(rec().key)}
                                    onMouseEnter={() => props.onHover?.(rec().key)}
                                    onMouseLeave={() => props.onHover?.(null)}
                                  >
                                    <span class={styles.srOnly}>
                                      Set {row().label} to {it().value}
                                    </span>
                                  </button>
                                );
                              }}
                            </Show>
                          );
                        }}
                      </For>
                    </div>

                    <div class={styles.rowBest}>
                      <Show
                        when={row().bestEdge}
                        fallback={<span class={`mono ${styles.mutedDash}`}>—</span>}
                      >
                        {(be) => {
                          const conf = () => classifyConfidence(be().target);
                          return (
                            <button
                              type="button"
                              class={styles.bestLink}
                              title={
                                conf() === 'estimated'
                                  ? 'Low confidence — predicted from similar rulesets (0 games tested yet)'
                                  : conf() === 'low'
                                    ? `Low confidence — only ${be().target.ai.avgN} games tested so far`
                                    : undefined
                              }
                              onClick={() => props.onSelect(be().target.key)}
                            >
                              <span class={styles.bestVal}>
                                {formatCompactAxisValue(row().axis, be().toValue)}
                              </span>
                              <span class={styles.bestNumWrap}>
                                <Show when={conf() !== 'confident'}>
                                  <LowConfMark />
                                </Show>
                                <span
                                  class={cx(
                                    'mono',
                                    isPositiveDelta(bestDelta()) &&
                                      Math.abs(bestDelta()) > 0.001 &&
                                      'delta-pos',
                                    !isPositiveDelta(bestDelta()) &&
                                      Math.abs(bestDelta()) > 0.001 &&
                                      'delta-neg',
                                  )}
                                >
                                  {formatSigned(bestDelta(), decimals())}
                                </span>
                              </span>
                            </button>
                          );
                        }}
                      </Show>
                    </div>
                  </div>
                );
              }}
            </For>
          </>
        )}
      </For>
    </div>
  );
}
