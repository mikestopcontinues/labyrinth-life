import { createMemo, For, Show } from 'solid-js';
import { EChart } from '~/lib/components/EChart';
import {
  humanSoloArchetype,
  humanSoloTier,
  SOLO_PILLARS,
  type SoloAudienceModeOverlay,
  type SoloConfigEntry,
  type SoloTierEval,
} from '~/lib/domain/solo';
import { formatSoloVariationSpec } from '~/lib/domain/soloFormat';
import {
  buildSoloSkillLadderChartOption,
  formatSoloPct,
  formatSoloSigned1,
  formatSoloSigned2,
} from '~/lib/domain/soloCharts';
import type { SoloTunerEval } from '~/lib/domain/soloTunerSchemas';
import { Badge, Cluster, MetricGrid, MetricTile, Plate, PlateBody, PlateHeader } from '~/ui';
import styles from '../SoloPage.module.css';

export interface SoloConfigDetailPlateProps {
  readonly config: SoloConfigEntry | null;
  readonly surrogateEval?: SoloTunerEval | null;
  readonly modeLabel?: string | null;
  readonly control: SoloConfigEntry | null;
  readonly oracleTier: SoloTierEval | null;
  readonly audience: SoloAudienceModeOverlay | null;
}

export function SoloConfigDetailPlate(props: SoloConfigDetailPlateProps) {
  const isSurrogate = () =>
    Boolean(props.surrogateEval && props.surrogateEval.source === 'surrogate');

  return (
    <Show
      when={!isSurrogate() && props.config ? props.config : null}
      fallback={
        <Show when={props.surrogateEval}>
          {(ev) => (
            <Plate aria-label="Predicted solo ruleset details">
              <PlateHeader
                title={`${props.modeLabel ?? 'Solo Mode'} · Predicted Variation`}
                controls={
                  <Cluster gap="xs">
                    <Badge tone="caution">Surrogate estimate · 0g</Badge>
                    <Badge tone={ev().activeInSweep ? 'baseline' : 'caution'}>
                      {ev().activeInSweep ? 'In sweep' : 'Paused in sweep'}
                    </Badge>
                  </Cluster>
                }
              />
              <PlateBody>
                <MetricGrid columns={4}>
                  <MetricTile
                    label="Predicted SoloScore"
                    value={ev().soloScore.toFixed(1)}
                    note={`±${ev().soloScoreSd.toFixed(1)} posterior SD`}
                  />
                  <MetricTile
                    label="Predicted 1P BGG"
                    value={ev().soloBgg.toFixed(2)}
                    note={`±${ev().soloBggSd.toFixed(2)} posterior SD`}
                  />
                  <MetricTile
                    label="Combined Box BGG"
                    value={ev().combinedBoxBgg.toFixed(2)}
                    note="Projected 1P + MP blend"
                  />
                  <MetricTile
                    label="Shared-Box Uplift"
                    value={formatSoloSigned2(ev().sharedBoxUplift)}
                    tone={ev().sharedBoxUplift >= 0 ? 'accent' : 'caution'}
                    note="Estimated vs. base MP"
                  />
                </MetricGrid>
                <p class={styles.soloDetailShared} style={{ 'margin-top': '10px' }}>
                  This rule combination has not been simulated on Cosmo yet. Pillar breakdowns and
                  the Skill Ladder chart will populate once it is screened or promoted in continuous
                  testing.
                </p>
              </PlateBody>
            </Plate>
          )}
        </Show>
      }
    >
      {(cfg) => <MeasuredSoloConfigDetail config={cfg()} props={props} />}
    </Show>
  );
}

