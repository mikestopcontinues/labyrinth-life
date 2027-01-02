import type { EChartsCoreOption } from 'echarts/core';
import { escapeHtml } from '~/lib/domain/html';
import { computeNumericFrontierViewport } from '~/lib/domain/landscapeMetrics';
import { ownLookup } from '~/lib/domain/narrow';
import {
  getPrimaryEvalTier,
  humanSoloArchetype,
  type SoloBayesStatus,
  type SoloConfigEntry,
} from '~/lib/domain/solo';
import { formatSoloVariationSpec, humanizeSoloSwapValue } from '~/lib/domain/soloFormat';

/** CVD-safe categorical mode palette on paper-light monograph surfaces. */
const SOLO_MODE_COLORS: Readonly<Record<string, string>> = {
  'shadow-hunt': '#1b5e7a',
  'usurpers-wake': '#9a441f',
  'the-other-you': '#2b7a5b',
  'patron-tour': '#6b4c9a',
  'no-honor-among-thieves': '#9b6b00',
  'devils-arithmetic': '#8f3f63',
  'the-ferryman': '#486575',
};

const FALLBACK_MODE_COLOR = '#5c6970';

export function soloModeColor(archetype: string): string {
  return ownLookup(SOLO_MODE_COLORS, archetype) ?? FALLBACK_MODE_COLOR;
}

const SWAP_AXIS_LABELS: Readonly<Record<string, string>> = {
  'common.board': 'Board',
  'common.turn_order': 'Turn Order',
  'common.charm_command': 'Charm / Command',
  'common.defense_slot': 'Defense Slot',
  'common.erosion': 'Erosion',
  'common.luck_mode': 'Luck Mode',
  'common.restless_labyrinth': 'Restless Labyrinth',
  'common.greed_chain_limit': 'Greed Chain Limit',
  'common.starting_flower': 'Starting Flower',
  'common.clock': 'Clock',
  'common.clock.deck-as-clock.deck_size': 'Deck Clock Size',
  'common.clock.separate-clock.clock_turns': 'Turn Clock',
  'archetype.scoring': 'Scoring',
  'archetype.target_points': 'Target Points',
  'archetype.torches': 'Torches',
  'archetype.lives': 'Lives',
  'archetype.open_goal_count': 'Open Goals',
  'archetype.open_commissions': 'Open Commissions',
  'archetype.win_race_target': 'Win Race Target',
  'archetype.rival_race_target': 'Rival Race Target',
  'archetype.restless_burn_cards': 'Restless Burn',
  'archetype.zero_death_burn_cards': 'Zero-Death Burn',
  'archetype.goal_entries_to_bank': 'Entries to Bank',
  'archetype.goal_quota_each': 'Goal Quota Each',
  'archetype.follow_steps': 'Follow Steps',
  'archetype.scoring.distance-scaled.cap': 'Distance Score Cap',
  'archetype.market_width': 'Market Width',
  'archetype.claim_cap_per_turn': 'Claim Cap / Turn',
  'archetype.hunter_count': 'Hunter Count',
  'archetype.hunter_motion': 'Hunter Motion',
  'archetype.strike_severity': 'Strike Severity',
  'archetype.strike_relocation': 'Strike Relocation',
  'archetype.stalker_bounty': 'Stalker Bounty',
  'archetype.predator_mode': 'Predator Mode',
  'archetype.rival_motion': 'Rival Motion',
  'archetype.rival_board_mode': 'Rival Board Mode',
  'archetype.rival_sanctuary': 'Rival Sanctuary',
  'archetype.obsession': 'Obsession',
  'archetype.coup': 'Coup',
  'archetype.motion': 'Patron Motion',
  'archetype.cadence': 'Cadence',
  'archetype.synergy': 'Synergy',
  'archetype.collision_rule': 'Collision Rule',
};

export function humanSoloSwapAxis(axis: string): string {
  const known = ownLookup(SWAP_AXIS_LABELS, axis);
  if (known) return known;
  const trimmed = axis.replace(/^(?:common|archetype)\./, '');
  return trimmed
    .split(/[._-]+/)
    .filter((part) => part.length > 0)
    .map((part) => `${part[0]!.toUpperCase()}${part.slice(1)}`)
    .join(' ');
}

