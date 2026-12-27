import { useNavigate } from '@solidjs/router';
import { Keyboard } from '@lucide/solid';
import { PowerPill } from '@lablife/ui';
import { createDeferred, createMemo, For, Show } from 'solid-js';
import { cx } from '~/lib/client/cx';
import { getHumanRoleRaterQuery } from '~/lib/client/queries';
import {
  computeHumanPpiCalibrationSummary,
  humanRaterCategory,
  humanSyntacticFrame,
  type CategoryPpiShift,
  type ConsensusMatrixItem,
  type RaterProfileSummary,
  type RoleDisagreementItem,
} from '~/lib/domain/humanRoleRater';
import { humanCategory } from '~/lib/domain/roleHealth';
import { paths } from '~/router';
import {
  Badge,
  DataTable,
  EmptyState,
  LinkButton,
  MetricGrid,
  MetricTile,
  PageHeader,
  PageShell,
  Plate,
  PlateBody,
  PlateHeader,
  TableScroll,
} from '~/ui';
import styles from './RoleRatePage.module.css';

function formatShortTime(iso: string): string {
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return '—';
  const now = Date.now();
  const diffMin = Math.round((now - d.getTime()) / 60_000);
  if (diffMin < 1) return 'Just now';
  if (diffMin < 60) return `${diffMin}m ago`;
  const diffHr = Math.round(diffMin / 60);
  if (diffHr < 24) return `${diffHr}h ago`;
  return d.toLocaleDateString(undefined, { month: 'short', day: 'numeric' });
}

function formatSigned(val: number, digits = 2): string {
  return `${val >= 0 ? '+' : ''}${val.toFixed(digits)}`;
}

function PpiTable(props: {
  readonly title: string;
  readonly rows: readonly CategoryPpiShift[];
  readonly labelFn: (cat: string) => string;
}) {
  return (
    <Plate class={styles.insightCard}>
      <div class={styles.insightCardHead}>
        <h3>{props.title}</h3>
      </div>
      <Show
        when={props.rows.length > 0}
        fallback={
          <p class={`prose-muted ${styles.emptyNote}`}>No human ratings in this breakdown yet.</p>
        }
      >
        <TableScroll>
          <DataTable>
            <thead>
              <tr>
                <th>Category</th>
                <th class="num">n</th>
                <th class="num">Human</th>
                <th class="num">Model</th>
                <th class="num">Shift (Δ ± 95% CI)</th>
              </tr>
            </thead>
            <tbody>
              <For each={props.rows} keyed={(row) => row.category}>
                {(row) => {
                  const deltaTone = () =>
                    row().ppiResidualHumanMinusModel >= 0.2
                      ? styles.deltaPos
                      : row().ppiResidualHumanMinusModel <= -0.2
                        ? styles.deltaNeg
                        : styles.deltaNeutral;
                  return (
                    <tr>
                      <td>{props.labelFn(row().category)}</td>
                      <td class="num mono">{row().humanSampleCount}</td>
                      <td class="num mono">{row().meanNormalizedHuman1To5.toFixed(2)}</td>
                      <td class="num mono">{row().meanModelImplied1To5.toFixed(2)}</td>
                      <td class={cx('num mono', deltaTone())}>
                        {formatSigned(row().ppiResidualHumanMinusModel)} ±{' '}
                        {row().halfWidth95.toFixed(2)}
                      </td>
                    </tr>
                  );
                }}
              </For>
            </tbody>
          </DataTable>
        </TableScroll>
      </Show>
    </Plate>
  );
}

function DisagreementList(props: {
  readonly title: string;
  readonly items: readonly RoleDisagreementItem[];
  readonly emptyText: string;
  readonly tone: 'pos' | 'neg';
}) {
  return (
    <Plate class={styles.insightCard}>
      <div class={styles.insightCardHead}>
        <h3>{props.title}</h3>
      </div>
      <Show
        when={props.items.length > 0}
        fallback={<p class={`prose-muted ${styles.emptyNote}`}>{props.emptyText}</p>}
      >
        <ul class={styles.disagreeList}>
          <For each={props.items} keyed={(item) => item.roleKey}>
            {(item) => (
              <li class={styles.disagreeItem}>
                <div class={styles.disagreeMain}>
                  <span class={styles.disagreeName}>{item().flatName}</span>
                  <div class={styles.disagreeMeta}>
                    <span class="mono">{item().cardId}</span>
                    <PowerPill power={item().powers[0]} size="sm" />
                    <PowerPill power={item().powers[1]} size="sm" />
                  </div>
                </div>
                <div class={styles.disagreeScores}>
                  <span
                    class={cx('mono', props.tone === 'pos' ? styles.deltaPos : styles.deltaNeg)}
                  >
                    Human {item().humanMean1To5.toFixed(2)}/5
                  </span>
                  <span class={`mono ${styles.modelMuted}`}>
                    Model {item().modelComposite100.toFixed(1)} · n={item().raterCount}
                  </span>
                </div>
              </li>
            )}
          </For>
        </ul>
      </Show>
    </Plate>
  );
}

