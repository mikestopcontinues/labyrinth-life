import { ArrowUpDown, Search } from '@lucide/solid';
import { createEffect, createMemo, createSignal, For, onSettled, Show } from 'solid-js';
import * as v from 'valibot';
import { cx } from '~/lib/client/cx';
import { readStorage, writeStorage } from '~/lib/client/persisted';
import {
  aiMetricValue,
  hasFull5PlayerCounts,
  jointScoreForMode,
  type AiMetricMode,
} from '~/lib/domain/landscape';
import { isZeroTensionHazard } from '~/lib/domain/ruleset';
import type { JointRecord } from '~/lib/domain/schemas';
import styles from './LedgerTable.module.css';

export interface LedgerTableProps {
  records: readonly JointRecord[];
  selectedKey: string;
  baselineKey: string | null;
  aiMode?: AiMetricMode;
  onSelect: (key: string) => void;
  pageSize?: number;
}

type SortId =
  | 'label'
  | 'eb246'
  | 'raw'
  | 'avgN'
  | 'coalition'
  | 'lossPct'
  | 'ded'
  | 'teachMin'
  | 'turns'
  | 'jointScore';

interface SortSpec {
  id: SortId;
  desc: boolean;
}

const COLUMNS: readonly { id: SortId; label: string; numeric: boolean }[] = [
  { id: 'label', label: 'Ruleset', numeric: false },
  { id: 'eb246', label: 'AI (2·4·6P)', numeric: true },
  { id: 'raw', label: 'Unadj', numeric: true },
  { id: 'avgN', label: 'Games', numeric: true },
  { id: 'coalition', label: 'BGG', numeric: true },
  { id: 'lossPct', label: 'Setbacks', numeric: true },
  { id: 'ded', label: 'Dodges', numeric: true },
  { id: 'teachMin', label: 'Teach', numeric: true },
  { id: 'turns', label: 'Turns', numeric: true },
  { id: 'jointScore', label: 'Combined*', numeric: true },
];

const STORAGE_KEY = 'lllab-ledger-state-v1';

const SortIdSchema = v.picklist([
  'label',
  'eb246',
  'raw',
  'avgN',
  'coalition',
  'lossPct',
  'ded',
  'teachMin',
  'turns',
  'jointScore',
]);

const LedgerStorageSchema = v.object({
  sorting: v.optional(v.array(v.object({ id: SortIdSchema, desc: v.boolean() }))),
  globalFilter: v.optional(v.string()),
  pageIndex: v.optional(v.number()),
});

