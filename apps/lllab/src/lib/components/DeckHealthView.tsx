import { createMemo, For, Show } from 'solid-js';
import { cx } from '~/lib/client/cx';
import {
  DIMENSION_META,
  humanCategory,
  normalizeCredibleBandMap,
  normalizeOntologySlug,
  ROLE_DIMENSIONS,
  type CategoryCredibleBand,
  type LiveDimensionDistributions,
  type RepeatedStemEntry,
  type RoleDimensionKey,
} from '~/lib/domain/roleHealth';

export type { CategoryCredibleBand };
import { POWER_HUES } from '~/lib/domain/ruleset';
import styles from './DeckHealthView.module.css';

export interface DeckHealthBreakdown {
  totalObjective100: number;
  meanContextualUtility100: number;
  klPenaltyTotal: number;
  klByAxis: Record<string, number>;
  collisionPenaltyTotal: number;
  duplicateStems?: { stem: string; count: number }[];
  empiricalDistributions?: Record<string, Record<string, number>>;
}

export interface DeckHealthNonHumanRow {
  cardId: string;
  powers: [string, string];
  flatName: string;
  ontology: string;
  agency10: number;
  workingSetFit100: number;
  workingWeakestRank: number;
}

export interface DeckHealthBottomRow {
  weakestRank: number;
  cardId: string;
  powers: [string, string];
  flatName: string;
  ontology?: string;
  setFit100: number;
  topIdeas?: { flatName: string; score: number }[];
}

export interface DeckHealthAudit {
  studyId?: string;
  priors?: Record<string, Record<string, number>>;
  priorBands?: Record<string, Record<string, CategoryCredibleBand>>;
  canonicalObjectiveBefore?: DeckHealthBreakdown;
  workingBaselineObjective?: DeckHealthBreakdown;
  objectiveLiftPts?: number;
  modifiedCards?: readonly unknown[];
  sentientMythicAndNonHumanRolesInBaseline?: DeckHealthNonHumanRow[];
  bottom15Overall?: DeckHealthBottomRow[];
}

export interface DeckHealthViewProps {
  audit: DeckHealthAudit | null;
  priors?: Record<string, Record<string, number>>;
  priorBands?: Record<string, Record<string, CategoryCredibleBand>>;
  fallbackBefore?: DeckHealthBreakdown;
  fallbackAfter?: DeckHealthBreakdown;
  liveObjective?: DeckHealthBreakdown;
  liveModifiedCount?: number;
  liveBottom15?: readonly DeckHealthBottomRow[];
  liveNonHumans?: readonly DeckHealthNonHumanRow[];
  liveRepeatedStems?: readonly RepeatedStemEntry[];
  liveDistributions?: LiveDimensionDistributions;
  onInspectCard: (cardId: string) => void;
  onSearchStem: (stem: string) => void;
  onFilterDimension: (dim: RoleDimensionKey, category: string) => void;
}

function normalizeDimensionMap(
  dim: RoleDimensionKey,
  source: Readonly<Record<string, number>> | undefined,
): Record<string, number> {
  if (!source) return {};
  if (dim !== 'ontology') return { ...source };
  const out: Record<string, number> = {};
  for (const [k, val] of Object.entries(source)) {
    const norm = normalizeOntologySlug(k) ?? k;
    out[norm] = (out[norm] ?? 0) + val;
  }
  return out;
}

function balanceStatus(beforeKl: number, afterKl: number): { label: string; good: boolean } {
  if (afterKl <= 0.04) return { label: 'Well balanced', good: true };
  if (beforeKl > 0.001) {
    const pct = Math.round(((beforeKl - afterKl) / beforeKl) * 100);
    if (pct >= 10) return { label: `${pct}% closer to target`, good: true };
    if (pct <= -5) return { label: `${Math.abs(pct)}% more skewed`, good: false };
  }
  return { label: 'Near target', good: true };
}

