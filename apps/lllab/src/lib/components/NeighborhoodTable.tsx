import { ArrowUpDown } from '@lucide/solid';
import { createEffect, createMemo, createSignal, For, onSettled, Show } from 'solid-js';
import * as v from 'valibot';
import { cx } from '~/lib/client/cx';
import { readStorage, writeStorage } from '~/lib/client/persisted';
import { classifyConfidence, formatSigned, type NeighborEdge } from '~/lib/domain/landscape';
import { formatCompactAxisValue } from '~/lib/domain/ruleset';
import type { JointRecord } from '~/lib/domain/schemas';
import { formatTargetShift, formatTargetVector } from '~/lib/domain/targetOverrides';
import styles from './NeighborhoodTable.module.css';

export interface NeighborhoodTableProps {
  edges: readonly NeighborEdge[];
  originRecord?: JointRecord | null;
  hrefForKey?: (key: string) => string;
  onSelect: (key: string) => void;
  onHover?: (key: string | null) => void;
}

type SortId = 'change' | 'dEb' | 'dBgg' | 'dCqr' | 'p750' | 'dLoss' | 'dTeach' | 'avgN' | 'status';

interface SortSpec {
  id: SortId;
  desc: boolean;
}

const COLUMNS: readonly { id: SortId; label: string; numeric: boolean }[] = [
  { id: 'change', label: 'Single Rule Swap', numeric: false },
  { id: 'dEb', label: 'Δ AI', numeric: true },
  { id: 'dBgg', label: 'Δ BGG', numeric: true },
  { id: 'dCqr', label: 'Δ CQR', numeric: true },
  { id: 'p750', label: 'CQR 80% · P(≥7.5)', numeric: true },
  { id: 'dLoss', label: 'Δ Setbacks', numeric: true },
  { id: 'dTeach', label: 'Δ Teach', numeric: true },
  { id: 'avgN', label: 'Games', numeric: true },
  { id: 'status', label: 'Status', numeric: false },
];

const STORAGE_KEY = 'lllab-neighbors-sort-v1';

const NeighborSortSpecSchema = v.object({
  id: v.picklist(['change', 'dEb', 'dBgg', 'dCqr', 'p750', 'dLoss', 'dTeach', 'avgN', 'status']),
  desc: v.boolean(),
});

const NeighborStorageSchema = v.union([v.array(NeighborSortSpecSchema), NeighborSortSpecSchema]);

function dClass(val: number, lowerGood = false): string {
  if (Math.abs(val) < 0.005) return 'delta-flat';
  return (lowerGood ? val < 0 : val > 0) ? 'delta-pos' : 'delta-neg';
}

