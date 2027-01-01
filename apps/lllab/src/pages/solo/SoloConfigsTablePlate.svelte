<script lang="ts">
  import ExternalLink from '@lucide/svelte/icons/external-link';
  import { resolveSoloPlaytestTarget } from '~/lib/domain/playtestLink';
  import {
    getOracleEvalTier,
    getPrimaryEvalTier,
    humanSoloArchetype,
    isSoloBayesDataset,
    type SoloAudienceModeOverlay,
    type SoloConfigAblationSummary,
    type SoloConfigEntry,
    type SoloDatasetKey,
  } from '~/lib/domain/solo';
  import {
    formatSoloPct,
    formatSoloPct1,
    formatSoloSigned1,
    formatSoloSignedPct1,
  } from '~/lib/domain/soloCharts';
  import { formatSoloVariationSpec } from '~/lib/domain/soloFormat';
  import { Badge, DataTable, Plate, PlateHeader, TableScroll } from '~/ui';
  import styles from '../SoloPage.module.css';

  interface Props {
    readonly mode: 'champions' | 'all';
    readonly distilled?: boolean;
    readonly showPlayAction?: boolean;
    readonly dataset?: SoloDatasetKey;
    readonly number?: string;
    readonly title: string;
    readonly configs: readonly SoloConfigEntry[];
    readonly selectedConfigId: string;
    readonly hasControls: boolean;
    readonly hasAudienceOverlay?: boolean;
    readonly audienceStudyLabel?: string | null;
    readonly hasAblations: boolean;
    readonly hasOracleTier: boolean;
    readonly hasStallRotary: boolean;
    readonly primaryTierColLabel: string;
    readonly oracleTierColLabel: string;
    readonly controlsByArchetype: ReadonlyMap<string, SoloConfigEntry>;
    readonly ablationByConfig: ReadonlyMap<string, SoloConfigAblationSummary>;
    readonly audienceByVariant: Readonly<Record<string, SoloAudienceModeOverlay>>;
    readonly audienceByArchetype?: Readonly<Record<string, SoloAudienceModeOverlay>>;
    readonly onSelectConfig: (configId: string) => void;
  }

  let {
    mode,
    distilled = false,
    showPlayAction = false,
    dataset,
    number,
    title,
    configs,
    selectedConfigId,
    hasControls,
    hasAudienceOverlay = false,
    audienceStudyLabel = null,
    hasAblations,
    hasOracleTier,
    hasStallRotary,
    primaryTierColLabel,
    oracleTierColLabel,
    controlsByArchetype,
    ablationByConfig,
    audienceByVariant,
    audienceByArchetype,
    onSelectConfig,
  }: Props = $props();

  const isChampions = $derived(mode === 'champions');
  const showFullMetrics = $derived(!distilled);
  const showAudienceCols = $derived(
    isChampions && (hasAudienceOverlay || configs.some((c) => Boolean(c.liveAudience))),
  );

  const rows = $derived(
    configs.map((cfg, idx) => {
      const pTier = getPrimaryEvalTier(cfg.tiers);
      const orc = getOracleEvalTier(cfg.tiers);
      const abl = ablationByConfig.get(cfg.configId) ?? null;
      const ctrl =
        !isChampions && cfg.isControl ? null : (controlsByArchetype.get(cfg.archetype) ?? null);
      const ctrlDelta = ctrl ? cfg.score.total - ctrl.score.total : null;
      const exactVariantAud = audienceByVariant[cfg.label] ?? null;
      const aud =
        exactVariantAud ??
        (isChampions && audienceByArchetype && !isSoloBayesDataset(dataset)
          ? (audienceByArchetype[cfg.archetype] ?? null)
          : null);
      const liveAud = cfg.liveAudience ?? null;
      const bggDisplay = aud
        ? {
            bgg: aud.unifiedSoloBgg,
            okPct: Math.round(aud.unified1PApprovalPct),
            source: audienceStudyLabel ?? 'SoloCQR v3',
          }
        : liveAud
          ? {
              bgg: liveAud.soloBgg,
              okPct: Math.round(100 - liveAud.soloNotRecPct),
              source: 'Live Rust solo model',
            }
          : null;
      const spec = formatSoloVariationSpec(cfg.label);
      const secondaryLines = [
        ...(spec.ruleTokens.length > 0 ? [spec.ruleTokens] : []),
        ...(spec.modifierTokens.length > 0 ? [spec.modifierTokens] : []),
      ];
      const playTarget = showPlayAction
        ? resolveSoloPlaytestTarget(cfg.archetype, { configId: cfg.configId, dataset })
        : null;
      const variantLabel = playTarget?.variant === 'wave1' ? 'Wave 1' : 'v7';
      return {
        cfg,
        rank: idx + 1,
        pTier,
        orc,
        abl,
        ctrlDelta,
        aud,
        bggDisplay,
        spec,
        secondaryLines,
        playTarget,
        variantLabel,
      };
    }),
  );
