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
} from '~/lib/domain/soloCharts';
import { Badge, Cluster, Plate, PlateBody, PlateHeader } from '~/ui';
import styles from '../SoloPage.module.css';

export interface SoloConfigDetailPlateProps {
  readonly config: SoloConfigEntry;
  readonly control: SoloConfigEntry | null;
  readonly oracleTier: SoloTierEval | null;
  readonly audience: SoloAudienceModeOverlay | null;
}

export function SoloConfigDetailPlate(props: SoloConfigDetailPlateProps) {
  const skillChartOption = createMemo(() =>
    buildSoloSkillLadderChartOption(props.config, props.control, props.oracleTier),
  );
  const spec = createMemo(() => formatSoloVariationSpec(props.config.label));
  const detailRuleTokens = createMemo(() => [...spec().ruleTokens, ...spec().modifierTokens]);
  const liveAud = createMemo(() => props.config.liveAudience ?? null);

  return (
    <Plate aria-label="Selected solo config details">
      <PlateHeader
        title={`${humanSoloArchetype(props.config.archetype)} · ${spec().headline}`}
        controls={
          <Cluster gap="xs">
            <Badge tone="accent">SoloScore {props.config.score.total.toFixed(2)}</Badge>
            <Show when={props.control}>
              {(ctrl) => {
                const delta = () => props.config.score.total - ctrl().score.total;
                return (
                  <Badge tone={delta() >= 0 ? 'accent' : 'caution'}>
                    {formatSoloSigned1(delta())} vs {formatSoloVariationSpec(ctrl().label).headline}
                  </Badge>
                );
              }}
            </Show>
            <Show
              when={props.audience}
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
            <Show when={props.audience?.r10PolicyUndertrained}>
              <Badge
                tone="caution"
                title={props.audience?.r10Note ?? 'solo-v6 cold-start R10 policy undertrained'}
              >
                ◌ R10 undertrained
              </Badge>
            </Show>
            <Show when={props.config.isControl}>
              <Badge tone="caution">Control</Badge>
            </Show>
            <Show when={props.config.score.passPhase0}>
              <Badge tone="accent">Pass</Badge>
            </Show>
          </Cluster>
        }
      />

      <PlateBody>
        <Show when={detailRuleTokens().length > 0 || props.config.commonAxes.length > 0}>
          <div class={styles.soloDetailSummary} title={props.config.label}>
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
            <Show when={props.config.commonAxes.length > 0}>
              <div class={styles.soloDetailShared}>
                <For each={props.config.commonAxes} keyed={(chip) => chip}>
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
                <span class="mono">{props.config.score[pillar().key].toFixed(1)}</span>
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
              <Show when={props.control}>
                <span class={styles.legendItem}>
                  <i class={styles.legendCtrl} /> Control Win%
                </span>
              </Show>
              <Show when={props.oracleTier}>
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
