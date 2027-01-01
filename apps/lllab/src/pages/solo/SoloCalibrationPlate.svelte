<script lang="ts">
  import {
    formatSoloVariantLabel,
    humanSoloArchetype,
    type SoloConfigEntry,
    type SoloCqrV2CalibrationSummary,
  } from '~/lib/domain/solo';
  import { formatSoloPct, formatSoloPct1, formatSoloSigned2 } from '~/lib/domain/soloCharts';
  import {
    Badge,
    Cluster,
    DataTable,
    Plate,
    PlateBody,
    PlateHeader,
    TableScroll,
  } from '~/ui/svelte';
  import styles from '../SoloPage.module.css';

  interface Props {
    readonly calibration: SoloCqrV2CalibrationSummary;
    readonly audienceStudyLabel: string | null;
    readonly selectedConfigId: string;
    readonly configIdByLabel: ReadonlyMap<string, string>;
    readonly champions: readonly SoloConfigEntry[];
    readonly onSelectConfig: (configId: string) => void;
  }

  let {
    calibration,
    audienceStudyLabel,
    selectedConfigId,
    configIdByLabel,
    champions,
    onSelectConfig,
  }: Props = $props();

  function resolveConfigId(engineLabel: string, archetype: string): string | null {
    const exact = configIdByLabel.get(engineLabel);
    if (exact) return exact;
    const archChamp = champions.find((c) => c.archetype === archetype);
    return archChamp?.configId ?? null;
  }

  const finalistRows = $derived(
    calibration.finalists.map((row) => ({
      row,
      cfgId: resolveConfigId(row.engineLabel, row.archetype),
    })),
  );

  const btRows = $derived(
    calibration.btLeaderboard.map((row, idx) => ({
      row,
      rank: idx + 1,
      cfgId: resolveConfigId(row.engineLabel, row.archetype),
    })),
  );
</script>

