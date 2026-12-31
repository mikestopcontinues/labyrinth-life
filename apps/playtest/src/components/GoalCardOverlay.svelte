<script lang="ts">
  import type { RulesetSpec } from '@lablife/contract';
  import type { PlayerState } from '@lablife/engine';
  import {
    CardSvg,
    Dialog,
    DialogCloseButton,
    OUTER_HEX_PATH,
    PowerPill,
    SeatDot,
  } from '@lablife/ui/svelte';
  import X from '@lucide/svelte/icons/x';
  import type { TableCardView } from '../controllers/tableSessionAdapter';
  import { getActivePowerCopy, getCardRolePrintText, getPowerPillLabel } from '../rulesetCardCopy';
  import styles from './GoalCardOverlay.module.css';

  interface Props {
    readonly player: PlayerState;
    readonly card: TableCardView;
    readonly knownHandCards?: readonly TableCardView[];
    readonly targetPoints: number;
    readonly ruleset: RulesetSpec;
    readonly titleOverrides: Readonly<Record<string, string>>;
    readonly blurbOverrides: Readonly<Record<string, string>>;
    readonly onClose: () => void;
  }

  let {
    player,
    card,
    knownHandCards = [],
    targetPoints,
    ruleset,
    titleOverrides,
    blurbOverrides,
    onClose,
  }: Props = $props();

  const power0Copy = $derived(getActivePowerCopy(card.powers[0], ruleset));
  const power1Copy = $derived(getActivePowerCopy(card.powers[1], ruleset));
  const roleLabel = $derived(card.roleName.replace(/\s+/g, ' ').trim());
</script>

<Dialog
  open={true}
  onOpenChange={(open) => {
    if (!open) onClose();
  }}
  ariaLabel={`${player.name}'s Goal card: ${roleLabel}`}
  overlayClass={styles.overlay}
  positionerClass={styles.positioner}
  contentClass={styles.stage}
>
  <div class={styles.headerPill}>
    <SeatDot color={player.color} />
    <strong>{player.name}</strong>
    <span class={styles.headerScore}>{player.score}/{targetPoints}</span>
    <span class={styles.headerTag}>Goal</span>
    <DialogCloseButton class={styles.closeBtn} aria-label="Close goal card">
      <X size={16} />
    </DialogCloseButton>
  </div>

  <div class={styles.hexWrap}>
    <CardSvg
      roleText={getCardRolePrintText(card)}
      powers={card.powers}
      corridors={card.tiles}
      roleSpin={card.roleSpin}
      clipId={`goal-overlay-${String(player.id)}-${String(card.id)}`}
      {titleOverrides}
      {blurbOverrides}
      class={styles.hexSvg}
    />
    <svg class={styles.hexOverlay} viewBox="-106 -94 212 188" aria-hidden="true">
      <path d={OUTER_HEX_PATH} class={styles.hexHalo} />
      <path d={OUTER_HEX_PATH} class={styles.hexStroke} />
    </svg>
  </div>

  <div class={styles.powerSummary}>
    <div class={styles.powerRow}>
      <PowerPill
        power={card.powers[0]}
        size="sm"
        label={getPowerPillLabel(card.powers[0], ruleset)}
      />
      <span>{power0Copy.blurb}</span>
    </div>
    <div class={styles.powerRow}>
      <PowerPill
        power={card.powers[1]}
        size="sm"
        label={getPowerPillLabel(card.powers[1], ruleset)}
      />
      <span>{power1Copy.blurb}</span>
    </div>
    {#if knownHandCards.length > 0}
      <div class={styles.knownHandNote} data-known-hand-count={knownHandCards.length}>
        <strong>Known hand (peeked):</strong>{' '}
        {#each knownHandCards as kc, idx (kc.id)}
          <span>
            {idx > 0 ? ', ' : ''}{kc.roleName.replace(/\s+/g, ' ').trim()} ({kc.powers[0]}/{
              kc.powers[1]
            })
          </span>
        {/each}
      </div>
    {/if}
  </div>
</Dialog>
