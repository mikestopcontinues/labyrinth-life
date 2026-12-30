import type { CoordKey, GameAction, GameState, PlayerState, StepOutcome } from '@lablife/engine';
import { SeatDot } from '@lablife/ui';
import { createMemo, For, Show } from 'solid-js';
import type { PlayInteractionMode } from '../controllers/playSessionHelpers';
import type { AiSpeed } from '../search';
import {
  CardChoiceOption,
  ChoosePowerPanel,
  CreativityMarketPanel,
  ResolvePowerPanel,
  type CreativityMarketAction,
} from './PowerPromptPanels';
import styles from './TurnPromptPill.module.css';
import ui from './ui.module.css';

export type TurnPromptPillProps = {
  readonly state: GameState;
  readonly interactionMode: PlayInteractionMode;
  readonly actingPlayer: PlayerState | null;
  readonly errorMsg: string | null;
  readonly aiSpeed: AiSpeed;
  readonly aiThinking: boolean;
  readonly historyLength: number;
  readonly legalActions: readonly GameAction[];
  readonly currentMoveStep: {
    readonly mover: PlayerState;
    readonly step: StepOutcome;
  } | null;
  readonly selectedHandCardId: number | null;
  readonly selectedBoardKey1: CoordKey | null;
  readonly selectedBoardKey2: CoordKey | null;
  readonly handElevated?: boolean;
  readonly titleOverrides: Readonly<Record<string, string>>;
  readonly blurbOverrides: Readonly<Record<string, string>>;
  readonly onDispatch: (action: GameAction) => void;
  readonly onPlayAgain: () => void;
  readonly savedReplayId?: string | null;
  readonly onSaveReplay?: () => void;
  readonly onOpenFeedback?: () => void;
  readonly onStepAi: () => void;
  readonly onCancelAndPauseAi: () => void;
  readonly onExitReplay: () => void;
  readonly onBranchFromReplay: () => void;
  readonly onResetToCanonical: () => void;
};

const pluralSteps = (n: number): string => `${n} ${n === 1 ? 'step' : 'steps'}`;

