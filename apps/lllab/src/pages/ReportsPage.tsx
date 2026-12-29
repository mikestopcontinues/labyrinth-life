import { useNavigate, useParams } from '@solidjs/router';
import { Activity, ArrowRight, Compass, Eye, FileText, FolderOpen } from '@lucide/solid';
import { createDeferred, createMemo, For, Show } from 'solid-js';
import {
  getDynamicPageQuery,
  getManifestQuery,
  getRulesCalibrationQuery,
  getSoloRulesReportQuery,
} from '~/lib/client/queries';
import { DynamicBlock } from '~/lib/components/DynamicBlock';
import { RulesCalibrationStudies } from '~/lib/components/RulesCalibrationStudies';
import { SoloRulesModeCard } from '~/lib/components/SoloRulesModeCard';
import {
  SoloEvaluatedVariationsPlate,
  SoloUpcomingVariationsPlate,
} from '~/lib/components/SoloVariationsPlates';
import { resolveReportSection } from '~/lib/domain/schemas';
import { paths } from '~/router';
import {
  Badge,
  buttonClassName,
  EmptyState,
  LinkButton,
  PageHeader,
  PageShell,
  Plate,
  Select,
} from '~/ui';
import AblationsPage from './AblationsPage';
import styles from './ReportsPage.module.css';

const AUDIENCE_CALIBRATION_SLUG = 'audience-calibration';
const SOLO_RULES_SLUG = 'solo-rules';
const ABLATIONS_SLUG = 'ablations';

function SoloRulesReportBody() {
  const report = createDeferred(() => getSoloRulesReportQuery());
  return (
    <Show
      when={report()}
      fallback={
        <EmptyState
          eyebrow="Solo Rules Report"
          title="No 1P solo rules report published yet"
          description={
            <>
              Expected <code>solo-rules-report.json</code> in <code>LLLAB_DATA_DIR</code>.
            </>
          }
        />
      }
    >
      {(doc) => (
        <div class={styles.reportContent}>
          <header class={styles.reportHead}>
            <h1>{doc().title}</h1>
            <div class={`${styles.metaRow} mono`}>
              <Badge tone="accent">rules</Badge>
              <Badge>{doc().modes.length} solo modes</Badge>
              <Show when={doc().updatedAt}>
                {(ts) => <span>Updated {ts().slice(0, 16).replace('T', ' ')}</span>}
              </Show>
            </div>
          </header>

          <For each={doc().modes} keyed={(m) => m.archetype}>
            {(mode, idx) => (
              <>
                <SoloRulesModeCard
                  number={`#${String(idx() + 1).padStart(2, '0')}`}
                  mode={mode()}
                  headerAction={
                    <a
                      href={paths.rules.solo({ archetype: mode().archetype })}
                      class="mono"
                      style={{ 'font-size': '11px' }}
                    >
                      Open in Solo Rules →
                    </a>
                  }
                />
                <SoloEvaluatedVariationsPlate
                  id={`solo-evaluated-variations-${mode().archetype}`}
                  title={`${mode().name} · Evaluated Variations`}
                  mode={mode()}
                />
                <SoloUpcomingVariationsPlate
                  id={`solo-upcoming-variations-${mode().archetype}`}
                  title={`${mode().name} · Upcoming Variations`}
                  mode={mode()}
                />
              </>
            )}
          </For>
        </div>
      )}
    </Show>
  );
}

function AudienceCalibrationReportBody() {
  const data = createDeferred(() => getRulesCalibrationQuery());
  return (
    <div class={styles.reportContent}>
      <header class={styles.reportHead}>
        <h1>Audience Calibration &amp; Market Comparables</h1>
        <div class={`${styles.metaRow} mono`}>
          <Badge tone="accent">rules</Badge>
          <Show when={data().modelName}>{(m) => <Badge>{m()}</Badge>}</Show>
          <Show when={data().generatedAt}>
            {(ts) => <span>Updated {ts().slice(0, 16).replace('T', ' ')}</span>}
          </Show>
        </div>
      </header>
      <RulesCalibrationStudies
        plateStartNumber={1}
        modelName={data().modelName}
        cqrSummary={data().cqrCalibrationSummary}
        studies={data().rulesCalibration}
      />
    </div>
  );
}

