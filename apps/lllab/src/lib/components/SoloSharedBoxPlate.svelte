<script lang="ts">
  import {
    humanSoloArchetype,
    type LiveSharedBoxSummary,
    type LiveSoloAudienceEval,
  } from '~/lib/domain/solo';
  import { formatSoloSigned2 } from '~/lib/domain/soloCharts';
  import { formatSoloVariationSpec } from '~/lib/domain/soloFormat';
  import { Badge, MetricGrid, MetricTile, Plate, PlateBody, PlateHeader } from '~/ui/svelte';
  import styles from './SoloSharedBoxPlate.module.css';

  interface Props {
    readonly summary: LiveSharedBoxSummary;
    readonly selectedEval: LiveSoloAudienceEval | null;
    readonly selectedConfigId: string;
    readonly selectedLabel: string;
    readonly onSelectBest: () => void;
  }

  let { summary, selectedEval, selectedConfigId, selectedLabel, onSelectBest }: Props = $props();

  const upliftDelta = $derived(selectedEval?.soloUpliftDelta ?? summary.soloUpliftDelta);
  const combinedBgg = $derived(selectedEval?.combinedBoxBgg ?? summary.combinedBoxBgg);
  const baseMpBgg = $derived(selectedEval?.baseMpBgg ?? summary.baseMpBgg);
  const soloBgg = $derived(selectedEval?.soloBgg ?? summary.bestSoloBgg);
  const recOnBox = $derived(selectedEval?.recommended1POnBox ?? summary.recommended1POnBox);
  const voterSharePct = $derived(Math.round(summary.soloVoterShare * 100));
  const sourceNote = $derived(
    summary.baseMpBggSource === 'mp-snapshot'
      ? `Live MP baseline · ${voterSharePct}% solo voter weight`
      : `Studio MP baseline · ${voterSharePct}% solo voter weight`,
  );
</script>

<Plate aria-label="Shared-box 1P and multiplayer uplift">
  <PlateHeader title="Shared-Box Impact (1P + 2P–5P)">
    {#snippet controls()}
      <Badge tone={recOnBox ? 'accent' : 'caution'}>
        {recOnBox ? 'Recommended on box' : 'Hold before shipping'}
      </Badge>
    {/snippet}
  </PlateHeader>
  <PlateBody>
    <MetricGrid columns={4}>
      <MetricTile
        label={selectedEval ? 'Selected 1P BGG' : 'Best 1P BGG'}
        value={soloBgg.toFixed(2)}
        note={
          selectedEval?.profileTier
            ? `Live Rust model (${selectedEval.profileTier} tier)`
            : 'Live Rust solo model'
        }
      />
      <MetricTile label="Base MP (2P–5P)" value={baseMpBgg.toFixed(2)} note={sourceNote} />
      <MetricTile
        label="Combined Box (1–6P)"
        value={combinedBgg.toFixed(2)}
        note={formatSoloVariationSpec(selectedLabel).shortSummary}
      />
      <MetricTile
        label="Net Box Uplift"
        value={formatSoloSigned2(upliftDelta)}
        tone={upliftDelta >= 0 ? 'accent' : 'caution'}
        note={`Top mode: ${humanSoloArchetype(summary.bestArchetype)}`}
      />
    </MetricGrid>

    {#if selectedEval}
      <div class={styles.detailRow}>
        <div class={styles.archetypeRow}>
          <span class={styles.sectionLabel}>Solo buyer groups</span>
          <div class={styles.scores}>
            <span class={styles.groupItem}>
              Puzzle Tacticians
              <strong class="mono">{selectedEval.puzzleTacticianBgg.toFixed(2)}</strong>
            </span>
            <span class={styles.groupItem}>
              Brisk Lunchbreak
              <strong class="mono">{selectedEval.briskLunchbreakBgg.toFixed(2)}</strong>
            </span>
            <span class={styles.groupItem}>
              Automa Skeptics
              <strong class="mono">{selectedEval.automaSkepticBgg.toFixed(2)}</strong>
            </span>
          </div>
        </div>

        <div class={styles.pollCol}>
          <span class={styles.sectionLabel}>Predicted 1P poll</span>
          <div
            class={styles.pollBar}
            role="img"
            aria-label={`Predicted 1P poll: ${Math.round(selectedEval.soloBestPct)}% best, ${Math.round(selectedEval.soloRecPct)}% recommended, ${Math.round(selectedEval.soloNotRecPct)}% not recommended`}
          >
            <span class={styles.segBest} style:width={`${selectedEval.soloBestPct}%`}></span>
            <span class={styles.segRec} style:width={`${selectedEval.soloRecPct}%`}></span>
            <span class={styles.segNot} style:width={`${selectedEval.soloNotRecPct}%`}></span>
          </div>
          <span class={['mono', styles.pollMeta]}>
            Best {Math.round(selectedEval.soloBestPct)}% · Rec
            {Math.round(selectedEval.soloRecPct)}% · Not rec
            {Math.round(selectedEval.soloNotRecPct)}%
          </span>
        </div>
      </div>

      {#if selectedEval.bounceFlags.length > 0}
        <ul class={styles.flags} aria-label="Solo bounce risks">
          {#each selectedEval.bounceFlags as flag (flag)}
            <li>{flag}</li>
          {/each}
        </ul>
      {/if}
    {/if}

    {#if summary.bestConfigId && selectedConfigId !== summary.bestConfigId}
      <div class={styles.jumpRow}>
        <span class={styles.jumpCopy}>
          Highest live shared-box score:
          <strong>
            {humanSoloArchetype(summary.bestArchetype)} ·
            {formatSoloVariationSpec(summary.bestLabel).shortSummary}
          </strong>
          (<span class="mono">{summary.bestSoloBgg.toFixed(2)}</span> BGG)
        </span>
        <button type="button" class={styles.jumpBtn} onclick={onSelectBest}>
          Inspect top mode
        </button>
      </div>
    {/if}
  </PlateBody>
</Plate>
