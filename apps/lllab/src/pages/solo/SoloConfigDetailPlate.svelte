<script lang="ts">
  import EChart from '~/lib/components/EChart.svelte';
  import {
    humanSoloArchetype,
    humanSoloTier,
    SOLO_PILLARS,
    type SoloAudienceModeOverlay,
    type SoloConfigEntry,
    type SoloTierEval,
  } from '~/lib/domain/solo';
  import {
    buildSoloSkillLadderChartOption,
    formatSoloPct,
    formatSoloSigned1,
    formatSoloSigned2,
  } from '~/lib/domain/soloCharts';
  import { formatSoloVariationSpec } from '~/lib/domain/soloFormat';
  import type { SoloTunerEval } from '~/lib/domain/soloTunerSchemas';
  import {
    Badge,
    Cluster,
    MetricGrid,
    MetricTile,
    Plate,
    PlateBody,
    PlateHeader,
  } from '~/ui/svelte';
  import styles from '../SoloPage.module.css';

  interface Props {
    readonly config: SoloConfigEntry | null;
    readonly surrogateEval?: SoloTunerEval | null;
    readonly modeLabel?: string | null;
    readonly control: SoloConfigEntry | null;
    readonly oracleTier: SoloTierEval | null;
    readonly audience: SoloAudienceModeOverlay | null;
  }

  let {
    config,
    surrogateEval = null,
    modeLabel = null,
    control,
    oracleTier,
    audience,
  }: Props = $props();

  const isSurrogate = $derived(Boolean(surrogateEval && surrogateEval.source === 'surrogate'));
  const measured = $derived.by(() => {
    if (isSurrogate || !config) return null;
    const spec = formatSoloVariationSpec(config.label);
    return {
      config,
      spec,
      skillChartOption: buildSoloSkillLadderChartOption(config, control, oracleTier),
      detailRuleTokens: [...spec.ruleTokens, ...spec.modifierTokens],
      liveAud: config.liveAudience ?? null,
    };
  });
</script>

