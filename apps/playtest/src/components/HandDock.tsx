import { POWER_META, type GameState, type PlayerState } from '@labyrinth-life/engine';
import { CardSvg, PowerPill } from '@labyrinth-life/ui';
import { For, Show } from 'solid-js';
import { getActivePowerCopy, getPowerPillLabel } from '../rulesetCardCopy';
import styles from './HandDock.module.css';

export type HandDockProps = {
  readonly player: PlayerState;
  readonly state: GameState;
  readonly selectedHandCardId: number | null;
  readonly isReplayMode: boolean;
  readonly titleOverrides: Readonly<Record<string, string>>;
  readonly blurbOverrides: Readonly<Record<string, string>>;
  readonly onSelectHandCard: (cardId: number) => void;
  readonly onInspectCard: (cardId: number, subtitle: string) => void;
};

export function HandDock(props: HandDockProps) {
  return (
    <section class={styles.handDock}>
      <div class={styles.handHeader}>
        <span>
          <strong>{props.player.name}&rsquo;s Hand</strong> ({props.player.hand.length} cards)
        </span>
        <Show when={props.player.goalCardId !== null ? props.player.goalCardId : null}>
          {(gid) => {
            const goal = () => props.state.cardsById[gid()]!;
            return (
              <span class={styles.goalInline}>
                Goal:
                <PowerPill
                  power={goal().powers[0]}
                  label={getPowerPillLabel(goal().powers[0], props.state.ruleset)}
                  title={getActivePowerCopy(goal().powers[0], props.state.ruleset).description}
                />
                <PowerPill
                  power={goal().powers[1]}
                  label={getPowerPillLabel(goal().powers[1], props.state.ruleset)}
                  title={getActivePowerCopy(goal().powers[1], props.state.ruleset).description}
                />
              </span>
            );
          }}
        </Show>
      </div>
      <div class={styles.handCards}>
        <For each={props.player.hand}>
          {(cardId) => {
            const card = () => props.state.cardsById[cardId]!;
            const isSelected = () => !props.isReplayMode && props.selectedHandCardId === cardId;
            return (
              <button
                type="button"
                class={`${styles.handCardBtn}${isSelected() ? ` ${styles.isSelected}` : ''}`}
                onClick={() => {
                  if (props.isReplayMode) {
                    props.onInspectCard(cardId, `${props.player.name}'s hand (replay)`);
                    return;
                  }
                  props.onSelectHandCard(cardId);
                }}
              >
                <CardSvg
                  roleText={card().roleName}
                  powers={card().powers}
                  corridors={card().tiles}
                  roleSpin={card().roleSpin}
                  clipId={`hand-${cardId}`}
                  titleOverrides={props.titleOverrides}
                  blurbOverrides={props.blurbOverrides}
                />
                <div class={styles.handCardMeta}>
                  <span
                    class={styles.powerDot}
                    style={{ background: POWER_META[card().powers[0]].hex }}
                    title={getActivePowerCopy(card().powers[0], props.state.ruleset).label}
                  />
                  <span
                    class={styles.powerDot}
                    style={{ background: POWER_META[card().powers[1]].hex }}
                    title={getActivePowerCopy(card().powers[1], props.state.ruleset).label}
                  />
                  <span class={styles.handRole}>{card().roleName.replace(/\s+/g, ' ').trim()}</span>
                </div>
              </button>
            );
          }}
        </For>
      </div>
    </section>
  );
}
