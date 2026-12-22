import { createMemo, For, Show } from 'solid-js';
import { verdictLabel } from '~/lib/domain/cohorts';
import { PLAYER_COUNT_COLORS } from '~/lib/domain/ruleset';
import type { JointConfigDetail, JointRecord } from '~/lib/domain/schemas';
import styles from './PlayerCountStrip.module.css';

export interface PlayerCountStripProps {
  record: JointRecord;
  baseline?: JointRecord | null;
  detail?: JointConfigDetail | null;
  baselineDetail?: JointConfigDetail | null;
}

export function PlayerCountStrip(props: PlayerCountStripProps) {
  const cells = createMemo(() => props.detail?.cells ?? props.record.cells);
  const baseCells = createMemo(() => props.baselineDetail?.cells ?? props.baseline?.cells ?? []);
  const pollRows = createMemo(() => props.detail?.poll ?? props.record.audience.poll);
  const pollByP = createMemo(() => new Map(pollRows().map((r) => [r.p, r])));
  const playerCounts = createMemo(() => pollRows().map((r) => r.p));
  const cellByP = createMemo(() => new Map(cells().map((c) => [c.p, c])));
  const baseCellByP = createMemo(() => new Map(baseCells().map((c) => [c.p, c])));

  return (
    <div class={styles.pstrip}>
      <div class={styles.pstripHead}>
        <span>Count</span>
        <span>BGG Poll (Best / Rec / Not)</span>
        <span class="num">Time</span>
        <span class="num">Wait</span>
        <span class="num">AI</span>
      </div>

      <For each={playerCounts()}>
        {(p) => {
          const row = createMemo(() => pollByP().get(p));
          const cell = () => cellByP().get(p);
          const bcell = () => baseCellByP().get(p);
          const delta = () => {
            const c = cell();
            const b = bcell();
            return c && b ? c.pm - b.pm : null;
          };
          return (
            <Show when={row()}>
              {(r) => (
                <div class={styles.pstripRow}>
                  <div class={styles.pId}>
                    <i
                      class={styles.pSwatch}
                      style={{ background: PLAYER_COUNT_COLORS[p] ?? 'var(--ink-muted)' }}
                    />
                    <span class="mono">{p}P</span>
                    <span class={styles.verdict}>{verdictLabel(r().verdict)}</span>
                  </div>

                  <div
                    class={styles.pollBar}
                    role="img"
                    aria-label={`${p} players: ${r().best.toFixed(0)}% best, ${r().rec.toFixed(0)}% recommended, ${r().notRec.toFixed(0)}% not recommended`}
                    title={`Best ${r().best.toFixed(1)}% · Rec ${r().rec.toFixed(1)}% · Not Rec ${r().notRec.toFixed(1)}%`}
                  >
                    <span
                      class={`${styles.seg} ${styles.segBest}`}
                      style={{ width: `${r().best}%` }}
                    />
                    <span
                      class={`${styles.seg} ${styles.segRec}`}
                      style={{ width: `${r().rec}%` }}
                    />
                    <span
                      class={`${styles.seg} ${styles.segNot}`}
                      style={{ width: `${r().notRec}%` }}
                    />
                  </div>

                  <span class={`num mono ${styles.small}`}>{r().min}m</span>
                  <span class={`num mono ${styles.small}`}>{r().waitSec}s</span>
                  <span class={`num mono ${styles.small}`}>
                    <Show when={cell()} fallback={<span class={styles.muted}>—</span>}>
                      {(c) => (
                        <>
                          {c().pm.toFixed(1)}
                          <Show when={delta() !== null && Math.abs(delta()!) >= 0.1}>
                            {' '}
                            <span class={delta()! > 0 ? 'delta-pos' : 'delta-neg'}>
                              ({delta()! > 0 ? '+' : '−'}
                              {Math.abs(delta()!).toFixed(1)})
                            </span>
                          </Show>
                        </>
                      )}
                    </Show>
                  </span>
                </div>
              )}
            </Show>
          );
        }}
      </For>

      <div class={styles.pstripLegend}>
        <span>
          <i class={`${styles.lsw} ${styles.segBest}`} /> Best
        </span>
        <span>
          <i class={`${styles.lsw} ${styles.segRec}`} /> Recommended
        </span>
        <span>
          <i class={`${styles.lsw} ${styles.segNot}`} /> Not rec
        </span>
      </div>
    </div>
  );
}