export function formatSoloSwapValue(raw: string): string {
  return humanizeSoloSwapValue(raw);
}

interface AllModesParetoPoint {
  readonly configId: string;
  readonly archetype: string;
  readonly modeLabel: string;
  readonly shortLabel: string;
  readonly x: number;
  readonly y: number;
  readonly winRatePct: number | null;
  readonly isControl: boolean;
  readonly isPareto: boolean;
  readonly color: string;
}

export interface AllModesParetoResult {
  readonly points: readonly AllModesParetoPoint[];
  readonly frontierLine: readonly AllModesParetoPoint[];
  readonly modesPresent: readonly {
    readonly archetype: string;
    readonly label: string;
    readonly color: string;
  }[];
  readonly hasControls: boolean;
}

/**
 * Computes the cross-mode `SoloScore vs. 1P BGG` Pareto frontier across all configs with
 * live Rust audience ratings. Controls are plotted distinctly and excluded from the ridge line.
 */
export function computeAllModesSoloPareto(
  configs: readonly SoloConfigEntry[],
): AllModesParetoResult {
  const raw: {
    configId: string;
    archetype: string;
    modeLabel: string;
    shortLabel: string;
    x: number;
    y: number;
    winRatePct: number | null;
    isControl: boolean;
    color: string;
  }[] = [];

  for (const cfg of configs) {
    const soloBgg = cfg.liveAudience?.soloBgg;
    if (typeof soloBgg !== 'number' || !Number.isFinite(soloBgg)) continue;
    if (!Number.isFinite(cfg.score.total)) continue;
    const primary = getPrimaryEvalTier(cfg.tiers);
    raw.push({
      configId: cfg.configId,
      archetype: cfg.archetype,
      modeLabel: humanSoloArchetype(cfg.archetype),
      shortLabel: formatSoloVariationSpec(cfg.label).shortSummary,
      x: Number(cfg.score.total.toFixed(2)),
      y: Number(soloBgg.toFixed(4)),
      winRatePct: primary ? Number((primary.winRate * 100).toFixed(1)) : null,
      isControl: cfg.isControl,
      color: soloModeColor(cfg.archetype),
    });
  }

  const nonControls = raw.filter((p) => !p.isControl);
  const paretoIds = new Set<string>();
  for (const cand of nonControls) {
    const dominated = nonControls.some(
      (other) =>
        other.configId !== cand.configId &&
        other.x >= cand.x &&
        other.y >= cand.y &&
        (other.x > cand.x || other.y > cand.y),
    );
    if (!dominated) paretoIds.add(cand.configId);
  }

  const points: AllModesParetoPoint[] = raw.map((p) => ({
    ...p,
    isPareto: paretoIds.has(p.configId),
  }));
  const frontierLine = points.filter((p) => p.isPareto).toSorted((a, b) => a.x - b.x || b.y - a.y);

  const modeMap = new Map<string, { archetype: string; label: string; color: string }>();
  for (const pt of points) {
    if (!modeMap.has(pt.archetype)) {
      modeMap.set(pt.archetype, {
        archetype: pt.archetype,
        label: pt.modeLabel,
        color: pt.color,
      });
    }
  }
  const modesPresent = [...modeMap.values()].toSorted((a, b) => a.label.localeCompare(b.label));

  return {
    points,
    frontierLine,
    modesPresent,
    hasControls: points.some((p) => p.isControl),
  };
}

/**
 * Collects every populated non-control mode's non-dominated frontier anchors so the all-modes
 * scatter zooms cleanly onto the frontier edge of every mode present in the legend while
 * clipping each mode's far-dominated tail.
 */
