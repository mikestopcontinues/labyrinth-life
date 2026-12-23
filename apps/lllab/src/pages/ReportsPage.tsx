import { useNavigate, useParams } from '@solidjs/router';
import { Activity, ArrowRight, Compass, Eye, FileText, FolderOpen } from '@lucide/solid';
import { createDeferred, createMemo, For, Show } from 'solid-js';
import { getDynamicPageQuery, getManifestQuery } from '~/lib/client/queries';
import { DynamicBlock } from '~/lib/components/DynamicBlock';
import { resolveReportSection } from '~/lib/domain/schemas';
import { paths } from '~/router';
import styles from './ReportsPage.module.css';

function ReportBody(props: { readonly slug: string }) {
  const data = createDeferred(() => getDynamicPageQuery(props.slug));

  return (
    <Show
      when={data().spec}
      fallback={
        <section class={`plate ${styles.notFoundPlate}`}>
          <span class="eyebrow">Missing Report</span>
          <h2>Report not found</h2>
          <p class="prose-muted">
            No report file matched <code>{props.slug}</code>. Choose another report from the
            selector above.
          </p>
        </section>
      }
    >
      {(spec) => (
        <div class={styles.reportContent}>
          <header class={styles.reportHead}>
            <h1>{spec().title}</h1>
            <p class={styles.lead}>{spec().lead}</p>
            <div class={`${styles.metaRow} mono`}>
              <span class="mark-tag mark-tag-select">{resolveReportSection(spec())}</span>
              <Show when={spec().subsection}>{(sub) => <span class="mark-tag">{sub()}</span>}</Show>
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

  function handleSelectReport(nextSlug: string) {
    if (!nextSlug) return;
    navigate(paths.reports(nextSlug));
  }

  return (
    <div class={`container ${styles.page}`}>
      <Show
        when={allReports().length > 0 || Boolean(params.slug)}
        fallback={
          <section class={`plate ${styles.emptyHero}`}>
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
              <a href={paths.rules.top()} class={styles.jumpCard}>
                <div class={styles.jumpHead}>
                  <Compass size={16} strokeWidth={1.75} />
                  <strong>Top Rulesets &amp; Market Calibration</strong>
                  <ArrowRight size={14} strokeWidth={1.8} class={styles.jumpArrow} />
                </div>
                <p>
                  Live Pareto trade-offs, decoupled 2P–6P targets, and CQR v2 BGG validation across
                  1,078 games.
                </p>
              </a>

              <a href={paths.roles.health()} class={styles.jumpCard}>
                <div class={styles.jumpHead}>
                  <Activity size={16} strokeWidth={1.75} />
                  <strong>Deck Health &amp; Role Studies</strong>
                  <ArrowRight size={14} strokeWidth={1.8} class={styles.jumpArrow} />
                </div>
                <p>
                  Live 120-card variety balance, 20-game published backtest, 5-game fatigue curve,
                  and tournament calibration.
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
          </section>
        }
      >
        <div class={`plate ${styles.selectorBar}`}>
          <label for="reports-select" class={styles.selectorLabel}>
            <span class="eyebrow">Reports</span>
          </label>
          <select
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
                <For each={rulesReports()}>{(p) => <option value={p.slug}>{p.title}</option>}</For>
              </optgroup>
              <optgroup label="Audience &amp; Roles">
                <For each={audienceReports()}>
                  {(p) => <option value={p.slug}>{p.title}</option>}
                </For>
              </optgroup>
            </Show>
          </select>
          <span class={`mono ${styles.countNote}`}>
            {allReports().length} {allReports().length === 1 ? 'report' : 'reports'}
          </span>
        </div>

        <Show when={activeSlug()}>{(slug) => <ReportBody slug={slug()} />}</Show>
      </Show>
    </div>
  );
}
