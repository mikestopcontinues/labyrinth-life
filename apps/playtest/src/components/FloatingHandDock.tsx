import { getPowerThemeMeta } from '@lablife/contract';
import type { EdgeIdx } from '@lablife/engine';
import { CardSvg, OUTER_HEX_PATH } from '@lablife/ui';
import { Eye, MapPin, RotateCcw, RotateCw, X } from '@lucide/solid';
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
  readonly showGoalCard?: boolean;
  readonly titleOverrides: Readonly<Record<string, string>>;
  readonly blurbOverrides: Readonly<Record<string, string>>;
  readonly onSelectHandCard: (cardId: number) => void;
  readonly onInspectCard: (cardId: number, subtitle: string) => void;
};

const computeFanAngle = (idx: number, count: number): number => {
  if (count <= 1) return 0;
  const center = (count - 1) / 2;
  const step = Math.min(4.8, 20 / (count - 1));
  return (idx - center) * step;
};

const computeFanArcFactor = (idx: number, count: number): number => {
  if (count <= 1) return 0;
  const center = (count - 1) / 2;
  return (idx - center) * (idx - center);
};

/**
 * Gentle desktop fan overlap so every card stays scannable and center-clickable
 * (mobile <= 720px switches to a zero-overlap 2-row upright hex honeycomb in CSS).
 */
const computeHandCrowdVars = (count: number) => {
  if (count <= 3) return { overlapFactor: 0.08, partScale: 1 };
  if (count === 4) return { overlapFactor: 0.11, partScale: 0.94 };
  if (count === 5) return { overlapFactor: 0.15, partScale: 0.85 };
  const extra = count - 5;
  return {
    overlapFactor: Math.min(0.24, 0.15 + extra * 0.03),
    partScale: Math.max(0.55, 0.85 - extra * 0.12),
  };
};

const EDGE_CYCLE: readonly EdgeIdx[] = [0, 1, 2, 3, 4, 5];

const cycleEdge = (edge: EdgeIdx, delta: 1 | -1): EdgeIdx => {
  return EDGE_CYCLE[(edge + delta + 6) % 6] ?? 0;
};