function formatRaterScoresLine(
  item: ConsensusMatrixItem,
  raters: readonly RaterProfileSummary[],
): string {
  const ordered = raters
    .filter((r) => item.raterScores[r.raterSlug] !== undefined)
    .map((r) => `${r.raterName} ${item.raterScores[r.raterSlug]}★`);
  if (ordered.length > 0) return ordered.join(' · ');
  return Object.entries(item.raterScores)
    .map(([slug, score]) => `${slug} ${score}★`)
    .join(' · ');
}

function ConsensusCard(props: {
  readonly title: string;
  readonly items: readonly ConsensusMatrixItem[];
  readonly raters: readonly RaterProfileSummary[];
  readonly emptyText: string;
  readonly tone: 'pos' | 'neg' | 'neutral';
  readonly twoColGrid?: boolean;
}) {
  const toneClass = () =>
    props.tone === 'pos'
      ? styles.deltaPos
      : props.tone === 'neg'
        ? styles.deltaNeg
        : styles.deltaNeutral;
  return (
    <Plate class={styles.insightCard}>
      <div class={styles.insightCardHeadRow}>
        <h3>{props.title}</h3>
        <Show when={props.items.length > 0}>
          <Badge>{props.items.length}</Badge>
        </Show>
      </div>
      <Show
        when={props.items.length > 0}
        fallback={<p class={`prose-muted ${styles.emptyNote}`}>{props.emptyText}</p>}
      >
        <ul class={cx(styles.disagreeList, props.twoColGrid && styles.consensusTwoColList)}>
          <For each={props.items} keyed={(item) => item.roleKey}>
            {(item) => (
              <li class={styles.disagreeItem}>
                <div class={styles.disagreeMain}>
                  <span class={styles.disagreeName}>{item().flatName}</span>
                  <div class={styles.disagreeMeta}>
                    <span class="mono">{item().cardId}</span>
                    <PowerPill power={item().powers[0]} size="sm" />
                    <PowerPill power={item().powers[1]} size="sm" />
                  </div>
                </div>
                <div class={styles.disagreeScores}>
                  <span class={cx('mono', toneClass())}>
                    {formatRaterScoresLine(item(), props.raters)}
                  </span>
                  <span class={`mono ${styles.modelMuted}`}>
                    Avg {item().humanMean1To5.toFixed(1)}★ · Model{' '}
                    {item().modelComposite100.toFixed(1)}
                  </span>
                </div>
              </li>
            )}
          </For>
        </ul>
      </Show>
    </Plate>
  );
}