function selectAllModesFrontierAnchors(
  pareto: AllModesParetoResult,
): readonly AllModesParetoPoint[] {
  const nonControls = pareto.points.filter((p) => !p.isControl);
  if (nonControls.length === 0) return pareto.points;

  const byMode = new Map<string, AllModesParetoPoint[]>();
  for (const pt of nonControls) {
    const bucket = byMode.get(pt.archetype);
    if (bucket) bucket.push(pt);
    else byMode.set(pt.archetype, [pt]);
  }

  const anchors: AllModesParetoPoint[] = [];
  for (const modePts of byMode.values()) {
    for (const cand of modePts) {
      const dominatedInMode = modePts.some(
        (other) =>
          other.configId !== cand.configId &&
          other.x >= cand.x &&
          other.y >= cand.y &&
          (other.x > cand.x || other.y > cand.y),
      );
      if (!dominatedInMode) anchors.push(cand);
    }
  }
  return anchors.length > 0 ? anchors : pareto.frontierLine;
}

export function buildAllModesSoloParetoOption(
  pareto: AllModesParetoResult,
  selectedConfigId: string,
): EChartsCoreOption {
  const pts = pareto.points;
  const anchors = selectAllModesFrontierAnchors(pareto);
  const selectedPt = pts.find((p) => p.configId === selectedConfigId);
  const viewport = computeNumericFrontierViewport({
    anchors,
    fallbackPoints: pts,
    focusPoints: selectedPt ? [selectedPt] : [],
    emptyDefault: { xLo: 70, xHi: 92, xStep: 5, yLo: 7.0, yHi: 7.8, yStep: 0.2 },
    minSpanX: 4.0,
    minSpanY: 0.12,
    padLowRatioX: 0.22,
    padHighRatioX: 0.1,
    padLowRatioY: 0.22,
    padHighRatioY: 0.12,
    minPadLowX: 1.5,
    minPadHighX: 0.6,
    minPadLowY: 0.04,
    minPadHighY: 0.02,
    xSteps: [1, 2, 5, 10],
    ySteps: [0.05, 0.1, 0.2, 0.5],
  });

  const toDatum = (p: AllModesParetoPoint) => ({
    value: [p.x, p.y],
    configId: p.configId,
    archetype: p.archetype,
    modeLabel: p.modeLabel,
    shortLabel: p.shortLabel,
    winRatePct: p.winRatePct,
    isPareto: p.isPareto,
    isControl: p.isControl,
    symbolSize: p.configId === selectedConfigId ? 15 : p.isPareto ? 12 : p.isControl ? 9 : 9.5,
    itemStyle: p.isControl
      ? {
          color: '#ffffff',
          borderColor: p.configId === selectedConfigId ? '#1a1e1d' : p.color,
          borderWidth: p.configId === selectedConfigId ? 2.6 : 1.9,
        }
      : {
          color: p.color,
          opacity: p.isPareto || p.configId === selectedConfigId ? 1 : 0.78,
          borderColor: p.configId === selectedConfigId ? '#1a1e1d' : '#ffffff',
          borderWidth: p.configId === selectedConfigId ? 2.4 : 1,
        },
  });

  const frontierCoords = pareto.frontierLine.map((p) => [p.x, p.y]);
  const modeSeries = pareto.modesPresent.flatMap((mode) => {
    const modeNonCtrl = pts.filter((p) => p.archetype === mode.archetype && !p.isControl);
    const modeCtrl = pts.filter((p) => p.archetype === mode.archetype && p.isControl);
    return [
      ...(modeNonCtrl.length > 0
        ? [
            {
              name: mode.label,
              type: 'scatter',
              clip: true,
              data: modeNonCtrl.map(toDatum),
              cursor: 'pointer',
              z: 4,
            },
          ]
        : []),
      ...(modeCtrl.length > 0
        ? [
            {
              name: `${mode.label} (Control)`,
              type: 'scatter',
              clip: true,
              symbol: 'rect',
              data: modeCtrl.map(toDatum),
              cursor: 'pointer',
              z: 3,
            },
          ]
        : []),
    ];
  });

  return {
    animation: false,
    backgroundColor: 'transparent',
    grid: { left: 52, right: 20, top: 24, bottom: 40 },
    tooltip: {
      trigger: 'item',
      backgroundColor: '#ffffff',
      borderColor: '#1a1e1d',
      borderWidth: 1,
      textStyle: {
        color: '#1a1e1d',
        fontSize: 11.5,
        fontFamily: 'ui-monospace, SFMono-Regular, Menlo, monospace',
      },
      formatter: (raw: unknown) => {
        const item = typeof raw === 'object' && raw !== null && 'data' in raw ? raw.data : null;
        if (
          typeof item !== 'object' ||
          item === null ||
          !('shortLabel' in item) ||
          !('modeLabel' in item) ||
          !('value' in item) ||
          !Array.isArray(item.value)
        ) {
          return '';
        }
        const xVal = Number(item.value[0]);
        const yVal = Number(item.value[1]);
        const tag =
          'isControl' in item && item.isControl
            ? 'Control'
            : 'isPareto' in item && item.isPareto
              ? 'Cross-Mode Pareto'
              : 'Candidate';
        const winLine =
          'winRatePct' in item && typeof item.winRatePct === 'number'
            ? `<br/>Win%: ${item.winRatePct.toFixed(1)}%`
            : '';
        return `<strong>${escapeHtml(String(item.modeLabel))}</strong> · ${escapeHtml(String(item.shortLabel))}<br/>${tag}<br/>SoloScore: ${xVal.toFixed(2)}<br/>1P BGG: ${yVal.toFixed(2)}${winLine}`;
      },
    },
    xAxis: {
      type: 'value',
      name: 'SoloScore',
      nameLocation: 'middle',
      nameGap: 25,
      nameTextStyle: { color: '#5a605e', fontSize: 11 },
      min: viewport.xLo,
      max: viewport.xHi,
      interval: viewport.xStep,
      axisLine: { lineStyle: { color: '#bec3c1' } },
      splitLine: { lineStyle: { color: '#ecefed' } },
      axisLabel: {
        color: '#5a605e',
        fontFamily: 'ui-monospace, SFMono-Regular, Menlo, monospace',
        fontSize: 10.5,
      },
    },
    yAxis: {
      type: 'value',
      name: '1P BGG',
      nameGap: 10,
      nameTextStyle: { color: '#5a605e', fontSize: 10.5, align: 'left' },
      min: viewport.yLo,
      max: viewport.yHi,
      interval: viewport.yStep,
      axisLine: { show: false },
      splitLine: { lineStyle: { color: '#ecefed' } },
      axisLabel: {
        color: '#5a605e',
        fontFamily: 'ui-monospace, SFMono-Regular, Menlo, monospace',
        fontSize: 10.5,
        formatter: (val: number) => val.toFixed(2),
      },
    },
    series: [
      ...(frontierCoords.length >= 2
        ? [
            {
              name: 'Cross-Mode Frontier',
              type: 'line',
              clip: true,
              data: frontierCoords,
              symbol: 'none',
              silent: true,
              lineStyle: { color: '#1a1e1d', width: 1.5, type: 'dashed', opacity: 0.7 },
              z: 2,
            },
          ]
        : []),
      ...modeSeries,
    ],
  };
}

