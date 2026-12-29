import { getPowerThemeMeta } from '@lablife/contract';
import type { WireSoloAction, WireSoloState } from '@lablife/contract';
import { Lightbulb } from '@lucide/solid';
import { createMemo, For, Show } from 'solid-js';
import { formatSoloOutcomeLabel } from '../controllers/soloAdapters';
import styles from './TurnPromptPill.module.css';

export type SoloPromptBarProps = {
  readonly state: WireSoloState;
  readonly legalActions: readonly WireSoloAction[];
  readonly selectedHandCardId: number | null;
  readonly errorMsg: string | null;
  readonly hintLabel: string | null;
  readonly hintLoading: boolean;
  readonly onDispatch: (action: WireSoloAction) => void;
  readonly onHint: () => void;
  readonly onRestart: () => void;
  readonly onExportReplay: () => void;
  readonly onOpenFeedback: () => void;
};

const labelForAction = (a: WireSoloAction): string => {
  switch (a.type) {
    case 'power-fizzle':
      return 'Continue';
    case 'power-gusto':
      return 'Move +5';
    case 'power-sanctuary':
      return 'Activate Sanctuary';
    case 'power-luck':
      return 'Draw Luck';
    case 'power-greed':
      return 'Draw & Play';
    case 'power-curiosity':
      return `Face ${a.facing}`;
    case 'power-faith':
    case 'power-wit':
    case 'power-lust':
      return a.power;
    case 'power-charm-pawn':
      return `Charm ${a.target.kind} (${a.facing})`;
    case 'power-charm-hunter-dir':
      return `Turn Hunter ${String(a.hunterIdx + 1)} → e${String(a.edge)}`;
    case 'power-charm-rival-bounce':
      return 'Bounce Auditor';
    case 'power-command-pawn':
      return `Command ${a.target.kind}`;
    case 'power-command-sprint':
      return 'Sprint';
    case 'power-command-rival-place':
      return `Place Auditor Slot ${String(a.slot + 1)}`;
    case 'choose-lead':
    case 'choose-power':
    case 'choose-swap-goal':
    case 'choose-turn-order':
    case 'decline-power':
    case 'discard-luck-card':
    case 'pass-sealed-placement':
    case 'play-card':
    case 'power-brawn':
    case 'power-creativity':
    case 'power-deviance':
    case 'power-know-how':
    case 'power-logic':
    case 'power-philosophy':
    case 'power-stealth':
    case 'step-move':
      return a.type;
  }
  return a satisfies never;
};

