import { createMemo, For, Show } from 'solid-js';
import { cx } from '~/lib/client/cx';
import {
  formatSoloVariantLabel,
  humanSoloArchetype,
  type SoloConfigEntry,
  type SoloCqrV2CalibrationSummary,
} from '~/lib/domain/solo';
import { formatSoloPct, formatSoloPct1, formatSoloSigned2 } from '~/lib/domain/soloCharts';
import { Badge, Cluster, DataTable, Plate, PlateBody, PlateHeader, TableScroll } from '~/ui';
import styles from '../SoloPage.module.css';

export interface SoloCalibrationPlateProps {
  readonly calibration: SoloCqrV2CalibrationSummary;
  readonly audienceStudyLabel: string | null;
  readonly selectedConfigId: string;
  readonly configIdByLabel: ReadonlyMap<string, string>;
  readonly champions: readonly SoloConfigEntry[];
  readonly onSelectConfig: (configId: string) => void;
}

export function SoloCalibrationPlate(props: SoloCalibrationPlateProps) {
  function resolveConfigId(engineLabel: string, archetype: string): string | null {
    const exact = props.configIdByLabel.get(engineLabel);
    if (exact) return exact;
    const archChamp = props.champions.find((c) => c.archetype === archetype);
    return archChamp?.configId ?? null;
  }

  return (
    <Plate aria-label="SoloCQR Baseline versus Enhanced">
      <PlateHeader
        number="#04"
        title={`${props.audienceStudyLabel ?? 'SoloCQR'} · Baseline vs. Enhanced`}
        controls={
          <Cluster gap="xs">
            <Badge
              title={`Nested 10-fold split-conformal coverage across ${props.calibration.sharedBoxValidation.n} shared-box games`}
            >
              80% Cov {formatSoloPct1(props.calibration.sharedBoxValidation.coverage80)}
            </Badge>
            <Badge
              title={`Empirical Decision-2 LOOCV MAE across ${props.calibration.benchmarkAnchor.n} BGG solo benchmarks (r=${props.calibration.benchmarkAnchor.pearsonR.toFixed(2)})`}
            >
              LOOCV MAE {props.calibration.benchmarkAnchor.mae.toFixed(2)} (N=
              {props.calibration.benchmarkAnchor.n})
            </Badge>
            <Badge
              tone={props.calibration.hypeAudit.belowAllFinalists ? 'accent' : 'caution'}
              title={`Hype-immunity negative control on strip91: neutral ${props.calibration.hypeAudit.neutralBgg.toFixed(2)} vs hyped ${props.calibration.hypeAudit.hypedBgg.toFixed(2)}`}
            >
              Hype Δ {formatSoloSigned2(props.calibration.hypeAudit.hypeDeltaBgg)}
            </Badge>
            <Badge>{props.calibration.pollValidation.simplexViolations} Simplex Err</Badge>
          </Cluster>
        }
      />
      <TableScroll>
        <DataTable interactive>
          <thead>
            <tr>
              <th>Archetype</th>
              <th>Finalist</th>
              <th class="num">Base BGG</th>
              <th class="num">Base 80% CI</th>
              <th class="num" title="Simplex Multinomial 1P Recommended+ share">
                1P Rec+
              </th>
              <th class="num" title="Shared-box C1..C6 avatar approval share">
                Avatar Ok
              </th>
              <th class="num" title="Zero-component enhanced Wave 2/3 forecast">
                Enhanced BGG
              </th>
              <th class="num">Enhanced 80% CI</th>
              <th class="num" title="Enhanced shared-box C1..C6 avatar approval share">
                Enhanced Ok
              </th>
              <th class="num">Lift</th>
            </tr>
          </thead>
          <tbody>
            <For each={props.calibration.finalists} keyed={(f) => f.engineLabel}>
              {(row) => {
                const cfgId = createMemo(() => resolveConfigId(row().engineLabel, row().archetype));
                return (
                  <tr
                    class={cx(cfgId() === props.selectedConfigId && 'is-selected')}
                    onClick={() => {
                      const id = cfgId();
                      if (id) props.onSelectConfig(id);
                    }}
                  >
                    <td>
                      <strong>{humanSoloArchetype(row().archetype)}</strong>
                    </td>
                    <td class="mono">{formatSoloVariantLabel(row().engineLabel)}</td>
                    <td class="num">{row().baselineBgg.toFixed(2)}</td>
                    <td class="num mono">
                      [{row().baselineCi80[0].toFixed(2)}, {row().baselineCi80[1].toFixed(2)}]
                    </td>
                    <td class="num">{Math.round(row().baselineRecPlusPct)}%</td>
                    <td class="num">{Math.round(row().baselineAvatarRecPct)}%</td>
                    <td class="num">
                      <strong>{row().wave2Bgg.toFixed(2)}</strong>
                    </td>
                    <td class="num mono">
                      [{row().wave2Ci80[0].toFixed(2)}, {row().wave2Ci80[1].toFixed(2)}]
                    </td>
                    <td class="num">{Math.round(row().wave2AvatarRecPct)}%</td>
                    <td class="num">
                      <strong class={row().liftBgg >= 0 ? 'delta-pos' : 'delta-neg'}>
                        {formatSoloSigned2(row().liftBgg)}
                      </strong>
                    </td>
                  </tr>
                );
              }}
            </For>
          </tbody>
        </DataTable>
      </TableScroll>

      <Show
        when={
          props.calibration.btLeaderboard.length > 0 ||
          props.calibration.portfolioPackages.length > 0
        }
      >
        <PlateBody>
          <div class={styles.v3ExtrasGrid}>
            <Show when={props.calibration.btLeaderboard.length > 0}>
              <div class={styles.subBlock}>
                <span class="eyebrow">
                  Play-Trace Bradley-Terry Tournament (K
                  {props.calibration.btLeaderboard.length} AB/BA)
                </span>
                <TableScroll>
                  <DataTable interactive>
                    <thead>
                      <tr>
                        <th class="num">#</th>
                        <th>Archetype</th>
                        <th>Variant</th>
                        <th class="num" title="Mean pairwise win rate across K8 AB/BA">
                          BT Win%
                        </th>
                        <th class="num" title="Bradley-Terry log-strength">
                          Log Str
                        </th>
                        <th class="num" title="Bradley-Terry shrinkage avatar BGG">
                          BT BGG
                        </th>
                      </tr>
                    </thead>
                    <tbody>
                      <For each={props.calibration.btLeaderboard} keyed={(r) => r.code}>
                        {(row, idx) => {
                          const cfgId = createMemo(() =>
                            resolveConfigId(row().engineLabel, row().archetype),
                          );
                          return (
                            <tr
                              class={cx(cfgId() === props.selectedConfigId && 'is-selected')}
                              onClick={() => {
                                const id = cfgId();
                                if (id) props.onSelectConfig(id);
                              }}
                            >
                              <td class="num mono">{idx() + 1}</td>
                              <td>{humanSoloArchetype(row().archetype)}</td>
                              <td class="mono">{formatSoloVariantLabel(row().engineLabel)}</td>
                              <td class="num">
                                <strong>{formatSoloPct1(row().meanPairwiseWinRate)}</strong>
                              </td>
                              <td class="num mono">
                                <span class={row().btLogStrength >= 0 ? 'delta-pos' : 'delta-neg'}>
                                  {formatSoloSigned2(row().btLogStrength)}
                                </span>
                              </td>
                              <td class="num">{row().btShrinkageAvatarBgg.toFixed(2)}</td>
                            </tr>
                          );
                        }}
                      </For>
                    </tbody>
                  </DataTable>
                </TableScroll>
              </div>
            </Show>

            <Show when={props.calibration.portfolioPackages.length > 0}>
              <div class={styles.subBlock}>
                <span class="eyebrow">Solo Rulebook Portfolio (1 vs. 2 vs. 4 Modes)</span>
                <TableScroll>
                  <DataTable>
                    <thead>
                      <tr>
                        <th>Package</th>
                        <th class="num">Pages</th>
                        <th class="num" title="First-night smooth start probability">
                          Smooth
                        </th>
                        <th class="num" title="Portfolio 1P Solo BGG (v3)">
                          1P BGG
                        </th>
                        <th class="num" title="Projected overall 1-6P box BGG">
                          Box BGG
                        </th>
                        <th class="num" title="Empirical rulebook bloat drag (BGG)">
                          Drag
                        </th>
                      </tr>
                    </thead>
                    <tbody>
                      <For each={props.calibration.portfolioPackages} keyed={(p) => p.packageId}>
                        {(pkg) => (
                          <tr>
                            <td title={pkg().label}>
                              <strong>{pkg().label.split(' · ')[0] ?? pkg().label}</strong>
                              <Show when={pkg().label.includes(' · ')}>
                                <div class={styles.pkgSub}>
                                  {pkg().label.split(' · ').slice(1).join(' · ')}
                                </div>
                              </Show>
                            </td>
                            <td class="num mono">{pkg().soloRulebookPages.toFixed(1)}</td>
                            <td class="num">{formatSoloPct(pkg().firstNightSmoothStartProb)}</td>
                            <td class="num">
                              <strong>{pkg().portfolio1PSoloBggV3.toFixed(2)}</strong>
                            </td>
                            <td class="num">{pkg().projectedOverall1To6PBoxBgg.toFixed(2)}</td>
                            <td class="num mono">
                              {pkg().empiricalRulebookBloatDragBgg.toFixed(3)}
                            </td>
                          </tr>
                        )}
                      </For>
                    </tbody>
                  </DataTable>
                </TableScroll>
              </div>
            </Show>
          </div>
        </PlateBody>
      </Show>
    </Plate>
  );
}
