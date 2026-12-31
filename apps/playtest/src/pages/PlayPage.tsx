import { initEngine, isEngineReady, type CoordKey, type PowerName } from '@lablife/engine';
import { useSearchParams } from '@solidjs/router';
import {
  createEffect,
  createMemo,
  createSignal,
  Errored,
  lazy,
  Loading,
  onSettled,
  Show,
} from 'solid-js';
import { ActiveRulesDrawer } from '../components/ActiveRulesDrawer';
import { FloatingHandDock } from '../components/FloatingHandDock';
import { FloatingScoreStrip } from '../components/FloatingScoreStrip';
import { GoalCardOverlay } from '../components/GoalCardOverlay';
import { HexBoard } from '../components/HexBoard';
import { HistoryDrawer } from '../components/HistoryDrawer';
import { InspectCardModal } from '../components/InspectCardModal';
import { PlaytestFeedbackModal } from '../components/PlaytestFeedbackModal';
import { SoloPlayTabletop } from '../components/SoloPlayTabletop';
import { TableMenuBar } from '../components/TableMenuBar';
import { TurnPromptPill } from '../components/TurnPromptPill';
import ui from '../components/ui.module.css';
import { isSoloPresetId } from '../controllers/soloAdapters';
import { toHandPlayerView, toHistoryViewState } from '../controllers/tableSessionAdapter';
import { useAiTurnScheduler } from '../controllers/useAiTurnScheduler';
import { usePlaySession } from '../controllers/usePlaySession';
import { useTabletopStaging } from '../controllers/useTabletopStaging';
import { isCardKnownToPlayer, shouldIgnoreGlobalShortcut } from '../playHelpers';
import { paths } from '../router';
import styles from './PlayPage.module.css';

const HowToPlayModal = lazy(() => import('../components/HowToPlayModal'));

const EMPTY_COORD_KEYS: ReadonlySet<CoordKey> = new Set();
const noop = () => {};

