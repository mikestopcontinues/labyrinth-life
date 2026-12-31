<script lang="ts">
  import { getPowerThemeMeta } from '@lablife/contract';
  import type { EdgeIdx } from '@lablife/engine';
  import { CardSvg, OUTER_HEX_PATH } from '@lablife/ui/svelte';
  import Eye from '@lucide/svelte/icons/eye';
  import MapPin from '@lucide/svelte/icons/map-pin';
  import RotateCcw from '@lucide/svelte/icons/rotate-ccw';
  import RotateCw from '@lucide/svelte/icons/rotate-cw';
  import X from '@lucide/svelte/icons/x';
  import { untrack } from 'svelte';
  import type { TableCardView, TableHandPlayerView } from '../controllers/tableSessionAdapter';
  import { shouldIgnoreGlobalShortcut } from '../playHelpers';
  import { getCardRolePrintText } from '../rulesetCardCopy';
  import styles from './FloatingHandDock.module.css';
  import liftedStyles from './LiftedCardOverlay.module.css';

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

  interface Props {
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
  }

  let {
    player,
    cardsById,
    selectedHandCardId,
    selectedRotation,
    interactionResetKey,
    canLift = true,
    elevated,
    isReplayMode,
    showGoalCard = false,
    disabledCardIds,
    titleOverrides,
    blurbOverrides,
    onSelectHandCard,
    onRotate,
    onInspectCard,
  }: Props = $props();

  let hoveredCardId = $state<number | null>(null);
  let focusedCardId = $state<number | null>(null);
  let liftedCardId = $state<number | null>(null);
  let dockedCardId = $state<number | null>(null);
  let dockEl: HTMLDivElement | undefined;
  let liftedEl: HTMLDivElement | undefined;

  const canLiftNow = $derived(canLift && !elevated && !isReplayMode);

  function blurActiveInsideDock(): void {
    if (
      dockEl &&
      typeof document !== 'undefined' &&
      document.activeElement instanceof HTMLElement &&
      dockEl.contains(document.activeElement)
    ) {
      document.activeElement.blur();
    }
  }

  function returnCardToHand(): void {
    liftedCardId = null;
    dockedCardId = null;
    focusedCardId = null;
    hoveredCardId = null;
    blurActiveInsideDock();
  }

  function dockForPlacement(): void {
    const id = liftedCardId;
    liftedCardId = null;
    dockedCardId = id;
    focusedCardId = null;
    hoveredCardId = null;
    blurActiveInsideDock();
  }

  function onOutsidePointerDown(e: PointerEvent): void {
    if (!(e.target instanceof Node)) return;
    if (liftedEl?.contains(e.target) || dockEl?.contains(e.target)) return;
    if (liftedCardId !== null) {
      dockForPlacement();
      return;
    }
    focusedCardId = null;
    hoveredCardId = null;
  }

  function onKeyDown(e: KeyboardEvent): void {
    if (e.defaultPrevented) return;
    if (e.key === 'Escape') {
      if (
        typeof document !== 'undefined' &&
        document.querySelector('[role="dialog"], [role="menu"]')
      ) {
        return;
      }
      if (liftedCardId !== null) {
        e.preventDefault();
        e.stopImmediatePropagation();
        returnCardToHand();
        return;
      }
      focusedCardId = null;
      hoveredCardId = null;
      blurActiveInsideDock();
      return;
    }
    if (liftedCardId === null || shouldIgnoreGlobalShortcut(e)) return;
    if (e.key === 'q' || e.key === 'Q') {
      e.preventDefault();
      e.stopImmediatePropagation();
      onRotate(-1);
    } else if (e.key === 'e' || e.key === 'E' || e.key === 'r' || e.key === 'R') {
      e.preventDefault();
      e.stopImmediatePropagation();
      onRotate(1);
    }
  }

  $effect(() => {
    window.addEventListener('pointerdown', onOutsidePointerDown);
    window.addEventListener('keydown', onKeyDown, { capture: true });
    return () => {
      window.removeEventListener('pointerdown', onOutsidePointerDown);
      window.removeEventListener('keydown', onKeyDown, { capture: true });
    };
  });

  function attachDockEl(el: HTMLDivElement): () => void {
    dockEl = el;
    return () => {
      dockEl = undefined;
    };
  }

  function attachLiftedEl(el: HTMLDivElement): () => void {
    liftedEl = el;
    return () => {
      liftedEl = undefined;
    };
  }

  let lastResetKey = '';
  let lastCanLift = false;
  $effect(() => {
    const key = interactionResetKey;
    const allowed = canLiftNow;
    if (key !== lastResetKey || allowed !== lastCanLift) {
      lastResetKey = key;
      lastCanLift = allowed;
      untrack(() => {
        liftedCardId = null;
        dockedCardId = null;
      });
    }
  });

  $effect(() => {
    const hand = player.hand;
    const sel = selectedHandCardId;
    untrack(() => {
      if (liftedCardId !== null && !hand.includes(liftedCardId)) liftedCardId = null;
      if (dockedCardId !== null && (dockedCardId !== sel || !hand.includes(dockedCardId))) {
        dockedCardId = null;
      }
      if (hoveredCardId !== null && !hand.includes(hoveredCardId)) hoveredCardId = null;
      if (focusedCardId !== null && !hand.includes(focusedCardId)) focusedCardId = null;
    });
  });

  const goalCard = $derived(
    player.goalCardId !== null ? (cardsById[player.goalCardId] ?? null) : null,
  );
  const liftedCard = $derived(
    liftedCardId !== null && canLiftNow && player.hand.includes(liftedCardId)
      ? (cardsById[liftedCardId] ?? null)
      : null,
  );
  const dockedSelectedCard = $derived(
    liftedCard === null &&
      dockedCardId !== null &&
      canLiftNow &&
      dockedCardId === selectedHandCardId &&
      player.hand.includes(dockedCardId)
      ? (cardsById[dockedCardId] ?? null)
      : null,
  );
  const fanHand = $derived(
    liftedCardId === null ? player.hand : player.hand.filter((id) => id !== liftedCardId),
  );
  const activeExpandedId = $derived(hoveredCardId ?? focusedCardId);
  const activeExpandedIdx = $derived(
    activeExpandedId === null ? -1 : fanHand.indexOf(activeExpandedId),
  );
  const crowdVars = $derived(computeHandCrowdVars(fanHand.length));
  const liftedRotDeg = $derived(selectedRotation * 60);

  const fanCardItems = $derived.by(() =>
    fanHand.flatMap((cardId, idx) => {
      const card = cardsById[cardId];
      if (!card) return [];
      const isSelected = !isReplayMode && selectedHandCardId === cardId;
      const isDisabled = disabledCardIds?.has(cardId) ?? false;
      const isExpanded = !isDisabled && activeExpandedId === cardId;
      const fanDeg = computeFanAngle(idx, fanHand.length);
      const fanArc = computeFanArcFactor(idx, fanHand.length);
      const partDir =
        activeExpandedIdx === -1 || activeExpandedIdx === idx
          ? 0
          : idx < activeExpandedIdx
            ? -1
            : 1;
      const roleLabel = card.roleName.replace(/\s+/g, ' ').trim();
      return [
        {
          cardId,
          idx,
          card,
          roleLabel,
          isSelected,
          isDisabled,
          isExpanded,
          fanDeg,
          fanArc,
          partDir,
        },
      ];
    }),
  );

  function handleCardClick(cardId: number, el: HTMLButtonElement): void {
    if (isReplayMode) {
      onInspectCard(cardId, `${player.name}'s hand (replay)`);
      return;
    }
    if (!canLiftNow) {
      onSelectHandCard(cardId);
      el.blur();
      return;
    }
    hoveredCardId = null;
    focusedCardId = null;
    dockedCardId = null;
    liftedCardId = cardId;
    onSelectHandCard(cardId);
    el.blur();
  }
