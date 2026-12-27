import { CANONICAL_POWER_META } from '@lablife/contract';
import type {
  CoordKey,
  GameAction,
  GameState,
  OnlinePolicyViolation,
  PlayerState,
  StepOutcome,
} from '@lablife/engine';
import { CardSvg, PowerPill, SeatDot } from '@lablife/ui';
import { createMemo, For, Show } from 'solid-js';
import { getActivePowerCopy, getCardRolePrintText } from '../rulesetCardCopy';
import type { AiSpeed } from '../search';
import styles from './TurnPromptPill.module.css';
import ui from './ui.module.css';

export type TurnPromptPillProps = {
  readonly state: GameState;
  readonly actingPlayer: PlayerState | null;
  readonly isHumanTurn: boolean;
  readonly errorMsg: string | null;
  readonly policyViolations: readonly OnlinePolicyViolation[];
  readonly aiSpeed: AiSpeed;
  readonly aiThinking: boolean;
  readonly replayIndex: number | null;
  readonly historyLength: number;
  readonly legalActions: readonly GameAction[];
  readonly currentMoveStep: {
    readonly mover: PlayerState;
    readonly step: StepOutcome;
  } | null;
  readonly selectedHandCardId: number | null;
  readonly selectedBoardKey1: CoordKey | null;
  readonly selectedBoardKey2: CoordKey | null;
  readonly titleOverrides: Readonly<Record<string, string>>;
  readonly blurbOverrides: Readonly<Record<string, string>>;
  readonly onDispatch: (action: GameAction) => void;
  readonly onPlayAgain: () => void;
  readonly savedReplayId?: string | null;
  readonly onSaveReplay?: () => void;
  readonly onStepAi: () => void;
  readonly onCancelAndPauseAi: () => void;
  readonly onExitReplay: () => void;
  readonly onBranchFromReplay: () => void;
  readonly onResetToCanonical: () => void;
};

const pluralSteps = (n: number): string => `${n} ${n === 1 ? 'step' : 'steps'}`;