function PlayTabletop() {
  const [historyOpen, setHistoryOpen] = createSignal(false);
  const [rulesOpen, setRulesOpen] = createSignal(false);
  const [feedbackOpen, setFeedbackOpen] = createSignal(false);
  const [showHowToPlay, setShowHowToPlay] = createSignal(false);
  const [goalOverlayPlayerId, setGoalOverlayPlayerId] = createSignal<number | null>(null);
  const [sessionEpoch, setSessionEpoch] = createSignal(0);
  const [inspectedCard, setInspectedCard] = createSignal<{
    readonly cardId: number;
    readonly subtitle?: string;
  } | null>(null);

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
    pausedByModal: () => showHowToPlay() || feedbackOpen(),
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

  const handleGlobalKeyDown = (e: KeyboardEvent) => {
    if (e.defaultPrevented) return;
    if (e.key === 'Escape') {
      if (goalOverlayPlayerId() !== null) {
        setGoalOverlayPlayerId(null);
        return;
      }
      if (inspectedCard() !== null) {
        setInspectedCard(null);
        return;
      }
      if (feedbackOpen()) {
        setFeedbackOpen(false);
        return;
      }
      if (showHowToPlay()) {
        setShowHowToPlay(false);
        return;
      }
      if (rulesOpen()) {
        setRulesOpen(false);
        return;
      }
      if (historyOpen()) {
        setHistoryOpen(false);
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
      inspectedCard() === null &&
      !showHowToPlay() &&
      !feedbackOpen()
    ) {
      e.preventDefault();
      setRulesOpen(false);
      setHistoryOpen((prev) => !prev);
      return;
    }

    if (
      showHowToPlay() ||
      feedbackOpen() ||
      inspectedCard() !== null ||
      goalOverlayPlayerId() !== null
    )
      return;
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
  };

  onSettled(() => {
    window.addEventListener('keydown', handleGlobalKeyDown);
    return () => window.removeEventListener('keydown', handleGlobalKeyDown);
  });

  const isLiveHuman = createMemo(() => session.interactionMode().kind === 'live-human');

  // Dismiss Goal overlay & bump hand reset epoch on any match reset (Play Again, Reset to Canonical, new seed)
  createEffect(
    () => session.gameSession(),
    () => {
      setGoalOverlayPlayerId(null);
      setSessionEpoch((n) => n + 1);
    },
  );

  const handInteractionResetKey = createMemo(() => {
    const s = session.state();
    return `${String(sessionEpoch())}|${session.seed()}|${String(s.turn)}|${String(s.activePlayerIndex)}|${s.phase.kind}`;
  });

  const goalFilter = createMemo<readonly [PowerName, PowerName] | null>(() => {
    if (!session.highlightGoalMatches()) return null;
    const s = session.displayedState();
    const p = isLiveHuman()
      ? session.actingPlayer()
      : (s.players.find((pl) => pl.control === 'human') ?? s.players[0]);
    if (!p || p.goalCardId === null) return null;
    return s.cardsById[p.goalCardId]!.powers;
  });

  const dockPlayer = createMemo(() => {
    const s = session.displayedState();
    if (isLiveHuman() && session.actingPlayer()) {
      return session.actingPlayer()!;
    }
    const firstHuman = s.players.find((p) => p.control === 'human');
    return firstHuman ?? s.players[s.activePlayerIndex]!;
  });

  const isHandElevated = createMemo(() => {
    if (!isLiveHuman()) return false;
    const phase = session.state().phase;
    return (
      phase.kind === 'setup-goal' ||
      phase.kind === 'pick-goal-from-hand' ||
      phase.kind === 'trim-hand' ||
      (phase.kind === 'resolve-power' && phase.pending.power === 'lust')
    );
  });

  const disabledHandCardIds = createMemo<ReadonlySet<number>>(() => {
    const phase = session.state().phase;
    if (phase.kind === 'pick-goal-from-hand' && phase.disallowCardId !== undefined) {
      return new Set([phase.disallowCardId]);
    }
    return new Set();
  });

  const viewerPlayerId = createMemo<number | null>(() => {
    if (isLiveHuman() && session.actingPlayer()) {
      return session.actingPlayer()!.id;
    }
    const firstHuman = session.displayedState().players.find((p) => p.control === 'human');
    return firstHuman?.id ?? null;
  });

  return (
    <div class={styles.playViewport}>
      {/* Full-bleed hex tabletop */}
      <main class={styles.boardCanvas}>
        <HexBoard
          state={session.displayedState()}
          placementSlots={isLiveHuman() ? staging.placementInfo().coords : []}
          previews={isLiveHuman() ? staging.placementPreviews() : []}
          onSelectSlot={staging.handleSelectSlot}
          targetableCardKeys={isLiveHuman() ? staging.targetableBoardKeys() : EMPTY_COORD_KEYS}
          selectedCardKeys={isLiveHuman() ? staging.selectedBoardKeys() : EMPTY_COORD_KEYS}
          dimmedCardKeys={isLiveHuman() ? staging.dimmedBoardKeys() : EMPTY_COORD_KEYS}
          onSelectBoardCard={staging.handleSelectBoardCard}
          onInspectBoardCard={(cardId, coord) =>
            setInspectedCard({
              cardId,
              subtitle: `Board card at (${coord.q}, ${coord.r})`,
            })
          }
          tileHighlights={isLiveHuman() ? staging.tileHighlights() : []}
          selectedExplorerStart={
            isLiveHuman() ? (staging.explorerDraft() ?? staging.stealthDraft()) : null
          }
          stagedOverlay={staging.stagedOverlay()}
          goalPowerFilter={goalFilter()}
          cardTitleOverrides={session.cardFaceOverrides().titleOverrides}
          cardBlurbOverrides={session.cardFaceOverrides().blurbOverrides}
        />
      </main>

      {/* Top-left floating Score Strip with always-visible per-player goal power pills */}
      <FloatingScoreStrip
        state={session.displayedState()}
        viewerPlayerId={viewerPlayerId()}
        aiThinking={ai.aiThinking()}
        isReplayMode={session.isReplayMode()}
        activeGoalPlayerId={goalOverlayPlayerId()}
        onSelectPlayerGoal={(playerId) =>
          setGoalOverlayPlayerId((prev) => (prev === playerId ? null : playerId))
        }
      />

      {/* Top-right floating Utility & Menu Bar */}
      <TableMenuBar
        canUndo={session.history().length > 0}
        historyOpen={historyOpen()}
        historyCount={session.history().length}
        aiSpeed={session.aiSpeed()}
        highlightGoalMatches={session.highlightGoalMatches()}
        settingsHref={session.settingsHref()}
        homeHref={paths()}
        activeRulesSummary={session.activeRulesSummary()}
        activeRuleDiffCount={session.activeRuleDiffCount()}
        rulesDrawerOpen={rulesOpen()}
        onToggleRulesDrawer={() => {
          setHistoryOpen(false);
          setRulesOpen((prev) => !prev);
        }}
        onUndo={session.handleUndo}
        onToggleHistory={() => {
          setRulesOpen(false);
          setHistoryOpen((prev) => !prev);
        }}
        onChangeAiSpeed={session.changeAiSpeed}
        onToggleHighlightGoals={session.toggleHighlightGoals}
        onOpenHowToPlay={() => setShowHowToPlay(true)}
      />

      {/* Bottom dock: tactile hand fan with guidance bar strictly underneath */}
      <div class={styles.bottomDock}>
        <FloatingHandDock
          player={toHandPlayerView(dockPlayer())}
          cardsById={session.displayedState().cardsById}
          selectedHandCardId={staging.selectedHandCardId()}
          selectedRotation={staging.selectedRotation()}
          interactionResetKey={handInteractionResetKey()}
          canLift={isLiveHuman()}
          elevated={isHandElevated()}
          isReplayMode={session.isReplayMode()}
          showGoalCard={false}
          disabledCardIds={disabledHandCardIds()}
          titleOverrides={session.cardFaceOverrides().titleOverrides}
          blurbOverrides={session.cardFaceOverrides().blurbOverrides}
          onSelectHandCard={staging.handleSelectHandCard}
          onRotate={staging.rotatePreview}
          onInspectCard={(cardId, subtitle) => setInspectedCard({ cardId, subtitle })}
        />

        <TurnPromptPill
          state={session.displayedState()}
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
          handElevated={isHandElevated()}
          titleOverrides={session.cardFaceOverrides().titleOverrides}
          blurbOverrides={session.cardFaceOverrides().blurbOverrides}
          onDispatch={(act) => {
            session.dispatch(act);
          }}
          onPlayAgain={session.handlePlayAgain}
          savedReplayId={session.savedReplayId()}
          onSaveReplay={() => {
            void session.handleSaveReplay();
          }}
          onOpenFeedback={() => setFeedbackOpen(true)}
          onStepAi={() => {
            void ai.stepAiOnce();
          }}
          onCancelAndPauseAi={ai.handleCancelAndPauseAi}
          onExitReplay={() => session.setReplayIndex(null)}
          onBranchFromReplay={session.handleBranchFromReplay}
        />
      </div>

      {/* Hidden-by-default Turn Log & Replay Drawer (H) */}
      <HistoryDrawer
        open={historyOpen()}
        state={toHistoryViewState(session.displayedState())}
        historyLength={session.history().length}
        replayIndex={session.replayIndex()}
        onSetReplayIndex={session.setReplayIndex}
        onClose={() => setHistoryOpen(false)}
      />

      {/* Active Rules & Canonical Diff Drawer */}
      <ActiveRulesDrawer
        open={rulesOpen()}
        seed={session.seed()}
        targetPoints={session.displayedState().targetPoints}
        playerCount={session.playerCount()}
        ruleset={session.ruleset()}
        presetName={session.presetName()}
        activeRulesSummary={session.activeRulesSummary()}
        settingsHref={session.settingsHref()}
        onClose={() => setRulesOpen(false)}
      />

      {/* Post-game Playtest Feedback & Rating Flow */}
      <Show when={feedbackOpen()}>
        <PlaytestFeedbackModal
          open={true}
          seed={session.seed()}
          activeRulesSummary={session.activeRulesSummary()}
          existingReplayId={session.savedReplayId()}
          getReplayJson={session.toReplayJson}
          onSavedReplayId={(id) => session.setSavedReplayId(id)}
          onClose={() => setFeedbackOpen(false)}
        />
      </Show>

      {/* Full hexagonal Goal card overlay when tapping a player's pill in the score bar */}
      <Show
        when={(() => {
          const pid = goalOverlayPlayerId();
          if (pid === null) return null;
          const player = session.displayedState().players[pid];
          if (!player || player.goalCardId === null) return null;
          const card = session.displayedState().cardsById[player.goalCardId];
          return card ? { player, card } : null;
        })()}
      >
        {(entry) => {
          const knownHandCards = () => {
            const viewer = viewerPlayerId();
            const pl = entry().player;
            if (viewer === null || viewer === pl.id) return [];
            const s = session.displayedState();
            return pl.hand
              .filter((_, idx) => isCardKnownToPlayer(pl.handKnownBy, idx, viewer))
              .map((cid) => s.cardsById[cid])
              .filter((c): c is NonNullable<typeof c> => Boolean(c));
          };
          return (
            <GoalCardOverlay
              player={entry().player}
              card={entry().card}
              knownHandCards={knownHandCards()}
              targetPoints={session.displayedState().targetPoints}
              ruleset={session.displayedState().ruleset}
              titleOverrides={session.cardFaceOverrides().titleOverrides}
              blurbOverrides={session.cardFaceOverrides().blurbOverrides}
              onClose={() => setGoalOverlayPlayerId(null)}
            />
          );
        }}
      </Show>

      {/* Card Inspect Lightbox */}
      <Show when={inspectedCard()}>
        {(inspected) => {
          const card = () => session.displayedState().cardsById[inspected().cardId];
          return (
            <Show when={card()}>
              {(c) => (
                <InspectCardModal
                  card={c()}
                  ruleset={session.displayedState().ruleset}
                  subtitle={inspected().subtitle}
                  titleOverrides={session.cardFaceOverrides().titleOverrides}
                  blurbOverrides={session.cardFaceOverrides().blurbOverrides}
                  onClose={() => setInspectedCard(null)}
                />
              )}
            </Show>
          );
        }}
      </Show>

      {/* How to Play Primer */}
      <Show when={showHowToPlay()}>
        <Errored
          fallback={(_err, reset) => (
            <div class={ui.modalFallbackBackdrop}>
              <div role="alert" class={ui.modalFallbackCard}>
                <p class={ui.modalFallbackText}>Could not load the How to Play guide.</p>
                <div class={ui.modalFallbackActions}>
                  <button type="button" class={ui.btnPrimary} onClick={reset}>
                    Retry
                  </button>
                  <button
                    type="button"
                    class={ui.btnSecondary}
                    onClick={() => setShowHowToPlay(false)}
                  >
                    Close
                  </button>
                </div>
              </div>
            </div>
          )}
        >
          <Loading fallback={null}>
            <HowToPlayModal
              ruleset={session.displayedState().ruleset}
              targetPoints={session.displayedState().targetPoints}
              onClose={() => setShowHowToPlay(false)}
            />
          </Loading>
        </Errored>
      </Show>
    </div>
  );
}

function PlayPage() {
  const [search] = useSearchParams(paths.play);
  const [engineReady, setEngineReady] = createSignal(isEngineReady());
  const [engineError, setEngineError] = createSignal<string | null>(null);
  const [retrySeq, setRetrySeq] = createSignal(0);

  const isSolo = createMemo(() => search.mode === 'solo' || search.solo !== undefined);
  const soloPresetId = createMemo(() =>
    isSoloPresetId(search.solo) ? search.solo : 'shadow-hunt-clean',
  );
  const soloSeed = createMemo(() => search.seed ?? 'solo-default');

  createEffect(
    () => retrySeq(),
    () => {
      if (isEngineReady()) {
        setEngineReady(true);
        return undefined;
      }
      let active = true;
      setEngineError(null);
      void initEngine()
        .then(() => {
          if (active) setEngineReady(true);
        })
        .catch((err: unknown) => {
          if (active) {
            setEngineError(err instanceof Error ? err.message : String(err));
          }
        });
      return () => {
        active = false;
      };
    },
  );

  return (
    <Show
      when={engineReady()}
      fallback={
        <div class={styles.playViewport}>
          <div class={styles.engineStatus} role="status" aria-live="polite">
            <Show
              when={engineError()}
              fallback={<p class={styles.engineStatusText}>Loading tabletop engine…</p>}
            >
              {(err) => (
                <div class={styles.engineErrorBox} role="alert">
                  <p class={styles.engineStatusText}>Could not load the game engine: {err()}</p>
                  <button
                    type="button"
                    class={styles.engineRetryBtn}
                    onClick={() => setRetrySeq((n) => n + 1)}
                  >
                    Retry
                  </button>
                </div>
              )}
            </Show>
          </div>
        </div>
      }
    >
      <Show when={isSolo()} fallback={<PlayTabletop />}>
        <SoloPlayTabletop presetId={soloPresetId()} seed={soloSeed()} />
      </Show>
    </Show>
  );
}

export default PlayPage;