export function TurnPromptPill(props: TurnPromptPillProps) {
  const isLiveHuman = createMemo(() => props.interactionMode.kind === 'live-human');
  const policyViolations = createMemo(() =>
    props.interactionMode.kind === 'policy-blocked' ? props.interactionMode.violations : [],
  );
  const activeReplayIndex = createMemo(() =>
    props.interactionMode.kind === 'replay' ? props.interactionMode.replayIndex : null,
  );

  const gameOverPhase = createMemo(() => {
    const phase = props.state.phase;
    return phase.kind === 'game-over' ? phase : null;
  });

  const movePhase = createMemo(() => {
    const phase = props.state.phase;
    return phase.kind === 'move' ? phase : null;
  });

  const resolvePowerPhase = createMemo(() => {
    const phase = props.state.phase;
    return phase.kind === 'resolve-power' ? phase : null;
  });

  const selectSwappedGoalPhase = createMemo(() => {
    const phase = props.state.phase;
    return phase.kind === 'select-swapped-goal' ? phase : null;
  });

  const draftMarketPhase = createMemo(() => {
    const phase = props.state.phase;
    return phase.kind === 'draft-market' ? phase : null;
  });

  const playCardPhase = createMemo(() => {
    const phase = props.state.phase;
    return phase.kind === 'play-card' ? phase : null;
  });

  const trimHandPhase = createMemo(() => {
    const phase = props.state.phase;
    return phase.kind === 'trim-hand' ? phase : null;
  });

  const stepMoveActions = createMemo(() =>
    props.legalActions.filter(
      (a): a is Extract<GameAction, { type: 'step-move' }> => a.type === 'step-move',
    ),
  );

  const selectSwappedGoalActions = createMemo(() =>
    props.legalActions.filter(
      (a): a is Extract<GameAction, { type: 'select-swapped-goal' }> =>
        a.type === 'select-swapped-goal',
    ),
  );

  const draftMarketCardActions = createMemo(() =>
    props.legalActions.filter(
      (a): a is Extract<GameAction, { type: 'draft-market-card' }> & { readonly cardId: number } =>
        a.type === 'draft-market-card' && a.cardId !== null,
    ),
  );

  const draftMarketBlindAction = createMemo(
    () =>
      props.legalActions.find(
        (a): a is Extract<GameAction, { type: 'draft-market-card' }> =>
          a.type === 'draft-market-card' && a.cardId === null,
      ) ?? null,
  );

  const canPauseMoveToPlay = createMemo(() =>
    props.legalActions.some((a) => a.type === 'pause-move-to-play'),
  );

  const greedReinventAction = createMemo(() => {
    const acts = props.legalActions.filter(
      (a): a is Extract<GameAction, { type: 'greed-reinvent-goal' }> =>
        a.type === 'greed-reinvent-goal',
    );
    if (acts.length === 0) return null;
    if (props.selectedHandCardId !== null) {
      return acts.find((a) => a.cardId === props.selectedHandCardId) ?? acts[0]!;
    }
    return acts[0]!;
  });

  const creativityMarketActions = createMemo<readonly CreativityMarketAction[]>(() => {
    const acts = props.legalActions.filter(
      (a): a is CreativityMarketAction => a.type === 'power-creativity-market',
    );
    if (props.selectedHandCardId === null) return acts;
    const filtered = acts.filter((a) => a.handCardId === props.selectedHandCardId);
    return filtered.length > 0 ? filtered : acts;
  });

  const exhaustionActions = createMemo(() =>
    props.legalActions.filter(
      (a): a is Extract<GameAction, { type: 'choose-exhaustion' }> =>
        a.type === 'choose-exhaustion',
    ),
  );

  const showSelectSwappedGoalDialog = createMemo(
    () =>
      isLiveHuman() && selectSwappedGoalPhase() !== null && selectSwappedGoalActions().length > 0,
  );

  const showDraftMarketDialog = createMemo(
    () =>
      isLiveHuman() &&
      draftMarketPhase() !== null &&
      (draftMarketCardActions().length > 0 || draftMarketBlindAction() !== null),
  );

  const showCreativityMarketDialog = createMemo(
    () =>
      isLiveHuman() &&
      resolvePowerPhase()?.pending.power === 'creativity' &&
      creativityMarketActions().length > 0,
  );

  return (
    <div
      class={`${styles.promptStack}${props.handElevated ? ` ${styles.isHandElevated}` : ''}`}
      aria-live="polite"
    >
      <Show when={policyViolations().length > 0}>
        <div class={styles.policyAlert} role="alert">
          <span>
            This link requested rules currently disabled online (
            {policyViolations()
              .map((v) => v.label)
              .join(', ')}
            ).
          </span>
          <button type="button" class={ui.btnSecondary} onClick={props.onResetToCanonical}>
            Use Canonical Rules
          </button>
        </div>
      </Show>

      <Show when={props.errorMsg}>{(msg) => <div class={styles.errorToast}>{msg()}</div>}</Show>

      <Show when={props.interactionMode.kind === 'config-loading'}>
        <div class={styles.pill} role="status">
          <span>Loading game configuration…</span>
        </div>
      </Show>

      {/* Full-card picker for v10 Draw 2 Pick 1 / Crossroads 3 Goal Swaps */}
      <Show when={showSelectSwappedGoalDialog()}>
        <div class={styles.cardChoicePanel} role="dialog" aria-label="Choose replacement Goal">
          <div class={styles.cardChoiceHeader}>
            <strong>Choose your new Goal card</strong>
            <span>Click one of the revealed cards to become your Goal.</span>
          </div>
          <div class={styles.cardChoiceGrid}>
            <For each={selectSwappedGoalActions()}>
              {(act) => (
                <CardChoiceOption
                  card={props.state.cardsById[act.cardId]!}
                  clipId={`swap-goal-${act.cardId}`}
                  titleOverrides={props.titleOverrides}
                  blurbOverrides={props.blurbOverrides}
                  onSelect={() => props.onDispatch(act)}
                />
              )}
            </For>
          </div>
        </div>
      </Show>

      {/* Open Market replacement card picker (Wave-B Open2 / Open3) */}
      <Show when={showDraftMarketDialog()}>
        <div class={styles.cardChoicePanel} role="dialog" aria-label="Draft from Open Market">
          <div class={styles.cardChoiceHeader}>
            <strong>Open Market — Draft a card</strong>
            <span>Pick a face-up market card or draw blind from the deck.</span>
          </div>
          <div class={styles.cardChoiceGrid}>
            <For each={draftMarketCardActions()}>
              {(act) => {
                const card = () => props.state.cardsById[act.cardId]!;
                return (
                  <CardChoiceOption
                    card={card()}
                    clipId={`draft-market-${act.cardId}`}
                    ariaLabel={`Draft ${card().roleName.replace(/\s+/g, ' ').trim()} from market`}
                    titleOverrides={props.titleOverrides}
                    blurbOverrides={props.blurbOverrides}
                    onSelect={() => props.onDispatch(act)}
                  />
                );
              }}
            </For>
          </div>
          <Show when={draftMarketBlindAction()}>
            {(blindAct) => (
              <button
                type="button"
                class={styles.pillBtn}
                onClick={() => props.onDispatch(blindAct())}
              >
                Draw Blind from Deck
              </button>
            )}
          </Show>
        </div>
      </Show>

      {/* Creativity Board-or-Market picker when Open Market swap is legal */}
      <Show when={showCreativityMarketDialog()}>
        <CreativityMarketPanel
          state={props.state}
          actions={creativityMarketActions()}
          titleOverrides={props.titleOverrides}
          blurbOverrides={props.blurbOverrides}
          onDispatch={props.onDispatch}
        />
      </Show>

      <Show
        when={activeReplayIndex() !== null}
        fallback={
          <>
            <Show when={props.interactionMode.kind === 'game-over' && gameOverPhase()}>
              {(over) => (
                <div class={`${styles.pill} ${styles.isVictory}`}>
                  <strong>{over().reason}</strong>
                  <Show when={props.onSaveReplay}>
                    <button
                      type="button"
                      class={ui.btnSecondary}
                      onClick={() => props.onSaveReplay?.()}
                    >
                      {props.savedReplayId ? `Saved (${props.savedReplayId})` : 'Save Replay'}
                    </button>
                  </Show>
                  <Show when={props.onOpenFeedback}>
                    <button
                      type="button"
                      class={ui.btnSecondary}
                      onClick={() => props.onOpenFeedback?.()}
                    >
                      Rate Match
                    </button>
                  </Show>
                  <button type="button" class={ui.btnPrimary} onClick={props.onPlayAgain}>
                    Play Again
                  </button>
                </div>
              )}
            </Show>

            <Show when={props.interactionMode.kind === 'live-ai'}>
              <div class={styles.pill}>
                <SeatDot color={props.actingPlayer?.color} />
                <Show when={props.aiThinking}>
                  <span class={styles.thinkingDot} aria-hidden="true" />
                </Show>
                <span>
                  <strong>{props.actingPlayer?.name}</strong>{' '}
                  {props.aiThinking
                    ? 'is thinking…'
                    : props.aiSpeed === 'paused'
                      ? 'is paused'
                      : 'is up next'}
                </span>
                <Show
                  when={props.aiThinking}
                  fallback={
                    <button type="button" class={styles.pillBtn} onClick={props.onStepAi}>
                      Step
                    </button>
                  }
                >
                  <button type="button" class={styles.pillBtn} onClick={props.onCancelAndPauseAi}>
                    Pause
                  </button>
                </Show>
              </div>
            </Show>

            <Show
              when={
                isLiveHuman() &&
                props.legalActions.length > 0 &&
                !showSelectSwappedGoalDialog() &&
                !showDraftMarketDialog()
              }
            >
              <div class={styles.pill}>
                <SeatDot color={props.actingPlayer?.color} />

                <Show when={props.state.phase.kind === 'setup-goal'}>
                  <span>
                    <strong>Choose your Goal</strong> — pick a card from your hand above.
                  </span>
                </Show>

                <Show when={props.state.phase.kind === 'setup-place'}>
                  <span>
                    <strong>Place starting card</strong> — tap a <code>+</code> hex on the table.
                  </span>
                </Show>

                <Show when={props.state.phase.kind === 'setup-explorer'}>
                  <span>
                    <strong>Place your explorer</strong> — tap any path tile on the maze.
                  </span>
                </Show>

                <Show when={props.state.phase.kind === 'choose-turn-order'}>
                  <span>
                    <strong>Your turn</strong> — move 5 steps or place a card.
                  </span>
                  <div class={styles.btnRow}>
                    <button
                      type="button"
                      class={styles.pillPrimaryBtn}
                      onClick={() =>
                        props.onDispatch({ type: 'choose-turn-order', order: 'move-first' })
                      }
                    >
                      Move First
                    </button>
                    <button
                      type="button"
                      class={styles.pillBtn}
                      onClick={() =>
                        props.onDispatch({ type: 'choose-turn-order', order: 'play-first' })
                      }
                    >
                      Play Card First
                    </button>
                  </div>
                </Show>

                <Show when={playCardPhase()}>
                  {(pc) => (
                    <div class={styles.btnRow}>
                      <span>
                        <strong>{pc().isGreedBonus ? 'Greed bonus play' : 'Play a card'}</strong> —
                        pick from hand and tap a <code>+</code> hex
                        {greedReinventAction() ? ' or reinvent your Goal.' : '.'}
                      </span>
                      <Show when={greedReinventAction()}>
                        {(reinv) => {
                          const card = () => props.state.cardsById[reinv().cardId];
                          return (
                            <button
                              type="button"
                              class={styles.pillBtn}
                              onClick={() => props.onDispatch(reinv())}
                            >
                              Swap{' '}
                              {card()?.roleName.replace(/\s+/g, ' ').trim() ?? `#${reinv().cardId}`}{' '}
                              into Goal
                            </button>
                          );
                        }}
                      </Show>
                    </div>
                  )}
                </Show>

                <Show when={movePhase()}>
                  {(mp) => (
                    <Show
                      when={stepMoveActions().length > 1}
                      fallback={
                        <div class={styles.btnRow}>
                          <span>
                            {props.currentMoveStep?.step.kind === 'void'
                              ? `Void ahead (${pluralSteps(mp().move.stepsRemaining)} left)`
                              : props.currentMoveStep?.step.kind === 'dead-end'
                                ? `Dead-end ahead (${pluralSteps(mp().move.stepsRemaining)} left)`
                                : `Move ${pluralSteps(mp().move.stepsRemaining)}`}
                          </span>
                          <button
                            type="button"
                            class={styles.pillPrimaryBtn}
                            onClick={() => props.onDispatch({ type: 'step-move' })}
                          >
                            {props.currentMoveStep?.step.kind === 'void'
                              ? 'Enter Void (Space)'
                              : props.currentMoveStep?.step.kind === 'dead-end'
                                ? 'Reverse (Space)'
                                : 'Step Forward (Space)'}
                          </button>
                          <Show when={canPauseMoveToPlay()}>
                            <button
                              type="button"
                              class={styles.pillBtn}
                              onClick={() => props.onDispatch({ type: 'pause-move-to-play' })}
                            >
                              Play Card Mid-Stride
                            </button>
                          </Show>
                        </div>
                      }
                    >
                      <div class={styles.btnRow}>
                        <span>Pick fork ({pluralSteps(mp().move.stepsRemaining)} left):</span>
                        <For each={stepMoveActions()}>
                          {(act, idx) => (
                            <button
                              type="button"
                              class={styles.pillPrimaryBtn}
                              onClick={() => props.onDispatch(act)}
                            >
                              Branch {idx() === 0 ? 'A' : 'B'}
                            </button>
                          )}
                        </For>
                        <Show when={canPauseMoveToPlay()}>
                          <button
                            type="button"
                            class={styles.pillBtn}
                            onClick={() => props.onDispatch({ type: 'pause-move-to-play' })}
                          >
                            Play Card Mid-Stride
                          </button>
                        </Show>
                      </div>
                    </Show>
                  )}
                </Show>

                <Show when={props.state.phase.kind === 'choose-void-goal'}>
                  <div class={styles.btnRow}>
                    <span>
                      <strong>Void</strong> — keep your Goal or swap for a new one?
                    </span>
                    <button
                      type="button"
                      class={styles.pillPrimaryBtn}
                      onClick={() =>
                        props.onDispatch({ type: 'choose-void-goal', swapGoal: false })
                      }
                    >
                      Keep Goal
                    </button>
                    <button
                      type="button"
                      class={styles.pillBtn}
                      onClick={() => props.onDispatch({ type: 'choose-void-goal', swapGoal: true })}
                    >
                      Swap Goal
                    </button>
                  </div>
                </Show>

                <Show when={trimHandPhase()}>
                  {(th) => (
                    <div class={styles.btnRow}>
                      <span>
                        <strong>Trim hand</strong> — click a card to discard down to {th().maxHand}:
                      </span>
                      <For
                        each={props.legalActions.filter(
                          (a): a is Extract<GameAction, { type: 'discard-hand-card' }> =>
                            a.type === 'discard-hand-card',
                        )}
                      >
                        {(act) => {
                          const card = props.state.cardsById[act.cardId];
                          return (
                            <button
                              type="button"
                              class={styles.pillBtn}
                              onClick={() => props.onDispatch(act)}
                            >
                              Discard{' '}
                              {card?.roleName.replace(/\s+/g, ' ').trim() ?? `#${act.cardId}`}
                            </button>
                          );
                        }}
                      </For>
                    </div>
                  )}
                </Show>

                <Show when={props.state.phase.kind === 'choose-power'}>
                  <ChoosePowerPanel
                    ruleset={props.state.ruleset}
                    legalActions={props.legalActions}
                    onDispatch={props.onDispatch}
                  />
                </Show>

                <Show when={resolvePowerPhase()}>
                  {(rp) => (
                    <ResolvePowerPanel
                      power={rp().pending.power}
                      state={props.state}
                      legalActions={props.legalActions}
                      selectedHandCardId={props.selectedHandCardId}
                      selectedBoardKey1={props.selectedBoardKey1}
                      selectedBoardKey2={props.selectedBoardKey2}
                      hasCreativityMarketActions={creativityMarketActions().length > 0}
                      onDispatch={props.onDispatch}
                    />
                  )}
                </Show>

                <Show when={props.state.phase.kind === 'draw-exhausted'}>
                  <div class={styles.btnRow}>
                    <span>Deck empty — choose endgame:</span>
                    <For each={exhaustionActions()}>
                      {(act) => (
                        <button
                          type="button"
                          class={styles.pillPrimaryBtn}
                          onClick={() => props.onDispatch(act)}
                        >
                          {act.mode === 'sudden-death' ? 'Sudden Death' : 'Armageddon'}
                        </button>
                      )}
                    </For>
                  </div>
                </Show>
              </div>
            </Show>
          </>
        }
      >
        <div class={`${styles.pill} ${styles.isReplay}`}>
          <span>
            <strong>Replay</strong> · Step {(activeReplayIndex() ?? 0) + 1} /{' '}
            {props.historyLength + 1} (T{props.state.turn})
          </span>
          <div class={styles.btnRow}>
            <button type="button" class={styles.pillPrimaryBtn} onClick={props.onExitReplay}>
              Return to Live
            </button>
            <button type="button" class={styles.pillBtn} onClick={props.onBranchFromReplay}>
              Branch From Here
            </button>
          </div>
        </div>
      </Show>
    </div>
  );
}
