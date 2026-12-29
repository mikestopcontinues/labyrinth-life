import { CardSvg } from '@lablife/ui';
import { Eye } from '@lucide/solid';
import { createMemo, For, Show } from 'solid-js';
import type { TableCardView, TableHandPlayerView } from '../controllers/tableSessionAdapter';
import { getCardRolePrintText } from '../rulesetCardCopy';
import styles from './FloatingHandDock.module.css';

export type FloatingHandDockProps = {
  readonly player: TableHandPlayerView;
  readonly cardsById: Readonly<Record<number, TableCardView>>;
  readonly selectedHandCardId: number | null;
  readonly elevated: boolean;
  readonly isReplayMode: boolean;
  readonly titleOverrides: Readonly<Record<string, string>>;
  readonly blurbOverrides: Readonly<Record<string, string>>;
  readonly onSelectHandCard: (cardId: number) => void;
  readonly onInspectCard: (cardId: number, subtitle: string) => void;
};

export function FloatingHandDock(props: FloatingHandDockProps) {
  const goalCard = createMemo(() =>
    props.player.goalCardId !== null ? (props.cardsById[props.player.goalCardId] ?? null) : null,
  );

  return (
    <div
      class={`${styles.dockAnchor}${props.elevated ? ` ${styles.isElevated}` : ''}`}
      aria-label={`${props.player.name}'s hand and goal`}
    >
      {/* Compact inspectable Goal card sitting quietly beside the hand */}
      <Show when={goalCard()}>
        {(goal) => (
          <button
            type="button"
            class={styles.goalMiniCard}
            title="Click to inspect your Goal card"
            aria-label={`Inspect your Goal: ${goal().roleName.replace(/\s+/g, ' ').trim()}`}
            onClick={() => props.onInspectCard(goal().id, `${props.player.name}'s Goal`)}
          >
            <span class={styles.goalLabel}>Goal</span>
            <CardSvg
              roleText={getCardRolePrintText(goal())}
              powers={goal().powers}
              corridors={goal().tiles}
              roleSpin={goal().roleSpin}
              clipId={`dock-goal-${goal().id}`}
              titleOverrides={props.titleOverrides}
              blurbOverrides={props.blurbOverrides}
              class={styles.goalSvg}
            />
          </button>
        )}
      </Show>

      {/* Tactile peeking hand fan */}
      <section class={styles.handFan} aria-label={`${props.player.name}'s Hand`}>
        <For each={props.player.hand}>
          {(cardId, idx) => {
            const card = () => props.cardsById[cardId]!;
            const isSelected = () => !props.isReplayMode && props.selectedHandCardId === cardId;
            const total = () => props.player.hand.length;
            const spreadDeg = () => {
              const count = total();
              if (count <= 1) return 0;
              const center = (count - 1) / 2;
              return (idx() - center) * 3.2;
            };
            const roleLabel = () => card().roleName.replace(/\s+/g, ' ').trim();

            return (
              <div
                class={`${styles.cardSlot}${isSelected() ? ` ${styles.isSelected}` : ''}`}
                style={{ '--fan-deg': `${spreadDeg()}deg` }}
              >
                <button
                  type="button"
                  class={styles.handCardBtn}
                  aria-label={`${roleLabel()} (${card().powers[0]}, ${card().powers[1]})`}
                  onClick={() => {
                    if (props.isReplayMode) {
                      props.onInspectCard(cardId, `${props.player.name}'s hand (replay)`);
                      return;
                    }
                    props.onSelectHandCard(cardId);
                  }}
                  onContextMenu={(e) => {
                    e.preventDefault();
                    props.onInspectCard(cardId, `${props.player.name}'s hand`);
                  }}
                >
                  <CardSvg
                    roleText={getCardRolePrintText(card())}
                    powers={card().powers}
                    corridors={card().tiles}
                    roleSpin={card().roleSpin}
                    clipId={`hand-${cardId}`}
                    titleOverrides={props.titleOverrides}
                    blurbOverrides={props.blurbOverrides}
                    class={styles.handSvg}
                  />
                </button>
                <button
                  type="button"
                  class={styles.inspectBadge}
                  title={`Inspect ${roleLabel()}`}
                  aria-label={`Inspect ${roleLabel()}`}
                  onClick={(e) => {
                    e.stopPropagation();
                    props.onInspectCard(cardId, `${props.player.name}'s hand`);
                  }}
                >
                  <Eye size={12} />
                </button>
              </div>
            );
          }}
        </For>
      </section>
    </div>
  );
}