export default function RoleInsightsPage() {
  const data = createDeferred(() => getHumanRoleRaterQuery());
  const navigate = useNavigate();

  const pool = createMemo(() => data().pool);
  const poolRoles = createMemo(() => pool()?.roles ?? []);
  const summary = createMemo(() =>
    computeHumanPpiCalibrationSummary({
      pool: poolRoles(),
      store: data().store,
    }),
  );

  const raterNameBySlug = createMemo(() => {
    const map = new Map<string, string>();
    for (const r of summary().raters) map.set(r.raterSlug, r.raterName);
    return map;
  });

  const useFullOverlapReliability = createMemo(() => summary().mutualOverlapCount >= 16);

  const reliabilityLabel = createMemo(() =>
    useFullOverlapReliability() ? 'Inter-rater reliability' : 'Inter-rater anchors',
  );

  const reliabilityValue = createMemo(() => {
    const s = summary();
    if (useFullOverlapReliability()) {
      if (s.mutualOverlapInterRaterCorrelation !== null) {
        return `r = ${formatSigned(s.mutualOverlapInterRaterCorrelation, 3)}`;
      }
      if (s.mutualOverlapWithinAiPairwisePct !== null) {
        return `${s.mutualOverlapWithinAiPairwisePct.toFixed(1)}%`;
      }
      return '—';
    }
    return s.sharedAnchorInterRaterCorrelation !== null
      ? `r = ${s.sharedAnchorInterRaterCorrelation.toFixed(2)}`
      : '—';
  });

  const reliabilityNote = createMemo(() => {
    const s = summary();
    if (useFullOverlapReliability()) {
      const aiPart =
        s.mutualOverlapWithinAiPairwisePct !== null
          ? ` · ${s.mutualOverlapWithinAiPairwisePct.toFixed(1)}% AI agree`
          : '';
      return `${s.mutualOverlapCount} shared cards${aiPart}`;
    }
    return 'needs ≥ 2 raters on shared anchors';
  });

  const craft = createMemo(() => {
    const c = summary().deconfoundedCraftVsFamiliarity;
    if (!c || c.canonicalCount === 0 || c.syntheticCount === 0) return null;
    if (c.authorCanonicalMean1To5 === null && c.coldReaderCanonicalMean1To5 === null) return null;
    return c;
  });

  const hasConsensusMatrix = createMemo(() => {
    const s = summary();
    return (
      s.mutualOverlapCount >= 1 &&
      (s.consensusClassics.length > 0 ||
        s.consensusAiBreakthroughs.length > 0 ||
        s.unanimousAiSlop.length > 0 ||
        s.coldReaderBlindSpots.length > 0 ||
        s.coldReaderSleepers.length > 0)
    );
  });

  return (
    <PageShell>
      <PageHeader
        title="Rater Insights"
        actions={
          <LinkButton href={paths.roles.rater()} variant="primary">
            <Keyboard size={13} strokeWidth={1.8} />
            <span>Open Role Rater</span>
          </LinkButton>
        }
      />

      <Show
        when={pool()}
        fallback={
          <EmptyState
            title="Calibration pool not found"
            description={
              <>
                Expected <code>audience/human-role-calibration-pool.json</code> in{' '}
                <code>lllab-data/</code>.
              </>
            }
          />
        }
      >
        <div class={styles.insightsWrap} id="human-role-insights">
          <MetricGrid columns={4}>
            <MetricTile
              label="Human ratings"
              value={summary().totalRatingsCount}
              note={`across ${summary().distinctRolesRatedCount}/${poolRoles().length} roles`}
            />
            <MetricTile
              label="People asked"
              value={summary().distinctRatersCount}
              note="tracked in roster"
            />
            <MetricTile
              label="Human–Model agreement"
              value={
                summary().overallHumanModelPairwiseConcordancePct !== null
                  ? `${summary().overallHumanModelPairwiseConcordancePct!.toFixed(1)}%`
                  : '—'
              }
              note="pairwise rank concordance"
            />
            <MetricTile
              label={reliabilityLabel()}
              value={reliabilityValue()}
              note={reliabilityNote()}
            />
          </MetricGrid>

          <Plate class={styles.insightCard}>
            <div class={styles.insightCardHead}>
              <h3>Rater Roster</h3>
            </div>
            <Show
              when={summary().raters.length > 0}
              fallback={
                <p class={`prose-muted ${styles.emptyNote}`}>
                  Nobody has completed a rating yet. Open Role Rater and rate the first card to
                  start the roster.
                </p>
              }
            >
              <TableScroll>
                <DataTable interactive>
                  <thead>
                    <tr>
                      <th>Name</th>
                      <th class="num">Rated</th>
                      <th class="num">Avg (1–5)</th>
                      <th class="num">Scale Offset</th>
                      <th class="num">Model Agree</th>
                      <th>Top Comedy Tone</th>
                      <th>Last Active</th>
                    </tr>
                  </thead>
                  <tbody>
                    <For each={summary().raters} keyed={(r) => r.raterSlug}>
                      {(r) => (
                        <tr
                          class={styles.rosterRow}
                          onClick={() => navigate(paths.roles.rater({ rater: r().raterName }))}
                        >
                          <td>
                            <strong>{r().raterName}</strong>
                          </td>
                          <td class="num mono">
                            {r().ratingsCount}/{poolRoles().length}
                          </td>
                          <td class="num mono">{r().meanRating1To5.toFixed(2)}</td>
                          <td class="num mono">{formatSigned(r().anchorOffsetVsGroup)}</td>
                          <td class="num mono">{r().modelPairwiseAgreementPct.toFixed(1)}%</td>
                          <td>{r().favoriteTone ? humanCategory(r().favoriteTone!) : '—'}</td>
                          <td class="mono">{formatShortTime(r().lastRatedAt)}</td>
                        </tr>
                      )}
                    </For>
                  </tbody>
                </DataTable>
              </TableScroll>
            </Show>
          </Plate>

          <Show when={craft()}>
            {(c) => {
              const authorLabel = () =>
                c().authorRaterSlug
                  ? (raterNameBySlug().get(c().authorRaterSlug!) ?? c().authorRaterSlug!)
                  : 'Author';
              const coldLabel = () =>
                c().coldReaderSlug
                  ? (raterNameBySlug().get(c().coldReaderSlug!) ?? c().coldReaderSlug!)
                  : 'Cold reader';
              const authorGap = () =>
                c().authorCanonicalMean1To5 !== null && c().authorSyntheticMean1To5 !== null
                  ? c().authorCanonicalMean1To5! - c().authorSyntheticMean1To5!
                  : null;
              return (
                <Plate>
                  <PlateHeader title="Craft vs. Familiarity (Original vs. AI)" />
                  <PlateBody>
                    <MetricGrid columns={4}>
                      <MetricTile
                        label={`${authorLabel()} (Original vs. AI)`}
                        value={
                          c().authorCanonicalMean1To5 !== null &&
                          c().authorSyntheticMean1To5 !== null
                            ? `${c().authorCanonicalMean1To5!.toFixed(2)} vs ${c().authorSyntheticMean1To5!.toFixed(2)}★`
                            : '—'
                        }
                        note={
                          authorGap() !== null
                            ? `total gap ${formatSigned(authorGap()!)}★ · ${c().canonicalCount} orig / ${c().syntheticCount} AI`
                            : `${c().canonicalCount} orig / ${c().syntheticCount} AI`
                        }
                      />
                      <MetricTile
                        label={`${coldLabel()} (Cold Reader)`}
                        value={
                          c().coldReaderCanonicalMean1To5 !== null &&
                          c().coldReaderSyntheticMean1To5 !== null
                            ? `${c().coldReaderCanonicalMean1To5!.toFixed(2)} vs ${c().coldReaderSyntheticMean1To5!.toFixed(2)}★`
                            : '—'
                        }
                        note={
                          c().coldReaderCraftGapStars !== null
                            ? `true craft gap ${formatSigned(c().coldReaderCraftGapStars!)}★`
                            : 'needs 2nd rater'
                        }
                      />
                      <MetricTile
                        label="Creator Familiarity"
                        value={
                          c().creatorFamiliarityGapStars !== null
                            ? `${formatSigned(c().creatorFamiliarityGapStars!)}★`
                            : '—'
                        }
                        note={
                          c().creatorFamiliarityGapStars !== null
                            ? `${authorLabel()} gap minus ${coldLabel()}`
                            : 'needs 2nd rater'
                        }
                      />
                      <MetricTile
                        label="LLM Self-Preference"
                        value={`${formatSigned(c().modelSelfPreferencePts, 1)} pts`}
                        note={`AI ${c().syntheticModelMean100.toFixed(1)} vs Orig ${c().canonicalModelMean100.toFixed(1)}`}
                      />
                    </MetricGrid>
                  </PlateBody>
                </Plate>
              );
            }}
          </Show>

          <Show when={hasConsensusMatrix()}>
            <>
              <div class={styles.twoCol}>
                <ConsensusCard
                  title="Consensus Classics"
                  items={summary().consensusClassics}
                  raters={summary().raters}
                  emptyText="No original roles averaged ≥ 4.0★ across both raters yet."
                  tone="pos"
                />
                <ConsensusCard
                  title="Consensus AI Breakthroughs"
                  items={summary().consensusAiBreakthroughs}
                  raters={summary().raters}
                  emptyText="No AI candidates rated ≥ 3★ by every rater (avg ≥ 3.5★) yet."
                  tone="pos"
                />
              </div>

              <div class={styles.twoCol}>
                <ConsensusCard
                  title="Cold-Reader Blind Spots"
                  items={summary().coldReaderBlindSpots}
                  raters={summary().raters}
                  emptyText="No author-liked originals rated ≤ 2★ by the cold reader yet."
                  tone="neutral"
                />
                <ConsensusCard
                  title="Cold-Reader Sleepers"
                  items={summary().coldReaderSleepers}
                  raters={summary().raters}
                  emptyText="No cold-reader favorites (≥ 4★) rated ≤ 2★ by the author yet."
                  tone="pos"
                />
              </div>

              <ConsensusCard
                title="Unanimous AI Slop (1★ / 1★)"
                items={summary().unanimousAiSlop}
                raters={summary().raters}
                emptyText="No unanimous 1★ AI rejections yet."
                tone="neg"
                twoColGrid={true}
              />
            </>
          </Show>

          <div class={styles.twoCol}>
            <PpiTable
              title="Comedy Tone Shifts"
              rows={summary().ppiByRegister}
              labelFn={humanRaterCategory}
            />
            <PpiTable
              title="Syntactic Shifts"
              rows={summary().ppiBySyntacticFrame}
              labelFn={humanSyntacticFrame}
            />
          </div>

          <div class={styles.twoCol}>
            <PpiTable
              title="Ontology Shifts"
              rows={summary().ppiByOntology}
              labelFn={humanRaterCategory}
            />
            <PpiTable
              title="World & Setting Shifts"
              rows={summary().ppiByWorldLayer}
              labelFn={humanRaterCategory}
            />
          </div>

          <div class={styles.twoCol}>
            <DisagreementList
              title="Human-Loved Sleepers"
              items={summary().humanLovedSleepers}
              emptyText="No sleepers detected yet."
              tone="pos"
            />
            <DisagreementList
              title="Model-Overrated Roles"
              items={summary().modelOverratedFalsePositives}
              emptyText="No overrated roles detected yet."
              tone="neg"
            />
          </div>
        </div>
      </Show>
    </PageShell>
  );
}
