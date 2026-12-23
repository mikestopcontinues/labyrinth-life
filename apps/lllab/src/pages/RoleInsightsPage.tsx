import { useNavigate } from '@solidjs/router';
import { Keyboard } from '@lucide/solid';
import { PowerPill } from '@labyrinth-life/ui';
import { createDeferred, createMemo, For, Show } from 'solid-js';
import { cx } from '~/lib/client/cx';
import { getHumanRoleRaterQuery } from '~/lib/client/queries';
import {
  computeHumanPpiCalibrationSummary,
  humanRaterCategory,
  humanSyntacticFrame,
  type CategoryPpiShift,
  type RoleDisagreementItem,
} from '~/lib/domain/humanRoleRater';
import { humanCategory } from '~/lib/domain/roleHealth';
import { paths } from '~/router';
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

function renderPpiTable(
  title: string,
  subtitle: string,
  rows: readonly CategoryPpiShift[],
  labelFn: (cat: string) => string,
) {
  return (
    <section class={`plate ${styles.insightCard}`}>
      <div class={styles.insightCardHead}>
        <h3>{title}</h3>
        <p class="prose-muted">{subtitle}</p>
      </div>
      <Show
        when={rows.length > 0}
        fallback={
          <p class={`prose-muted ${styles.emptyNote}`}>No human ratings in this breakdown yet.</p>
        }
      >
        <div class={styles.tableWrap}>
          <table class="ledger">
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
              <For each={rows}>
                {(row) => {
                  const deltaTone =
                    row.ppiResidualHumanMinusModel >= 0.2
                      ? styles.deltaPos
                      : row.ppiResidualHumanMinusModel <= -0.2
                        ? styles.deltaNeg
                        : styles.deltaNeutral;
                  return (
                    <tr>
                      <td>{labelFn(row.category)}</td>
                      <td class="num mono">{row.humanSampleCount}</td>
                      <td class="num mono">{row.meanNormalizedHuman1To5.toFixed(2)}</td>
                      <td class="num mono">{row.meanModelImplied1To5.toFixed(2)}</td>
                      <td class={cx('num mono', deltaTone)}>
                        {formatSigned(row.ppiResidualHumanMinusModel)} ±{' '}
                        {row.halfWidth95.toFixed(2)}
                      </td>
                    </tr>
                  );
                }}
              </For>
            </tbody>
          </table>
        </div>
      </Show>
    </section>
  );
}