</script>

{#snippet tokenLine(tokens: readonly string[], primary?: boolean)}
  <span class={[styles.soloRuleLine, primary && styles.soloRuleLinePrimary]}>
    {#each tokens as tok, idx (`${idx}:${tok}`)}
      {#if idx > 0}
        <span class={styles.soloRuleSep} aria-hidden="true">·</span>
      {/if}
      <span>{tok}</span>
    {/each}
  </span>
{/snippet}

<Plate>
  <PlateHeader {number} {title} />
  <TableScroll>
    <DataTable interactive>
      <thead>
        <tr>
          {#if !isChampions}
            <th class="num">#</th>
          {/if}
          <th>{isChampions ? 'Mode' : 'Archetype'}</th>
          <th class={styles.variationCol}>{isChampions ? 'Ruleset' : 'Variation'}</th>
          <th class="num">SoloScore</th>
          {#if showFullMetrics && hasControls}
            <th
              class="num"
              title={isChampions ? 'Champion SoloScore minus strip91 control' : undefined}
            >
              vs Ctrl
            </th>
          {/if}
          {#if showAudienceCols}
            <th
              class="num"
              title={
                audienceStudyLabel ? `${audienceStudyLabel} 1P BGG forecast` : '1P BGG forecast'
              }
            >
              1P BGG
            </th>
            <th
              class="num"
              title={
                audienceStudyLabel
                  ? `${audienceStudyLabel} 1P Recommended+ share`
                  : '1P Recommended+ share'
              }
            >
              1P Ok
            </th>
          {/if}
          {#if showFullMetrics}
            <th class="num" title={isChampions ? 'Skill (25%)' : undefined}>SK</th>
            <th class="num" title={isChampions ? 'Deck Reuse (20%)' : undefined}>DR</th>
            <th class="num" title={isChampions ? 'Tension (20%)' : undefined}>TN</th>
            <th class="num" title={isChampions ? 'Anti-Exploit (15%)' : undefined}>AE</th>
            <th class="num" title={isChampions ? 'Spatial Flow (10%)' : undefined}>SF</th>
            {#if isChampions}
              <th class="num" title="Meaningfulness (10%)">MN</th>
            {/if}
          {/if}
          <th class="num">{primaryTierColLabel}</th>
          {#if showFullMetrics && hasAblations}
            <th
              class="num"
              title="Largest paired ablation win-rate shift (base Win% minus ablated Win%; hover cell for all ablations)"
            >
              Abl ΔWin
            </th>
          {/if}
          {#if showFullMetrics && hasOracleTier}
            <th class="num" title="Matched-budget omniscient Oracle ceiling win rate">
              {oracleTierColLabel}
            </th>
          {/if}
          <th class="num">Turns</th>
          {#if showFullMetrics}
            <th class="num" title="Single-hex rotary turn rate">Rotary</th>
            {#if hasStallRotary}
              <th class="num" title="Stall rotary rate: 2+ consecutive in-hex turns without hazard">
                Stall
              </th>
            {/if}
          {/if}
          {#if showPlayAction}
            <th class="num">Play</th>
          {/if}
        </tr>
      </thead>
      <tbody>
        {#each rows as r (r.cfg.configId)}
          <tr
            class={[r.cfg.configId === selectedConfigId && 'is-selected']}
            onclick={() => onSelectConfig(r.cfg.configId)}
          >
            {#if !isChampions}
              <td class="num mono">{r.rank}</td>
            {/if}
            <td class={styles.modeCol}>
              {#if isChampions}
                <strong>{humanSoloArchetype(r.cfg.archetype)}</strong>
              {:else}
                {humanSoloArchetype(r.cfg.archetype)}
              {/if}
            </td>
            <td class={styles.variationCol} title={r.cfg.label}>
              <div class={styles.soloRuleLines}>
                <div class={styles.soloRulePrimaryRow}>
                  {@render tokenLine(
                    r.spec.primaryTokens.length > 0 ? r.spec.primaryTokens : [r.spec.headline],
                    true,
                  )}
                  {#if !isChampions && r.cfg.isControl}
                    <Badge tone="caution">control</Badge>
                  {/if}
                </div>
                {#each r.secondaryLines as line, li (li)}
                  {@render tokenLine(line)}
                {/each}
              </div>
            </td>
            <td class="num"><strong>{r.cfg.score.total.toFixed(2)}</strong></td>
            {#if showFullMetrics && hasControls}
              <td class="num">
                {#if r.ctrlDelta !== null}
                  <span class={r.ctrlDelta >= 0 ? 'delta-pos' : 'delta-neg'}>
                    {formatSoloSigned1(r.ctrlDelta)}
                  </span>
                {:else}
                  —
                {/if}
              </td>
            {/if}
            {#if showAudienceCols}
              <td
                class="num"
                title={
                  r.bggDisplay
                    ? `${r.bggDisplay.source}: ${r.bggDisplay.bgg.toFixed(2)} 1P BGG`
                    : undefined
                }
              >
                <strong>{r.bggDisplay ? r.bggDisplay.bgg.toFixed(2) : '—'}</strong>
              </td>
              <td
                class="num"
                title={
                  r.bggDisplay
                    ? `${r.bggDisplay.source}: ${r.bggDisplay.okPct}% Recommended+`
                    : undefined
                }
              >
                {r.bggDisplay ? `${r.bggDisplay.okPct}%` : '—'}
              </td>
            {/if}
            {#if showFullMetrics}
              <td class="num">{r.cfg.score.sk.toFixed(1)}</td>
              <td class="num">{r.cfg.score.dr.toFixed(1)}</td>
              <td class="num">{r.cfg.score.tn.toFixed(1)}</td>
              <td class="num">{r.cfg.score.ae.toFixed(1)}</td>
              <td class="num">{r.cfg.score.sf.toFixed(1)}</td>
              {#if isChampions}
                <td class="num">{r.cfg.score.mn.toFixed(1)}</td>
              {/if}
            {/if}
            <td class="num">
              {r.pTier ? formatSoloPct(r.pTier.winRate) : '—'}
              {#if r.aud?.r10PolicyUndertrained}
                <span
                  class={styles.lowConfDot}
                  role="img"
                  aria-label="Low confidence"
                  title={r.aud.r10Note ?? 'R10 neural policy undertrained'}
                >
                  {' '}
                  ◌
                </span>
              {/if}
            </td>
            {#if showFullMetrics && hasAblations}
              <td class="num" title={r.abl?.tooltip}>
                {#if r.abl}
                  <strong class={r.abl.primaryDelta >= 0 ? 'delta-pos' : 'delta-neg'}>
                    {formatSoloSignedPct1(r.abl.primaryDelta)}
                  </strong>
                {:else}
                  —
                {/if}
              </td>
            {/if}
            {#if showFullMetrics && hasOracleTier}
              <td class="num">{r.orc ? formatSoloPct(r.orc.winRate) : '—'}</td>
            {/if}
            <td class="num">{r.pTier ? r.pTier.avgTurns.toFixed(1) : '—'}</td>
            {#if showFullMetrics}
              <td class="num">{r.pTier ? formatSoloPct1(r.pTier.pureRotaryRate) : '—'}</td>
              {#if hasStallRotary}
                <td class="num">
                  {r.pTier?.stallRotaryRate !== null && r.pTier?.stallRotaryRate !== undefined
                    ? formatSoloPct1(r.pTier.stallRotaryRate)
                    : '—'}
                </td>
              {/if}
            {/if}
            {#if showPlayAction}
              <td class="num">
                {#if r.playTarget}
                  <a
                    href={r.playTarget.href}
                    target="_blank"
                    rel="noopener noreferrer"
                    class={styles.inlinePlayLink}
                    title={
                      r.playTarget.exactMatch
                        ? `Open this exact ${r.variantLabel} solo preset in Playtest`
                        : `This evaluated cell is not a compiled Playtest preset; opens the closest ${r.variantLabel} preset for this mode`
                    }
                    aria-label={`${r.playTarget.exactMatch ? `Play ${r.variantLabel}` : `Play ${r.variantLabel} preset`}: ${humanSoloArchetype(r.cfg.archetype)} in Playtest`}
                    onclick={(ev) => ev.stopPropagation()}
                  >
                    <span>
                      {r.playTarget.exactMatch
                        ? `Play ${r.variantLabel}`
                        : `Play ${r.variantLabel} preset`}
                    </span>
                    <ExternalLink size={11} strokeWidth={1.8} aria-hidden="true" />
                  </a>
                {:else}
                  —
                {/if}
              </td>
            {/if}
          </tr>
        {/each}
      </tbody>
    </DataTable>
  </TableScroll>
</Plate>
