import { ArrowRight } from '@lucide/solid';
import { For, Show } from 'solid-js';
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
import { Badge, Grid, Plate, PlateBody, PlateHeader, type BadgeTone } from '~/ui';
import styles from './ConvergenceActionsPlates.module.css';

export interface ConvergenceActionsPlatesProps {
  readonly gaps: readonly GapAttributionItem[];
  readonly opportunities: readonly OpportunityLever[];
}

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

function kindTone(kind: AttributionKind): BadgeTone {
  return KIND_TONES[kind];
}

function effortTone(effort: EffortLevel): BadgeTone {
  return EFFORT_TONES[effort];
}

export function ConvergenceActionsPlates(props: ConvergenceActionsPlatesProps) {
  return (
    <Grid columns={2}>
      <Plate id="overview-gaps" aria-label="Where we are losing the most">
        <PlateHeader
          title="Where We're Losing the Most"
          controls={<Badge>{props.gaps.length} tracked</Badge>}
        />
        <PlateBody>
          <Show
            when={props.gaps.length > 0}
            fallback={
              <p class={styles.emptyNote}>
                No drags, dispersion gaps, confidence risks, or open release gates reported.
              </p>
            }
          >
            <div class={styles.list}>
              <For each={props.gaps} keyed={(g) => g.id}>
                {(gap) => (
                  <div class={styles.row}>
                    <div class={styles.rowMain}>
                      <div class={styles.rowBadges}>
                        <Badge tone={kindTone(gap().kind)}>
                          {attributionKindLabel(gap().kind)}
                        </Badge>
                        <Badge>{humanizePillar(gap().pillar)}</Badge>
                        <Badge
                          tone={
                            gap().kind === 'release_gate'
                              ? 'neutral'
                              : gap().evidenceTier === 'empirical_model'
                                ? 'accent'
                                : 'neutral'
                          }
                        >
                          {gap().kind === 'release_gate'
                            ? 'Checklist'
                            : evidenceLabel(gap().evidenceTier)}
                        </Badge>
                      </div>
                      <h3 class={styles.rowTitle}>{humanizeConvergenceText(gap().title)}</h3>
                      <p class={styles.rowDetail}>
                        {humanizeConvergenceText(gap().metricEvidence)}
                      </p>
                    </div>

                    <div class={styles.rowSide}>
                      <Show
                        when={
                          gap().kind === 'direct_box_bgg' &&
                          gap().bggImpact !== null &&
                          gap().bggImpact !== undefined
                        }
                        fallback={
                          <span
                            class={styles.impactNative}
                            title="Tracked separately from additive box BGG"
                          >
                            —
                          </span>
                        }
                      >
                        <span class={`${styles.impactBgg} delta-neg`}>
                          {formatSignedBgg(-(gap().bggImpact ?? 0), 3)} BGG
                        </span>
                      </Show>
                      <a href={gap().route} class={styles.actionLink}>
                        <span>{routeActionLabel(gap().route)}</span>
                        <ArrowRight size={11} strokeWidth={1.9} aria-hidden="true" />
                      </a>
                    </div>
                  </div>
                )}
              </For>
            </div>
          </Show>
        </PlateBody>
      </Plate>

      <Plate id="overview-opportunities" aria-label="Best opportunities to improve">
        <PlateHeader
          title="Best Opportunities to Improve"
          controls={<Badge>{props.opportunities.length} levers</Badge>}
        />
        <PlateBody>
          <Show
            when={props.opportunities.length > 0}
            fallback={<p class={styles.emptyNote}>No open high-leverage actions reported.</p>}
          >
            <div class={styles.list}>
              <For each={props.opportunities} keyed={(o) => o.id}>
                {(opp) => (
                  <div class={styles.row}>
                    <div class={styles.rowMain}>
                      <div class={styles.rowBadges}>
                        <Badge tone={effortTone(opp().effort)}>{effortLabel(opp().effort)}</Badge>
                        <Badge tone={kindTone(opp().kind)}>
                          {attributionKindLabel(opp().kind)}
                        </Badge>
                        <Badge
                          tone={
                            opp().kind === 'release_gate'
                              ? 'neutral'
                              : opp().evidenceTier === 'empirical_model'
                                ? 'accent'
                                : 'neutral'
                          }
                        >
                          {opp().kind === 'release_gate'
                            ? 'Checklist'
                            : evidenceLabel(opp().evidenceTier)}
                        </Badge>
                      </div>
                      <h3 class={styles.rowTitle}>{humanizeConvergenceText(opp().title)}</h3>
                      <p class={styles.rowDetail}>{humanizeConvergenceText(opp().rationale)}</p>
                    </div>

                    <div class={styles.rowSide}>
                      <Show
                        when={
                          opp().kind === 'direct_box_bgg' &&
                          opp().bggUpside !== null &&
                          opp().bggUpside !== undefined
                        }
                        fallback={
                          <span class={styles.impactNative}>
                            {humanizeConvergenceText(opp().upsideMetricLabel)}
                          </span>
                        }
                      >
                        <span class={`${styles.impactBgg} delta-pos`}>
                          {formatSignedBgg(opp().bggUpside ?? 0, 3)} BGG
                        </span>
                      </Show>
                      <a href={opp().route} class={styles.actionLink}>
                        <span>{routeActionLabel(opp().route)}</span>
                        <ArrowRight size={11} strokeWidth={1.9} aria-hidden="true" />
                      </a>
                    </div>
                  </div>
                )}
              </For>
            </div>
          </Show>
        </PlateBody>
      </Plate>
    </Grid>
  );
}
