import { CANONICAL_ONLINE_RULESET, SOLO_MODE_PRESETS, type SoloPresetId } from '@lablife/engine';
import { useNavigate } from '@solidjs/router';
import { createMemo, createSignal, Errored, lazy, Loading, onSettled, Show } from 'solid-js';
import { buildSoloSearchParams, rollFreshSoloSeed } from '../controllers/soloPowerHelpers';
import { useSoloSession } from '../controllers/useSoloSession';
import styles from '../pages/PlayPage.module.css';
import { shouldIgnoreGlobalShortcut } from '../playHelpers';
import { paths } from '../router';
import { FloatingHandDock } from './FloatingHandDock';
import { HexBoard } from './HexBoard';
import { HistoryDrawer } from './HistoryDrawer';
import { InspectCardModal } from './InspectCardModal';
import { PlaytestFeedbackModal } from './PlaytestFeedbackModal';
import { SoloHudStrip } from './SoloHudStrip';
import { SoloPromptBar } from './SoloPromptBar';
import { TableMenuBar } from './TableMenuBar';
import ui from './ui.module.css';

const HowToPlayModal = lazy(() => import('./HowToPlayModal'));
const EMPTY_OVERRIDES: Readonly<Record<string, string>> = {};

export type SoloPlayTabletopProps = {
  readonly presetId: SoloPresetId;
  readonly seed: string;
};

