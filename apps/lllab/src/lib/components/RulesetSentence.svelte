<script lang="ts">
  import GitCommitHorizontal from '@lucide/svelte/icons/git-commit-horizontal';
  import Heart from '@lucide/svelte/icons/heart';
  import Pin from '@lucide/svelte/icons/pin';
  import PinOff from '@lucide/svelte/icons/pin-off';
  import Star from '@lucide/svelte/icons/star';
  import Undo2 from '@lucide/svelte/icons/undo-2';
  import { formatSigned, type DeltaMetricKey, type DialLadderRow } from '~/lib/domain/landscape';
  import type { DatasetEpoch, JointConfigDetail, JointRecord } from '~/lib/domain/schemas';
  import {
    getRecordTargetOpt,
    isDecoupledTargetRecord,
    type TargetOverrideMap,
  } from '~/lib/domain/targetOverrides';
  import { Badge, Button, Plate } from '~/ui/svelte';
  import RulesetClauseEditor from './RulesetClauseEditor.svelte';
  import RulesetTargetChipEditor from './RulesetTargetChipEditor.svelte';
  import styles from './RulesetSentence.module.css';

  interface JumpTargetMeta {
    readonly key: string | null;
    readonly scoreText: string | null;
    readonly label?: string;
    readonly title?: string;
  }

  interface Props {
    readonly record: JointRecord;
    readonly effectiveRecord?: JointRecord | null;
    readonly previousRecord?: JointRecord | null;
    readonly baseline: JointRecord | null;
    readonly detail?: JointConfigDetail | null;
    readonly targetOverrideActive?: boolean;
    readonly ladder: readonly DialLadderRow[];
    readonly metric: DeltaMetricKey;
    readonly epoch?: DatasetEpoch;
    readonly canGoBack: boolean;
    readonly targetOverrides?: TargetOverrideMap;
    readonly onChangeTarget?: (players: number, target: number) => void;
    readonly onApplyMonotonic?: () => void;
    readonly onResetTargets?: () => void;
    readonly onFocusTargetCurves?: () => void;
    readonly onSelect: (key: string) => void;
    readonly onBack: () => void;
    readonly onTogglePin: () => void;
    readonly bestAiTarget?: JumpTargetMeta;
    readonly bestAudienceTarget?: JumpTargetMeta;
    readonly bestTradeoffTarget?: JumpTargetMeta;
    readonly onJumpGlobalBest: () => void;
    readonly onJumpBestAudience: () => void;
    readonly onJumpPareto: () => void;
  }

  let {
    record,
    effectiveRecord,
    previousRecord,
    baseline,
    detail,
    targetOverrideActive = false,
    ladder,
    metric,
    epoch,
    canGoBack,
    targetOverrides,
    onChangeTarget,
    onApplyMonotonic,
    onResetTargets,
    onFocusTargetCurves,
    onSelect,
    onBack,
    onTogglePin,
    bestAiTarget,
    bestAudienceTarget,
    bestTradeoffTarget,
    onJumpGlobalBest,
    onJumpBestAudience,
    onJumpPareto,
  }: Props = $props();

  const isPinned = $derived(baseline?.key === record.key);
  const higherIsBetter = $derived(metric !== 'lossPct' && metric !== 'teachMin');
  const decimals = $derived(metric === 'cqrBgg' ? 3 : metric === 'teachMin' ? 2 : 1);
  const rowByAxis = $derived(new Map(ladder.map((r) => [r.axis, r])));
  const targetOpt = $derived(getRecordTargetOpt(record, detail));
  const decoupledTargets = $derived(isDecoupledTargetRecord(record, detail));

  const outcomeRec = $derived(effectiveRecord ?? record);
  const compareRef = $derived.by<{ label: string; record: JointRecord } | null>(() => {
    if (baseline && baseline.key !== record.key) {
      return { label: 'vs baseline', record: baseline };
    }
    if (previousRecord && previousRecord.key !== record.key) {
      return { label: 'vs prev', record: previousRecord };
    }
    if (targetOverrideActive && effectiveRecord) {
      return { label: 'vs T*', record };
    }
    return null;
  });

  const outcomeEb5 = $derived(outcomeRec.ai.eb5 ?? outcomeRec.ai.eb246);
  const outcomeAiCiHalf = $derived.by(() => {
    const { ci90Lo, ci90Hi } = outcomeRec.ai;
    return ci90Lo !== undefined && ci90Hi !== undefined ? (ci90Hi - ci90Lo) / 2 : null;
  });
  const outcomeBgg = $derived(outcomeRec.audience.cqrBgg ?? outcomeRec.audience.coalition);
  const outcomeBggCiHalf = $derived.by(() => {
    const ci = outcomeRec.audience.cqr90;
    return ci ? (ci[1] - ci[0]) / 2 : null;
  });
  const outcomeJoint = $derived(outcomeRec.jointScore5p ?? outcomeRec.jointScore);
  const isSurrogateOutcome = $derived(outcomeRec.bayes?.source === 'surrogate');
  const outcomeDeltas = $derived.by(() => {
    if (!compareRef) return null;
    const refEb5 = compareRef.record.ai.eb5 ?? compareRef.record.ai.eb246;
    const refBgg = compareRef.record.audience.cqrBgg ?? compareRef.record.audience.coalition;
    const refJoint = compareRef.record.jointScore5p ?? compareRef.record.jointScore;
    return {
      label: compareRef.label,
      dEb5: outcomeEb5 - refEb5,
      dBgg: outcomeBgg - refBgg,
      dJoint: outcomeJoint - refJoint,
    };
  });
