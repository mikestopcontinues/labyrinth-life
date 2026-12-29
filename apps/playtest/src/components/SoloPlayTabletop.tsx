import { CANONICAL_ONLINE_RULESET, SOLO_MODE_PRESETS, type SoloPresetId } from '@lablife/engine';
import { createMemo, createSignal, Errored, lazy, Loading, Show } from 'solid-js';
import { useSoloSession } from '../controllers/useSoloSession';
import { paths } from '../router';
import styles from '../pages/PlayPage.module.css';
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

  const presetMeta = createMemo(
    () => SOLO_MODE_PRESETS.find((p) => p.id === props.presetId) ?? SOLO_MODE_PRESETS[0]!,
  );

  const isHandElevated = createMemo(() => {
    const ph = solo.state()?.phase;
    if (!ph) return false;
    return (
      ph.kind === 'choose-swap-goal' ||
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
            selectedExplorerStart={null}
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
          aiSpeed="paused"
          highlightGoalMatches={false}
          settingsHref={paths.settings({ mode: 'solo', solo: props.presetId, seed: props.seed })}
          homeHref={paths()}
          activeRulesSummary={`${presetMeta().title} · 1P Solo`}
          onUndo={solo.handleUndo}
          onToggleHistory={() => setHistoryOpen((prev) => !prev)}
          onChangeAiSpeed={() => {}}
          onToggleHighlightGoals={() => {}}
          onOpenHowToPlay={() => setShowHowToPlay(true)}
        />

        <SoloPromptBar
          state={solo.state()!}
          legalActions={solo.legalActions()}
          selectedHandCardId={solo.selectedHandCardId()}
          errorMsg={solo.errorMsg()}
          hintLabel={solo.hintLabel()}
          hintLoading={solo.hintLoading()}
          onDispatch={solo.dispatch}
          onHint={() => void solo.handleRequestHint()}
          onRestart={solo.handleRestart}
          onExportReplay={solo.handleExportReplay}
          onOpenFeedback={() => setFeedbackOpen(true)}
        />

        <FloatingHandDock
          player={solo.handView()!}
          cardsById={solo.boardViewState()!.cardsById}
          selectedHandCardId={solo.selectedHandCardId()}
          elevated={isHandElevated()}
          isReplayMode={false}
          titleOverrides={EMPTY_OVERRIDES}
          blurbOverrides={EMPTY_OVERRIDES}
          onSelectHandCard={solo.handleSelectHandCard}
          onInspectCard={(cardId, subtitle) => setInspectedCard({ cardId, subtitle })}
        />

        <HistoryDrawer
          open={historyOpen()}
          state={solo.historyView()!}
          historyLength={solo.state()!.actionCount}
          replayIndex={null}
          onSetReplayIndex={() => {}}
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
