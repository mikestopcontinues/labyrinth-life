<script lang="ts">
  import ArrowRight from '@lucide/svelte/icons/arrow-right';
  import Pin from '@lucide/svelte/icons/pin';
  import { isDossierDetailPending, resolveDossierDisplayDetail } from '~/lib/client/configDetails';
  import { COHORT_ORDER, getCohortMeta } from '~/lib/domain/cohorts';
  import {
    classifyConfidence,
    diffAxes,
    formatSigned,
    hasFull5PlayerCounts,
  } from '~/lib/domain/landscape';
  import {
    formatAxisValue,
    formatCompactAxisValue,
    formatRulesetLines,
    readRecordAxisValue,
  } from '~/lib/domain/ruleset';
  import type { JointConfigDetail, JointRecord } from '~/lib/domain/schemas';
  import {
    formatTargetVector,
    getRecordTargetOpt,
    hasActiveTargetAtBound,
    targetsEqual,
    type TargetOverrideMap,
    type TargetOverrideSummary,
  } from '~/lib/domain/targetOverrides';
  import { Badge, Button, LinkButton, LowConfMark, Plate, PowerSwatch } from '~/ui/svelte';
  import styles from './ConfigDossier.module.css';
  import ConfigDossierMetricsColumn from './ConfigDossierMetricsColumn.svelte';
  import { dossierDeltaClass } from './dossierHelpers';
  import PlayerCountStrip from './PlayerCountStrip.svelte';

  interface Props {
    readonly record: JointRecord;
    readonly baseline?: JointRecord | null;
    readonly detail?: JointConfigDetail | null;
    readonly detailPending?: boolean;
    readonly baselineDetail?: JointConfigDetail | null;
    readonly targetOverrideSummary?: TargetOverrideSummary | null;
    readonly targetOverrides?: TargetOverrideMap;
    readonly onResetTargets?: () => void;
    readonly exploreHref?: string;
    readonly onPin?: () => void;
    readonly compact?: boolean;
    readonly wide?: boolean;
  }

  let {
    record,
    baseline,
    detail,
    detailPending = false,
    baselineDetail,
    targetOverrideSummary,
    targetOverrides,
    onResetTargets,
    exploreHref,
    onPin,
    compact = false,
    wide = false,
  }: Props = $props();

  function bucketLabel(bucket: string): string {
    switch (bucket) {
      case 'lucb':
        return 'Top Contender';
      case 'coverage':
        return 'Exploring';
      case 'pruned':
        return 'Ruled Out';
      case 'verified':
        return 'Verified';
      case 'surrogate':
        return 'Predicted';
      default:
        return bucket;
    }
  }

  let prevDetail: JointConfigDetail | null = null;
  const displayDetail = $derived.by(() => {
    const next = resolveDossierDisplayDetail(detail, prevDetail, record.key, detailPending);
    prevDetail = next;
    return next;
  });

  const isBaseline = $derived(baseline?.key === record.key);
  const isDetailPending = $derived(
    isDossierDetailPending(displayDetail, record.key, detailPending),
  );
  const has5p = $derived(hasFull5PlayerCounts(record));
  const targetVal = $derived(readRecordAxisValue(record, 'target_offset'));
  const targetOpt = $derived(getRecordTargetOpt(record, detail));
  const baseTargetOpt = $derived(baseline ? getRecordTargetOpt(baseline, baselineDetail) : null);
  const diff = $derived(baseline && !isBaseline ? diffAxes(baseline, record) : []);
  const targetScheduleDiff = $derived.by(() => {
    if (!baseline || isBaseline || !baseTargetOpt || !targetOpt) return null;
    const curActive = targetOverrideSummary?.activeTargets ?? targetOpt.optimal;
    if (targetsEqual(baseTargetOpt.optimal, curActive)) return null;
    return {
      baseStr: formatTargetVector(baseTargetOpt.optimal),
      candStr: formatTargetVector(curActive),
    };
  });

  const orderedCohorts = $derived.by(() => {
    const cohorts = displayDetail?.cohorts ?? record.audience.cohorts;
    const baseCohorts = baselineDetail?.cohorts ?? baseline?.audience.cohorts ?? [];
    const map = new Map(cohorts.map((c) => [c.id, c]));
    const baseMap = new Map(baseCohorts.map((c) => [c.id, c]));
    return COHORT_ORDER.map((id) => {
      const c = map.get(id);
      if (!c) return null;
      const b = baseMap.get(id);
      return {
        ...c,
        meta: getCohortMeta(id),
        delta: b && !isBaseline ? c.bgg - b.bgg : null,
        widthPct: Math.max(4, Math.min(100, ((c.bgg - 4.5) / 4.2) * 100)),
      };
    }).filter((x): x is NonNullable<typeof x> => x !== null);
  });

  const confidence = $derived(classifyConfidence(record));
  const isLowConf = $derived(confidence !== 'confident');
  const frictions = $derived(displayDetail?.frictions ?? record.audience.frictions);
  const ruleLines = $derived(formatRulesetLines(record.axes));
  const extraTurnTokens = $derived(ruleLines.turn.slice(2));
