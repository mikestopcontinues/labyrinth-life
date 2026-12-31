import { getPowerThemeMeta } from '@lablife/contract';
import type { EdgeIdx } from '@lablife/engine';
import { CardSvg, OUTER_HEX_PATH } from '@lablife/ui';
import { Eye, MapPin, RotateCcw, RotateCw, X } from '@lucide/solid';
import { createEffect, createMemo, createSignal, For, onSettled, Show } from 'solid-js';
import type { TableCardView, TableHandPlayerView } from '../controllers/tableSessionAdapter';
import { shouldIgnoreGlobalShortcut } from '../playHelpers';
import { getCardRolePrintText } from '../rulesetCardCopy';
import styles from './FloatingHandDock.module.css';
import liftedStyles from './LiftedCardOverlay.module.css';

export type FloatingHandDockProps = {
  readonly player: TableHandPlayerView;
  readonly cardsById: Readonly<Record<number, TableCardView>>;
  readonly selectedHandCardId: number | null;
  readonly selectedRotation: EdgeIdx;
  readonly interactionResetKey: string;
  readonly canLift?: boolean;
  readonly elevated: boolean;
  readonly isReplayMode: boolean;
  readonly showGoalCard?: boolean;
  readonly disabledCardIds?: ReadonlySet<number>;
  readonly titleOverrides: Readonly<Record<string, string>>;
  readonly blurbOverrides: Readonly<Record<string, string>>;
  readonly onSelectHandCard: (cardId: number) => void;
  readonly onRotate: (delta: -1 | 1) => void;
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

export function FloatingHandDock(props: FloatingHandDockProps) {
  const [hoveredCardId, setHoveredCardId] = createSignal<number | null>(null);
  const [focusedCardId, setFocusedCardId] = createSignal<number | null>(null);
  const [liftedCardId, setLiftedCardId] = createSignal<number | null>(null);
  const [dockedCardId, setDockedCardId] = createSignal<number | null>(null);
  let dockEl: HTMLDivElement | undefined;
  let liftedEl: HTMLDivElement | undefined;

  const canLift = () => (props.canLift ?? true) && !props.elevated && !props.isReplayMode;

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
    setDockedCardId(null);
    setFocusedCardId(null);
    setHoveredCardId(null);
    blurActiveInsideDock();
  };

  const dockForPlacement = () => {
    const id = liftedCardId();
    setLiftedCardId(null);
    setDockedCardId(id);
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
    if (e.defaultPrevented) return;
    if (e.key === 'Escape') {
      if (liftedCardId() !== null) {
        e.preventDefault();
        e.stopImmediatePropagation();
        returnCardToHand();
        return;
      }
      setFocusedCardId(null);
      setHoveredCardId(null);
      blurActiveInsideDock();
      return;
    }
    if (liftedCardId() === null || shouldIgnoreGlobalShortcut(e)) return;
    if (e.key === 'q' || e.key === 'Q') {
      e.preventDefault();
      e.stopImmediatePropagation();
      props.onRotate(-1);
    } else if (e.key === 'e' || e.key === 'E' || e.key === 'r' || e.key === 'R') {
      e.preventDefault();
      e.stopImmediatePropagation();
      props.onRotate(1);
    }
  };

  onSettled(() => {
    window.addEventListener('pointerdown', onOutsidePointerDown);
    window.addEventListener('keydown', onKeyDown, { capture: true });
    return () => {
      window.removeEventListener('pointerdown', onOutsidePointerDown);
      window.removeEventListener('keydown', onKeyDown, { capture: true });
    };
  });

  const goalCard = createMemo(() =>
    props.player.goalCardId !== null ? (props.cardsById[props.player.goalCardId] ?? null) : null,
  );

  // Reset lifted/docked preview on turn, active player, phase, replay, or match reset
  createEffect(
    () => ({ key: props.interactionResetKey, allowed: canLift() }),
    () => {
      setLiftedCardId(null);
      setDockedCardId(null);
    },
  );

  // Clear lifted/docked/hover/focus state cleanly whenever cards leave hand or selection changes
  createEffect(
    () => {
      const hand = props.player.hand;
      const selected = props.selectedHandCardId;
      const lifted = liftedCardId();
      const docked = dockedCardId();
      const hov = hoveredCardId();
      const foc = focusedCardId();
      return {
        clearLifted: lifted !== null && !hand.includes(lifted),
        clearDocked: docked !== null && (docked !== selected || !hand.includes(docked)),
        clearHovered: hov !== null && !hand.includes(hov),
        clearFocused: foc !== null && !hand.includes(foc),
      };
    },
    (next) => {
      if (next.clearLifted) setLiftedCardId(null);
      if (next.clearDocked) setDockedCardId(null);
      if (next.clearHovered) setHoveredCardId(null);
      if (next.clearFocused) setFocusedCardId(null);
    },
  );

  const liftedCard = createMemo(() => {
    const id = liftedCardId();
    if (id === null || !canLift()) return null;
    if (!props.player.hand.includes(id)) return null;
    return props.cardsById[id] ?? null;
  });

  const dockedSelectedCard = createMemo(() => {
    const docked = dockedCardId();
    if (liftedCard() !== null || docked === null || !canLift()) return null;
    if (docked !== props.selectedHandCardId || !props.player.hand.includes(docked)) return null;
    return props.cardsById[docked] ?? null;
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
  const liftedRotDeg = () => props.selectedRotation * 60;

  const handleCardClick = (cardId: number, el: HTMLButtonElement) => {
    if (props.isReplayMode) {
      props.onInspectCard(cardId, `${props.player.name}'s hand (replay)`);
      return;
    }
    if (!canLift()) {
      props.onSelectHandCard(cardId);
      el.blur();
      return;
    }
    setHoveredCardId(null);
    setFocusedCardId(null);
    setDockedCardId(null);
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
                  setDockedCardId(null);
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
            const isDisabled = () => props.disabledCardIds?.has(cardId) ?? false;
            const isExpanded = () => !isDisabled() && activeExpandedId() === cardId;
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
                class={`${styles.cardSlot}${isSelected() ? ` ${styles.isSelected}` : ''}${isExpanded() ? ` ${styles.isExpanded}` : ''}${isDisabled() ? ` ${styles.isDisabledCard}` : ''}`}
                style={{
                  '--fan-deg': `${fanDeg().toFixed(2)}deg`,
                  '--fan-arc': String(fanArc()),
                  '--part-dir': String(partDir()),
                  '--card-idx': String(idx()),
                }}
                onPointerEnter={(e) => {
                  if (e.pointerType === 'mouse' && !isDisabled()) setHoveredCardId(cardId);
                }}
                onPointerLeave={(e) => {
                  if (e.pointerType === 'mouse') {
                    setHoveredCardId((prev) => (prev === cardId ? null : prev));
                  }
                }}
                onFocusIn={(e) => {
                  if (
                    !isDisabled() &&
                    e.target instanceof Element &&
                    e.target.matches(':focus-visible')
                  ) {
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
                    disabled={isDisabled()}
                    aria-disabled={isDisabled() ? 'true' : undefined}
                    aria-label={
                      isDisabled()
                        ? `${roleLabel()} (cannot pick your previous Goal)`
                        : `${roleLabel()} (${card().powers[0]}, ${card().powers[1]})`
                    }
                    aria-pressed={isSelected() ? 'true' : 'false'}
                    onClick={(e) => {
                      if (isDisabled()) return;
                      handleCardClick(cardId, e.currentTarget);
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
              class={liftedStyles.liftedBackdrop}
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
                class={liftedStyles.liftedStage}
              >
                <div
                  class={liftedStyles.liftedHexWrap}
                  style={{ '--lifted-rot': `${String(liftedRotDeg())}deg` }}
                >
                  <div class={liftedStyles.liftedRotator}>
                    <CardSvg
                      roleText={getCardRolePrintText(card())}
                      powers={card().powers}
                      corridors={card().tiles}
                      roleSpin={card().roleSpin}
                      clipId={`lifted-${card().id}`}
                      titleOverrides={props.titleOverrides}
                      blurbOverrides={props.blurbOverrides}
                      class={liftedStyles.liftedSvg}
                    />
                    <svg class={liftedStyles.hexFrameOverlay} viewBox="-106 -94 212 188">
                      <path
                        d={OUTER_HEX_PATH}
                        aria-hidden="true"
                        class={liftedStyles.liftedHaloPath}
                      />
                      <path
                        d={OUTER_HEX_PATH}
                        aria-hidden="true"
                        class={liftedStyles.liftedStrokePath}
                      />
                      <path
                        d={OUTER_HEX_PATH}
                        class={liftedStyles.liftedHitPath}
                        data-lifted-card-body="true"
                        onClick={(e) => e.stopPropagation()}
                      />
                    </svg>
                  </div>
                </div>

                <div
                  class={liftedStyles.liftedToolbar}
                  role="toolbar"
                  aria-label="Selected card actions"
                >
                  <button
                    type="button"
                    class={liftedStyles.liftedIconBtn}
                    title="Rotate counter-clockwise (Q)"
                    aria-label="Rotate selected card counter-clockwise"
                    onClick={() => props.onRotate(-1)}
                  >
                    <RotateCcw size={18} />
                  </button>
                  <button
                    type="button"
                    class={liftedStyles.liftedPrimaryBtn}
                    aria-label="Place on Maze"
                    onClick={dockForPlacement}
                  >
                    <MapPin size={16} />
                    <span>Place on Maze</span>
                  </button>
                  <button
                    type="button"
                    class={liftedStyles.liftedIconBtn}
                    title="Rotate clockwise (E)"
                    aria-label="Rotate selected card clockwise"
                    onClick={() => props.onRotate(1)}
                  >
                    <RotateCw size={18} />
                  </button>
                  <button
                    type="button"
                    class={liftedStyles.liftedIconBtn}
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
