import { getPowerThemeMeta, type RulesetSpec } from '@lablife/contract';
import type { CardDef, CoordKey, GameAction, GameState, PowerName } from '@lablife/engine';
import { CardSvg, OUTER_HEX_PATH, PowerPill } from '@lablife/ui';
import { createMemo, createSignal, For, Show } from 'solid-js';
import { getActivePowerCopy, getCardRolePrintText } from '../rulesetCardCopy';
import styles from './TurnPromptPill.module.css';

export type CardChoiceOptionProps = {
  readonly card: CardDef;
  readonly clipId: string;
  readonly ariaLabel?: string;
  readonly selected?: boolean;
  readonly titleOverrides: Readonly<Record<string, string>>;
  readonly blurbOverrides: Readonly<Record<string, string>>;
  readonly onSelect: () => void;
};

export function CardChoiceOption(props: CardChoiceOptionProps) {
  return (
    <div class={styles.cardChoiceHexWrap}>
      <button
        type="button"
        class={styles.cardChoiceBtn}
        aria-label={props.ariaLabel}
        aria-pressed={
          props.selected !== undefined ? (props.selected ? 'true' : 'false') : undefined
        }
        onClick={props.onSelect}
      >
        <CardSvg
          roleText={getCardRolePrintText(props.card)}
          powers={props.card.powers}
          corridors={props.card.tiles}
          roleSpin={props.card.roleSpin}
          clipId={props.clipId}
          titleOverrides={props.titleOverrides}
          blurbOverrides={props.blurbOverrides}
          class={styles.cardChoiceSvg}
        />
      </button>
      <svg class={styles.cardChoiceHexFrame} viewBox="-106 -94 212 188" aria-hidden="true">
        <path d={OUTER_HEX_PATH} class={styles.cardChoiceHexHalo} />
        <path d={OUTER_HEX_PATH} class={styles.cardChoiceHexRing} />
      </svg>
    </div>
  );
}

type PowerOptionButtonProps = {
  readonly power: PowerName;
  readonly ruleset: RulesetSpec;
  readonly onSelect: () => void;
};

function PowerOptionButton(props: PowerOptionButtonProps) {
  const copy = createMemo(() => getActivePowerCopy(props.power, props.ruleset));
  return (
    <button
      type="button"
      class={styles.powerBtn}
      style={{ background: getPowerThemeMeta(props.power)?.hex ?? '#dddddd' }}
      title={copy().description}
      onClick={props.onSelect}
    >
      <strong>{copy().label}</strong>
      <span>{copy().blurb}</span>
    </button>
  );
}

export type ChoosePowerPanelProps = {
  readonly ruleset: RulesetSpec;
  readonly legalActions: readonly GameAction[];
  readonly onDispatch: (action: GameAction) => void;
};

