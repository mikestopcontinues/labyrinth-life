import { getPowerThemeMeta } from '@lablife/contract';
import type {
  CardDef,
  CoordKey,
  GameAction,
  GameState,
  PowerName,
  RulesetConfig,
} from '@lablife/engine';
import { CardSvg, OUTER_HEX_PATH, PowerPill } from '@lablife/ui';
import { createMemo, For, Show } from 'solid-js';
import { getActivePowerCopy, getCardRolePrintText } from '../rulesetCardCopy';
import styles from './TurnPromptPill.module.css';

export type CreativityMarketAction = Extract<GameAction, { type: 'power-creativity-market' }>;

export type CardChoiceOptionProps = {
  readonly card: CardDef;
  readonly clipId: string;
  readonly ariaLabel?: string;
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
  readonly ruleset: RulesetConfig;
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
  readonly ruleset: RulesetConfig;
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

export type CreativityMarketPanelProps = {
  readonly state: GameState;
  readonly actions: readonly CreativityMarketAction[];
  readonly titleOverrides: Readonly<Record<string, string>>;
  readonly blurbOverrides: Readonly<Record<string, string>>;
  readonly onDispatch: (action: GameAction) => void;
};

export function CreativityMarketPanel(props: CreativityMarketPanelProps) {
  return (
    <div class={styles.cardChoicePanel} role="dialog" aria-label="Swap hand card with Open Market">
      <div class={styles.cardChoiceHeader}>
        <strong>Creativity — Swap with Open Market (or click a board card)</strong>
        <span>Exchange your selected hand card directly with a face-up market card.</span>
      </div>
      <div class={styles.cardChoiceGrid}>
        <For each={props.actions}>
          {(act) => {
            const card = () => props.state.cardsById[act.marketCardId]!;
            return (
              <CardChoiceOption
                card={card()}
                clipId={`creativity-market-${act.marketCardId}`}
                ariaLabel={`Swap with market card ${card().roleName.replace(/\s+/g, ' ').trim()}`}
                titleOverrides={props.titleOverrides}
                blurbOverrides={props.blurbOverrides}
                onSelect={() => props.onDispatch(act)}
              />
            );
          }}
        </For>
      </div>
    </div>
  );
}

const formatSanctuaryLabel = (ruleset: RulesetConfig, protectPerimeter: boolean): string => {
  const sm = ruleset.sanctuaryMode ?? 'self-or-perimeter';
  if (sm === 'self-and-perimeter') return 'Shield Self + 7-Card Ring';
  if (sm === 'perimeter-and-inhabitants') return 'Shield 7-Card Ring + Explorers';
  if (sm === 'self-only') return 'Shield Self';
  if (sm === 'perimeter-only') return 'Shield 7-Card Ring';
  return protectPerimeter ? 'Shield 7-Card Ring' : 'Shield Self';
};

const formatLuckLabel = (ruleset: RulesetConfig): string => {
  if (ruleset.luckMode === 'top-deck-power') return 'Flip Top Card Power';
  if (ruleset.luckMode === 'draw2-keep3') return 'Draw 2 (Keep 3)';
  if (ruleset.luckMode === 'draw3-keep3') return 'Draw 3 (Keep 3)';
  return `Replace Hand (${ruleset.luckDrawCount ?? 3})`;
};

export type ResolvePowerPanelProps = {
  readonly power: PowerName;
  readonly state: GameState;
  readonly legalActions: readonly GameAction[];
  readonly selectedHandCardId: number | null;
  readonly selectedBoardKey1: CoordKey | null;
  readonly selectedBoardKey2: CoordKey | null;
  readonly hasCreativityMarketActions: boolean;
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
            <For each={sanctuaryActions()}>
              {(act) => (
                <button
                  type="button"
                  class={styles.pillPrimaryBtn}
                  onClick={() => props.onDispatch(act)}
                >
                  {formatSanctuaryLabel(props.state.ruleset, act.protectPerimeter)}
                </button>
              )}
            </For>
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
                  act.type === 'power-charm' && charmHasMultipleFacings() ? ` (${act.facing})` : '';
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

          <Show when={props.power === 'philosophy'}>
            <span>Click a card in your hand to make it your new Goal.</span>
          </Show>

          <Show when={props.power === 'know-how' && !hasSanctuaryActions()}>
            <span>Click an uninhabited board card to remove it.</span>
          </Show>

          <Show when={props.power === 'stealth'}>
            <span>Click a highlighted tile across white space, then confirm.</span>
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

          <Show when={props.power === 'deviance' && !hasSanctuaryActions()}>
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
                : props.hasCreativityMarketActions
                  ? 'Pick a hand card, then swap with a market card or an uninhabited maze card.'
                  : 'Pick a hand card, then click an uninhabited maze card.'}
            </span>
          </Show>
        </Show>
      </Show>
    </div>
  );
}
