<script lang="ts">
  import type { CardDef } from '@lablife/engine';
  import { CardSvg, OUTER_HEX_PATH } from '@lablife/ui/svelte';
  import { getCardRolePrintText } from '../rulesetCardCopy';
  import styles from './TurnPromptPill.module.css';

  interface Props {
    readonly card: CardDef;
    readonly clipId: string;
    readonly ariaLabel?: string;
    readonly selected?: boolean;
    readonly titleOverrides: Readonly<Record<string, string>>;
    readonly blurbOverrides: Readonly<Record<string, string>>;
    readonly onSelect: () => void;
  }

  let { card, clipId, ariaLabel, selected, titleOverrides, blurbOverrides, onSelect }: Props =
    $props();
</script>

<div class={styles.cardChoiceHexWrap}>
  <button
    type="button"
    class={styles.cardChoiceBtn}
    aria-label={ariaLabel}
    aria-pressed={selected !== undefined ? (selected ? 'true' : 'false') : undefined}
    onclick={onSelect}
  >
    <CardSvg
      roleText={getCardRolePrintText(card)}
      powers={card.powers}
      corridors={card.tiles}
      roleSpin={card.roleSpin}
      {clipId}
      {titleOverrides}
      {blurbOverrides}
      class={styles.cardChoiceSvg}
    />
  </button>
  <svg class={styles.cardChoiceHexFrame} viewBox="-106 -94 212 188" aria-hidden="true">
    <path d={OUTER_HEX_PATH} class={styles.cardChoiceHexHalo} />
    <path d={OUTER_HEX_PATH} class={styles.cardChoiceHexRing} />
  </svg>
</div>
