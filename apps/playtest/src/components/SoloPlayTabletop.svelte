<script lang="ts">
  import { goto } from '$app/navigation';
  import { CANONICAL_RULESET, SOLO_MODE_PRESETS, type SoloPresetId } from '@lablife/engine';
  import { untrack } from 'svelte';
  import { buildSoloSearchParams, rollFreshSoloSeed } from '../controllers/soloPowerHelpers';
  import { useSoloSession } from '../controllers/useSoloSession.svelte';
  import styles from '../pages/PlayPage.module.css';
  import { hasBlockingPlaytestOverlay, shouldIgnoreGlobalShortcut } from '../playHelpers';
  import { paths } from '../router';
  import { getSoloPowerDescriptionOverrides, SOLO_CARD_BLURB_OVERRIDES } from '../soloRulesCopy';
  import FloatingHandDock from './FloatingHandDock.svelte';
  import HexBoard from './HexBoard.svelte';
  import HistoryDrawer from './HistoryDrawer.svelte';
  import InspectCardModal from './InspectCardModal.svelte';
  import PlaytestFeedbackModal from './PlaytestFeedbackModal.svelte';
  import type SoloHowToPlayModalType from './SoloHowToPlayModal.svelte';
  import SoloHudStrip from './SoloHudStrip.svelte';
  import SoloPromptBar from './SoloPromptBar.svelte';
  import TableMenuBar from './TableMenuBar.svelte';
  import ui from './ui.module.css';

  interface Props {
    readonly presetId: SoloPresetId;
    readonly seed: string;
  }

  let { presetId, seed }: Props = $props();

  let historyOpen = $state(false);
  let feedbackOpen = $state(false);
  let showHowToPlay = $state(false);
  let howToPlayPromise = $state.raw<Promise<{ default: typeof SoloHowToPlayModalType }> | null>(
    null,
  );
  let inspectedCard = $state.raw<{ readonly cardId: number; readonly subtitle?: string } | null>(
    null,
  );

  const solo = useSoloSession({
    presetId: () => presetId,
    seed: () => seed,
  });

  function openHowToPlay(): void {
    showHowToPlay = true;
    howToPlayPromise = import('./SoloHowToPlayModal.svelte');
  }

  function closeHowToPlay(): void {
    showHowToPlay = false;
    howToPlayPromise = null;
  }

  function handleNewSeed(): void {
    void goto(paths.play(buildSoloSearchParams(presetId, rollFreshSoloSeed())));
  }

  function handleGlobalKeyDown(e: KeyboardEvent): void {
    if (e.defaultPrevented) return;
    if (e.key === 'Escape') {
      if (inspectedCard !== null) {
        inspectedCard = null;
        return;
      }
      if (feedbackOpen) {
        feedbackOpen = false;
        return;
      }
      if (showHowToPlay) {
        closeHowToPlay();
        return;
      }
      if (historyOpen) {
        historyOpen = false;
        return;
      }
      solo.clearDrafts();
      return;
    }

    if (shouldIgnoreGlobalShortcut(e)) return;

    if (
      (e.key === 'h' || e.key === 'H') &&
      inspectedCard === null &&
      !showHowToPlay &&
      !feedbackOpen
    ) {
      e.preventDefault();
      historyOpen = !historyOpen;
      return;
    }

    if (
      showHowToPlay ||
      feedbackOpen ||
      inspectedCard !== null ||
      historyOpen ||
      hasBlockingPlaytestOverlay()
    ) {
      return;
    }
    const st = solo.state();
    if (!st || st.phase.kind === 'game-over') return;

    if (e.code === 'Space' && st.phase.kind === 'move') {
      const steps = solo.legalActions().filter((a) => a.type === 'step-move');
      if (steps.length === 1) {
        e.preventDefault();
        solo.dispatch(steps[0]!);
      }
      return;
    }

    const rotatable = solo.hasRotatableDraft();
    if ((e.key === 'e' || e.key === 'E' || e.key === 'r' || e.key === 'R') && rotatable) {
      e.preventDefault();
      solo.rotateDraft(1);
    } else if ((e.key === 'q' || e.key === 'Q') && rotatable) {
      e.preventDefault();
      solo.rotateDraft(-1);
    } else if (e.key === 'Enter' && solo.stagedOverlay() !== null) {
      e.preventDefault();
      solo.confirmStagedDraft();
    }
  }

  $effect(() => {
    window.addEventListener('keydown', handleGlobalKeyDown);
    return () => window.removeEventListener('keydown', handleGlobalKeyDown);
  });

  let prevSoloEpoch: number | null = null;
  $effect(() => {
    const nextEpoch = solo.sessionEpoch();
    if (prevSoloEpoch !== null && prevSoloEpoch !== nextEpoch) {
      untrack(() => {
        inspectedCard = null;
        historyOpen = false;
        feedbackOpen = false;
        showHowToPlay = false;
        howToPlayPromise = null;
      });
    }
    prevSoloEpoch = nextEpoch;
  });

  const presetMeta = $derived(
    SOLO_MODE_PRESETS.find((p) => p.id === presetId) ?? SOLO_MODE_PRESETS[0]!,
  );
  const soloDescriptionOverrides = $derived(getSoloPowerDescriptionOverrides(presetId));
  const soloState = $derived(solo.state());
  const boardViewState = $derived(solo.boardViewState());
  const handView = $derived(solo.handView());
  const hudSummary = $derived(solo.hudSummary());
  const historyView = $derived(solo.historyView());
  const inspectedCardDef = $derived(
    inspectedCard && boardViewState
      ? (boardViewState.cardsById[inspectedCard.cardId] ?? null)
      : null,
  );

  const handInteractionResetKey = $derived(
    soloState
      ? `${String(solo.sessionEpoch())}|${presetId}|${seed}|${String(soloState.turn)}|${String(soloState.actionCount)}|${soloState.phase.kind}`
      : `${String(solo.sessionEpoch())}|${presetId}|${seed}|loading`,
  );

  const isHandElevated = $derived(
    Boolean(
      soloState &&
      (soloState.phase.kind === 'choose-luck-discard' ||
        (soloState.phase.kind === 'resolve-power' &&
          (soloState.phase.power === 'philosophy' || soloState.phase.power === 'lust'))),
    ),
  );
