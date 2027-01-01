<script lang="ts">
  import type { CoordKey, PowerName } from '@lablife/engine';
  import { untrack } from 'svelte';
  import ActiveRulesDrawer from '../components/ActiveRulesDrawer.svelte';
  import FloatingHandDock from '../components/FloatingHandDock.svelte';
  import FloatingScoreStrip from '../components/FloatingScoreStrip.svelte';
  import GoalCardOverlay from '../components/GoalCardOverlay.svelte';
  import HexBoard from '../components/HexBoard.svelte';
  import HistoryDrawer from '../components/HistoryDrawer.svelte';
  import type HowToPlayModalType from '../components/HowToPlayModal.svelte';
  import InspectCardModal from '../components/InspectCardModal.svelte';
  import PlaytestFeedbackModal from '../components/PlaytestFeedbackModal.svelte';
  import TableMenuBar from '../components/TableMenuBar.svelte';
  import TurnPromptPill from '../components/TurnPromptPill.svelte';
  import ui from '../components/ui.module.css';
  import { toHandPlayerView, toHistoryViewState } from '../controllers/tableSessionAdapter';
  import { useAiTurnScheduler } from '../controllers/useAiTurnScheduler.svelte';
  import { usePlaySession } from '../controllers/usePlaySession.svelte';
  import { useTabletopStaging } from '../controllers/useTabletopStaging.svelte';
  import {
    hasBlockingPlaytestOverlay,
    isCardKnownToPlayer,
    shouldIgnoreGlobalShortcut,
  } from '../playHelpers';
  import { paths } from '../router';
  import styles from './PlayPage.module.css';

  const EMPTY_COORD_KEYS: ReadonlySet<CoordKey> = new Set();
  const noop = () => {};

  let historyOpen = $state(false);
  let rulesOpen = $state(false);
  let feedbackOpen = $state(false);
  let showHowToPlay = $state(false);
  let howToPlayPromise = $state.raw<Promise<{ default: typeof HowToPlayModalType }> | null>(null);
  let goalOverlayPlayerId = $state<number | null>(null);
  let sessionEpoch = $state(0);
  let inspectedCard = $state.raw<{ readonly cardId: number; readonly subtitle?: string } | null>(
    null,
  );

  let cancelInFlightAiHook = noop;
  let resetAiTurnSeqHook = noop;
  let clearDraftsHook = noop;
  let resetHandSelectionHook = noop;

  const session = usePlaySession({
    onCancelAi: () => cancelInFlightAiHook(),
    onResetAiTurnSeq: () => resetAiTurnSeqHook(),
    onClearDrafts: () => clearDraftsHook(),
    onResetHandSelection: () => resetHandSelectionHook(),
  });

  const ai = useAiTurnScheduler({
    state: session.state,
    getLatestState: session.getLatestState,
    toReplayJson: session.toReplayJson,
    interactionMode: session.interactionMode,
    aiSpeed: session.aiSpeed,
    pausedByModal: () => showHowToPlay || feedbackOpen,
    dispatch: session.dispatchAi,
    onError: session.setErrorMsg,
    onPauseSpeed: session.persistPausedSpeed,
  });

  const staging = useTabletopStaging({
    session: session.gameSession,
    state: session.state,
    actingPlayer: session.actingPlayer,
    interactionMode: session.interactionMode,
    legalActions: session.legalActions,
    dispatch: session.dispatch,
    dispatchSequence: session.dispatchSequence,
    clearError: () => session.setErrorMsg(null),
  });

  cancelInFlightAiHook = ai.cancelInFlightAi;
  resetAiTurnSeqHook = ai.resetTurnSeq;
  clearDraftsHook = staging.clearDrafts;
  resetHandSelectionHook = staging.resetHandSelection;

  function openHowToPlay(): void {
    showHowToPlay = true;
    howToPlayPromise = import('../components/HowToPlayModal.svelte');
  }

  function closeHowToPlay(): void {
    showHowToPlay = false;
    howToPlayPromise = null;
  }

  function handleGlobalKeyDown(e: KeyboardEvent): void {
    if (e.defaultPrevented) return;
    if (e.key === 'Escape') {
      if (goalOverlayPlayerId !== null) {
        goalOverlayPlayerId = null;
        return;
      }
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
      if (rulesOpen) {
        rulesOpen = false;
        return;
      }
      if (historyOpen) {
        historyOpen = false;
        return;
      }
      if (session.isReplayMode()) {
        session.setReplayIndex(null);
        return;
      }
      staging.clearDrafts();
      return;
    }

    if (shouldIgnoreGlobalShortcut(e)) return;

    if (
      (e.key === 'h' || e.key === 'H') &&
      inspectedCard === null &&
      goalOverlayPlayerId === null &&
      !showHowToPlay &&
      !feedbackOpen
    ) {
      e.preventDefault();
      rulesOpen = false;
      historyOpen = !historyOpen;
      return;
    }

    if (
      showHowToPlay ||
      feedbackOpen ||
      inspectedCard !== null ||
      goalOverlayPlayerId !== null ||
      rulesOpen ||
      historyOpen ||
      hasBlockingPlaytestOverlay()
    ) {
      return;
    }
    if (session.interactionMode().kind !== 'live-human') return;
    const s = session.getLatestState();

    if (e.code === 'Space' && s.phase.kind === 'move') {
      const stepMoves = session.legalActions().filter((a) => a.type === 'step-move');
      if (stepMoves.length === 1) {
        e.preventDefault();
        session.dispatch(stepMoves[0]!);
      }
      return;
    }

    const rotatable = staging.hasRotatableDraft();
    if ((e.key === 'e' || e.key === 'E' || e.key === 'r' || e.key === 'R') && rotatable) {
      e.preventDefault();
      staging.rotatePreview(1);
    } else if ((e.key === 'q' || e.key === 'Q') && rotatable) {
      e.preventDefault();
      staging.rotatePreview(-1);
    } else if (e.key === 'Enter' && staging.stagedOverlay() !== null) {
      e.preventDefault();
      staging.confirmStagedPreview();
    }
  }

  $effect(() => {
    window.addEventListener('keydown', handleGlobalKeyDown);
    return () => window.removeEventListener('keydown', handleGlobalKeyDown);
  });

  let prevSessionRef: unknown = null;
  $effect(() => {
    const active = session.gameSession();
    if (prevSessionRef !== null && prevSessionRef !== active) {
      untrack(() => {
        goalOverlayPlayerId = null;
        inspectedCard = null;
        historyOpen = false;
        rulesOpen = false;
        feedbackOpen = false;
        showHowToPlay = false;
        howToPlayPromise = null;
        sessionEpoch += 1;
      });
    }
    prevSessionRef = active;
  });

  const isLiveHuman = $derived(session.interactionMode().kind === 'live-human');
  const liveState = $derived(session.state());
  const displayedState = $derived(session.displayedState());
  const overrides = $derived(session.cardFaceOverrides());

  const handInteractionResetKey = $derived(
    `${String(sessionEpoch)}|${session.seed()}|${String(liveState.turn)}|${String(liveState.activePlayerIndex)}|${liveState.phase.kind}`,
  );

  const goalFilter = $derived.by<readonly [PowerName, PowerName] | null>(() => {
    if (!session.highlightGoalMatches()) return null;
    const p = isLiveHuman
      ? session.actingPlayer()
      : (displayedState.players.find((pl) => pl.control === 'human') ?? displayedState.players[0]);
    if (!p || p.goalCardId === null) return null;
    return displayedState.cardsById[p.goalCardId]?.powers ?? null;
  });

  const dockPlayer = $derived.by(() => {
    if (isLiveHuman && session.actingPlayer()) {
      return session.actingPlayer()!;
    }
    const firstHuman = displayedState.players.find((p) => p.control === 'human');
    return firstHuman ?? displayedState.players[displayedState.activePlayerIndex]!;
  });

  const isHandElevated = $derived(
    isLiveHuman &&
      (liveState.phase.kind === 'setup-goal' ||
        liveState.phase.kind === 'pick-goal-from-hand' ||
        liveState.phase.kind === 'trim-hand' ||
        (liveState.phase.kind === 'resolve-power' && liveState.phase.pending.power === 'lust')),
  );

  const disabledHandCardIds = $derived<ReadonlySet<number>>(
    liveState.phase.kind === 'pick-goal-from-hand' && liveState.phase.disallowCardId !== undefined
      ? new Set([liveState.phase.disallowCardId])
      : new Set(),
  );

  const viewerPlayerId = $derived.by<number | null>(() => {
    if (isLiveHuman && session.actingPlayer()) {
      return session.actingPlayer()!.id;
    }
    return displayedState.players.find((p) => p.control === 'human')?.id ?? null;
  });

  const goalOverlayEntry = $derived.by(() => {
    if (goalOverlayPlayerId === null) return null;
    const player = displayedState.players[goalOverlayPlayerId];
    if (!player || player.goalCardId === null) return null;
    const card = displayedState.cardsById[player.goalCardId];
    if (!card) return null;
    const knownHandCards =
      viewerPlayerId !== null && viewerPlayerId !== player.id
        ? player.hand
            .filter((_, idx) => isCardKnownToPlayer(player.handKnownBy, idx, viewerPlayerId))
            .map((cid) => displayedState.cardsById[cid])
            .filter((c): c is NonNullable<typeof c> => Boolean(c))
        : [];
    return { player, card, knownHandCards };
  });

  const inspectedCardDef = $derived(
    inspectedCard ? (displayedState.cardsById[inspectedCard.cardId] ?? null) : null,
  );
