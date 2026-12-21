import { createMemo, For, Show } from 'solid-js';
import { cx } from '~/lib/client/cx';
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
  fallbackBefore?: DeckHealthBreakdown;
  fallbackAfter?: DeckHealthBreakdown;
  onInspectCard: (cardId: string) => void;
  onSearchStem: (stem: string) => void;
}

const CHARACTER_TYPE_LABEL: Record<
  string,
  { label: string; tone: 'select' | 'caution' | 'plain' }
> = {
  sentient_mythic_or_anthropomorphic_agent: { label: 'Mythic Character', tone: 'select' },
  low_agency_creature: { label: 'Animal', tone: 'caution' },
  inanimate_object_or_abstract: { label: 'Object', tone: 'caution' },
  human_vocational_aspirational: { label: 'Jobs & Ambitions', tone: 'plain' },
  human_relational_persona: { label: 'Relationships', tone: 'plain' },
};

const DIMENSION_META: Record<
  string,
  { title: string; subtitle: string; order: number; maxShown: number }
> = {
  ontology: {
    title: 'Who You Play',
    subtitle: 'Balance of everyday people vs. mythic characters, animals, and objects',
    order: 1,
    maxShown: 5,
  },
  worldLayer: {
    title: 'World & Setting',
    subtitle: 'Mix of everyday human life, Labyrinth lore, and life-journey metaphors',
    order: 2,
    maxShown: 4,
  },
  register: {
    title: 'Comedy Tone',
    subtitle: 'Spread across dry wit, institutional satire, warmth, and absurdity',
    order: 3,
    maxShown: 6,
  },
  comedicDevice: {
    title: 'Joke Style',
    subtitle: 'Variety of punchline shapes so cards do not repeat the same formula',
    order: 4,
    maxShown: 7,
  },
  humanDomain: {
    title: 'Walk of Life',
    subtitle: 'All 12 domains represented across the 120 roles (arts, commerce, trades, etc.)',
    order: 5,
    maxShown: 12,
  },
};

const CATEGORY_LABELS: Record<string, string> = {
  // Who You Play
  human_vocational_aspirational: 'Jobs & ambitions',
  human_relational_persona: 'Relationships & social',
  sentient_mythic_or_anthropomorphic_agent: 'Mythic / sentient',
  low_agency_creature: 'Animals & creatures',
  inanimate_object_or_abstract: 'Inanimate objects',
  nonhuman_creature_entity: 'Non-human creatures',
  // World & Setting
  universal_human_mosaic: 'Everyday human world',
  diegetic_labyrinth_lore: 'Labyrinth lore',
  life_navigation_metaphor: 'Life-as-journey metaphor',
  // Comedy Tone
  highbrow_intellectual_wit: 'Clever / bookish wit',
  wry_institutional_civic_satire: 'Institutional satire',
  transgressive_adult_boundary: 'Cheeky / edgy',
  deadpan_meta_restraint: 'Deadpan / meta',
  aspirational_human_warmth: 'Warm / aspirational',
  absurdist_mythic_play: 'Absurd / mythic',
  // Joke Style
  lexical_blend_idiom_twist: 'Wordplay / idiom twist',
  deflating_qualifier: 'Deflating punchline',
  high_low_vocational_collision: 'High / low contrast',
  diegetic_institution_satire: 'Labyrinth bureaucracy',
  self_detonating_oxymoron: 'Self-undercutting twist',
  deadpan_relational_restraint: 'Dry understatement',
  named_character_pathos: 'Named character story',
  // Walk of Life
  arts_media_performance: 'Arts & media',
  commerce_hustle: 'Commerce & hustle',
  faith_seekers: 'Faith & seekers',
  skilled_trades_labor: 'Trades & craft',
  academia_letters: 'Academia & letters',
  civic_politics_law: 'Civic & law',
  science_medicine_tech: 'Science & tech',
  kinship_everyday: 'Family & everyday',
  athletics_exploration: 'Sports & exploration',
  romance_subculture: 'Romance & subculture',
  espionage_margins: 'Espionage & margins',
  surreal_mythic_exception: 'Mythic exceptions',
};

