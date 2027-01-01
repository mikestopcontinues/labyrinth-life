<script lang="ts">
  import ExternalLink from '@lucide/svelte/icons/external-link';
  import type { Snippet } from 'svelte';
  import { resolveSoloPlaytestTarget } from '~/lib/domain/playtestLink';
  import type { SoloDatasetKey, SoloRulesModeSpec } from '~/lib/domain/solo';
  import { formatSoloVariationSpec } from '~/lib/domain/soloFormat';
  import {
    Badge,
    Cluster,
    DefinitionGrid,
    DefinitionItem,
    LinkButton,
    Plate,
    PlateBody,
    PlateHeader,
  } from '~/ui';
  import styles from './SoloRulesModeCard.module.css';

  interface Props {
    readonly number?: string;
    readonly mode: SoloRulesModeSpec;
    readonly dataset?: SoloDatasetKey;
    readonly headerAction?: Snippet;
  }

  let { number, mode, dataset, headerAction }: Props = $props();

  const playTarget = $derived(resolveSoloPlaytestTarget(mode.archetype, { dataset }));
  const playLabel = $derived(playTarget?.variant === 'v7' ? 'Play v7 Solo' : 'Play Solo');
</script>

<Plate aria-label={`${mode.name} rules`}>
  <PlateHeader {number} title={`${mode.name} · Rules`}>
    {#snippet controls()}
      <Cluster gap="xs">
        {#if mode.currentChampionLabel}
          <Badge tone="accent" title={mode.currentChampionLabel}>
            {formatSoloVariationSpec(mode.currentChampionLabel).headline}
          </Badge>
        {/if}
        {#if playTarget}
          <LinkButton
            href={playTarget.href}
            target="_blank"
            rel="noopener noreferrer"
            title={
              playTarget.variant === 'v7'
                ? 'Open the v7 preset matching these documented rules in Playtest'
                : 'Open the active 1P Solo preset for this mode in Playtest'
            }
            aria-label={`${playLabel}: ${mode.name} in Playtest`}
          >
            <span>{playLabel}</span>
            <ExternalLink size={12} strokeWidth={1.8} aria-hidden="true" />
          </LinkButton>
        {/if}
        {#if headerAction}
          {@render headerAction()}
        {/if}
      </Cluster>
    {/snippet}
  </PlateHeader>

  <PlateBody>
    {#if mode.tagline}
      <p class={styles.tagline}>{mode.tagline}</p>
    {/if}

    <div class={styles.rulesGrid}>
      {#if mode.setup.length > 0}
        <div class={styles.ruleSection}>
          <span class="eyebrow">Setup</span>
          <ul class={styles.ruleList}>
            {#each mode.setup as line (line)}
              <li>{line}</li>
            {/each}
          </ul>
        </div>
      {/if}

      {#if mode.turnStructure.length > 0}
        <div class={styles.ruleSection}>
          <span class="eyebrow">Turn Structure</span>
          <ol class={styles.ruleList}>
            {#each mode.turnStructure as line (line)}
              <li>{line.replace(/^\d+\.\s*/, '')}</li>
            {/each}
          </ol>
        </div>
      {/if}

      {#if mode.specialRules.length > 0}
        <div class={styles.ruleSection}>
          <span class="eyebrow">Mode Rules</span>
          <ul class={styles.ruleList}>
            {#each mode.specialRules as line (line)}
              <li>{line}</li>
            {/each}
          </ul>
        </div>
      {/if}

      <div class={styles.ruleSection}>
        <span class="eyebrow">Win / Loss &amp; Difficulty</span>
        <DefinitionGrid columns={2}>
          <DefinitionItem label="Win">{mode.winLoss.win}</DefinitionItem>
          <DefinitionItem label="Loss">{mode.winLoss.loss}</DefinitionItem>
        </DefinitionGrid>
        {#if mode.winLoss.difficultyLadder.length > 0}
          <ul class={styles.ruleList}>
            {#each mode.winLoss.difficultyLadder as rung (rung)}
              <li>{rung}</li>
            {/each}
          </ul>
        {/if}
      </div>
    </div>
  </PlateBody>
</Plate>
