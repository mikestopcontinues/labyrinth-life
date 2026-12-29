import { getPowerThemeMeta } from '@lablife/contract';
import type { WireSoloAction, WireSoloState } from '@lablife/contract';
import { Lightbulb } from '@lucide/solid';
import { createMemo, For, Show } from 'solid-js';
import { formatSoloOutcomeLabel } from '../controllers/soloAdapters';
import {
  formatSoloCharmHunterDirLabel,
  formatSoloCommandRivalPlaceLabel,
  formatSoloPhilosophySlotLabel,
  formatSoloTargetActorName,
} from '../controllers/soloPowerHelpers';
import type { TableCardView } from '../controllers/tableSessionAdapter';
import { CardChoiceOption } from './PowerPromptPanels';
import styles from './TurnPromptPill.module.css';

const EMPTY_OVERRIDES: Readonly<Record<string, string>> = {};

export type SoloPromptBarProps = {
  readonly state: WireSoloState;
  readonly cardsById: Readonly<Record<number, TableCardView>>;
  readonly legalActions: readonly WireSoloAction[];
  readonly selectedHandCardId: number | null;
  readonly philosophySlots: readonly number[];
  readonly selectedPhilosophySlot: number;
  readonly onSelectPhilosophySlot: (slot: number) => void;
  readonly errorMsg: string | null;
  readonly hintLabel: string | null;
  readonly hintEngine?: 'az' | 'ismcts32' | null;
  readonly hintLoading: boolean;
  readonly onDispatch: (action: WireSoloAction) => void;
  readonly onHint: () => void;
  readonly onRestart: () => void;
  readonly onNewSeed: () => void;
  readonly onExportReplay: () => void;
  readonly onOpenFeedback: () => void;
};

const labelForSoloAction = (state: WireSoloState, a: WireSoloAction): string => {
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
      return `Charm ${formatSoloTargetActorName(state, a.target)} (${a.facing})`;
    case 'power-charm-hunter-dir':
      return formatSoloCharmHunterDirLabel(state, a.hunterIdx, a.edge);
    case 'power-charm-rival-bounce':
      return 'Bounce Auditor';
    case 'power-command-pawn':
      return `Command ${formatSoloTargetActorName(state, a.target)}`;
    case 'power-command-sprint':
      return 'Sprint';
    case 'power-command-rival-place':
      return formatSoloCommandRivalPlaceLabel(a.slot, a.swapOthers);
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

const getTargetedPowerInstruction = (state: WireSoloState): string | null => {
  if (state.phase.kind !== 'resolve-power') return null;
  switch (state.phase.power) {
    case 'brawn':
      return '— pick a board card, then a + hex.';
    case 'logic':
      return '— tap a board card to rotate.';
    case 'deviance':
      return '— pick two board cards to swap.';
    case 'know-how':
      return '— tap an uninhabited board card to remove.';
    case 'creativity':
      return '— pick a hand card, then a board card.';
    case 'stealth':
      return '— tap a highlighted corridor tile.';
    case 'philosophy':
      return '— pick a card from your hand.';
    case 'lust':
      return '— pick a card in hand, then choose its power.';
    case 'charm':
    case 'command':
    case 'curiosity':
    case 'faith':
    case 'greed':
    case 'gusto':
    case 'luck':
    case 'wit':
      return null;
  }
  return state.phase.power satisfies never;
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
  const blindSwapAct = createMemo(() => swapActs().find((a) => a.swap && a.cardId === undefined));
  const crossroadsSwapActs = createMemo(() =>
    swapActs().filter(
      (a): a is Extract<WireSoloAction, { type: 'choose-swap-goal' }> & { cardId: number } =>
        a.swap && a.cardId !== undefined,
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
      <Show when={props.hintLabel}>
        {(hint) => (
          <div class={styles.pill} data-hint-engine={props.hintEngine ?? undefined}>
            {hint()}
          </div>
        )}
      </Show>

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
            <button type="button" class={styles.pillBtn} onClick={props.onNewSeed}>
              New Seed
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
            <Show when={blindSwapAct()}>
              {(act) => (
                <button
                  type="button"
                  class={styles.pillBtn}
                  onClick={() => props.onDispatch(act())}
                >
                  Swap Goal
                </button>
              )}
            </Show>
            <Show when={crossroadsSwapActs().length > 0}>
              <span>or pick a replacement below.</span>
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
            <Show when={getTargetedPowerInstruction(props.state)}>
              {(instr) => <span>{instr()}</span>}
            </Show>
            <Show
              when={
                props.state.phase.kind === 'resolve-power' &&
                props.state.phase.power === 'philosophy' &&
                props.philosophySlots.length > 1
              }
            >
              <div class={styles.btnRow} role="group" aria-label="Target goal slot">
                <For each={props.philosophySlots}>
                  {(slot) => (
                    <button
                      type="button"
                      class={
                        props.selectedPhilosophySlot === slot
                          ? styles.pillPrimaryBtn
                          : styles.pillBtn
                      }
                      aria-pressed={props.selectedPhilosophySlot === slot ? 'true' : 'false'}
                      onClick={() => props.onSelectPhilosophySlot(slot)}
                    >
                      {formatSoloPhilosophySlotLabel(props.state, slot)}
                    </button>
                  )}
                </For>
              </div>
            </Show>
            <div class={styles.btnRow}>
              <For each={simpleResolveActs()}>
                {(act) => (
                  <button
                    type="button"
                    class={styles.pillPrimaryBtn}
                    onClick={() => props.onDispatch(act)}
                  >
                    {labelForSoloAction(props.state, act)}
                  </button>
                )}
              </For>
            </div>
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

        <Show
          when={props.state.phase.kind === 'choose-swap-goal' && crossroadsSwapActs().length > 0}
        >
          <div class={styles.cardChoicePanel} role="region" aria-label="Crossroads goal options">
            <div class={styles.cardChoiceHeader}>
              <strong>Choose a Replacement Goal</strong>
              <span>Select one of the revealed cards, or keep your current Goal.</span>
            </div>
            <div class={styles.cardChoiceGrid}>
              <For each={crossroadsSwapActs()}>
                {(act) => {
                  const card = () => props.cardsById[act.cardId];
                  return (
                    <Show when={card()}>
                      {(c) => (
                        <CardChoiceOption
                          card={c()}
                          clipId={`solo-crossroads-${String(act.cardId)}`}
                          ariaLabel={`Swap goal to ${c().roleName}`}
                          titleOverrides={EMPTY_OVERRIDES}
                          blurbOverrides={EMPTY_OVERRIDES}
                          onSelect={() => props.onDispatch(act)}
                        />
                      )}
                    </Show>
                  );
                }}
              </For>
            </div>
          </div>
        </Show>
      </Show>
    </div>
  );
}