</script>

{#snippet actionControls()}
  <div class={styles.dosActions}>
    {#if onPin}
      <Button variant={isBaseline ? 'baseline' : 'default'} onclick={onPin}>
        <Pin size={12} strokeWidth={1.8} aria-hidden="true" />
        <span>{isBaseline ? 'Pinned baseline' : 'Pin baseline'}</span>
      </Button>
    {/if}
    {#if exploreHref}
      <LinkButton href={exploreHref} variant="primary">
        <span>Test rule swaps</span>
        <ArrowRight size={13} strokeWidth={1.9} aria-hidden="true" />
      </LinkButton>
    {/if}
  </div>
{/snippet}

<Plate
  class={[styles.dossier, wide && styles.isWide].filter(Boolean).join(' ')}
  aria-label="Selected ruleset details"
>
  <header class={styles.dosHead}>
    <div class={styles.dosHeadTop}>
      <div class={styles.dosEyebrowRow}>
        <span class="eyebrow">Selected Ruleset</span>
        <div class={styles.dosTags}>
          {#if record.jointParetoStd}
            <Badge tone="accent">Top Trade-Off</Badge>
          {/if}
          {#if has5p}
            <Badge tone="accent">2P–5P</Badge>
          {/if}
          {#if record.bayes}
            <Badge>{bucketLabel(record.bayes.acquisitionBucket)}</Badge>
          {/if}
          <Badge
            title={
              confidence === 'estimated'
                ? 'Low confidence (predicted, 0 games tested)'
                : confidence === 'low'
                  ? `Low confidence (${record.ai.avgN} games tested)`
                  : `${record.ai.avgN} games tested`
            }
          >
            {#if isLowConf}
              <LowConfMark />{' '}
            {/if}
            {record.ai.avgN} games
          </Badge>
          {#if !record.coherent}
            <Badge tone="caution">Invalid rules</Badge>
          {:else if !record.okAll}
            <Badge tone="caution">Failed check</Badge>
          {/if}
        </div>
      </div>

      {#if wide && (exploreHref || onPin)}
        {@render actionControls()}
      {/if}
    </div>

    <div class={styles.dosIdentity}>
      <div class={styles.dosHeadlineRow}>
        <h3 class={styles.dosTitle}>
          {formatAxisValue('board', record.axes.board)} ·
          {formatAxisValue('hazard_move', record.axes.hazard_move)}
        </h3>
        {#if extraTurnTokens.length > 0}
          <span class={[styles.dosInlineTokens, 'mono']}>
            {#each extraTurnTokens as tok (`${tok.text}:${tok.swatch ?? ''}`)}
              <span class={styles.dosSep} aria-hidden="true">·</span>
              <span>{tok.text}</span>
            {/each}
          </span>
        {/if}
      </div>

      <div class={[styles.dosRuleSummary, 'mono']}>
        {#each ruleLines.hazardsVoid as tok, idx (`${tok.text}:${tok.swatch ?? ''}`)}
          {#if idx > 0}
            <span class={styles.dosSep} aria-hidden="true">·</span>
          {/if}
          <span>{tok.text}</span>
        {/each}
      </div>

      <div class={styles.dosPowers}>
        {#each ruleLines.powersEndgame as tok, idx (`${tok.text}:${tok.swatch ?? ''}`)}
          {#if idx > 0}
            <span class={styles.dosSep} aria-hidden="true">·</span>
          {/if}
          <span class={styles.powItem}>
            {#if tok.swatch}
              <PowerSwatch color={tok.swatch} />
            {/if}
            <span>{tok.text}</span>
          </span>
        {/each}
        {#if targetOpt}
          <span class={styles.dosSep} aria-hidden="true">·</span>
          <span
            class="mono"
            title={`Per-player-count point targets (2P–5P) over ${targetOpt.range[0]}–${targetOpt.range[1]} pts`}
          >
            {targetOverrideSummary
              ? `Custom T ${formatTargetVector(targetOverrideSummary.activeTargets)}`
              : `T* ${formatTargetVector(targetOpt.optimal)}`}
            {#if !targetOverrideSummary && hasActiveTargetAtBound(targetOpt)}
              {' '}
              <Badge tone="caution">bound</Badge>
            {/if}
          </span>
        {:else if targetVal !== '0'}
          <span class={styles.dosSep} aria-hidden="true">·</span>
          <span class="mono">{formatCompactAxisValue('target_offset', targetVal)}</span>
        {/if}
      </div>
    </div>

    {#if targetOverrideSummary}
      <div class={styles.overrideStrip} role="status">
        <span class="mono">
          <strong>
            Custom targets ({formatTargetVector(targetOverrideSummary.activeTargets)})
          </strong>
          · Δ AI
          <span class={dossierDeltaClass(targetOverrideSummary.dAi5)}>
            {formatSigned(targetOverrideSummary.dAi5, 2)}
          </span>
          · Δ BGG
          <span class={dossierDeltaClass(targetOverrideSummary.dBgg)}>
            {formatSigned(targetOverrideSummary.dBgg, 3)}
          </span>
          · Δ Combined
          <span class={dossierDeltaClass(targetOverrideSummary.dJoint5)}>
            {formatSigned(targetOverrideSummary.dJoint5, 2)}
          </span>
          · Δ Turns
          <span class="delta-flat">{formatSigned(targetOverrideSummary.dTurns, 1)}</span>
        </span>
        {#if onResetTargets}
          <Button onclick={onResetTargets}>Reset to T*</Button>
        {/if}
      </div>
    {/if}
  </header>

  <div class={[styles.dosBody, wide && styles.dosBodyWide]}>
    <ConfigDossierMetricsColumn {record} {baseline} {isBaseline} />

    <div class={styles.dosCol}>
      {#if (diff.length > 0 || targetScheduleDiff) && baseline}
        <section class={[styles.dosSection, styles.diffBox]}>
          <span class="eyebrow">
            Changes vs. pinned baseline ({diff.length + (targetScheduleDiff ? 1 : 0)})
          </span>
          <ul class={styles.diffList}>
            {#each diff as d (d.axis)}
              <li>
                <span class={styles.diffAxis}>{d.label}</span>
                <span class={['mono', styles.diffVals]}>
                  {formatCompactAxisValue(d.axis, d.baseVal)} →{' '}
                  <strong>{formatCompactAxisValue(d.axis, d.candVal)}</strong>
                </span>
              </li>
            {/each}
            {#if targetScheduleDiff}
              <li>
                <span class={styles.diffAxis}>Targets (2P–5P)</span>
                <span class={['mono', styles.diffVals]}>
                  {targetScheduleDiff.baseStr} → <strong>{targetScheduleDiff.candStr}</strong>
                </span>
              </li>
            {/if}
          </ul>
        </section>
      {/if}

      <section
        class={[styles.dosSection, isDetailPending && styles.isPendingSection]}
        aria-busy={isDetailPending ? 'true' : undefined}
      >
        <div class={styles.secHead}>
          <span class="eyebrow">Player Count Breakdown (2P–5P)</span>
          <span class={['mono', styles.secSub]}>{record.audience.bestAt}</span>
        </div>
        <PlayerCountStrip
          {record}
          {baseline}
          detail={displayDetail}
          {baselineDetail}
          {targetOverrides}
        />
      </section>

      {#if !compact}
        <section
          class={[styles.dosSection, isDetailPending && styles.isPendingSection]}
          aria-busy={isDetailPending ? 'true' : undefined}
        >
          <div class={styles.secHead}>
            <span class="eyebrow">Rating by Player Group</span>
            <span class={['mono', styles.secSub]}>
              quit risk {record.audience.churnPct.toFixed(1)}%
            </span>
          </div>
          <div class={styles.cohorts}>
            {#each orderedCohorts as c (c.id)}
              <div class={styles.cohortRow}>
                <span class={styles.cohortName} title={c.meta.roleLabel}>{c.meta.shortName}</span>
                <div class={styles.cohortTrack}>
                  <span
                    class={[styles.cohortFill, c.meta.role === 'guardrail' && styles.isGuard]}
                    style:width={`${c.widthPct}%`}
                  ></span>
                </div>
                <span class={['num', 'mono', styles.cohortVal]}>
                  {c.bgg.toFixed(2)}
                  {#if c.delta !== null && Math.abs(c.delta) >= 0.01}
                    {' '}
                    <span class={dossierDeltaClass(c.delta)}>{formatSigned(c.delta, 2)}</span>
                  {/if}
                </span>
              </div>
            {/each}
          </div>
        </section>
      {/if}

      {#if frictions.length > 0}
        <section class={[styles.dosSection, styles.frictionBox]}>
          <span class="eyebrow">Player Friction Notes</span>
          <ul class={styles.frictionList}>
            {#each frictions as f (f)}
              <li>{f}</li>
            {/each}
          </ul>
        </section>
      {/if}
    </div>
  </div>

  {#if !wide && (exploreHref || onPin)}
    <footer class={styles.dosFoot}>{@render actionControls()}</footer>
  {/if}
</Plate>