function MeasuredSoloConfigDetail(inner: {
  readonly config: SoloConfigEntry;
  readonly props: SoloConfigDetailPlateProps;
}) {
  const skillChartOption = createMemo(() =>
    buildSoloSkillLadderChartOption(inner.config, inner.props.control, inner.props.oracleTier),
  );
  const spec = createMemo(() => formatSoloVariationSpec(inner.config.label));
  const detailRuleTokens = createMemo(() => [...spec().ruleTokens, ...spec().modifierTokens]);
  const liveAud = createMemo(() => inner.config.liveAudience ?? null);

  return (
    <Plate aria-label="Selected solo config details">
      <PlateHeader
        title={`${humanSoloArchetype(inner.config.archetype)} · ${spec().headline}`}
        controls={
          <Cluster gap="xs">
            <Badge tone="accent">SoloScore {inner.config.score.total.toFixed(2)}</Badge>
            <Show when={inner.props.control}>
              {(ctrl) => {
                const delta = () => inner.config.score.total - ctrl().score.total;
                return (
                  <Badge tone={delta() >= 0 ? 'accent' : 'caution'}>
                    {formatSoloSigned1(delta())} vs {formatSoloVariationSpec(ctrl().label).headline}
                  </Badge>
                );
              }}
            </Show>
            <Show
              when={inner.props.audience}
              fallback={
                <Show when={liveAud()}>
                  {(live) => (
                    <Badge title="Live Rust solo audience projection">
                      1P BGG {live().soloBgg.toFixed(2)} · {Math.round(100 - live().soloNotRecPct)}%
                      ok
                    </Badge>
                  )}
                </Show>
              }
            >
              {(aud) => (
                <Badge>
                  1P BGG {aud().unifiedSoloBgg.toFixed(2)} ·{' '}
                  {Math.round(aud().unified1PApprovalPct)}% ok
                </Badge>
              )}
            </Show>
            <Show when={inner.props.audience?.r10PolicyUndertrained}>
              <Badge
                tone="caution"
                title={
                  inner.props.audience?.r10Note ?? 'solo-v6 cold-start R10 policy undertrained'
                }
              >
                ◌ R10 undertrained
              </Badge>
            </Show>
            <Show when={inner.config.isControl}>
              <Badge tone="caution">Control</Badge>
            </Show>
            <Show when={inner.config.score.passPhase0}>
              <Badge tone="accent">Pass</Badge>
            </Show>
          </Cluster>
        }
      />

      <PlateBody>
        <Show when={detailRuleTokens().length > 0 || inner.config.commonAxes.length > 0}>
          <div class={styles.soloDetailSummary} title={inner.config.label}>
            <Show when={detailRuleTokens().length > 0}>
              <div class={styles.soloDetailRules}>
                <For each={detailRuleTokens()}>
                  {(tok, idx) => (
                    <>
                      <Show when={idx() > 0}>
                        <span class={styles.soloRuleSep} aria-hidden="true">
                          ·
                        </span>
                      </Show>
                      <span>{tok}</span>
                    </>
                  )}
                </For>
              </div>
            </Show>
            <Show when={inner.config.commonAxes.length > 0}>
              <div class={styles.soloDetailShared}>
                <For each={inner.config.commonAxes} keyed={(chip) => chip}>
                  {(chip, idx) => (
                    <>
                      <Show when={idx() > 0}>
                        <span class={styles.soloRuleSep} aria-hidden="true">
                          ·
                        </span>
                      </Show>
                      <span>{chip()}</span>
                    </>
                  )}
                </For>
              </div>
            </Show>
          </div>
        </Show>

        <div class={styles.pillarsBar}>
          <For each={SOLO_PILLARS} keyed={(p) => p.key}>
            {(pillar) => (
              <div class={styles.pillar}>
                <span class="eyebrow">
                  {pillar().label} ({pillar().weightPct}%)
                </span>
                <span class="mono">{inner.config.score[pillar().key].toFixed(1)}</span>
              </div>
            )}
          </For>
        </div>

        <div class={styles.chartCol}>
          <div class={styles.chartHead}>
            <span class="eyebrow">Skill Ladder</span>
            <div class={styles.legendRow}>
              <span class={styles.legendItem}>
                <i class={styles.legendWin} /> Win Rate
              </span>
              <span class={styles.legendItem}>
                <i class={styles.legendProg} /> Progress
              </span>
              <Show when={inner.props.control}>
                <span class={styles.legendItem}>
                  <i class={styles.legendCtrl} /> Control Win%
                </span>
              </Show>
              <Show when={inner.props.oracleTier}>
                {(orc) => (
                  <span class={styles.legendItem}>
                    <i class={styles.legendOracle} /> {humanSoloTier(orc().agentTier)}{' '}
                    {formatSoloPct(orc().winRate)}
                  </span>
                )}
              </Show>
            </div>
          </div>
          <EChart
            option={skillChartOption()}
            height="250px"
            ariaLabel="Solo skill ladder win rate and progress by AI tier"
          />
        </div>
      </PlateBody>
    </Plate>
  );
}