{#if !measured}
  {#if surrogateEval}
    <Plate aria-label="Predicted solo ruleset details">
      <PlateHeader title={`${modeLabel ?? 'Solo Mode'} · Predicted Variation`}>
        {#snippet controls()}
          <Cluster gap="xs">
            <Badge tone="caution">Surrogate estimate · 0g</Badge>
            <Badge tone={surrogateEval.activeInSweep ? 'baseline' : 'caution'}>
              {surrogateEval.activeInSweep ? 'In sweep' : 'Paused in sweep'}
            </Badge>
          </Cluster>
        {/snippet}
      </PlateHeader>
      <PlateBody>
        <MetricGrid columns={4}>
          <MetricTile
            label="Predicted SoloScore"
            value={surrogateEval.soloScore.toFixed(1)}
            note={`±${surrogateEval.soloScoreSd.toFixed(1)} posterior SD`}
          />
          <MetricTile
            label="Predicted 1P BGG"
            value={surrogateEval.soloBgg.toFixed(2)}
            note={`±${surrogateEval.soloBggSd.toFixed(2)} posterior SD`}
          />
          <MetricTile
            label="Combined Box BGG"
            value={surrogateEval.combinedBoxBgg.toFixed(2)}
            note="Projected 1P + MP blend"
          />
          <MetricTile
            label="Shared-Box Uplift"
            value={formatSoloSigned2(surrogateEval.sharedBoxUplift)}
            tone={surrogateEval.sharedBoxUplift >= 0 ? 'accent' : 'caution'}
            note="Estimated vs. base MP"
          />
        </MetricGrid>
        <p class={styles.soloDetailShared} style="margin-top: 10px;">
          This rule combination has not been simulated on Cosmo yet. Pillar breakdowns and the Skill
          Ladder chart will populate once it is screened or promoted in continuous testing.
        </p>
      </PlateBody>
    </Plate>
  {/if}
{:else}
  <Plate aria-label="Selected solo config details">
    <PlateHeader
      title={`${humanSoloArchetype(measured.config.archetype)} · ${measured.spec.headline}`}
    >
      {#snippet controls()}
        <Cluster gap="xs">
          <Badge tone="accent">SoloScore {measured.config.score.total.toFixed(2)}</Badge>
          {#if control}
            <Badge
              tone={measured.config.score.total - control.score.total >= 0 ? 'accent' : 'caution'}
            >
              {formatSoloSigned1(measured.config.score.total - control.score.total)} vs{' '}
              {formatSoloVariationSpec(control.label).headline}
            </Badge>
          {/if}
          {#if audience}
            <Badge>
              1P BGG {audience.unifiedSoloBgg.toFixed(2)} ·{' '}
              {Math.round(audience.unified1PApprovalPct)}% ok
            </Badge>
          {:else if measured.liveAud}
            <Badge title="Live Rust solo audience projection">
              1P BGG {measured.liveAud.soloBgg.toFixed(2)} ·{' '}
              {Math.round(100 - measured.liveAud.soloNotRecPct)}% ok
            </Badge>
          {/if}
          {#if audience?.r10PolicyUndertrained}
            <Badge
              tone="caution"
              title={audience.r10Note ?? 'solo-v6 cold-start R10 policy undertrained'}
            >
              ◌ R10 undertrained
            </Badge>
          {/if}
          {#if measured.config.isControl}
            <Badge tone="caution">Control</Badge>
          {/if}
          {#if measured.config.score.passPhase0}
            <Badge tone="accent">Pass</Badge>
          {/if}
        </Cluster>
      {/snippet}
    </PlateHeader>

    <PlateBody>
      {#if measured.detailRuleTokens.length > 0 || measured.config.commonAxes.length > 0}
        <div class={styles.soloDetailSummary} title={measured.config.label}>
          {#if measured.detailRuleTokens.length > 0}
            <div class={styles.soloDetailRules}>
              {#each measured.detailRuleTokens as tok, idx (`${idx}:${tok}`)}
                {#if idx > 0}
                  <span class={styles.soloRuleSep} aria-hidden="true">·</span>
                {/if}
                <span>{tok}</span>
              {/each}
            </div>
          {/if}
          {#if measured.config.commonAxes.length > 0}
            <div class={styles.soloDetailShared}>
              {#each measured.config.commonAxes as chip, idx (chip)}
                {#if idx > 0}
                  <span class={styles.soloRuleSep} aria-hidden="true">·</span>
                {/if}
                <span>{chip}</span>
              {/each}
            </div>
          {/if}
        </div>
      {/if}

      <div class={styles.pillarsBar}>
        {#each SOLO_PILLARS as pillar (pillar.key)}
          <div class={styles.pillar}>
            <span class="eyebrow">{pillar.label} ({pillar.weightPct}%)</span>
            <span class="mono">{measured.config.score[pillar.key].toFixed(1)}</span>
          </div>
        {/each}
      </div>

      <div class={styles.chartCol}>
        <div class={styles.chartHead}>
          <span class="eyebrow">Skill Ladder</span>
          <div class={styles.legendRow}>
            <span class={styles.legendItem}><i class={styles.legendWin}></i> Win Rate</span>
            <span class={styles.legendItem}><i class={styles.legendProg}></i> Progress</span>
            {#if control}
              <span class={styles.legendItem}><i class={styles.legendCtrl}></i> Control Win%</span>
            {/if}
            {#if oracleTier}
              <span class={styles.legendItem}>
                <i class={styles.legendOracle}></i> {humanSoloTier(oracleTier.agentTier)}{' '}
                {formatSoloPct(oracleTier.winRate)}
              </span>
            {/if}
          </div>
        </div>
        <EChart
          option={measured.skillChartOption}
          height="250px"
          ariaLabel="Solo skill ladder win rate and progress by AI tier"
        />
      </div>
    </PlateBody>
  </Plate>
{/if}