function renderDisagreementList(
  title: string,
  subtitle: string,
  items: readonly RoleDisagreementItem[],
  emptyText: string,
  tone: 'pos' | 'neg',
) {
  return (
    <section class={`plate ${styles.insightCard}`}>
      <div class={styles.insightCardHead}>
        <h3>{title}</h3>
        <p class="prose-muted">{subtitle}</p>
      </div>
      <Show
        when={items.length > 0}
        fallback={<p class={`prose-muted ${styles.emptyNote}`}>{emptyText}</p>}
      >
        <ul class={styles.disagreeList}>
          <For each={items}>
            {(item) => (
              <li class={styles.disagreeItem}>
                <div class={styles.disagreeMain}>
                  <span class={styles.disagreeName}>{item.flatName}</span>
                  <div class={styles.disagreeMeta}>
                    <span class="mono">{item.cardId}</span>
                    <PowerPill power={item.powers[0]} size="sm" />
                    <PowerPill power={item.powers[1]} size="sm" />
                  </div>
                </div>
                <div class={styles.disagreeScores}>
                  <span class={cx('mono', tone === 'pos' ? styles.deltaPos : styles.deltaNeg)}>
                    Human {item.humanMean1To5.toFixed(2)}/5
                  </span>
                  <span class={`mono ${styles.modelMuted}`}>
                    Model {item.modelComposite100.toFixed(1)} · n={item.raterCount}
                  </span>
                </div>
              </li>
            )}
          </For>
        </ul>
      </Show>
    </section>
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

  return (
    <div class={styles.page}>
      <header class={styles.pageHead}>
        <div class={styles.headLeft}>
          <h1 class={styles.pageTitle}>Rater Insights</h1>
        </div>
        <div class={styles.headRight}>
          <a href={paths.roles.rater()} class="btn btn-active">
            <Keyboard size={13} strokeWidth={1.8} />
            <span>Open Role Rater</span>
          </a>
        </div>
      </header>

      <Show
        when={pool()}
        fallback={
          <section class={`plate ${styles.emptyPlate}`}>
            <h2>Calibration pool not found</h2>
            <p class="prose-muted">
              Expected <code>audience/human-role-calibration-pool.json</code> in{' '}
              <code>lllab-data/</code>.
            </p>
          </section>
        }
      >
        <div class={styles.insightsWrap} id="human-role-insights">
          <div class={styles.kpiGrid}>
            <div class={`plate ${styles.kpiCard}`}>
              <span class="eyebrow">Human ratings</span>
              <strong class="mono">{summary().totalRatingsCount}</strong>
              <span class={styles.kpiSub}>
                across {summary().distinctRolesRatedCount}/{poolRoles().length} roles
              </span>
            </div>
            <div class={`plate ${styles.kpiCard}`}>
              <span class="eyebrow">People asked</span>
              <strong class="mono">{summary().distinctRatersCount}</strong>
              <span class={styles.kpiSub}>tracked in roster</span>
            </div>
            <div class={`plate ${styles.kpiCard}`}>
              <span class="eyebrow">Human–Model agreement</span>
              <strong class="mono">
                {summary().overallHumanModelPairwiseConcordancePct !== null
                  ? `${summary().overallHumanModelPairwiseConcordancePct!.toFixed(1)}%`
                  : '—'}
              </strong>
              <span class={styles.kpiSub}>pairwise rank concordance</span>
            </div>
            <div class={`plate ${styles.kpiCard}`}>
              <span class="eyebrow">Inter-rater anchors</span>
              <strong class="mono">
                {summary().sharedAnchorInterRaterCorrelation !== null
                  ? `r = ${summary().sharedAnchorInterRaterCorrelation!.toFixed(2)}`
                  : '—'}
              </strong>
              <span class={styles.kpiSub}>needs ≥ 2 raters on shared anchors</span>
            </div>
          </div>

          <section class={`plate ${styles.insightCard}`}>
            <div class={styles.insightCardHead}>
              <h3>Who&apos;s Been Asked (Roster)</h3>
              <p class="prose-muted">
                Click any person to resume their unrated roles in the Role Rater. Scale offset
                measures generous (+) vs. strict (−) scoring on the 8 shared anchor cards.
              </p>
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
              <div class={styles.tableWrap}>
                <table class="ledger">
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
                    <For each={summary().raters}>
                      {(r) => (
                        <tr
                          class={styles.rosterRow}
                          onClick={() => navigate(paths.roles.rater({ rater: r.raterName }))}
                        >
                          <td>
                            <strong>{r.raterName}</strong>
                          </td>
                          <td class="num mono">
                            {r.ratingsCount}/{poolRoles().length}
                          </td>
                          <td class="num mono">{r.meanRating1To5.toFixed(2)}</td>
                          <td class="num mono">{formatSigned(r.anchorOffsetVsGroup)}</td>
                          <td class="num mono">{r.modelPairwiseAgreementPct.toFixed(1)}%</td>
                          <td>{r.favoriteTone ? humanCategory(r.favoriteTone) : '—'}</td>
                          <td class="mono">{formatShortTime(r.lastRatedAt)}</td>
                        </tr>
                      )}
                    </For>
                  </tbody>
                </table>
              </div>
            </Show>
          </section>

          <div class={styles.twoCol}>
            {renderPpiTable(
              'Comedy Tone Shifts (PPI++)',
              'Positive Δ means humans love this tone more than the AI jury predicted.',
              summary().ppiByRegister,
              humanRaterCategory,
            )}
            {renderPpiTable(
              'Syntactic Shape Shifts (PPI++)',
              'Tests whether concise titles beat wordier action clauses with real players.',
              summary().ppiBySyntacticFrame,
              humanSyntacticFrame,
            )}
          </div>

          <div class={styles.twoCol}>
            {renderPpiTable(
              'Who You Play (Ontology Shifts)',
              'Everyday vocations & relationships vs. mythic oddities.',
              summary().ppiByOntology,
              humanRaterCategory,
            )}
            {renderPpiTable(
              'World & Setting Shifts',
              'Universal humanity vs. Labyrinth lore vs. life metaphor.',
              summary().ppiByWorldLayer,
              humanRaterCategory,
            )}
          </div>

          <div class={styles.twoCol}>
            {renderDisagreementList(
              'Human-Loved Sleepers',
              'Roles scoring ≥ 3.9/5 with humans despite lower AI jury scores.',
              summary().humanLovedSleepers,
              'No sleepers detected yet — rate more cards to surface hidden gems.',
              'pos',
            )}
            {renderDisagreementList(
              'Model-Overrated False Positives',
              'Roles scoring ≤ 2.6/5 with humans despite high AI jury enthusiasm.',
              summary().modelOverratedFalsePositives,
              'No false positives detected yet — rate more cards to catch LLM blind spots.',
              'neg',
            )}
          </div>
        </div>
      </Show>
    </div>
  );
}
