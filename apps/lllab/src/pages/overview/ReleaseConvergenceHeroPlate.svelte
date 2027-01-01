<script lang="ts">
  import ArrowRight from '@lucide/svelte/icons/arrow-right';
  import {
    computeWaterfallLayout,
    evidenceLabel,
    formatPillarValue,
    formatSignedBgg,
    humanizeConvergenceText,
    routeActionLabel,
    type PillarScorecard,
    type ReleaseConvergenceReport,
  } from '~/lib/domain/releaseConvergence';
  import { Badge, Plate, PlateBody, PlateHeader } from '~/ui/svelte';
  import styles from './ReleaseConvergenceHeroPlate.module.css';

  interface Props {
    readonly report: ReleaseConvergenceReport;
    readonly selectedConfigKey?: string | null;
    readonly selectedConfigSummary?: string | null;
    readonly requestedConfigKey?: string | null;
  }

  let {
    report,
    selectedConfigKey = null,
    selectedConfigSummary = null,
    requestedConfigKey = null,
  }: Props = $props();

  function pillarContributionText(pillar: PillarScorecard): string {
    if (!pillar.available) return '—';
    if (pillar.pillar === 'multi_rules') return `${pillar.bggContribution.toFixed(2)} base`;
    return `${formatSignedBgg(pillar.bggContribution, 3)} BGG`;
  }

  const layout = $derived(computeWaterfallLayout(report.contributions, report.releaseTargetBgg));
  const meetsTarget = $derived(report.gapToTargetBgg <= 0);
  const fellBackToDefault = $derived(
    Boolean(requestedConfigKey && selectedConfigKey && requestedConfigKey !== selectedConfigKey),
  );
</script>