export function LedgerTable(props: LedgerTableProps) {
  const pageSize = () => props.pageSize ?? 25;
  const aiMode = (): AiMetricMode => props.aiMode ?? 'eb246';
  const isEb5 = () => aiMode() === 'eb5';
  const [sort, setSort] = createSignal<SortSpec>({ id: 'eb246', desc: true });
  const [globalFilter, setGlobalFilter] = createSignal('');
  const [pageIndex, setPageIndex] = createSignal(0);
  const [hydrated, setHydrated] = createSignal(false);

  onSettled(() => {
    const saved = readStorage(STORAGE_KEY, v.nullable(LedgerStorageSchema), null);
    if (saved) {
      if (saved.sorting?.[0]) setSort(saved.sorting[0]);
      if (typeof saved.globalFilter === 'string') setGlobalFilter(saved.globalFilter);
      if (typeof saved.pageIndex === 'number' && saved.pageIndex >= 0) {
        setPageIndex(saved.pageIndex);
      }
    }
    setHydrated(true);
  });

  createEffect(
    () => ({ h: hydrated(), s: sort(), gf: globalFilter(), pi: pageIndex() }),
    ({ h, s, gf, pi }) => {
      if (!h) return;
      writeStorage(STORAGE_KEY, { sorting: [s], globalFilter: gf, pageIndex: pi });
    },
  );

  function toggleSort(id: SortId) {
    setSort((prev) => (prev.id === id ? { id, desc: !prev.desc } : { id, desc: id !== 'label' }));
  }

  const filteredSorted = createMemo(() => {
    const q = globalFilter().trim().toLowerCase();
    const list = q
      ? props.records.filter(
          (r) =>
            r.label.toLowerCase().includes(q) ||
            r.key.toLowerCase().includes(q) ||
            r.tags.some((t) => t.toLowerCase().includes(q)),
        )
      : [...props.records];

    const { id, desc } = sort();
    const mode = aiMode();
    const dir = desc ? -1 : 1;
    list.sort((a, b) => {
      switch (id) {
        case 'label':
          return dir * a.label.localeCompare(b.label);
        case 'eb246':
          return (
            dir *
            (aiMetricValue(a, mode === 'eb5' ? 'eb5' : 'eb246') -
              aiMetricValue(b, mode === 'eb5' ? 'eb5' : 'eb246'))
          );
        case 'raw':
          return dir * (a.ai.raw - b.ai.raw);
        case 'avgN':
          return dir * (a.ai.avgN - b.ai.avgN);
        case 'coalition':
          return dir * (a.audience.coalition - b.audience.coalition);
        case 'lossPct':
          return dir * (a.ai.lossPct - b.ai.lossPct);
        case 'ded':
          return dir * (a.ai.ded - b.ai.ded);
        case 'teachMin':
          return dir * (a.audience.teachMin - b.audience.teachMin);
        case 'turns':
          return dir * (a.ai.turns - b.ai.turns);
        case 'jointScore':
          return dir * (jointScoreForMode(a, mode) - jointScoreForMode(b, mode));
        default: {
          const exhaustive: never = id;
          return exhaustive;
        }
      }
    });
    return list;
  });

  const pageCount = createMemo(() => Math.max(1, Math.ceil(filteredSorted().length / pageSize())));
  const clampedPage = createMemo(() => Math.min(pageIndex(), pageCount() - 1));
  const pageRows = createMemo(() => {
    const start = clampedPage() * pageSize();
    return filteredSorted().slice(start, start + pageSize());
  });

  return (
    <div class={styles.ledgerWrap}>
      <div class={styles.ledgerBar}>
        <label class={styles.searchBox}>
          <Search size={13} strokeWidth={1.8} />
          <input
            id="ledger-search"
            name="ledgerSearch"
            type="search"
            value={globalFilter()}
            onInput={(e) => {
              setGlobalFilter(e.currentTarget.value);
              setPageIndex(0);
            }}
            placeholder="Filter rulesets (e.g. pm9, dead-end, deviance, W3)…"
          />
        </label>
        <span class={`mono ${styles.barMeta}`}>
          {filteredSorted().length.toLocaleString()} / {props.records.length.toLocaleString()}{' '}
          rulesets · *Combined is a quick reference
        </span>
      </div>

      <div class={styles.tblScroll}>
        <table class="ledger">
          <thead>
            <tr>
              <For each={COLUMNS}>
                {(col) => (
                  <th class={cx(col.numeric && 'num')}>
                    <button type="button" class={styles.sortBtn} onClick={() => toggleSort(col.id)}>
                      <span>
                        {col.id === 'eb246' && isEb5()
                          ? 'AI (2–6P)'
                          : col.id === 'jointScore' && isEb5()
                            ? 'Combined (2–6P)*'
                            : col.label}
                      </span>
                      <ArrowUpDown size={10} strokeWidth={1.8} />
                    </button>
                  </th>
                )}
              </For>
            </tr>
          </thead>
          <tbody>
            <For each={pageRows()}>
              {(r) => {
                const isSel = () => r.key === props.selectedKey;
                const isBase = () => props.baselineKey === r.key;
                const isGhost = !r.coherent || !r.okAll;
                return (
                  <tr
                    class={cx(
                      isSel() && 'is-selected',
                      isBase() && !isSel() && 'is-baseline',
                      isGhost && 'is-ghost',
                    )}
                    onClick={() => props.onSelect(r.key)}
                  >
                    <td class={styles.labelCell}>
                      <span class={styles.lblMain}>{r.label}</span>
                      <span class={styles.lblFlags}>
                        <Show when={r.jointParetoStd}>
                          <span class="mark-tag mark-tag-select">Top</span>
                        </Show>
                        <Show when={hasFull5PlayerCounts(r)}>
                          <span class="mark-tag">2P–6P</span>
                        </Show>
                        <Show when={isZeroTensionHazard(r.axes.hazards)}>
                          <span class="mark-tag mark-tag-caution">no stakes</span>
                        </Show>
                        <Show
                          when={!r.coherent}
                          fallback={
                            <Show when={!r.okAll}>
                              <span class="mark-tag mark-tag-caution">failed</span>
                            </Show>
                          }
                        >
                          <span class="mark-tag mark-tag-caution">invalid</span>
                        </Show>
                        <Show when={r.tags.length > 0}>
                          <span class={`mono ${styles.tagTiny}`}>{r.tags.join(' ')}</span>
                        </Show>
                      </span>
                    </td>
                    <td class="num">
                      <strong>
                        {(isEb5() ? (r.ai.eb5 ?? r.ai.eb246) : r.ai.eb246).toFixed(2)}
                      </strong>
                    </td>
                    <td class="num">{r.ai.raw.toFixed(1)}</td>
                    <td class={cx('num', r.ai.avgN <= 36 && styles.lowN)}>{r.ai.avgN}</td>
                    <td class="num">{r.audience.coalition.toFixed(3)}</td>
                    <td class="num">{r.ai.lossPct.toFixed(1)}%</td>
                    <td class="num">{r.ai.ded.toFixed(2)}</td>
                    <td class="num">{r.audience.teachMin.toFixed(1)}m</td>
                    <td class="num">{r.ai.turns.toFixed(1)}</td>
                    <td class={`num ${styles.mutedCol}`}>
                      {jointScoreForMode(r, aiMode()).toFixed(2)}
                    </td>
                  </tr>
                );
              }}
            </For>
          </tbody>
        </table>
      </div>

      <div class={styles.pager}>
        <span class="mono">
          Page {clampedPage() + 1} of {pageCount()}
        </span>
        <div class={styles.pagerBtns}>
          <button
            type="button"
            class="btn"
            disabled={clampedPage() <= 0}
            onClick={() => setPageIndex(Math.max(0, clampedPage() - 1))}
          >
            Prev
          </button>
          <button
            type="button"
            class="btn"
            disabled={clampedPage() >= pageCount() - 1}
            onClick={() => setPageIndex(Math.min(pageCount() - 1, clampedPage() + 1))}
          >
            Next
          </button>
        </div>
      </div>
    </div>
  );
}
