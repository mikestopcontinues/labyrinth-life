import { createMemo, For, Show } from 'solid-js';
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

export interface SoloDeepDiagnosticsPlateProps {
  readonly config: SoloConfigEntry;
  readonly audience: SoloAudienceModeOverlay | null;
  readonly audienceStudyLabel: string | null;
  readonly archetypeFinalistId: string | null;
  readonly ablations: readonly SoloAblationEntry[];
  readonly hasStallRotary: boolean;
  readonly onSelectConfig: (configId: string) => void;
}

export function SoloDeepDiagnosticsPlate(props: SoloDeepDiagnosticsPlateProps) {
  const primaryTier = createMemo(() => getPrimaryEvalTier(props.config.tiers));

  const defeatEntries = createMemo(() => {
    const tier = primaryTier();
    if (!tier) return [];
    return Object.entries(tier.defeatReasons).toSorted((a, b) => b[1] - a[1]);
  });

  const modeMetricEntries = createMemo(() => {
    const tier = primaryTier();
    if (!tier) return [];
    return Object.entries(tier.modeMetrics).toSorted((a, b) => a[0].localeCompare(b[0]));
  });

  const powerPickEntries = createMemo(() => {
    const tier = primaryTier();
    if (!tier || tier.powerOffered.length < 16 || tier.powerPicked.length < 16) return [];
    return SOLO_POWER_ORDER.map((power, i) => {
      const offered = tier.powerOffered[i] ?? 0;
      const picked = tier.powerPicked[i] ?? 0;
      return {
        power,
        offered,
        picked,
        rate: offered > 0 ? picked / offered : 0,
      };
    });
  });

  const hasAny = () =>
    props.config.tiers.length > 0 ||
    defeatEntries().length > 0 ||
    modeMetricEntries().length > 0 ||
    powerPickEntries().length > 0 ||
    Boolean(props.audience) ||
    props.ablations.length > 0;

  return (
    <Show when={hasAny()}>
      <Plate id="solo-deep-diagnostics" aria-label="Deep diagnostics">
        <PlateHeader
          title="Deep Diagnostics"
          controls={
            <span class={`mono ${styles.audMeta}`}>
              {props.config.tiers.length} {props.config.tiers.length === 1 ? 'tier' : 'tiers'}
              <Show when={props.ablations.length > 0}>
                {` · ${props.ablations.length} ${props.ablations.length === 1 ? 'ablation' : 'ablations'}`}
              </Show>
            </span>
          }
        />

        <PlateBody>
          <Show when={props.config.tiers.length > 0}>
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
                      <Show when={props.hasStallRotary}>
                        <th class="num" title="2+ consecutive in-hex turns without hazard">
                          Stall
                        </th>
                      </Show>
                      <th class="num">Q-Gap</th>
                      <th class="num">Dead%</th>
                    </tr>
                  </thead>
                  <tbody>
                    <For each={props.config.tiers} keyed={(t) => t.agentTier}>
                      {(tier) => (
                        <tr>
                          <td class="mono">
                            <strong>{humanSoloTier(tier().agentTier)}</strong>
                          </td>
                          <td class="num">{tier().numGames}</td>
                          <td class="num">
                            <strong>{formatSoloPct(tier().winRate)}</strong>
                          </td>
                          <td class="num">{formatSoloPct(tier().avgProgressNorm)}</td>
                          <td class="num">{tier().avgTurns.toFixed(1)}</td>
                          <td class="num">{formatSoloPct(tier().clutchRate)}</td>
                          <td class="num">{formatSoloPct1(tier().pureRotaryRate)}</td>
                          <Show when={props.hasStallRotary}>
                            <td class="num">
                              {tier().stallRotaryRate !== null
                                ? formatSoloPct1(tier().stallRotaryRate!)
                                : '—'}
                            </td>
                          </Show>
                          <td class="num">{tier().avgQGap.toFixed(3)}</td>
                          <td class="num">{formatSoloPct(tier().walkingDeadFrac)}</td>
                        </tr>
                      )}
                    </For>
                  </tbody>
                </DataTable>
              </TableScroll>
            </div>
          </Show>

          <Show when={defeatEntries().length > 0 || modeMetricEntries().length > 0}>
            <div class={styles.subMetricsGrid}>
              <Show when={defeatEntries().length > 0}>
                <div class={styles.subBlock}>
                  <span class="eyebrow">
                    Defeat Reasons ({humanSoloTier(primaryTier()!.agentTier)})
                  </span>
                  <Cluster gap="xs">
                    <For each={defeatEntries()} keyed={(e) => e[0]}>
                      {(entry) => (
                        <Badge>
                          {humanDefeatReason(entry()[0])}: {entry()[1]}
                        </Badge>
                      )}
                    </For>
                  </Cluster>
                </div>
              </Show>

              <Show when={modeMetricEntries().length > 0}>
                <div class={styles.subBlock}>
                  <span class="eyebrow">
                    Mode Telemetry ({humanSoloTier(primaryTier()!.agentTier)})
                  </span>
                  <DefinitionGrid columns={3}>
                    <For each={modeMetricEntries()} keyed={(e) => e[0]}>
                      {(entry) => (
                        <DefinitionItem label={humanModeMetricKey(entry()[0])}>
                          <span class="mono">{formatSoloModeMetric(entry()[0], entry()[1])}</span>
                        </DefinitionItem>
                      )}
                    </For>
                  </DefinitionGrid>
                </div>
              </Show>
            </div>
          </Show>

          <Show when={powerPickEntries().length > 0 || props.audience}>
            <div class={styles.subMetricsGrid}>
              <Show when={powerPickEntries().length > 0}>
                <div class={styles.subBlock}>
                  <span class="eyebrow">
                    16-Power Pick Rate ({humanSoloTier(primaryTier()!.agentTier)})
                  </span>
                  <div class={styles.powerGrid}>
                    <For each={powerPickEntries()} keyed={(p) => p.power}>
                      {(entry) => (
                        <div
                          class={styles.powerCell}
                          title={`${entry().power}: picked ${entry().picked} / offered ${entry().offered}`}
                        >
                          <span class={styles.powerName}>
                            <PowerSwatch color={POWER_HUES[entry().power] ?? '#ccc'} />
                            <span>{entry().power}</span>
                          </span>
                          <span class="mono">{formatSoloPct(entry().rate)}</span>
                        </div>
                      )}
                    </For>
                  </div>
                </div>
              </Show>

              <Show when={props.audience}>
                {(aud) => {
                  const hasSharedBoxCohorts = createMemo(() =>
                    SOLO_SHARED_BOX_COHORTS.some((c) => aud().byCohort[c.key] !== undefined),
                  );
                  const hasLegacyCohorts = createMemo(() =>
                    SOLO_COHORT_ORDER.some((c) => aud().byCohort[c.key] !== undefined),
                  );
                  return (
                    <div class={styles.subBlock}>
                      <div class={styles.chartHead}>
                        <span class="eyebrow">
                          {hasSharedBoxCohorts()
                            ? `${props.audienceStudyLabel ?? 'SoloCQR v2'} · Shared-Box Cohorts`
                            : hasLegacyCohorts()
                              ? `${props.audienceStudyLabel ?? '1P'} Audience (5 Cohorts)`
                              : `${props.audienceStudyLabel ?? 'SoloCQR v2'} · Quant Forecast`}
                        </span>
                        <span class={`mono ${styles.audMeta}`}>
                          <Show
                            when={aud().wave2}
                            fallback={
                              <>
                                BGG <strong>{aud().unifiedSoloBgg.toFixed(2)}</strong>
                                <Show when={aud().quantCqr80}>
                                  {(ci) => (
                                    <>
                                      {' '}
                                      [{ci()[0].toFixed(2)}, {ci()[1].toFixed(2)}]
                                    </>
                                  )}
                                </Show>
                              </>
                            }
                          >
                            {(w2) => (
                              <>
                                Base {(aud().baselineSoloBgg ?? aud().unifiedSoloBgg).toFixed(2)}
                                {' → Enhanced '}
                                <strong class="delta-pos">
                                  {w2().unifiedSoloBgg.toFixed(2)}
                                </strong>{' '}
                                [{w2().unifiedCi80[0].toFixed(2)}, {w2().unifiedCi80[1].toFixed(2)}]{' '}
                                <span
                                  class={w2().structuralLiftBgg >= 0 ? 'delta-pos' : 'delta-neg'}
                                >
                                  ({formatSoloSigned2(w2().structuralLiftBgg)})
                                </span>
                              </>
                            )}
                          </Show>
                        </span>
                      </div>

                      <Show when={hasSharedBoxCohorts()}>
                        <div class={styles.cohortLegend}>
                          <span class={styles.legendItem}>
                            <i class={styles.legendBaseBar} /> Baseline
                          </span>
                          <Show when={aud().wave2}>
                            <span class={styles.legendItem}>
                              <i class={styles.legendW2Bar} /> Enhanced
                            </span>
                          </Show>
                        </div>
                        <div class={styles.cohortList}>
                          <For each={SOLO_SHARED_BOX_COHORTS} keyed={(c) => c.key}>
                            {(cohort) => {
                              const baseScore = () => aud().byCohort[cohort().key];
                              const w2Score = () =>
                                aud().wave2?.byCohortD1To5[cohort().key] ?? null;
                              return (
                                <Show when={baseScore()}>
                                  {(sc) => {
                                    const basePct = () =>
                                      Math.max(4, Math.min(100, (sc().score1To5 / 5) * 100));
                                    const w2Pct = () => {
                                      const w = w2Score();
                                      return w !== null
                                        ? Math.max(4, Math.min(100, (w / 5) * 100))
                                        : null;
                                    };
                                    return (
                                      <div
                                        class={styles.cohortRowDual}
                                        title={`${cohort().label} (${cohort().sharePct}% solo share)`}
                                      >
                                        <span class={styles.cohortLabel}>
                                          {cohort().label}{' '}
                                          <span class={styles.cohortShare}>
                                            {Math.round(cohort().sharePct)}%
                                          </span>
                                        </span>
                                        <div class={styles.cohortTrack}>
                                          <Show when={w2Pct() !== null}>
                                            <span
                                              class={styles.cohortFillW2}
                                              style={{ width: `${w2Pct()!}%` }}
                                            />
                                          </Show>
                                          <span
                                            class={styles.cohortFill}
                                            style={{ width: `${basePct()}%` }}
                                          />
                                        </div>
                                        <span class={`mono ${styles.cohortScoreDual}`}>
                                          {sc().score1To5.toFixed(2)}
                                          <Show when={w2Score() !== null}>
                                            {' → '}
                                            <strong
                                              class={
                                                w2Score()! >= sc().score1To5
                                                  ? 'delta-pos'
                                                  : 'delta-neg'
                                              }
                                            >
                                              {w2Score()!.toFixed(2)}
                                            </strong>
                                          </Show>
                                        </span>
                                      </div>
                                    );
                                  }}
                                </Show>
                              );
                            }}
                          </For>
                        </div>
                      </Show>

                      <Show when={!hasSharedBoxCohorts() && hasLegacyCohorts()}>
                        <div class={styles.cohortList}>
                          <For each={SOLO_COHORT_ORDER} keyed={(c) => c.key}>
                            {(cohort) => {
                              const score = () => aud().byCohort[cohort().key];
                              return (
                                <Show when={score()}>
                                  {(sc) => {
                                    const widthPct = () =>
                                      Math.max(4, Math.min(100, (sc().score1To5 / 5) * 100));
                                    return (
                                      <div class={styles.cohortRow}>
                                        <span class={styles.cohortLabel}>{cohort().label}</span>
                                        <div class={styles.cohortTrack}>
                                          <span
                                            class={styles.cohortFill}
                                            style={{ width: `${widthPct()}%` }}
                                          />
                                        </div>
                                        <span class={`mono ${styles.cohortScore}`}>
                                          <strong>{sc().score1To5.toFixed(2)}</strong>/5 ·{' '}
                                          {Math.round(sc().actionApp)}%
                                        </span>
                                      </div>
                                    );
                                  }}
                                </Show>
                              );
                            }}
                          </For>
                        </div>
                      </Show>

                      <Show when={!hasSharedBoxCohorts() && !hasLegacyCohorts()}>
                        <DefinitionGrid columns={3}>
                          <DefinitionItem label="1P Rec+">
                            <span class="mono">{Math.round(aud().unified1PApprovalPct)}%</span>
                          </DefinitionItem>
                          <DefinitionItem label="1P Best">
                            <span class="mono">
                              {Math.round(aud().pollBestPct ?? aud().topChoiceSharePct)}%
                            </span>
                          </DefinitionItem>
                          <Show
                            when={aud().mechDeltaBgg !== null && aud().mechDeltaBgg !== undefined}
                          >
                            <DefinitionItem label="Mech Health Δ">
                              <span
                                class={`mono ${aud().mechDeltaBgg! >= 0 ? 'delta-pos' : 'delta-neg'}`}
                              >
                                {formatSoloSigned2(aud().mechDeltaBgg!)}
                              </span>
                            </DefinitionItem>
                          </Show>
                        </DefinitionGrid>
                        <Show when={props.archetypeFinalistId}>
                          {(finId) => (
                            <div>
                              <Button onClick={() => props.onSelectConfig(finId())}>
                                Inspect archetype finalist &amp; Wave 2 lift
                              </Button>
                            </div>
                          )}
                        </Show>
                      </Show>
                    </div>
                  );
                }}
              </Show>
            </div>
          </Show>

          <Show when={props.ablations.length > 0}>
            <div class={styles.ablationsBlock}>
              <span class="eyebrow">Mechanism Ablations</span>
              <TableScroll>
                <DataTable>
                  <thead>
                    <tr>
                      <th>Ablation</th>
                      <th
                        class="num"
                        title="Base Win% minus ablated Win% (positive = mechanism helps)"
                      >
                        Δ Win%
                      </th>
                      <th class="num">Δ Progress</th>
                      <th class="num">Policy JSD</th>
                      <th class="num">Seeds</th>
                    </tr>
                  </thead>
                  <tbody>
                    <For each={props.ablations} keyed={(a) => a.ablationConfigId}>
                      {(ab) => (
                        <tr>
                          <td>
                            <strong>{humanAblationKind(ab().ablationKind)}</strong>
                          </td>
                          <td class="num">
                            <strong class={ab().winRateDelta >= 0 ? 'delta-pos' : 'delta-neg'}>
                              {formatSoloSignedPct1(ab().winRateDelta)}
                            </strong>
                          </td>
                          <td class="num">{formatSoloSignedPct1(ab().progressDelta)}</td>
                          <td class="num">{ab().policyJsd.toFixed(4)}</td>
                          <td class="num">{ab().numSeeds}</td>
                        </tr>
                      )}
                    </For>
                  </tbody>
                </DataTable>
              </TableScroll>
            </div>
          </Show>
        </PlateBody>
      </Plate>
    </Show>
  );
}
