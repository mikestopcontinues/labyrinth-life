import { createMemo, For, Show } from 'solid-js';
import { cx } from '~/lib/client/cx';
import { aiMetricValue, classifyConfidence, type PeakEntry } from '~/lib/domain/landscape';
import { formatTargetVector, stripTrailingTargetsFromLabel } from '~/lib/domain/targetOverrides';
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
      const eb = aiMetricValue(p.record);
      lo = Math.min(lo, eb, p.record.ai.raw);
      hi = Math.max(hi, eb, p.record.ai.raw);
    }
    const pad = Math.max(0.8, (hi - lo) * 0.12);
    return { lo: Math.floor((lo - pad) * 2) / 2, hi: Math.ceil((hi + pad) * 2) / 2 };
  });

  const xPct = (val: number): number =>
    ((val - bounds().lo) / Math.max(0.1, bounds().hi - bounds().lo)) * 100;

  return (
    <div class={styles.dumbbellList}>
      <div class={styles.dbHead}>
        <span>Top ruleset peaks (ranked by 2–6P adjusted AI score)</span>
        <div class={`${styles.dbScale} mono`}>
          <span>{bounds().lo.toFixed(1)}</span>
          <span>Unadjusted ○ → 2–6P Adjusted ●</span>
          <span>{bounds().hi.toFixed(1)}</span>
        </div>
        <span class="num">Games</span>
        <span class="num">2–6P / Raw</span>
      </div>

      <For each={props.peaks}>
        {(entry) => {
          const r = entry.record;
          const eb = aiMetricValue(r);
          const left = () => Math.min(xPct(eb), xPct(r.ai.raw));
          const width = () => Math.abs(xPct(eb) - xPct(r.ai.raw));
          return (
            <button
              type="button"
              class={cx(styles.dbRow, r.key === props.selectedKey && styles.isActive)}
              onClick={() => props.onSelect(r.key)}
            >
              <div class={styles.dbLabel}>
                <span class={styles.dbTitle}>
                  {r.bayes?.targetOpt ? stripTrailingTargetsFromLabel(r.label) : r.label}
                </span>
                <span class={styles.dbFlags}>
                  <Show when={entry.isGlobal} fallback={<span class="mark-tag">Peak</span>}>
                    <span class="mark-tag mark-tag-select">Global</span>
                  </Show>
                  <Show when={r.bayes?.targetOpt}>
                    {(opt) => (
                      <span
                        class={cx('mark-tag', opt().atBounds.some(Boolean) && 'mark-tag-caution')}
                        title={`Optimal 2P–6P point targets over ${opt().range[0]}–${opt().range[1]} pts`}
                      >
                        T* {formatTargetVector(opt().optimal)}
                      </span>
                    )}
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
                  title={`Unadjusted ${r.ai.raw.toFixed(2)}`}
                />
                <span
                  class={cx(styles.pt, styles.ptEb, entry.isGlobal && styles.isGlobal)}
                  style={{ left: `${xPct(eb)}%` }}
                  title={`2–6P adjusted AI score ${eb.toFixed(2)}`}
                />
              </div>

              <span class={`num ${styles.dbN}`}>
                <Show when={entry.unconfirmed || classifyConfidence(r) !== 'confident'}>
                  <span
                    class="low-conf-mark"
                    title={
                      classifyConfidence(r) === 'estimated'
                        ? 'Low confidence (predicted, 0 games tested)'
                        : `Low confidence (${r.ai.avgN} games tested)`
                    }
                    aria-label="Low confidence"
                  >
                    ◌
                  </span>{' '}
                </Show>
                {r.ai.avgN}
              </span>
              <span class={`num ${styles.dbVals}`}>
                <strong>{eb.toFixed(2)}</strong>{' '}
                <span class={styles.rawVal}>/ {r.ai.raw.toFixed(1)}</span>
              </span>
            </button>
          );
        }}
      </For>
    </div>
  );
}
