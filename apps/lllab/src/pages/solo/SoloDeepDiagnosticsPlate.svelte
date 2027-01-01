<script lang="ts">
  import { POWER_HUES } from '~/lib/domain/ruleset';
  import {
    formatSoloModeMetric,
    getPrimaryEvalTier,
    humanAblationKind,
    humanDefeatReason,
    humanModeMetricKey,
    humanSoloTier,
    SOLO_COHORT_ORDER,
    SOLO_POWER_ORDER,
    SOLO_SHARED_BOX_COHORTS,
    type SoloAblationEntry,
    type SoloAudienceModeOverlay,
    type SoloConfigEntry,
  } from '~/lib/domain/solo';
  import type { SoloTierDiagnostics } from '~/lib/domain/soloSchemas';
  import {
    formatSoloPct,
    formatSoloPct1,
    formatSoloSigned2,
    formatSoloSignedPct1,
  } from '~/lib/domain/soloCharts';
  import {
    Badge,
    Button,
    Cluster,
    DataTable,
    DefinitionGrid,
    DefinitionItem,
    Plate,
    PlateBody,
    PlateHeader,
    PowerSwatch,
    TableScroll,
  } from '~/ui';
  import styles from '../SoloPage.module.css';

  interface Props {
    readonly config: SoloConfigEntry;
    readonly tierDetailsByTier?: Readonly<Record<string, SoloTierDiagnostics>> | null;
    readonly audience: SoloAudienceModeOverlay | null;
    readonly audienceStudyLabel: string | null;
    readonly archetypeFinalistId: string | null;
    readonly ablations: readonly SoloAblationEntry[];
    readonly hasStallRotary: boolean;
    readonly onSelectConfig: (configId: string) => void;
  }

  let {
    config,
    tierDetailsByTier = null,
    audience,
    audienceStudyLabel,
    archetypeFinalistId,
    ablations,
    hasStallRotary,
    onSelectConfig,
  }: Props = $props();

  const primaryTier = $derived(getPrimaryEvalTier(config.tiers));
  const primaryDiag = $derived.by(() => {
    if (!primaryTier) return null;
    return tierDetailsByTier?.[primaryTier.agentTier] ?? primaryTier;
  });

  const defeatEntries = $derived.by(() => {
    if (!primaryDiag) return [];
    return Object.entries(primaryDiag.defeatReasons).toSorted((a, b) => b[1] - a[1]);
  });

  const modeMetricEntries = $derived.by(() => {
    if (!primaryDiag) return [];
    return Object.entries(primaryDiag.modeMetrics).toSorted((a, b) => a[0].localeCompare(b[0]));
  });

  const powerPickEntries = $derived.by(() => {
    if (!primaryDiag || primaryDiag.powerOffered.length < 16 || primaryDiag.powerPicked.length < 16)
      return [];
    return SOLO_POWER_ORDER.map((power, i) => {
      const offered = primaryDiag.powerOffered[i] ?? 0;
      const picked = primaryDiag.powerPicked[i] ?? 0;
      return { power, offered, picked, rate: offered > 0 ? picked / offered : 0 };
    });
  });

  const hasSharedBoxCohorts = $derived(
    audience ? SOLO_SHARED_BOX_COHORTS.some((c) => audience.byCohort[c.key] !== undefined) : false,
  );
  const hasLegacyCohorts = $derived(
    audience ? SOLO_COHORT_ORDER.some((c) => audience.byCohort[c.key] !== undefined) : false,
  );

  const sharedCohortRows = $derived.by(() => {
    if (!audience || !hasSharedBoxCohorts) return [];
    return SOLO_SHARED_BOX_COHORTS.flatMap((cohort) => {
      const baseScore = audience.byCohort[cohort.key];
      if (!baseScore) return [];
      const w2Score = audience.wave2?.byCohortD1To5[cohort.key] ?? null;
      return [
        {
          cohort,
          baseScore,
          w2Score,
          basePct: Math.max(4, Math.min(100, (baseScore.score1To5 / 5) * 100)),
          w2Pct: w2Score !== null ? Math.max(4, Math.min(100, (w2Score / 5) * 100)) : null,
        },
      ];
    });
  });

  const legacyCohortRows = $derived.by(() => {
    if (!audience || hasSharedBoxCohorts || !hasLegacyCohorts) return [];
    return SOLO_COHORT_ORDER.flatMap((cohort) => {
      const sc = audience.byCohort[cohort.key];
      if (!sc) return [];
      return [{ cohort, sc, widthPct: Math.max(4, Math.min(100, (sc.score1To5 / 5) * 100)) }];
    });
  });

  const hasAny = $derived(
    config.tiers.length > 0 ||
      defeatEntries.length > 0 ||
      modeMetricEntries.length > 0 ||
      powerPickEntries.length > 0 ||
      Boolean(audience) ||
      ablations.length > 0,
  );