<Plate aria-label="SoloCQR Baseline versus Enhanced">
  <PlateHeader title={`${audienceStudyLabel ?? 'SoloCQR'} · Baseline vs. Enhanced`}>
    {#snippet controls()}
      <Cluster gap="xs">
        <Badge
          title={`Nested 10-fold split-conformal coverage across ${calibration.sharedBoxValidation.n} shared-box games`}
        >
          80% Cov {formatSoloPct1(calibration.sharedBoxValidation.coverage80)}
        </Badge>
        <Badge
          title={`Empirical Decision-2 LOOCV MAE across ${calibration.benchmarkAnchor.n} BGG solo benchmarks (r=${calibration.benchmarkAnchor.pearsonR.toFixed(2)})`}
        >
          LOOCV MAE {calibration.benchmarkAnchor.mae.toFixed(2)} (N={calibration.benchmarkAnchor.n})
        </Badge>
        <Badge
          tone={calibration.hypeAudit.belowAllFinalists ? 'accent' : 'caution'}
          title={`Hype-immunity negative control on strip91: neutral ${calibration.hypeAudit.neutralBgg.toFixed(2)} vs hyped ${calibration.hypeAudit.hypedBgg.toFixed(2)}`}
        >
          Hype Δ {formatSoloSigned2(calibration.hypeAudit.hypeDeltaBgg)}
        </Badge>
        <Badge>{calibration.pollValidation.simplexViolations} Simplex Err</Badge>
      </Cluster>
    {/snippet}
  </PlateHeader>
  <TableScroll>
    <DataTable interactive>
      <thead>
        <tr>
          <th>Archetype</th>
          <th>Finalist</th>
          <th class="num">Base BGG</th>
          <th class="num">Base 80% CI</th>
          <th class="num" title="Simplex Multinomial 1P Recommended+ share">1P Rec+</th>
          <th class="num" title="Shared-box C1..C6 avatar approval share">Avatar Ok</th>
          <th class="num" title="Zero-component enhanced Wave 2/3 forecast">Enhanced BGG</th>
          <th class="num">Enhanced 80% CI</th>
          <th class="num" title="Enhanced shared-box C1..C6 avatar approval share">Enhanced Ok</th>
          <th class="num">Lift</th>
        </tr>
      </thead>
      <tbody>
        {#each finalistRows as item (item.row.engineLabel)}
          <tr
            class={[item.cfgId === selectedConfigId && 'is-selected']}
            onclick={() => {
              if (item.cfgId) onSelectConfig(item.cfgId);
            }}
          >
            <td><strong>{humanSoloArchetype(item.row.archetype)}</strong></td>
            <td class="mono">{formatSoloVariantLabel(item.row.engineLabel)}</td>
            <td class="num">{item.row.baselineBgg.toFixed(2)}</td>
            <td class="num mono">
              [{item.row.baselineCi80[0].toFixed(2)}, {item.row.baselineCi80[1].toFixed(2)}]
            </td>
            <td class="num">{Math.round(item.row.baselineRecPlusPct)}%</td>
            <td class="num">{Math.round(item.row.baselineAvatarRecPct)}%</td>
            <td class="num"><strong>{item.row.wave2Bgg.toFixed(2)}</strong></td>
            <td class="num mono">
              [{item.row.wave2Ci80[0].toFixed(2)}, {item.row.wave2Ci80[1].toFixed(2)}]
            </td>
            <td class="num">{Math.round(item.row.wave2AvatarRecPct)}%</td>
            <td class="num">
              <strong class={item.row.liftBgg >= 0 ? 'delta-pos' : 'delta-neg'}>
                {formatSoloSigned2(item.row.liftBgg)}
              </strong>
            </td>
          </tr>
        {/each}
      </tbody>
    </DataTable>
  </TableScroll>

  {#if calibration.btLeaderboard.length > 0 || calibration.portfolioPackages.length > 0}
    <PlateBody>
      <div class={styles.v3ExtrasGrid}>
        {#if calibration.btLeaderboard.length > 0}
          <div class={styles.subBlock}>
            <span class="eyebrow">
              Play-Trace Bradley-Terry Tournament (K{calibration.btLeaderboard.length} AB/BA)
            </span>
            <TableScroll>
              <DataTable interactive>
                <thead>
                  <tr>
                    <th class="num">#</th>
                    <th>Archetype</th>
                    <th>Variant</th>
                    <th class="num" title="Mean pairwise win rate across K8 AB/BA">BT Win%</th>
                    <th class="num" title="Bradley-Terry log-strength">Log Str</th>
                    <th class="num" title="Bradley-Terry shrinkage avatar BGG">BT BGG</th>
                  </tr>
                </thead>
                <tbody>
                  {#each btRows as item (item.row.code)}
                    <tr
                      class={[item.cfgId === selectedConfigId && 'is-selected']}
                      onclick={() => {
                        if (item.cfgId) onSelectConfig(item.cfgId);
                      }}
                    >
                      <td class="num mono">{item.rank}</td>
                      <td>{humanSoloArchetype(item.row.archetype)}</td>
                      <td class="mono">{formatSoloVariantLabel(item.row.engineLabel)}</td>
                      <td class="num">
                        <strong>{formatSoloPct1(item.row.meanPairwiseWinRate)}</strong>
                      </td>
                      <td class="num mono">
                        <span class={item.row.btLogStrength >= 0 ? 'delta-pos' : 'delta-neg'}>
                          {formatSoloSigned2(item.row.btLogStrength)}
                        </span>
                      </td>
                      <td class="num">{item.row.btShrinkageAvatarBgg.toFixed(2)}</td>
                    </tr>
                  {/each}
                </tbody>
              </DataTable>
            </TableScroll>
          </div>
        {/if}

        {#if calibration.portfolioPackages.length > 0}
          <div class={styles.subBlock}>
            <span class="eyebrow">Solo Rulebook Portfolio (1 vs. 2 vs. 4 Modes)</span>
            <TableScroll>
              <DataTable>
                <thead>
                  <tr>
                    <th>Package</th>
                    <th class="num">Pages</th>
                    <th class="num" title="First-night smooth start probability">Smooth</th>
                    <th class="num" title="Portfolio 1P Solo BGG (v3)">1P BGG</th>
                    <th class="num" title="Projected overall 1-6P box BGG">Box BGG</th>
                    <th class="num" title="Empirical rulebook bloat drag (BGG)">Drag</th>
                  </tr>
                </thead>
                <tbody>
                  {#each calibration.portfolioPackages as pkg (pkg.packageId)}
                    <tr>
                      <td title={pkg.label}>
                        <strong>{pkg.label.split(' · ')[0] ?? pkg.label}</strong>
                        {#if pkg.label.includes(' · ')}
                          <div class={styles.pkgSub}>
                            {pkg.label.split(' · ').slice(1).join(' · ')}
                          </div>
                        {/if}
                      </td>
                      <td class="num mono">{pkg.soloRulebookPages.toFixed(1)}</td>
                      <td class="num">{formatSoloPct(pkg.firstNightSmoothStartProb)}</td>
                      <td class="num"><strong>{pkg.portfolio1PSoloBggV3.toFixed(2)}</strong></td>
                      <td class="num">{pkg.projectedOverall1To6PBoxBgg.toFixed(2)}</td>
                      <td class="num mono">{pkg.empiricalRulebookBloatDragBgg.toFixed(3)}</td>
                    </tr>
                  {/each}
                </tbody>
              </DataTable>
            </TableScroll>
          </div>
        {/if}
      </div>
    </PlateBody>
  {/if}
</Plate>
