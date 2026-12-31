<script lang="ts">
  import type { CoordKey, PlacedCard } from '@lablife/engine';
  import { CardSvgGroup, STANDARD_CARD_LAYOUT, svgButtonAttrs } from '@lablife/ui/svelte';
  import type { TableCardView } from '../controllers/tableSessionAdapter';
  import { getCardRolePrintText } from '../rulesetCardCopy';
  import { SHARED_HEX_BORDER_PATH } from './boardCraftGeometry';
  import styles from './HexBoard.module.css';

  const cardHighlightClass = (kind: 'selected' | 'target' | 'goal-match'): string => {
    if (kind === 'selected') return styles.boardCardRingSelected ?? '';
    if (kind === 'target') return styles.boardCardRingTarget ?? '';
    return styles.boardCardRingGoalMatch ?? '';
  };

  interface Props {
    readonly keyId: CoordKey;
    readonly px: number;
    readonly py: number;
    readonly placed: PlacedCard;
    readonly card: TableCardView;
    readonly isTargetable: boolean;
    readonly canInspect: boolean;
    readonly isEligible: boolean;
    readonly isReceded: boolean;
    readonly isDimmed: boolean;
    readonly isRecent: boolean;
    readonly highlightKind: 'selected' | 'target' | 'goal-match' | null;
    readonly titleOverrides?: Readonly<Record<string, string>>;
    readonly blurbOverrides?: Readonly<Record<string, string>>;
    readonly onSelectBoardCard: (key: CoordKey) => void;
    readonly onInspectBoardCard?: (cardId: number, coord: PlacedCard['coord']) => void;
    readonly shouldIgnoreClick: () => boolean;
  }

  let {
    keyId,
    px,
    py,
    placed,
    card,
    isTargetable,
    canInspect,
    isEligible,
    isReceded,
    isDimmed,
    isRecent,
    highlightKind,
    titleOverrides,
    blurbOverrides,
    onSelectBoardCard,
    onInspectBoardCard,
    shouldIgnoreClick,
  }: Props = $props();

  const roleText = $derived(card.roleName.replace(/\s+/g, ' ').trim());
  const ariaLabel = $derived(
    isTargetable
      ? `Select board card at (${String(placed.coord.q)}, ${String(placed.coord.r)}): ${roleText}`
      : `Inspect board card at (${String(placed.coord.q)}, ${String(placed.coord.r)}): ${roleText}`,
  );
  const handleClick = $derived(
    isTargetable
      ? () => onSelectBoardCard(keyId)
      : onInspectBoardCard
        ? () => onInspectBoardCard(placed.cardId, placed.coord)
        : undefined,
  );
  const btnAttrs = $derived(
    handleClick
      ? svgButtonAttrs({ label: ariaLabel, onActivate: handleClick, shouldIgnoreClick })
      : null,
  );
</script>

<g
  transform={`translate(${px.toFixed(2)} ${py.toFixed(2)})`}
  class={[styles.boardCardWrap, { [styles.inspectableCard ?? '']: canInspect }]}
>
  {#if isRecent}
    <path d={SHARED_HEX_BORDER_PATH} class={styles.cardSnapPulse} pointer-events="none" />
  {/if}

  <g aria-hidden="true">
    <CardSvgGroup
      roleText={getCardRolePrintText(card)}
      powers={card.powers}
      corridors={card.tiles}
      roleSpin={card.roleSpin}
      rotation={placed.rotation}
      clipId={`board-card-${keyId.replace(',', '_')}`}
      sharedClipPrefix="ll-board"
      {titleOverrides}
      {blurbOverrides}
      highlight={null}
      dimmed={isDimmed}
      stackCount={placed.underStack.length}
    />
  </g>
  {#if btnAttrs}
    <g {...btnAttrs}>
      <path d={SHARED_HEX_BORDER_PATH} fill="transparent" />
    </g>
  {/if}

  {#if isReceded}
    <path
      d={STANDARD_CARD_LAYOUT.innerMaskPath}
      class={styles.nonEligibleVeil}
      pointer-events="none"
    />
  {/if}

  {#if isEligible}
    <path
      d={SHARED_HEX_BORDER_PATH}
      transform="scale(0.946)"
      fill="none"
      pointer-events="none"
      class={styles.eligibleRimHalo}
    />
    <path
      d={SHARED_HEX_BORDER_PATH}
      transform="scale(0.946)"
      fill="none"
      pointer-events="none"
      class={styles.eligibleRimStroke}
    />
  {/if}

  {#if highlightKind}
    {#if highlightKind === 'selected'}
      <path
        d={SHARED_HEX_BORDER_PATH}
        transform="scale(0.946)"
        fill="none"
        pointer-events="none"
        class={styles.boardCardRingHalo}
      />
    {/if}
    <path
      d={SHARED_HEX_BORDER_PATH}
      transform="scale(0.946)"
      fill="none"
      pointer-events="none"
      class={`${styles.boardCardRing ?? ''} ${cardHighlightClass(highlightKind)}`}
    />
  {/if}

  <path
    d={SHARED_HEX_BORDER_PATH}
    transform="scale(0.946)"
    fill="none"
    pointer-events="none"
    class={styles.boardCardFocusRing}
  />
</g>