</script>

<div
  {@attach attachDockEl}
  class={[styles.dockAnchor, { [styles.isElevated ?? '']: elevated }]}
  style:--crowd-overlap={String(crowdVars.overlapFactor)}
  style:--crowd-part-scale={String(crowdVars.partScale)}
  role="region"
  aria-label={`${player.name}'s hand and goal`}
  onpointerleave={() => {
    hoveredCardId = null;
  }}
>
  {#if showGoalCard && goalCard}
    <div class={styles.goalFloatWrap}>
      <span class={styles.goalLabel} aria-hidden="true">Goal</span>
      <div class={styles.goalHexShell}>
        <div class={styles.cardArtWrap} aria-hidden="true">
          <CardSvg
            roleText={getCardRolePrintText(goalCard)}
            powers={goalCard.powers}
            corridors={goalCard.tiles}
            roleSpin={goalCard.roleSpin}
            clipId={`dock-goal-${String(goalCard.id)}`}
            {titleOverrides}
            {blurbOverrides}
            class={styles.goalSvg}
          />
        </div>
        <button
          type="button"
          class={styles.goalHexBtn}
          title="Click to inspect your Goal card"
          aria-label={`Inspect your Goal: ${goalCard.roleName.replace(/\s+/g, ' ').trim()}`}
          onclick={() => onInspectCard(goalCard.id, `${player.name}'s Goal`)}
        ></button>
        <svg class={styles.hexFrameOverlay} viewBox="-106 -94 212 188" aria-hidden="true">
          <path d={OUTER_HEX_PATH} class={styles.hexHaloPath} />
          <path d={OUTER_HEX_PATH} class={styles.hexStrokePath} />
        </svg>
      </div>
    </div>
  {/if}

  {#if dockedSelectedCard}
    <div class={styles.dockedChipWrap} role="region" aria-label="Selected card ready to place">
      <button
        type="button"
        class={styles.dockedChipBtn}
        onclick={() => {
          const nextId = dockedSelectedCard.id;
          dockedCardId = null;
          liftedCardId = nextId;
        }}
      >
        <span class={styles.dockedSwatches} aria-hidden="true">
          <span
            class={styles.dockedDot}
            style:background={getPowerThemeMeta(dockedSelectedCard.powers[0])?.hex ?? '#cccccc'}
          ></span>
          <span
            class={styles.dockedDot}
            style:background={getPowerThemeMeta(dockedSelectedCard.powers[1])?.hex ?? '#cccccc'}
          ></span>
        </span>
        <span class={styles.dockedName}>
          {dockedSelectedCard.roleName.replace(/\s+/g, ' ').trim()}
        </span>
        <span class={styles.dockedHint}>Tap hex · Preview</span>
      </button>
      <button
        type="button"
        class={styles.dockedCloseBtn}
        aria-label="Clear preview chip"
        onclick={returnCardToHand}
      >
        <X size={14} />
      </button>
    </div>
  {/if}

  <section
    class={[styles.handFan, { [styles.hasExpanded ?? '']: activeExpandedId !== null }]}
    aria-label={`${player.name}'s Hand`}
    data-hand-count={fanHand.length}
  >
    {#each fanCardItems as item (item.cardId)}
      <div
        class={[
          styles.cardSlot,
          {
            [styles.isSelected ?? '']: item.isSelected,
            [styles.isExpanded ?? '']: item.isExpanded,
            [styles.isDisabledCard ?? '']: item.isDisabled,
          },
        ]}
        style:--fan-deg={`${item.fanDeg.toFixed(2)}deg`}
        style:--fan-arc={String(item.fanArc)}
        style:--part-dir={String(item.partDir)}
        style:--card-idx={String(item.idx)}
        role="presentation"
        onpointerenter={(e) => {
          if (e.pointerType === 'mouse' && !item.isDisabled) hoveredCardId = item.cardId;
        }}
        onpointerleave={(e) => {
          if (e.pointerType === 'mouse' && hoveredCardId === item.cardId) hoveredCardId = null;
        }}
        onfocusin={(e) => {
          if (
            !item.isDisabled &&
            e.target instanceof Element &&
            e.target.matches(':focus-visible')
          ) {
            hoveredCardId = null;
            focusedCardId = item.cardId;
          }
        }}
        onfocusout={() => {
          if (focusedCardId === item.cardId) focusedCardId = null;
        }}
      >
        <div class={styles.cardVisualWrap}>
          <div class={styles.cardArtWrap} aria-hidden="true">
            <CardSvg
              roleText={getCardRolePrintText(item.card)}
              powers={item.card.powers}
              corridors={item.card.tiles}
              roleSpin={item.card.roleSpin}
              clipId={`hand-${String(item.cardId)}`}
              {titleOverrides}
              {blurbOverrides}
              class={styles.handSvg}
            />
          </div>
          <button
            type="button"
            class={styles.handCardBtn}
            disabled={item.isDisabled}
            aria-disabled={item.isDisabled ? 'true' : undefined}
            aria-label={
              item.isDisabled
                ? `${item.roleLabel} (cannot pick your previous Goal)`
                : `${item.roleLabel} (${item.card.powers[0]}, ${item.card.powers[1]})`
            }
            aria-pressed={item.isSelected ? 'true' : 'false'}
            onclick={(e) => {
              if (item.isDisabled) return;
              handleCardClick(item.cardId, e.currentTarget);
            }}
            oncontextmenu={(e) => {
              e.preventDefault();
              onInspectCard(item.cardId, `${player.name}'s hand`);
            }}
          ></button>
          <svg class={styles.hexFrameOverlay} viewBox="-106 -94 212 188" aria-hidden="true">
            <path d={OUTER_HEX_PATH} class={styles.hexHaloPath} />
            <path d={OUTER_HEX_PATH} class={styles.hexStrokePath} />
          </svg>
          <button
            type="button"
            class={styles.inspectBadge}
            title={`Inspect ${item.roleLabel}`}
            aria-label={`Inspect ${item.roleLabel}`}
            onclick={(e) => {
              e.stopPropagation();
              onInspectCard(item.cardId, `${player.name}'s hand`);
            }}
          >
            <Eye size={14} />
          </button>
        </div>
      </div>
    {/each}
  </section>

  {#if liftedCard}
    <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_noninteractive_element_interactions -->
    <div
      class={liftedStyles.liftedBackdrop}
      role="region"
      aria-label={`Selected card: ${liftedCard.roleName.replace(/\s+/g, ' ').trim()}`}
      onclick={(e) => {
        if (e.target === e.currentTarget) dockForPlacement();
      }}
    >
      <div {@attach attachLiftedEl} class={liftedStyles.liftedStage}>
        <div class={liftedStyles.liftedHexWrap} style:--lifted-rot={`${String(liftedRotDeg)}deg`}>
          <div class={liftedStyles.liftedRotator}>
            <CardSvg
              roleText={getCardRolePrintText(liftedCard)}
              powers={liftedCard.powers}
              corridors={liftedCard.tiles}
              roleSpin={liftedCard.roleSpin}
              clipId={`lifted-${String(liftedCard.id)}`}
              {titleOverrides}
              {blurbOverrides}
              class={liftedStyles.liftedSvg}
            />
            <svg class={liftedStyles.hexFrameOverlay} viewBox="-106 -94 212 188">
              <path d={OUTER_HEX_PATH} aria-hidden="true" class={liftedStyles.liftedHaloPath} />
              <path d={OUTER_HEX_PATH} aria-hidden="true" class={liftedStyles.liftedStrokePath} />
              <!-- svelte-ignore a11y_no_static_element_interactions -->
              <path
                d={OUTER_HEX_PATH}
                class={liftedStyles.liftedHitPath}
                data-lifted-card-body="true"
                onclick={(e) => e.stopPropagation()}
              />
            </svg>
          </div>
        </div>

        <div class={liftedStyles.liftedToolbar} role="toolbar" aria-label="Selected card actions">
          <button
            type="button"
            class={liftedStyles.liftedIconBtn}
            title="Rotate counter-clockwise (Q)"
            aria-label="Rotate selected card counter-clockwise"
            onclick={() => onRotate(-1)}
          >
            <RotateCcw size={18} />
          </button>
          <button
            type="button"
            class={liftedStyles.liftedPrimaryBtn}
            aria-label="Place on Maze"
            onclick={dockForPlacement}
          >
            <MapPin size={16} />
            <span>Place on Maze</span>
          </button>
          <button
            type="button"
            class={liftedStyles.liftedIconBtn}
            title="Rotate clockwise (E)"
            aria-label="Rotate selected card clockwise"
            onclick={() => onRotate(1)}
          >
            <RotateCw size={18} />
          </button>
          <button
            type="button"
            class={liftedStyles.liftedIconBtn}
            title="Return card to hand (Esc)"
            aria-label="Return card to hand"
            onclick={returnCardToHand}
          >
            <X size={18} />
          </button>
        </div>
      </div>
    </div>
  {/if}
</div>