export function SoloPlayTabletop(props: SoloPlayTabletopProps) {
  const navigate = useNavigate();
  const [historyOpen, setHistoryOpen] = createSignal(false);
  const [feedbackOpen, setFeedbackOpen] = createSignal(false);
  const [showHowToPlay, setShowHowToPlay] = createSignal(false);
  const [inspectedCard, setInspectedCard] = createSignal<{
    readonly cardId: number;
    readonly subtitle?: string;
  } | null>(null);

  const solo = useSoloSession({
    presetId: () => props.presetId,
    seed: () => props.seed,
  });

  const handleNewSeed = () => {
    navigate(paths.play(buildSoloSearchParams(props.presetId, rollFreshSoloSeed())));
  };

  const handleGlobalKeyDown = (e: KeyboardEvent) => {
    if (e.defaultPrevented) return;
    if (e.key === 'Escape') {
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
      if (historyOpen()) {
        setHistoryOpen(false);
        return;
      }
      solo.clearDrafts();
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
      setHistoryOpen((prev) => !prev);
      return;
    }

    if (showHowToPlay() || feedbackOpen() || inspectedCard() !== null) return;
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
  };

  onSettled(() => {
    window.addEventListener('keydown', handleGlobalKeyDown);
    return () => window.removeEventListener('keydown', handleGlobalKeyDown);
  });

  const presetMeta = createMemo(
    () => SOLO_MODE_PRESETS.find((p) => p.id === props.presetId) ?? SOLO_MODE_PRESETS[0]!,
  );

  const handInteractionResetKey = createMemo(() => {
    const st = solo.state();
    const epoch = String(solo.sessionEpoch());
    if (!st) return `${epoch}|${props.presetId}|${props.seed}|loading`;
    return `${epoch}|${props.presetId}|${props.seed}|${String(st.turn)}|${String(st.actionCount)}|${st.phase.kind}`;
  });

  const isHandElevated = createMemo(() => {
    const ph = solo.state()?.phase;
    if (!ph) return false;
    return (
      ph.kind === 'choose-luck-discard' ||
      (ph.kind === 'resolve-power' && (ph.power === 'philosophy' || ph.power === 'lust'))
    );
  });

  return (
    <div class={styles.playViewport}>
      <Show
        when={solo.state() && solo.boardViewState() && solo.handView() && solo.hudSummary()}
        fallback={
          <div class={styles.engineStatus} role="status" aria-live="polite">
            <Show
              when={solo.errorMsg()}
              fallback={<p class={styles.engineStatusText}>Starting {presetMeta().title}…</p>}
            >
              {(err) => (
                <div class={styles.engineErrorBox} role="alert">
                  <p class={styles.engineStatusText}>{err()}</p>
                  <button type="button" class={styles.engineRetryBtn} onClick={solo.handleRestart}>
                    Retry
                  </button>
                </div>
              )}
            </Show>
          </div>
        }
      >
        <main class={styles.boardCanvas}>
          <HexBoard
            state={solo.boardViewState()!}
            placementSlots={solo.placementInfo().coords}
            previews={solo.placementPreviews()}
            onSelectSlot={solo.handleSelectSlot}
            targetableCardKeys={solo.targetableBoardKeys()}
            selectedCardKeys={solo.selectedBoardKeys()}
            dimmedCardKeys={solo.dimmedBoardKeys()}
            onSelectBoardCard={solo.handleSelectBoardCard}
            onInspectBoardCard={(cardId, coord) =>
              setInspectedCard({
                cardId,
                subtitle: `Board card at (${String(coord.q)}, ${String(coord.r)})`,
              })
            }
            tileHighlights={solo.tileHighlights()}
            selectedExplorerStart={solo.stealthDraft()}
            stagedOverlay={solo.stagedOverlay()}
            soloEntities={solo.soloEntities()}
          />
        </main>

        <SoloHudStrip
          title={solo.hudSummary()!.title}
          chips={solo.hudSummary()!.chips}
          openCards={solo.hudSummary()!.openCards}
          cardsById={solo.boardViewState()!.cardsById}
          turn={solo.state()!.turn}
          onInspectCard={(cardId, subtitle) => setInspectedCard({ cardId, subtitle })}
        />

        <TableMenuBar
          canUndo={solo.state()!.actionCount > 0}
          historyOpen={historyOpen()}
          historyCount={solo.state()!.actionCount}
          settingsHref={paths.settings(buildSoloSearchParams(props.presetId, props.seed))}
          homeHref={paths()}
          activeRulesSummary={`${presetMeta().title} · 1P Solo`}
          onUndo={solo.handleUndo}
          onToggleHistory={() => setHistoryOpen((prev) => !prev)}
          onRestartSeed={solo.handleRestart}
          onNewSeed={handleNewSeed}
          onOpenHowToPlay={() => setShowHowToPlay(true)}
          onOpenFeedback={() => setFeedbackOpen(true)}
        />

        {/* Bottom dock: tactile hand fan with guidance bar strictly underneath */}
        <div class={styles.bottomDock}>
          <FloatingHandDock
            player={solo.handView()!}
            cardsById={solo.boardViewState()!.cardsById}
            selectedHandCardId={solo.selectedHandCardId()}
            selectedRotation={solo.selectedRotation()}
            interactionResetKey={handInteractionResetKey()}
            canLift={solo.state()!.phase.kind !== 'game-over'}
            elevated={isHandElevated()}
            isReplayMode={false}
            showGoalCard={true}
            titleOverrides={EMPTY_OVERRIDES}
            blurbOverrides={EMPTY_OVERRIDES}
            onSelectHandCard={solo.handleSelectHandCard}
            onRotate={solo.rotateDraft}
            onInspectCard={(cardId, subtitle) => setInspectedCard({ cardId, subtitle })}
          />

          <SoloPromptBar
            state={solo.state()!}
            cardsById={solo.boardViewState()!.cardsById}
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
            onOpenFeedback={() => setFeedbackOpen(true)}
          />
        </div>

        <HistoryDrawer
          open={historyOpen()}
          state={solo.historyView()!}
          historyLength={solo.state()!.actionCount}
          replayIndex={null}
          onClose={() => setHistoryOpen(false)}
        />

        <Show when={feedbackOpen()}>
          <PlaytestFeedbackModal
            open={true}
            seed={props.seed}
            activeRulesSummary={`${presetMeta().title} · 1P Solo`}
            existingReplayId={solo.savedReplayId()}
            getReplayJson={solo.getReplayJson}
            onSavedReplayId={(id) => solo.setSavedReplayId(id)}
            onClose={() => setFeedbackOpen(false)}
          />
        </Show>

        <Show when={inspectedCard()}>
          {(insp) => {
            const card = () => solo.boardViewState()?.cardsById[insp().cardId];
            return (
              <Show when={card()}>
                {(c) => (
                  <InspectCardModal
                    card={c()}
                    ruleset={CANONICAL_ONLINE_RULESET}
                    subtitle={insp().subtitle}
                    titleOverrides={EMPTY_OVERRIDES}
                    blurbOverrides={EMPTY_OVERRIDES}
                    onClose={() => setInspectedCard(null)}
                  />
                )}
              </Show>
            );
          }}
        </Show>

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
                ruleset={CANONICAL_ONLINE_RULESET}
                targetPoints={solo.state()!.targetPoints}
                onClose={() => setShowHowToPlay(false)}
              />
            </Loading>
          </Errored>
        </Show>
      </Show>
    </div>
  );
}
