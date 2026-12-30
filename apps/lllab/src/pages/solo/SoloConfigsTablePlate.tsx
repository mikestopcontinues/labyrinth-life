import { ExternalLink } from '@lucide/solid';
import { createMemo, For, Show } from 'solid-js';
import { cx } from '~/lib/client/cx';
import { resolveSoloPlaytestTarget } from '~/lib/domain/playtestLink';
import {
  getOracleEvalTier,
  getPrimaryEvalTier,
  humanSoloArchetype,
  isSoloBayesDataset,
  type SoloAudienceModeOverlay,
  type SoloConfigAblationSummary,
  type SoloConfigEntry,
  type SoloDatasetKey,
} from '~/lib/domain/solo';
import { formatSoloVariationSpec } from '~/lib/domain/soloFormat';
import {
  formatSoloPct,
  formatSoloPct1,
  formatSoloSigned1,
  formatSoloSignedPct1,
} from '~/lib/domain/soloCharts';
import { Badge, DataTable, Plate, PlateHeader, TableScroll } from '~/ui';
import styles from '../SoloPage.module.css';

export interface SoloConfigsTablePlateProps {
  readonly mode: 'champions' | 'all';
  readonly distilled?: boolean;
  readonly showPlayAction?: boolean;
  readonly dataset?: SoloDatasetKey;
  readonly number?: string;
  readonly title: string;
  readonly configs: readonly SoloConfigEntry[];
  readonly selectedConfigId: string;
  readonly hasControls: boolean;
  readonly hasAudienceOverlay?: boolean;
  readonly audienceStudyLabel?: string | null;
  readonly hasAblations: boolean;
  readonly hasOracleTier: boolean;
  readonly hasStallRotary: boolean;
  readonly primaryTierColLabel: string;
  readonly oracleTierColLabel: string;
  readonly controlsByArchetype: ReadonlyMap<string, SoloConfigEntry>;
  readonly ablationByConfig: ReadonlyMap<string, SoloConfigAblationSummary>;
  readonly audienceByVariant: Readonly<Record<string, SoloAudienceModeOverlay>>;
  readonly audienceByArchetype?: Readonly<Record<string, SoloAudienceModeOverlay>>;
  readonly onSelectConfig: (configId: string) => void;
}

function VariationTokenLine(lineProps: {
  readonly tokens: readonly string[];
  readonly primary?: boolean;
}) {
  return (
    <span class={cx(styles.soloRuleLine, lineProps.primary && styles.soloRuleLinePrimary)}>
      <For each={lineProps.tokens}>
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
    </span>
  );
}

