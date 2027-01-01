<script lang="ts">
  import type { RulesetSpec } from '@lablife/contract';
  import { CardSvg, Dialog, PowerPill } from '@lablife/ui';
  import type { TableCardView } from '../controllers/tableSessionAdapter';
  import { getActivePowerCopy, getCardRolePrintText } from '../rulesetCardCopy';
  import styles from './InspectCardModal.module.css';
  import ui from './ui.module.css';

  interface Props {
    readonly card: TableCardView;
    readonly ruleset: RulesetSpec;
    readonly subtitle?: string;
    readonly blurbOverrides: Readonly<Record<string, string>>;
    readonly descriptionOverrides?: Readonly<Record<string, string>>;
    readonly onClose: () => void;
  }

  let { card, ruleset, subtitle, blurbOverrides, descriptionOverrides, onClose }: Props = $props();

  const power0Desc = $derived(
    descriptionOverrides?.[card.powers[0]] ??
      getActivePowerCopy(card.powers[0], ruleset).description,
  );
  const power1Desc = $derived(
    descriptionOverrides?.[card.powers[1]] ??
      getActivePowerCopy(card.powers[1], ruleset).description,
  );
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
    {blurbOverrides}
    class={styles.inspectSvg}
  />

  <div class={styles.inspectPowerList}>
    <div class={styles.inspectPowerRow}>
      <PowerPill power={card.powers[0]} />
      <span>{power0Desc}</span>
    </div>
    <div class={styles.inspectPowerRow}>
      <PowerPill power={card.powers[1]} />
      <span>{power1Desc}</span>
    </div>
  </div>

  <button type="button" class={ui.btnSecondary} onclick={onClose}>Close</button>
</Dialog>
