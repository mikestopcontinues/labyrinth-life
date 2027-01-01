<script lang="ts">
  import GitCommitHorizontal from '@lucide/svelte/icons/git-commit-horizontal';
  import Heart from '@lucide/svelte/icons/heart';
  import Pin from '@lucide/svelte/icons/pin';
  import PinOff from '@lucide/svelte/icons/pin-off';
  import Star from '@lucide/svelte/icons/star';
  import TriangleAlert from '@lucide/svelte/icons/triangle-exclamation-point';
  import Undo2 from '@lucide/svelte/icons/undo-2';
  import styles from '~/lib/components/RulesetSentence.module.css';
  import { formatSoloSigned2 } from '~/lib/domain/soloCharts';
  import type {
    SoloTunerAxis,
    SoloTunerEval,
    SoloTunerOption,
    SoloTunerResponse,
  } from '~/lib/domain/soloTunerSchemas';
  import { Badge, Button, Plate, SegmentedControl } from '~/ui/svelte';
  import SoloClauseEditor from './SoloClauseEditor.svelte';
  import type { SoloTunerMetric } from './soloTunerTypes';

  const GROUP_ORDER = ['Shared', 'Mode Rules', 'Threat & Pace'] as const;

  interface Props {
    readonly tuner: SoloTunerResponse;
    readonly metric: SoloTunerMetric;
    readonly pending?: boolean;
    readonly previousEval?: SoloTunerEval | null;
    readonly isPinnedBaseline: boolean;
    readonly hasBaseline: boolean;
    readonly canGoBack: boolean;
    readonly onSelectMode: (modeId: string) => void;
    readonly onSelectOption: (axisName: string, opt: SoloTunerOption) => void;
    readonly onTogglePin: () => void;
    readonly onBack: () => void;
    readonly onJumpTarget: (cellKey: string, configId: string) => void;
  }

  let {
    tuner,
    metric,
    pending = false,
    previousEval = null,
    isPinnedBaseline,
    hasBaseline,
    canGoBack,
    onSelectMode,
    onSelectOption,
    onTogglePin,
    onBack,
    onJumpTarget,
  }: Props = $props();

  const modeOptions = $derived(
    tuner.spaceMeta.modes.map((m) => ({ value: m.modeId, label: m.label })),
  );

  const groupedAxes = $derived.by(() => {
    const axes = tuner.axes ?? [];
    const byGroup = new Map<string, SoloTunerAxis[]>();
    for (const ax of axes) {
      const list = byGroup.get(ax.group);
      if (list) list.push(ax);
      else byGroup.set(ax.group, [ax]);
    }
    const ordered: { group: string; axes: SoloTunerAxis[] }[] = [];
    for (const g of GROUP_ORDER) {
      const list = byGroup.get(g);
      if (list && list.length > 0) {
        ordered.push({ group: g, axes: list });
        byGroup.delete(g);
      }
    }
    for (const [g, list] of byGroup) {
      ordered.push({ group: g, axes: list });
    }
    return ordered;
  });

  const selected = $derived(tuner.selected ?? null);

  const compareRef = $derived.by<{
    label: string;
    dScore: number;
    dBgg: number;
    dUplift: number;
  } | null>(() => {
    if (!selected) return null;
    if (tuner.deltas && tuner.baseline && tuner.baseline.cellKey !== selected.cellKey) {
      return {
        label: 'vs baseline',
        dScore: tuner.deltas.soloScore,
        dBgg: tuner.deltas.soloBgg,
        dUplift: tuner.deltas.sharedBoxUplift,
      };
    }
    if (previousEval && previousEval.cellKey !== selected.cellKey) {
      return {
        label: 'vs prev',
        dScore: selected.soloScore - previousEval.soloScore,
        dBgg: selected.soloBgg - previousEval.soloBgg,
        dUplift: selected.sharedBoxUplift - previousEval.sharedBoxUplift,
      };
    }
    return null;
  });

  const jumpTargets = $derived(tuner.jumpTargets ?? tuner.globalJumpTargets ?? null);
  const isSurrogate = $derived(selected?.source === 'surrogate');