export interface BayesStatusSummaryItem {
  readonly label: string;
  readonly value: string;
  readonly note?: string;
}

export function summarizeBayesStatus(status: SoloBayesStatus): readonly BayesStatusSummaryItem[] {
  const screened = status.modes.reduce((sum, mode) => sum + mode.screened, 0);
  const promoted = status.modes.reduce((sum, mode) => sum + mode.promoted, 0);
  const calibrationPairs = status.modes.reduce((sum, mode) => sum + mode.calibrationPairs, 0);
  const activeCells =
    status.activeGridSize && status.activeGridSize > 0
      ? status.activeGridSize
      : status.totalCoherentCells;
  const idleDetail =
    status.state === 'idle'
      ? typeof status.maxCellGames === 'number' && status.maxCellGames > 0
        ? `Idle — ${activeCells.toLocaleString()}/${activeCells.toLocaleString()} active cells at ${status.maxCellGames.toLocaleString()}g cap`
        : status.maxCellGames === 0
          ? status.deepenedCells && status.deepenedCells > 0
            ? `Idle — ${status.deepenedCells.toLocaleString()} cells deepened (uncapped)`
            : 'Idle — uncapped'
          : 'Idle'
      : undefined;
  const stateLabel =
    idleDetail ??
    (status.state ? `${status.state[0]!.toUpperCase()}${status.state.slice(1)}` : undefined);
  const iterNote = [stateLabel, status.engineMode].filter(Boolean).join(' · ') || undefined;

  const out: BayesStatusSummaryItem[] = [
    {
      label: 'Iteration',
      value: String(status.iteration),
      ...(iterNote ? { note: iterNote } : {}),
    },
    {
      label: 'Screened',
      value: `${screened} / ${status.totalCoherentCells}`,
      note:
        status.totalCoherentCells > 0
          ? `${Math.round((screened / status.totalCoherentCells) * 100)}% explored`
          : undefined,
    },
    {
      label: 'Promoted (High)',
      value: String(promoted),
      note: `${status.modes.length} ${status.modes.length === 1 ? 'mode' : 'modes'}`,
    },
    {
      label: 'Calibration Pairs',
      value: String(calibrationPairs),
    },
    {
      label: 'Pareto Frontier',
      value: `${status.paretoFrontier.length}`,
      note: `HV ${status.paretoHypervolume.toFixed(2)}`,
    },
  ];

  const topSingle = status.portfolio?.bestSingle;
  const topFrontier = status.paretoFrontier[0];
  if (topSingle) {
    out.push({
      label: 'Leading 1P BGG',
      value: topSingle.audience.soloBgg.toFixed(2),
      note: humanSoloArchetype(topSingle.archetype),
    });
  } else if (topFrontier) {
    out.push({
      label: 'Leading 1P BGG',
      value: topFrontier.appeal.toFixed(2),
      note: humanSoloArchetype(topFrontier.modeId),
    });
  }

  if (status.host || status.engineMode) {
    out.push({
      label: 'Host / Mode',
      value: status.host ?? status.engineMode ?? 'local',
      ...(status.host && status.engineMode ? { note: status.engineMode } : {}),
    });
  }

  return out;
}