function ReportBody(props: { readonly slug: string }) {
  const data = createDeferred(() => getDynamicPageQuery(props.slug));

  return (
    <Show
      when={data().spec}
      fallback={
        <EmptyState
          eyebrow="Missing Report"
          title="Report not found"
          description={
            <>
              No report file matched <code>{props.slug}</code>. Choose another report from the
              selector above.
            </>
          }
        />
      }
    >
      {(spec) => (
        <div class={styles.reportContent}>
          <header class={styles.reportHead}>
            <h1>{spec().title}</h1>
            <p class={styles.lead}>{spec().lead}</p>
            <div class={`${styles.metaRow} mono`}>
              <Badge tone="accent">{resolveReportSection(spec())}</Badge>
              <Show when={spec().subsection}>{(sub) => <Badge>{sub()}</Badge>}</Show>
              <Show when={spec().owner}>{(owner) => <span>Owner: {owner()}</span>}</Show>
              <Show when={spec().generatedAt ?? spec().updatedAt}>
                {(ts) => <span>Updated {ts().slice(0, 16).replace('T', ' ')}</span>}
              </Show>
            </div>
          </header>

          <For each={spec().blocks}>
            {(block, idx) => <DynamicBlock block={block} index={idx()} />}
          </For>
        </div>
      )}
    </Show>
  );
}