</script>

<Plate class={styles.sentenceBar} aria-label="Active ruleset controls">
  <div class={styles.categoryRows}>
    <div class={styles.categoryRow}>
      <div class={styles.catGroup}>
        <span class={['eyebrow', styles.catLabel]} data-cat-label="">Table &amp; Movement</span>
        <div class={styles.catChips}>
          <RulesetClauseEditor
            axis="board"
            {record}
            row={rowByAxis.get('board')}
            {epoch}
            {higherIsBetter}
            {decimals}
            {onSelect}
          />
          <RulesetClauseEditor
            axis="fresh_hex"
            {record}
            row={rowByAxis.get('fresh_hex')}
            {epoch}
            {higherIsBetter}
            {decimals}
            {onSelect}
          />
        </div>
      </div>

      <div class={styles.catGroup}>
        <span class={['eyebrow', styles.catLabel]} data-cat-label="">Hazards</span>
        <div class={styles.catChips}>
          <RulesetClauseEditor
            axis="hazard_move"
            compact
            {record}
            row={rowByAxis.get('hazard_move')}
            {epoch}
            {higherIsBetter}
            {decimals}
            {onSelect}
          />
        </div>
      </div>

      <div class={styles.catGroup}>
        <span class={['eyebrow', styles.catLabel]} data-cat-label="">Void Swap</span>
        <div class={styles.catChips}>
          <RulesetClauseEditor
            axis="goal_swap"
            {record}
            row={rowByAxis.get('goal_swap')}
            {epoch}
            {higherIsBetter}
            {decimals}
            {onSelect}
          />
        </div>
      </div>
    </div>

    <div class={styles.categoryRow}>
      <div class={styles.catGroup}>
        <span class={['eyebrow', styles.catLabel]} data-cat-label="">Endgame</span>
        <div class={styles.catChips}>
          <RulesetClauseEditor
            axis="chapters_mode"
            {record}
            row={rowByAxis.get('chapters_mode')}
            {epoch}
            {higherIsBetter}
            {decimals}
            {onSelect}
          />
          {#if decoupledTargets}
            <RulesetTargetChipEditor
              {record}
              {detail}
              {targetOpt}
              {targetOverrides}
              {onChangeTarget}
              {onApplyMonotonic}
              {onResetTargets}
              {onFocusTargetCurves}
            />
          {:else}
            <RulesetClauseEditor
              axis="target_offset"
              compact
              {record}
              row={rowByAxis.get('target_offset')}
              {epoch}
              {higherIsBetter}
              {decimals}
              {onSelect}
            />
          {/if}
        </div>
      </div>
    </div>

    <div class={styles.categoryRow}>
      <div class={styles.catGroup}>
        <span class={['eyebrow', styles.catLabel]} data-cat-label="">Powers</span>
        <div class={styles.catChips}>
          <RulesetClauseEditor
            axis="sanctuary_slot"
            {record}
            row={rowByAxis.get('sanctuary_slot')}
            {epoch}
            {higherIsBetter}
            {decimals}
            {onSelect}
          />
          {#if record.axes.sanctuary_slot !== 'none'}
            <RulesetClauseEditor
              axis="sanctuary_mode"
              {record}
              row={rowByAxis.get('sanctuary_mode')}
              {epoch}
              {higherIsBetter}
              {decimals}
              {onSelect}
            />
          {/if}
          {#if record.axes.sanctuary_slot !== 'luck'}
            <RulesetClauseEditor
              axis="luck"
              {record}
              row={rowByAxis.get('luck')}
              {epoch}
              {higherIsBetter}
              {decimals}
              {onSelect}
            />
          {/if}
          {#if record.axes.sanctuary_slot !== 'philosophy'}
            <RulesetClauseEditor
              axis="philosophy_mode"
              {record}
              row={rowByAxis.get('philosophy_mode')}
              {epoch}
              {higherIsBetter}
              {decimals}
              {onSelect}
            />
          {/if}
          <RulesetClauseEditor
            axis="command"
            {record}
            row={rowByAxis.get('command')}
            {epoch}
            {higherIsBetter}
            {decimals}
            {onSelect}
          />
          <RulesetClauseEditor
            axis="stealth_mode"
            {record}
            row={rowByAxis.get('stealth_mode')}
            {epoch}
            {higherIsBetter}
            {decimals}
            {onSelect}
          />
          <RulesetClauseEditor
            axis="charm_mode"
            {record}
            row={rowByAxis.get('charm_mode')}
            {epoch}
            {higherIsBetter}
            {decimals}
            {onSelect}
          />
          <RulesetClauseEditor
            axis="side_hustle_mode"
            {record}
            row={rowByAxis.get('side_hustle_mode')}
            {epoch}
            {higherIsBetter}
            {decimals}
            {onSelect}
          />
          <RulesetClauseEditor
            axis="greed_reinvention"
            {record}
            row={rowByAxis.get('greed_reinvention')}
            {epoch}
            {higherIsBetter}
            {decimals}
            {onSelect}
          />
        </div>
      </div>
    </div>
  </div>

  <div class={styles.outcomeStrip} role="region" aria-label="Live ruleset outcome preview">
    <div class={styles.outcomeMetric}>
      <span class="eyebrow">AI Balance (eb5)</span>
      <div class={[styles.outcomeValue, 'mono']}>
        <strong>{outcomeEb5.toFixed(1)}</strong>
        {#if outcomeAiCiHalf !== null}
          <span class={styles.outcomeCi}>±{outcomeAiCiHalf.toFixed(1)}</span>
        {/if}
        {#if outcomeDeltas}
          <span class={[outcomeDeltas.dEb5 >= 0 ? 'delta-pos' : 'delta-neg', styles.outcomeDelta]}>
            {formatSigned(outcomeDeltas.dEb5, 1)}
          </span>
        {/if}
      </div>
    </div>

    <div class={styles.outcomeMetric}>
      <span class="eyebrow">Player Appeal (BGG v3)</span>
      <div class={[styles.outcomeValue, 'mono']}>
        <strong>{outcomeBgg.toFixed(2)}</strong>
        {#if outcomeBggCiHalf !== null}
          <span class={styles.outcomeCi}>±{outcomeBggCiHalf.toFixed(2)}</span>
        {/if}
        {#if outcomeDeltas}
          <span class={[outcomeDeltas.dBgg >= 0 ? 'delta-pos' : 'delta-neg', styles.outcomeDelta]}>
            {formatSigned(outcomeDeltas.dBgg, 2)}
          </span>
        {/if}
      </div>
    </div>

    <div class={styles.outcomeMetric}>
      <span class="eyebrow">Overall (Joint 5P)</span>
      <div class={[styles.outcomeValue, 'mono']}>
        <strong>{outcomeJoint.toFixed(1)}</strong>
        {#if outcomeDeltas}
          <span
            class={[outcomeDeltas.dJoint >= 0 ? 'delta-pos' : 'delta-neg', styles.outcomeDelta]}
          >
            {formatSigned(outcomeDeltas.dJoint, 1)}
          </span>
        {/if}
      </div>
    </div>

    <div class={styles.outcomeBadges}>
      {#if outcomeDeltas}
        <span class={[styles.outcomeRef, 'mono']}>{outcomeDeltas.label}</span>
      {/if}
      {#if isSurrogateOutcome}
        <Badge tone="caution">Surrogate estimate · 0g</Badge>
      {:else}
        <Badge>Measured · {outcomeRec.ai.avgN}g</Badge>
      {/if}
      <Badge tone={outcomeRec.okAll && outcomeRec.coherent ? 'accent' : 'caution'}>
        {outcomeRec.okAll && outcomeRec.coherent ? 'Pass' : 'Fails checks'}
      </Badge>
      {#if targetOverrideActive}
        <Badge tone="baseline">Target override</Badge>
      {/if}
    </div>
  </div>

  <div class={styles.commandRow}>
    <div class={styles.cmdGroup}>
      <Button
        active={bestAiTarget?.key === record.key}
        disabled={!bestAiTarget?.key}
        aria-pressed={bestAiTarget?.key === record.key}
        title={
          bestAiTarget?.key === record.key
            ? 'Already viewing the top AI score in active filters'
            : (bestAiTarget?.title ?? 'Jump to highest AI score in active filters')
        }
        onclick={onJumpGlobalBest}
      >
        <Star size={12} strokeWidth={1.8} aria-hidden="true" />
        <span>{bestAiTarget?.label ?? 'Best AI score'}</span>
        {#if bestAiTarget?.scoreText}
          <span class={['mono', styles.cmdScore]}>{bestAiTarget.scoreText}</span>
        {/if}
      </Button>
      <Button
        active={bestAudienceTarget?.key === record.key}
        disabled={!bestAudienceTarget?.key}
        aria-pressed={bestAudienceTarget?.key === record.key}
        title={
          bestAudienceTarget?.key === record.key
            ? 'Already viewing the top player appeal ruleset in active filters'
            : (bestAudienceTarget?.title ??
              'Jump to highest player appeal ruleset in active filters')
        }
        onclick={onJumpBestAudience}
      >
        <Heart size={12} strokeWidth={1.8} aria-hidden="true" />
        <span>{bestAudienceTarget?.label ?? 'Best player appeal'}</span>
        {#if bestAudienceTarget?.scoreText}
          <span class={['mono', styles.cmdScore]}>{bestAudienceTarget.scoreText}</span>
        {/if}
      </Button>
      <Button
        active={bestTradeoffTarget?.key === record.key}
        disabled={!bestTradeoffTarget?.key}
        aria-pressed={bestTradeoffTarget?.key === record.key}
        title={
          bestTradeoffTarget?.key === record.key
            ? 'Already viewing the best combined (2P–5P) trade-off in active filters'
            : (bestTradeoffTarget?.title ??
              'Jump to best combined (2P–5P) AI + player appeal trade-off in active filters')
        }
        onclick={onJumpPareto}
      >
        <GitCommitHorizontal size={12} strokeWidth={1.8} aria-hidden="true" />
        <span>{bestTradeoffTarget?.label ?? 'Best overall trade-off'}</span>
        {#if bestTradeoffTarget?.scoreText}
          <span class={['mono', styles.cmdScore]}>{bestTradeoffTarget.scoreText}</span>
        {/if}
      </Button>
    </div>

    <div class={styles.cmdGroup}>
      <Button variant={isPinned ? 'baseline' : 'default'} onclick={onTogglePin}>
        {#if isPinned}
          <PinOff size={12} strokeWidth={1.8} aria-hidden="true" />
          <span>Unpin baseline</span>
        {:else}
          <Pin size={12} strokeWidth={1.8} aria-hidden="true" />
          <span>{baseline ? 'Replace baseline' : 'Pin as baseline'}</span>
        {/if}
      </Button>

      <Button disabled={!canGoBack} onclick={onBack} title="Step back (Backspace)">
        <Undo2 size={12} strokeWidth={1.8} aria-hidden="true" />
        <span>Back</span>
      </Button>
    </div>
  </div>
</Plate>
