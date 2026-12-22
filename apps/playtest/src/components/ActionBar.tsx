import {
  flipFacing,
  POWER_META,
  type CoordKey,
  type EdgeIdx,
  type Facing,
  type GameAction,
  type GameState,
  type HexCoord,
  type PlayerState,
  type StepOutcome,
  type TilePos,
} from '@labyrinth-life/engine';
import { PowerPill, SeatDot } from '@labyrinth-life/ui';
import { createMemo, For, Show } from 'solid-js';
import { getActivePowerCopy } from '../rulesetCardCopy';
import type { AiSpeed } from '../search';
import styles from './ActionBar.module.css';
import ui from './ui.module.css';

export type ActionBarProps = {
  readonly state: GameState;
  readonly actingPlayer: PlayerState | null;
  readonly isHumanTurn: boolean;
  readonly errorMsg: string | null;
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
  readonly selectedSlot: HexCoord | null;
  readonly selectedRotation: EdgeIdx;
  readonly explorerDraft: { readonly pos: TilePos; readonly facing: Facing } | null;
  readonly selectedBoardKey1: CoordKey | null;
  readonly selectedBoardKey2: CoordKey | null;
  readonly stealthDraft: { readonly pos: TilePos; readonly facing: Facing } | null;
  readonly onDispatch: (action: GameAction) => void;
  readonly onOpenNewGame: () => void;
  readonly onStepAi: () => void;
  readonly onCancelAndPauseAi: () => void;
  readonly onRotatePreview: (delta: 1 | -1) => void;
  readonly onRotateDevianceCard: (which: 'A' | 'B', delta: 1 | -1) => void;
  readonly onConfirmStagedPreview: () => void;
  readonly onSetExplorerDraft: (
    draft: { readonly pos: TilePos; readonly facing: Facing } | null,
  ) => void;
  readonly onSetStealthDraft: (
    draft: { readonly pos: TilePos; readonly facing: Facing } | null,
  ) => void;
  readonly onExitReplay: () => void;
  readonly onBranchFromReplay: () => void;
};

const pluralSteps = (n: number): string => `${n} ${n === 1 ? 'step' : 'steps'}`;

