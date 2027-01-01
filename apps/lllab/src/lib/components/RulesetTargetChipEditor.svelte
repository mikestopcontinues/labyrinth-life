<script lang="ts">
  import ChevronDown from '@lucide/svelte/icons/chevron-down';
  import { Popover } from 'bits-ui';
  import type { JointConfigDetail, JointRecord, TargetOpt } from '~/lib/domain/schemas';
  import {
    formatTargetVector,
    hasActiveTargetAtBound,
    monotonicDirectionLabel,
    targetsEqual,
    type TargetOverrideMap,
  } from '~/lib/domain/targetOverrides';
  import { Badge, Button } from '~/ui/svelte';
  import styles from './RulesetSentence.module.css';

  const PLAYERS = [2, 3, 4, 5] as const;

  interface Props {
    readonly record: JointRecord;
    readonly detail?: JointConfigDetail | null;
    readonly targetOpt: TargetOpt | null;
    readonly targetOverrides?: TargetOverrideMap;
    readonly onChangeTarget?: (players: number, target: number) => void;
    readonly onApplyMonotonic?: () => void;
    readonly onResetTargets?: () => void;
    readonly onFocusTargetCurves?: () => void;
  }

  let {
    record,
    detail,
    targetOpt,
    targetOverrides,
    onChangeTarget,
    onApplyMonotonic,
    onResetTargets,
    onFocusTargetCurves,
  }: Props = $props();

  let open = $state(false);

  const curves = $derived(detail?.targetCurves ?? []);
  const activeVec = $derived.by<readonly number[]>(() => {
    const ov = targetOverrides ?? {};
    if (targetOpt) {
      return PLAYERS.map((p, i) => ov[p] ?? targetOpt.optimal[i]!);
    }
    const cells = detail?.cells ?? record.cells;
    if (cells.length >= PLAYERS.length) {
      return PLAYERS.map((p) => ov[p] ?? cells.find((c) => c.p === p)?.t ?? 18);
    }
    return [24, 20, 18, 16];
  });

  const isOverridden = $derived(Boolean(targetOpt && !targetsEqual(activeVec, targetOpt.optimal)));
  const anyAtBound = $derived(hasActiveTargetAtBound(targetOpt));
  const monotonicDiffers = $derived(
    Boolean(targetOpt && !targetsEqual(targetOpt.optimal, targetOpt.monotonic)),
  );

  function targetsForPlayer(p: number): readonly number[] {
    const list = curves
      .filter((pt) => pt.players === p)
      .map((pt) => pt.target)
      .toSorted((a, b) => a - b);
    if (list.length > 0) return list;
    const range = targetOpt?.range ?? [10, 30];
    const out: number[] = [];
    for (let t = range[0]; t <= range[1]; t++) out.push(t);
    return out;
  }

  function stepPlayer(p: number, delta: number): void {
    const avail = targetsForPlayer(p);
    if (avail.length === 0) return;
    const cur = activeVec[p - 2] ?? avail[0]!;
    const idx = avail.indexOf(cur);
    const nextIdx = Math.max(0, Math.min(avail.length - 1, (idx >= 0 ? idx : 0) + delta));
    const nextT = avail[nextIdx];
    if (nextT !== undefined) onChangeTarget?.(p, nextT);
  }

  const playerRows = $derived(
    PLAYERS.map((p, idx) => {
      const curT = activeVec[idx]!;
      const optT = targetOpt?.optimal[idx];
      const avail = targetsForPlayer(p);
      return {
        p,
        curT,
        atMin: curT <= (avail[0] ?? curT),
        atMax: curT >= (avail.at(-1) ?? curT),
        diff: optT !== undefined ? curT - optT : 0,
        atBound: Boolean(targetOpt?.atBounds[idx]),
      };
    }),
  );
</script>

<Popover.Root bind:open>
  <Popover.Trigger
    class={[styles.clauseBtn, isOverridden && styles.clauseBtnOverridden]}
    aria-label={`Point targets: ${formatTargetVector(activeVec)}`}
    title="Per-player-count point targets (2P–5P) — click to inspect or override independently"
  >
    <span class="mono">{formatTargetVector(activeVec)}</span>
    {#if anyAtBound}
      <span
        class={styles.boundDot}
        title="One or more optimal targets hit a search range bound"
        aria-hidden="true"
      ></span>
    {/if}
    <ChevronDown size={11} strokeWidth={1.9} aria-hidden="true" />
  </Popover.Trigger>
  <Popover.Portal>
    <Popover.Content class="ll-popover" side="bottom" align="start" sideOffset={6}>
      <div class={styles.popHead}>
        <span class="eyebrow">Point Targets (2P–5P Independent)</span>
        <span class={styles.popDesc}>
          {targetOpt
            ? `Continuous optimization over ${targetOpt.range[0]}–${targetOpt.range[1]} pts. Step any player count to preview live dossier impact.`
            : 'Independent point target per player count.'}
        </span>
      </div>

      <div class={styles.targetPopList}>
        {#each playerRows as row (row.p)}
          <div class={styles.targetPopRow}>
            <span class={['mono', styles.targetPopP]}>
              <strong>{row.p}P</strong>
              {#if row.atBound}
                <Badge tone="caution">bound</Badge>
              {/if}
            </span>
            <div class={styles.miniStepper}>
              <button
                type="button"
                class={styles.miniStepBtn}
                disabled={row.atMin || !onChangeTarget}
                onclick={() => stepPlayer(row.p, -1)}
                aria-label={`Decrease ${row.p}P target`}
              >
                −
              </button>
              <span class={['mono', styles.miniStepVal]}>{row.curT}</span>
              <button
                type="button"
                class={styles.miniStepBtn}
                disabled={row.atMax || !onChangeTarget}
                onclick={() => stepPlayer(row.p, 1)}
                aria-label={`Increase ${row.p}P target`}
              >
                +
              </button>
            </div>
            <span class={['mono', styles.targetPopMeta]}>
              {#if row.diff !== 0}
                {row.diff > 0 ? `+${row.diff}` : `−${Math.abs(row.diff)}`} vs T*
              {:else}
                T*
              {/if}
            </span>
          </div>
        {/each}
      </div>

      <div class={styles.targetPopActions}>
        {#if monotonicDiffers && onApplyMonotonic && targetOpt}
          <Button onclick={() => onApplyMonotonic()}>
            Monotonic ({monotonicDirectionLabel(targetOpt.monotonic)})
          </Button>
        {/if}
        {#if isOverridden && onResetTargets}
          <Button onclick={() => onResetTargets()}>Reset to T*</Button>
        {/if}
        {#if onFocusTargetCurves}
          <Button
            variant="primary"
            onclick={() => {
              open = false;
              onFocusTargetCurves();
            }}
          >
            View curves ↓
          </Button>
        {/if}
      </div>
    </Popover.Content>
  </Popover.Portal>
</Popover.Root>
