<script lang="ts">
  import { verdictLabel } from '~/lib/domain/cohorts';
  import { PLAYER_COUNT_COLORS } from '~/lib/domain/ruleset';
  import type { JointConfigDetail, JointRecord } from '~/lib/domain/schemas';
  import { getRecordTargetOpt, type TargetOverrideMap } from '~/lib/domain/targetOverrides';
  import styles from './PlayerCountStrip.module.css';

  interface Props {
    readonly record: JointRecord;
    readonly baseline?: JointRecord | null;
    readonly detail?: JointConfigDetail | null;
    readonly baselineDetail?: JointConfigDetail | null;
    readonly targetOverrides?: TargetOverrideMap;
  }

  let { record, baseline, detail, baselineDetail, targetOverrides }: Props = $props();

  const cells = $derived(detail?.cells ?? record.cells);
  const baseCells = $derived(baselineDetail?.cells ?? baseline?.cells ?? []);
  const pollRows = $derived(detail?.poll ?? record.audience.poll);
  const pollByP = $derived(new Map(pollRows.map((r) => [r.p, r])));
  const cellByP = $derived(new Map(cells.map((c) => [c.p, c])));
  const baseCellByP = $derived(new Map(baseCells.map((c) => [c.p, c])));
  const targetOpt = $derived(getRecordTargetOpt(record, detail));
  const baseTargetOpt = $derived(baseline ? getRecordTargetOpt(baseline, baselineDetail) : null);

  const playerRows = $derived.by(() =>
    ([2, 3, 4, 5] as const)
      .filter((p) => cellByP.has(p) || pollByP.has(p))
      .map((p) => {
        const row = pollByP.get(p);
        const cell = cellByP.get(p);
        const bcell = baseCellByP.get(p);
        const pIdx = p - 2;
        const targetPts = cell ? cell.t : targetOpt?.optimal[pIdx];
        const baseTargetPts = bcell ? bcell.t : baseTargetOpt?.optimal[pIdx];
        const targetDelta =
          targetPts !== undefined && baseTargetPts !== undefined && targetPts !== baseTargetPts
            ? targetPts - baseTargetPts
            : null;
        const delta = cell && bcell ? cell.pm - bcell.pm : null;
        return {
          p,
          row,
          cell,
          targetPts,
          targetDelta,
          isOverridden: targetOverrides?.[p] !== undefined,
          isAtBound: Boolean(targetOpt?.atBounds[pIdx]),
          delta,
        };
      }),
  );
</script>

<div class={styles.pstrip}>
  <div class={styles.pstripHead}>
    <span>Players</span>
    <span class="num" title="Point target for this player count">Pts</span>
    <span>BGG Poll</span>
    <span class="num">Time</span>
    <span class="num">Wait</span>
    <span class="num">AI</span>
  </div>

  {#each playerRows as entry (entry.p)}
    <div class={styles.pstripRow}>
      <div class={styles.pId}>
        <i
          class={styles.pSwatch}
          style:background={PLAYER_COUNT_COLORS[entry.p] ?? 'var(--ink-muted)'}
          aria-hidden="true"
        ></i>
        <span class="mono">{entry.p}P</span>
        {#if entry.row}
          <span class={styles.verdict}>{verdictLabel(entry.row.verdict)}</span>
        {/if}
      </div>

      <span
        class={['num', 'mono', styles.small, entry.isOverridden && styles.targetOverridden]}
        title={
          entry.isOverridden
            ? `Custom override target for ${entry.p}P`
            : entry.isAtBound
              ? `Optimal target for ${entry.p}P hit search range edge`
              : `Point target for ${entry.p}P`
        }
      >
        {#if entry.targetPts !== undefined}
          {entry.targetPts}
          {#if entry.isAtBound}
            <span class={styles.boundFlag} role="img" aria-label="At search bound">!</span>
          {/if}
          {#if entry.targetDelta !== null}
            <span class={styles.tDelta}>
              {entry.targetDelta > 0 ? `+${entry.targetDelta}` : `−${Math.abs(entry.targetDelta)}`}
            </span>
          {/if}
        {:else}
          <span class={styles.muted}>—</span>
        {/if}
      </span>

      {#if entry.row}
        <div
          class={styles.pollBar}
          role="img"
          aria-label={`${entry.p} players: ${entry.row.best.toFixed(0)}% best, ${entry.row.rec.toFixed(0)}% recommended, ${entry.row.notRec.toFixed(0)}% not recommended`}
          title={`Best ${entry.row.best.toFixed(1)}% · Rec ${entry.row.rec.toFixed(1)}% · Not Rec ${entry.row.notRec.toFixed(1)}%`}
        >
          <span class={[styles.seg, styles.segBest]} style:width={`${entry.row.best}%`}></span>
          <span class={[styles.seg, styles.segRec]} style:width={`${entry.row.rec}%`}></span>
          <span class={[styles.seg, styles.segNot]} style:width={`${entry.row.notRec}%`}></span>
        </div>
      {:else}
        <span class={['mono', styles.muted]}>Surrogate</span>
      {/if}

      <span class={['num', 'mono', styles.small]}>
        {#if entry.row}
          {entry.row.min}m
        {:else}
          <span class={styles.muted}>—</span>
        {/if}
      </span>
      <span class={['num', 'mono', styles.small]}>
        {#if entry.row}
          {entry.row.waitSec}s
        {:else}
          <span class={styles.muted}>—</span>
        {/if}
      </span>
      <span class={['num', 'mono', styles.small]}>
        {#if entry.cell}
          {entry.cell.pm.toFixed(1)}
          {#if entry.delta !== null && Math.abs(entry.delta) >= 0.1}
            {' '}
            <span class={entry.delta > 0 ? 'delta-pos' : 'delta-neg'}>
              ({entry.delta > 0 ? '+' : '−'}{Math.abs(entry.delta).toFixed(1)})
            </span>
          {/if}
        {:else}
          <span class={styles.muted}>—</span>
        {/if}
      </span>
    </div>
  {/each}

  <div class={styles.pstripLegend}>
    <span><i class={[styles.lsw, styles.segBest]} aria-hidden="true"></i> Best</span>
    <span><i class={[styles.lsw, styles.segRec]} aria-hidden="true"></i> Recommended</span>
    <span><i class={[styles.lsw, styles.segNot]} aria-hidden="true"></i> Not rec</span>
  </div>
</div>
