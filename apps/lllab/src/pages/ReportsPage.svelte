<script lang="ts">
  import { goto } from '$app/navigation';
  import { page } from '$app/state';
  import Activity from '@lucide/svelte/icons/activity';
  import ArrowRight from '@lucide/svelte/icons/arrow-right';
  import Compass from '@lucide/svelte/icons/compass';
  import Eye from '@lucide/svelte/icons/eye';
  import FileText from '@lucide/svelte/icons/file-text';
  import FolderOpen from '@lucide/svelte/icons/folder-open';
  import type { Component } from 'svelte';
  import {
    dynamicPageQuerySpec,
    manifestQuerySpec,
    rulesCalibrationQuerySpec,
    soloRulesReportQuerySpec,
    useQuery,
  } from '~/lib/client/queries.svelte';
  import DynamicBlock from '~/lib/components/DynamicBlock.svelte';
  import RulesCalibrationStudies from '~/lib/components/RulesCalibrationStudies.svelte';
  import SoloEvaluatedVariationsPlate from '~/lib/components/SoloEvaluatedVariationsPlate.svelte';
  import SoloRulesModeCard from '~/lib/components/SoloRulesModeCard.svelte';
  import SoloUpcomingVariationsPlate from '~/lib/components/SoloUpcomingVariationsPlate.svelte';
  import { resolveReportSection } from '~/lib/domain/schemas';
  import {
    Badge,
    buttonClassName,
    EmptyState,
    LinkButton,
    PageHeader,
    PageShell,
    Plate,
    Select,
  } from '~/ui/svelte';
  import styles from './ReportsPage.module.css';

  const AUDIENCE_CALIBRATION_SLUG = 'audience-calibration';
  const SOLO_RULES_SLUG = 'solo-rules';
  const ABLATIONS_SLUG = 'ablations';

  // AblationsPage.svelte is migrated in parallel (Wave 2B-2A); glob resolves cleanly
  // both standalone and once Wave 2C merges both branches.
  const ablationsModules = import.meta.glob<{
    default: Component<{ readonly embedded?: boolean }>;
  }>('./AblationsPage.svelte');

  interface Props {
    readonly slug?: string;
  }

  let { slug: slugProp }: Props = $props();

  const requestedSlug = $derived(slugProp ?? page.params.slug ?? undefined);
  const manifestQuery = useQuery(() => manifestQuerySpec());

  const allReports = $derived(
    (manifestQuery.data?.pages ?? []).toSorted((a, b) => {
      const ta = a.generatedAt ?? '';
      const tb = b.generatedAt ?? '';
      if (ta !== tb) return tb.localeCompare(ta);
      return a.title.localeCompare(b.title);
    }),
  );

  const rulesReports = $derived(allReports.filter((p) => resolveReportSection(p) === 'rules'));
  const audienceReports = $derived(
    allReports.filter((p) => resolveReportSection(p) === 'audience'),
  );

  const activeSlug = $derived.by(() => {
    if (requestedSlug && allReports.some((p) => p.slug === requestedSlug)) return requestedSlug;
    if (requestedSlug) return requestedSlug;
    return allReports[0]?.slug ?? null;
  });

  const isAblationsArchive = $derived(requestedSlug === ABLATIONS_SLUG);
  const isAudienceCalibration = $derived(
    !isAblationsArchive && activeSlug === AUDIENCE_CALIBRATION_SLUG,
  );
  const isSoloRules = $derived(!isAblationsArchive && activeSlug === SOLO_RULES_SLUG);
  const dynamicSlug = $derived(
    !isAblationsArchive && activeSlug && !isAudienceCalibration && !isSoloRules ? activeSlug : null,
  );

  const calibrationQuery = useQuery(() =>
    isAudienceCalibration ? rulesCalibrationQuerySpec() : null,
  );
  const soloReportQuery = useQuery(() => (isSoloRules ? soloRulesReportQuerySpec() : null));
  const dynamicQuery = useQuery(() => (dynamicSlug ? dynamicPageQuerySpec(dynamicSlug) : null));

  let AblationsComponent = $state.raw<Component<{ readonly embedded?: boolean }> | null>(null);
  let ablationsLoadFailed = $state(false);
  let ablationsRequested = false;

  $effect(() => {
    if (!isAblationsArchive || ablationsRequested) return;
    const loader = ablationsModules['./AblationsPage.svelte'];
    if (!loader) {
      ablationsLoadFailed = true;
      return;
    }
    ablationsRequested = true;
    void loader()
      .then((mod) => {
        AblationsComponent = mod.default;
      })
      .catch(() => {
        ablationsLoadFailed = true;
      });
  });

  function handleSelectReport(nextSlug: string): void {
    if (!nextSlug) return;
    void goto(`/reports/${encodeURIComponent(nextSlug)}`);
  }

  function soloArchetypeHref(archetype: string): string {
    const qs = new URLSearchParams({ archetype });
    return `/rules/solo?${qs.toString()}`;
  }
</script>