<Plate id="overview-release-convergence" aria-label="Expected Box Release Convergence">
  <PlateHeader title="Release Convergence (1–6P Box)">
    {#snippet controls()}
      <div class={styles.provenanceRow}>
        <Badge tone="accent">{report.empiricalContributionCount} empirical</Badge>
        <Badge tone="caution">{report.modeledContributionCount} modeled</Badge>
      </div>
    {/snippet}
  </PlateHeader>

  <PlateBody>
    <div class={styles.heroTop}>
      <div class={styles.forecastBlock}>
        <span class={styles.forecastLabel}>Expected 1–6P Box BGG</span>
        <div class={styles.forecastValueRow}>
          <span class={styles.forecastValue}>{report.expectedBoxBgg.toFixed(2)}</span>
          <span class={[styles.forecastTarget, meetsTarget ? 'delta-pos' : 'delta-neg']}>
            {meetsTarget
              ? `Meets ${report.releaseTargetBgg.toFixed(2)} target`
              : `${formatSignedBgg(-report.gapToTargetBgg, 2)} vs ${report.releaseTargetBgg.toFixed(2)}`}
          </span>
        </div>
        <div class={styles.forecastMeta}>
          <span>
            80% interval: [{report.uncertaintyCi80[0].toFixed(2)},{' '}
            {report.uncertaintyCi80[1].toFixed(2)}]
          </span>
          <span>
            90% interval: [{report.uncertaintyCi90[0].toFixed(2)},{' '}
            {report.uncertaintyCi90[1].toFixed(2)}]
          </span>
          <span>MP + Solo subtotal: <strong>{report.mpPlusSoloBgg.toFixed(2)}</strong></span>
          {#if selectedConfigSummary || selectedConfigKey}
            <span title={selectedConfigKey ?? undefined}>
              Ruleset: <strong>{selectedConfigSummary ?? selectedConfigKey}</strong>
            </span>
          {/if}
          {#if fellBackToDefault}
            <span class="delta-neg">
              Saved ruleset not in active snapshot; showing default champion.
            </span>
          {/if}
        </div>
      </div>

      <div class={styles.waterfall} aria-label="Box BGG convergence waterfall">
        <div class={styles.waterfallAxis}>
          <span>Contribution</span>
          <div class={styles.axisTrack}>
            <span>{layout.domainMin.toFixed(1)}</span>
            <span>Target {report.releaseTargetBgg.toFixed(2)}</span>
            <span>{layout.domainMax.toFixed(1)}</span>
          </div>
          <span class="num">Δ BGG</span>
        </div>

        {#each layout.rows as row (row.label)}
          <div class={styles.waterfallRow}>
            <div class={styles.waterfallLabelCol}>
              <div class={styles.waterfallTitleRow} title={row.label}>
                <span>{humanizeConvergenceText(row.label)}</span>
                <Badge tone={row.evidenceTier === 'empirical_model' ? 'accent' : 'neutral'}>
                  {evidenceLabel(row.evidenceTier)}
                </Badge>
              </div>
              <span class={styles.waterfallNote}>{row.note}</span>
            </div>

            <div class={styles.barTrack} aria-hidden="true">
              <span class={styles.targetRule} style:left={`${layout.targetPct.toFixed(2)}%`}></span>
              {#if row.widthPct > 0}
                <span
                  class={[
                    styles.barSeg,
                    row.isBaseline
                      ? styles.barBase
                      : row.deltaBgg >= 0
                        ? styles.barPos
                        : styles.barNeg,
                  ]}
                  style:left={`${row.leftPct.toFixed(2)}%`}
                  style:width={`${row.widthPct.toFixed(2)}%`}
                ></span>
              {/if}
            </div>

            <span
              class={[
                styles.waterfallDelta,
                !row.isBaseline && row.deltaBgg > 0 && 'delta-pos',
                !row.isBaseline && row.deltaBgg < 0 && 'delta-neg',
              ]}
            >
              {row.isBaseline ? row.deltaBgg.toFixed(2) : formatSignedBgg(row.deltaBgg, 3)}
            </span>
          </div>
        {/each}

        <div class={styles.waterfallTotal}>
          <span>Expected 1–6P Box BGG</span>
          <span></span>
          <span class="num">{report.expectedBoxBgg.toFixed(2)}</span>
        </div>
      </div>
    </div>
  </PlateBody>

  <div class={styles.pillarStrip} aria-label="Release pillar scorecard">
    {#each report.pillars as pillar (pillar.pillar)}
      <div class={styles.pillarCell}>
        <div class={styles.pillarHead}>
          <span class={styles.pillarTitle}>{pillar.title}</span>
          <Badge tone={pillar.auditEvidenceTier === 'empirical_model' ? 'accent' : 'neutral'}>
            {evidenceLabel(pillar.auditEvidenceTier)}
          </Badge>
        </div>

        <div class={styles.pillarValueRow}>
          <div>
            <span class={styles.pillarValue}>{formatPillarValue(pillar)}</span>
            <span class={styles.pillarUnit}>{pillar.unitLabel}</span>
          </div>
          <span
            class={[
              styles.pillarDelta,
              pillar.pillar !== 'multi_rules' && pillar.bggContribution > 0 && 'delta-pos',
              pillar.bggContribution < 0 && 'delta-neg',
            ]}
          >
            {pillarContributionText(pillar)}
          </span>
        </div>

        <p class={styles.pillarNote}>{pillar.confidenceNote}</p>

        <div class={styles.pillarFoot}>
          {#if pillar.auditEvidenceTier !== pillar.bggEvidenceTier}
            <span class={styles.pillarNote}>
              BGG delta: {evidenceLabel(pillar.bggEvidenceTier)}
            </span>
          {:else}
            <span></span>
          {/if}
          <a href={pillar.route} class={styles.pillarLink}>
            <span>{routeActionLabel(pillar.route)}</span>
            <ArrowRight size={11} strokeWidth={1.9} aria-hidden="true" />
          </a>
        </div>
      </div>
    {/each}
  </div>
</Plate>