export function ChoosePowerPanel(props: ChoosePowerPanelProps) {
  const choosePowerActions = createMemo(() =>
    props.legalActions.filter(
      (a): a is Extract<GameAction, { type: 'choose-power' }> => a.type === 'choose-power',
    ),
  );
  const canDecline = createMemo(() => props.legalActions.some((a) => a.type === 'decline-power'));

  return (
    <div class={styles.btnRow}>
      <span>Choose a power:</span>
      <For each={choosePowerActions()}>
        {(act) => (
          <PowerOptionButton
            power={act.power}
            ruleset={props.ruleset}
            onSelect={() => props.onDispatch(act)}
          />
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
    </div>
  );
}

export type CharmSwapPanelProps = {
  readonly state: GameState;
  readonly targetPlayerId: number;
  readonly legalActions: readonly GameAction[];
  readonly titleOverrides: Readonly<Record<string, string>>;
  readonly blurbOverrides: Readonly<Record<string, string>>;
  readonly onDispatch: (action: GameAction) => void;
};

export function CharmSwapPanel(props: CharmSwapPanelProps) {
  const [pickedOwnId, setPickedOwnId] = createSignal<number | null>(null);
  const [pickedOppId, setPickedOppId] = createSignal<number | null>(null);

  const actor = () => props.state.players[props.state.activePlayerIndex];
  const target = () => props.state.players[props.targetPlayerId];

  const canSkip = createMemo(() =>
    props.legalActions.some(
      (a) =>
        a.type === 'charm-swap-cards' &&
        (a.ownCardId === undefined || a.ownCardId === null) &&
        (a.targetCardId === undefined || a.targetCardId === null),
    ),
  );

  const matchingSwapAction = createMemo(() => {
    const own = pickedOwnId();
    const opp = pickedOppId();
    if (own === null || opp === null) return null;
    return (
      props.legalActions.find(
        (a): a is Extract<GameAction, { type: 'charm-swap-cards' }> =>
          a.type === 'charm-swap-cards' && a.ownCardId === own && a.targetCardId === opp,
      ) ?? null
    );
  });

  const ownHandIds = createMemo(() => actor()?.hand ?? []);
  const oppHandIds = createMemo(() => target()?.hand ?? []);

  return (
    <div
      class={styles.cardChoicePanel}
      role="dialog"
      aria-label={`Charm Peek & Swap with ${target()?.name ?? 'opponent'}`}
    >
      <div class={styles.cardChoiceHeader}>
        <strong>Charm — Peek &amp; Swap with {target()?.name ?? 'opponent'}</strong>
        <span>
          Their hand is revealed below. Select one card from theirs and one from yours to trade, or
          skip.
        </span>
      </div>
      <div class={styles.cardChoiceGrid} aria-label="Opponent hand">
        <For each={oppHandIds()}>
          {(cardId) => {
            const card = () => props.state.cardsById[cardId]!;
            return (
              <CardChoiceOption
                card={card()}
                clipId={`charm-opp-${cardId}`}
                selected={pickedOppId() === cardId}
                ariaLabel={`Take ${card().roleName.replace(/\s+/g, ' ').trim()}`}
                titleOverrides={props.titleOverrides}
                blurbOverrides={props.blurbOverrides}
                onSelect={() => setPickedOppId((prev) => (prev === cardId ? null : cardId))}
              />
            );
          }}
        </For>
      </div>
      <Show when={ownHandIds().length > 0}>
        <div class={styles.btnRow} aria-label="Your card to give">
          <span>Give:</span>
          <For each={ownHandIds()}>
            {(cardId) => {
              const card = () => props.state.cardsById[cardId];
              const isPicked = () => pickedOwnId() === cardId;
              return (
                <button
                  type="button"
                  class={isPicked() ? styles.pillPrimaryBtn : styles.pillBtn}
                  aria-pressed={isPicked() ? 'true' : 'false'}
                  onClick={() => setPickedOwnId((prev) => (prev === cardId ? null : cardId))}
                >
                  {card()?.roleName.replace(/\s+/g, ' ').trim() ?? `#${cardId}`}
                </button>
              );
            }}
          </For>
        </div>
      </Show>
      <div class={styles.btnRow}>
        <Show when={matchingSwapAction()}>
          {(act) => (
            <button
              type="button"
              class={styles.pillPrimaryBtn}
              onClick={() => props.onDispatch(act())}
            >
              Confirm Swap
            </button>
          )}
        </Show>
        <Show when={canSkip()}>
          <button
            type="button"
            class={styles.pillBtn}
            onClick={() => props.onDispatch({ type: 'charm-swap-cards' })}
          >
            Skip Swap
          </button>
        </Show>
      </div>
    </div>
  );
}

const formatSanctuaryButtonLabel = (
  ruleset: RulesetSpec,
  act: Extract<GameAction, { type: 'power-sanctuary' }>,
): string => {
  if (act.target.kind === 'perimeter') {
    return act.protectSelf ? 'Shield Self + 7-Card Ring' : 'Shield 7-Card Ring';
  }
  if (act.target.kind === 'none') {
    return 'Shield Self';
  }
  return act.protectSelf
    ? `Shield Self + Card #${act.target.cardId}`
    : `Shield Card #${act.target.cardId}`;
};

const formatLuckLabel = (ruleset: RulesetSpec): string => {
  if (ruleset.defense.slot === 'luck') return 'Luck';
  switch (ruleset.defense.luck) {
    case 'draw2-keep3':
      return 'Draw 2 (Keep 3)';
    case 'draw3-keep3':
      return 'Draw 3 (Keep 3)';
    case 'replace-hand':
      return 'Replace Hand (Draw 3)';
    default: {
      const exhaustive: never = ruleset.defense.luck;
      return exhaustive;
    }
  }
};

const stealthPromptText = (stealth: RulesetSpec['stealth']): string => {
  switch (stealth) {
    case 'white-only':
      return 'Click a highlighted tile across white space, then confirm.';
    case 'white-or-same-card':
      return 'Click a whitespace shortcut or same-card tile, then confirm.';
    case 'same-card-only':
      return 'Click a highlighted tile on your current card, then confirm.';
    case 'local-teleport':
      return 'Click any highlighted tile on your card or an adjacent card, then confirm.';
    default: {
      const exhaustive: never = stealth;
      return exhaustive;
    }
  }
};

export type ResolvePowerPanelProps = {
  readonly power: PowerName;
  readonly state: GameState;
  readonly legalActions: readonly GameAction[];
  readonly selectedHandCardId: number | null;
  readonly selectedBoardKey1: CoordKey | null;
  readonly selectedBoardKey2: CoordKey | null;
  readonly onDispatch: (action: GameAction) => void;
};

export function ResolvePowerPanel(props: ResolvePowerPanelProps) {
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

  const sanctuaryActions = createMemo(() =>
    props.legalActions.filter(
      (a): a is Extract<GameAction, { type: 'power-sanctuary' }> => a.type === 'power-sanctuary',
    ),
  );

  const nonCardSanctuaryActions = createMemo(() =>
    sanctuaryActions().filter((a) => a.target.kind !== 'card'),
  );
  const hasCardSanctuaryActions = createMemo(() =>
    sanctuaryActions().some((a) => a.target.kind === 'card'),
  );

  const lustActions = createMemo(() =>
    props.legalActions.filter(
      (a): a is Extract<GameAction, { type: 'power-lust' }> =>
        a.type === 'power-lust' && a.handCardId === props.selectedHandCardId,
    ),
  );

  const hasSanctuaryActions = createMemo(() => sanctuaryActions().length > 0);
  const hasGustoAction = createMemo(() => props.legalActions.some((a) => a.type === 'power-gusto'));
  const hasGreedAction = createMemo(() => props.legalActions.some((a) => a.type === 'power-greed'));
  const hasLuckAction = createMemo(() => props.legalActions.some((a) => a.type === 'power-luck'));
  const hasPhilosophyAction = createMemo(() =>
    props.legalActions.some((a) => a.type === 'power-philosophy'),
  );
  const hasLegalActions = createMemo(() => props.legalActions.length > 0);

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

  const activePowerCopy = createMemo(() => getActivePowerCopy(props.power, props.state.ruleset));

  return (
    <div class={styles.btnRow}>
      <PowerPill
        power={props.power}
        label={activePowerCopy().label}
        title={activePowerCopy().description}
      />

      <Show when={hasLegalActions()}>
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
          <Show when={props.power === 'gusto' && hasGustoAction()}>
            <button
              type="button"
              class={styles.pillPrimaryBtn}
              onClick={() => props.onDispatch({ type: 'power-gusto' })}
            >
              Move +5
            </button>
          </Show>

          <Show when={hasSanctuaryActions()}>
            <For each={nonCardSanctuaryActions()}>
              {(act) => (
                <button
                  type="button"
                  class={styles.pillPrimaryBtn}
                  onClick={() => props.onDispatch(act)}
                >
                  {formatSanctuaryButtonLabel(props.state.ruleset, act)}
                </button>
              )}
            </For>
            <Show when={hasCardSanctuaryActions()}>
              <span>
                {nonCardSanctuaryActions().length > 0
                  ? 'or click an unshielded card on the board to shield it.'
                  : props.state.ruleset.defense.slot !== 'none' &&
                      props.state.ruleset.defense.sanctuary === 'self-and-card'
                    ? 'Click an unshielded card on the board to shield self + that card.'
                    : 'Click an unshielded card on the board to shield it.'}
              </span>
            </Show>
          </Show>

          <Show when={props.power === 'luck' && hasLuckAction()}>
            <button
              type="button"
              class={styles.pillPrimaryBtn}
              onClick={() => props.onDispatch({ type: 'power-luck' })}
            >
              {formatLuckLabel(props.state.ruleset)}
            </button>
          </Show>

          <Show when={props.power === 'greed' && hasGreedAction()}>
            <button
              type="button"
              class={styles.pillPrimaryBtn}
              onClick={() => props.onDispatch({ type: 'power-greed' })}
            >
              Draw &amp; Play Another
            </button>
          </Show>

          <Show
            when={props.power === 'philosophy' && hasPhilosophyAction() && !hasSanctuaryActions()}
          >
            <button
              type="button"
              class={styles.pillPrimaryBtn}
              onClick={() => props.onDispatch({ type: 'power-philosophy' })}
            >
              Swap Goal ({activePowerCopy().blurb})
            </button>
          </Show>

          <Show when={props.power === 'curiosity'}>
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

          <Show when={props.power === 'charm' || props.power === 'command'}>
            <span>Choose target:</span>
            <For each={charmOrCommandActions()}>
              {(act) => {
                const target = props.state.players[act.targetPlayerId]!;
                const suffix =
                  act.type === 'power-charm' && charmHasMultipleFacings() && act.facing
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

          <Show when={props.power === 'faith' || props.power === 'wit'}>
            <For each={faithOrWitActions()}>
              {(act) => (
                <PowerOptionButton
                  power={act.power}
                  ruleset={props.state.ruleset}
                  onSelect={() => props.onDispatch(act)}
                />
              )}
            </For>
          </Show>

          <Show when={props.power === 'lust'}>
            <span>Pick a hand card &amp; power:</span>
            <For each={lustActions()}>
              {(act) => (
                <PowerOptionButton
                  power={act.power}
                  ruleset={props.state.ruleset}
                  onSelect={() => props.onDispatch(act)}
                />
              )}
            </For>
          </Show>

          <Show when={props.power === 'know-how' && !hasSanctuaryActions()}>
            <span>Click an uninhabited board card to remove it.</span>
          </Show>

          <Show when={props.power === 'stealth'}>
            <span>{stealthPromptText(props.state.ruleset.stealth)}</span>
          </Show>

          <Show when={props.power === 'logic'}>
            <span>
              {props.selectedBoardKey1
                ? 'Rotate on the card and confirm.'
                : 'Click an uninhabited card to rotate.'}
            </span>
          </Show>

          <Show when={props.power === 'brawn'}>
            <span>
              {props.selectedBoardKey1
                ? 'Click a + slot to move the card.'
                : 'Click an uninhabited card to move.'}
            </span>
          </Show>

          <Show when={props.power === 'deviance'}>
            <span>
              {props.selectedBoardKey1 && props.selectedBoardKey2
                ? 'Adjust rotations on the board and confirm swap.'
                : props.selectedBoardKey1
                  ? 'Click a second uninhabited card to swap.'
                  : 'Click two uninhabited cards to swap.'}
            </span>
          </Show>

          <Show when={props.power === 'creativity'}>
            <span>
              {props.selectedBoardKey1
                ? 'Rotate on the card and confirm exchange.'
                : 'Pick a hand card, then click an uninhabited maze card.'}
            </span>
          </Show>
        </Show>
      </Show>
    </div>
  );
}
