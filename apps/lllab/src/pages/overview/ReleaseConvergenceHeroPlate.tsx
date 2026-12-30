import { ArrowRight } from '@lucide/solid';
import { createMemo, For, Show } from 'solid-js';
import { cx } from '~/lib/client/cx';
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
import { Badge, Plate, PlateBody, PlateHeader } from '~/ui';
import styles from './ReleaseConvergenceHeroPlate.module.css';

export interface ReleaseConvergenceHeroPlateProps {
  readonly report: ReleaseConvergenceReport;
  readonly selectedConfigKey?: string | null;
  readonly selectedConfigSummary?: string | null;
  readonly requestedConfigKey?: string | null;
}

function pillarContributionText(pillar: PillarScorecard): string {
  if (!pillar.available) return '—';
  if (pillar.pillar === 'multi_rules') return `${pillar.bggContribution.toFixed(2)} base`;
  return `${formatSignedBgg(pillar.bggContribution, 3)} BGG`;
}

export function ReleaseConvergenceHeroPlate(props: ReleaseConvergenceHeroPlateProps) {
  const layout = createMemo(() =>
    computeWaterfallLayout(props.report.contributions, props.report.releaseTargetBgg),
  );
  const meetsTarget = () => props.report.gapToTargetBgg <= 0;
  const fellBackToDefault = () =>
    Boolean(
      props.requestedConfigKey &&
      props.selectedConfigKey &&
      props.requestedConfigKey !== props.selectedConfigKey,
    );

  return (
    <Plate id="overview-release-convergence" aria-label="Expected Box Release Convergence">
      <PlateHeader
        title="Release Convergence (1–6P Box)"
        controls={
          <div class={styles.provenanceRow}>
            <Badge tone="accent">{props.report.empiricalContributionCount} empirical</Badge>
            <Badge tone="caution">{props.report.modeledContributionCount} modeled</Badge>
          </div>
        }
      />

      <PlateBody>
        <div class={styles.heroTop}>
          <div class={styles.forecastBlock}>
            <span class={styles.forecastLabel}>Expected 1–6P Box BGG</span>
            <div class={styles.forecastValueRow}>
              <span class={styles.forecastValue}>{props.report.expectedBoxBgg.toFixed(2)}</span>
              <span class={cx(styles.forecastTarget, meetsTarget() ? 'delta-pos' : 'delta-neg')}>
                {meetsTarget()
                  ? `Meets ${props.report.releaseTargetBgg.toFixed(2)} target`
                  : `${formatSignedBgg(-props.report.gapToTargetBgg, 2)} vs ${props.report.releaseTargetBgg.toFixed(2)}`}
              </span>
            </div>
            <div class={styles.forecastMeta}>
              <span>
                80% interval: [{props.report.uncertaintyCi80[0].toFixed(2)},{' '}
                {props.report.uncertaintyCi80[1].toFixed(2)}]
              </span>
              <span>
                90% interval: [{props.report.uncertaintyCi90[0].toFixed(2)},{' '}
                {props.report.uncertaintyCi90[1].toFixed(2)}]
              </span>
              <span>
                MP + Solo subtotal: <strong>{props.report.mpPlusSoloBgg.toFixed(2)}</strong>
              </span>
              <Show when={props.selectedConfigSummary || props.selectedConfigKey}>
                <span title={props.selectedConfigKey ?? undefined}>
                  Ruleset: <strong>{props.selectedConfigSummary ?? props.selectedConfigKey}</strong>
                </span>
              </Show>
              <Show when={fellBackToDefault()}>
                <span class="delta-neg">
                  Saved ruleset not in active snapshot; showing default champion.
                </span>
              </Show>
            </div>
          </div>

          <div class={styles.waterfall} aria-label="Box BGG convergence waterfall">
            <div class={styles.waterfallAxis}>
              <span>Contribution</span>
              <div class={styles.axisTrack}>
                <span>{layout().domainMin.toFixed(1)}</span>
                <span>Target {props.report.releaseTargetBgg.toFixed(2)}</span>
                <span>{layout().domainMax.toFixed(1)}</span>
              </div>
              <span class="num">Δ BGG</span>
            </div>

            <For each={layout().rows} keyed={(r) => r.label}>
              {(row) => (
                <div class={styles.waterfallRow}>
                  <div class={styles.waterfallLabelCol}>
                    <div class={styles.waterfallTitleRow} title={row().label}>
                      <span>{humanizeConvergenceText(row().label)}</span>
                      <Badge tone={row().evidenceTier === 'empirical_model' ? 'accent' : 'neutral'}>
                        {evidenceLabel(row().evidenceTier)}
                      </Badge>
                    </div>
                    <span class={styles.waterfallNote}>{row().note}</span>
                  </div>

                  <div class={styles.barTrack} aria-hidden="true">
                    <span
                      class={styles.targetRule}
                      style={{ left: `${layout().targetPct.toFixed(2)}%` }}
                    />
                    <Show when={row().widthPct > 0}>
                      <span
                        class={cx(
                          styles.barSeg,
                          row().isBaseline
                            ? styles.barBase
                            : row().deltaBgg >= 0
                              ? styles.barPos
                              : styles.barNeg,
                        )}
                        style={{
                          left: `${row().leftPct.toFixed(2)}%`,
                          width: `${row().widthPct.toFixed(2)}%`,
                        }}
                      />
                    </Show>
                  </div>

                  <span
                    class={cx(
                      styles.waterfallDelta,
                      row().isBaseline
                        ? ''
                        : row().deltaBgg > 0
                          ? 'delta-pos'
                          : row().deltaBgg < 0
                            ? 'delta-neg'
                            : '',
                    )}
                  >
                    {row().isBaseline
                      ? row().deltaBgg.toFixed(2)
                      : formatSignedBgg(row().deltaBgg, 3)}
                  </span>
                </div>
              )}
            </For>

            <div class={styles.waterfallTotal}>
              <span>Expected 1–6P Box BGG</span>
              <span />
              <span class="num">{props.report.expectedBoxBgg.toFixed(2)}</span>
            </div>
          </div>
        </div>
      </PlateBody>

      <div class={styles.pillarStrip} aria-label="Release pillar scorecard">
        <For each={props.report.pillars} keyed={(p) => p.pillar}>
          {(pillar) => (
            <div class={styles.pillarCell}>
              <div class={styles.pillarHead}>
                <span class={styles.pillarTitle}>{pillar().title}</span>
                <Badge
                  tone={pillar().auditEvidenceTier === 'empirical_model' ? 'accent' : 'neutral'}
                >
                  {evidenceLabel(pillar().auditEvidenceTier)}
                </Badge>
              </div>

              <div class={styles.pillarValueRow}>
                <div>
                  <span class={styles.pillarValue}>{formatPillarValue(pillar())}</span>
                  <span class={styles.pillarUnit}>{pillar().unitLabel}</span>
                </div>
                <span
                  class={cx(
                    styles.pillarDelta,
                    pillar().pillar !== 'multi_rules' && pillar().bggContribution > 0
                      ? 'delta-pos'
                      : pillar().bggContribution < 0
                        ? 'delta-neg'
                        : '',
                  )}
                >
                  {pillarContributionText(pillar())}
                </span>
              </div>

              <p class={styles.pillarNote}>{pillar().confidenceNote}</p>

              <div class={styles.pillarFoot}>
                <Show
                  when={pillar().auditEvidenceTier !== pillar().bggEvidenceTier}
                  fallback={<span />}
                >
                  <span class={styles.pillarNote}>
                    BGG delta: {evidenceLabel(pillar().bggEvidenceTier)}
                  </span>
                </Show>
                <a href={pillar().route} class={styles.pillarLink}>
                  <span>{routeActionLabel(pillar().route)}</span>
                  <ArrowRight size={11} strokeWidth={1.9} aria-hidden="true" />
                </a>
              </div>
            </div>
          )}
        </For>
      </div>
    </Plate>
  );
}