export function NeighborhoodTable(props: NeighborhoodTableProps) {
  const [sort, setSort] = createSignal<SortSpec>({ id: 'dEb', desc: true });
  const [hydrated, setHydrated] = createSignal(false);

  onSettled(() => {
    const saved = readStorage(STORAGE_KEY, v.nullable(NeighborStorageSchema), null);
    if (Array.isArray(saved) && saved[0]) {
      setSort(saved[0]);
    } else if (saved && !Array.isArray(saved)) {
      setSort(saved);
    }
    setHydrated(true);
  });

  createEffect(
    () => ({ h: hydrated(), s: sort() }),
    ({ h, s }) => {
      if (!h) return;
      writeStorage(STORAGE_KEY, [s]);
    },
  );

  function toggleSort(id: SortId) {
    setSort((prev) => (prev.id === id ? { id, desc: !prev.desc } : { id, desc: id !== 'change' }));
  }

  const sortedEdges = createMemo(() => {
    const { id, desc } = sort();
    const list = [...props.edges];
    const dir = desc ? -1 : 1;
    list.sort((a, b) => {
      switch (id) {
        case 'change':
          return dir * `${a.axisLabel}: ${a.toValue}`.localeCompare(`${b.axisLabel}: ${b.toValue}`);
        case 'dEb':
          return dir * (a.dEb - b.dEb);
        case 'dBgg':
          return dir * (a.dBgg - b.dBgg);
        case 'dCqr':
          return dir * (a.dCqrBgg - b.dCqrBgg);
        case 'p750':
          return dir * ((a.target.audience.probBgg750 ?? 0) - (b.target.audience.probBgg750 ?? 0));
        case 'dLoss':
          return dir * (a.dLoss - b.dLoss);
        case 'dTeach':
          return dir * (a.dTeach - b.dTeach);
        case 'avgN':
          return dir * (a.target.ai.avgN - b.target.ai.avgN);
        case 'status':
          return (
            dir *
            ((a.target.coherent && a.target.okAll ? 1 : 0) -
              (b.target.coherent && b.target.okAll ? 1 : 0))
          );
        default: {
          const exhaustive: never = id;
          return exhaustive;
        }
      }
    });
    return list;
  });

  const showTargetsCol = createMemo(
    () =>
      Boolean(props.originRecord?.bayes?.targetOpt) ||
      props.edges.some((e) => Boolean(e.target.bayes?.targetOpt)),
  );
  const originOptTargets = createMemo(() => props.originRecord?.bayes?.targetOpt?.optimal ?? null);

  return (
    <div class={styles.tblScroll}>
      <table class="ledger">
        <thead>
          <tr>
            <For each={COLUMNS}>
              {(col, idx) => (
                <>
                  <th class={cx(col.numeric && 'num')}>
                    <button type="button" class={styles.sortBtn} onClick={() => toggleSort(col.id)}>
                      <span>{col.label}</span>
                      <ArrowUpDown size={10} strokeWidth={1.8} />
                    </button>
                  </th>
                  <Show when={idx() === 0 && showTargetsCol()}>
                    <th
                      class="num"
                      title="Optimal 2P–6P point targets under this rule swap (with shift vs current ruleset)"
                    >
                      Targets (2P–6P)
                    </th>
                  </Show>
                </>
              )}
            </For>
          </tr>
        </thead>
        <tbody>
          <For each={sortedEdges()} keyed={(e) => `${e.axis}:${e.toValue}`}>
            {(e) => {
              const ghost = () => !e().target.coherent || !e().target.okAll;
              const edgeOpt = () => e().target.bayes?.targetOpt ?? null;
              const shift = () => {
                const base = originOptTargets();
                const cand = edgeOpt()?.optimal;
                return base && cand ? formatTargetShift(base, cand) : null;
              };
              const href = () => props.hrefForKey?.(e().target.key) ?? null;
              const handleRowClick = (ev: MouseEvent) => {
                if (ev.metaKey || ev.ctrlKey || ev.shiftKey || ev.altKey) return;
                if (ev.target instanceof Element && ev.target.closest('a, button')) return;
                props.onSelect(e().target.key);
              };
              return (
                <tr
                  class={cx(ghost() && 'is-ghost')}
                  onClick={handleRowClick}
                  onMouseEnter={() => props.onHover?.(e().target.key)}
                  onMouseLeave={() => props.onHover?.(null)}
                >
                  <td>
                    <Show
                      when={href()}
                      fallback={
                        <>
                          <span class={styles.axName}>{e().axisLabel}</span>
                          <span class={`mono ${styles.axSwap}`}>
                            {formatCompactAxisValue(e().axis, e().fromValue)} →{' '}
                            <strong>{formatCompactAxisValue(e().axis, e().toValue)}</strong>
                          </span>
                        </>
                      }
                    >
                      {(linkHref) => (
                        <a
                          href={linkHref()}
                          class={styles.rowLink}
                          onClick={(ev) => {
                            if (ev.metaKey || ev.ctrlKey || ev.shiftKey || ev.altKey) return;
                            ev.preventDefault();
                            props.onSelect(e().target.key);
                          }}
                        >
                          <span class={styles.axName}>{e().axisLabel}</span>
                          <span class={`mono ${styles.axSwap}`}>
                            {formatCompactAxisValue(e().axis, e().fromValue)} →{' '}
                            <strong>{formatCompactAxisValue(e().axis, e().toValue)}</strong>
                          </span>
                        </a>
                      )}
                    </Show>
                  </td>
                  <Show when={showTargetsCol()}>
                    <td class="num mono">
                      <Show when={edgeOpt()} fallback="—">
                        {(opt) => (
                          <div
                            title={
                              shift()?.changed
                                ? `Shift vs current: ${shift()!.compactDelta}`
                                : 'Same optimal targets as current ruleset'
                            }
                          >
                            <span>{formatTargetVector(opt().optimal)}</span>
                            <Show when={opt().atBounds.some(Boolean)}>
                              {' '}
                              <span
                                class="mark-tag mark-tag-caution"
                                title="One or more optimal targets hit a search bound"
                              >
                                bound
                              </span>
                            </Show>
                            <Show when={shift()?.changed}>
                              <div class={styles.targetShiftSub}>{shift()!.compactDelta}</div>
                            </Show>
                          </div>
                        )}
                      </Show>
                    </td>
                  </Show>
                  <td class={`num ${dClass(e().dEb)}`}>{formatSigned(e().dEb, 2)}</td>
                  <td class={`num ${dClass(e().dBgg)}`}>{formatSigned(e().dBgg, 3)}</td>
                  <td class={`num ${dClass(e().dCqrBgg)}`}>{formatSigned(e().dCqrBgg, 3)}</td>
                  <td
                    class="num mono"
                    title={
                      e().target.audience.cqr90
                        ? `Target CQR ${e().target.audience.cqrBgg?.toFixed(3)} · 90% [${e().target.audience.cqr90![0].toFixed(2)}, ${e().target.audience.cqr90![1].toFixed(2)}]`
                        : undefined
                    }
                  >
                    {e().target.audience.cqr80 && e().target.audience.probBgg750 !== undefined
                      ? `[${e().target.audience.cqr80![0].toFixed(2)}, ${e().target.audience.cqr80![1].toFixed(2)}] · ${(e().target.audience.probBgg750! * 100).toFixed(0)}%`
                      : '—'}
                  </td>
                  <td class={`num ${dClass(e().dLoss, true)}`}>{formatSigned(e().dLoss, 1)}</td>
                  <td class={`num ${dClass(e().dTeach, true)}`}>{formatSigned(e().dTeach, 2)}m</td>
                  <td class="num">
                    <Show
                      when={classifyConfidence(e().target) !== 'confident'}
                      fallback={e().target.ai.avgN}
                    >
                      <span
                        class="low-conf-mark"
                        title={
                          classifyConfidence(e().target) === 'estimated'
                            ? 'Low confidence (predicted, 0 games tested)'
                            : `Low confidence (${e().target.ai.avgN} games tested)`
                        }
                        aria-label="Low confidence"
                      >
                        ◌
                      </span>{' '}
                      {e().target.ai.avgN}
                    </Show>
                  </td>
                  <td>
                    <Show
                      when={e().target.coherent}
                      fallback={<span class="mark-tag mark-tag-caution">invalid</span>}
                    >
                      <Show
                        when={e().target.okAll}
                        fallback={<span class="mark-tag mark-tag-caution">failed</span>}
                      >
                        <Show
                          when={e().target.jointParetoStd}
                          fallback={<span class={`${styles.okTxt} mono`}>pass</span>}
                        >
                          <span class="mark-tag mark-tag-select">Top</span>
                        </Show>
                      </Show>
                    </Show>
                  </td>
                </tr>
              );
            }}
          </For>
          <Show when={props.edges.length === 0}>
            <tr>
              <td colspan={showTargetsCol() ? 10 : 9} class={styles.emptyRow}>
                No tested single-rule alternatives for this ruleset.
              </td>
            </tr>
          </Show>
        </tbody>
      </table>
    </div>
  );
}
