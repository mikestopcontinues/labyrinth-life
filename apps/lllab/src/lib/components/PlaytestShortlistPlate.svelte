<script lang="ts">
  import ExternalLink from '@lucide/svelte/icons/external-link';
  import { aiMetricValue, bggRatingValue } from '~/lib/domain/landscape';
  import { buildPlaytestHref } from '~/lib/domain/playtestLink';
  import { formatAxisValue } from '~/lib/domain/ruleset';
  import type { PlaytestShortlistItem } from '~/lib/domain/shortlist';
  import { formatTargetVector } from '~/lib/domain/targetOverrides';
  import { Badge, Button, LinkButton, Plate, PlateHeader } from '~/ui/svelte';
  import styles from './PlaytestShortlistPlate.module.css';

  interface Props {
    readonly items: readonly PlaytestShortlistItem[];
    readonly selectedKey?: string | null;
    readonly title?: string;
    readonly subtitle?: string;
    readonly onSelectKey?: (key: string) => void;
    readonly hrefForKey?: (key: string) => string;
  }

  let {
    items,
    selectedKey = null,
    title = 'Playtest Shortlist',
    subtitle,
    onSelectKey,
    hrefForKey,
  }: Props = $props();

  const viewItems = $derived(
    items.map((item) => {
      const targets = item.record.bayes?.targetOpt?.optimal ?? null;
      return {
        item,
        isSelected: Boolean(selectedKey) && selectedKey === item.key,
        targets,
        playHref: buildPlaytestHref(item.record.axes, targets),
        bgg: bggRatingValue(item.record),
        ai: aiMetricValue(item.record),
        headline: `${formatAxisValue('board', item.record.axes.board)} · ${formatAxisValue('hazard_move', item.record.axes.hazard_move)}`,
      };
    }),
  );
</script>

{#if items.length > 0}
  <Plate aria-label="Playtest shortlist">
    <PlateHeader {title}>
      {#snippet controls()}
        {#if subtitle}
          <span class={styles.subtitle}>{subtitle}</span>
        {/if}
      {/snippet}
    </PlateHeader>

    <div class={styles.grid}>
      {#each viewItems as row (row.item.key)}
        <article class={[styles.item, row.isSelected && styles.isSelected]}>
          <div class={styles.itemHead}>
            <span class={styles.slotLabel}>{row.item.slotLabel}</span>
            {#if row.item.record.jointParetoStd}
              <Badge tone="accent">Frontier</Badge>
            {/if}
          </div>

          <h3 class={styles.headline}>{row.headline}</h3>

          <p class={styles.diffLine}>
            {#if row.item.diffsFromReference.length > 0}
              {row.item.diffsFromReference.join(' · ')}
            {:else}
              <span>Baseline reference candidate</span>
            {/if}
            {#if row.targets}
              {' '}
              <span class={styles.targetNote}>· {formatTargetVector(row.targets)} pts</span>
            {/if}
          </p>

          <div class={styles.metrics}>
            <div class={styles.metric}>
              <span class={styles.metricLabel}>AI</span>
              <span class={['mono', styles.metricValue]}>{row.ai.toFixed(1)}</span>
            </div>
            <div class={styles.metric}>
              <span class={styles.metricLabel}>BGG</span>
              <span class={['mono', styles.metricValue]}>{row.bgg.toFixed(2)}</span>
            </div>
            <div class={styles.metric}>
              <span class={styles.metricLabel}>Teach</span>
              <span class={['mono', styles.metricValue]}>
                {row.item.record.audience.teachMin.toFixed(1)}m
              </span>
            </div>
            <div class={styles.metric}>
              <span class={styles.metricLabel}>Games</span>
              <span class={['mono', styles.metricValue]}>{row.item.record.ai.avgN}</span>
            </div>
          </div>

          <div class={styles.actions}>
            <LinkButton
              href={row.playHref}
              target="_blank"
              rel="noopener noreferrer"
              variant="default"
              aria-label={`Play ${row.item.slotLabel} (${row.headline}) in Playtest`}
            >
              <span>Play in Playtest</span>
              <ExternalLink size={12} strokeWidth={1.8} aria-hidden="true" />
            </LinkButton>

            {#if onSelectKey}
              <Button
                variant="quiet"
                aria-pressed={row.isSelected}
                onclick={() => onSelectKey(row.item.key)}
              >
                {row.isSelected ? 'Selected' : 'Inspect'}
              </Button>
            {:else if hrefForKey}
              <LinkButton href={hrefForKey(row.item.key)} variant="quiet">Inspect</LinkButton>
            {/if}
          </div>
        </article>
      {/each}
    </div>
  </Plate>
{/if}