</script>

<Plate class={styles.sentenceBar} aria-label="Active solo ruleset configurator">
  <div class={styles.commandRow} style="padding-top: 0; border-top: 0;">
    <SegmentedControl
      aria-label="Select 1P solo mode"
      options={modeOptions}
      value={tuner.modeId ?? modeOptions[0]?.value ?? ''}
      onchange={onSelectMode}
    />
    {#if pending}
      <span class={[styles.outcomeRef, 'mono']}>Updating…</span>
    {/if}
  </div>

  {#if !tuner.coherent && tuner.forbiddenReason}
    <div
      role="alert"
      style="display: flex; align-items: center; gap: 8px; color: var(--delta-neg); font-size: 12px;"
    >
      <TriangleAlert size={14} strokeWidth={2} aria-hidden="true" />
      <span>{tuner.forbiddenReason}</span>
    </div>
  {/if}

  <div class={styles.categoryRows}>
    <div class={styles.categoryRow}>
      {#each groupedAxes as grp (grp.group)}
        <div class={styles.catGroup}>
          <span class={['eyebrow', styles.catLabel]}>{grp.group}</span>
          <div class={styles.catChips}>
            {#each grp.axes as ax (ax.name)}
              <SoloClauseEditor axis={ax} {metric} {onSelectOption} />
            {/each}
          </div>
        </div>
      {/each}
    </div>
  </div>

  {#if selected}
    <div class={styles.outcomeStrip} aria-label="Live solo outcome preview">
      <div class={styles.outcomeMetric}>
        <span class="eyebrow">SoloScore</span>
        <div class={[styles.outcomeValue, 'mono']}>
          <strong>{selected.soloScore.toFixed(1)}</strong>
          {#if isSurrogate}
            <span class={styles.outcomeCi}>±{selected.soloScoreSd.toFixed(1)}</span>
          {/if}
          {#if compareRef}
            <span class={[compareRef.dScore >= 0 ? 'delta-pos' : 'delta-neg', styles.outcomeDelta]}>
              {formatSoloSigned2(compareRef.dScore)}
            </span>
          {/if}
        </div>
      </div>

      <div class={styles.outcomeMetric}>
        <span class="eyebrow">1P Appeal (BGG)</span>
        <div class={[styles.outcomeValue, 'mono']}>
          <strong>{selected.soloBgg.toFixed(2)}</strong>
          {#if isSurrogate}
            <span class={styles.outcomeCi}>±{selected.soloBggSd.toFixed(2)}</span>
          {/if}
          {#if compareRef}
            <span class={[compareRef.dBgg >= 0 ? 'delta-pos' : 'delta-neg', styles.outcomeDelta]}>
              {formatSoloSigned2(compareRef.dBgg)}
            </span>
          {/if}
        </div>
      </div>

      <div class={styles.outcomeMetric}>
        <span class="eyebrow">Shared-Box Uplift</span>
        <div class={[styles.outcomeValue, 'mono']}>
          <strong>{formatSoloSigned2(selected.sharedBoxUplift)}</strong>
          <span class={styles.outcomeCi}>Box {selected.combinedBoxBgg.toFixed(2)}</span>
          {#if compareRef}
            <span
              class={[compareRef.dUplift >= 0 ? 'delta-pos' : 'delta-neg', styles.outcomeDelta]}
            >
              {formatSoloSigned2(compareRef.dUplift)}
            </span>
          {/if}
        </div>
      </div>

      <div class={styles.outcomeBadges}>
        {#if compareRef}
          <span class={[styles.outcomeRef, 'mono']}>{compareRef.label}</span>
        {/if}
        {#if selected.winRate !== null}
          <span class={[styles.outcomeRef, 'mono']}>
            Win {(selected.winRate * 100).toFixed(1)}%
          </span>
        {/if}
        {#if isSurrogate}
          <Badge tone="caution">Surrogate estimate · 0g</Badge>
        {:else}
          <Badge tone={selected.fidelity === 'high' ? 'accent' : 'neutral'}>
            {selected.fidelity === 'high'
              ? `High · ${selected.gamesTested}g`
              : `Screen · ${selected.gamesTested}g`}
          </Badge>
        {/if}
        <Badge tone={selected.activeInSweep ? 'baseline' : 'caution'}>
          {selected.activeInSweep ? 'In sweep' : 'Paused in sweep'}
        </Badge>
      </div>
    </div>
  {/if}

  <div class={styles.commandRow}>
    <div class={styles.cmdGroup}>
      <Button
        active={
          Boolean(jumpTargets?.bestScore) && selected?.cellKey === jumpTargets?.bestScore?.cellKey
        }
        aria-pressed={
          Boolean(jumpTargets?.bestScore) && selected?.cellKey === jumpTargets?.bestScore?.cellKey
            ? 'true'
            : 'false'
        }
        disabled={!jumpTargets?.bestScore}
        onclick={() => {
          const t = jumpTargets?.bestScore;
          if (t) onJumpTarget(t.cellKey, t.configId);
        }}
      >
        <Star size={12} strokeWidth={1.8} aria-hidden="true" />
        <span>Best SoloScore</span>
        {#if jumpTargets?.bestScore}
          <span class={['mono', styles.cmdScore]}>
            {jumpTargets.bestScore.soloScore.toFixed(1)}
          </span>
        {/if}
      </Button>

      <Button
        active={
          Boolean(jumpTargets?.bestAppeal) && selected?.cellKey === jumpTargets?.bestAppeal?.cellKey
        }
        aria-pressed={
          Boolean(jumpTargets?.bestAppeal) && selected?.cellKey === jumpTargets?.bestAppeal?.cellKey
            ? 'true'
            : 'false'
        }
        disabled={!jumpTargets?.bestAppeal}
        onclick={() => {
          const t = jumpTargets?.bestAppeal;
          if (t) onJumpTarget(t.cellKey, t.configId);
        }}
      >
        <Heart size={12} strokeWidth={1.8} aria-hidden="true" />
        <span>Best 1P appeal</span>
        {#if jumpTargets?.bestAppeal}
          <span class={['mono', styles.cmdScore]}>{jumpTargets.bestAppeal.soloBgg.toFixed(2)}</span>
        {/if}
      </Button>

      <Button
        active={
          Boolean(jumpTargets?.bestTradeoff) &&
          selected?.cellKey === jumpTargets?.bestTradeoff?.cellKey
        }
        aria-pressed={
          Boolean(jumpTargets?.bestTradeoff) &&
          selected?.cellKey === jumpTargets?.bestTradeoff?.cellKey
            ? 'true'
            : 'false'
        }
        disabled={!jumpTargets?.bestTradeoff}
        onclick={() => {
          const t = jumpTargets?.bestTradeoff;
          if (t) onJumpTarget(t.cellKey, t.configId);
        }}
      >
        <GitCommitHorizontal size={12} strokeWidth={1.8} aria-hidden="true" />
        <span>Best overall trade-off</span>
        {#if jumpTargets?.bestTradeoff}
          <span class={['mono', styles.cmdScore]}>
            {jumpTargets.bestTradeoff.soloScore.toFixed(0)} ·{' '}
            {jumpTargets.bestTradeoff.soloBgg.toFixed(2)}
          </span>
        {/if}
      </Button>
    </div>

    <div class={styles.cmdGroup}>
      <Button
        variant={isPinnedBaseline ? 'baseline' : 'default'}
        disabled={!selected}
        onclick={onTogglePin}
      >
        {#if isPinnedBaseline}
          <PinOff size={12} strokeWidth={1.8} aria-hidden="true" />
          <span>Unpin baseline</span>
        {:else}
          <Pin size={12} strokeWidth={1.8} aria-hidden="true" />
          <span>{hasBaseline ? 'Replace baseline' : 'Pin as baseline'}</span>
        {/if}
      </Button>

      <Button disabled={!canGoBack} onclick={onBack} title="Step back (Backspace)">
        <Undo2 size={12} strokeWidth={1.8} aria-hidden="true" />
        <span>Back</span>
      </Button>
    </div>
  </div>
</Plate>
