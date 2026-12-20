<script lang="ts">
  import { Dialog } from 'bits-ui';
  import { Search, Download, Copy, Check, X } from '@lucide/svelte';
  import CardN from '$lib/components/CardN.svelte';
  import { readStorage, writeStorage } from '$lib/client/persisted.svelte';
  import { POWER_HUES } from '$lib/domain/ruleset';
  import type { PageData } from './$types';

  let { data }: { data: PageData } = $props();

  interface ModelScores {
    grok: number;
    fable: number;
    astra: number;
    carbon: number;
    decision2: number;
  }

  interface RoleItem {
    deckRank: number;
    id: string;
    blindCode: string;
    powers: [string, string];
    flatName: string;
    printName: string;
    tier: string;
    minClearanceMm: number;
    wasInInitial18Clinic: boolean;
    iterateVotesOutOf4: number;
    iterateVoters: string[];
    deckComposite100: number;
    meanRaw10: number;
    meanPunch10: number;
    meanAppeal10: number;
    raw10: ModelScores;
    punch10: ModelScores;
    appeal10: ModelScores;
    notes: {
      grok?: string;
      fable?: string;
      astra?: string;
      carbon?: string;
    };
  }

  interface WritersRoomOption {
    optionNumber: number;
    isOriginal: boolean;
    isCoordinateAscentOptimal?: boolean;
    mechanism?: string;
    authorModel?: string;
    flatName: string;
    printName: string;
    minClearanceMm?: number;
    ontology?: string;
    worldLayer?: string;
    register?: string;
    humanDomain?: string;
    comedicDevice?: string;
    inhabitableAgency10?: number;
    cahShock10?: number;
    tournamentWinRate?: number;
    composite100?: number;
    deltaVsOriginal100?: number;
    marginalDeckGainPts?: number;
    meanPunch10?: number;
    meanAppeal10?: number;
    raw10?: Partial<ModelScores>;
    notes?: {
      grok?: string;
      fable?: string;
      astra?: string;
      carbon?: string;
    };
    punchNote?: string;
  }

  interface WritersRoomSummary {
    queuedCardsProcessed?: number;
    full120ObjectiveBefore?: number;
    full120ObjectiveAfter?: number;
    full120ObjectiveLift?: number;
    klDivergencePenaltyBefore?: number;
    klDivergencePenaltyAfter?: number;
    stemCollisionPenaltyBefore?: number;
    stemCollisionPenaltyAfter?: number;
    inhabitableHumanWinnersOutOf32?: number;
    meanOriginalComposite100?: number;
    meanTopFinalistComposite100?: number;
    meanLift100?: number;
    minFinalistClearanceMm?: number;
  }

  interface WritersRoomCard {
    id: string;
    deckRank: number;
    recommendedOptionNumber?: number;
    bestNewComposite100?: number;
    bestDeltaVsOriginal100?: number;
    options: WritersRoomOption[];
  }

  interface SetBreakdown {
    totalObjective100: number;
    meanContextualUtility100: number;
    klPenaltyTotal: number;
    klByAxis: Record<string, number>;
    collisionPenaltyTotal: number;
    duplicateStems?: { stem: string; count: number }[];
    empiricalDistributions?: Record<string, Record<string, number>>;
  }

  interface NextWaveFrontierRow {
    cardId: string;
    powers: [string, string];
    flatName: string;
    marginalDeckContributionBeforePts: number;
    marginalDeckContributionAfterPts: number;
    shiftPts: number;
    reasonForShift: string;
  }

  interface SetGradientStudy {
    priors?: Record<string, Record<string, number>>;
    initialBreakdown?: SetBreakdown;
    optimizedBreakdown?: SetBreakdown;
    inducedNextWaveFrontierTop15?: NextWaveFrontierRow[];
  }

  const TIER_LABEL: Record<string, string> = {
    top_classic: 'Top classic',
    solid_keeper: 'Solid keeper',
    borderline_polish: 'Borderline',
    consensus_iterate: 'Consensus iterate',
  };

  const roles = $derived(((data.audit?.ranked120 ?? []) as RoleItem[]));
  const newlySurfacedIds = $derived(
    new Set(
      ((data.audit?.newlySurfacedOutsideInitial18 ?? []) as { id: string }[]).map((x) => x.id),
    ),
  );
  const vindicatedIds = $derived(
    new Set(
      ((data.audit?.initial18VindicatedInFullDeck ?? []) as { id: string }[]).map((x) => x.id),
    ),
  );
  const writersRoomStudyId = $derived(
    typeof data.writersRoom?.studyId === 'string' ? data.writersRoom.studyId : null,
  );
  const writersRoomSummary = $derived(
    (data.writersRoom?.summary ?? null) as WritersRoomSummary | null,
  );
  const writersRoomMap = $derived.by(() => {
    const cards = ((data.writersRoom?.cards ?? []) as WritersRoomCard[]);
    return new Map(cards.map((c) => [c.id, c]));
  });
  const setGradient = $derived(
    ((data.setGradient ?? data.writersRoom?.setOptimization ?? null) as SetGradientStudy | null),
  );

  const STORAGE_KEY = 'lllab-role-explorer-state-v1';

  type FilterKey =
    | 'all'
    | 'writers_room'
    | 'queued'
    | 'votes4'
    | 'votes3'
    | 'newly_surfaced'
    | 'vindicated'
    | 'top_classic';

  type SortKey =
    | 'weakest'
    | 'strongest'
    | 'grok_low'
    | 'fable_low'
    | 'punch_low'
    | 'id';

  let filter = $state<FilterKey>('all');
  let sort = $state<SortKey>('weakest');
  let query = $state<string>('');
  let viewMode = $state<'grid' | 'table' | 'gradient'>('grid');
  let microRound = $state<number>(1);
  let exportOpen = $state(false);
  let copied = $state(false);

  // Per-card persisted edits: chosen optionNumber, manual custom printName, queued boolean
  let chosenOption = $state<Record<string, number>>({});
  let customPrint = $state<Record<string, string>>({});
  let queuedMap = $state<Record<string, boolean>>({});
  let storedStudyId = $state<string | null>(null);
  let hydratedStorage = $state(false);

  $effect(() => {
    if (hydratedStorage || typeof window === 'undefined') return;
    hydratedStorage = true;
    const parsed = readStorage<{
      filter?: FilterKey;
      sort?: SortKey;
      query?: string;
      viewMode?: 'grid' | 'table' | 'gradient';
      microRound?: number;
      writersRoomStudyId?: string | null;
      chosenOption?: Record<string, number>;
      customPrint?: Record<string, string>;
      queuedMap?: Record<string, boolean>;
    } | null>(STORAGE_KEY, null);
    if (parsed) {
      if (parsed.filter) filter = parsed.filter;
      if (parsed.sort) sort = parsed.sort;
      if (typeof parsed.query === 'string') query = parsed.query;
      if (parsed.viewMode === 'grid' || parsed.viewMode === 'table' || parsed.viewMode === 'gradient') {
        viewMode = parsed.viewMode;
      }
      if (parsed.microRound === 0 || parsed.microRound === 1) microRound = parsed.microRound;
      if (parsed.queuedMap) queuedMap = parsed.queuedMap;

      const sameStudy =
        writersRoomStudyId !== null && parsed.writersRoomStudyId === writersRoomStudyId;
      storedStudyId = writersRoomStudyId;
      if (sameStudy) {
        if (parsed.chosenOption) chosenOption = parsed.chosenOption;
        if (parsed.customPrint) customPrint = parsed.customPrint;
      } else if (parsed.customPrint) {
        // Keep manual edits on non-Writers'-Room cards, discard stale selections from prior study version
        const kept: Record<string, string> = {};
        for (const [id, text] of Object.entries(parsed.customPrint)) {
          if (!writersRoomMap.has(id)) kept[id] = text;
        }
        customPrint = kept;
      }
    } else {
      storedStudyId = writersRoomStudyId;
    }
    if (data.focusId) {
      query = data.focusId;
    }
  });

  // Also reset stale option picks if live-sync drops a brand new Writers' Room studyId mid-session
  $effect(() => {
    if (!hydratedStorage || !writersRoomStudyId) return;
    if (storedStudyId !== null && storedStudyId !== writersRoomStudyId) {
      chosenOption = {};
      const kept: Record<string, string> = {};
      for (const [id, text] of Object.entries(customPrint)) {
        if (!writersRoomMap.has(id)) kept[id] = text;
      }
      customPrint = kept;
      storedStudyId = writersRoomStudyId;
    }
  });

  $effect(() => {
    if (!hydratedStorage || typeof window === 'undefined') return;
    writeStorage(STORAGE_KEY, {
      filter,
      sort,
      query,
      viewMode,
      microRound,
      writersRoomStudyId: writersRoomStudyId ?? storedStudyId,
      chosenOption,
      customPrint,
      queuedMap,
    });
  });

  function isQueued(r: RoleItem): boolean {
    if (Object.hasOwn(queuedMap, r.id)) return Boolean(queuedMap[r.id]);
    return r.iterateVotesOutOf4 >= 2;
  }

  function activeOption(r: RoleItem): WritersRoomOption | null {
    const wr = writersRoomMap.get(r.id);
    if (!wr || wr.options.length === 0) return null;
    const optNum = chosenOption[r.id] ?? 1;
    return wr.options.find((o) => o.optionNumber === optNum) ?? wr.options[0] ?? null;
  }

  function activeText(r: RoleItem): string {
    if (Object.hasOwn(customPrint, r.id) && customPrint[r.id] !== undefined) {
      return customPrint[r.id]!;
    }
    const opt = activeOption(r);
    if (opt && !opt.isOriginal) return opt.printName;
    return r.printName;
  }

  function formatSlug(slug?: string): string {
    if (!slug) return '';
    return slug
      .replace(/([a-z])([A-Z])/g, '$1 $2')
      .replaceAll('_', ' ')
      .toLowerCase();
  }

  function selectOption(role: RoleItem, opt: WritersRoomOption) {
    chosenOption = { ...chosenOption, [role.id]: opt.optionNumber };
    if (Object.hasOwn(customPrint, role.id)) {
      const next = { ...customPrint };
      delete next[role.id];
      customPrint = next;
    }
  }

  function inspectCardFromFrontier(cardId: string) {
    filter = 'all';
    query = cardId;
    viewMode = 'grid';
  }

  function updateCustomText(roleId: string, val: string) {
    customPrint = { ...customPrint, [roleId]: val };
  }

  function toggleQueue(role: RoleItem) {
    queuedMap = { ...queuedMap, [role.id]: !isQueued(role) };
  }

  const counts = $derived.by(() => ({
    all: roles.length,
    writers_room: roles.filter((r) => writersRoomMap.has(r.id)).length,
    queued: roles.filter((r) => isQueued(r)).length,
    votes4: roles.filter((r) => r.iterateVotesOutOf4 === 4).length,
    votes3: roles.filter((r) => r.iterateVotesOutOf4 === 3).length,
    newly_surfaced: roles.filter((r) => newlySurfacedIds.has(r.id)).length,
    vindicated: roles.filter((r) => vindicatedIds.has(r.id)).length,
    top_classic: roles.filter((r) => r.tier === 'top_classic').length,
  }));

  const filtered = $derived.by(() => {
    const q = query.trim().toLowerCase();
    const list = roles.filter((r) => {
      if (filter === 'writers_room' && !writersRoomMap.has(r.id)) return false;
      if (filter === 'queued' && !isQueued(r)) return false;
      if (filter === 'votes4' && r.iterateVotesOutOf4 !== 4) return false;
      if (filter === 'votes3' && r.iterateVotesOutOf4 !== 3) return false;
      if (filter === 'newly_surfaced' && !newlySurfacedIds.has(r.id)) return false;
      if (filter === 'vindicated' && !vindicatedIds.has(r.id)) return false;
      if (filter === 'top_classic' && r.tier !== 'top_classic') return false;
      if (q) {
        const hay = `${r.id} ${r.flatName} ${r.powers.join(' ')} ${activeText(r)}`.toLowerCase();
        if (!hay.includes(q)) return false;
      }
      return true;
    });

    const sorted = [...list];
    sorted.sort((a, b) => {
      switch (sort) {
        case 'weakest':
          return b.deckRank - a.deckRank;
        case 'strongest':
          return a.deckRank - b.deckRank;
        case 'grok_low':
          return a.raw10.grok - b.raw10.grok;
        case 'fable_low':
          return a.raw10.fable - b.raw10.fable;
        case 'punch_low':
          return a.meanPunch10 - b.meanPunch10;
        case 'id':
          return a.id.localeCompare(b.id);
      }
    });
    return sorted;
  });

  const exportPayload = $derived.by(() => {
    const modified = roles
      .filter((r) => {
        const edited = activeText(r) !== r.printName;
        const opt = chosenOption[r.id];
        return edited || (opt !== undefined && opt !== 1) || Object.hasOwn(queuedMap, r.id);
      })
      .map((r) => ({
        id: r.id,
        deckRank: r.deckRank,
        powers: r.powers,
        originalPrintName: r.printName,
        selectedOptionNumber: chosenOption[r.id] ?? 1,
        selectedPrintName: activeText(r),
        queuedForPunchUp: isQueued(r),
      }));
    return JSON.stringify(
      {
        exportedAt: new Date().toISOString(),
        totalRoles: roles.length,
        queuedCount: counts.queued,
        modifiedCount: modified.length,
        changes: modified,
      },
      null,
      2,
    );
  });

  async function copyExport() {
    try {
      await navigator.clipboard.writeText(exportPayload);
      copied = true;
      setTimeout(() => (copied = false), 2000);
    } catch {
      copied = false;
    }
  }

  const filterChips: { key: FilterKey; label: string }[] = [
    { key: 'all', label: 'All 120' },
    { key: 'writers_room', label: "Writers' Room" },
    { key: 'queued', label: 'Queued' },
    { key: 'votes4', label: '4/4 Consensus' },
    { key: 'votes3', label: '3/4 Votes' },
    { key: 'newly_surfaced', label: 'Newly Surfaced' },
    { key: 'vindicated', label: 'Clinic 18 Vindicated' },
    { key: 'top_classic', label: 'Top Classics' },
  ];