export function SoloPromptBar(props: SoloPromptBarProps) {
  const stepActs = createMemo(() =>
    props.legalActions.filter(
      (a): a is Extract<WireSoloAction, { type: 'step-move' }> => a.type === 'step-move',
    ),
  );
  const powerChoices = createMemo(() =>
    props.legalActions.filter(
      (a): a is Extract<WireSoloAction, { type: 'choose-power' }> => a.type === 'choose-power',
    ),
  );
  const canDecline = createMemo(() => props.legalActions.some((a) => a.type === 'decline-power'));
  const canPassSealed = createMemo(() =>
    props.legalActions.some((a) => a.type === 'pass-sealed-placement'),
  );
  const swapActs = createMemo(() =>
    props.legalActions.filter(
      (a): a is Extract<WireSoloAction, { type: 'choose-swap-goal' }> =>
        a.type === 'choose-swap-goal',
    ),
  );
  const simpleResolveActs = createMemo(() =>
    props.legalActions.filter((a) => {
      if (
        a.type === 'power-fizzle' ||
        a.type === 'power-curiosity' ||
        a.type === 'power-gusto' ||
        a.type === 'power-sanctuary' ||
        a.type === 'power-luck' ||
        a.type === 'power-greed' ||
        a.type === 'power-faith' ||
        a.type === 'power-wit' ||
        a.type === 'power-charm-pawn' ||
        a.type === 'power-charm-hunter-dir' ||
        a.type === 'power-charm-rival-bounce' ||
        a.type === 'power-command-pawn' ||
        a.type === 'power-command-sprint' ||
        a.type === 'power-command-rival-place'
      ) {
        return true;
      }
      if (a.type === 'power-lust') return a.handCardId === props.selectedHandCardId;
      return false;
    }),
  );

  return (
    <div class={styles.promptStack} aria-live="polite">
      <Show when={props.errorMsg}>{(msg) => <div class={styles.errorToast}>{msg()}</div>}</Show>
      <Show when={props.hintLabel}>{(hint) => <div class={styles.pill}>{hint()}</div>}</Show>

      <Show
        when={props.state.phase.kind !== 'game-over'}
        fallback={
          <div class={`${styles.pill} ${styles.isVictory}`}>
            <strong>{formatSoloOutcomeLabel(props.state)}</strong>
            <button type="button" class={styles.pillBtn} onClick={props.onExportReplay}>
              Export Replay
            </button>
            <button type="button" class={styles.pillBtn} onClick={props.onOpenFeedback}>
              Rate Match
            </button>
            <button type="button" class={styles.pillPrimaryBtn} onClick={props.onRestart}>
              Play Again
            </button>
          </div>
        }
      >
        <div class={styles.pill}>
          <Show when={props.state.phase.kind === 'choose-lead'}>
            <span>
              <strong>Choose lead twin</strong>
            </span>
            <button
              type="button"
              class={styles.pillPrimaryBtn}
              onClick={() => props.onDispatch({ type: 'choose-lead', primary: true })}
            >
              Twin A
            </button>
            <button
              type="button"
              class={styles.pillBtn}
              onClick={() => props.onDispatch({ type: 'choose-lead', primary: false })}
            >
              Twin B
            </button>
          </Show>

          <Show when={props.state.phase.kind === 'choose-turn-order'}>
            <span>
              <strong>Turn {props.state.turn}</strong>
            </span>
            <button
              type="button"
              class={styles.pillPrimaryBtn}
              onClick={() => props.onDispatch({ type: 'choose-turn-order', playFirst: false })}
            >
              Move First
            </button>
            <button
              type="button"
              class={styles.pillBtn}
              onClick={() => props.onDispatch({ type: 'choose-turn-order', playFirst: true })}
            >
              Play Card First
            </button>
          </Show>

          <Show when={props.state.phase.kind === 'play-card'}>
            <span>
              <strong>Play a card</strong> — tap a <code>+</code> hex.
            </span>
            <Show when={canPassSealed()}>
              <button
                type="button"
                class={styles.pillBtn}
                onClick={() => props.onDispatch({ type: 'pass-sealed-placement' })}
              >
                Pass (Sealed)
              </button>
            </Show>
          </Show>

          <Show when={props.state.phase.kind === 'move'}>
            <span>
              Move {props.state.phase.kind === 'move' ? props.state.phase.stepsRemaining : 0} left
            </span>
            <Show
              when={stepActs().length > 1}
              fallback={
                <Show when={stepActs()[0]}>
                  {(act) => (
                    <button
                      type="button"
                      class={styles.pillPrimaryBtn}
                      onClick={() => props.onDispatch(act())}
                    >
                      Step Forward
                    </button>
                  )}
                </Show>
              }
            >
              <For each={stepActs()}>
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
            </Show>
          </Show>

          <Show when={props.state.phase.kind === 'choose-power'}>
            <span>Power:</span>
            <For each={powerChoices()}>
              {(act) => (
                <button
                  type="button"
                  class={styles.powerBtn}
                  style={{ background: getPowerThemeMeta(act.power)?.hex ?? '#dddddd' }}
                  onClick={() => props.onDispatch(act)}
                >
                  <strong>{act.power}</strong>
                </button>
              )}
            </For>
            <Show when={canDecline()}>
              <button
                type="button"
                class={styles.pillBtn}
                onClick={() => props.onDispatch({ type: 'decline-power' })}
              >
                Skip
              </button>
            </Show>
          </Show>

          <Show when={props.state.phase.kind === 'choose-swap-goal'}>
            <span>Swap Goal?</span>
            <For each={swapActs().filter((a) => !a.swap)}>
              {(act) => (
                <button
                  type="button"
                  class={styles.pillPrimaryBtn}
                  onClick={() => props.onDispatch(act)}
                >
                  Keep
                </button>
              )}
            </For>
            <Show when={swapActs().some((a) => a.swap)}>
              <span>or pick a card in hand.</span>
            </Show>
          </Show>

          <Show when={props.state.phase.kind === 'choose-luck-discard'}>
            <span>
              <strong>Discard</strong> — click a card in hand.
            </span>
          </Show>

          <Show when={props.state.phase.kind === 'resolve-power'}>
            <span>
              <strong>
                {props.state.phase.kind === 'resolve-power' ? props.state.phase.power : ''}
              </strong>
            </span>
            <For each={simpleResolveActs().slice(0, 6)}>
              {(act) => (
                <button
                  type="button"
                  class={styles.pillPrimaryBtn}
                  onClick={() => props.onDispatch(act)}
                >
                  {labelForAction(act)}
                </button>
              )}
            </For>
          </Show>

          <button
            type="button"
            class={styles.pillBtn}
            title="Ask AI for a hint"
            disabled={props.hintLoading}
            onClick={props.onHint}
          >
            <Lightbulb size={13} />
            <span>{props.hintLoading ? '…' : 'Hint'}</span>
          </button>
        </div>
      </Show>
    </div>
  );
}