<PageShell>
  <PageHeader title={isAblationsArchive ? 'Ablations Archive' : 'Reports'}>
    {#snippet actions()}
      <div class={styles.archiveNav} role="navigation" aria-label="Reports sections">
        <LinkButton href="/reports" variant={!isAblationsArchive ? 'primary' : 'quiet'}>
          Reports
        </LinkButton>
        <a
          href="/reports/ablations"
          class={buttonClassName(isAblationsArchive ? 'primary' : 'quiet')}
        >
          Ablations Archive
        </a>
      </div>
    {/snippet}
  </PageHeader>

  {#if isAblationsArchive}
    {#if AblationsComponent}
      <AblationsComponent embedded />
    {:else if ablationsLoadFailed}
      <EmptyState
        eyebrow="Ablations Archive"
        title="Ablations view unavailable in this build"
        description="The Svelte 5 AblationsPage module will be wired in during the Wave 2C merge."
      />
    {:else}
      <EmptyState title="Loading ablations archive…" />
    {/if}
  {:else if allReports.length === 0 && !requestedSlug}
    <Plate class={styles.emptyHero}>
      <div class={styles.emptyTop}>
        <div class={styles.emptyIcon} aria-hidden="true">
          <FolderOpen size={22} strokeWidth={1.6} />
        </div>
        <div class={styles.emptyIntro}>
          <span class="eyebrow">Reports</span>
          <h1>No standalone reports published yet</h1>
          <p class="prose-muted">
            Published write-ups from Rules sweeps, Audience backtests, and visual audits appear here
            automatically as soon as they drop into the shared reports folder.
          </p>
        </div>
      </div>

      <div class={styles.liveLinksGrid}>
        <a href="/rules" class={styles.jumpCard}>
          <div class={styles.jumpHead}>
            <Compass size={16} strokeWidth={1.75} aria-hidden="true" />
            <strong>Multi Rules</strong>
            <ArrowRight size={14} strokeWidth={1.8} class={styles.jumpArrow} aria-hidden="true" />
          </div>
          <p>Live Pareto trade-offs, single-rule swaps, and per-player-count point targets.</p>
        </a>

        <a href="/roles/health" class={styles.jumpCard}>
          <div class={styles.jumpHead}>
            <Activity size={16} strokeWidth={1.75} aria-hidden="true" />
            <strong>Deck Health &amp; Role Studies</strong>
            <ArrowRight size={14} strokeWidth={1.8} class={styles.jumpArrow} aria-hidden="true" />
          </div>
          <p>
            Live deck variety balance, 20-game published backtest, 5-game fatigue curve, and
            tournament calibration.
          </p>
        </a>

        <a href="/style/overview" class={styles.jumpCard}>
          <div class={styles.jumpHead}>
            <Eye size={16} strokeWidth={1.75} aria-hidden="true" />
            <strong>Style Overview &amp; Table Ergonomics</strong>
            <ArrowRight size={14} strokeWidth={1.8} class={styles.jumpArrow} aria-hidden="true" />
          </div>
          <p>
            16 power glyphs, 8-card preview spread, OKLCH color-vision separation, and rotational
            overlap audit.
          </p>
        </a>
      </div>

      {#if (manifestQuery.data?.datasets.length ?? 0) > 0}
        <div class={styles.sourcesBox}>
          <div class={styles.sourcesHead}>
            <span class="eyebrow">
              Live Data Feeds Connected ({manifestQuery.data?.datasets.length ?? 0})
            </span>
            {#if manifestQuery.data?.updatedAt}
              <span class={['mono', styles.sourcesTime]}>
                Last sync {manifestQuery.data.updatedAt.slice(0, 16).replace('T', ' ')}Z
              </span>
            {/if}
          </div>
          <div class={styles.sourcesChips}>
            {#each (manifestQuery.data?.datasets ?? []).slice(0, 6) as d (d.key)}
              <span class={styles.sourceChip}>
                <FileText size={11} strokeWidth={1.8} aria-hidden="true" />
                <span>{d.title}</span>
              </span>
            {/each}
          </div>
        </div>
      {/if}
    </Plate>
  {:else}
    <Plate class={styles.selectorBar}>
      <label for="reports-select" class={styles.selectorLabel}>
        <span class="eyebrow">Reports</span>
      </label>
      <Select
        id="reports-select"
        class={styles.selector}
        value={activeSlug ?? ''}
        onchange={(e) => handleSelectReport(e.currentTarget.value)}
      >
        {#if rulesReports.length > 0 && audienceReports.length > 0}
          <optgroup label="Rules">
            {#each rulesReports as p (p.slug)}
              <option value={p.slug}>{p.title}</option>
            {/each}
          </optgroup>
          <optgroup label="Audience &amp; Roles">
            {#each audienceReports as p (p.slug)}
              <option value={p.slug}>{p.title}</option>
            {/each}
          </optgroup>
        {:else}
          {#each allReports as p (p.slug)}
            <option value={p.slug}>{p.title}</option>
          {/each}
        {/if}
      </Select>
      <span class={['mono', styles.countNote]}>
        {allReports.length} {allReports.length === 1 ? 'report' : 'reports'}
      </span>
    </Plate>

    {#if isAudienceCalibration}
      {#if calibrationQuery.data}
        <div class={styles.reportContent}>
          <header class={styles.reportHead}>
            <h1>Audience Calibration &amp; Market Comparables</h1>
            <div class={[styles.metaRow, 'mono']}>
              <Badge tone="accent">rules</Badge>
              {#if calibrationQuery.data.modelName}
                <Badge>{calibrationQuery.data.modelName}</Badge>
              {/if}
              {#if calibrationQuery.data.generatedAt}
                <span>
                  Updated {calibrationQuery.data.generatedAt.slice(0, 16).replace('T', ' ')}
                </span>
              {/if}
            </div>
          </header>
          <RulesCalibrationStudies
            plateStartNumber={1}
            modelName={calibrationQuery.data.modelName}
            cqrSummary={calibrationQuery.data.cqrCalibrationSummary}
            studies={calibrationQuery.data.rulesCalibration}
          />
        </div>
      {:else if calibrationQuery.error}
        <EmptyState
          variant="danger"
          role="alert"
          title="Could not load audience calibration report"
          description={
            calibrationQuery.error instanceof Error
              ? calibrationQuery.error.message
              : String(calibrationQuery.error)
          }
        />
      {:else}
        <EmptyState title="Loading audience calibration report…" />
      {/if}
    {:else if isSoloRules}
      {#if soloReportQuery.data}
        <div class={styles.reportContent}>
          <header class={styles.reportHead}>
            <h1>{soloReportQuery.data.title}</h1>
            <div class={[styles.metaRow, 'mono']}>
              <Badge tone="accent">rules</Badge>
              <Badge>{soloReportQuery.data.modes.length} solo modes</Badge>
              {#if soloReportQuery.data.updatedAt}
                <span>Updated {soloReportQuery.data.updatedAt.slice(0, 16).replace('T', ' ')}</span>
              {/if}
            </div>
          </header>

          {#each soloReportQuery.data.modes as mode, idx (mode.archetype)}
            <SoloRulesModeCard number={`#${String(idx + 1).padStart(2, '0')}`} {mode}>
              {#snippet headerAction()}
                <a href={soloArchetypeHref(mode.archetype)} class="mono" style:font-size="11px">
                  Open in Solo Rules →
                </a>
              {/snippet}
            </SoloRulesModeCard>
            <SoloEvaluatedVariationsPlate
              id={`solo-evaluated-variations-${mode.archetype}`}
              title={`${mode.name} · Evaluated Variations`}
              {mode}
            />
            <SoloUpcomingVariationsPlate
              id={`solo-upcoming-variations-${mode.archetype}`}
              title={`${mode.name} · Upcoming Variations`}
              {mode}
            />
          {/each}
        </div>
      {:else if soloReportQuery.loading}
        <EmptyState title="Loading solo rules report…" />
      {:else}
        <EmptyState eyebrow="Solo Rules Report" title="No 1P solo rules report published yet">
          {#snippet description()}
            Expected <code>solo-rules-report.json</code> in <code>LLLAB_DATA_DIR</code>.
          {/snippet}
        </EmptyState>
      {/if}
    {:else if dynamicSlug}
      {#if dynamicQuery.data?.spec}
        <div class={styles.reportContent}>
          <header class={styles.reportHead}>
            <h1>{dynamicQuery.data.spec.title}</h1>
            <p class={styles.lead}>{dynamicQuery.data.spec.lead}</p>
            <div class={[styles.metaRow, 'mono']}>
              <Badge tone="accent">{resolveReportSection(dynamicQuery.data.spec)}</Badge>
              {#if dynamicQuery.data.spec.subsection}
                <Badge>{dynamicQuery.data.spec.subsection}</Badge>
              {/if}
              {#if dynamicQuery.data.spec.owner}
                <span>Owner: {dynamicQuery.data.spec.owner}</span>
              {/if}
              {#if dynamicQuery.data.spec.generatedAt ?? dynamicQuery.data.spec.updatedAt}
                <span>
                  Updated
                  {(dynamicQuery.data.spec.generatedAt ?? dynamicQuery.data.spec.updatedAt ?? '')
                    .slice(0, 16)
                    .replace('T', ' ')}
                </span>
              {/if}
            </div>
          </header>

          {#each dynamicQuery.data.spec.blocks as block, idx (`${block.type}-${idx}`)}
            <DynamicBlock {block} index={idx} />
          {/each}
        </div>
      {:else if dynamicQuery.loading}
        <EmptyState title="Loading report…" />
      {:else}
        <EmptyState eyebrow="Missing Report" title="Report not found">
          {#snippet description()}
            No report file matched <code>{dynamicSlug}</code>. Choose another report from the
            selector above.
          {/snippet}
        </EmptyState>
      {/if}
    {/if}
  {/if}
</PageShell>
