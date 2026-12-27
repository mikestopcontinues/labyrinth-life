import { createMemo, For, Show } from 'solid-js';
import { verdictLabel } from '~/lib/domain/cohorts';
import { PLAYER_COUNT_COLORS } from '~/lib/domain/ruleset';
import type { JointConfigDetail, JointRecord } from '~/lib/domain/schemas';
import { getRecordTargetOpt, type TargetOverrideMap } from '~/lib/domain/targetOverrides';
import styles from './PlayerCountStrip.module.css';

export interface PlayerCountStripProps {
  record: JointRecord;
  baseline?: JointRecord | null;
  detail?: JointConfigDetail | null;
  baselineDetail?: JointConfigDetail | null;
  targetOverrides?: TargetOverrideMap;
}

export function PlayerCountStrip(props: PlayerCountStripProps) {
  const cells = createMemo(() => props.detail?.cells ?? props.record.cells);
  const baseCells = createMemo(() => props.baselineDetail?.cells ?? props.baseline?.cells ?? []);
  const pollRows = createMemo(() => props.detail?.poll ?? props.record.audience.poll);
  const pollByP = createMemo(() => new Map(pollRows().map((r) => [r.p, r])));
  const cellByP = createMemo(() => new Map(cells().map((c) => [c.p, c])));
  const playerCounts = createMemo(() =>
    ([2, 3, 4, 5] as const).filter((p) => cellByP().has(p) || pollByP().has(p)),
  );
  const baseCellByP = createMemo(() => new Map(baseCells().map((c) => [c.p, c])));
  const targetOpt = createMemo(() => getRecordTargetOpt(props.record, props.detail));
  const baseTargetOpt = createMemo(() =>
    props.baseline ? getRecordTargetOpt(props.baseline, props.baselineDetail) : null,
  );

  return (
    <div class={styles.pstrip}>
      <div class={styles.pstripHead}>
        <span>Players</span>
        <span class="num" title="Point target for this player count">
          Pts
        </span>
        <span>BGG Poll</span>
        <span class="num">Time</span>
        <span class="num">Wait</span>
        <span class="num">AI</span>
      </div>

      <For each={playerCounts()}>
        {(p) => {
          const row = createMemo(() => pollByP().get(p));
          const cell = () => cellByP().get(p);
          const bcell = () => baseCellByP().get(p);
          const pIdx = () => p - 2;
          const targetPts = () => {
            const c = cell();
            if (c) return c.t;
            return targetOpt()?.optimal[pIdx()];
          };
          const baseTargetPts = () => {
            const bc = bcell();
            if (bc) return bc.t;
            return baseTargetOpt()?.optimal[pIdx()];
          };
          const targetDelta = () => {
            const t = targetPts();
            const bt = baseTargetPts();
            return t !== undefined && bt !== undefined && t !== bt ? t - bt : null;
          };
          const isOverridden = () => props.targetOverrides?.[p] !== undefined;
          const isAtBound = () => Boolean(targetOpt()?.atBounds[pIdx()]);
          const delta = () => {
            const c = cell();
            const b = bcell();
            return c && b ? c.pm - b.pm : null;
          };
          return (
            <div class={styles.pstripRow}>
              <div class={styles.pId}>
                <i
                  class={styles.pSwatch}
                  style={{ background: PLAYER_COUNT_COLORS[p] ?? 'var(--ink-muted)' }}
                />
                <span class="mono">{p}P</span>
                <Show when={row()}>
                  {(r) => <span class={styles.verdict}>{verdictLabel(r().verdict)}</span>}
                </Show>
              </div>

              <span
                class={`num mono ${styles.small} ${isOverridden() ? styles.targetOverridden : ''}`}
                title={
                  isOverridden()
                    ? `Custom override target for ${p}P`
                    : isAtBound()
                      ? `Optimal target for ${p}P hit search range edge`
                      : `Point target for ${p}P`
                }
              >
                <Show
                  when={targetPts() !== undefined}
                  fallback={<span class={styles.muted}>—</span>}
                >
                  {targetPts()}
                  <Show when={isAtBound()}>
                    <span class={styles.boundFlag} aria-label="At search bound">
                      !
                    </span>
                  </Show>
                  <Show when={targetDelta() !== null}>
                    <span class={styles.tDelta}>
                      {targetDelta()! > 0 ? `+${targetDelta()!}` : `−${Math.abs(targetDelta()!)}`}
                    </span>
                  </Show>
                </Show>
              </span>

              <Show when={row()} fallback={<span class={`mono ${styles.muted}`}>Surrogate</span>}>
                {(r) => (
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
                )}
              </Show>

              <span class={`num mono ${styles.small}`}>
                <Show when={row()} fallback={<span class={styles.muted}>—</span>}>
                  {(r) => `${r().min}m`}
                </Show>
              </span>
              <span class={`num mono ${styles.small}`}>
                <Show when={row()} fallback={<span class={styles.muted}>—</span>}>
                  {(r) => `${r().waitSec}s`}
                </Show>
              </span>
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