</script>

<div class={styles.playViewport}>
  <main class={styles.boardCanvas}>
    <HexBoard
      state={displayedState}
      placementSlots={isLiveHuman ? staging.placementInfo().coords : []}
      previews={isLiveHuman ? staging.placementPreviews() : []}
      onSelectSlot={staging.handleSelectSlot}
      targetableCardKeys={isLiveHuman ? staging.targetableBoardKeys() : EMPTY_COORD_KEYS}
      selectedCardKeys={isLiveHuman ? staging.selectedBoardKeys() : EMPTY_COORD_KEYS}
      dimmedCardKeys={isLiveHuman ? staging.dimmedBoardKeys() : EMPTY_COORD_KEYS}
      onSelectBoardCard={staging.handleSelectBoardCard}
      onInspectBoardCard={(cardId, coord) => {
        inspectedCard = {
          cardId,
          subtitle: `Board card at (${String(coord.q)}, ${String(coord.r)})`,
        };
      }}
      tileHighlights={isLiveHuman ? staging.tileHighlights() : []}
      selectedExplorerStart={
        isLiveHuman ? (staging.explorerDraft() ?? staging.stealthDraft()) : null
      }
      stagedOverlay={staging.stagedOverlay()}
      goalPowerFilter={goalFilter}
      cardBlurbOverrides={overrides.blurbOverrides}
      resetKey={`${String(sessionEpoch)}|${String(session.rewindEpoch())}|${session.replayIndex() === null ? 'live' : String(session.replayIndex())}`}
    />
  </main>

  <FloatingScoreStrip
    state={displayedState}
    {viewerPlayerId}
    aiThinking={ai.aiThinking()}
    isReplayMode={session.isReplayMode()}
    activeGoalPlayerId={goalOverlayPlayerId}
    onSelectPlayerGoal={(playerId) => {
      goalOverlayPlayerId = goalOverlayPlayerId === playerId ? null : playerId;
    }}
  />

  <TableMenuBar
    canUndo={session.history().length > 0}
    {historyOpen}
    historyCount={session.history().length}
    aiSpeed={session.aiSpeed()}
    highlightGoalMatches={session.highlightGoalMatches()}
    settingsHref={session.settingsHref()}
    homeHref={paths.home()}
    activeRulesSummary={session.activeRulesSummary()}
    activeRuleDiffCount={session.activeRuleDiffCount()}
    rulesDrawerOpen={rulesOpen}
    onToggleRulesDrawer={() => {
      historyOpen = false;
      rulesOpen = !rulesOpen;
    }}
    onUndo={session.handleUndo}
    onToggleHistory={() => {
      rulesOpen = false;
      historyOpen = !historyOpen;
    }}
    onChangeAiSpeed={session.changeAiSpeed}
    onToggleHighlightGoals={session.toggleHighlightGoals}
    onOpenHowToPlay={openHowToPlay}
  />

  <div class={styles.bottomDock}>
    <FloatingHandDock
      player={toHandPlayerView(dockPlayer)}
      cardsById={displayedState.cardsById}
      selectedHandCardId={staging.selectedHandCardId()}
      selectedRotation={staging.selectedRotation()}
      interactionResetKey={handInteractionResetKey}
      canLift={isLiveHuman}
      elevated={isHandElevated}
      isReplayMode={session.isReplayMode()}
      showGoalCard={false}
      disabledCardIds={disabledHandCardIds}
      blurbOverrides={overrides.blurbOverrides}
      onSelectHandCard={staging.handleSelectHandCard}
      onRotate={staging.rotatePreview}
      onInspectCard={(cardId, subtitle) => {
        inspectedCard = { cardId, subtitle };
      }}
    />

    <TurnPromptPill
      state={displayedState}
      interactionMode={session.interactionMode()}
      actingPlayer={session.actingPlayer()}
      errorMsg={session.errorMsg()}
      aiSpeed={session.aiSpeed()}
      aiThinking={ai.aiThinking()}
      historyLength={session.history().length}
      legalActions={session.legalActions()}
      currentMoveStep={staging.currentMoveStep()}
      selectedHandCardId={staging.selectedHandCardId()}
      selectedBoardKey1={staging.selectedBoardKey1()}
      selectedBoardKey2={staging.selectedBoardKey2()}
      handElevated={isHandElevated}
      blurbOverrides={overrides.blurbOverrides}
      onDispatch={(act) => {
        session.dispatch(act);
      }}
      onPlayAgain={session.handlePlayAgain}
      savedReplayId={session.savedReplayId()}
      onSaveReplay={() => {
        void session.handleSaveReplay();
      }}
      onOpenFeedback={() => {
        feedbackOpen = true;
      }}
      onStepAi={() => {
        void ai.stepAiOnce();
      }}
      onCancelAndPauseAi={ai.handleCancelAndPauseAi}
      onExitReplay={() => session.setReplayIndex(null)}
      onBranchFromReplay={session.handleBranchFromReplay}
    />
  </div>

  <HistoryDrawer
    open={historyOpen}
    state={toHistoryViewState(displayedState)}
    historyLength={session.history().length}
    replayIndex={session.replayIndex()}
    onSetReplayIndex={session.setReplayIndex}
    onClose={() => {
      historyOpen = false;
    }}
  />

  <ActiveRulesDrawer
    open={rulesOpen}
    seed={session.seed()}
    targetPoints={displayedState.targetPoints}
    playerCount={session.playerCount()}
    ruleset={session.ruleset()}
    presetName={session.presetName()}
    activeRulesSummary={session.activeRulesSummary()}
    settingsHref={session.settingsHref()}
    onClose={() => {
      rulesOpen = false;
    }}
  />

  {#key sessionEpoch}
    <PlaytestFeedbackModal
      open={feedbackOpen}
      seed={session.seed()}
      activeRulesSummary={session.activeRulesSummary()}
      existingReplayId={session.savedReplayId()}
      getReplayJson={session.toReplayJson}
      onSavedReplayId={(id) => session.setSavedReplayId(id)}
      onClose={() => {
        feedbackOpen = false;
      }}
    />
  {/key}

  {#if goalOverlayEntry}
    <GoalCardOverlay
      player={goalOverlayEntry.player}
      card={goalOverlayEntry.card}
      knownHandCards={goalOverlayEntry.knownHandCards}
      targetPoints={displayedState.targetPoints}
      ruleset={displayedState.ruleset}
      blurbOverrides={overrides.blurbOverrides}
      onClose={() => {
        goalOverlayPlayerId = null;
      }}
    />
  {/if}

  {#if inspectedCard && inspectedCardDef}
    <InspectCardModal
      card={inspectedCardDef}
      ruleset={displayedState.ruleset}
      subtitle={inspectedCard.subtitle}
      blurbOverrides={overrides.blurbOverrides}
      onClose={() => {
        inspectedCard = null;
      }}
    />
  {/if}

  {#if showHowToPlay && howToPlayPromise}
    {#await howToPlayPromise}
      <!-- loading guide chunk -->
    {:then mod}
      <mod.default
        ruleset={displayedState.ruleset}
        targetPoints={displayedState.targetPoints}
        onClose={closeHowToPlay}
      />
    {:catch}
      <div class={ui.modalFallbackBackdrop}>
        <div role="alert" class={ui.modalFallbackCard}>
          <p class={ui.modalFallbackText}>Could not load the How to Play guide.</p>
          <div class={ui.modalFallbackActions}>
            <button
              type="button"
              class={ui.btnPrimary}
              onclick={() => {
                howToPlayPromise = import('../components/HowToPlayModal.svelte');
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
</div>
