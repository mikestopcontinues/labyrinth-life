import * as v from 'valibot';

const OptionConfidenceSchema = v.picklist(['high', 'moderate', 'low', 'untested']);

const OptionPerfEntrySchema = v.object({
  value: v.string(),
  meanScore: v.nullable(v.number()),
  deltaVsMean: v.nullable(v.number()),
  deltaVsLeader: v.nullable(v.number()),
  deltaSe: v.nullable(v.number()),
  pBest: v.nullable(v.number()),
  confidence: OptionConfidenceSchema,
  measuredCount: v.number(),
  highFidelityCount: v.number(),
  bestObserved: v.nullable(v.number()),
});
export type OptionPerfEntry = v.InferOutput<typeof OptionPerfEntrySchema>;

const OptionFamilyPerfSchema = v.object({
  axis: v.string(),
  metricLabel: v.string(),
  leaderValue: v.nullable(v.string()),
  spread: v.number(),
  totalMeasured: v.number(),
  options: v.record(v.string(), OptionPerfEntrySchema),
});
export type OptionFamilyPerf = v.InferOutput<typeof OptionFamilyPerfSchema>;

export const MultiOptionPerfMapSchema = v.record(v.string(), OptionFamilyPerfSchema);
export type MultiOptionPerfMap = v.InferOutput<typeof MultiOptionPerfMapSchema>;

export const SoloOptionPerfMapSchema = v.record(
  v.string(),
  v.record(v.string(), OptionFamilyPerfSchema),
);
export type SoloOptionPerfMap = v.InferOutput<typeof SoloOptionPerfMapSchema>;

/** Formats signed delta vs family average with a typographic minus sign (`+0.9`, `−1.5`, `0.0`, `—`). */
export function formatOptionDelta(entry: OptionPerfEntry): string {
  if (entry.confidence === 'untested' || entry.deltaVsMean === null) {
    return '—';
  }
  const rounded = Math.round(entry.deltaVsMean * 10) / 10;
  if (Math.abs(rounded) < 0.05) {
    return '0.0';
  }
  return rounded > 0 ? `+${rounded.toFixed(1)}` : `−${Math.abs(rounded).toFixed(1)}`;
}

/** Formats standard error beside the delta (`±0.4`, or `±0.05` when < 0.095) so precision is directly readable. */
export function formatOptionSe(entry: OptionPerfEntry): string | null {
  if (
    entry.confidence === 'untested' ||
    entry.deltaSe === null ||
    !Number.isFinite(entry.deltaSe)
  ) {
    return null;
  }
  const se = Math.abs(entry.deltaSe);
  return se < 0.095 ? `±${se.toFixed(2)}` : `±${se.toFixed(1)}`;
}

export function formatOptionPerfAria(entry: OptionPerfEntry): string {
  if (entry.confidence === 'untested' || entry.deltaVsMean === null) {
    return 'Untested';
  }
  const se = formatOptionSe(entry);
  const valuePart = se ? `${formatOptionDelta(entry)} ${se}` : formatOptionDelta(entry);
  return `${valuePart} vs family average, ${entry.confidence} confidence`;
}

export function formatOptionPerfTooltip(
  entry: OptionPerfEntry,
  family: OptionFamilyPerf,
  isSolo: boolean,
): string {
  if (entry.confidence === 'untested' || entry.deltaVsMean === null || entry.meanScore === null) {
    return 'Untested in current dataset (0 measured configs)';
  }
  const deltaStr = formatOptionDelta(entry);
  const sePart = entry.deltaSe !== null ? ` ± ${entry.deltaSe.toFixed(2)} SE` : '';
  const isLeader = family.leaderValue === entry.value;
  const vsLeader = isLeader
    ? 'Family leader'
    : entry.deltaVsLeader !== null
      ? `−${Math.abs(entry.deltaVsLeader).toFixed(1)} vs leader`
      : '';
  const pBestPart = entry.pBest !== null ? `${Math.round(entry.pBest * 100)}% P(best)` : '';
  const hiLabel = isSolo ? 'high-fid' : 'deep';
  const hiPart =
    entry.highFidelityCount > 0 ? ` (${entry.highFidelityCount.toLocaleString()} ${hiLabel})` : '';
  const peakLabel = isSolo ? 'peak' : 'best est.';
  const peakPart =
    entry.bestObserved !== null ? ` · ${peakLabel} ${entry.bestObserved.toFixed(1)}` : '';

  const line1 = `${deltaStr} pts vs ${family.metricLabel} family avg (${entry.meanScore.toFixed(1)}${sePart})`;
  const line2 = [vsLeader, pBestPart, `${entry.confidence} confidence`]
    .filter((s) => s.length > 0)
    .join(' · ');
  const line3 = `${entry.measuredCount.toLocaleString()} tested${hiPart}${peakPart}`;
  return `${line1}\n${line2}\n${line3}`;
}