export function ActionBar(props: ActionBarProps) {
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
    <div class={styles.actionBar}>
      <Show when={props.errorMsg}>{(msg) => <div class={styles.errorToast}>{msg()}</div>}</Show>

      <Show
        when={props.replayIndex !== null}
        fallback={
          <>
            <Show when={gameOverPhase()}>
              {(over) => (
                <div class={`${styles.actionPrompt} ${styles.isVictory}`}>
                  <strong>{over().reason}</strong>
                  <button type="button" class={ui.btnPrimary} onClick={props.onOpenNewGame}>
                    Play Again
                  </button>
                </div>
              )}
            </Show>

            <Show when={props.state.phase.kind !== 'game-over' && !props.isHumanTurn}>
              <div class={styles.actionPrompt}>
                <SeatDot color={props.actingPlayer?.color} />
                <Show when={props.aiThinking}>
                  <span class={styles.thinkingPulse} aria-hidden="true" />
                </Show>
                <span>
                  <strong>{props.actingPlayer?.name}</strong> (
                  {props.actingPlayer?.control.toUpperCase()} AI){' '}
                  {props.aiThinking
                    ? 'is thinking in worker…'
                    : props.aiSpeed === 'paused'
                      ? 'is paused.'
                      : 'is ready…'}
                </span>
                <Show
                  when={props.aiThinking}
                  fallback={
                    <button type="button" class={ui.btnSecondary} onClick={props.onStepAi}>
                      Step Now
                    </button>
                  }
                >
                  <button type="button" class={ui.btnSecondary} onClick={props.onCancelAndPauseAi}>
                    Cancel &amp; Pause
                  </button>
                </Show>
              </div>
            </Show>

            <Show when={props.isHumanTurn}>
              <div class={styles.actionPrompt}>
                <SeatDot color={props.actingPlayer?.color} />
                <strong>{props.actingPlayer?.name}:</strong>

                {/* CHOOSE TURN ORDER */}
                <Show when={props.state.phase.kind === 'choose-turn-order'}>
                  <div class={styles.btnGroup}>
                    <span>Choose your action order for this turn:</span>
                    <button
                      type="button"
                      class={ui.btnPrimary}
                      onClick={() =>
                        props.onDispatch({ type: 'choose-turn-order', order: 'move-first' })
                      }
                    >
                      Move First, Then Play
                    </button>
                    <button
                      type="button"
                      class={ui.btnSecondary}
                      onClick={() =>
                        props.onDispatch({ type: 'choose-turn-order', order: 'play-first' })
                      }
                    >
                      Play Card First, Then Move
                    </button>
                  </div>
                </Show>

                {/* AVATAR ABILITY */}
                <Show when={props.legalActions.some((a) => a.type === 'use-avatar-ability')}>
                  <button
                    type="button"
                    class={ui.btnSecondary}
                    onClick={() => props.onDispatch({ type: 'use-avatar-ability' })}
                  >
                    Use Avatar Ability ({props.actingPlayer?.avatarAbility ?? 'special'})
                  </button>
                </Show>

                {/* SETUP GOAL */}
                <Show when={props.state.phase.kind === 'setup-goal'}>
                  <span>Click a card in your hand below to set as your Goal.</span>
                </Show>

                {/* SETUP PLACE & PLAY CARD */}
                <Show
                  when={
                    props.state.phase.kind === 'setup-place' ||
                    props.state.phase.kind === 'play-card'
                  }
                >
                  <span>
                    Pick a card in hand, click a <code>+</code> hex slot, rotate (<code>Q</code>/
                    <code>E</code>), and confirm.
                  </span>
                  <Show when={props.selectedSlot}>
                    <div class={styles.btnGroup}>
                      <button
                        type="button"
                        class={ui.btnSecondary}
                        onClick={() => props.onRotatePreview(-1)}
                      >
                        ↺ 60°
                      </button>
                      <button
                        type="button"
                        class={ui.btnSecondary}
                        onClick={() => props.onRotatePreview(1)}
                      >
                        ↻ 60°
                      </button>
                      <button
                        type="button"
                        class={ui.btnPrimary}
                        onClick={props.onConfirmStagedPreview}
                      >
                        Confirm Placement
                      </button>
                    </div>
                  </Show>
                </Show>

                {/* SETUP EXPLORER */}
                <Show when={props.state.phase.kind === 'setup-explorer'}>
                  <span>Click any highlighted gray path tile to place your explorer.</span>
                  <Show when={props.explorerDraft}>
                    {(draft) => (
                      <div class={styles.btnGroup}>
                        <button
                          type="button"
                          class={ui.btnSecondary}
                          onClick={() =>
                            props.onSetExplorerDraft({
                              pos: draft().pos,
                              facing: flipFacing(draft().facing),
                            })
                          }
                        >
                          Flip Direction ({draft().facing})
                        </button>
                        <button
                          type="button"
                          class={ui.btnPrimary}
                          onClick={() =>
                            props.onDispatch({
                              type: 'setup-explorer',
                              pos: draft().pos,
                              facing: draft().facing,
                            })
                          }
                        >
                          Place Explorer
                        </button>
                      </div>
                    )}
                  </Show>
                </Show>

                {/* MOVE */}
                <Show when={movePhase()}>
                  {(mp) => (
                    <Show
                      when={stepMoveActions().length > 1}
                      fallback={
                        <div class={styles.btnGroup}>
                          <span>
                            {props.currentMoveStep?.step.kind === 'void'
                              ? `Void ahead — reorient & draw a new goal (${pluralSteps(mp().move.stepsRemaining)} left)`
                              : props.currentMoveStep?.step.kind === 'dead-end'
                                ? `Dead-end ahead — reverse direction (${pluralSteps(mp().move.stepsRemaining)} left)`
                                : `Move forward (${pluralSteps(mp().move.stepsRemaining)} left)`}
                          </span>
                          <button
                            type="button"
                            class={ui.btnPrimary}
                            onClick={() => props.onDispatch({ type: 'step-move' })}
                          >
                            {props.currentMoveStep?.step.kind === 'void'
                              ? 'Enter Void (Space)'
                              : props.currentMoveStep?.step.kind === 'dead-end'
                                ? 'Reverse Direction (Space)'
                                : 'Step Forward (Space)'}
                          </button>
                        </div>
                      }
                    >
                      <div class={styles.btnGroup}>
                        <span>
                          Intersection! Pick branch A or B on the board (
                          {pluralSteps(mp().move.stepsRemaining)} left):
                        </span>
                        <For each={stepMoveActions()}>
                          {(act, idx) => (
                            <button
                              type="button"
                              class={ui.btnPrimary}
                              onClick={() => props.onDispatch(act)}
                            >
                              Branch {idx() === 0 ? 'A' : 'B'} ({act.branch})
                            </button>
                          )}
                        </For>
                      </div>
                    </Show>
                  )}
                </Show>

                {/* CHOOSE VOID GOAL */}
                <Show when={props.state.phase.kind === 'choose-void-goal'}>
                  <div class={styles.btnGroup}>
                    <span>You hit the Void! Keep your current Goal or draw a new one?</span>
                    <button
                      type="button"
                      class={ui.btnPrimary}
                      onClick={() =>
                        props.onDispatch({ type: 'choose-void-goal', swapGoal: false })
                      }
                    >
                      Keep Current Goal
                    </button>
                    <button
                      type="button"
                      class={ui.btnSecondary}
                      onClick={() => props.onDispatch({ type: 'choose-void-goal', swapGoal: true })}
                    >
                      Swap for New Goal
                    </button>
                  </div>
                </Show>

                {/* SELECT SWAPPED GOAL */}
                <Show when={props.state.phase.kind === 'select-swapped-goal'}>
                  <div class={styles.btnGroup}>
                    <span>Choose your new Goal card:</span>
                    <For
                      each={props.legalActions.filter(
                        (a): a is Extract<GameAction, { type: 'select-swapped-goal' }> =>
                          a.type === 'select-swapped-goal',
                      )}
                    >
                      {(act) => {
                        const card = props.state.cardsById[act.cardId];
                        return (
                          <button
                            type="button"
                            class={ui.btnPrimary}
                            onClick={() => props.onDispatch(act)}
                          >
                            {card?.roleName ?? `#${act.cardId}`} (
                            {card ? `${card.powers[0]}/${card.powers[1]}` : ''})
                          </button>
                        );
                      }}
                    </For>
                  </div>
                </Show>

                {/* TRIM HAND */}
                <Show when={props.state.phase.kind === 'trim-hand'}>
                  <div class={styles.btnGroup}>
                    <span>Hand limit reached — choose 1 card to discard:</span>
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
                            class={ui.btnSecondary}
                            onClick={() => props.onDispatch(act)}
                          >
                            Discard {card?.roleName ?? `#${act.cardId}`} (
                            {card ? `${card.powers[0]}/${card.powers[1]}` : ''})
                          </button>
                        );
                      }}
                    </For>
                  </div>
                </Show>

                {/* CHOOSE POWER */}
                <Show when={props.state.phase.kind === 'choose-power'}>
                  <div class={styles.btnGroup}>
                    <span>Choose which power to trigger:</span>
                    <For each={choosePowerActions()}>
                      {(act) => {
                        const meta = POWER_META[act.power];
                        const copy = getActivePowerCopy(act.power, props.state.ruleset);
                        return (
                          <button
                            type="button"
                            class={styles.powerActionBtn}
                            style={{ background: meta.hex }}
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
                        class={ui.btnSecondary}
                        onClick={() => props.onDispatch({ type: 'decline-power' })}
                      >
                        Skip Power
                      </button>
                    </Show>
                  </div>
                </Show>

                {/* RESOLVE POWER */}
                <Show when={resolvePowerPhase()}>
                  {(rp) => (
                    <div class={styles.btnGroup}>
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
                            <span>No legal targets available.</span>
                            <button
                              type="button"
                              class={ui.btnSecondary}
                              onClick={() => props.onDispatch({ type: 'power-fizzle' })}
                            >
                              Fizzle Power
                            </button>
                          </>
                        }
                      >
                        <Show when={rp().pending.power === 'gusto'}>
                          <button
                            type="button"
                            class={ui.btnPrimary}
                            onClick={() => props.onDispatch({ type: 'power-gusto' })}
                          >
                            Move +{props.state.ruleset.gustoSteps} Tiles
                          </button>
                        </Show>

                        <Show when={hasSanctuaryActions()}>
                          <span>Activate Sanctuary shield until your next turn:</span>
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
                                  ? 'Protect Self + 7-Card Perimeter'
                                  : sm === 'perimeter-and-inhabitants'
                                    ? 'Protect 7-Card Perimeter + All Inhabitants'
                                    : sm === 'self-only'
                                      ? 'Protect Self (Immune to Charm/Command)'
                                      : sm === 'perimeter-only'
                                        ? 'Protect 7-Card Perimeter (No Board Mutation)'
                                        : act.protectPerimeter
                                          ? 'Protect Adjacent Ring (No Board Mutation)'
                                          : 'Protect Self (Immune to Charm/Command)';
                              return (
                                <button
                                  type="button"
                                  class={ui.btnPrimary}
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
                              class={ui.btnPrimary}
                              onClick={() => props.onDispatch({ type: 'power-luck' })}
                            >
                              {props.state.ruleset.luckMode === 'top-deck-power'
                                ? 'Flip Top Card (Use Either Power)'
                                : props.state.ruleset.luckMode === 'draw2-keep3'
                                  ? 'Draw 2 Cards (Keep 3)'
                                  : props.state.ruleset.luckMode === 'draw3-keep3'
                                    ? 'Draw 3 Cards (Keep 3)'
                                    : `Discard Hand & Draw ${props.state.ruleset.luckDrawCount ?? 3}`}
                            </button>
                          </Show>
                        </Show>

                        <Show when={rp().pending.power === 'greed'}>
                          <button
                            type="button"
                            class={ui.btnPrimary}
                            onClick={() => props.onDispatch({ type: 'power-greed' })}
                          >
                            Draw &amp; Play Another Card
                          </button>
                        </Show>

                        <Show when={rp().pending.power === 'curiosity'}>
                          <For each={curiosityActions()}>
                            {(act) => (
                              <button
                                type="button"
                                class={ui.btnPrimary}
                                onClick={() => props.onDispatch(act)}
                              >
                                Reorient ({act.facing})
                              </button>
                            )}
                          </For>
                        </Show>

                        <Show
                          when={rp().pending.power === 'charm' || rp().pending.power === 'command'}
                        >
                          <span>
                            {rp().pending.power === 'command'
                              ? `${getActivePowerCopy('command', props.state.ruleset).blurb} — choose target:`
                              : 'Choose target player:'}
                          </span>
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
                                  class={ui.btnPrimary}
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
                          <span>Choose chained power:</span>
                          <For each={faithOrWitActions()}>
                            {(act) => {
                              const copy = getActivePowerCopy(act.power, props.state.ruleset);
                              return (
                                <button
                                  type="button"
                                  class={styles.powerActionBtn}
                                  style={{ background: POWER_META[act.power].hex }}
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
                          <span>Select a card in hand, then pick one of its powers:</span>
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
                                  class={styles.powerActionBtn}
                                  style={{ background: POWER_META[act.power].hex }}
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
                          <span>Click a card in your hand below to become your new Goal.</span>
                        </Show>

                        <Show when={rp().pending.power === 'know-how' && !hasSanctuaryActions()}>
                          <span>Click any glowing uninhabited card on the board to remove it.</span>
                        </Show>

                        <Show when={rp().pending.power === 'stealth'}>
                          <span>Click a highlighted tile across white space, then confirm.</span>
                          <Show when={props.stealthDraft}>
                            {(sd) => (
                              <>
                                <button
                                  type="button"
                                  class={ui.btnSecondary}
                                  onClick={() =>
                                    props.onSetStealthDraft({
                                      pos: sd().pos,
                                      facing: flipFacing(sd().facing),
                                    })
                                  }
                                >
                                  Flip Facing ({sd().facing})
                                </button>
                                <button
                                  type="button"
                                  class={ui.btnPrimary}
                                  onClick={() =>
                                    props.onDispatch({
                                      type: 'power-stealth',
                                      dest: sd().pos,
                                      facing: sd().facing,
                                    })
                                  }
                                >
                                  Jump Here
                                </button>
                              </>
                            )}
                          </Show>
                        </Show>

                        <Show when={rp().pending.power === 'logic'}>
                          <span>
                            {props.selectedBoardKey1
                              ? 'Rotate preview (Q/E) and confirm:'
                              : 'Click an uninhabited card on the board to rotate.'}
                          </span>
                          <Show when={props.selectedBoardKey1}>
                            <button
                              type="button"
                              class={ui.btnSecondary}
                              onClick={() => props.onRotatePreview(-1)}
                            >
                              ↺ 60°
                            </button>
                            <button
                              type="button"
                              class={ui.btnSecondary}
                              onClick={() => props.onRotatePreview(1)}
                            >
                              ↻ 60°
                            </button>
                            <button
                              type="button"
                              class={ui.btnPrimary}
                              onClick={props.onConfirmStagedPreview}
                            >
                              Confirm Rotation ({props.selectedRotation * 60}°)
                            </button>
                          </Show>
                        </Show>

                        <Show when={rp().pending.power === 'brawn'}>
                          <span>
                            {props.selectedBoardKey1
                              ? 'Click a + destination slot, rotate (Q/E), and confirm:'
                              : 'Click an uninhabited card on the board to move.'}
                          </span>
                          <Show when={props.selectedBoardKey1 && props.selectedSlot}>
                            <button
                              type="button"
                              class={ui.btnSecondary}
                              onClick={() => props.onRotatePreview(-1)}
                            >
                              ↺ 60°
                            </button>
                            <button
                              type="button"
                              class={ui.btnSecondary}
                              onClick={() => props.onRotatePreview(1)}
                            >
                              ↻ 60°
                            </button>
                            <button
                              type="button"
                              class={ui.btnPrimary}
                              onClick={props.onConfirmStagedPreview}
                            >
                              Move Card
                            </button>
                          </Show>
                        </Show>

                        <Show when={rp().pending.power === 'deviance' && !hasSanctuaryActions()}>
                          <span>
                            {props.selectedBoardKey1 && props.selectedBoardKey2
                              ? `Swap (${props.selectedBoardKey1}) ↔ (${props.selectedBoardKey2}):`
                              : props.selectedBoardKey1
                                ? 'Now click a second uninhabited card to swap with.'
                                : 'Click two uninhabited cards on the board to swap.'}
                          </span>
                          <Show when={props.selectedBoardKey1 && props.selectedBoardKey2}>
                            <button
                              type="button"
                              class={ui.btnSecondary}
                              onClick={() => props.onRotateDevianceCard('A', 1)}
                            >
                              ↻ Rotate A
                            </button>
                            <button
                              type="button"
                              class={ui.btnSecondary}
                              onClick={() => props.onRotateDevianceCard('B', 1)}
                            >
                              ↻ Rotate B
                            </button>
                            <button
                              type="button"
                              class={ui.btnPrimary}
                              onClick={props.onConfirmStagedPreview}
                            >
                              Confirm Swap
                            </button>
                          </Show>
                        </Show>

                        <Show when={rp().pending.power === 'creativity'}>
                          <span>
                            {props.selectedBoardKey1
                              ? 'Rotate preview (Q/E) and confirm exchange:'
                              : 'Select a hand card, then click an uninhabited maze card:'}
                          </span>
                          <Show when={props.selectedHandCardId !== null && props.selectedBoardKey1}>
                            <button
                              type="button"
                              class={ui.btnSecondary}
                              onClick={() => props.onRotatePreview(-1)}
                            >
                              ↺ 60°
                            </button>
                            <button
                              type="button"
                              class={ui.btnSecondary}
                              onClick={() => props.onRotatePreview(1)}
                            >
                              ↻ 60°
                            </button>
                            <button
                              type="button"
                              class={ui.btnPrimary}
                              onClick={props.onConfirmStagedPreview}
                            >
                              Exchange Card
                            </button>
                          </Show>
                        </Show>
                      </Show>
                    </div>
                  )}
                </Show>

                {/* DRAW EXHAUSTED */}
                <Show when={props.state.phase.kind === 'draw-exhausted'}>
                  <div class={styles.btnGroup}>
                    <span>Draw pile is empty! Choose endgame mode:</span>
                    <For each={exhaustionActions()}>
                      {(act) => (
                        <button
                          type="button"
                          class={ui.btnPrimary}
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
        <div class={`${styles.actionPrompt} ${styles.isReplay}`}>
          <span>
            <strong>Replay Mode:</strong> Viewing step {(props.replayIndex ?? 0) + 1} /{' '}
            {props.historyLength + 1} (Turn {props.state.turn}) — click any board or hand card to
            inspect.
          </span>
          <div class={styles.btnGroup}>
            <button type="button" class={ui.btnPrimary} onClick={props.onExitReplay}>
              Return to Live
            </button>
            <button type="button" class={ui.btnSecondary} onClick={props.onBranchFromReplay}>
              Branch From Here
            </button>
          </div>
        </div>
      </Show>
    </div>
  );
}
