<script lang="ts">
  import { aiMetricValue, bggRatingValue, classifyConfidence } from '~/lib/domain/landscape';
  import { formatRulesetLines, type RulesetDisplayToken } from '~/lib/domain/ruleset';
  import type { JointRecord } from '~/lib/domain/schemas';
  import {
    formatTargetVector,
    hasActiveTargetAtBound,
    monotonicDirectionLabel,
  } from '~/lib/domain/targetOverrides';
  import {
    Badge,
    DataTable,
    LowConfMark,
    Plate,
    PlateHeader,
    PowerSwatch,
    TableScroll,
  } from '~/ui/svelte';
  import styles from '../RulesPage.module.css';

  interface Props {
    readonly frontier: readonly JointRecord[];
    readonly selectedKey: string;
    readonly hasDecoupledTargets: boolean;
    readonly hrefForKey: (key: string) => string;
    readonly onSelect: (key: string) => void;
  }

  let { frontier, selectedKey, hasDecoupledTargets, hrefForKey, onSelect }: Props = $props();

  const rows = $derived(
    frontier.map((record, idx) => ({
      record,
      rank: idx + 1,
      lines: formatRulesetLines(record.axes),
      confidence: classifyConfidence(record),
      aiScore: aiMetricValue(record),
      bgg: bggRatingValue(record),
    })),
  );
</script>

{#snippet tokenLine(tokens: readonly RulesetDisplayToken[], primary?: boolean)}
  <span data-rule-line="" class={[styles.ruleLine, primary && styles.ruleLinePrimary]}>
    {#each tokens as tok, idx (`${tok.text}:${tok.swatch ?? ''}`)}
      {#if idx > 0}
        <span class={styles.ruleSep} aria-hidden="true">·</span>
      {/if}
      <span class={styles.ruleTok}>
        {#if tok.swatch}
          <PowerSwatch color={tok.swatch} />
        {/if}
        <span>{tok.text}</span>
      </span>
    {/each}
  </span>
{/snippet}

<Plate>
  <PlateHeader title="Top Trade-Off Rulesets" />
  <TableScroll>
    <DataTable interactive>
      <thead>
        <tr>
          <th>#</th>
          <th>Ruleset</th>
          {#if hasDecoupledTargets}
            <th class="num" title="Independently optimized 2P–5P point targets for each ruleset">
              Targets (2P–5P)
            </th>
          {/if}
          <th class="num">AI (2P–5P)</th>
          <th class="num">Games</th>
          <th class="num">BGG</th>
          <th class="num">Teach</th>
        </tr>
      </thead>
      <tbody>
        {#each rows as row (row.record.key)}
          <tr
            class={[row.record.key === selectedKey && 'is-selected']}
            onclick={(ev) => {
              if (ev.metaKey || ev.ctrlKey || ev.shiftKey || ev.altKey) return;
              if (ev.target instanceof Element && ev.target.closest('a, button')) return;
              onSelect(row.record.key);
            }}
          >
            <td class="mono">{row.rank}</td>
            <td>
              <a
                href={hrefForKey(row.record.key)}
                class={styles.rowLink}
                onclick={(ev) => {
                  if (ev.metaKey || ev.ctrlKey || ev.shiftKey || ev.altKey) return;
                  ev.preventDefault();
                  onSelect(row.record.key);
                }}
              >
                <span class={styles.ruleLines}>
                  {@render tokenLine(row.lines.turn, true)}
                  {@render tokenLine(row.lines.hazardsVoid)}
                  {@render tokenLine(row.lines.powersEndgame)}
                </span>
              </a>
            </td>
            {#if hasDecoupledTargets}
              <td class="num mono">
                {#if row.record.bayes?.targetOpt}
                  <span
                    title={`Optimal: ${formatTargetVector(row.record.bayes.targetOpt.optimal)} · Monotonic (${monotonicDirectionLabel(row.record.bayes.targetOpt.monotonic)}): ${formatTargetVector(row.record.bayes.targetOpt.monotonic)}`}
                  >
                    {formatTargetVector(row.record.bayes.targetOpt.optimal)}
                    {#if hasActiveTargetAtBound(row.record.bayes.targetOpt)}
                      {' '}
                      <Badge tone="caution">bound</Badge>
                    {/if}
                  </span>
                {:else}
                  —
                {/if}
              </td>
            {/if}
            <td class="num"><strong>{row.aiScore.toFixed(2)}</strong></td>
            <td class="num">
              {#if row.confidence !== 'confident'}
                <LowConfMark
                  title={
                    row.confidence === 'estimated'
                      ? 'Low confidence (predicted, 0 games tested)'
                      : `Low confidence (${row.record.ai.avgN} games tested)`
                  }
                />{' '}
                {row.record.ai.avgN}
              {:else}
                {row.record.ai.avgN}
              {/if}
            </td>
            <td class="num"><strong>{row.bgg.toFixed(3)}</strong></td>
            <td class="num">{row.record.audience.teachMin.toFixed(1)}m</td>
          </tr>
        {/each}
      </tbody>
    </DataTable>
  </TableScroll>
</Plate>
