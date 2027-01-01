<script lang="ts">
  import { getPowerThemeMeta } from '@lablife/contract';
  import type { PowerName } from '@lablife/engine';
  import type { SoloHudChip, SoloOpenCard } from '../controllers/soloAdapters';
  import type { TableCardView } from '../controllers/tableSessionAdapter';
  import styles from './FloatingScoreStrip.module.css';
  import soloStyles from './SoloHudStrip.module.css';

  const getGoalPowerCode = (power: PowerName): string => power.slice(0, 3).toUpperCase();

  interface Props {
    readonly title: string;
    readonly chips: readonly SoloHudChip[];
    readonly openCards: readonly SoloOpenCard[];
    readonly cardsById: Readonly<Record<number, TableCardView>>;
    readonly turn: number;
    readonly activeInspectCardId?: number | null;
    readonly onInspectCard: (cardId: number, subtitle: string) => void;
  }

  let {
    title,
    chips,
    openCards,
    cardsById,
    turn,
    activeInspectCardId = null,
    onInspectCard,
  }: Props = $props();

  const openCardItems = $derived.by(() =>
    openCards.map((oc) => {
      const card = cardsById[oc.id] ?? null;
      const roleTitle = card?.roleName.replace(/\s+/g, ' ').trim() ?? `Card #${String(oc.id)}`;
      const powerChips = card
        ? card.powers.map((pw) => {
            const meta = getPowerThemeMeta(pw);
            return {
              power: pw,
              hex: meta?.hex ?? '#e5e7eb',
              iconPath: meta?.iconPath,
              code: getGoalPowerCode(pw),
              label: meta?.displayName ?? pw,
            };
          })
        : [];
      const powerNames = powerChips.map((p) => p.label).join(', ');
      return {
        ...oc,
        roleTitle,
        powerChips,
        tooltip: powerNames
          ? `${oc.tag} — ${roleTitle} (${powerNames})`
          : `${oc.tag} — ${roleTitle}`,
        isSelected: activeInspectCardId === oc.id,
      };
    }),
  );
</script>

<div
  class={`${styles.scoreHud ?? ''} ${soloStyles.soloHud ?? ''}`}
  role="region"
  aria-label="Solo status"
>
  <div class={`${styles.scoreBar ?? ''} ${soloStyles.soloBar ?? ''}`}>
    <div class={soloStyles.statusCluster}>
      <span class={styles.statusTag} title={`1P Solo · Turn ${String(turn)}`}>Solo</span>
      <span class={soloStyles.soloTitle}>{title}</span>
      {#each chips as chip (chip.label)}
        <span
          class={[
            styles.twinSummaryChip,
            { [soloStyles.chipSecondary ?? '']: chip.tier === 'secondary' && !chip.detail },
          ]}
          title={chip.detail ? `${chip.label}: ${chip.detail}` : `${chip.label}: ${chip.value}`}
        >
          <span class={soloStyles.chipLabelFull}>{`${chip.label} `}</span>
          {#if chip.shortLabel}
            <span class={soloStyles.chipLabelShort} aria-hidden="true">
              {`${chip.shortLabel} `}
            </span>
          {/if}
          <strong>{chip.value}</strong>
          {#if chip.detail}
            <span class={soloStyles.chipDetail}>{` (${chip.detail})`}</span>
          {/if}
        </span>
      {/each}
    </div>

    {#if openCardItems.length > 0}
      <div class={soloStyles.goalDivider} aria-hidden="true"></div>
      <div
        class={`${styles.seatPills ?? ''} ${soloStyles.goalPillsRow ?? ''}`}
        role="group"
        aria-label="Active Solo goals"
      >
        {#each openCardItems as oc (`${oc.tag}-${oc.id}`)}
          <button
            type="button"
            class={[
              styles.seatPillBtn,
              soloStyles.goalPillBtn,
              {
                [styles.isGoalOpen ?? '']: oc.isSelected,
                [soloStyles.isSelectedGoal ?? '']: oc.isSelected,
                [soloStyles.personaPill ?? '']: oc.kind === 'persona',
              },
            ]}
            aria-pressed={oc.isSelected ? 'true' : 'false'}
            title={oc.tooltip}
            data-solo-goal-pill={oc.id}
            data-solo-goal-kind={oc.kind}
            onclick={() => onInspectCard(oc.id, oc.tag)}
          >
            <span class={soloStyles.goalTag}>{oc.shortTag}</span>
            <span class={soloStyles.goalRoleName}>{oc.roleTitle}</span>
            {#if oc.powerChips.length > 0}
              <span class={styles.goalChipsPair}>
                {#each oc.powerChips as chip (`${oc.tag}-${oc.id}-${chip.power}`)}
                  <span
                    class={`${styles.goalPowerChip ?? ''} ${soloStyles.soloPowerChip ?? ''}`}
                    style:background={chip.hex}
                    title={chip.label}
                    data-goal-power={chip.power}
                  >
                    {#if chip.iconPath}
                      <svg
                        class={styles.goalPowerIcon}
                        viewBox="-1.05 -1.05 2.1 2.1"
                        aria-hidden="true"
                      >
                        <path d={chip.iconPath} fill="#0e0e11" />
                      </svg>
                    {/if}
                    <span class={`${styles.goalCodeText ?? ''} ${soloStyles.soloPowerCode ?? ''}`}>
                      {chip.code}
                    </span>
                  </span>
                {/each}
              </span>
            {/if}
          </button>
        {/each}
      </div>
    {/if}
  </div>
</div>