export function FloatingHandDock(props: FloatingHandDockProps) {
  const [hoveredCardId, setHoveredCardId] = createSignal<number | null>(null);
  const [focusedCardId, setFocusedCardId] = createSignal<number | null>(null);
  const [liftedCardId, setLiftedCardId] = createSignal<number | null>(null);
  const [liftedRotation, setLiftedRotation] = createSignal<EdgeIdx>(0);
  const [placementDocked, setPlacementDocked] = createSignal(false);
  let dockEl: HTMLDivElement | undefined;
  let liftedEl: HTMLDivElement | undefined;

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

  const returnCardToHand = () => {
    setLiftedCardId(null);
    setPlacementDocked(false);
    setLiftedRotation(0);
    setFocusedCardId(null);
    setHoveredCardId(null);
    blurActiveInsideDock();
  };

  const dockForPlacement = () => {
    setLiftedCardId(null);
    setPlacementDocked(true);
    setFocusedCardId(null);
    setHoveredCardId(null);
    blurActiveInsideDock();
  };

  const onOutsidePointerDown = (e: PointerEvent) => {
    if (!(e.target instanceof Node)) return;
    if (liftedEl?.contains(e.target) || dockEl?.contains(e.target)) return;
    if (liftedCardId() !== null) {
      dockForPlacement();
      return;
    }
    setFocusedCardId(null);
    setHoveredCardId(null);
  };

  const onKeyDown = (e: KeyboardEvent) => {
    if (e.key === 'Escape') {
      if (liftedCardId() !== null) {
        e.stopImmediatePropagation();
        returnCardToHand();
        return;
      }
      setFocusedCardId(null);
      setHoveredCardId(null);
      blurActiveInsideDock();
      return;
    }
    if (liftedCardId() === null) return;
    if (e.key === 'q' || e.key === 'Q') {
      e.preventDefault();
      setLiftedRotation((r) => cycleEdge(r, -1));
    } else if (e.key === 'e' || e.key === 'E' || e.key === 'r' || e.key === 'R') {
      e.preventDefault();
      setLiftedRotation((r) => cycleEdge(r, 1));
    }
  };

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

  // Clear lifted/docked/hover/focus state cleanly whenever cards leave hand or phase changes
  createEffect(
    () => {
      const hand = props.player.hand;
      const lifted = liftedCardId();
      const hov = hoveredCardId();
      const foc = focusedCardId();
      return {
        clearLifted: lifted !== null && !hand.includes(lifted),
        clearHovered: hov !== null && !hand.includes(hov),
        clearFocused: foc !== null && !hand.includes(foc),
      };
    },
    (next) => {
      if (next.clearLifted) {
        setLiftedCardId(null);
        setPlacementDocked(false);
        setLiftedRotation(0);
      }
      if (next.clearHovered) setHoveredCardId(null);
      if (next.clearFocused) setFocusedCardId(null);
    },
  );

  createEffect(
    () => props.elevated || props.isReplayMode,
    (blocked) => {
      if (blocked) {
        setLiftedCardId(null);
        setPlacementDocked(false);
      }
    },
  );

  const liftedCard = createMemo(() => {
    const id = liftedCardId();
    if (id === null || props.elevated || props.isReplayMode) return null;
    if (!props.player.hand.includes(id)) return null;
    return props.cardsById[id] ?? null;
  });

  const dockedSelectedCard = createMemo(() => {
    if (liftedCard() !== null || !placementDocked() || props.elevated || props.isReplayMode) {
      return null;
    }
    const id = props.selectedHandCardId;
    if (id === null || !props.player.hand.includes(id)) return null;
    return props.cardsById[id] ?? null;
  });

  // Remove the lifted card completely out of the hand lineup so the remaining cards re-center
  const fanHand = createMemo(() => {
    const lifted = liftedCardId();
    if (lifted === null) return props.player.hand;
    return props.player.hand.filter((id) => id !== lifted);
  });

  const activeExpandedId = createMemo(() => hoveredCardId() ?? focusedCardId());

  const activeExpandedIdx = createMemo(() => {
    const id = activeExpandedId();
    if (id === null) return -1;
    return fanHand().indexOf(id);
  });

  const crowdVars = createMemo(() => computeHandCrowdVars(fanHand().length));
  const liftedRotDeg = () => liftedRotation() * 60;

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
    setHoveredCardId(null);
    setFocusedCardId(null);
    if (liftedCardId() !== cardId) {
      setLiftedRotation(0);
    }
    setPlacementDocked(false);
    setLiftedCardId(cardId);
    props.onSelectHandCard(cardId);
    el.blur();
  };

  return (
    <div
      ref={(el) => {
        dockEl = el;
      }}
      class={`${styles.dockAnchor}${props.elevated ? ` ${styles.isElevated}` : ''}`}
      style={{
        '--crowd-overlap': String(crowdVars().overlapFactor),
        '--crowd-part-scale': String(crowdVars().partScale),
      }}
      aria-label={`${props.player.name}'s hand and goal`}
      onPointerLeave={() => setHoveredCardId(null)}
    >
      {/* Optional floating Goal mini-card (kept for Solo; replaced by score-bar pills in MP) */}
      <Show when={props.showGoalCard && goalCard()}>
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

      {/* Compact selected-card chip shown after tapping "Place on Maze" */}
      <Show when={dockedSelectedCard()}>
        {(card) => {
          const roleLabel = () => card().roleName.replace(/\s+/g, ' ').trim();
          const p0Color = () => getPowerThemeMeta(card().powers[0])?.hex ?? '#cccccc';
          const p1Color = () => getPowerThemeMeta(card().powers[1])?.hex ?? '#cccccc';
          return (
            <div
              class={styles.dockedChipWrap}
              role="region"
              aria-label="Selected card ready to place"
            >
              <button
                type="button"
                class={styles.dockedChipBtn}
                onClick={() => {
                  setPlacementDocked(false);
                  setLiftedCardId(card().id);
                }}
              >
                <span class={styles.dockedSwatches} aria-hidden="true">
                  <span class={styles.dockedDot} style={{ background: p0Color() }} />
                  <span class={styles.dockedDot} style={{ background: p1Color() }} />
                </span>
                <span class={styles.dockedName}>{roleLabel()}</span>
                <span class={styles.dockedHint}>Tap hex · Preview</span>
              </button>
              <button
                type="button"
                class={styles.dockedCloseBtn}
                aria-label="Clear preview chip"
                onClick={returnCardToHand}
              >
                <X size={14} />
              </button>
            </div>
          );
        }}
      </Show>

      {/* Organic fanned physical card hand (excludes lifted card so it leaves the lineup) */}
      <section
        class={`${styles.handFan}${activeExpandedId() !== null ? ` ${styles.hasExpanded}` : ''}`}
        aria-label={`${props.player.name}'s Hand`}
        data-hand-count={fanHand().length}
      >
        <For each={fanHand()}>
          {(cardId, idx) => {
            const card = () => props.cardsById[cardId]!;
            const isSelected = () => !props.isReplayMode && props.selectedHandCardId === cardId;
            const isExpanded = () => activeExpandedId() === cardId;
            const fanDeg = () => computeFanAngle(idx(), fanHand().length);
            const fanArc = () => computeFanArcFactor(idx(), fanHand().length);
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

      {/* Dedicated full-device-width lifted focal stage for the selected hexagonal card */}
      <Show when={liftedCard()}>
        {(card) => {
          const roleLabel = () => card().roleName.replace(/\s+/g, ' ').trim();
          return (
            <div
              class={styles.liftedBackdrop}
              role="region"
              aria-label={`Selected card: ${roleLabel()}`}
              onClick={(e) => {
                if (e.target === e.currentTarget) dockForPlacement();
              }}
            >
              <div
                ref={(el) => {
                  liftedEl = el;
                }}
                class={styles.liftedStage}
              >
                <div
                  class={styles.liftedHexWrap}
                  style={{ '--lifted-rot': `${String(liftedRotDeg())}deg` }}
                >
                  <div class={styles.liftedRotator}>
                    <CardSvg
                      roleText={getCardRolePrintText(card())}
                      powers={card().powers}
                      corridors={card().tiles}
                      roleSpin={card().roleSpin}
                      clipId={`lifted-${card().id}`}
                      titleOverrides={props.titleOverrides}
                      blurbOverrides={props.blurbOverrides}
                      class={styles.liftedSvg}
                    />
                    <svg
                      class={styles.hexFrameOverlay}
                      viewBox="-106 -94 212 188"
                      aria-hidden="true"
                    >
                      <path d={OUTER_HEX_PATH} class={styles.liftedHaloPath} />
                      <path d={OUTER_HEX_PATH} class={styles.liftedStrokePath} />
                    </svg>
                  </div>
                </div>

                <div class={styles.liftedToolbar} role="toolbar" aria-label="Selected card actions">
                  <button
                    type="button"
                    class={styles.liftedIconBtn}
                    title="Rotate counter-clockwise (Q)"
                    aria-label="Rotate selected card counter-clockwise"
                    onClick={() => setLiftedRotation((r) => cycleEdge(r, -1))}
                  >
                    <RotateCcw size={18} />
                  </button>
                  <button
                    type="button"
                    class={styles.liftedPrimaryBtn}
                    aria-label="Place on Maze"
                    onClick={dockForPlacement}
                  >
                    <MapPin size={16} />
                    <span>Place on Maze</span>
                  </button>
                  <button
                    type="button"
                    class={styles.liftedIconBtn}
                    title="Rotate clockwise (E)"
                    aria-label="Rotate selected card clockwise"
                    onClick={() => setLiftedRotation((r) => cycleEdge(r, 1))}
                  >
                    <RotateCw size={18} />
                  </button>
                  <button
                    type="button"
                    class={styles.liftedIconBtn}
                    title="Return card to hand (Esc)"
                    aria-label="Return card to hand"
                    onClick={returnCardToHand}
                  >
                    <X size={18} />
                  </button>
                </div>
              </div>
            </div>
          );
        }}
      </Show>
    </div>
  );
}
