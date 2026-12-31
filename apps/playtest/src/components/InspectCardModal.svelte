<script lang="ts">
  import type { RulesetSpec } from '@lablife/contract';
  import { CardSvg, Dialog, PowerPill } from '@lablife/ui/svelte';
  import type { TableCardView } from '../controllers/tableSessionAdapter';
  import { getActivePowerCopy, getCardRolePrintText, getPowerPillLabel } from '../rulesetCardCopy';
  import styles from './InspectCardModal.module.css';
  import ui from './ui.module.css';

  interface Props {
    readonly card: TableCardView;
    readonly ruleset: RulesetSpec;
    readonly subtitle?: string;
    readonly titleOverrides: Readonly<Record<string, string>>;
    readonly blurbOverrides: Readonly<Record<string, string>>;
    readonly onClose: () => void;
  }

  let { card, ruleset, subtitle, titleOverrides, blurbOverrides, onClose }: Props = $props();

  const power0Copy = $derived(getActivePowerCopy(card.powers[0], ruleset));
  const power1Copy = $derived(getActivePowerCopy(card.powers[1], ruleset));
</script>

<Dialog
  open={true}
  onOpenChange={(open) => {
    if (!open) onClose();
  }}
  ariaLabel={`Inspect ${card.roleName.replace(/\s+/g, ' ').trim()}`}
  contentClass={styles.inspectCardModal}
>
  {#if subtitle}
    <div class={styles.inspectSubtitle}>{subtitle}</div>
  {/if}

  <CardSvg
    roleText={getCardRolePrintText(card)}
    powers={card.powers}
    corridors={card.tiles}
    roleSpin={card.roleSpin}
    clipId={`inspect-${String(card.id)}`}
    {titleOverrides}
    {blurbOverrides}
    class={styles.inspectSvg}
  />

  <div class={styles.inspectPowerList}>
    <div class={styles.inspectPowerRow}>
      <PowerPill power={card.powers[0]} label={getPowerPillLabel(card.powers[0], ruleset)} />
      <span>{power0Copy.description}</span>
    </div>
    <div class={styles.inspectPowerRow}>
      <PowerPill power={card.powers[1]} label={getPowerPillLabel(card.powers[1], ruleset)} />
      <span>{power1Copy.description}</span>
    </div>
  </div>

  <button type="button" class={ui.btnSecondary} onclick={onClose}>Close</button>
</Dialog>