function humanCategory(slug: string): string {
  return CATEGORY_LABELS[slug] ?? slug.replaceAll('_', ' ');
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
  const after = createMemo(() => props.audit?.workingBaselineObjective ?? props.fallbackAfter);
  const liftPts = createMemo(() => {
    if (props.audit?.objectiveLiftPts !== undefined) return props.audit.objectiveLiftPts;
    const b = before();
    const a = after();
    return b && a ? a.totalObjective100 - b.totalObjective100 : 0;
  });

  const modifiedCount = createMemo(() => props.audit?.modifiedCards?.length ?? 0);
  const stemsBefore = createMemo(() => before()?.duplicateStems?.length ?? 0);
  const stemsAfter = createMemo(() => after()?.duplicateStems ?? []);
  const bottom15 = createMemo(() => props.audit?.bottom15Overall ?? []);
  const nonHumans = createMemo(() => props.audit?.sentientMythicAndNonHumanRolesInBaseline ?? []);

  const klImprovementPct = createMemo(() => {
    const b = before()?.klPenaltyTotal ?? 0;
    const a = after()?.klPenaltyTotal ?? 0;
    return b > 0 ? Math.round(((b - a) / b) * 100) : 0;
  });

  const dimensions = createMemo(() => {
    const dists = after()?.empiricalDistributions ?? {};
    return Object.keys(dists)
      .filter((k) => Boolean(DIMENSION_META[k]))
      .toSorted((a, b) => (DIMENSION_META[a]?.order ?? 99) - (DIMENSION_META[b]?.order ?? 99));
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
              <For each={stemsAfter()}>
                {(item) => (
                  <button
                    type="button"
                    class={styles.stemChip}
                    onClick={() => props.onSearchStem(item.stem)}
                    title={`Search all cards containing "${item.stem}"`}
                  >
                    <span>{item.stem}</span>
                    <span class={styles.stemCount}>{item.count}×</span>
                  </button>
                )}
              </For>
            </div>
          </Show>
        </section>
      </Show>

      <Show when={bottom15().length > 0}>
        <section class={`plate ${styles.sectionPlate}`}>
          <div class={styles.secHead}>
            <div class={styles.secHeadText}>
              <h2 class={styles.secTitle}>#01 · Weakest 15 Cards to Upgrade Next</h2>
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
                <For each={bottom15()}>
                  {(row) => {
                    const charBadge = row.ontology ? CHARACTER_TYPE_LABEL[row.ontology] : undefined;
                    const topIdea = row.topIdeas?.[0];
                    const extraIdeas = Math.max(0, (row.topIdeas?.length ?? 0) - 1);
                    return (
                      <tr class={styles.rowLink} onClick={() => props.onInspectCard(row.cardId)}>
                        <td class="num mono">{row.weakestRank}</td>
                        <td>
                          <div class={styles.roleCell}>
                            <span class={styles.roleName}>{row.flatName}</span>
                            <span class={`mono ${styles.cardId}`}>{row.cardId}</span>
                            <Show when={charBadge && charBadge.tone !== 'plain'}>
                              <span
                                class={cx(
                                  'mark-tag',
                                  charBadge!.tone === 'select' && 'mark-tag-select',
                                  charBadge!.tone === 'caution' && 'mark-tag-caution',
                                )}
                              >
                                {charBadge!.label}
                              </span>
                            </Show>
                          </div>
                        </td>
                        <td>
                          <span class={styles.powsInline}>
                            <For each={row.powers}>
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
                          <strong>{row.setFit100.toFixed(1)}</strong>
                        </td>
                        <td>
                          <Show
                            when={topIdea}
                            fallback={<span class={styles.ideaMore}>Open card to brainstorm</span>}
                          >
                            {(idea) => (
                              <div class={styles.ideaCell}>
                                <span class={styles.ideaName}>{idea().flatName}</span>
                                <span class={`mono ${styles.ideaScore}`}>
                                  {idea().score.toFixed(1)}
                                </span>
                                <Show when={extraIdeas > 0}>
                                  <span class={styles.ideaMore}>+{extraIdeas} more</span>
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

      <Show when={dimensions().length > 0}>
        <section class={`plate ${styles.sectionPlate}`}>
          <div class={styles.secHead}>
            <div class={styles.secHeadText}>
              <h2 class={styles.secTitle}>#02 · Deck Variety Mix Across 5 Dimensions</h2>
              <p class={styles.secSub}>
                How your 120 roles are distributed compared with the target deck balance
              </p>
            </div>
            <div class={styles.mixLegend}>
              <span class={styles.legendSwatch}>
                <i class={styles.swatchBar} /> Current deck share
              </span>
              <span class={styles.legendSwatch}>
                <i class={styles.swatchTick} /> Target share
              </span>
            </div>
          </div>

          <div class={styles.mixGrid}>
            <For each={dimensions()}>
              {(dim) => {
                const meta = DIMENSION_META[dim]!;
                const dist = () => after()?.empiricalDistributions?.[dim] ?? {};
                const prior = () => props.priors?.[dim] ?? {};
                const status = () =>
                  balanceStatus(before()?.klByAxis[dim] ?? 0, after()?.klByAxis[dim] ?? 0);
                const rows = () =>
                  Object.entries(dist())
                    .toSorted((a, b) => b[1] - a[1])
                    .slice(0, meta.maxShown);
                const maxShare = () => {
                  let m = 0.25;
                  for (const [cat, share] of rows()) {
                    m = Math.max(m, share, prior()[cat] ?? 0);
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
                      <For each={rows()}>
                        {([cat, share]) => {
                          const target = prior()[cat];
                          const scale = maxShare();
                          const fillPct = Math.min(100, (share / scale) * 100);
                          const targetPct =
                            target !== undefined && target > 0
                              ? Math.min(100, (target / scale) * 100)
                              : null;
                          const approxCards = Math.round(share * 120);
                          return (
                            <div
                              class={styles.barRow}
                              title={
                                target !== undefined
                                  ? `${humanCategory(cat)}: ${(share * 100).toFixed(1)}% (~${approxCards} cards) vs ${(target * 100).toFixed(0)}% target`
                                  : `${humanCategory(cat)}: ${(share * 100).toFixed(1)}% (~${approxCards} cards)`
                              }
                            >
                              <span class={styles.barName}>{humanCategory(cat)}</span>
                              <div class={styles.barTrack}>
                                <span class={styles.barFill} style={{ width: `${fillPct}%` }} />
                                <Show when={targetPct !== null}>
                                  <span
                                    class={styles.barTarget}
                                    style={{ left: `${targetPct!}%` }}
                                  />
                                </Show>
                              </div>
                              <span class={`mono ${styles.barMeta}`}>
                                <strong>{Math.round(share * 100)}%</strong> · {approxCards}c
                              </span>
                            </div>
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

      <Show when={nonHumans().length > 0}>
        <section class={`plate ${styles.sectionPlate}`}>
          <div class={styles.secHead}>
            <div class={styles.secHeadText}>
              <h2 class={styles.secTitle}>
                #03 · Non-Human &amp; Mythic Characters ({nonHumans().length} of 120)
              </h2>
              <p class={styles.secSub}>
                High-agency mythic characters (like Minotaur Jackson) score near the top; low-agency
                objects drag the deck down · click any row to edit
              </p>
            </div>
          </div>

          <div class={styles.tblScroll}>
            <table class="ledger">
              <thead>
                <tr>
                  <th>Role</th>
                  <th>Type</th>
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
                <For each={nonHumans()}>
                  {(nh) => {
                    const badge = CHARACTER_TYPE_LABEL[nh.ontology];
                    return (
                      <tr class={styles.rowLink} onClick={() => props.onInspectCard(nh.cardId)}>
                        <td>
                          <div class={styles.roleCell}>
                            <span class={styles.roleName}>{nh.flatName}</span>
                            <span class={`mono ${styles.cardId}`}>{nh.cardId}</span>
                          </div>
                        </td>
                        <td>
                          <span
                            class={cx(
                              'mark-tag',
                              badge?.tone === 'select' && 'mark-tag-select',
                              badge?.tone === 'caution' && 'mark-tag-caution',
                            )}
                          >
                            {badge?.label ?? humanCategory(nh.ontology)}
                          </span>
                        </td>
                        <td>
                          <span class={styles.powsInline}>
                            <For each={nh.powers}>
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
                        <td class="num mono">{nh.agency10.toFixed(1)}/10</td>
                        <td class="num mono">
                          <strong>{nh.workingSetFit100.toFixed(1)}</strong>
                        </td>
                        <td class="num mono">#{121 - nh.workingWeakestRank}</td>
                      </tr>
                    );
                  }}
                </For>
              </tbody>
            </table>
          </div>
        </section>
      </Show>
    </section>
  );
}