export default function ReportsPage() {
  const manifest = createDeferred(() => getManifestQuery());
  const params = useParams();
  const navigate = useNavigate();

  const allReports = createMemo(() =>
    manifest().pages.toSorted((a, b) => {
      const ta = a.generatedAt ?? '';
      const tb = b.generatedAt ?? '';
      if (ta !== tb) return tb.localeCompare(ta);
      return a.title.localeCompare(b.title);
    }),
  );

  const rulesReports = createMemo(() =>
    allReports().filter((p) => resolveReportSection(p) === 'rules'),
  );
  const audienceReports = createMemo(() =>
    allReports().filter((p) => resolveReportSection(p) === 'audience'),
  );

  const activeSlug = createMemo(() => {
    const requested = params.slug;
    const list = allReports();
    if (requested && list.some((p) => p.slug === requested)) return requested;
    if (requested) return requested;
    return list[0]?.slug ?? null;
  });

  const isAblationsArchive = createMemo(() => params.slug === ABLATIONS_SLUG);

  function handleSelectReport(nextSlug: string) {
    if (!nextSlug) return;
    navigate(paths.reports(nextSlug));
  }

  return (
    <PageShell>
      <PageHeader
        title={isAblationsArchive() ? 'Ablations Archive' : 'Reports'}
        actions={
          <div class={styles.archiveNav} role="navigation" aria-label="Reports sections">
            <LinkButton
              href={paths.reports()}
              variant={!isAblationsArchive() ? 'primary' : 'quiet'}
            >
              Reports
            </LinkButton>
            <a
              href={paths.reports(ABLATIONS_SLUG)}
              class={buttonClassName(isAblationsArchive() ? 'primary' : 'quiet')}
            >
              Ablations Archive
            </a>
          </div>
        }
      />

      <Show when={!isAblationsArchive()} fallback={<AblationsPage embedded />}>
        <Show
          when={allReports().length > 0 || Boolean(params.slug)}
          fallback={
            <Plate class={styles.emptyHero}>
              <div class={styles.emptyTop}>
                <div class={styles.emptyIcon} aria-hidden="true">
                  <FolderOpen size={22} strokeWidth={1.6} />
                </div>
                <div class={styles.emptyIntro}>
                  <span class="eyebrow">Reports</span>
                  <h1>No standalone reports published yet</h1>
                  <p class="prose-muted">
                    Published write-ups from Rules sweeps, Audience backtests, and visual audits
                    appear here automatically as soon as they drop into the shared reports folder.
                  </p>
                </div>
              </div>

              <div class={styles.liveLinksGrid}>
                <a href={paths.rules()} class={styles.jumpCard}>
                  <div class={styles.jumpHead}>
                    <Compass size={16} strokeWidth={1.75} />
                    <strong>Multi Rules</strong>
                    <ArrowRight size={14} strokeWidth={1.8} class={styles.jumpArrow} />
                  </div>
                  <p>
                    Live Pareto trade-offs, single-rule swaps, and per-player-count point targets.
                  </p>
                </a>

                <a href={paths.roles.health()} class={styles.jumpCard}>
                  <div class={styles.jumpHead}>
                    <Activity size={16} strokeWidth={1.75} />
                    <strong>Deck Health &amp; Role Studies</strong>
                    <ArrowRight size={14} strokeWidth={1.8} class={styles.jumpArrow} />
                  </div>
                  <p>
                    Live deck variety balance, 20-game published backtest, 5-game fatigue curve, and
                    tournament calibration.
                  </p>
                </a>

                <a href={paths.style.overview()} class={styles.jumpCard}>
                  <div class={styles.jumpHead}>
                    <Eye size={16} strokeWidth={1.75} />
                    <strong>Style Overview &amp; Table Ergonomics</strong>
                    <ArrowRight size={14} strokeWidth={1.8} class={styles.jumpArrow} />
                  </div>
                  <p>
                    16 power glyphs, 8-card preview spread, OKLCH color-vision separation, and
                    rotational overlap audit.
                  </p>
                </a>
              </div>

              <Show when={manifest().datasets.length > 0}>
                <div class={styles.sourcesBox}>
                  <div class={styles.sourcesHead}>
                    <span class="eyebrow">
                      Live Data Feeds Connected ({manifest().datasets.length})
                    </span>
                    <Show when={manifest().updatedAt}>
                      {(ts) => (
                        <span class={`mono ${styles.sourcesTime}`}>
                          Last sync {ts().slice(0, 16).replace('T', ' ')}Z
                        </span>
                      )}
                    </Show>
                  </div>
                  <div class={styles.sourcesChips}>
                    <For each={manifest().datasets.slice(0, 6)}>
                      {(d) => (
                        <span class={styles.sourceChip}>
                          <FileText size={11} strokeWidth={1.8} />
                          <span>{d.title}</span>
                        </span>
                      )}
                    </For>
                  </div>
                </div>
              </Show>
            </Plate>
          }
        >
          <Plate class={styles.selectorBar}>
            <label for="reports-select" class={styles.selectorLabel}>
              <span class="eyebrow">Reports</span>
            </label>
            <Select
              id="reports-select"
              class={styles.selector}
              value={activeSlug() ?? ''}
              onChange={(e) => handleSelectReport(e.currentTarget.value)}
            >
              <Show
                when={rulesReports().length > 0 && audienceReports().length > 0}
                fallback={
                  <For each={allReports()}>{(p) => <option value={p.slug}>{p.title}</option>}</For>
                }
              >
                <optgroup label="Rules">
                  <For each={rulesReports()}>
                    {(p) => <option value={p.slug}>{p.title}</option>}
                  </For>
                </optgroup>
                <optgroup label="Audience &amp; Roles">
                  <For each={audienceReports()}>
                    {(p) => <option value={p.slug}>{p.title}</option>}
                  </For>
                </optgroup>
              </Show>
            </Select>
            <span class={`mono ${styles.countNote}`}>
              {allReports().length} {allReports().length === 1 ? 'report' : 'reports'}
            </span>
          </Plate>

          <Show when={activeSlug()}>
            {(slug) => (
              <Show
                when={slug() === AUDIENCE_CALIBRATION_SLUG}
                fallback={
                  <Show when={slug() === SOLO_RULES_SLUG} fallback={<ReportBody slug={slug()} />}>
                    <SoloRulesReportBody />
                  </Show>
                }
              >
                <AudienceCalibrationReportBody />
              </Show>
            )}
          </Show>
        </Show>
      </Show>
    </PageShell>
  );
}
