import { For, Show } from 'solid-js';
import { PlateHeader } from '~/lib/components/PlateHeader';
import { isRecord, parseRecordArray } from '~/lib/domain/narrow';
import styles from './IconReadabilityStudies.module.css';

interface CvdAuditRow {
  readonly mode: string;
  readonly minDeltaE2000: number;
  readonly pairsUnder10SmallPatchRisk: number;
  readonly pairsUnder6Indistinguishable: number;
}

interface RotationalPairRow {
  readonly powerA: string;
  readonly powerB: string;
  readonly maxRotationalIou: number;
  readonly worstRelativeRotationDeg: number;
  readonly isRedGreenCvdCollisionPair?: boolean;
}

export interface IconReadabilityStudiesProps {
  readonly plateNumber?: string;
  readonly iconAudit: Record<string, unknown> | null;
  readonly legibilityAudit: Record<string, unknown> | null;
}

function asNum(v: unknown): number | null {
  return typeof v === 'number' && Number.isFinite(v) ? v : null;
}

const CVD_LABELS: Readonly<Record<string, string>> = {
  normal: 'Normal Vision',
  deuteranopia: 'Deuteranopia (Red-Green)',
  protanopia: 'Protanopia (Red-Weak)',
  tritanopia: 'Tritanopia (Blue-Yellow)',
};

export function IconReadabilityStudies(props: IconReadabilityStudiesProps) {
  const typography = () =>
    props.legibilityAudit && isRecord(props.legibilityAudit.typographyAudit)
      ? props.legibilityAudit.typographyAudit
      : null;

  const cvdAudits = () => parseRecordArray<CvdAuditRow>(props.legibilityAudit?.cvdAudits);

  const srgbClipped = () =>
    Array.isArray(props.legibilityAudit?.srgbGamutClippedPowers)
      ? props.legibilityAudit.srgbGamutClippedPowers.length
      : 0;

  const cvdPairs = () =>
    parseRecordArray<RotationalPairRow>(props.iconAudit?.cvdCollisionPairChecks);
  const closestPairs = () => parseRecordArray<RotationalPairRow>(props.iconAudit?.topClosestPairs);

  const minWcag = () => asNum(props.iconAudit?.minWcagBlackContrastAcross16Colors);
  const maxCvdIou = () => asNum(props.iconAudit?.maxCvdCollisionPairRotationalIou);
  const maxAnyIou = () => asNum(props.iconAudit?.maxPairwiseRotationalIou);
  const cvdTableIncidence = () => asNum(typography()?.table4To6PlayerRedGreenCvdIncidencePct);
  const titleArcmin = () => asNum(typography()?.powerTitleArcminutesTilted);
  const roleArcmin = () => asNum(typography()?.roleArcminutesTilted);

  return (
    <Show when={props.iconAudit || props.legibilityAudit}>
      <section class="plate">
        <PlateHeader
          number={props.plateNumber ?? '#03'}
          title="Table Ergonomics, Color-Vision & Silhouette Orthogonality"
          caption="Physical legibility on 88.9mm hex cards and shape separation for color-blind players"
        />

        <div class={styles.body}>
          <div class={styles.kpiRow}>
            <div class={styles.kpi}>
              <span class="eyebrow">Min WCAG Black Contrast</span>
              <strong class="mono">
                {minWcag() !== null ? `${minWcag()!.toFixed(2)}:1` : '—'}
              </strong>
              <span class={`${styles.kpiSub} mono`}>AAA ≥ 7:1 · {srgbClipped()} sRGB clips</span>
            </div>
            <div class={styles.kpi}>
              <span class="eyebrow">4–6P Red-Green CVD Risk</span>
              <strong class="mono">
                {cvdTableIncidence() !== null ? `${cvdTableIncidence()!.toFixed(1)}%` : '—'}
              </strong>
              <span class={`${styles.kpiSub} mono`}>of tables have ≥1 CVD player</span>
            </div>
            <div class={styles.kpi}>
              <span class="eyebrow">Max CVD-Pair Shape IoU</span>
              <strong class="mono">{maxCvdIou() !== null ? maxCvdIou()!.toFixed(2) : '—'}</strong>
              <span class={`${styles.kpiSub} mono`}>
                overall max {maxAnyIou() !== null ? maxAnyIou()!.toFixed(2) : '—'} across 0°–300°
              </span>
            </div>
            <div class={styles.kpi}>
              <span class="eyebrow">Seated Type Arcminutes</span>
              <strong class="mono">
                {titleArcmin() !== null && roleArcmin() !== null
                  ? `${titleArcmin()!.toFixed(1)}′ / ${roleArcmin()!.toFixed(1)}′`
                  : '—'}
              </strong>
              <span class={`${styles.kpiSub} mono`}>power title / role x-height at 45° tilt</span>
            </div>
          </div>

          <div class={styles.splitGrid}>
            <Show when={cvdAudits().length > 0}>
              <div class={styles.subTable}>
                <span class="eyebrow">
                  OKLCH Palette Separation (ΔE2000 across 120 color pairs)
                </span>
                <div class={styles.tblScroll}>
                  <table class="ledger">
                    <thead>
                      <tr>
                        <th>Vision Mode</th>
                        <th class="num">Min ΔE2000</th>
                        <th class="num">Risk (&lt;10)</th>
                        <th class="num">Collision (&lt;6)</th>
                      </tr>
                    </thead>
                    <tbody>
                      <For each={cvdAudits()}>
                        {(row) => (
                          <tr>
                            <td>{CVD_LABELS[row.mode] ?? row.mode}</td>
                            <td class="num mono">{row.minDeltaE2000.toFixed(2)}</td>
                            <td class="num mono">{row.pairsUnder10SmallPatchRisk}</td>
                            <td class="num mono">{row.pairsUnder6Indistinguishable}</td>
                          </tr>
                        )}
                      </For>
                    </tbody>
                  </table>
                </div>
              </div>
            </Show>

            <Show when={cvdPairs().length > 0 || closestPairs().length > 0}>
              <div class={styles.subTable}>
                <span class="eyebrow">Highest Rotational Shape Overlap (Red-Green CVD Pairs)</span>
                <div class={styles.tblScroll}>
                  <table class="ledger">
                    <thead>
                      <tr>
                        <th>Power Pair</th>
                        <th class="num">Max IoU</th>
                        <th class="num">Worst Rotation</th>
                      </tr>
                    </thead>
                    <tbody>
                      <For each={(cvdPairs().length > 0 ? cvdPairs() : closestPairs()).slice(0, 6)}>
                        {(pair) => (
                          <tr>
                            <td class={styles.pairName}>
                              {pair.powerA} × {pair.powerB}
                            </td>
                            <td class="num mono">{pair.maxRotationalIou.toFixed(3)}</td>
                            <td class="num mono">{pair.worstRelativeRotationDeg}°</td>
                          </tr>
                        )}
                      </For>
                    </tbody>
                  </table>
                </div>
              </div>
            </Show>
          </div>

          <p class={`${styles.provenance} mono`}>
            Locked Card_N visual provenance: bare outer icons won 75.0% blind share over framed
            Card_K · micro-rounded corners won 66.7% blind share holding icons constant · optically
            balanced strokes outperformed raw vector weights across all 16 powers.
          </p>
        </div>
      </section>
    </Show>
  );
}
