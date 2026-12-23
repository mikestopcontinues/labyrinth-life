import { useNavigate, useParams } from '@solidjs/router';
import { createDeferred, createMemo, For, Show } from 'solid-js';
import { getDynamicPageQuery, getManifestQuery } from '~/lib/client/queries';
import { DynamicBlock } from '~/lib/components/DynamicBlock';
import { resolveReportSection, type ReportSection } from '~/lib/domain/schemas';
import { paths } from '~/router';
import styles from './SectionReportsPage.module.css';

interface SectionReportsProps {
  readonly section: ReportSection;
}

function ReportBody(props: { readonly slug: string }) {
  const data = createDeferred(() => getDynamicPageQuery(props.slug));

  return (
    <Show
      when={data().spec}
      fallback={
        <section class={`plate ${styles.emptyPlate}`}>
          <h2>Report not found</h2>
          <p class="prose-muted">
            No valid report spec was found for <code>{props.slug}</code>.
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

export function SectionReportsPage(props: SectionReportsProps) {
  const manifest = createDeferred(() => getManifestQuery());
  const params = useParams();
  const navigate = useNavigate();

  const sectionPages = createMemo(() =>
    manifest()
      .pages.filter((p) => resolveReportSection(p) === props.section)
      .toSorted((a, b) => {
        const ta = a.generatedAt ?? '';
        const tb = b.generatedAt ?? '';
        if (ta !== tb) return tb.localeCompare(ta);
        return a.title.localeCompare(b.title);
      }),
  );

  const activeSlug = createMemo(() => {
    const requested = params.slug;
    const list = sectionPages();
    if (requested && list.some((p) => p.slug === requested)) return requested;
    if (requested) return requested;
    return list[0]?.slug ?? null;
  });

  const sectionLabel = () => (props.section === 'rules' ? 'Rules Reports' : 'Audience Reports');

  function handleSelectReport(nextSlug: string) {
    if (!nextSlug) return;
    const href =
      props.section === 'rules' ? paths.rules.reports(nextSlug) : paths.audience.reports(nextSlug);
    navigate(href);
  }

  return (
    <div class={`container ${styles.page}`}>
      <div class={`plate ${styles.selectorBar}`}>
        <label for="section-report-select" class={styles.selectorLabel}>
          <span class="eyebrow">{sectionLabel()}</span>
        </label>
        <Show
          when={sectionPages().length > 0}
          fallback={
            <span class={`${styles.emptyInline} prose-muted`}>
              No {props.section} reports published yet.
            </span>
          }
        >
          <select
            id="section-report-select"
            class={styles.selector}
            value={activeSlug() ?? ''}
            onChange={(e) => handleSelectReport(e.currentTarget.value)}
          >
            <For each={sectionPages()}>{(p) => <option value={p.slug}>{p.title}</option>}</For>
          </select>
        </Show>
      </div>

      <Show
        when={activeSlug()}
        fallback={
          <section class={`plate ${styles.emptyPlate}`}>
            <h2>No {props.section} reports yet</h2>
            <p class="prose-muted">
              Reports published with <code>section: &quot;{props.section}&quot;</code> will appear
              in the selector above automatically.
            </p>
          </section>
        }
      >
        {(slug) => <ReportBody slug={slug()} />}
      </Show>
    </div>
  );
}

export function RulesReportsPage() {
  return <SectionReportsPage section="rules" />;
}

export function AudienceReportsPage() {
  return <SectionReportsPage section="audience" />;
}
