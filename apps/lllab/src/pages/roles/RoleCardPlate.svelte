<script lang="ts">
  import { CardSvg } from '@lablife/ui';
  import LoaderCircle from '@lucide/svelte/icons/loader-circle';
  import Sparkles from '@lucide/svelte/icons/sparkles';
  import {
    countActiveCriticVoters,
    isRoleFlagged,
    ontologyBadgeLabel,
    ontologyBadgeTone,
    TIER_LABEL,
    type RoleItem,
    type WritersRoomCard,
    type WritersRoomOption,
  } from '~/lib/client/roleStudioState';
  import { resolveDeckCorridors, type CanonicalTileLoops } from '~/lib/domain/deckTiles';
  import type { EvaluateCustomRoleJob } from '~/lib/domain/jobs';
  import { isNonHumanOntologySlug, selectVisibleRoleOptions } from '~/lib/domain/roleHealth';
  import { Badge, Button, Plate } from '~/ui';
  import styles from './RoleCardPlate.module.css';

  interface RankedOptionItem {
    readonly opt: WritersRoomOption;
    readonly displayRank: number;
  }

  interface Props {
    readonly role: RoleItem;
    readonly rank: number;
    readonly canonicalTileLoops?: CanonicalTileLoops | null;
    readonly optionsEntry: WritersRoomCard | undefined;
    readonly activeOption: WritersRoomOption | null;
    readonly chosenOptionNumber: number | undefined;
    readonly customDraft: string | undefined;
    readonly liveText: string;
    readonly activeTier: string;
    readonly isEdited: boolean;
    readonly isQueued: boolean;
    readonly ontologyValue: string | undefined;
    readonly worldLayerValue: string | undefined;
    readonly activeEvalJob: EvaluateCustomRoleJob | null;
    readonly isSubmittingEval: boolean;
    readonly evalError: string | null;
    readonly onToggleQueue: (role: RoleItem) => void;
    readonly onSelectOption: (role: RoleItem, opt: WritersRoomOption) => void;
    readonly onUpdateCustomText: (roleId: string, val: string) => void;
    readonly onEvaluateCustom: (role: RoleItem) => void;
  }

  let {
    role,
    rank,
    canonicalTileLoops = null,
    optionsEntry,
    activeOption,
    chosenOptionNumber,
    customDraft,
    liveText,
    activeTier,
    isEdited,
    isQueued,
    ontologyValue,
    worldLayerValue,
    activeEvalJob,
    isSubmittingEval,
    evalError,
    onToggleQueue,
    onSelectOption,
    onUpdateCustomText,
    onEvaluateCustom,
  }: Props = $props();

  const allSortedOpts = $derived.by<readonly RankedOptionItem[]>(() => {
    if (!optionsEntry) return [];
    const seen = new Set<number>();
    const merged: WritersRoomOption[] = [];
    for (const opt of [...optionsEntry.options, ...(optionsEntry.priorOptions ?? [])]) {
      if (seen.has(opt.optionNumber)) continue;
      seen.add(opt.optionNumber);
      merged.push(opt);
    }
    const baseComp = role.deckComposite100;
    merged.sort(
      (a, b) =>
        (b.composite100 ?? baseComp) - (a.composite100 ?? baseComp) ||
        a.optionNumber - b.optionNumber,
    );
    return merged.map((opt, idx) => ({ opt, displayRank: idx + 1 }));
  });

  const selectedOpt = $derived(activeOption?.optionNumber ?? chosenOptionNumber ?? 1);
  const visibleOpts = $derived(selectVisibleRoleOptions(allSortedOpts, 12, selectedOpt));

  const activeRaw = $derived.by(() => {
    const src = activeOption?.raw10;
    if (src) {
      return {
        grok: src.grok ?? null,
        fable: src.fable ?? role.raw10.fable,
        astra: src.astra ?? role.raw10.astra,
        carbon: src.carbon ?? null,
        decision2: src.decision2 ?? role.raw10.decision2,
      };
    }
    return {
      grok: role.raw10.grok ?? null,
      fable: role.raw10.fable,
      astra: role.raw10.astra,
      carbon: role.raw10.carbon ?? null,
      decision2: role.raw10.decision2,
    };
  });
  const criticVoterCount = $derived(countActiveCriticVoters(role.raw10));
  const activePunch = $derived(activeOption?.meanPunch10 ?? role.meanPunch10);
  const activeAppeal = $derived(activeOption?.meanAppeal10 ?? role.meanAppeal10);
  const activeComp = $derived(activeOption?.composite100 ?? role.deckComposite100);
  const activeClr = $derived(activeOption?.minClearanceMm ?? role.minClearanceMm);
  const activePlayability = $derived(activeOption?.inhabitableAgency10 ?? role.inhabitableAgency10);
  const activeDelta = $derived(
    activeOption && !activeOption.isOriginal ? activeOption.deltaVsOriginal100 : undefined,
  );
  const activeNotes = $derived(activeOption?.notes ?? role.notes);
  const isEvaluating = $derived(isSubmittingEval || activeEvalJob !== null);
  const hasModifiedText = $derived.by(() => {
    if (customDraft === undefined) return false;
    const trimmed = liveText.trim();
    if (!trimmed) return false;
    const baselinePrint = (activeOption?.printName ?? role.printName).trim();
    return trimmed !== baselinePrint;
  });
  const canEvaluate = $derived(!isEvaluating && hasModifiedText);
  const corridors = $derived(resolveDeckCorridors(canonicalTileLoops, role.id, role.powers));
  const optRows = $derived(Math.max(1, Math.ceil(visibleOpts.length / 2)));