</script>

<div class={styles.playViewport}>
  {#if soloState && boardViewState && handView && hudSummary && historyView}
    <main class={styles.boardCanvas}>
      <HexBoard
        state={boardViewState}
        placementSlots={solo.placementInfo().coords}
        previews={solo.placementPreviews()}
        onSelectSlot={solo.handleSelectSlot}
        targetableCardKeys={solo.targetableBoardKeys()}
        selectedCardKeys={solo.selectedBoardKeys()}
        dimmedCardKeys={solo.dimmedBoardKeys()}
        onSelectBoardCard={solo.handleSelectBoardCard}
        onInspectBoardCard={(cardId, coord) => {
          inspectedCard = {
            cardId,
            subtitle: `Board card at (${String(coord.q)}, ${String(coord.r)})`,
          };
        }}
        tileHighlights={solo.tileHighlights()}
        selectedExplorerStart={solo.stealthDraft()}
        stagedOverlay={solo.stagedOverlay()}
        soloEntities={solo.soloEntities()}
        cardBlurbOverrides={SOLO_CARD_BLURB_OVERRIDES}
        resetKey={`${String(solo.sessionEpoch())}|${String(solo.rewindEpoch())}`}
      />
    </main>

    <SoloHudStrip
      title={hudSummary.title}
      chips={hudSummary.chips}
      openCards={hudSummary.openCards}
      cardsById={boardViewState.cardsById}
      turn={soloState.turn}
      activeInspectCardId={inspectedCard?.cardId ?? null}
      onInspectCard={(cardId, subtitle) => {
        inspectedCard = inspectedCard?.cardId === cardId ? null : { cardId, subtitle };
      }}
    />

    <TableMenuBar
      canUndo={soloState.actionCount > 0}
      {historyOpen}
      historyCount={soloState.actionCount}
      settingsHref={paths.settings(buildSoloSearchParams(presetId, seed))}
      homeHref={paths.home()}
      activeRulesSummary={`${presetMeta.title} · 1P Solo`}
      onUndo={solo.handleUndo}
      onToggleHistory={() => {
        historyOpen = !historyOpen;
      }}
      onRestartSeed={solo.handleRestart}
      onNewSeed={handleNewSeed}
      onOpenHowToPlay={openHowToPlay}
      onOpenFeedback={() => {
        feedbackOpen = true;
      }}
    />

    <div class={styles.bottomDock}>
      <FloatingHandDock
        player={handView}
        cardsById={boardViewState.cardsById}
        selectedHandCardId={solo.selectedHandCardId()}
        selectedRotation={solo.selectedRotation()}
        interactionResetKey={handInteractionResetKey}
        canLift={soloState.phase.kind !== 'game-over'}
        elevated={isHandElevated}
        isReplayMode={false}
        showGoalCard={false}
        blurbOverrides={SOLO_CARD_BLURB_OVERRIDES}
        onSelectHandCard={solo.handleSelectHandCard}
        onRotate={solo.rotateDraft}
        onInspectCard={(cardId, subtitle) => {
          inspectedCard = { cardId, subtitle };
        }}
      />

      <SoloPromptBar
        state={soloState}
        cardsById={boardViewState.cardsById}
        legalActions={solo.legalActions()}
        selectedHandCardId={solo.selectedHandCardId()}
        philosophySlots={solo.philosophySlots()}
        selectedPhilosophySlot={solo.selectedPhilosophySlot()}
        onSelectPhilosophySlot={(slot) => solo.setPhilosophySlot(slot)}
        errorMsg={solo.errorMsg()}
        hintLabel={solo.hintLabel()}
        hintEngine={solo.hintEngine()}
        hintLoading={solo.hintLoading()}
        onDispatch={solo.dispatch}
        onHint={() => void solo.handleRequestHint()}
        onRestart={solo.handleRestart}
        onNewSeed={handleNewSeed}
        onExportReplay={solo.handleExportReplay}
        onOpenFeedback={() => {
          feedbackOpen = true;
        }}
      />
    </div>

    <HistoryDrawer
      open={historyOpen}
      state={historyView}
      historyLength={soloState.actionCount}
      replayIndex={null}
      onClose={() => {
        historyOpen = false;
      }}
    />

    {#key solo.sessionEpoch()}
      <PlaytestFeedbackModal
        open={feedbackOpen}
        {seed}
        activeRulesSummary={`${presetMeta.title} · 1P Solo`}
        existingReplayId={solo.savedReplayId()}
        getReplayJson={solo.getReplayJson}
        onSavedReplayId={(id) => solo.setSavedReplayId(id)}
        onClose={() => {
          feedbackOpen = false;
        }}
      />
    {/key}

    {#if inspectedCard && inspectedCardDef}
      <InspectCardModal
        card={inspectedCardDef}
        ruleset={CANONICAL_RULESET}
        subtitle={inspectedCard.subtitle}
        blurbOverrides={SOLO_CARD_BLURB_OVERRIDES}
        descriptionOverrides={soloDescriptionOverrides}
        onClose={() => {
          inspectedCard = null;
        }}
      />
    {/if}

    {#if showHowToPlay && howToPlayPromise}
      {#await howToPlayPromise}
        <!-- loading guide chunk -->
      {:then mod}
        <mod.default {presetId} onClose={closeHowToPlay} />
      {:catch}
        <div class={ui.modalFallbackBackdrop}>
          <div role="alert" class={ui.modalFallbackCard}>
            <p class={ui.modalFallbackText}>Could not load the How to Play guide.</p>
            <div class={ui.modalFallbackActions}>
              <button
                type="button"
                class={ui.btnPrimary}
                onclick={() => {
                  howToPlayPromise = import('./SoloHowToPlayModal.svelte');
                }}
              >
                Retry
              </button>
              <button type="button" class={ui.btnSecondary} onclick={closeHowToPlay}>Close</button>
            </div>
          </div>
        </div>
      {/await}
    {/if}
  {:else}
    <div class={styles.engineStatus} role="status" aria-live="polite">
      {#if solo.errorMsg()}
        <div class={styles.engineErrorBox} role="alert">
          <p class={styles.engineStatusText}>{solo.errorMsg()}</p>
          <button type="button" class={styles.engineRetryBtn} onclick={solo.handleRestart}>
            Retry
          </button>
        </div>
      {:else}
        <p class={styles.engineStatusText}>Starting {presetMeta.title}…</p>
      {/if}
    </div>
  {/if}
</div>
