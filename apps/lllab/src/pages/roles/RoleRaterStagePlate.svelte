<script lang="ts">
  import { CardSvg } from '@lablife/ui';
  import ArrowLeft from '@lucide/svelte/icons/arrow-left';
  import ArrowRight from '@lucide/svelte/icons/arrow-right';
  import BarChart3 from '@lucide/svelte/icons/bar-chart-3';
  import Check from '@lucide/svelte/icons/check';
  import Sparkles from '@lucide/svelte/icons/sparkles';
  import UserPlus from '@lucide/svelte/icons/user-plus';
  import { resolveDeckCorridors, type CanonicalTileLoops } from '~/lib/domain/deckTiles';
  import { RATING_SCALE_OPTIONS, type CalibrationPoolRole } from '~/lib/domain/humanRoleRater';
  import { Button, LinkButton, Plate } from '~/ui';
  import styles from '../RoleRatePage.module.css';

  interface Props {
    readonly isSessionComplete: boolean;
    readonly currentRole: CalibrationPoolRole | null;
    readonly canonicalTileLoops?: CanonicalTileLoops | null;
    readonly raterName: string;
    readonly ratedCountForActive: number;
    readonly poolTotalCount: number;
    readonly remainingUnratedForActive: number;
    readonly sessionRolesLength: number;
    readonly cursor: number;
    readonly cardIndex: number;
    readonly totalInBurst: number;
    readonly progressPct: number;
    readonly currentExistingRating: number | null;
    readonly flashedRating: number | null;
    readonly sessionStats: {
      readonly count: number;
      readonly avg: number;
      readonly medianMs: number | null;
    };
    readonly stageRef: (el: HTMLElement | undefined) => void;
    readonly onSubmitRating: (rating: number) => void;
    readonly onStepBack: () => void;
    readonly onStepSkip: () => void;
    readonly onDealSkippedRoles: () => void;
    readonly onNewPerson: () => void;
  }

  let {
    isSessionComplete,
    currentRole,
    canonicalTileLoops = null,
    raterName,
    ratedCountForActive,
    poolTotalCount,
    remainingUnratedForActive,
    sessionRolesLength,
    cursor,
    cardIndex,
    totalInBurst,
    progressPct,
    currentExistingRating,
    flashedRating,
    sessionStats,
    stageRef,
    onSubmitRating,
    onStepBack,
    onStepSkip,
    onDealSkippedRoles,
    onNewPerson,
  }: Props = $props();

  function attachStage(el: HTMLDivElement): () => void {
    stageRef(el);
    return () => stageRef(undefined);
  }

  function ratingToneClass(val: number): string | undefined {
    switch (val) {
      case 1:
        return styles.rate1;
      case 2:
        return styles.rate2;
      case 3:
        return styles.rate3;
      case 4:
        return styles.rate4;
      case 5:
        return styles.rate5;
      default:
        return undefined;
    }
  }
</script>