</script>

{#if hasAny}
  <Plate id="solo-deep-diagnostics" aria-label="Deep diagnostics">
    <PlateHeader title="Deep Diagnostics">
      {#snippet controls()}
        <span class={['mono', styles.audMeta]}>
          {config.tiers.length} {config.tiers.length === 1 ? 'tier' : 'tiers'}
          {#if ablations.length > 0}
            {` · ${ablations.length} ${ablations.length === 1 ? 'ablation' : 'ablations'}`}
          {/if}
        </span>
      {/snippet}
    </PlateHeader>

    <PlateBody>
      {#if config.tiers.length > 0}
        <div class={styles.tierCol}>
          <span class="eyebrow">Tier Breakdown</span>
          <TableScroll>
            <DataTable>
              <thead>
                <tr>
                  <th>Tier</th>
                  <th class="num">Games</th>
                  <th class="num">Win%</th>
                  <th class="num">Prog</th>
                  <th class="num">Turns</th>
                  <th class="num">Clutch</th>
                  <th class="num">Rotary</th>
                  {#if hasStallRotary}
                    <th class="num" title="2+ consecutive in-hex turns without hazard">Stall</th>
                  {/if}
                  <th class="num">Q-Gap</th>
                  <th class="num">Dead%</th>
                </tr>
              </thead>
              <tbody>
                {#each config.tiers as tier (tier.agentTier)}
                  <tr>
                    <td class="mono"><strong>{humanSoloTier(tier.agentTier)}</strong></td>
                    <td class="num">{tier.numGames}</td>
                    <td class="num"><strong>{formatSoloPct(tier.winRate)}</strong></td>
                    <td class="num">{formatSoloPct(tier.avgProgressNorm)}</td>
                    <td class="num">{tier.avgTurns.toFixed(1)}</td>
                    <td class="num">{formatSoloPct(tier.clutchRate)}</td>
                    <td class="num">{formatSoloPct1(tier.pureRotaryRate)}</td>
                    {#if hasStallRotary}
                      <td class="num">
                        {tier.stallRotaryRate !== null ? formatSoloPct1(tier.stallRotaryRate) : '—'}
                      </td>
                    {/if}
                    <td class="num">{tier.avgQGap.toFixed(3)}</td>
                    <td class="num">{formatSoloPct(tier.walkingDeadFrac)}</td>
                  </tr>
                {/each}
              </tbody>
            </DataTable>
          </TableScroll>
        </div>
      {/if}

      {#if (defeatEntries.length > 0 || modeMetricEntries.length > 0) && primaryTier}
        <div class={styles.subMetricsGrid}>
          {#if defeatEntries.length > 0}
            <div class={styles.subBlock}>
              <span class="eyebrow">Defeat Reasons ({humanSoloTier(primaryTier.agentTier)})</span>
              <Cluster gap="xs">
                {#each defeatEntries as entry (entry[0])}
                  <Badge>{humanDefeatReason(entry[0])}: {entry[1]}</Badge>
                {/each}
              </Cluster>
            </div>
          {/if}

          {#if modeMetricEntries.length > 0}
            <div class={styles.subBlock}>
              <span class="eyebrow">Mode Telemetry ({humanSoloTier(primaryTier.agentTier)})</span>
              <DefinitionGrid columns={3}>
                {#each modeMetricEntries as entry (entry[0])}
                  <DefinitionItem label={humanModeMetricKey(entry[0])}>
                    <span class="mono">{formatSoloModeMetric(entry[0], entry[1])}</span>
                  </DefinitionItem>
                {/each}
              </DefinitionGrid>
            </div>
          {/if}
        </div>
      {/if}

      {#if powerPickEntries.length > 0 || audience}
        <div class={styles.subMetricsGrid}>
          {#if powerPickEntries.length > 0 && primaryTier}
            <div class={styles.subBlock}>
              <span class="eyebrow">
                16-Power Pick Rate ({humanSoloTier(primaryTier.agentTier)})
              </span>
              <div class={styles.powerGrid}>
                {#each powerPickEntries as entry (entry.power)}
                  <div
                    class={styles.powerCell}
                    title={`${entry.power}: picked ${entry.picked} / offered ${entry.offered}`}
                  >
                    <span class={styles.powerName}>
                      <PowerSwatch color={POWER_HUES[entry.power] ?? '#ccc'} />
                      <span>{entry.power}</span>
                    </span>
                    <span class="mono">{formatSoloPct(entry.rate)}</span>
                  </div>
                {/each}
              </div>
            </div>
          {/if}

          {#if audience}
            <div class={styles.subBlock}>
              <div class={styles.chartHead}>
                <span class="eyebrow">
                  {hasSharedBoxCohorts
                    ? `${audienceStudyLabel ?? 'SoloCQR v2'} · Shared-Box Cohorts`
                    : hasLegacyCohorts
                      ? `${audienceStudyLabel ?? '1P'} Audience (5 Cohorts)`
                      : `${audienceStudyLabel ?? 'SoloCQR v2'} · Quant Forecast`}
                </span>
                <span class={['mono', styles.audMeta]}>
                  {#if audience.wave2}
                    Base {(audience.baselineSoloBgg ?? audience.unifiedSoloBgg).toFixed(2)}
                    {' → Enhanced '}
                    <strong class="delta-pos">{audience.wave2.unifiedSoloBgg.toFixed(2)}</strong>
                    {' '}
                    [{audience.wave2.unifiedCi80[0].toFixed(2)},{' '}
                    {audience.wave2.unifiedCi80[1].toFixed(2)}]
                    {' '}
                    <span class={audience.wave2.structuralLiftBgg >= 0 ? 'delta-pos' : 'delta-neg'}>
                      ({formatSoloSigned2(audience.wave2.structuralLiftBgg)})
                    </span>
                  {:else}
                    BGG <strong>{audience.unifiedSoloBgg.toFixed(2)}</strong>
                    {#if audience.quantCqr80}
                      {' '}
                      [{audience.quantCqr80[0].toFixed(2)}, {audience.quantCqr80[1].toFixed(2)}]
                    {/if}
                  {/if}
                </span>
              </div>

              {#if hasSharedBoxCohorts}
                <div class={styles.cohortLegend}>
                  <span class={styles.legendItem}>
                    <i class={styles.legendBaseBar}></i> Baseline
                  </span>
                  {#if audience.wave2}
                    <span class={styles.legendItem}>
                      <i class={styles.legendW2Bar}></i> Enhanced
                    </span>
                  {/if}
                </div>
                <div class={styles.cohortList}>
                  {#each sharedCohortRows as item (item.cohort.key)}
                    <div
                      class={styles.cohortRowDual}
                      title={`${item.cohort.label} (${item.cohort.sharePct}% solo share)`}
                    >
                      <span class={styles.cohortLabel}>
                        {item.cohort.label}{' '}
                        <span class={styles.cohortShare}>{Math.round(item.cohort.sharePct)}%</span>
                      </span>
                      <div class={styles.cohortTrack}>
                        {#if item.w2Pct !== null}
                          <span class={styles.cohortFillW2} style:width={`${item.w2Pct}%`}></span>
                        {/if}
                        <span class={styles.cohortFill} style:width={`${item.basePct}%`}></span>
                      </div>
                      <span class={['mono', styles.cohortScoreDual]}>
                        {item.baseScore.score1To5.toFixed(2)}
                        {#if item.w2Score !== null}
                          {' → '}
                          <strong
                            class={
                              item.w2Score >= item.baseScore.score1To5 ? 'delta-pos' : 'delta-neg'
                            }
                          >
                            {item.w2Score.toFixed(2)}
                          </strong>
                        {/if}
                      </span>
                    </div>
                  {/each}
                </div>
              {:else if hasLegacyCohorts}
                <div class={styles.cohortList}>
                  {#each legacyCohortRows as item (item.cohort.key)}
                    <div class={styles.cohortRow}>
                      <span class={styles.cohortLabel}>{item.cohort.label}</span>
                      <div class={styles.cohortTrack}>
                        <span class={styles.cohortFill} style:width={`${item.widthPct}%`}></span>
                      </div>
                      <span class={['mono', styles.cohortScore]}>
                        <strong>{item.sc.score1To5.toFixed(2)}</strong>/5 ·{' '}
                        {Math.round(item.sc.actionApp)}%
                      </span>
                    </div>
                  {/each}
                </div>
              {:else}
                <DefinitionGrid columns={3}>
                  <DefinitionItem label="1P Rec+">
                    <span class="mono">{Math.round(audience.unified1PApprovalPct)}%</span>
                  </DefinitionItem>
                  <DefinitionItem label="1P Best">
                    <span class="mono">
                      {Math.round(audience.pollBestPct ?? audience.topChoiceSharePct)}%
                    </span>
                  </DefinitionItem>
                  {#if audience.mechDeltaBgg !== null && audience.mechDeltaBgg !== undefined}
                    <DefinitionItem label="Mech Health Δ">
                      <span
                        class={['mono', audience.mechDeltaBgg >= 0 ? 'delta-pos' : 'delta-neg']}
                      >
                        {formatSoloSigned2(audience.mechDeltaBgg)}
                      </span>
                    </DefinitionItem>
                  {/if}
                </DefinitionGrid>
                {#if archetypeFinalistId}
                  <div>
                    <Button onclick={() => onSelectConfig(archetypeFinalistId)}>
                      Inspect archetype finalist &amp; Wave 2 lift
                    </Button>
                  </div>
                {/if}
              {/if}
            </div>
          {/if}
        </div>
      {/if}

      {#if ablations.length > 0}
        <div class={styles.ablationsBlock}>
          <span class="eyebrow">Mechanism Ablations</span>
          <TableScroll>
            <DataTable>
              <thead>
                <tr>
                  <th>Ablation</th>
                  <th class="num" title="Base Win% minus ablated Win% (positive = mechanism helps)">
                    Δ Win%
                  </th>
                  <th class="num">Δ Progress</th>
                  <th class="num">Policy JSD</th>
                  <th class="num">Seeds</th>
                </tr>
              </thead>
              <tbody>
                {#each ablations as ab (ab.ablationConfigId)}
                  <tr>
                    <td><strong>{humanAblationKind(ab.ablationKind)}</strong></td>
                    <td class="num">
                      <strong class={ab.winRateDelta >= 0 ? 'delta-pos' : 'delta-neg'}>
                        {formatSoloSignedPct1(ab.winRateDelta)}
                      </strong>
                    </td>
                    <td class="num">{formatSoloSignedPct1(ab.progressDelta)}</td>
                    <td class="num">{ab.policyJsd.toFixed(4)}</td>
                    <td class="num">{ab.numSeeds}</td>
                  </tr>
                {/each}
              </tbody>
            </DataTable>
          </TableScroll>
        </div>
      {/if}
    </PlateBody>
  </Plate>
{/if}