export interface AutoSyncNote {
  readonly text: string;
  readonly title: string;
}

function formatSyncClock(iso: string | undefined): string | null {
  if (!iso) return null;
  const ms = Date.parse(iso);
  if (!Number.isFinite(ms)) return null;
  return new Date(ms).toLocaleTimeString([], {
    hour: '2-digit',
    minute: '2-digit',
    second: '2-digit',
  });
}

export function formatAutoSyncNote(
  as:
    | {
        readonly enabled: boolean;
        readonly state: string;
        readonly lastCheckedAt?: string;
        readonly lastSyncedAt?: string;
        readonly lastError?: string;
        readonly pollIntervalSecs: number;
      }
    | undefined,
): AutoSyncNote | null {
  if (!as || !as.enabled) return null;
  const checked = formatSyncClock(as.lastCheckedAt);
  const synced = formatSyncClock(as.lastSyncedAt);
  if (as.state === 'syncing') {
    return {
      text: 'Auto-sync · syncing…',
      title: `Pulling newer Solo batches from Cosmo (every ${as.pollIntervalSecs}s)`,
    };
  }
  if (as.state === 'checking') {
    return {
      text: 'Auto-sync · checking…',
      title: `Checking Cosmo for newer Solo batches (every ${as.pollIntervalSecs}s)`,
    };
  }
  if (as.state === 'offline' || as.state === 'error') {
    return {
      text: as.state === 'offline' ? 'Auto-sync · offline' : 'Auto-sync · sync error',
      title: as.lastError ?? 'Last automatic Cosmo check failed',
    };
  }
  if (synced) {
    return {
      text: `Auto-sync · ${synced}`,
      title: `Last synced at ${synced}${checked ? ` · checked ${checked}` : ''} · polls every ${as.pollIntervalSecs}s`,
    };
  }
  if (checked) {
    return {
      text: `Auto-sync · checked ${checked}`,
      title: `Up to date on Cosmo · polls every ${as.pollIntervalSecs}s`,
    };
  }
  return {
    text: `Auto-sync · every ${as.pollIntervalSecs}s`,
    title: 'Automatic background Cosmo sync armed',
  };
}
