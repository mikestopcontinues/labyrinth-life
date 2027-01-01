<script lang="ts">
  import ArrowRight from '@lucide/svelte/icons/arrow-right';
  import {
    attributionKindLabel,
    effortLabel,
    evidenceLabel,
    formatSignedBgg,
    humanizeConvergenceText,
    humanizePillar,
    routeActionLabel,
    type AttributionKind,
    type EffortLevel,
    type GapAttributionItem,
    type OpportunityLever,
  } from '~/lib/domain/releaseConvergence';
  import { Badge, Grid, Plate, PlateBody, PlateHeader, type BadgeTone } from '~/ui/svelte';
  import styles from './ConvergenceActionsPlates.module.css';

  interface Props {
    readonly gaps: readonly GapAttributionItem[];
    readonly opportunities: readonly OpportunityLever[];
  }

  let { gaps, opportunities }: Props = $props();

  const KIND_TONES: Readonly<Record<AttributionKind, BadgeTone>> = {
    direct_box_bgg: 'accent',
    cohort_dispersion: 'neutral',
    confidence_risk: 'caution',
    release_gate: 'neutral',
  };

  const EFFORT_TONES: Readonly<Record<EffortLevel, BadgeTone>> = {
    low: 'accent',
    medium: 'neutral',
    high: 'caution',
  };
</script>

<Grid columns={2}>
  <Plate id="overview-gaps" aria-label="Where we are losing the most">
    <PlateHeader title="Where We're Losing the Most">
      {#snippet controls()}
        <Badge>{gaps.length} tracked</Badge>
      {/snippet}
    </PlateHeader>
    <PlateBody>
      {#if gaps.length > 0}
        <div class={styles.list}>
          {#each gaps as gap (gap.id)}
            <div class={styles.row}>
              <div class={styles.rowMain}>
                <div class={styles.rowBadges}>
                  <Badge tone={KIND_TONES[gap.kind]}>{attributionKindLabel(gap.kind)}</Badge>
                  <Badge>{humanizePillar(gap.pillar)}</Badge>
                  <Badge
                    tone={
                      gap.kind === 'release_gate'
                        ? 'neutral'
                        : gap.evidenceTier === 'empirical_model'
                          ? 'accent'
                          : 'neutral'
                    }
                  >
                    {gap.kind === 'release_gate' ? 'Checklist' : evidenceLabel(gap.evidenceTier)}
                  </Badge>
                </div>
                <h3 class={styles.rowTitle}>{humanizeConvergenceText(gap.title)}</h3>
                <p class={styles.rowDetail}>{humanizeConvergenceText(gap.metricEvidence)}</p>
              </div>

              <div class={styles.rowSide}>
                {#if
                  gap.kind === 'direct_box_bgg' &&
                  gap.bggImpact !== null &&
                  gap.bggImpact !== undefined
                }
                  <span class={[styles.impactBgg, 'delta-neg']}>
                    {formatSignedBgg(-(gap.bggImpact ?? 0), 3)} BGG
                  </span>
                {:else}
                  <span
                    class={styles.impactNative}
                    title="Tracked separately from additive box BGG"
                  >
                    —
                  </span>
                {/if}
                <a href={gap.route} class={styles.actionLink}>
                  <span>{routeActionLabel(gap.route)}</span>
                  <ArrowRight size={11} strokeWidth={1.9} aria-hidden="true" />
                </a>
              </div>
            </div>
          {/each}
        </div>
      {:else}
        <p class={styles.emptyNote}>
          No drags, dispersion gaps, confidence risks, or open release gates reported.
        </p>
      {/if}
    </PlateBody>
  </Plate>

  <Plate id="overview-opportunities" aria-label="Best opportunities to improve">
    <PlateHeader title="Best Opportunities to Improve">
      {#snippet controls()}
        <Badge>{opportunities.length} levers</Badge>
      {/snippet}
    </PlateHeader>
    <PlateBody>
      {#if opportunities.length > 0}
        <div class={styles.list}>
          {#each opportunities as opp (opp.id)}
            <div class={styles.row}>
              <div class={styles.rowMain}>
                <div class={styles.rowBadges}>
                  <Badge tone={EFFORT_TONES[opp.effort]}>{effortLabel(opp.effort)}</Badge>
                  <Badge tone={KIND_TONES[opp.kind]}>{attributionKindLabel(opp.kind)}</Badge>
                  <Badge
                    tone={
                      opp.kind === 'release_gate'
                        ? 'neutral'
                        : opp.evidenceTier === 'empirical_model'
                          ? 'accent'
                          : 'neutral'
                    }
                  >
                    {opp.kind === 'release_gate' ? 'Checklist' : evidenceLabel(opp.evidenceTier)}
                  </Badge>
                </div>
                <h3 class={styles.rowTitle}>{humanizeConvergenceText(opp.title)}</h3>
                <p class={styles.rowDetail}>{humanizeConvergenceText(opp.rationale)}</p>
              </div>

              <div class={styles.rowSide}>
                {#if
                  opp.kind === 'direct_box_bgg' &&
                  opp.bggUpside !== null &&
                  opp.bggUpside !== undefined
                }
                  <span class={[styles.impactBgg, 'delta-pos']}>
                    {formatSignedBgg(opp.bggUpside ?? 0, 3)} BGG
                  </span>
                {:else}
                  <span class={styles.impactNative}>
                    {humanizeConvergenceText(opp.upsideMetricLabel)}
                  </span>
                {/if}
                <a href={opp.route} class={styles.actionLink}>
                  <span>{routeActionLabel(opp.route)}</span>
                  <ArrowRight size={11} strokeWidth={1.9} aria-hidden="true" />
                </a>
              </div>
            </div>
          {/each}
        </div>
      {:else}
        <p class={styles.emptyNote}>No open high-leverage actions reported.</p>
      {/if}
    </PlateBody>
  </Plate>
</Grid>