export function SoloConfigsTablePlate(props: SoloConfigsTablePlateProps) {
  const isChampions = () => props.mode === 'champions';
  const showFullMetrics = () => !props.distilled;
  const showAudienceCols = () =>
    isChampions() &&
    (Boolean(props.hasAudienceOverlay) || props.configs.some((c) => Boolean(c.liveAudience)));

  return (
    <Plate>
      <PlateHeader number={props.number} title={props.title} />
      <TableScroll>
        <DataTable interactive>
          <thead>
            <tr>
              <Show when={!isChampions()}>
                <th class="num">#</th>
              </Show>
              <th>{isChampions() ? 'Mode' : 'Archetype'}</th>
              <th class={styles.variationCol}>{isChampions() ? 'Ruleset' : 'Variation'}</th>
              <th class="num">SoloScore</th>
              <Show when={showFullMetrics() && props.hasControls}>
                <th
                  class="num"
                  title={isChampions() ? 'Champion SoloScore minus strip91 control' : undefined}
                >
                  vs Ctrl
                </th>
              </Show>
              <Show when={showAudienceCols()}>
                <th
                  class="num"
                  title={
                    props.audienceStudyLabel
                      ? `${props.audienceStudyLabel} 1P BGG forecast`
                      : '1P BGG forecast'
                  }
                >
                  1P BGG
                </th>
                <th
                  class="num"
                  title={
                    props.audienceStudyLabel
                      ? `${props.audienceStudyLabel} 1P Recommended+ share`
                      : '1P Recommended+ share'
                  }
                >
                  1P Ok
                </th>
              </Show>
              <Show when={showFullMetrics()}>
                <th class="num" title={isChampions() ? 'Skill (25%)' : undefined}>
                  SK
                </th>
                <th class="num" title={isChampions() ? 'Deck Reuse (20%)' : undefined}>
                  DR
                </th>
                <th class="num" title={isChampions() ? 'Tension (20%)' : undefined}>
                  TN
                </th>
                <th class="num" title={isChampions() ? 'Anti-Exploit (15%)' : undefined}>
                  AE
                </th>
                <th class="num" title={isChampions() ? 'Spatial Flow (10%)' : undefined}>
                  SF
                </th>
                <Show when={isChampions()}>
                  <th class="num" title="Meaningfulness (10%)">
                    MN
                  </th>
                </Show>
              </Show>
              <th class="num">{props.primaryTierColLabel}</th>
              <Show when={showFullMetrics() && props.hasAblations}>
                <th
                  class="num"
                  title="Largest paired ablation win-rate shift (base Win% minus ablated Win%; hover cell for all ablations)"
                >
                  Abl ΔWin
                </th>
              </Show>
              <Show when={showFullMetrics() && props.hasOracleTier}>
                <th class="num" title="Matched-budget omniscient Oracle ceiling win rate">
                  {props.oracleTierColLabel}
                </th>
              </Show>
              <th class="num">Turns</th>
              <Show when={showFullMetrics()}>
                <th class="num" title="Single-hex rotary turn rate">
                  Rotary
                </th>
                <Show when={props.hasStallRotary}>
                  <th
                    class="num"
                    title="Stall rotary rate: 2+ consecutive in-hex turns without hazard"
                  >
                    Stall
                  </th>
                </Show>
              </Show>
              <Show when={props.showPlayAction}>
                <th class="num">Play</th>
              </Show>
            </tr>
          </thead>
          <tbody>
            <For each={props.configs} keyed={(c) => c.configId}>
              {(cfg, idx) => {
                const pTier = createMemo(() => getPrimaryEvalTier(cfg().tiers));
                const orc = createMemo(() => getOracleEvalTier(cfg().tiers));
                const abl = createMemo(() => props.ablationByConfig.get(cfg().configId) ?? null);
                const ctrlDelta = createMemo(() => {
                  if (!isChampions() && cfg().isControl) return null;
                  const ctrl = props.controlsByArchetype.get(cfg().archetype);
                  return ctrl ? cfg().score.total - ctrl.score.total : null;
                });
                const exactVariantAud = createMemo(
                  () => props.audienceByVariant[cfg().label] ?? null,
                );
                const aud = createMemo(() => {
                  if (exactVariantAud()) return exactVariantAud();
                  if (
                    isChampions() &&
                    props.audienceByArchetype &&
                    !isSoloBayesDataset(props.dataset)
                  ) {
                    return props.audienceByArchetype[cfg().archetype] ?? null;
                  }
                  return null;
                });
                const liveAud = createMemo(() => cfg().liveAudience ?? null);
                const bggDisplay = createMemo(() => {
                  const overlay = aud();
                  if (overlay) {
                    return {
                      bgg: overlay.unifiedSoloBgg,
                      okPct: Math.round(overlay.unified1PApprovalPct),
                      source: props.audienceStudyLabel ?? 'SoloCQR v3',
                    };
                  }
                  const live = liveAud();
                  if (live) {
                    return {
                      bgg: live.soloBgg,
                      okPct: Math.round(100 - live.soloNotRecPct),
                      source: 'Live Rust solo model',
                    };
                  }
                  return null;
                });
                const spec = createMemo(() => formatSoloVariationSpec(cfg().label));
                const secondaryLines = createMemo(() => [
                  ...(spec().ruleTokens.length > 0 ? [spec().ruleTokens] : []),
                  ...(spec().modifierTokens.length > 0 ? [spec().modifierTokens] : []),
                ]);
                return (
                  <tr
                    class={cx(cfg().configId === props.selectedConfigId && 'is-selected')}
                    onClick={() => props.onSelectConfig(cfg().configId)}
                  >
                    <Show when={!isChampions()}>
                      <td class="num mono">{idx() + 1}</td>
                    </Show>
                    <td class={styles.modeCol}>
                      <Show when={isChampions()} fallback={humanSoloArchetype(cfg().archetype)}>
                        <strong>{humanSoloArchetype(cfg().archetype)}</strong>
                      </Show>
                    </td>
                    <td class={styles.variationCol} title={cfg().label}>
                      <div class={styles.soloRuleLines}>
                        <div class={styles.soloRulePrimaryRow}>
                          <VariationTokenLine
                            tokens={
                              spec().primaryTokens.length > 0
                                ? spec().primaryTokens
                                : [spec().headline]
                            }
                            primary
                          />
                          <Show when={!isChampions() && cfg().isControl}>
                            <Badge tone="caution">control</Badge>
                          </Show>
                        </div>
                        <For each={secondaryLines()}>
                          {(line) => <VariationTokenLine tokens={line} />}
                        </For>
                      </div>
                    </td>
                    <td class="num">
                      <strong>{cfg().score.total.toFixed(2)}</strong>
                    </td>
                    <Show when={showFullMetrics() && props.hasControls}>
                      <td class="num">
                        <Show when={ctrlDelta() !== null} fallback="—">
                          <span class={ctrlDelta()! >= 0 ? 'delta-pos' : 'delta-neg'}>
                            {formatSoloSigned1(ctrlDelta()!)}
                          </span>
                        </Show>
                      </td>
                    </Show>
                    <Show when={showAudienceCols()}>
                      <td
                        class="num"
                        title={
                          bggDisplay()
                            ? `${bggDisplay()!.source}: ${bggDisplay()!.bgg.toFixed(2)} 1P BGG`
                            : undefined
                        }
                      >
                        <strong>{bggDisplay() ? bggDisplay()!.bgg.toFixed(2) : '—'}</strong>
                      </td>
                      <td
                        class="num"
                        title={
                          bggDisplay()
                            ? `${bggDisplay()!.source}: ${bggDisplay()!.okPct}% Recommended+`
                            : undefined
                        }
                      >
                        {bggDisplay() ? `${bggDisplay()!.okPct}%` : '—'}
                      </td>
                    </Show>
                    <Show when={showFullMetrics()}>
                      <td class="num">{cfg().score.sk.toFixed(1)}</td>
                      <td class="num">{cfg().score.dr.toFixed(1)}</td>
                      <td class="num">{cfg().score.tn.toFixed(1)}</td>
                      <td class="num">{cfg().score.ae.toFixed(1)}</td>
                      <td class="num">{cfg().score.sf.toFixed(1)}</td>
                      <Show when={isChampions()}>
                        <td class="num">{cfg().score.mn.toFixed(1)}</td>
                      </Show>
                    </Show>
                    <td class="num">
                      {pTier() ? formatSoloPct(pTier()!.winRate) : '—'}
                      <Show when={aud()?.r10PolicyUndertrained}>
                        <span
                          class={styles.lowConfDot}
                          title={aud()?.r10Note ?? 'R10 neural policy undertrained'}
                        >
                          {' '}
                          ◌
                        </span>
                      </Show>
                    </td>
                    <Show when={showFullMetrics() && props.hasAblations}>
                      <td class="num" title={abl()?.tooltip}>
                        <Show when={abl()} fallback="—">
                          {(summary) => (
                            <strong class={summary().primaryDelta >= 0 ? 'delta-pos' : 'delta-neg'}>
                              {formatSoloSignedPct1(summary().primaryDelta)}
                            </strong>
                          )}
                        </Show>
                      </td>
                    </Show>
                    <Show when={showFullMetrics() && props.hasOracleTier}>
                      <td class="num">{orc() ? formatSoloPct(orc()!.winRate) : '—'}</td>
                    </Show>
                    <td class="num">{pTier() ? pTier()!.avgTurns.toFixed(1) : '—'}</td>
                    <Show when={showFullMetrics()}>
                      <td class="num">{pTier() ? formatSoloPct1(pTier()!.pureRotaryRate) : '—'}</td>
                      <Show when={props.hasStallRotary}>
                        <td class="num">
                          {pTier()?.stallRotaryRate !== null &&
                          pTier()?.stallRotaryRate !== undefined
                            ? formatSoloPct1(pTier()!.stallRotaryRate!)
                            : '—'}
                        </td>
                      </Show>
                    </Show>
                    <Show when={props.showPlayAction}>
                      <td class="num">
                        <Show
                          when={resolveSoloPlaytestTarget(cfg().archetype, {
                            configId: cfg().configId,
                            dataset: props.dataset,
                          })}
                          fallback="—"
                        >
                          {(target) => {
                            const variantLabel = () =>
                              target().variant === 'wave1' ? 'Wave 1' : 'v7';
                            const label = () =>
                              target().exactMatch
                                ? `Play ${variantLabel()}`
                                : `Play ${variantLabel()} preset`;
                            const title = () =>
                              target().exactMatch
                                ? `Open this exact ${variantLabel()} solo preset in Playtest`
                                : `This evaluated cell is not a compiled Playtest preset; opens the closest ${variantLabel()} preset for this mode`;
                            return (
                              <a
                                href={target().href}
                                target="_blank"
                                rel="noopener noreferrer"
                                class={styles.inlinePlayLink}
                                title={title()}
                                aria-label={`Play ${humanSoloArchetype(cfg().archetype)} (${variantLabel()}${target().exactMatch ? '' : ' preset'}) in Playtest`}
                                onClick={(ev) => ev.stopPropagation()}
                              >
                                <span>{label()}</span>
                                <ExternalLink size={11} strokeWidth={1.8} aria-hidden="true" />
                              </a>
                            );
                          }}
                        </Show>
                      </td>
                    </Show>
                  </tr>
                );
              }}
            </For>
          </tbody>
        </DataTable>
      </TableScroll>
    </Plate>
  );
}
