<script lang="ts">
  import { Dialog } from 'bits-ui';
  import { Download, Copy, Check, X, RotateCcw } from '@lucide/svelte';
  import CardN from '$lib/components/CardN.svelte';
  import CornerPentagon from '$lib/components/CornerPentagon.svelte';
  import PlateHeader from '$lib/components/PlateHeader.svelte';
  import SimsSubnav from '$lib/components/SimsSubnav.svelte';
  import {
    CANONICAL_POWER_META,
    EIGHT_SHOWCASE_PAIRS,
    HUE_PAIRED_ORDER,
  } from '$lib/domain/cardTheme';
  import type { PageData } from './$types';

  let { data }: { data: PageData } = $props();

  interface IconCandidate {
    id: string;
    power: string;
    authorModel: string;
    slot: number;
    register: string;
    title: string;
    metaphor: string;
    svgPathD: string;
    balancedSvgPathD?: string;
    totalScore100: number;
    rankWithinPower: number;
    printPhysics?: { inkCoverageRatio?: number };
    opticalBalance?: { balancedOpticalMass?: number; p90InkDepth?: number; solidityDiagnosis?: string };
    empiricalPlayerModel?: { empiricalPlayerScore100?: number };
    decisionEval?: { meanTruePowerPosterior?: number; top1Power120?: string };
    astraJury?: { compositeRaw10?: number };
    fableJury?: { compositeRaw10?: number };
    carbonJury?: { compositeRaw10?: number };
  }

  interface RankedSet {
    setId: string;
    name: string;
    strategyTag: string;
    description: string;
    rank: number;
    iconsByPower: Record<string, string>;
    totalSetScore100?: number;
    meanIconScore100?: number;
    maxPairwiseRotationalIou?: number;
    meanEmpiricalPlayerScore100?: number;
    balancedOpticalMassCv?: number;
  }

  const candidates = $derived(((data.permutations?.candidates ?? []) as IconCandidate[]));
  const rankedSets = $derived(((data.permutations?.rankedSets ?? []) as RankedSet[]));
  const mikeWorking = $derived(
    ((data.permutations?.mikeWorkingSelection ?? {}) as Record<string, string>),
  );

  const candidateById = $derived(new Map(candidates.map((c) => [c.id, c])));
  const candidatesByPower = $derived.by(() => {
    const map = new Map<string, IconCandidate[]>();
    for (const p of HUE_PAIRED_ORDER) map.set(p, []);
    for (const c of candidates) {
      const list = map.get(c.power);
      if (list) list.push(c);
    }
    for (const list of map.values()) {
      list.sort((a, b) => a.rankWithinPower - b.rankWithinPower);
    }
    return map;
  });

  const STORAGE_KEY = 'lllab-icon-explorer-state-v1';

  let activePower = $state<string>('lust');
  let activeSetId = $state<string>('LOCKED_CANONICAL');
  let selectedByPower = $state<Record<string, string>>({});
  let microRound = $state<number>(1);
  let useBalancedPath = $state<boolean>(true);
  let exportOpen = $state(false);
  let copied = $state(false);
  let initialized = $state(false);

  $effect(() => {
    if (initialized || typeof window === 'undefined') return;
    initialized = true;
    try {
      const raw = localStorage.getItem(STORAGE_KEY);
      if (raw) {
        const parsed = JSON.parse(raw) as {
          activeSetId?: string;
          selectedByPower?: Record<string, string>;
        };
        if (parsed.activeSetId) activeSetId = parsed.activeSetId;
        if (parsed.selectedByPower) selectedByPower = parsed.selectedByPower;
      }
    } catch {
      // Ignore corrupt storage.
    }
  });

  $effect(() => {
    if (!initialized || typeof window === 'undefined') return;
    try {
      localStorage.setItem(
        STORAGE_KEY,
        JSON.stringify({ activeSetId, selectedByPower }),
      );
    } catch {
      // Ignore quota errors.
    }
  });

  function resolveIconPath(power: string): string {
    const cid = selectedByPower[power];
    if (cid) {
      const cand = candidateById.get(cid);
      if (cand) {
        return useBalancedPath && cand.balancedSvgPathD ? cand.balancedSvgPathD : cand.svgPathD;
      }
    }
    return CANONICAL_POWER_META[power]?.iconPath ?? '';
  }

  const iconOverrides = $derived.by(() => {
    const out: Record<string, string> = {};
    for (const p of HUE_PAIRED_ORDER) {
      out[p] = resolveIconPath(p);
    }
    return out;
  });

  function applySet(setId: string, icons: Record<string, string>) {
    activeSetId = setId;
    selectedByPower = { ...icons };
  }

  function resetToLockedCanonical() {
    activeSetId = 'LOCKED_CANONICAL';
    selectedByPower = {};
  }

  function pickCandidate(cand: IconCandidate) {
    activeSetId = 'CUSTOM';
    selectedByPower = { ...selectedByPower, [cand.power]: cand.id };
  }

  const activeCandidates = $derived(candidatesByPower.get(activePower) ?? []);
  const activeSelectedId = $derived(selectedByPower[activePower] ?? null);
  const activeMeta = $derived(CANONICAL_POWER_META[activePower]);

  const exportPayload = $derived.by(() => {
    const icons: Record<string, { candidateId: string; title: string; svgPathD: string }> = {};
    for (const p of HUE_PAIRED_ORDER) {
      const cid = selectedByPower[p];
      const cand = cid ? candidateById.get(cid) : undefined;
      icons[p] = {
        candidateId: cand?.id ?? `locked_canonical_${p}`,
        title: cand?.title ?? `Locked r=0.022 canonical ${p}`,
        svgPathD: resolveIconPath(p),
      };
    }
    return JSON.stringify(
      {
        exportedAt: new Date().toISOString(),
        preset: activeSetId,
        microRoundScale: microRound,
        useBalancedPath,
        icons,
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
</script>

<div class="icon-studio">
  <header class="page-head">
    <div class="head-top">
      <div>
        <span class="eyebrow">
          Card_N 16-Power Icon Studio · {candidates.length} vetted glyphs · {rankedSets.length} ranked sets · Locked r=0.022 baseline
        </span>
        <h1 class="page-title">4×4 hue-paired pentagon matrix &amp; live 8-card spread</h1>
      </div>
      <div class="head-actions">
        <button
          type="button"
          class={{ btn: true, 'btn-active': microRound === 1 }}
          onclick={() => (microRound = microRound === 1 ? 0 : 1)}
        >
          {microRound === 1 ? 'Micro-round: ON' : 'Sharp corners'}
        </button>
        <button
          type="button"
          class={{ btn: true, 'btn-active': useBalancedPath }}
          onclick={() => (useBalancedPath = !useBalancedPath)}
        >
          {useBalancedPath ? 'Iso-balanced paths' : 'Raw paths'}
        </button>
        <button type="button" class="btn" onclick={resetToLockedCanonical}>
          <RotateCcw size={12} />
          <span>Locked r=0.022</span>
        </button>
        <button type="button" class="btn btn-active" onclick={() => (exportOpen = true)}>
          <Download size={13} />
          <span>Export JSON</span>
        </button>
      </div>
    </div>
  </header>

  <SimsSubnav />

  <section class="plate preset-bar" aria-label="16-icon set presets">
    <div class="preset-head">
      <span class="eyebrow">Preset Sets (updates both 4×4 matrix &amp; 8-card spread live)</span>
      <span class="mono active-set">Active: <strong>{activeSetId}</strong></span>
    </div>
    <div class="preset-strip">
      <button
        type="button"
        class={{ 'preset-btn': true, 'is-active': activeSetId === 'LOCKED_CANONICAL' }}
        onclick={resetToLockedCanonical}
      >
        <strong>Locked Production r=0.022</strong>
        <span class="mono">canonical-theme.json</span>
      </button>
      {#if Object.keys(mikeWorking).length > 0}
        <button
          type="button"
          class={{ 'preset-btn': true, 'is-active': activeSetId === 'MIKE_WORKING' }}
          onclick={() => applySet('MIKE_WORKING', mikeWorking)}
        >
          <strong>Mike's Working 16</strong>
          <span class="mono">v8 working selection</span>
        </button>
      {/if}
      {#each rankedSets as rs (rs.setId)}
        <button
          type="button"
          class={{ 'preset-btn': true, 'is-active': activeSetId === rs.setId }}
          onclick={() => applySet(rs.setId, rs.iconsByPower)}
          title={rs.description}
        >
          <strong>#{rs.rank} {rs.strategyTag}</strong>
          <span class="mono">
            {rs.totalSetScore100 !== undefined ? rs.totalSetScore100.toFixed(1) : '—'}
            {#if rs.maxPairwiseRotationalIou !== undefined} · IoU {rs.maxPairwiseRotationalIou.toFixed(2)}{/if}
          </span>
        </button>
      {/each}
    </div>
  </section>

  <div class="main-split">
    <section class="plate">
      <PlateHeader
        figure="FIG. 01 · 4×4 Hue-Paired Card_N Corner Pentagons"
        title="Matching OKLCH hues side-by-side at exact 120° geometry"
        caption="Click any corner pentagon to inspect and swap all candidate glyphs for that power"
      />
      <div class="pent-grid">
        {#each HUE_PAIRED_ORDER as power (power)}
          {@const meta = CANONICAL_POWER_META[power]}
          {@const isActive = activePower === power}
          {@const swapped = selectedByPower[power]}
          <button
            type="button"
            class={{ 'pent-cell': true, 'is-active': isActive }}
            onclick={() => (activePower = power)}
          >
            <div class="pent-svg-wrap">
              <CornerPentagon
                {power}
                iconPath={iconOverrides[power]}
                microRoundScale={microRound}
                selected={isActive}
              />
            </div>
            <div class="pent-meta mono">
              <span>{meta?.hueDeg}° {meta?.tone}</span>
              <span class="swapped-id">{swapped ? swapped.split('__').slice(1).join('_') : 'locked'}</span>
            </div>
          </button>
        {/each}
      </div>
    </section>

    <section class="plate">
      <PlateHeader
        figure="FIG. 02 · Live 8-Card Full-16-Power Spread"
        title="All 16 powers rendered inside full micro-rounded Card_N geometry"
        caption="Paired symmetrically by OKLCH hue family · mirrors live icon swaps and corner-fillet toggle"
      />
      <div class="spread-grid">
        {#each EIGHT_SHOWCASE_PAIRS as pair, idx (idx)}
          <div class="spread-card">
            <CardN
              roleText={`${CANONICAL_POWER_META[pair[0]]?.displayName ?? pair[0]}\n&\n${CANONICAL_POWER_META[pair[1]]?.displayName ?? pair[1]}`}
              powers={pair}
              clipId="spread-{idx}"
              microRoundScale={microRound}
              {iconOverrides}
            />
          </div>
        {/each}
      </div>
    </section>
  </div>

  <section class="plate">
    <PlateHeader
      figure="FIG. 03 · Per-Power Candidate Drawer ({activeMeta?.displayName.toUpperCase() ?? activePower})"
      title="{activeCandidates.length} vetted glyphs for {activeMeta?.displayName ?? activePower} — click to swap live"
      caption="Blurb: {activeMeta?.blurb ?? ''} · Ranked by composite multi-model + empirical BGG player score"
    />
    <div class="cand-grid">
      {#each activeCandidates as cand (cand.id)}
        {@const isSel = activeSelectedId === cand.id}
        {@const dPath = useBalancedPath && cand.balancedSvgPathD ? cand.balancedSvgPathD : cand.svgPathD}
        <button
          type="button"
          class={{ 'cand-card': true, 'is-sel': isSel }}
          onclick={() => pickCandidate(cand)}
        >
          <div class="cand-pent">
            <CornerPentagon
              power={cand.power}
              iconPath={dPath}
              microRoundScale={microRound}
              compact
              selected={isSel}
            />
          </div>
          <div class="cand-info">
            <div class="cand-top mono">
              <strong>#{cand.rankWithinPower}</strong>
              <span>{cand.totalScore100.toFixed(1)}</span>
            </div>
            <div class="cand-title">{cand.title}</div>
            <div class="cand-sub mono">
              {cand.authorModel}
              {#if cand.empiricalPlayerModel?.empiricalPlayerScore100 !== undefined}
                · BGG {cand.empiricalPlayerModel.empiricalPlayerScore100.toFixed(0)}
              {/if}
              {#if cand.decisionEval?.meanTruePowerPosterior !== undefined}
                · Dec2 {(cand.decisionEval.meanTruePowerPosterior * 100).toFixed(0)}%
              {/if}
            </div>
            <div class="cand-jury mono">
              A:{cand.astraJury?.compositeRaw10?.toFixed(1) ?? '—'}
              F:{cand.fableJury?.compositeRaw10?.toFixed(1) ?? '—'}
              C:{cand.carbonJury?.compositeRaw10?.toFixed(1) ?? '—'}
              {#if cand.opticalBalance?.balancedOpticalMass !== undefined}
                · M:{cand.opticalBalance.balancedOpticalMass.toFixed(2)}
              {/if}
            </div>
          </div>
        </button>
      {/each}
    </div>
  </section>
</div>

<Dialog.Root bind:open={exportOpen}>
  <Dialog.Portal>
    <Dialog.Overlay class="ll-overlay" />
    <Dialog.Content class="ll-dialog">
      <header class="dlg-head">
        <div>
          <span class="eyebrow">Icon Studio Export</span>
          <Dialog.Title class="dlg-title">Selected 16-power icon SVG paths JSON</Dialog.Title>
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
  .icon-studio {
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

  .page-title {
    font-size: 22px;
    font-weight: 600;
    letter-spacing: -0.02em;
    margin-top: 3px;
  }

  .head-actions {
    display: flex;
    gap: 6px;
    flex-wrap: wrap;
  }

  .preset-bar {
    padding: 12px 14px;
    display: grid;
    gap: 8px;
  }

  .preset-head {
    display: flex;
    align-items: baseline;
    justify-content: space-between;
    gap: 8px;
    flex-wrap: wrap;
  }

  .active-set {
    font-size: 11px;
    color: var(--ink-muted);
  }

  .preset-strip {
    display: flex;
    gap: 6px;
    overflow-x: auto;
    padding-bottom: 2px;
  }

  .preset-btn {
    flex: none;
    display: grid;
    gap: 2px;
    padding: 7px 10px;
    border: 1px solid var(--border-strong);
    border-radius: var(--radius);
    background: var(--surface);
    text-align: left;
    font-size: 11.5px;
    cursor: pointer;
  }

  .preset-btn:hover {
    background: var(--surface-soft);
  }

  .preset-btn.is-active {
    border-color: var(--accent-select);
    background: var(--accent-select-soft);
  }

  .preset-btn span {
    font-size: 10px;
    color: var(--ink-muted);
  }

  .main-split {
    display: grid;
    grid-template-columns: minmax(0, 1fr) minmax(0, 1.15fr);
    gap: 14px;
    align-items: start;
  }

  .pent-grid {
    display: grid;
    grid-template-columns: repeat(4, minmax(0, 1fr));
    gap: 10px;
    padding: 14px;
    background: var(--board-bg);
  }

  .pent-cell {
    display: grid;
    gap: 4px;
    padding: 6px;
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius);
    background: var(--surface);
    cursor: pointer;
    text-align: left;
  }

  .pent-cell:hover {
    border-color: var(--ink-primary);
  }

  .pent-cell.is-active {
    border-color: var(--accent-select);
    background: var(--accent-select-soft);
  }

  .pent-svg-wrap {
    padding: 2px;
  }

  .pent-meta {
    display: flex;
    justify-content: space-between;
    gap: 4px;
    font-size: 9.5px;
    color: var(--ink-muted);
  }

  .swapped-id {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .spread-grid {
    display: grid;
    grid-template-columns: repeat(4, minmax(0, 1fr));
    gap: 10px;
    padding: 14px;
    background: var(--board-bg);
  }

  .spread-card {
    background: transparent;
  }

  .cand-grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(276px, 1fr));
    gap: 10px;
    padding: 14px;
  }

  .cand-card {
    display: grid;
    grid-template-columns: 72px minmax(0, 1fr);
    gap: 10px;
    padding: 8px;
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius);
    background: var(--surface);
    text-align: left;
    cursor: pointer;
    align-items: center;
  }

  .cand-card:hover {
    border-color: var(--ink-primary);
    background: var(--surface-soft);
  }

  .cand-card.is-sel {
    border-color: var(--accent-select);
    background: var(--accent-select-soft);
  }

  .cand-info {
    display: grid;
    gap: 2px;
    min-width: 0;
  }

  .cand-top {
    display: flex;
    justify-content: space-between;
    font-size: 11px;
  }

  .cand-title {
    font-size: 11.5px;
    font-weight: 600;
    line-height: 1.25;
    display: -webkit-box;
    -webkit-line-clamp: 2;
    -webkit-box-orient: vertical;
    overflow: hidden;
  }

  .cand-sub,
  .cand-jury {
    font-size: 10px;
    color: var(--ink-muted);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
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

  @media (max-width: 1120px) {
    .main-split {
      grid-template-columns: 1fr;
    }
  }

  @media (max-width: 720px) {
    .pent-grid,
    .spread-grid {
      grid-template-columns: repeat(2, minmax(0, 1fr));
    }
  }
</style>