</script>

<div class="role-studio">
  <header class="page-head">
    <div class="head-top">
      <div class="head-title-wrap">
        <h1 class="page-title">Role Explorer (120)</h1>
        {#if writersRoomMap.size > 0}
          <span class="mark-tag mark-tag-select">
            Writers' Room ({writersRoomMap.size})
            {#if writersRoomSummary?.full120ObjectiveBefore !== undefined && writersRoomSummary?.full120ObjectiveAfter !== undefined}
              · J(D) {writersRoomSummary.full120ObjectiveBefore.toFixed(1)} → {writersRoomSummary.full120ObjectiveAfter.toFixed(1)}
            {:else if writersRoomSummary?.meanOriginalComposite100 !== undefined && writersRoomSummary?.meanTopFinalistComposite100 !== undefined}
              · {writersRoomSummary.meanOriginalComposite100.toFixed(1)} → {writersRoomSummary.meanTopFinalistComposite100.toFixed(1)}
            {/if}
          </span>
        {/if}
      </div>
      <div class="head-actions">
        <button
          type="button"
          class={{ btn: true, 'btn-active': microRound === 1 }}
          onclick={() => (microRound = microRound === 1 ? 0 : 1)}
        >
          {microRound === 1 ? 'Micro-round: ON' : 'Sharp corners'}
        </button>
        <button type="button" class="btn btn-active" onclick={() => (exportOpen = true)}>
          <Download size={13} strokeWidth={1.8} />
          <span>Export JSON</span>
        </button>
      </div>
    </div>
  </header>

  <section class="plate controls-bar" aria-label="Role filters and sorting">
    <div class="chip-row">
      {#each filterChips as fc (fc.key)}
        <button
          type="button"
          class={{ btn: true, 'btn-active': filter === fc.key }}
          onclick={() => (filter = fc.key)}
        >
          <span>{fc.label}</span>
          <span class="mono chip-count">{counts[fc.key]}</span>
        </button>
      {/each}
    </div>

    <div class="tool-row">
      <label class="search-box">
        <Search size={13} strokeWidth={1.8} />
        <input
          id="role-explorer-search"
          name="roleSearch"
          type="search"
          bind:value={query}
          placeholder="Search id, role copy, or power…"
        />
      </label>

      <select id="role-sort" name="roleSort" class="sel" aria-label="Sort roles" bind:value={sort}>
        <option value="weakest">Weakest first (#120 → #1)</option>
        <option value="strongest">Strongest first (#1 → #120)</option>
        <option value="grok_low">Grok 4.7 lowest</option>
        <option value="fable_low">Fable 5.2 lowest</option>
        <option value="punch_low">Lowest phrasing punch</option>
        <option value="id">Canonical ID</option>
      </select>

      <div class="seg-toggle" role="group" aria-label="View mode">
        <button type="button" class={{ 'seg-opt': true, 'is-on': viewMode === 'grid' }} onclick={() => (viewMode = 'grid')}>
          Cards
        </button>
        <button type="button" class={{ 'seg-opt': true, 'is-on': viewMode === 'table' }} onclick={() => (viewMode = 'table')}>
          Table
        </button>
        {#if setGradient}
          <button
            type="button"
            class={{ 'seg-opt': true, 'is-on': viewMode === 'gradient' }}
            onclick={() => (viewMode = 'gradient')}
          >
            Set Gradient
          </button>
        {/if}
      </div>

      <span class="mono shown-meta">{filtered.length} / {roles.length} shown</span>
    </div>
  </section>

  {#if viewMode === 'gradient' && setGradient}
    {@const initB = setGradient.initialBreakdown}
    {@const optB = setGradient.optimizedBreakdown}
    {@const frontier = setGradient.inducedNextWaveFrontierTop15 ?? []}
    {@const klAxes = Object.keys(initB?.klByAxis ?? {})}
    <section class="gradient-stack">
      {#if initB && optB}
        <div class="plate grad-summary">
          <div class="grad-kpi">
            <span class="eyebrow">Full-120 Objective J(D)</span>
            <strong class="mono">
              {initB.totalObjective100.toFixed(2)} → {optB.totalObjective100.toFixed(2)}
              <span class="delta-pos">(+{(optB.totalObjective100 - initB.totalObjective100).toFixed(2)})</span>
            </strong>
          </div>
          <div class="grad-kpi">
            <span class="eyebrow">5-Axis KL Penalty</span>
            <strong class="mono">
              {initB.klPenaltyTotal.toFixed(2)} → {optB.klPenaltyTotal.toFixed(2)}
              <span class="delta-pos">(-{Math.round(((initB.klPenaltyTotal - optB.klPenaltyTotal) / Math.max(0.0001, initB.klPenaltyTotal)) * 100)}%)</span>
            </strong>
          </div>
          <div class="grad-kpi">
            <span class="eyebrow">Stem Collisions</span>
            <strong class="mono">
              {initB.collisionPenaltyTotal.toFixed(2)} → {optB.collisionPenaltyTotal.toFixed(2)}
            </strong>
          </div>
          <div class="grad-kpi">
            <span class="eyebrow">Inhabitable Human Winners</span>
            <strong class="mono">
              {writersRoomSummary?.inhabitableHumanWinnersOutOf32 ?? 32} / {writersRoomSummary?.queuedCardsProcessed ?? 32}
            </strong>
          </div>
          <div class="grad-kpi">
            <span class="eyebrow">Min Finalist Clearance</span>
            <strong class="mono">{(writersRoomSummary?.minFinalistClearanceMm ?? 2.34).toFixed(2)}mm</strong>
          </div>
        </div>

        <section class="plate tbl-scroll">
          <div class="grad-head">
            <h2 class="grad-title">#01 · 5-Axis Portfolio Calibration (KL Divergence Before → After)</h2>
          </div>
          <table class="ledger">
            <thead>
              <tr>
                <th>Axis</th>
                <th class="num">KL Before</th>
                <th class="num">KL After</th>
                <th class="num">Reduction</th>
                <th>Top Categories (After vs Target Prior)</th>
              </tr>
            </thead>
            <tbody>
              {#each klAxes as axis (axis)}
                {@const kl0 = initB.klByAxis[axis] ?? 0}
                {@const kl1 = optB.klByAxis[axis] ?? 0}
                {@const pct = kl0 > 0 ? Math.round(((kl0 - kl1) / kl0) * 100) : 0}
                {@const distAfter = optB.empiricalDistributions?.[axis] ?? {}}
                {@const prior = setGradient.priors?.[axis] ?? {}}
                {@const topCats = Object.entries(distAfter)
                  .sort((a, b) => b[1] - a[1])
                  .slice(0, 4)}
                <tr>
                  <td><strong>{formatSlug(axis)}</strong></td>
                  <td class="num mono">{kl0.toFixed(4)}</td>
                  <td class="num mono"><strong>{kl1.toFixed(4)}</strong></td>
                  <td class="num mono"><span class="delta-pos">-{pct}%</span></td>
                  <td class="mono cat-summary">
                    {#each topCats as [cat, share], idx (cat)}
                      {idx > 0 ? ' · ' : ''}{formatSlug(cat)} {(share * 100).toFixed(0)}% (prior {((prior[cat] ?? 0) * 100).toFixed(0)}%)
                    {/each}
                  </td>
                </tr>
              {/each}
            </tbody>
          </table>
        </section>
      {/if}

      {#if frontier.length > 0}
        <section class="plate tbl-scroll">
          <div class="grad-head">
            <h2 class="grad-title">#02 · Induced Next-Wave Frontier (Top 15 Residual Cards After Wave 1)</h2>
          </div>
          <table class="ledger">
            <thead>
              <tr>
                <th class="num">#</th>
                <th>Card</th>
                <th>Current Role</th>
                <th>Powers</th>
                <th class="num">ΔJ Before</th>
                <th class="num">ΔJ After</th>
                <th class="num">Shift</th>
                <th>Reason for Shift</th>
              </tr>
            </thead>
            <tbody>
              {#each frontier as row, idx (row.cardId)}
                <tr class="row-link" onclick={() => inspectCardFromFrontier(row.cardId)}>
                  <td class="num mono">{idx + 1}</td>
                  <td class="mono nowrap"><strong>{row.cardId}</strong></td>
                  <td><strong>{row.flatName}</strong></td>
                  <td>
                    <span class="pows-inline">
                      {#each row.powers as p (p)}
                        <span class="pow-cell">
                          <i class="power-swatch" style:background={POWER_HUES[p] ?? '#ccc'}></i>
                          <span class="mono">{p}</span>
                        </span>
                      {/each}
                    </span>
                  </td>
                  <td class="num mono">{row.marginalDeckContributionBeforePts.toFixed(1)}</td>
                  <td class="num mono"><strong>{row.marginalDeckContributionAfterPts.toFixed(1)}</strong></td>
                  <td class="num mono">{row.shiftPts >= 0 ? '+' : ''}{row.shiftPts.toFixed(1)}</td>
                  <td class="reason-cell">{row.reasonForShift}</td>
                </tr>
              {/each}
            </tbody>
          </table>
        </section>
      {/if}
    </section>
  {:else if viewMode === 'table'}
    <section class="plate tbl-scroll">
      <table class="ledger">
        <thead>
          <tr>
            <th class="num">#</th>
            <th>ID</th>
            <th>Active Role Copy</th>
            <th>Powers</th>
            <th>Tier</th>
            <th class="num">Comp</th>
            <th class="num">Grok</th>
            <th class="num">Fable</th>
            <th class="num">Astra</th>
            <th class="num">Carbon</th>
            <th class="num">Dec2</th>
            <th class="num">Punch</th>
            <th class="num">Appeal</th>
            <th class="num">Votes</th>
            <th class="num">Clr</th>
          </tr>
        </thead>
        <tbody>
          {#each filtered as r (r.id)}
            {@const currentOpt = activeOption(r)}
            <tr>
              <td class="num mono">{r.deckRank}</td>
              <td class="mono">{r.id}</td>
              <td><strong>{activeText(r).replaceAll('\n', ' ')}</strong></td>
              <td>
                <span class="pows-inline">
                  {#each r.powers as p (p)}
                    <span class="pow-cell">
                      <i class="power-swatch" style:background={POWER_HUES[p] ?? '#ccc'}></i>
                      <span class="mono">{p}</span>
                    </span>
                  {/each}
                </span>
              </td>
              <td class="mono">{TIER_LABEL[r.tier] ?? r.tier}</td>
              <td class="num"><strong>{(currentOpt?.composite100 ?? r.deckComposite100).toFixed(1)}</strong></td>
              <td class="num">{(currentOpt?.raw10?.grok ?? r.raw10.grok).toFixed(1)}</td>
              <td class="num">{(currentOpt?.raw10?.fable ?? r.raw10.fable).toFixed(1)}</td>
              <td class="num">{(currentOpt?.raw10?.astra ?? r.raw10.astra).toFixed(1)}</td>
              <td class="num">{(currentOpt?.raw10?.carbon ?? r.raw10.carbon).toFixed(1)}</td>
              <td class="num">{(currentOpt?.raw10?.decision2 ?? r.raw10.decision2).toFixed(1)}</td>
              <td class="num">{(currentOpt?.meanPunch10 ?? r.meanPunch10).toFixed(1)}</td>
              <td class="num">{(currentOpt?.meanAppeal10 ?? r.meanAppeal10).toFixed(1)}</td>
              <td class="num">{r.iterateVotesOutOf4}/4</td>
              <td class="num">{(currentOpt?.minClearanceMm ?? r.minClearanceMm).toFixed(2)}mm</td>
            </tr>
          {/each}
        </tbody>
      </table>
    </section>
  {:else}
    <div class="role-grid">
      {#each filtered as r (r.id)}
        {@const wr = writersRoomMap.get(r.id)}
        {@const liveText = activeText(r)}
        {@const queued = isQueued(r)}
        {@const selectedOpt = chosenOption[r.id] ?? 1}
        {@const currentOpt = activeOption(r)}
        {@const activeRaw = {
          grok: currentOpt?.raw10?.grok ?? r.raw10.grok,
          fable: currentOpt?.raw10?.fable ?? r.raw10.fable,
          astra: currentOpt?.raw10?.astra ?? r.raw10.astra,
          carbon: currentOpt?.raw10?.carbon ?? r.raw10.carbon,
          decision2: currentOpt?.raw10?.decision2 ?? r.raw10.decision2,
        }}
        {@const activePunch = currentOpt?.meanPunch10 ?? r.meanPunch10}
        {@const activeAppeal = currentOpt?.meanAppeal10 ?? r.meanAppeal10}
        {@const activeComp = currentOpt?.composite100 ?? r.deckComposite100}
        {@const activeClr = currentOpt?.minClearanceMm ?? r.minClearanceMm}
        {@const activeDelta = currentOpt && !currentOpt.isOriginal ? currentOpt.deltaVsOriginal100 : undefined}
        {@const activeNotes = currentOpt?.notes ?? r.notes}
        <article class={{ plate: true, 'role-card': true, 'is-queued': queued }}>
          <header class="rc-head">
            <div class="rc-id-row">
              <span class="mono rc-rank">#{r.deckRank}</span>
              <span class="mono rc-id">{r.id}</span>
              <span class="mark-tag">{TIER_LABEL[r.tier] ?? r.tier}</span>
              {#if r.iterateVotesOutOf4 >= 2}
                <span class="mark-tag mark-tag-caution">{r.iterateVotesOutOf4}/4 iterate</span>
              {/if}
              {#if r.wasInInitial18Clinic}
                <span class="mark-tag mark-tag-select">clinic 18</span>
              {/if}
            </div>
            <label class="queue-toggle">
              <input
                id="queue-{r.id}"
                name="queue-{r.id}"
                type="checkbox"
                checked={queued}
                onchange={() => toggleQueue(r)}
              />
              <span>Queue</span>
            </label>
          </header>

          <div class="rc-body">
            <div class="rc-svg-col">
              <div class="svg-frame">
                <CardN
                  roleText={liveText}
                  powers={r.powers}
                  clipId="role-{r.id}"
                  microRoundScale={microRound}
                />
              </div>
              <div class="svg-meta mono">
                <span>Clr <strong>{activeClr.toFixed(2)}mm</strong></span>
                <span>
                  Comp <strong>{activeComp.toFixed(1)}</strong>
                  {#if activeDelta !== undefined}
                    <span class="delta-pos">({activeDelta >= 0 ? '+' : ''}{activeDelta.toFixed(1)})</span>
                  {/if}
                </span>
              </div>
            </div>

            <div class="rc-info-col">
              <div class="score-grid mono">
                <div><span class="eyebrow">Grok</span><strong>{activeRaw.grok.toFixed(1)}</strong></div>
                <div><span class="eyebrow">Fable</span><strong>{activeRaw.fable.toFixed(1)}</strong></div>
                <div><span class="eyebrow">Astra</span><strong>{activeRaw.astra.toFixed(1)}</strong></div>
                <div><span class="eyebrow">Carbon</span><strong>{activeRaw.carbon.toFixed(1)}</strong></div>
                <div><span class="eyebrow">Dec2</span><strong>{activeRaw.decision2.toFixed(1)}</strong></div>
                <div><span class="eyebrow">Punch</span><strong>{activePunch.toFixed(1)}</strong></div>
                <div><span class="eyebrow">Appeal</span><strong>{activeAppeal.toFixed(1)}</strong></div>
              </div>

              {#if wr && wr.options.length > 0}
                <div class="opt-picker">
                  <span class="eyebrow">Writers' Room Options (Option 1 = Original · Option 2 = Coordinate-Ascent Optimal)</span>
                  <div class="opt-list">
                    {#each wr.options as opt (opt.optionNumber)}
                      <button
                        type="button"
                        class={{ 'opt-btn': true, 'is-sel': selectedOpt === opt.optionNumber }}
                        onclick={() => selectOption(r, opt)}
                      >
                        <span class="mono opt-num">#{opt.optionNumber}</span>
                        <span class="opt-copy">
                          <span class="opt-title-line">
                            <strong>{opt.flatName}</strong>
                            {#if opt.isCoordinateAscentOptimal}
                              <span class="opt-pill mono">Optimal</span>
                            {/if}
                          </span>
                          {#if opt.isOriginal}
                            <span class="opt-meta mono">
                              Original · {opt.composite100?.toFixed(1) ?? r.deckComposite100.toFixed(1)} · {(opt.minClearanceMm ?? r.minClearanceMm).toFixed(2)}mm
                              {#if opt.inhabitableAgency10 !== undefined} · agency {opt.inhabitableAgency10.toFixed(1)}{/if}
                            </span>
                          {:else if opt.composite100 !== undefined}
                            <span class="opt-meta mono">
                              {opt.composite100.toFixed(1)}
                              {#if opt.marginalDeckGainPts !== undefined}
                                · ΔJ {opt.marginalDeckGainPts >= 0 ? '+' : ''}{opt.marginalDeckGainPts.toFixed(1)}
                              {:else if opt.deltaVsOriginal100 !== undefined}
                                ({opt.deltaVsOriginal100 >= 0 ? '+' : ''}{opt.deltaVsOriginal100.toFixed(1)})
                              {/if}
                              {#if opt.minClearanceMm !== undefined} · {opt.minClearanceMm.toFixed(2)}mm{/if}
                              {#if opt.inhabitableAgency10 !== undefined} · agency {opt.inhabitableAgency10.toFixed(1)}{/if}
                              {#if opt.worldLayer} · {formatSlug(opt.worldLayer)}{/if}
                              {#if opt.humanDomain} · {formatSlug(opt.humanDomain)}{/if}
                              {#if opt.authorModel} · {opt.authorModel}{/if}
                            </span>
                          {/if}
                        </span>
                      </button>
                    {/each}
                  </div>
                </div>
              {/if}

              <label class="editor-box">
                <span class="eyebrow">Live Card_N Role Hex copy (\n for line breaks)</span>
                <textarea
                  id="copy-{r.id}"
                  name="copy-{r.id}"
                  rows="3"
                  value={liveText}
                  oninput={(e) => updateCustomText(r.id, (e.currentTarget as HTMLTextAreaElement).value)}
                ></textarea>
              </label>

              <div class="notes-list">
                {#if activeNotes.grok}
                  <p><strong>Grok 4.7:</strong> {activeNotes.grok}</p>
                {/if}
                {#if activeNotes.fable}
                  <p><strong>Fable 5.2:</strong> {activeNotes.fable}</p>
                {/if}
                {#if activeNotes.astra}
                  <p><strong>Astra 6.3:</strong> {activeNotes.astra}</p>
                {/if}
                {#if activeNotes.carbon}
                  <p><strong>Carbon:</strong> {activeNotes.carbon}</p>
                {/if}
              </div>
            </div>
          </div>
        </article>
      {/each}
    </div>
  {/if}
</div>

<Dialog.Root bind:open={exportOpen}>
  <Dialog.Portal>
    <Dialog.Overlay class="ll-overlay" />
    <Dialog.Content class="ll-dialog">
      <header class="dlg-head">
        <div>
          <span class="eyebrow">Role Explorer Export</span>
          <Dialog.Title class="dlg-title">Role edits &amp; punch-up queue JSON</Dialog.Title>
        </div>
        <Dialog.Close class="btn btn-quiet" aria-label="Close export dialog">
          <X size={15} />
        </Dialog.Close>
      </header>
      <div class="dlg-actions">
        <button type="button" class="btn btn-active" onclick={copyExport}>
          {#if copied}
            <Check size={13} />
            <span>Copied to clipboard</span>
          {:else}
            <Copy size={13} />
            <span>Copy JSON</span>
          {/if}
        </button>
      </div>
      <pre class="export-pre mono">{exportPayload}</pre>
    </Dialog.Content>
  </Dialog.Portal>
</Dialog.Root>

<style>
  .role-studio {
    display: grid;
    gap: 14px;
  }

  .page-head {
    padding-bottom: 10px;
    border-bottom: 1px solid var(--border-strong);
  }

  .head-top {
    display: flex;
    align-items: flex-end;
    justify-content: space-between;
    gap: 16px;
    flex-wrap: wrap;
  }

  .head-title-wrap {
    display: flex;
    align-items: center;
    gap: 10px;
    flex-wrap: wrap;
  }

  .page-title {
    font-size: 21px;
    font-weight: 600;
    letter-spacing: -0.02em;
  }

  .head-actions {
    display: flex;
    gap: 6px;
  }

  .controls-bar {
    padding: 12px 14px;
    display: grid;
    gap: 10px;
    position: sticky;
    top: 0;
    z-index: 20;
  }

  .chip-row,
  .tool-row {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-wrap: wrap;
  }

  .chip-count {
    opacity: 0.72;
    font-size: 10.5px;
  }

  .search-box {
    display: inline-flex;
    align-items: center;
    gap: 7px;
    padding: 4px 9px;
    border: 1px solid var(--border-strong);
    border-radius: var(--radius);
    background: var(--surface);
    min-width: 0;
    width: 100%;
    flex: 1 1 200px;
    max-width: 400px;
  }

  .search-box input {
    border: 0;
    background: transparent;
    width: 100%;
    font-size: 12.5px;
    outline: none;
  }

  .sel {
    padding: 5px 8px;
    border: 1px solid var(--border-strong);
    border-radius: var(--radius);
    background: var(--surface);
    font-size: 12px;
  }

  .seg-toggle {
    display: inline-flex;
    border: 1px solid var(--border-strong);
    border-radius: var(--radius);
    overflow: hidden;
  }

  .seg-opt {
    padding: 5px 10px;
    border: 0;
    background: var(--surface);
    font-size: 12px;
    cursor: pointer;
  }

  .seg-opt + .seg-opt {
    border-left: 1px solid var(--border-strong);
  }

  .seg-opt.is-on {
    background: var(--accent-select);
    color: var(--surface);
  }

  .shown-meta {
    margin-left: auto;
    font-size: 11px;
    color: var(--ink-muted);
  }

  .role-grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(min(100%, 480px), 1fr));
    gap: 14px;
  }

  .role-card {
    display: grid;
    overflow: hidden;
  }

  .role-card.is-queued {
    border-color: var(--accent-caution);
  }

  .rc-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    padding: 9px 14px;
    border-bottom: 1px solid var(--border-subtle);
    background: var(--surface-soft);
  }

  .rc-id-row {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-wrap: wrap;
  }

  .rc-rank {
    font-weight: 700;
    font-size: 12.5px;
  }

  .rc-id {
    font-size: 11px;
    color: var(--ink-muted);
  }

  .queue-toggle {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    font-size: 11.5px;
    font-weight: 500;
    cursor: pointer;
  }

  .rc-body {
    display: grid;
    grid-template-columns: 204px minmax(0, 1fr);
    gap: 14px;
    padding: 14px;
    align-items: start;
  }

  .rc-svg-col {
    display: grid;
    gap: 6px;
  }

  .svg-frame {
    background: var(--board-bg);
    border: 1px solid var(--border-subtle);
    padding: 8px;
    border-radius: var(--radius);
  }

  .svg-meta {
    display: flex;
    justify-content: space-between;
    font-size: 11px;
    color: var(--ink-muted);
  }

  .delta-pos {
    color: var(--accent-best);
    font-weight: 600;
  }

  .rc-info-col {
    display: grid;
    gap: 10px;
    min-width: 0;
  }

  .score-grid {
    display: grid;
    grid-template-columns: repeat(7, minmax(0, 1fr));
    border: 1px solid var(--border-subtle);
    background: var(--surface-soft);
  }

  .score-grid div {
    display: grid;
    justify-items: center;
    padding: 4px 2px;
    border-right: 1px solid var(--border-subtle);
    font-size: 12px;
  }

  .score-grid div:last-child {
    border-right: 0;
  }

  .opt-picker {
    display: grid;
    gap: 5px;
  }

  .opt-list {
    display: grid;
    gap: 4px;
  }

  .opt-btn {
    display: flex;
    align-items: flex-start;
    gap: 8px;
    padding: 6px 8px;
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius);
    background: var(--surface);
    text-align: left;
    cursor: pointer;
  }

  .opt-btn:hover {
    border-color: var(--border-strong);
    background: var(--surface-soft);
  }

  .opt-btn.is-sel {
    border-color: var(--accent-select);
    background: var(--accent-select-soft);
  }

  .opt-num {
    font-weight: 700;
    font-size: 11px;
    color: var(--ink-muted);
  }

  .opt-copy {
    display: grid;
    gap: 2px;
    font-size: 12px;
  }

  .opt-title-line {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-wrap: wrap;
  }

  .opt-pill {
    font-size: 9.5px;
    font-weight: 700;
    text-transform: uppercase;
    letter-spacing: 0.04em;
    color: var(--accent-best);
    border: 1px solid var(--accent-best);
    padding: 0 5px;
    border-radius: 2px;
    line-height: 1.45;
  }

  .gradient-stack {
    display: grid;
    gap: 16px;
  }

  .grad-summary {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(170px, 1fr));
    gap: 12px;
    padding: 14px 16px;
  }

  .grad-kpi {
    display: grid;
    gap: 3px;
  }

  .grad-kpi strong {
    font-size: 14px;
  }

  .grad-head {
    padding: 12px 16px 8px;
    border-bottom: 1px solid var(--border-subtle);
  }

  .grad-title {
    margin: 0;
    font-size: 14px;
    font-weight: 600;
  }

  .cat-summary {
    font-size: 11px;
    color: var(--ink-muted);
  }

  .row-link {
    cursor: pointer;
  }

  .row-link:hover td {
    background: var(--surface-soft);
  }

  .reason-cell {
    font-size: 11.5px;
    color: var(--ink-muted);
  }

  .nowrap {
    white-space: nowrap;
  }

  .opt-meta {
    font-size: 10.5px;
    color: var(--ink-muted);
  }

  .editor-box {
    display: grid;
    gap: 4px;
  }

  .editor-box textarea {
    width: 100%;
    padding: 6px 8px;
    border: 1px solid var(--border-strong);
    border-radius: var(--radius);
    font-family: var(--font-mono);
    font-size: 11.5px;
    line-height: 1.35;
    resize: vertical;
  }

  .notes-list {
    display: grid;
    gap: 4px;
    font-size: 11.5px;
    line-height: 1.4;
    color: var(--ink-muted);
  }

  .notes-list strong {
    color: var(--ink-primary);
  }

  .tbl-scroll {
    overflow-x: auto;
  }

  .pow-cell {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    font-size: 11.5px;
  }

  .pows-inline {
    display: inline-flex;
    gap: 10px;
  }

  .dlg-head {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: 12px;
    padding-bottom: 10px;
    border-bottom: 1px solid var(--border-strong);
  }

  .dlg-head :global(.dlg-title) {
    font-size: 18px;
    font-weight: 600;
  }

  .dlg-actions {
    padding: 10px 0;
  }

  .export-pre {
    margin: 0;
    padding: 12px;
    background: var(--surface-soft);
    border: 1px solid var(--border-subtle);
    font-size: 11px;
    max-height: 440px;
    overflow: auto;
  }

  @media (max-width: 900px) {
    .controls-bar {
      position: static;
    }
  }

  @media (max-width: 680px) {
    .role-grid {
      grid-template-columns: 1fr;
    }
    .rc-body {
      grid-template-columns: 1fr;
    }
    .score-grid {
      grid-template-columns: repeat(4, 1fr);
    }
    .shown-meta {
      margin-left: 0;
      width: 100%;
    }
  }
</style>