{#if isSessionComplete || !currentRole}
  <div class={styles.completeStack}>
    <Plate class={styles.completeCard}>
      <div class={styles.completeBadge}>
        <Check size={16} strokeWidth={2.2} aria-hidden="true" />
        <span>
          {remainingUnratedForActive === 0
            ? 'Full pool complete!'
            : `Session complete${raterName.trim() ? ` for ${raterName.trim()}` : ''}`}
        </span>
      </div>
      <h2 class={styles.completeTitle}>
        {#if sessionStats.count > 0}
          Rated {sessionStats.count} role{sessionStats.count === 1 ? '' : 's'} · avg
          {sessionStats.avg.toFixed(2)} / 5
          {#if sessionStats.medianMs !== null}
            · median {(sessionStats.medianMs / 1000).toFixed(1)}s/card
          {/if}
        {:else}
          {raterName.trim() || 'This rater'} has rated {ratedCountForActive} of {poolTotalCount}
          roles.
        {/if}
      </h2>
      <p class="prose-muted">
        {remainingUnratedForActive > 0
          ? `${remainingUnratedForActive} skipped or unrated role${remainingUnratedForActive === 1 ? '' : 's'} remain in the ${poolTotalCount}-role calibration pool.`
          : `Every role in the ${poolTotalCount}-role calibration pool has been rated by this person.`}
      </p>
      <div class={styles.completeActions}>
        {#if remainingUnratedForActive > 0}
          <Button variant="primary" onclick={onDealSkippedRoles}>
            <ArrowRight size={14} strokeWidth={2} aria-hidden="true" />
            <span>
              Rate {remainingUnratedForActive} skipped role{remainingUnratedForActive === 1
                ? ''
                : 's'}
            </span>
          </Button>
        {/if}
        <Button onclick={onNewPerson}>
          <UserPlus size={14} strokeWidth={1.9} aria-hidden="true" />
          <span>Hand off to next person</span>
        </Button>
        <LinkButton href="/roles/insights">
          <BarChart3 size={14} strokeWidth={1.9} aria-hidden="true" />
          <span>View Rater Insights</span>
        </LinkButton>
        {#if sessionRolesLength > 0 && cursor > 0}
          <Button onclick={onStepBack}>
            <ArrowLeft size={14} strokeWidth={1.9} aria-hidden="true" />
            <span>Review last card</span>
          </Button>
        {/if}
      </div>
    </Plate>
  </div>
{:else}
  <Plate class={styles.stage} aria-label="Blind role rating stage">
    <div {@attach attachStage} tabindex="-1">
      <div class={styles.stageTop}>
        <div class={styles.progressMeta}>
          <span class={['mono', styles.progressCount]}>Card {cardIndex} of {totalInBurst}</span>
          <span class={styles.blindPill}>
            <Sparkles size={11} strokeWidth={2} aria-hidden="true" />
            <span>Blind rating</span>
          </span>
        </div>
        <span class={['mono', styles.poolMeta]}>
          {#if raterName.trim()}
            <span>{raterName.trim()}: {ratedCountForActive}/{poolTotalCount} pool</span>
          {:else}
            <span>Enter name to save ratings</span>
          {/if}
        </span>
      </div>

      <div class={styles.progressTrack} aria-hidden="true">
        <div class={styles.progressFill} style:width={`${progressPct}%`}></div>
      </div>

      <div class={styles.cardStage}>
        <CardSvg
          roleText={currentRole.printName}
          powers={currentRole.powers}
          corridors={resolveDeckCorridors(
            canonicalTileLoops,
            currentRole.cardId,
            currentRole.powers,
          )}
          clipId={`rate-${currentRole.cardId}-${cursor}`}
          class={styles.cardSvg}
          ariaLabel={`Role card: ${currentRole.flatName}`}
        />
      </div>

      <div class={styles.ratingRow} role="group" aria-label="Rate this role from 1 to 5">
        {#each RATING_SCALE_OPTIONS as opt (opt.value)}
          <button
            type="button"
            class={[
              styles.rateBtn,
              ratingToneClass(opt.value),
              currentExistingRating === opt.value && styles.rateBtnSelected,
              flashedRating === opt.value && styles.rateBtnFlash,
            ]}
            aria-pressed={currentExistingRating === opt.value}
            onmousedown={(e) => e.preventDefault()}
            onclick={() => onSubmitRating(opt.value)}
          >
            <kbd class={styles.keycap}>{opt.keycap}</kbd>
            <span class={styles.rateLabel}>{opt.label}</span>
          </button>
        {/each}
      </div>

      <div class={styles.stageFoot}>
        <Button
          disabled={cursor === 0}
          onclick={onStepBack}
          title="Step back and revise (Backspace or Left Arrow)"
        >
          <ArrowLeft size={13} strokeWidth={1.8} aria-hidden="true" />
          <span>Back</span>
          <kbd class={styles.miniKbd}>←</kbd>
        </Button>

        <div class={styles.shortcutsHint}>
          <span>
            <kbd class={styles.miniKbd}>1</kbd>–<kbd class={styles.miniKbd}>5</kbd> rate &amp;
            advance
          </span>
          <span>·</span>
          <span><kbd class={styles.miniKbd}>Backspace</kbd> revise</span>
          <span>·</span>
          <span>
            <kbd class={styles.miniKbd}>0</kbd> / <kbd class={styles.miniKbd}>→</kbd> skip
          </span>
        </div>

        <Button onclick={onStepSkip} title="Skip without rating (0 or Right Arrow)">
          <span>Skip</span>
          <kbd class={styles.miniKbd}>→</kbd>
          <ArrowRight size={13} strokeWidth={1.8} aria-hidden="true" />
        </Button>
      </div>
    </div>
  </Plate>
{/if}