export function TurnPromptPill(props: TurnPromptPillProps) {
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

  const choosePowerActions = createMemo(() =>
    props.legalActions.filter(
      (a): a is Extract<GameAction, { type: 'choose-power' }> => a.type === 'choose-power',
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

  const creativityMarketActions = createMemo(() => {
    const acts = props.legalActions.filter(
      (a): a is Extract<GameAction, { type: 'power-creativity-market' }> =>
        a.type === 'power-creativity-market',
    );
    if (props.selectedHandCardId === null) return acts;
    const filtered = acts.filter((a) => a.handCardId === props.selectedHandCardId);
    return filtered.length > 0 ? filtered : acts;
  });

  const curiosityActions = createMemo(() =>
    props.legalActions.filter(
      (a): a is Extract<GameAction, { type: 'power-curiosity' }> => a.type === 'power-curiosity',
    ),
  );

  const charmOrCommandActions = createMemo(() =>
    props.legalActions.filter(
      (a): a is Extract<GameAction, { type: 'power-charm' | 'power-command' }> =>
        a.type === 'power-charm' || a.type === 'power-command',
    ),
  );

  const faithOrWitActions = createMemo(() =>
    props.legalActions.filter(
      (a): a is Extract<GameAction, { type: 'power-faith' | 'power-wit' }> =>
        a.type === 'power-faith' || a.type === 'power-wit',
    ),
  );

  const exhaustionActions = createMemo(() =>
    props.legalActions.filter(
      (a): a is Extract<GameAction, { type: 'choose-exhaustion' }> =>
        a.type === 'choose-exhaustion',
    ),
  );

  const hasSanctuaryActions = createMemo(() =>
    props.legalActions.some((a) => a.type === 'power-sanctuary'),
  );

  const onlyFizzle = createMemo(() => {
    const acts = props.legalActions;
    return acts.length === 1 && acts[0]!.type === 'power-fizzle';
  });

  const charmHasMultipleFacings = createMemo(() => {
    const seen = new Set<number>();
    for (const a of props.legalActions) {
      if (a.type === 'power-charm') {
        if (seen.has(a.targetPlayerId)) return true;
        seen.add(a.targetPlayerId);
      }
    }
    return false;
  });

  return (
    <div class={styles.promptStack} aria-live="polite">
      <Show when={props.policyViolations.length > 0}>
        <div class={styles.policyAlert} role="alert">
          <span>
            This link requested rules currently disabled online (
            {props.policyViolations.map((v) => v.label).join(', ')}).
          </span>
          <button type="button" class={ui.btnSecondary} onClick={props.onResetToCanonical}>
            Use Canonical Rules
          </button>
        </div>
      </Show>

      <Show when={props.errorMsg}>{(msg) => <div class={styles.errorToast}>{msg()}</div>}</Show>

      {/* Full-card picker for v10 Draw 2 Pick 1 / Crossroads 3 Goal Swaps */}
      <Show when={props.isHumanTurn && selectSwappedGoalPhase()}>
        <div class={styles.cardChoicePanel} role="dialog" aria-label="Choose replacement Goal">
          <div class={styles.cardChoiceHeader}>
            <strong>Choose your new Goal card</strong>
            <span>Click one of the revealed cards to become your Goal.</span>
          </div>
          <div class={styles.cardChoiceGrid}>
            <For each={selectSwappedGoalActions()}>
              {(act) => {
                const card = () => props.state.cardsById[act.cardId]!;
                return (
                  <button
                    type="button"
                    class={styles.cardChoiceBtn}
                    onClick={() => props.onDispatch(act)}
                  >
                    <CardSvg
                      roleText={getCardRolePrintText(card())}
                      powers={card().powers}
                      corridors={card().tiles}
                      roleSpin={card().roleSpin}
                      clipId={`swap-goal-${act.cardId}`}
                      titleOverrides={props.titleOverrides}
                      blurbOverrides={props.blurbOverrides}
                      class={styles.cardChoiceSvg}
                    />
                  </button>
                );
              }}
            </For>
          </div>
        </div>
      </Show>

      {/* Open Market replacement card picker (Wave-B Open2 / Open3) */}
      <Show when={props.isHumanTurn && draftMarketPhase()}>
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
                  <button
                    type="button"
                    class={styles.cardChoiceBtn}
                    aria-label={`Draft ${card().roleName.replace(/\s+/g, ' ').trim()} from market`}
                    onClick={() => props.onDispatch(act)}
                  >
                    <CardSvg
                      roleText={getCardRolePrintText(card())}
                      powers={card().powers}
                      corridors={card().tiles}
                      roleSpin={card().roleSpin}
                      clipId={`draft-market-${act.cardId}`}
                      titleOverrides={props.titleOverrides}
                      blurbOverrides={props.blurbOverrides}
                      class={styles.cardChoiceSvg}
                    />
                  </button>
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
      <Show
        when={
          props.isHumanTurn &&
          resolvePowerPhase()?.pending.power === 'creativity' &&
          creativityMarketActions().length > 0
        }
      >
        <div
          class={styles.cardChoicePanel}
          role="dialog"
          aria-label="Swap hand card with Open Market"
        >
          <div class={styles.cardChoiceHeader}>
            <strong>Creativity — Swap with Open Market (or click a board card)</strong>
            <span>Exchange your selected hand card directly with a face-up market card.</span>
          </div>
          <div class={styles.cardChoiceGrid}>
            <For each={creativityMarketActions()}>
              {(act) => {
                const card = () => props.state.cardsById[act.marketCardId]!;
                return (
                  <button
                    type="button"
                    class={styles.cardChoiceBtn}
                    aria-label={`Swap with market card ${card().roleName.replace(/\s+/g, ' ').trim()}`}
                    onClick={() => props.onDispatch(act)}
                  >
                    <CardSvg
                      roleText={getCardRolePrintText(card())}
                      powers={card().powers}
                      corridors={card().tiles}
                      roleSpin={card().roleSpin}
                      clipId={`creativity-market-${act.marketCardId}`}
                      titleOverrides={props.titleOverrides}
                      blurbOverrides={props.blurbOverrides}
                      class={styles.cardChoiceSvg}
                    />
                  </button>
                );
              }}
            </For>
          </div>
        </div>
      </Show>

      <Show
        when={props.replayIndex !== null}
        fallback={
          <>
            <Show when={gameOverPhase()}>
              {(over) => (
                <div class={`${styles.pill} ${styles.isVictory}`}>
                  <strong>{over().reason}</strong>
                  <Show when={props.onSaveReplay}>
                    {(save) => (
                      <button type="button" class={ui.btnSecondary} onClick={save()}>
                        {props.savedReplayId ? `Saved (${props.savedReplayId})` : 'Save Replay'}
                      </button>
                    )}
                  </Show>
                  <button type="button" class={ui.btnPrimary} onClick={props.onPlayAgain}>
                    Play Again
                  </button>
                </div>
              )}
            </Show>

            <Show when={props.state.phase.kind !== 'game-over' && !props.isHumanTurn}>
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

            <Show when={props.isHumanTurn && !selectSwappedGoalPhase() && !draftMarketPhase()}>
              <div class={styles.pill}>
                <SeatDot color={props.actingPlayer?.color} />

                <Show when={props.state.phase.kind === 'setup-goal'}>
                  <span>
                    <strong>Choose your Goal</strong> — pick a card from your hand below.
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
                  <div class={styles.btnRow}>
                    <span>Choose a power:</span>
                    <For each={choosePowerActions()}>
                      {(act) => {
                        const meta = CANONICAL_POWER_META[act.power];
                        const copy = getActivePowerCopy(act.power, props.state.ruleset);
                        return (
                          <button
                            type="button"
                            class={styles.powerBtn}
                            style={{ background: meta?.hex ?? '#dddddd' }}
                            title={copy.description}
                            onClick={() => props.onDispatch(act)}
                          >
                            <strong>{copy.label}</strong>
                            <span>{copy.blurb}</span>
                          </button>
                        );
                      }}
                    </For>
                    <Show when={props.legalActions.some((a) => a.type === 'decline-power')}>
                      <button
                        type="button"
                        class={styles.pillBtn}
                        onClick={() => props.onDispatch({ type: 'decline-power' })}
                      >
                        Skip
                      </button>
                    </Show>
                  </div>
                </Show>

                <Show when={resolvePowerPhase()}>
                  {(rp) => (
                    <div class={styles.btnRow}>
                      <PowerPill
                        power={rp().pending.power}
                        label={getActivePowerCopy(rp().pending.power, props.state.ruleset).label}
                        title={
                          getActivePowerCopy(rp().pending.power, props.state.ruleset).description
                        }
                      />

                      <Show
                        when={!onlyFizzle()}
                        fallback={
                          <>
                            <span>No legal targets.</span>
                            <button
                              type="button"
                              class={styles.pillBtn}
                              onClick={() => props.onDispatch({ type: 'power-fizzle' })}
                            >
                              Continue
                            </button>
                          </>
                        }
                      >
                        <Show when={rp().pending.power === 'gusto'}>
                          <button
                            type="button"
                            class={styles.pillPrimaryBtn}
                            onClick={() => props.onDispatch({ type: 'power-gusto' })}
                          >
                            Move +5
                          </button>
                        </Show>

                        <Show when={hasSanctuaryActions()}>
                          <For
                            each={props.legalActions.filter(
                              (a): a is Extract<GameAction, { type: 'power-sanctuary' }> =>
                                a.type === 'power-sanctuary',
                            )}
                          >
                            {(act) => {
                              const sm = props.state.ruleset.sanctuaryMode ?? 'self-or-perimeter';
                              const label =
                                sm === 'self-and-perimeter'
                                  ? 'Shield Self + 7-Card Ring'
                                  : sm === 'perimeter-and-inhabitants'
                                    ? 'Shield 7-Card Ring + Explorers'
                                    : sm === 'self-only'
                                      ? 'Shield Self'
                                      : sm === 'perimeter-only'
                                        ? 'Shield 7-Card Ring'
                                        : act.protectPerimeter
                                          ? 'Shield 7-Card Ring'
                                          : 'Shield Self';
                              return (
                                <button
                                  type="button"
                                  class={styles.pillPrimaryBtn}
                                  onClick={() => props.onDispatch(act)}
                                >
                                  {label}
                                </button>
                              );
                            }}
                          </For>
                        </Show>

                        <Show when={rp().pending.power === 'luck'}>
                          <Show when={props.legalActions.some((a) => a.type === 'power-luck')}>
                            <button
                              type="button"
                              class={styles.pillPrimaryBtn}
                              onClick={() => props.onDispatch({ type: 'power-luck' })}
                            >
                              {props.state.ruleset.luckMode === 'top-deck-power'
                                ? 'Flip Top Card Power'
                                : props.state.ruleset.luckMode === 'draw2-keep3'
                                  ? 'Draw 2 (Keep 3)'
                                  : props.state.ruleset.luckMode === 'draw3-keep3'
                                    ? 'Draw 3 (Keep 3)'
                                    : `Replace Hand (${props.state.ruleset.luckDrawCount ?? 3})`}
                            </button>
                          </Show>
                        </Show>

                        <Show when={rp().pending.power === 'greed'}>
                          <button
                            type="button"
                            class={styles.pillPrimaryBtn}
                            onClick={() => props.onDispatch({ type: 'power-greed' })}
                          >
                            Draw &amp; Play Another
                          </button>
                        </Show>

                        <Show when={rp().pending.power === 'curiosity'}>
                          <For each={curiosityActions()}>
                            {(act) => (
                              <button
                                type="button"
                                class={styles.pillPrimaryBtn}
                                onClick={() => props.onDispatch(act)}
                              >
                                Face {act.facing}
                              </button>
                            )}
                          </For>
                        </Show>

                        <Show
                          when={rp().pending.power === 'charm' || rp().pending.power === 'command'}
                        >
                          <span>Choose target:</span>
                          <For each={charmOrCommandActions()}>
                            {(act) => {
                              const target = props.state.players[act.targetPlayerId]!;
                              const suffix =
                                act.type === 'power-charm' && charmHasMultipleFacings()
                                  ? ` (${act.facing})`
                                  : '';
                              return (
                                <button
                                  type="button"
                                  class={styles.pillPrimaryBtn}
                                  onClick={() => props.onDispatch(act)}
                                >
                                  {target.name}
                                  {suffix}
                                </button>
                              );
                            }}
                          </For>
                        </Show>

                        <Show when={rp().pending.power === 'faith' || rp().pending.power === 'wit'}>
                          <For each={faithOrWitActions()}>
                            {(act) => {
                              const copy = getActivePowerCopy(act.power, props.state.ruleset);
                              return (
                                <button
                                  type="button"
                                  class={styles.powerBtn}
                                  style={{
                                    background: CANONICAL_POWER_META[act.power]?.hex ?? '#dddddd',
                                  }}
                                  title={copy.description}
                                  onClick={() => props.onDispatch(act)}
                                >
                                  <strong>{copy.label}</strong>
                                  <span>{copy.blurb}</span>
                                </button>
                              );
                            }}
                          </For>
                        </Show>

                        <Show when={rp().pending.power === 'lust'}>
                          <span>Pick a hand card &amp; power:</span>
                          <For
                            each={props.legalActions.filter(
                              (a): a is Extract<GameAction, { type: 'power-lust' }> =>
                                a.type === 'power-lust' &&
                                a.handCardId === props.selectedHandCardId,
                            )}
                          >
                            {(act) => {
                              const copy = getActivePowerCopy(act.power, props.state.ruleset);
                              return (
                                <button
                                  type="button"
                                  class={styles.powerBtn}
                                  style={{
                                    background: CANONICAL_POWER_META[act.power]?.hex ?? '#dddddd',
                                  }}
                                  title={copy.description}
                                  onClick={() => props.onDispatch(act)}
                                >
                                  <strong>{copy.label}</strong>
                                  <span>{copy.blurb}</span>
                                </button>
                              );
                            }}
                          </For>
                        </Show>

                        <Show when={rp().pending.power === 'philosophy'}>
                          <span>Click a card in your hand to make it your new Goal.</span>
                        </Show>

                        <Show when={rp().pending.power === 'know-how' && !hasSanctuaryActions()}>
                          <span>Click an uninhabited board card to remove it.</span>
                        </Show>

                        <Show when={rp().pending.power === 'stealth'}>
                          <span>Click a highlighted tile across white space, then confirm.</span>
                        </Show>

                        <Show when={rp().pending.power === 'logic'}>
                          <span>
                            {props.selectedBoardKey1
                              ? 'Rotate on the card and confirm.'
                              : 'Click an uninhabited card to rotate.'}
                          </span>
                        </Show>

                        <Show when={rp().pending.power === 'brawn'}>
                          <span>
                            {props.selectedBoardKey1
                              ? 'Click a + slot to move the card.'
                              : 'Click an uninhabited card to move.'}
                          </span>
                        </Show>

                        <Show when={rp().pending.power === 'deviance' && !hasSanctuaryActions()}>
                          <span>
                            {props.selectedBoardKey1 && props.selectedBoardKey2
                              ? 'Adjust rotations on the board and confirm swap.'
                              : props.selectedBoardKey1
                                ? 'Click a second uninhabited card to swap.'
                                : 'Click two uninhabited cards to swap.'}
                          </span>
                        </Show>

                        <Show when={rp().pending.power === 'creativity'}>
                          <span>
                            {props.selectedBoardKey1
                              ? 'Rotate on the card and confirm exchange.'
                              : creativityMarketActions().length > 0
                                ? 'Pick a hand card, then swap with a market card or an uninhabited maze card.'
                                : 'Pick a hand card, then click an uninhabited maze card.'}
                          </span>
                        </Show>
                      </Show>
                    </div>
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
            <strong>Replay</strong> · Step {(props.replayIndex ?? 0) + 1} /{' '}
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