export function DeckHealthView(props: DeckHealthViewProps) {
  const before = createMemo(() => props.audit?.canonicalObjectiveBefore ?? props.fallbackBefore);
  const after = createMemo(
    () => props.liveObjective ?? props.audit?.workingBaselineObjective ?? props.fallbackAfter,
  );
  const liftPts = createMemo(() => {
    const b = before();
    const a = after();
    if (props.liveObjective && b && a) return a.totalObjective100 - b.totalObjective100;
    if (props.audit?.objectiveLiftPts !== undefined) return props.audit.objectiveLiftPts;
    return b && a ? a.totalObjective100 - b.totalObjective100 : 0;
  });

  const modifiedCount = createMemo(
    () => props.liveModifiedCount ?? props.audit?.modifiedCards?.length ?? 0,
  );
  const stemsBefore = createMemo(() => before()?.duplicateStems?.length ?? 0);
  const stemsAfter = createMemo(() => props.liveRepeatedStems ?? after()?.duplicateStems ?? []);
  const bottom15 = createMemo(() => props.liveBottom15 ?? props.audit?.bottom15Overall ?? []);
  const nonHumans = createMemo(
    () => props.liveNonHumans ?? props.audit?.sentientMythicAndNonHumanRolesInBaseline ?? [],
  );

  const klImprovementPct = createMemo(() => {
    const b = before()?.klPenaltyTotal ?? 0;
    const a = after()?.klPenaltyTotal ?? 0;
    return b > 0 ? Math.round(((b - a) / b) * 100) : 0;
  });

  const dimensions = createMemo<readonly RoleDimensionKey[]>(() => {
    const dists = props.liveDistributions?.shares ?? after()?.empiricalDistributions ?? {};
    return ROLE_DIMENSIONS.filter((k) => {
      const d = dists[k];
      return d !== undefined && Object.keys(d).length > 0;
    }).toSorted((a, b) => DIMENSION_META[a].order - DIMENSION_META[b].order);
  });

  const hasPriorBands = createMemo(() => {
    const pb = props.priorBands;
    if (!pb) return false;
    return Object.values(pb).some((m) => Object.keys(m).length > 0);
  });

  return (
    <section class={styles.stack}>
      <Show when={before() && after()}>
        <section class={`plate ${styles.heroPlate}`} aria-label="Overall deck health summary">
          <div class={styles.kpiGrid}>
            <div class={styles.kpi}>
              <span class={styles.kpiLabel}>Overall Deck Score</span>
              <span class={`${styles.kpiVal} mono`}>
                {before()!.totalObjective100.toFixed(1)} → {after()!.totalObjective100.toFixed(1)}
                <span class={liftPts() >= 0 ? 'delta-pos' : 'delta-neg'}>
                  ({liftPts() >= 0 ? '+' : ''}
                  {liftPts().toFixed(1)})
                </span>
              </span>
              <span class={styles.kpiSub}>
                {modifiedCount() > 0
                  ? `After your ${modifiedCount()} edited cards vs. original 120`
                  : 'Card quality minus variety & repetition penalties'}
              </span>
            </div>

            <div class={styles.kpi}>
              <span class={styles.kpiLabel}>Average Card Quality</span>
              <span class={`${styles.kpiVal} mono`}>
                {before()!.meanContextualUtility100.toFixed(1)} →{' '}
                {after()!.meanContextualUtility100.toFixed(1)}
                <span class="delta-pos">
                  (+
                  {(after()!.meanContextualUtility100 - before()!.meanContextualUtility100).toFixed(
                    1,
                  )}
                  )
                </span>
              </span>
              <span class={styles.kpiSub}>Mean playtest + jury score out of 100</span>
            </div>

            <div class={styles.kpi}>
              <span class={styles.kpiLabel}>Variety Imbalance</span>
              <span class={`${styles.kpiVal} mono`}>
                {before()!.klPenaltyTotal.toFixed(1)} → {after()!.klPenaltyTotal.toFixed(1)}
                <Show when={klImprovementPct() > 0}>
                  <span class="delta-pos">({klImprovementPct()}% better)</span>
                </Show>
              </span>
              <span class={styles.kpiSub}>
                Lower means a better-rounded mix of tones &amp; roles
              </span>
            </div>

            <div class={styles.kpi}>
              <span class={styles.kpiLabel}>Repeated Words</span>
              <span class={`${styles.kpiVal} mono`}>
                {stemsBefore()} → {stemsAfter().length} words
                <Show when={stemsBefore() > stemsAfter().length}>
                  <span class="delta-pos">(-{stemsBefore() - stemsAfter().length})</span>
                </Show>
              </span>
              <span class={styles.kpiSub}>Distinct nouns/roots echoed across 2+ cards</span>
            </div>
          </div>

          <Show when={stemsAfter().length > 0}>
            <div class={styles.stemStrip}>
              <span class={styles.stemLabel}>Still repeated across cards (click to find):</span>
              <For each={stemsAfter()} keyed={(item) => item.stem}>
                {(item) => (
                  <button
                    type="button"
                    class={styles.stemChip}
                    onClick={() => props.onSearchStem(item().stem)}
                    title={`Search all cards containing "${item().stem}"`}
                  >
                    <span>{item().stem}</span>
                    <span class={styles.stemCount}>{item().count}×</span>
                  </button>
                )}
              </For>
            </div>
          </Show>
        </section>
      </Show>

      <Show when={dimensions().length > 0}>
        <section class={`plate ${styles.sectionPlate}`}>
          <div class={styles.secHead}>
            <div class={styles.secHeadText}>
              <h2 class={styles.secTitle}>#01 · Deck Variety Mix Across 5 Dimensions</h2>
              <p class={styles.secSub}>
                How your 120 roles are distributed compared with the target deck balance · sorted by
                target share · click any category to view those roles
              </p>
            </div>
            <div class={styles.mixLegend}>
              <span class={styles.legendSwatch}>
                <i class={styles.swatchBar} /> Current deck share
              </span>
              <span class={styles.legendSwatch}>
                <i class={styles.swatchTick} /> Target share
              </span>
              <Show when={hasPriorBands()}>
                <span class={styles.legendSwatch}>
                  <i class={styles.swatchBand} /> 95% target band
                </span>
              </Show>
            </div>
          </div>

          <div class={styles.mixGrid}>
            <For each={dimensions()}>
              {(dim) => {
                const meta = DIMENSION_META[dim];
                const dist = () =>
                  normalizeDimensionMap(
                    dim,
                    props.liveDistributions?.shares[dim] ?? after()?.empiricalDistributions?.[dim],
                  );
                const liveCounts = () =>
                  props.liveDistributions
                    ? normalizeDimensionMap(dim, props.liveDistributions.counts[dim])
                    : undefined;
                const prior = () => normalizeDimensionMap(dim, props.priors?.[dim]);
                const bands = () => normalizeCredibleBandMap(dim, props.priorBands?.[dim]);
                const status = () =>
                  balanceStatus(before()?.klByAxis[dim] ?? 0, after()?.klByAxis[dim] ?? 0);
                const rows = () => {
                  const current = dist();
                  const targets = prior();
                  const bMap = bands();
                  const keys = new Set([
                    ...Object.keys(current),
                    ...Object.keys(targets),
                    ...Object.keys(bMap),
                  ]);
                  return [...keys]
                    .map((cat) => [cat, current[cat] ?? 0] as const)
                    .toSorted(
                      (a, b) =>
                        (bMap[b[0]]?.target ?? targets[b[0]] ?? 0) -
                          (bMap[a[0]]?.target ?? targets[a[0]] ?? 0) ||
                        b[1] - a[1] ||
                        humanCategory(a[0]).localeCompare(humanCategory(b[0])),
                    )
                    .slice(0, meta.maxShown);
                };
                const maxShare = () => {
                  let m = 0.25;
                  const bMap = bands();
                  for (const [cat, share] of rows()) {
                    m = Math.max(m, share, prior()[cat] ?? 0, bMap[cat]?.high95 ?? 0);
                  }
                  return Math.min(1, m * 1.12);
                };

                const isWide = dim === 'humanDomain';
                return (
                  <div class={cx(styles.mixCard, isWide && styles.mixCardWide)}>
                    <div class={styles.mixHead}>
                      <div>
                        <h3 class={styles.mixTitle}>{meta.title}</h3>
                        <p class={styles.mixDesc}>{meta.subtitle}</p>
                      </div>
                      <span
                        class={cx(
                          'mark-tag',
                          status().good ? 'mark-tag-select' : 'mark-tag-caution',
                        )}
                      >
                        {status().label}
                      </span>
                    </div>

                    <div class={cx(styles.barList, isWide && styles.barListWide)}>
                      <For each={rows()} keyed={(entry) => entry[0]}>
                        {(entry) => {
                          const cat = () => entry()[0];
                          const share = () => entry()[1];
                          const barMetrics = createMemo(() => {
                            const c = cat();
                            const sh = share();
                            const target = prior()[c];
                            const band = bands()[c];
                            const scale = maxShare();
                            const fillPct = Math.min(100, (sh / scale) * 100);
                            const targetVal = band?.target ?? target;
                            const targetPct =
                              targetVal !== undefined && targetVal > 0
                                ? Math.min(100, (targetVal / scale) * 100)
                                : null;
                            const bandLeftPct = band
                              ? Math.max(0, Math.min(100, (band.low95 / scale) * 100))
                              : null;
                            const bandWidthPct =
                              band && bandLeftPct !== null
                                ? Math.max(
                                    0,
                                    Math.min(
                                      100 - bandLeftPct,
                                      ((band.high95 - band.low95) / scale) * 100,
                                    ),
                                  )
                                : null;
                            const cardCount = liveCounts()?.[c] ?? Math.round(sh * 120);
                            const title =
                              cardCount === 0
                                ? `${humanCategory(c)}: 0 cards in current deck`
                                : band
                                  ? `${humanCategory(c)}: ${(sh * 100).toFixed(1)}% (${cardCount} cards) · Target ${(band.target * 100).toFixed(0)}% (95% band ${(band.low95 * 100).toFixed(0)}%–${(band.high95 * 100).toFixed(0)}%) — click to view roles`
                                  : target !== undefined
                                    ? `${humanCategory(c)}: ${(sh * 100).toFixed(1)}% (${cardCount} cards) vs ${(target * 100).toFixed(0)}% target — click to view roles`
                                    : `${humanCategory(c)}: ${(sh * 100).toFixed(1)}% (${cardCount} cards) — click to view roles`;
                            return {
                              c,
                              sh,
                              fillPct,
                              targetPct,
                              bandLeftPct,
                              bandWidthPct,
                              cardCount,
                              title,
                            };
                          });
                          return (
                            <button
                              type="button"
                              class={styles.barRow}
                              disabled={barMetrics().cardCount === 0}
                              onClick={() => props.onFilterDimension(dim, barMetrics().c)}
                              title={barMetrics().title}
                            >
                              <span class={styles.barName}>{humanCategory(barMetrics().c)}</span>
                              <div class={styles.barTrack}>
                                <span
                                  class={styles.barFill}
                                  style={{ width: `${barMetrics().fillPct}%` }}
                                />
                                <Show
                                  when={
                                    barMetrics().bandLeftPct !== null &&
                                    barMetrics().bandWidthPct !== null &&
                                    barMetrics().bandWidthPct! > 0
                                  }
                                >
                                  <span
                                    class={styles.barBand}
                                    style={{
                                      left: `${barMetrics().bandLeftPct!}%`,
                                      width: `${barMetrics().bandWidthPct!}%`,
                                    }}
                                  />
                                </Show>
                                <Show when={barMetrics().targetPct !== null}>
                                  <span
                                    class={styles.barTarget}
                                    style={{ left: `${barMetrics().targetPct!}%` }}
                                  />
                                </Show>
                              </div>
                              <span class={`mono ${styles.barMeta}`}>
                                <strong>{Math.round(barMetrics().sh * 100)}%</strong> ·{' '}
                                {barMetrics().cardCount}c
                              </span>
                            </button>
                          );
                        }}
                      </For>
                    </div>
                  </div>
                );
              }}
            </For>
          </div>
        </section>
      </Show>

      <Show when={bottom15().length > 0}>
        <section class={`plate ${styles.sectionPlate}`}>
          <div class={styles.secHead}>
            <div class={styles.secHeadText}>
              <h2 class={styles.secTitle}>#02 · Weakest 15 Cards to Upgrade Next</h2>
              <p class={styles.secSub}>
                Ranked from lowest to highest in your current working deck · click any row to open
                and swap the card
              </p>
            </div>
          </div>

          <div class={styles.tblScroll}>
            <table class="ledger">
              <thead>
                <tr>
                  <th class="num">#</th>
                  <th>Current Role</th>
                  <th>Powers</th>
                  <th class="num">Score</th>
                  <th>Top Replacement Idea</th>
                </tr>
              </thead>
              <tbody>
                <For each={bottom15()} keyed={(row) => row.cardId}>
                  {(row) => {
                    const topIdea = () => row().topIdeas?.[0];
                    const extraIdeas = () => Math.max(0, (row().topIdeas?.length ?? 0) - 1);
                    return (
                      <tr class={styles.rowLink} onClick={() => props.onInspectCard(row().cardId)}>
                        <td class="num mono">{row().weakestRank}</td>
                        <td>
                          <div class={styles.roleCell}>
                            <span class={styles.roleName}>{row().flatName}</span>
                            <span class={`mono ${styles.cardId}`}>{row().cardId}</span>
                          </div>
                        </td>
                        <td>
                          <span class={styles.powsInline}>
                            <For each={row().powers}>
                              {(p) => (
                                <span class={styles.powCell}>
                                  <i
                                    class="power-swatch"
                                    style={{ background: POWER_HUES[p] ?? '#ccc' }}
                                  />
                                  <span class="mono">{p}</span>
                                </span>
                              )}
                            </For>
                          </span>
                        </td>
                        <td class="num mono">
                          <strong>{row().setFit100.toFixed(1)}</strong>
                        </td>
                        <td>
                          <Show
                            when={topIdea()}
                            fallback={<span class={styles.ideaMore}>Open card to brainstorm</span>}
                          >
                            {(idea) => (
                              <div class={styles.ideaCell}>
                                <span class={styles.ideaName}>{idea().flatName}</span>
                                <span class={`mono ${styles.ideaScore}`}>
                                  {idea().score.toFixed(1)}
                                </span>
                                <Show when={extraIdeas() > 0}>
                                  <span class={styles.ideaMore}>+{extraIdeas()} more</span>
                                </Show>
                              </div>
                            )}
                          </Show>
                        </td>
                      </tr>
                    );
                  }}
                </For>
              </tbody>
            </table>
          </div>
        </section>
      </Show>

      <Show when={nonHumans().length > 0}>
        <section class={`plate ${styles.sectionPlate}`}>
          <div class={styles.secHead}>
            <div class={styles.secHeadText}>
              <h2 class={styles.secTitle}>#03 · Oddities ({nonHumans().length} of 120)</h2>
              <p class={styles.secSub}>
                Flavor budget of non-human characters, creatures, and oddities · click any row to
                edit
              </p>
            </div>
          </div>

          <div class={styles.tblScroll}>
            <table class="ledger">
              <thead>
                <tr>
                  <th>Role</th>
                  <th>Powers</th>
                  <th
                    class="num"
                    title="How easy it feels to embody and play this role (out of 10)"
                  >
                    Playability
                  </th>
                  <th class="num">Score</th>
                  <th class="num">Rank</th>
                </tr>
              </thead>
              <tbody>
                <For each={nonHumans()} keyed={(nh) => nh.cardId}>
                  {(nh) => (
                    <tr class={styles.rowLink} onClick={() => props.onInspectCard(nh().cardId)}>
                      <td>
                        <div class={styles.roleCell}>
                          <span class={styles.roleName}>{nh().flatName}</span>
                          <span class={`mono ${styles.cardId}`}>{nh().cardId}</span>
                        </div>
                      </td>
                      <td>
                        <span class={styles.powsInline}>
                          <For each={nh().powers}>
                            {(p) => (
                              <span class={styles.powCell}>
                                <i
                                  class="power-swatch"
                                  style={{ background: POWER_HUES[p] ?? '#ccc' }}
                                />
                                <span class="mono">{p}</span>
                              </span>
                            )}
                          </For>
                        </span>
                      </td>
                      <td class="num mono">{nh().agency10.toFixed(1)}/10</td>
                      <td class="num mono">
                        <strong>{nh().workingSetFit100.toFixed(1)}</strong>
                      </td>
                      <td class="num mono">#{121 - nh().workingWeakestRank}</td>
                    </tr>
                  )}
                </For>
              </tbody>
            </table>
          </div>
        </section>
      </Show>
    </section>
  );
}