</script>

{#snippet roleOptionRow(item: RankedOptionItem, idx: number, total: number)}
  <button
    type="button"
    class={[styles.optBtn, selectedOpt === item.opt.optionNumber && styles.isSel]}
    onclick={() => onSelectOption(role, item.opt)}
  >
    <span
      class={['mono', styles.optNum]}
      style:--rank-pct={`${(total <= 1 ? 0 : (idx / (total - 1)) * 100).toFixed(1)}%`}
    >
      #{item.displayRank}
    </span>
    <span class={styles.optCopy}>
      <span class={styles.optTitleLine}>
        <strong>{item.opt.flatName}</strong>
        {#if item.opt.isOriginal}
          <span class={[styles.optOrigPill, 'mono']}>Original</span>
        {/if}
        {#if item.opt.isCoordinateAscentOptimal}
          <span class={[styles.optPill, 'mono']}>Top Pick</span>
        {/if}
        {#if item.opt.isUserCustom}
          <span class={[styles.optCustomPill, 'mono']}>Custom</span>
        {/if}
      </span>
      {#if item.opt.isOriginal}
        <span class={[styles.optMeta, 'mono']}>
          {(item.opt.composite100 ?? role.deckComposite100).toFixed(1)} ·
          {(item.opt.minClearanceMm ?? role.minClearanceMm).toFixed(2)}mm
        </span>
      {:else if item.opt.composite100 !== undefined}
        <span class={[styles.optMeta, 'mono']}>
          {item.opt.composite100.toFixed(1)}
          {#if item.opt.deltaVsOriginal100 !== undefined}
            {' '}
            <span class={item.opt.deltaVsOriginal100 >= 0 ? 'delta-pos' : 'delta-neg'}>
              ({item.opt.deltaVsOriginal100 >= 0 ? '+' : ''}{item.opt.deltaVsOriginal100.toFixed(
                1,
              )})
            </span>
          {/if}
          {#if item.opt.minClearanceMm !== undefined}
            {` · ${item.opt.minClearanceMm.toFixed(2)}mm`}
          {/if}
        </span>
      {/if}
    </span>
  </button>
{/snippet}

<Plate class={[styles.roleCard, isQueued && styles.isQueued].filter(Boolean).join(' ')}>
  <header class={styles.rcHead}>
    <div class={styles.rcIdRow}>
      <span class={['mono', styles.rcRank]}>#{rank}</span>
      <span class={['mono', styles.rcId]}>{role.id}</span>
      <Badge>{TIER_LABEL[activeTier] ?? activeTier}</Badge>
      {#if isNonHumanOntologySlug(ontologyValue)}
        <Badge tone={ontologyBadgeTone(ontologyValue)}>
          {ontologyBadgeLabel(ontologyValue)}
        </Badge>
      {/if}
      {#if worldLayerValue === 'diegetic_labyrinth_lore'}
        <Badge>Labyrinth Lore</Badge>
      {/if}
      {#if isEdited}
        <Badge tone="accent">Edited</Badge>
      {:else if isRoleFlagged(role.iterateVotesOutOf4, criticVoterCount)}
        <Badge tone="caution">{role.iterateVotesOutOf4}/{criticVoterCount} flagged</Badge>
      {/if}
    </div>
    <label class={styles.queueToggle}>
      <input
        id={`queue-${role.id}`}
        name={`queue-${role.id}`}
        type="checkbox"
        checked={isQueued}
        onchange={() => onToggleQueue(role)}
      />
      <span>Queue</span>
    </label>
  </header>

  <div class={styles.rcBody}>
    <div class={styles.rcSvgCol}>
      <div class={styles.svgFrame}>
        <CardSvg roleText={liveText} powers={role.powers} {corridors} clipId={`role-${role.id}`} />
      </div>
      <div class={[styles.svgMeta, 'mono']}>
        <span title="Minimum text clearance from card edges">
          Margin <strong>{activeClr.toFixed(2)}mm</strong>
        </span>
        {#if activePlayability !== undefined}
          <span title="How fun and natural this character is to play as (out of 10)">
            Playability <strong>{activePlayability.toFixed(1)}</strong>
          </span>
        {/if}
        <span title="Overall blended role quality score (out of 100)">
          Score <strong>{activeComp.toFixed(1)}</strong>
          {#if activeDelta !== undefined}
            {' '}
            <span class={activeDelta >= 0 ? 'delta-pos' : 'delta-neg'}>
              ({activeDelta >= 0 ? '+' : ''}{activeDelta.toFixed(1)})
            </span>
          {/if}
        </span>
      </div>
    </div>

    <div class={styles.rcInfoCol}>
      <div class={styles.editorBox}>
        <div class={styles.editorHead}>
          <label for={`copy-${role.id}`} class="eyebrow">
            Card text (press Enter for line breaks)
          </label>
          <Button
            class={styles.evalBtn}
            active={canEvaluate}
            disabled={!canEvaluate}
            title="Evaluate across active jury models and save to this card (Cmd/Ctrl+Enter)"
            onclick={() => onEvaluateCustom(role)}
          >
            {#if isEvaluating}
              <LoaderCircle size={11} strokeWidth={2} class={styles.spinIcon} aria-hidden="true" />
              <span>
                {activeEvalJob?.status === 'queued' ? 'Queued…' : 'Evaluating…'}
              </span>
            {:else}
              <Sparkles size={11} strokeWidth={1.8} aria-hidden="true" />
              <span>Evaluate &amp; Add</span>
            {/if}
          </Button>
        </div>
        <textarea
          id={`copy-${role.id}`}
          name={`copy-${role.id}`}
          rows={Math.max(1, liveText.split('\n').length)}
          disabled={isEvaluating}
          value={liveText}
          oninput={(e) => onUpdateCustomText(role.id, e.currentTarget.value)}
          onkeydown={(e) => {
            if ((e.metaKey || e.ctrlKey) && e.key === 'Enter' && canEvaluate) {
              e.preventDefault();
              onEvaluateCustom(role);
            }
          }}
        ></textarea>
        {#if evalError}
          <p class={styles.evalError}>{evalError}</p>
        {/if}
      </div>

      <section class={styles.scoresSection} aria-label="Scores and critic notes">
        <span class="eyebrow">Scores &amp; notes</span>

        <div class={[styles.scoreGrid, 'mono']}>
          <div>
            <span class="eyebrow">Grok</span>
            <strong>{activeRaw.grok !== null ? activeRaw.grok.toFixed(1) : '—'}</strong>
          </div>
          <div>
            <span class="eyebrow">Fable</span>
            <strong>{activeRaw.fable.toFixed(1)}</strong>
          </div>
          <div>
            <span class="eyebrow">Astra</span>
            <strong>{activeRaw.astra.toFixed(1)}</strong>
          </div>
          <div>
            <span class="eyebrow">Helium</span>
            <strong>{activeRaw.carbon !== null ? activeRaw.carbon.toFixed(1) : '—'}</strong>
          </div>
          <div title="Playtest / player-appeal decision model score">
            <span class="eyebrow">Play</span>
            <strong>{activeRaw.decision2.toFixed(1)}</strong>
          </div>
          <div>
            <span class="eyebrow">Punch</span>
            <strong>{activePunch.toFixed(1)}</strong>
          </div>
          <div>
            <span class="eyebrow">Appeal</span>
            <strong>{activeAppeal.toFixed(1)}</strong>
          </div>
        </div>

        {#if activeNotes.grok || activeNotes.fable || activeNotes.astra || activeNotes.carbon}
          <div class={styles.notesList}>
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
              <p><strong>Helium:</strong> {activeNotes.carbon}</p>
            {/if}
          </div>
        {/if}
      </section>
    </div>

    {#if visibleOpts.length > 0}
      <div class={styles.optPicker}>
        <span class="eyebrow">
          {allSortedOpts.length > visibleOpts.length
            ? `Role Suggestions · Top ${visibleOpts.length} of ${allSortedOpts.length} (incl. Original)`
            : `Role Suggestions (${visibleOpts.length})`}
        </span>
        <div class={styles.optList} style:--opt-rows={String(optRows)}>
          {#each visibleOpts as item, idx (item.opt.optionNumber)}
            {@render roleOptionRow(item, idx, visibleOpts.length)}
          {/each}
        </div>
      </div>
    {/if}
  </div>
</Plate>
