import { initEngine, type CoordKey, type PowerName } from '@lablife/engine';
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
import { FloatingHandDock } from '../components/FloatingHandDock';
import { FloatingScoreStrip } from '../components/FloatingScoreStrip';
import { HexBoard } from '../components/HexBoard';
import { HistoryDrawer } from '../components/HistoryDrawer';
import { InspectCardModal } from '../components/InspectCardModal';
import { TableMenuBar } from '../components/TableMenuBar';
import { TurnPromptPill } from '../components/TurnPromptPill';
import ui from '../components/ui.module.css';
import { useAiTurnScheduler } from '../controllers/useAiTurnScheduler';
import { usePlaySession } from '../controllers/usePlaySession';
import { useTabletopStaging } from '../controllers/useTabletopStaging';
import { shouldIgnoreGlobalShortcut } from '../playHelpers';
import { paths } from '../routes';
import styles from './PlayPage.module.css';

const HowToPlayModal = lazy(() => import('../components/HowToPlayModal'));

const EMPTY_COORD_KEYS: ReadonlySet<CoordKey> = new Set();
const noop = () => {};
let wasmEngineInitialized = false;

function PlayTabletop() {
  const [historyOpen, setHistoryOpen] = createSignal(false);
  const [showHowToPlay, setShowHowToPlay] = createSignal(false);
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
    toReplayJson: session.toReplayJson,
    actingPlayer: session.actingPlayer,
    aiSpeed: session.aiSpeed,
    isReplayMode: session.isReplayMode,
    hasPolicyViolations: () => session.policyViolations().length > 0,
    pausedByModal: showHowToPlay,
    dispatch: session.dispatch,
    onError: session.setErrorMsg,
    onPauseSpeed: session.persistPausedSpeed,
  });

  const staging = useTabletopStaging({
    session: session.gameSession,
    state: session.state,
    actingPlayer: session.actingPlayer,
    isHumanTurn: session.isHumanTurn,
    isReplayMode: session.isReplayMode,
    hasPolicyViolations: () => session.policyViolations().length > 0,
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
    if (e.key === 'Escape') {
      if (inspectedCard() !== null) {
        setInspectedCard(null);
        return;
      }
      if (showHowToPlay()) {
        setShowHowToPlay(false);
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

    if ((e.key === 'h' || e.key === 'H') && inspectedCard() === null && !showHowToPlay()) {
      e.preventDefault();
      setHistoryOpen((prev) => !prev);
      return;
    }

    if (showHowToPlay() || inspectedCard() !== null || session.isReplayMode()) return;
    const s = session.state();
    if (!session.isHumanTurn()) return;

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

  const goalFilter = createMemo<readonly [PowerName, PowerName] | null>(() => {
    if (!session.highlightGoalMatches()) return null;
    const s = session.displayedState();
    const p =
      !session.isReplayMode() && session.isHumanTurn()
        ? session.actingPlayer()
        : (s.players.find((pl) => pl.control === 'human') ?? s.players[0]);
    if (!p || p.goalCardId === null) return null;
    return s.cardsById[p.goalCardId]!.powers;
  });

  const dockPlayer = createMemo(() => {
    const s = session.displayedState();
    if (!session.isReplayMode() && session.isHumanTurn() && session.actingPlayer()) {
      return session.actingPlayer()!;
    }
    const firstHuman = s.players.find((p) => p.control === 'human');
    return firstHuman ?? s.players[s.activePlayerIndex]!;
  });

  const isHandElevated = createMemo(() => {
    if (session.isReplayMode() || !session.isHumanTurn()) return false;
    const phase = session.state().phase;
    return (
      phase.kind === 'setup-goal' ||
      phase.kind === 'trim-hand' ||
      (phase.kind === 'resolve-power' &&
        (phase.pending.power === 'philosophy' || phase.pending.power === 'lust'))
    );
  });

  return (
    <div class={styles.playViewport}>
      {/* Full-bleed hex tabletop */}
      <main class={styles.boardCanvas}>
        <HexBoard
          state={session.displayedState()}
          placementSlots={session.isReplayMode() ? [] : staging.placementInfo().coords}
          previews={session.isReplayMode() ? [] : staging.placementPreviews()}
          onSelectSlot={staging.handleSelectSlot}
          targetableCardKeys={
            session.isReplayMode() ? EMPTY_COORD_KEYS : staging.targetableBoardKeys()
          }
          selectedCardKeys={session.isReplayMode() ? EMPTY_COORD_KEYS : staging.selectedBoardKeys()}
          dimmedCardKeys={session.isReplayMode() ? EMPTY_COORD_KEYS : staging.dimmedBoardKeys()}
          onSelectBoardCard={staging.handleSelectBoardCard}
          onInspectBoardCard={(cardId, coord) =>
            setInspectedCard({
              cardId,
              subtitle: `Board card at (${coord.q}, ${coord.r})`,
            })
          }
          tileHighlights={session.isReplayMode() ? [] : staging.tileHighlights()}
          selectedExplorerStart={
            session.isReplayMode() ? null : (staging.explorerDraft() ?? staging.stealthDraft())
          }
          stagedOverlay={staging.stagedOverlay()}
          goalPowerFilter={goalFilter()}
          cardTitleOverrides={session.cardFaceOverrides().titleOverrides}
          cardBlurbOverrides={session.cardFaceOverrides().blurbOverrides}
        />
      </main>

      {/* Top-left floating Score Strip */}
      <FloatingScoreStrip
        state={session.displayedState()}
        aiThinking={ai.aiThinking()}
        isReplayMode={session.isReplayMode()}
        onInspectGoalCard={(cardId, ownerName) =>
          setInspectedCard({ cardId, subtitle: `${ownerName}'s Goal card` })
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
        onUndo={session.handleUndo}
        onToggleHistory={() => setHistoryOpen((prev) => !prev)}
        onChangeAiSpeed={session.changeAiSpeed}
        onToggleHighlightGoals={session.toggleHighlightGoals}
        onOpenHowToPlay={() => setShowHowToPlay(true)}
      />

      {/* Transient contextual turn prompt */}
      <TurnPromptPill
        state={session.displayedState()}
        actingPlayer={session.actingPlayer()}
        isHumanTurn={session.isHumanTurn()}
        errorMsg={session.errorMsg()}
        policyViolations={session.policyViolations()}
        aiSpeed={session.aiSpeed()}
        aiThinking={ai.aiThinking()}
        replayIndex={session.replayIndex()}
        historyLength={session.history().length}
        legalActions={session.legalActions()}
        currentMoveStep={staging.currentMoveStep()}
        selectedHandCardId={staging.selectedHandCardId()}
        selectedBoardKey1={staging.selectedBoardKey1()}
        selectedBoardKey2={staging.selectedBoardKey2()}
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
        onStepAi={() => {
          void ai.stepAiOnce();
        }}
        onCancelAndPauseAi={ai.handleCancelAndPauseAi}
        onExitReplay={() => session.setReplayIndex(null)}
        onBranchFromReplay={session.handleBranchFromReplay}
        onResetToCanonical={session.handleResetToCanonical}
      />

      {/* Bottom peeking tactile hand fan + Goal mini-card */}
      <FloatingHandDock
        player={dockPlayer()}
        state={session.displayedState()}
        selectedHandCardId={staging.selectedHandCardId()}
        elevated={isHandElevated()}
        isReplayMode={session.isReplayMode()}
        titleOverrides={session.cardFaceOverrides().titleOverrides}
        blurbOverrides={session.cardFaceOverrides().blurbOverrides}
        onSelectHandCard={staging.handleSelectHandCard}
        onInspectCard={(cardId, subtitle) => setInspectedCard({ cardId, subtitle })}
      />

      {/* Hidden-by-default Turn Log & Replay Drawer (H) */}
      <HistoryDrawer
        open={historyOpen()}
        state={session.displayedState()}
        historyLength={session.history().length}
        replayIndex={session.replayIndex()}
        onSetReplayIndex={session.setReplayIndex}
        onClose={() => setHistoryOpen(false)}
      />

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
            <div
              style={{
                position: 'fixed',
                inset: 0,
                'z-index': 100,
                display: 'grid',
                'place-items': 'center',
                background: 'rgba(14, 14, 17, 0.45)',
                padding: '1rem',
              }}
            >
              <div
                role="alert"
                style={{
                  background: 'var(--bg-surface, #fff)',
                  color: 'var(--ink-primary, #141418)',
                  'border-radius': 'var(--radius-lg, 18px)',
                  border: '1px solid var(--border-subtle, rgba(0, 0, 0, 0.12))',
                  'box-shadow': 'var(--shadow-lg, 0 18px 48px rgba(0, 0, 0, 0.18))',
                  padding: '1.25rem 1.5rem',
                  'max-width': '24rem',
                  width: '100%',
                  'text-align': 'center',
                }}
              >
                <p style={{ margin: '0 0 1rem' }}>Could not load the How to Play guide.</p>
                <div style={{ display: 'flex', 'justify-content': 'center', gap: '0.5rem' }}>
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

export function PlayPage() {
  const [engineReady, setEngineReady] = createSignal(wasmEngineInitialized);
  const [engineError, setEngineError] = createSignal<string | null>(null);
  const [retrySeq, setRetrySeq] = createSignal(0);

  createEffect(
    () => retrySeq(),
    () => {
      if (wasmEngineInitialized) {
        setEngineReady(true);
        return undefined;
      }
      let active = true;
      setEngineError(null);
      void initEngine()
        .then(() => {
          wasmEngineInitialized = true;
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
      <PlayTabletop />
    </Show>
  );
}

export default PlayPage;
