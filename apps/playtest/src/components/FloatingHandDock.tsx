import { CardSvg, OUTER_HEX_PATH } from '@lablife/ui';
import { Eye } from '@lucide/solid';
import { createEffect, createMemo, createSignal, For, onSettled, Show } from 'solid-js';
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

const computeFanAngle = (idx: number, count: number): number => {
  if (count <= 1) return 0;
  const center = (count - 1) / 2;
  const step = Math.min(5.2, 24 / (count - 1));
  return (idx - center) * step;
};

const computeFanArcFactor = (idx: number, count: number): number => {
  if (count <= 1) return 0;
  const center = (count - 1) / 2;
  return (idx - center) * (idx - center);
};

/**
 * Tightens overlap ratio and caps parting offset cleanly for 6+ card hands
 * (e.g. `trim-hand`) so outer cards stay in view without clipping or hitting Goal.
 */
const computeHandCrowdVars = (count: number) => {
  if (count <= 5) {
    return { overlapFactor: 0.255, partScale: 1 };
  }
  const extra = count - 5;
  return {
    overlapFactor: Math.min(0.37, 0.255 + extra * 0.045),
    partScale: Math.max(0.58, 1 - extra * 0.16),
  };
};

export function FloatingHandDock(props: FloatingHandDockProps) {
  const [hoveredCardId, setHoveredCardId] = createSignal<number | null>(null);
  const [focusedCardId, setFocusedCardId] = createSignal<number | null>(null);
  const [expandedCardId, setExpandedCardId] = createSignal<number | null>(null);
  let dockEl: HTMLDivElement | undefined;

  const blurActiveInsideDock = () => {
    if (
      dockEl &&
      typeof document !== 'undefined' &&
      document.activeElement instanceof HTMLElement &&
      dockEl.contains(document.activeElement)
    ) {
      document.activeElement.blur();
    }
  };

  const collapseAll = () => {
    setExpandedCardId(null);
    setFocusedCardId(null);
    setHoveredCardId(null);
    blurActiveInsideDock();
  };

  const onOutsidePointerDown = (e: PointerEvent) => {
    if (dockEl && e.target instanceof Node && !dockEl.contains(e.target)) {
      collapseAll();
    }
  };
  const onKeyDown = (e: KeyboardEvent) => {
    if (e.key === 'Escape') {
      collapseAll();
    }
  };

  // Clicking/tapping outside the hand dock or pressing Escape smoothly settles expanded cards
  onSettled(() => {
    window.addEventListener('pointerdown', onOutsidePointerDown);
    window.addEventListener('keydown', onKeyDown);
    return () => {
      window.removeEventListener('pointerdown', onOutsidePointerDown);
      window.removeEventListener('keydown', onKeyDown);
    };
  });

  const goalCard = createMemo(() =>
    props.player.goalCardId !== null ? (props.cardsById[props.player.goalCardId] ?? null) : null,
  );

  // Clear stale expansion/hover/focus when cards leave hand
  createEffect(
    () => props.player.hand,
    (hand) => {
      const exp = expandedCardId();
      if (exp !== null && !hand.includes(exp)) setExpandedCardId(null);
      const hov = hoveredCardId();
      if (hov !== null && !hand.includes(hov)) setHoveredCardId(null);
      const foc = focusedCardId();
      if (foc !== null && !hand.includes(foc)) setFocusedCardId(null);
    },
  );

  // At most one card expands at a time so neighboring cards never overlap each other
  const activeExpandedId = createMemo(() => hoveredCardId() ?? focusedCardId() ?? expandedCardId());

  const activeExpandedIdx = createMemo(() => {
    const id = activeExpandedId();
    if (id === null) return -1;
    return props.player.hand.indexOf(id);
  });

  const crowdVars = createMemo(() => computeHandCrowdVars(props.player.hand.length));

  const handleCardClick = (cardId: number, el: HTMLButtonElement) => {
    if (props.isReplayMode) {
      props.onInspectCard(cardId, `${props.player.name}'s hand (replay)`);
      return;
    }
    if (props.elevated) {
      props.onSelectHandCard(cardId);
      el.blur();
      return;
    }
    const alreadySelected = props.selectedHandCardId === cardId;
    if (alreadySelected) {
      const next = expandedCardId() === cardId ? null : cardId;
      setExpandedCardId(next);
      if (next === null) {
        setFocusedCardId(null);
        el.blur();
      }
      return;
    }
    setExpandedCardId(cardId);
    props.onSelectHandCard(cardId);
  };

  return (
    <div
      ref={(el) => {
        dockEl = el;
      }}
      class={`${styles.dockAnchor}${props.elevated ? ` ${styles.isElevated}` : ''}${activeExpandedId() !== null ? ` ${styles.hasExpanded}` : ''}`}
      style={{
        '--crowd-overlap': String(crowdVars().overlapFactor),
        '--crowd-part-scale': String(crowdVars().partScale),
      }}
      aria-label={`${props.player.name}'s hand and goal`}
      onPointerLeave={() => setHoveredCardId(null)}
    >
      {/* Pure hexagonal Goal card anchored cleanly clear of the fan */}
      <Show when={goalCard()}>
        {(goal) => (
          <div class={styles.goalFloatWrap}>
            <span class={styles.goalLabel} aria-hidden="true">
              Goal
            </span>
            <div class={styles.goalHexShell}>
              <button
                type="button"
                class={styles.goalHexBtn}
                title="Click to inspect your Goal card"
                aria-label={`Inspect your Goal: ${goal().roleName.replace(/\s+/g, ' ').trim()}`}
                onClick={() => props.onInspectCard(goal().id, `${props.player.name}'s Goal`)}
              >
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
              <svg class={styles.hexFrameOverlay} viewBox="-106 -94 212 188" aria-hidden="true">
                <path d={OUTER_HEX_PATH} class={styles.hexHaloPath} />
                <path d={OUTER_HEX_PATH} class={styles.hexStrokePath} />
              </svg>
            </div>
          </div>
        )}
      </Show>

      {/* Organic fanned physical card hand */}
      <section
        class={styles.handFan}
        aria-label={`${props.player.name}'s Hand`}
        data-hand-count={props.player.hand.length}
      >
        <For each={props.player.hand}>
          {(cardId, idx) => {
            const card = () => props.cardsById[cardId]!;
            const isSelected = () => !props.isReplayMode && props.selectedHandCardId === cardId;
            const isExpanded = () => activeExpandedId() === cardId;
            const count = () => props.player.hand.length;
            const fanDeg = () => computeFanAngle(idx(), count());
            const fanArc = () => computeFanArcFactor(idx(), count());
            const partDir = () => {
              const expIdx = activeExpandedIdx();
              if (expIdx === -1 || expIdx === idx()) return 0;
              return idx() < expIdx ? -1 : 1;
            };
            const roleLabel = () => card().roleName.replace(/\s+/g, ' ').trim();

            return (
              <div
                class={`${styles.cardSlot}${isSelected() ? ` ${styles.isSelected}` : ''}${isExpanded() ? ` ${styles.isExpanded}` : ''}`}
                style={{
                  '--fan-deg': `${fanDeg().toFixed(2)}deg`,
                  '--fan-arc': String(fanArc()),
                  '--part-dir': String(partDir()),
                  '--card-idx': String(idx()),
                }}
                onPointerEnter={(e) => {
                  if (e.pointerType === 'mouse') setHoveredCardId(cardId);
                }}
                onPointerLeave={(e) => {
                  if (e.pointerType === 'mouse') {
                    setHoveredCardId((prev) => (prev === cardId ? null : prev));
                  }
                }}
                onFocusIn={(e) => {
                  // Only pin expansion on keyboard focus-visible, never sticky mouse click focus
                  if (e.target instanceof Element && e.target.matches(':focus-visible')) {
                    setHoveredCardId(null);
                    setFocusedCardId(cardId);
                  }
                }}
                onFocusOut={() => {
                  setFocusedCardId((prev) => (prev === cardId ? null : prev));
                }}
              >
                <div class={styles.cardVisualWrap}>
                  <button
                    type="button"
                    class={styles.handCardBtn}
                    aria-label={`${roleLabel()} (${card().powers[0]}, ${card().powers[1]})`}
                    aria-pressed={isSelected() ? 'true' : 'false'}
                    onClick={(e) => handleCardClick(cardId, e.currentTarget)}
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
                  <svg class={styles.hexFrameOverlay} viewBox="-106 -94 212 188" aria-hidden="true">
                    <path d={OUTER_HEX_PATH} class={styles.hexHaloPath} />
                    <path d={OUTER_HEX_PATH} class={styles.hexStrokePath} />
                  </svg>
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
                    <Eye size={14} />
                  </button>
                </div>
              </div>
            );
          }}
        </For>
      </section>
    </div>
  );
}
