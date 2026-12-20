import { createMemo, For, Show } from 'solid-js';
import { cx } from '$lib/client/cx';
import type { PeakEntry } from '$lib/domain/landscape';
import styles from './ShrinkageDumbbell.module.css';

export interface ShrinkageDumbbellProps {
  peaks: readonly PeakEntry[];
  selectedKey: string;
  onSelect: (key: string) => void;
}

export function ShrinkageDumbbell(props: ShrinkageDumbbellProps) {
  const bounds = createMemo(() => {
    let lo = Infinity;
    let hi = -Infinity;
    for (const p of props.peaks) {
      lo = Math.min(lo, p.record.ai.eb246, p.record.ai.raw);
      hi = Math.max(hi, p.record.ai.eb246, p.record.ai.raw);
    }
    const pad = Math.max(0.8, (hi - lo) * 0.12);
    return { lo: Math.floor((lo - pad) * 2) / 2, hi: Math.ceil((hi + pad) * 2) / 2 };
  });

  const xPct = (val: number): number =>
    ((val - bounds().lo) / Math.max(0.1, bounds().hi - bounds().lo)) * 100;

  return (
    <div class={styles.dumbbellList}>
      <div class={styles.dbHead}>
        <span>Local peak (ranked by EB246)</span>
        <div class={`${styles.dbScale} mono`}>
          <span>{bounds().lo.toFixed(1)}</span>
          <span>Raw ○ → EB246 ●</span>
          <span>{bounds().hi.toFixed(1)}</span>
        </div>
        <span class="num">N</span>
        <span class="num">EB / Raw</span>
      </div>

      <For each={props.peaks}>
        {(entry) => {
          const r = entry.record;
          const left = () => Math.min(xPct(r.ai.eb246), xPct(r.ai.raw));
          const width = () => Math.abs(xPct(r.ai.eb246) - xPct(r.ai.raw));
          return (
            <button
              type="button"
              class={cx(styles.dbRow, r.key === props.selectedKey && styles.isActive)}
              onClick={() => props.onSelect(r.key)}
            >
              <div class={styles.dbLabel}>
                <span class={styles.dbTitle}>{r.label}</span>
                <span class={styles.dbFlags}>
                  <Show
                    when={entry.isGlobal}
                    fallback={<span class="mark-tag">Peak</span>}
                  >
                    <span class="mark-tag mark-tag-select">Global</span>
                  </Show>
                  <Show when={entry.unconfirmed}>
                    <span class="mark-tag mark-tag-caution">Unconfirmed</span>
                  </Show>
                  <Show when={r.tags.length > 0}>
                    <span class={`${styles.tagTxt} mono`}>{r.tags.join(' ')}</span>
                  </Show>
                </span>
              </div>

              <div class={styles.dbTrack}>
                <span
                  class={styles.bar}
                  style={{ left: `${left()}%`, width: `${Math.max(0.5, width())}%` }}
                />
                <span
                  class={`${styles.pt} ${styles.ptRaw}`}
                  style={{ left: `${xPct(r.ai.raw)}%` }}
                  title={`Raw ${r.ai.raw.toFixed(2)}`}
                />
                <span
                  class={cx(styles.pt, styles.ptEb, entry.isGlobal && styles.isGlobal)}
                  style={{ left: `${xPct(r.ai.eb246)}%` }}
                  title={`EB246 ${r.ai.eb246.toFixed(2)}`}
                />
              </div>

              <span
                class={cx('num', styles.dbN, entry.unconfirmed && styles.isLow)}
              >
                {r.ai.avgN}
              </span>
              <span class={`num ${styles.dbVals}`}>
                <strong>{r.ai.eb246.toFixed(2)}</strong>{' '}
                <span class={styles.rawVal}>/ {r.ai.raw.toFixed(1)}</span>
              </span>
            </button>
          );
        }}
      </For>
    </div>
  );
}
