import * as v from 'valibot';
import {
  buildDeconfoundedSeatCurve18,
  type BggSelectionCovariates,
  type DeconfoundedDesignFeatures,
} from './features';

const clamp = (val: number, lo: number, hi: number): number => Math.max(lo, Math.min(hi, val));
const clamp01 = (val: number): number => Math.max(0, Math.min(1, val));
const round4 = (val: number): number => Math.round(val * 10_000) / 10_000;

export const BggSupplementRecordSchema = v.object({
  id: v.number(),
  name: v.string(),
  yearPublished: v.number(),
  minPlayers: v.number(),
  maxPlayers: v.number(),
  playingTime: v.number(),
  averageWeight: v.number(),
  averageRating: v.number(),
  bayesAverage: v.number(),
  stddev: v.number(),
  usersRated: v.number(),
  numComments: v.number(),
  owned: v.number(),
  trading: v.number(),
  wishing: v.number(),
  abstractRanked: v.boolean(),
  partyRanked: v.boolean(),
  description: v.string(),
  alternates: v.array(v.string()),
  categories: v.array(v.string()),
  mechanics: v.array(v.string()),
  families: v.array(v.string()),
  publishers: v.array(v.string()),
  fetchedAt: v.string(),
  source: v.string(),
});

export type BggSupplementRecord = v.InferOutput<typeof BggSupplementRecordSchema>;

export interface RawBggCatalogGame {
  readonly id: number;
  readonly name: string;
  readonly yearPublished: number;
  readonly minPlayers: number;
  readonly maxPlayers: number;
  readonly minAge: number;
  readonly playingTime: number;
  readonly minPlayTime?: number;
  readonly maxPlayTime?: number;
  readonly averageWeight: number;
  readonly averageRating: number;
  readonly bayesAverage: number;
  readonly stddev: number;
  readonly usersRated: number;
  readonly numComments: number;
  readonly owned: number;
  readonly trading: number;
  readonly wishing: number;
  readonly abstractRanked: boolean;
  readonly partyRanked: boolean;
  readonly description: string;
  readonly alternates: readonly string[];
  readonly categories: readonly string[];
  readonly mechanics: readonly string[];
  readonly families: readonly string[];
  readonly publishers: readonly string[];
  readonly designers?: readonly string[];
  readonly artists?: readonly string[];
  readonly implementations?: readonly string[];
  readonly compilations?: readonly string[];
  readonly integrations?: readonly string[];
  readonly suggestedNumPlayersRaw: string;
  readonly suggestedLanguageDependenceRaw?: string;
}

export interface BggTransferPoolRecordV3 {
  readonly id: number;
  readonly name: string;
  readonly franchiseKey: string;
  readonly yearPublished: number;
  readonly minAge: number;
  readonly usersRated: number;
  readonly sampleWeight: number;
  readonly actualBggRating: number;
  readonly actualVoterStddev: number;
  readonly actualChurnRate: number;
  readonly isTargetEnvelope: boolean;
  readonly design: DeconfoundedDesignFeatures;
  readonly selection: BggSelectionCovariates;
  readonly seatCurve18: readonly number[];
  readonly graphAndTime6: readonly number[];
  readonly exAnteTags: ReadonlySet<string>;
  readonly designers: readonly string[];
  readonly publishers: readonly string[];
  readonly artists: readonly string[];
}

const CURATED_DESIGN_PUBLISHERS = new Set([
  'Oink Games',
  'CMYK',
  'Helvetiq',
  'Allplay',
  'BoardGameTables.com',
  'Bitewing Games',
  'Saashi & Saashi',
  'Gigamic',
  'Next Move Games',
  'Plan B Games',
  'Itten',
  'Flatout Games',
  'Stonemaier Games',
  'Days of Wonder',
  'Libellud',
  'Roxley',
  'Capstone Games',
  'Devir',
]);

const MAJOR_LICENSED_IP_PATTERNS = [
  /\bmarvel\b/i,
  /\bstar wars\b/i,
  /\blord of the rings\b/i,
  /\bdisney\b/i,
  /\bpok[eé]mon\b/i,
  /\bwarhammer\b/i,
  /\bbatman\b/i,
  /\bharry potter\b/i,
  /\bdune\b/i,
  /\bcthulhu\b/i,
  /\bminecraft\b/i,
  /\bsimpson/i,
];

const PEACEFUL_HEX_CONTROL_IDS = new Set([822, 295947, 283155, 370591, 357563, 204583]);

const ALLOWED_EX_ANTE_FAMILY_PREFIXES = [
  'Components:',
  'Mechanism:',
  'Theme:',
  'Category:',
  'Traditional',
  'Setting:',
  'Animals:',
  'Crowdfunding:',
  'Players:',
] as const;

export function parsePythonStringList(raw: string): string[] {
  const trimmed = raw.trim();
  if (!trimmed.startsWith('[') || !trimmed.endsWith(']')) return [];
  const inner = trimmed.slice(1, -1);
  const out: string[] = [];
  let i = 0;
  while (i < inner.length) {
    const ch = inner[i];
    if (ch !== "'" && ch !== '"') {
      i++;
      continue;
    }
    const quote = ch;
    i++;
    let buf = '';
    while (i < inner.length) {
      const c = inner[i]!;
      if (c === '\\' && i + 1 < inner.length) {
        buf += inner[i + 1]!;
        i += 2;
        continue;
      }
      if (c === quote) {
        i++;
        break;
      }
      buf += c;
      i++;
    }
    if (buf.length > 0) out.push(buf);
  }
  return out;
}

export function* iterateCsvRecords(csvText: string): Generator<string[]> {
  let row: string[] = [];
  let field = '';
  let inQuotes = false;

  for (let i = 0; i < csvText.length; i++) {
    const ch = csvText[i]!;
    if (inQuotes) {
      if (ch === '"') {
        if (csvText[i + 1] === '"') {
          field += '"';
          i++;
        } else {
          inQuotes = false;
        }
      } else {
        field += ch;
      }
      continue;
    }

    if (ch === '"') {
      inQuotes = true;
    } else if (ch === ',') {
      row.push(field);
      field = '';
    } else if (ch === '\n') {
      row.push(field);
      field = '';
      if (row.length > 1 || (row[0] ?? '').length > 0) {
        yield row;
      }
      row = [];
    } else if (ch !== '\r') {
      field += ch;
    }
  }

  if (field.length > 0 || row.length > 0) {
    row.push(field);
    yield row;
  }
}

const REQUIRED_CSV_COLUMNS = [
  'id',
  'type',
  'name',
  'usersrated',
  'numcomments',
  'average',
  'averageweight',
  'playingtime',
  'maxplayers',
  'boardgamecategory',
  'boardgamemechanic',
] as const;

export function parseBggDetailedCsv(csvText: string): RawBggCatalogGame[] {
  const iter = iterateCsvRecords(csvText);
  const headerRes = iter.next();
  if (headerRes.done) return [];

  const colIdx = new Map<string, number>();
  for (const [idx, name] of headerRes.value.entries()) {
    colIdx.set(name.trim(), idx);
  }
  if (REQUIRED_CSV_COLUMNS.some((req) => !colIdx.has(req))) {
    return [];
  }
  const get = (cols: readonly string[], key: string): string => {
    const idx = colIdx.get(key);
    return idx !== undefined ? (cols[idx] ?? '') : '';
  };

  const games: RawBggCatalogGame[] = [];
  for (const cols of iter) {
    if (get(cols, 'type') !== 'boardgame') continue;
    const usersRated = Number.parseInt(get(cols, 'usersrated') || '0', 10);
    const numComments = Number.parseInt(get(cols, 'numcomments') || '0', 10);
    if (usersRated < 500 || numComments < 130) continue;
    const averageRating = Number.parseFloat(get(cols, 'average') || '0');
    if (!Number.isFinite(averageRating) || averageRating < 1.0 || averageRating > 10.0) {
      continue;
    }

    const categories = parsePythonStringList(get(cols, 'boardgamecategory'));
    if (categories.includes('Expansion for Base-game') || categories.includes('Fan Expansion')) {
      continue;
    }

    const abstractRank = get(cols, 'Abstract Game Rank');
    const partyRank = get(cols, 'Party Game Rank');
    const minPlayTime = Number.parseInt(get(cols, 'minplaytime') || '0', 10);
    const maxPlayTime = Number.parseInt(get(cols, 'maxplaytime') || '0', 10);
    const playingTime = Number.parseInt(get(cols, 'playingtime') || '0', 10) || maxPlayTime;

    games.push({
      id: Number.parseInt(get(cols, 'id') || '0', 10),
      name: get(cols, 'name'),
      yearPublished: Number.parseInt(get(cols, 'yearpublished') || '0', 10),
      minPlayers: Number.parseInt(get(cols, 'minplayers') || '0', 10),
      maxPlayers: Number.parseInt(get(cols, 'maxplayers') || '0', 10),
      minAge: Number.parseInt(get(cols, 'minage') || '8', 10),
      playingTime,
      minPlayTime,
      maxPlayTime,
      averageWeight: Number.parseFloat(get(cols, 'averageweight') || '0'),
      averageRating,
      bayesAverage: Number.parseFloat(get(cols, 'bayesaverage') || '0'),
      stddev: Number.parseFloat(get(cols, 'stddev') || '0'),
      usersRated,
      numComments,
      owned: Math.max(1, Number.parseInt(get(cols, 'owned') || '1', 10)),
      trading: Number.parseInt(get(cols, 'trading') || '0', 10),
      wishing: Number.parseInt(get(cols, 'wishing') || '0', 10),
      abstractRanked: abstractRank !== '' && abstractRank !== 'Not Ranked',
      partyRanked: partyRank !== '' && partyRank !== 'Not Ranked',
      description: get(cols, 'description'),
      alternates: parsePythonStringList(get(cols, 'alternate')),
      categories,
      mechanics: parsePythonStringList(get(cols, 'boardgamemechanic')),
      families: parsePythonStringList(get(cols, 'boardgamefamily')),
      publishers: parsePythonStringList(get(cols, 'boardgamepublisher')),
      designers: parsePythonStringList(get(cols, 'boardgamedesigner')).filter(
        (d) => d !== '(Uncredited)',
      ),
      artists: parsePythonStringList(get(cols, 'boardgameartist')).filter(
        (a) => a !== '(Uncredited)',
      ),
      implementations: parsePythonStringList(get(cols, 'boardgameimplementation')),
      compilations: parsePythonStringList(get(cols, 'boardgamecompilation')),
      integrations: parsePythonStringList(get(cols, 'boardgameintegration')),
      suggestedNumPlayersRaw: get(cols, 'suggested_num_players'),
      suggestedLanguageDependenceRaw: get(cols, 'suggested_language_dependence'),
    });
  }
  return games;
}

export function supplementToRawGame(rec: BggSupplementRecord): RawBggCatalogGame {
  return {
    id: rec.id,
    name: rec.name,
    yearPublished: rec.yearPublished,
    minPlayers: rec.minPlayers,
    maxPlayers: rec.maxPlayers,
    minAge: 8,
    playingTime: rec.playingTime,
    minPlayTime: rec.playingTime,
    maxPlayTime: rec.playingTime,
    averageWeight: rec.averageWeight,
    averageRating: rec.averageRating,
    bayesAverage: rec.bayesAverage,
    stddev: rec.stddev,
    usersRated: rec.usersRated,
    numComments: rec.numComments,
    owned: Math.max(1, rec.owned),
    trading: rec.trading,
    wishing: rec.wishing,
    abstractRanked: rec.abstractRanked,
    partyRanked: rec.partyRanked,
    description: rec.description,
    alternates: rec.alternates,
    categories: rec.categories,
    mechanics: rec.mechanics,
    families: rec.families,
    publishers: rec.publishers,
    suggestedNumPlayersRaw: '',
  };
}

export function deriveFranchiseKey(name: string, families: readonly string[]): string {
  const gameFam = families.find((f) => f.startsWith('Game: '));
  if (gameFam) return gameFam.slice(6).trim().toLowerCase();
  const base = name
    .split(':')[0]!
    .split('(')[0]!
    .replace(/\s+(?:second|2nd|third|3rd|deluxe|anniversary|collector'?s?)\s+edition.*$/i, '')
    .replace(/\bof the\b.*$/i, '')
    .trim()
    .toLowerCase();
  return base || name.toLowerCase();
}

function computeAffinityScores(raw: RawBggCatalogGame): {
  readonly spatialMaze: number;
  readonly cardComboRace: number;
  readonly abstractStyle: number;
  readonly satireUnique: number;
} | null {
  if (
    raw.maxPlayers < 2 ||
    (raw.minAge > 0 && raw.minAge < 7) ||
    raw.averageWeight < 1.03 ||
    raw.averageWeight > 3.25 ||
    raw.playingTime > 120 ||
    raw.categories.includes('Wargame')
  ) {
    return null;
  }

  const cats = new Set(raw.categories);
  const mechs = new Set(raw.mechanics);
  const fams = new Set(raw.families);
  const desc = raw.description.toLowerCase();

  const hasHex =
    mechs.has('Hexagon Grid') || raw.families.some((f) => f.toLowerCase().includes('hexagonal'));
  const hasConnections =
    mechs.has('Connections') ||
    fams.has('Mechanism: Connection') ||
    mechs.has('Network and Route Building');
  const hasMapMutation =
    mechs.has('Map Deformation') ||
    mechs.has('Slide / Push') ||
    mechs.has('Map Addition') ||
    mechs.has('Map Reduction') ||
    mechs.has('Pieces as Map');
  const hasMovement =
    mechs.has('Programmed Movement') ||
    mechs.has('Grid Movement') ||
    mechs.has('Point to Point Movement') ||
    mechs.has('Track Movement') ||
    mechs.has('Relative Movement') ||
    mechs.has('Impulse Movement') ||
    mechs.has('Movement Points');

  const hasTraversalPath =
    cats.has('Maze') ||
    mechs.has('Map Deformation') ||
    mechs.has('Slide / Push') ||
    mechs.has('Programmed Movement') ||
    raw.alternates.includes('Indigo') ||
    (hasConnections &&
      (hasMovement ||
        mechs.has('Tile Placement') ||
        mechs.has('Map Addition') ||
        mechs.has('Player Elimination') ||
        mechs.has('Take That'))) ||
    (mechs.has('Map Reduction') && hasHex && mechs.has('Take That')) ||
    (hasHex && mechs.has('Race') && mechs.has('Hand Management'));

  let sp = 0;
  if (cats.has('Maze')) sp += 0.3;
  if (mechs.has('Map Deformation') || mechs.has('Slide / Push')) sp += 0.32;
  if (hasMapMutation) sp += 0.24;
  if (mechs.has('Tile Placement')) sp += 0.24;
  if (hasHex) sp += 0.2;
  if (hasConnections) sp += 0.28;
  if (mechs.has('Modular Board')) sp += 0.14;
  if (mechs.has('Programmed Movement')) sp += 0.24;
  else if (hasMovement) sp += 0.14;
  if (mechs.has('Take That') || mechs.has('Traitor Game') || mechs.has('Player Elimination')) {
    sp += 0.16;
  }
  if (mechs.has('Race') || cats.has('Racing')) sp += 0.18;
  if (
    desc.includes('rotate') ||
    desc.includes('shift') ||
    desc.includes('corridor') ||
    desc.includes('labyrinth')
  ) {
    sp += 0.12;
  }
  if (!hasTraversalPath) sp *= 0.25;
  if (
    (mechs.has('Area Majority / Influence') ||
      mechs.has('Enclosure') ||
      mechs.has('Worker Placement') ||
      mechs.has('Pick-up and Deliver')) &&
    !cats.has('Maze') &&
    !mechs.has('Map Deformation')
  ) {
    sp *= 0.38;
  }
  if (PEACEFUL_HEX_CONTROL_IDS.has(raw.id)) sp = Math.max(sp, 0.55);
  const spatialMaze = round4(clamp(sp / 1.32, 0, 1));

  const hasMultiUseCards =
    mechs.has('Multi-Use Cards') ||
    fams.has('Components: Multi-Use Cards') ||
    desc.includes('flipped or rotated') ||
    desc.includes('cannot rearrange');
  const hasDynamicGoalsOrClimb =
    mechs.has('Score-and-Reset Game') ||
    mechs.has('Ladder Climbing') ||
    fams.has('Game: Fluxx') ||
    desc.includes('change the rules') ||
    desc.includes('current goal') ||
    desc.includes('new goal');
  let cc = 0;
  if (hasMultiUseCards) cc += 0.52;
  if (mechs.has('Chaining')) cc += 0.28;
  if (
    mechs.has('Follow') ||
    mechs.has('Melding and Splaying') ||
    mechs.has('Variable Phase Order')
  ) {
    cc += 0.22;
  }
  if (hasDynamicGoalsOrClimb) cc += 0.28;
  if (mechs.has('Hand Management')) cc += 0.16;
  if (mechs.has('Take That')) cc += 0.16;
  if (mechs.has('Variable Player Powers') || mechs.has('Once-Per-Game Abilities')) cc += 0.16;
  if (
    mechs.has('Race') ||
    cats.has('Racing') ||
    mechs.has('Sudden Death Ending') ||
    mechs.has('Push Your Luck')
  ) {
    cc += 0.18;
  }
  if (cats.has('Card Game')) cc += 0.14;
  if (
    mechs.has('Trading') ||
    ((mechs.has('Worker Placement') ||
      mechs.has('Card Play Conflict Resolution') ||
      mechs.has('Grid Movement')) &&
      !hasMultiUseCards)
  ) {
    cc *= 0.45;
  }
  const cardComboRace = round4(clamp(cc / 1.3, 0, 1));

  const isDesignPub =
    raw.publishers.some(
      (p) => CURATED_DESIGN_PUBLISHERS.has(p) || p.includes('Oink') || p.includes('CMYK'),
    ) || raw.families.some((f) => f.includes('Oink') || f.includes('CMYK'));
  let ab = 0;
  if (cats.has('Abstract Strategy') || raw.abstractRanked) ab += 0.44;
  if (isDesignPub) ab += 0.48;
  if (hasHex) ab += 0.2;
  if (mechs.has('Tile Placement') || mechs.has('Pattern Building')) ab += 0.16;
  if (
    mechs.has('Take That') ||
    hasConnections ||
    mechs.has('Race') ||
    mechs.has('Push Your Luck') ||
    mechs.has('Map Reduction') ||
    raw.maxPlayers >= 5
  ) {
    ab += 0.2;
  }
  if (raw.yearPublished > 0 && raw.yearPublished < 1990) ab *= 0.45;
  if (mechs.has('Real-Time') && !cats.has('Maze')) ab *= 0.5;
  const abstractStyle = round4(clamp(ab / 1.1, 0, 1));

  const isUnique = fams.has('Components: Unique Game');
  const hasSatireLexicon = [
    'satir',
    'ironic',
    'parody',
    'dark humor',
    'absurd',
    'cynic',
    'guillotine',
    'munchkin',
    'speculat',
    'aristocrat',
    'misery',
    'unfortunate',
    'politician',
    'bureaucra',
  ].some((kw) => desc.includes(kw));
  let su = 0;
  if (isUnique) su += 0.5;
  if (cats.has('Humor')) su += 0.34;
  if (hasSatireLexicon) su += 0.28;
  if (mechs.has('Variable Player Powers') && (cats.has('Humor') || hasSatireLexicon)) su += 0.18;
  if (raw.partyRanked && raw.averageWeight >= 1.2) su += 0.16;
  const satireUnique = round4(clamp(su / 1.05, 0, 1));

  return { spatialMaze, cardComboRace, abstractStyle, satireUnique };
}

function parseSeatPollMapsAndApprovals(
  rawPoll: string,
  minPlayers: number,
  maxPlayers: number,
): {
  readonly approval2to4: number;
  readonly approval5to6: number;
  readonly sweetSpotMax: number;
  readonly seatCurve18: readonly number[];
} {
  const bestMap = new Map<number, number>();
  const notRecMap = new Map<number, number>();
  const recScoreByCount = new Map<number, number>();
  let sweetMax = Math.min(4, maxPlayers);

  if (rawPoll.includes('@numplayers')) {
    const blockRe =
      /'@numplayers':\s*'(\d+)'[\s\S]*?'@value':\s*'Best',\s*'@numvotes':\s*'(\d+)'[\s\S]*?'@value':\s*'Recommended',\s*'@numvotes':\s*'(\d+)'[\s\S]*?'@value':\s*'Not Recommended',\s*'@numvotes':\s*'(\d+)'/g;
    let match = blockRe.exec(rawPoll);
    while (match !== null) {
      const n = Number(match[1]);
      if (n >= 1 && n <= 6) {
        const b = Number(match[2]);
        const r = Number(match[3]);
        const nr = Number(match[4]);
        const tot = b + r + nr;
        if (tot >= 6) {
          bestMap.set(n, b / tot);
          notRecMap.set(n, nr / tot);
          if (n >= 2 && tot >= 8) {
            const sc = (b + 0.8 * r) / tot;
            recScoreByCount.set(n, sc);
            if ((b + r) / tot >= 0.68) sweetMax = Math.max(sweetMax, n);
          }
        }
      }
      match = blockRe.exec(rawPoll);
    }
  }

  const seatScore = (n: number): number => {
    const hit = recScoreByCount.get(n);
    if (hit !== undefined) return hit;
    if (n < minPlayers || n > maxPlayers) return 0;
    return n <= 4 ? 0.72 : 0.48;
  };

  const s24 = [2, 3, 4].filter((n) => n >= minPlayers && n <= maxPlayers).map(seatScore);
  const approval2to4 = s24.length > 0 ? s24.reduce((a, b) => a + b, 0) / s24.length : seatScore(2);
  const s56 = [5, 6].filter((n) => n >= minPlayers && n <= maxPlayers).map(seatScore);
  const approval5to6 = s56.length > 0 ? s56.reduce((a, b) => a + b, 0) / s56.length : 0;

  if (recScoreByCount.size > 0) {
    let bestObservedMax = minPlayers;
    for (const [n, sc] of recScoreByCount.entries()) {
      if (sc >= 0.62 && n > bestObservedMax) bestObservedMax = n;
    }
    sweetMax = bestObservedMax;
  }

  return {
    approval2to4: round4(clamp01(approval2to4)),
    approval5to6: round4(clamp01(approval5to6)),
    sweetSpotMax: Math.max(minPlayers, sweetMax),
    seatCurve18: buildDeconfoundedSeatCurve18({
      minPlayers,
      maxPlayers,
      bestShareBySeat: bestMap,
      notRecShareBySeat: notRecMap,
    }),
  };
}

function parseLanguageDependenceNorm(raw?: string): number {
  if (!raw || !raw.includes('@value')) return 0.18;
  const levels = [
    ['No necessary in-game text', 0.0],
    ['Some necessary text', 0.25],
    ['Moderate in-game text', 0.5],
    ['Extensive use of text', 0.75],
    ['Unplayable in another language', 1.0],
  ] as const;
  let wSum = 0;
  let vSum = 0;
  for (const [prefix, score] of levels) {
    const re = new RegExp(`'@value':\\s*'${prefix}[^']*',\\s*'@numvotes':\\s*'(\\d+)'`, 'g');
    let m = re.exec(raw);
    while (m !== null) {
      const votes = Number(m[1]);
      wSum += votes;
      vSum += votes * score;
      m = re.exec(raw);
    }
  }
  return round4(wSum >= 3 ? vSum / wSum : 0.18);
}

function extractExAnteTaxonomyTags(raw: RawBggCatalogGame): Set<string> {
  const tags = new Set<string>();
  for (const m of raw.mechanics) tags.add(`m:${m}`);
  for (const c of raw.categories) tags.add(`c:${c}`);
  for (const f of raw.families) {
    if (ALLOWED_EX_ANTE_FAMILY_PREFIXES.some((p) => f.startsWith(p))) {
      tags.add(`f:${f}`);
    }
  }
  return tags;
}

export function buildBggTransferPoolV3(
  rawGames: readonly RawBggCatalogGame[],
): BggTransferPoolRecordV3[] {
  const deduped = new Map<number, RawBggCatalogGame>();
  for (const g of rawGames) deduped.set(g.id, g);

  const pool: BggTransferPoolRecordV3[] = [];
  for (const raw of deduped.values()) {
    if (
      !Number.isFinite(raw.averageRating) ||
      raw.averageRating < 1.0 ||
      raw.averageRating > 10.0 ||
      raw.usersRated < 250 ||
      raw.averageWeight < 1.0 ||
      raw.averageWeight > 4.4 ||
      raw.playingTime < 5 ||
      raw.playingTime > 240 ||
      raw.maxPlayers < 2
    ) {
      continue;
    }

    const aff = computeAffinityScores(raw);
    if (!aff) continue;

    const maxAffinity = Math.max(
      aff.spatialMaze,
      aff.cardComboRace,
      aff.abstractStyle,
      aff.satireUnique,
    );
    const isHexOrTileBenchmark =
      raw.mechanics.includes('Hexagon Grid') || raw.mechanics.includes('Tile Placement');

    const isTargetEnvelope =
      raw.usersRated >= 750 &&
      raw.averageWeight >= 1.05 &&
      raw.averageWeight <= 2.95 &&
      raw.playingTime >= 10 &&
      raw.playingTime <= 80 &&
      raw.maxPlayers >= 3 &&
      (maxAffinity >= 0.3 || isHexOrTileBenchmark);

    const cats = new Set(raw.categories);
    const mechs = new Set(raw.mechanics);
    const fams = new Set(raw.families);
    const w = raw.averageWeight;
    const t = clamp(raw.playingTime || 30, 10, 120);
    const yr = raw.yearPublished > 1800 ? raw.yearPublished : 2010;
    const cappedMaxP = clamp(Math.round(raw.maxPlayers || 4), 1, 20);
    const cappedMinP = clamp(Math.round(raw.minPlayers || 2), 1, cappedMaxP);

    const isSimultaneousPlay =
      mechs.has('Simultaneous Action Selection') ||
      mechs.has('Paper-and-Pencil') ||
      mechs.has('Bingo') ||
      raw.maxPlayers >= 15;

    const { approval2to4, approval5to6, sweetSpotMax, seatCurve18 } = parseSeatPollMapsAndApprovals(
      raw.suggestedNumPlayersRaw,
      cappedMinP,
      cappedMaxP,
    );

    const briskPacing = round4(clamp01(1 - Math.max(0, t - 22) / 68));
    const scaleOverclaim = round4(
      !isSimultaneousPlay && cappedMaxP >= 5
        ? clamp01(Math.max(0, cappedMaxP - sweetSpotMax) / 4)
        : 0,
    );

    const hasHexFamily = raw.families.some((f) => f.toLowerCase().includes('hex'));
    const livingSpatialMap = round4(
      clamp01(
        0.55 * aff.spatialMaze +
          (mechs.has('Map Deformation') ||
          mechs.has('Slide / Push') ||
          mechs.has('Map Reduction') ||
          mechs.has('Pieces as Map')
            ? 0.25
            : 0) +
          (mechs.has('Hexagon Grid') || hasHexFamily ? 0.2 : 0) +
          (mechs.has('Race') || cats.has('Racing') ? 0.15 : 0),
      ),
    );

    const multiUseCardCombo = round4(
      clamp01(
        0.55 * aff.cardComboRace +
          (mechs.has('Multi-Use Cards') || fams.has('Components: Multi-Use Cards') ? 0.28 : 0) +
          (mechs.has('Chaining') ||
          mechs.has('Ladder Climbing') ||
          mechs.has('Melding and Splaying') ||
          mechs.has('Deck, Bag, and Pool Building')
            ? 0.22
            : 0) +
          (mechs.has('Hand Management') ? 0.15 : 0),
      ),
    );

    const directConflictTeeth = round4(
      clamp01(
        (mechs.has('Take That') ? 0.45 : 0) +
          (cats.has('Fighting') ||
          mechs.has('Card Play Conflict Resolution') ||
          mechs.has('Interrupts')
            ? 0.3
            : 0) +
          (mechs.has('Player Elimination') ||
          mechs.has('Sudden Death Ending') ||
          mechs.has('Traitor Game')
            ? 0.22
            : 0) +
          (mechs.has('Map Deformation') ||
          mechs.has('Map Reduction') ||
          mechs.has('Enclosure') ||
          mechs.has('Area Majority / Influence')
            ? 0.22
            : 0) +
          (cats.has('Bluffing') || cats.has('Negotiation') ? 0.18 : 0),
      ),
    );

    const isPureCoop =
      mechs.has('Cooperative Game') &&
      !mechs.has('Traitor Game') &&
      !mechs.has('Semi-Cooperative Game') &&
      !mechs.has('Team-Based Game');

    const hasSolitaireFamily = raw.families.some((f) => f.includes('Solitaire'));
    const peacefulCozySignal = round4(
      clamp01(
        (mechs.has('Solo / Solitaire Game') || isPureCoop || hasSolitaireFamily ? 0.38 : 0) +
          ((cats.has('Puzzle') || cats.has('Environmental') || cats.has('Animals')) &&
          !mechs.has('Take That') &&
          !cats.has('Fighting')
            ? 0.32
            : 0) +
          ((mechs.has('Pattern Building') || mechs.has('Tile Placement')) &&
          directConflictTeeth < 0.3
            ? 0.3
            : 0),
      ),
    );

    const hasTacticalMitigation =
      mechs.has('Open Drafting') ||
      mechs.has('Hand Management') ||
      mechs.has('Ladder Climbing') ||
      mechs.has('Multi-Use Cards') ||
      mechs.has('Deck, Bag, and Pool Building') ||
      mechs.has('Push Your Luck') ||
      mechs.has('Betting and Bluffing');

    const rawRollMove = mechs.has('Roll / Spin and Move')
      ? hasTacticalMitigation && t <= 35
        ? 0.14
        : 0.42
      : 0;
    const rawDiceTakeThat =
      mechs.has('Dice Rolling') && mechs.has('Take That') && !hasTacticalMitigation ? 0.32 : 0.08;
    const arbitraryChaosRisk = round4(
      clamp01(
        rawRollMove +
          (mechs.has('Dice Rolling') ? rawDiceTakeThat : 0) +
          (mechs.has('Player Elimination') && w < 1.55 && t > 25 ? 0.25 : 0) +
          (cats.has("Children's Game") ? 0.28 : 0) +
          (cats.has('Party Game') && !hasTacticalMitigation && w < 1.35 ? 0.22 : 0),
      ),
    );

    const isCuratedPub =
      raw.publishers.some(
        (p) => CURATED_DESIGN_PUBLISHERS.has(p) || p.includes('Oink') || p.includes('CMYK'),
      ) || raw.families.some((f) => f.includes('Oink') || f.includes('CMYK'));

    const curatedLightTacticalSpark = round4(
      clamp01(
        briskPacing *
          ((mechs.has('Ladder Climbing') ? 0.42 : 0) +
            (mechs.has('Variable Player Powers') && t <= 40 ? 0.32 : 0) +
            (mechs.has('Open Drafting') && t <= 40 ? 0.26 : 0) +
            (mechs.has('Multi-Use Cards') && t <= 40 ? 0.28 : 0) +
            (mechs.has('Betting and Bluffing') && t <= 30 ? 0.25 : 0) +
            (isCuratedPub ? 0.22 : 0)),
      ),
    );

    const agencyControl = round4(
      clamp(
        0.34 +
          0.28 * clamp01((w - 1.15) / 1.35) +
          (hasTacticalMitigation ? 0.24 : 0) +
          (cats.has('Abstract Strategy') ||
          mechs.has('Action Points') ||
          mechs.has('Tile Placement') ||
          mechs.has('Worker Placement')
            ? 0.14
            : 0) +
          0.18 * curatedLightTacticalSpark -
          0.55 * arbitraryChaosRisk,
        0.06,
        0.98,
      ),
    );

    const stallApLockoutRisk = round4(
      clamp01(
        (w >= 2.75 && (mechs.has('Modular Board') || mechs.has('Grid Movement')) ? 0.36 : 0) +
          (t >= 75 ? 0.32 : t >= 55 && w < 1.7 ? 0.22 : 0) +
          (mechs.has('Player Elimination') && t >= 40 ? 0.28 : 0) +
          (mechs.has('Lose a Turn') ? 0.28 : 0) +
          0.32 * scaleOverclaim,
      ),
    );

    const hasTactileComponents =
      fams.has('Components: Wooden pieces & boards') ||
      fams.has('Components: Hexagonal Tiles') ||
      fams.has('Components: Polyominoes') ||
      mechs.has('Pattern Building') ||
      mechs.has('Hexagon Grid') ||
      mechs.has('Tile Placement');

    const craftVisualPresence = round4(
      clamp(
        0.38 +
          (isCuratedPub ? 0.28 : 0) +
          (hasTactileComponents ? 0.18 : 0) +
          0.16 * aff.abstractStyle -
          (cats.has('Card Game') && !hasTactileComponents && !isCuratedPub && w < 1.55 ? 0.14 : 0),
        0.12,
        0.95,
      ),
    );

    const ergonomicLegibility = round4(
      clamp(
        0.52 +
          0.28 * craftVisualPresence +
          0.14 * briskPacing -
          (w >= 2.7 && mechs.has('Multi-Use Cards') ? 0.22 : 0) -
          (raw.maxPlayers >= 6 && mechs.has('Modular Board') ? 0.12 : 0),
        0.18,
        0.96,
      ),
    );

    const pureAbstractCats = new Set(['Abstract Strategy', 'Puzzle', 'Maze', 'Number']);
    const hasNonAbstractCat = raw.categories.some((c) => !pureAbstractCats.has(c));
    const sterileNamelessAbstract = cats.has('Abstract Strategy') && !hasNonAbstractCat ? 1 : 0;

    const hasThematicHook =
      mechs.has('Variable Player Powers') ||
      cats.has('Bluffing') ||
      cats.has('Adventure') ||
      cats.has('Animals') ||
      cats.has('Fantasy') ||
      cats.has('Humor') ||
      cats.has('Science Fiction');

    const characterSatireWarmth = round4(
      clamp01(
        0.45 * aff.satireUnique +
          (cats.has('Humor') ? 0.3 : 0) +
          (hasThematicHook ? 0.26 : 0) * (1 - 0.85 * sterileNamelessAbstract),
      ),
    );

    const fomoWithheldRisk = round4(
      clamp01(
        (fams.has('Components: Unique Game') && !cats.has('Card Game') ? 0.8 : 0) +
          (fams.has('Components: Unique Game') && cats.has('Collectible Components') ? 0.25 : 0),
      ),
    );

    const expectationClash =
      peacefulCozySignal > 0.35 && (directConflictTeeth > 0.35 || stallApLockoutRisk > 0.45)
        ? 0.42
        : scaleOverclaim > 0.5
          ? 0.24
          : 0;
    const honestExpectationFraming = round4(clamp01(0.92 - expectationClash));

    const hasGameFamily = raw.families.some((f) => f.startsWith('Game: '));
    const hasSequelMarker =
      /\b(volume|vol\.|season|collection|collector|big box|anniversary|adventures|duel|legacy|second edition|2nd edition|expanded)\b/i.test(
        raw.name,
      ) ||
      (hasGameFamily && raw.name.includes(':'));

    const isLicensedMajorIp =
      MAJOR_LICENSED_IP_PATTERNS.some((rx) => rx.test(raw.name)) ||
      raw.families.some((f) => MAJOR_LICENSED_IP_PATTERNS.some((rx) => rx.test(f)))
        ? 1
        : 0;

    const designers = (raw.designers ?? []).filter((d) => d !== '(Uncredited)');
    const publishers = raw.publishers.filter(
      (p) => p !== '(Self-Published)' && p !== '(Web published)',
    );
    const artists = (raw.artists ?? []).filter((a) => a !== '(Uncredited)');

    // Isolates low-vote recent Kickstarter / early-adopter honeymoon bias (pinned to 0 at forecast)
    const recencyAfter2020 = clamp01((yr - 2020) / 5);
    const lowVoteScarcity = clamp01(1 - (Math.log10(Math.max(100, raw.usersRated)) - 2.4) / 1.4);
    const isCrowdfunded = raw.families.some((f) => f.startsWith('Crowdfunding:')) ? 1.25 : 1.0;
    const earlyHoneymoonScarcity = round4(
      clamp01(recencyAfter2020 * lowVoteScarcity * isCrowdfunded),
    );
    const uncreditedEntryFlag = designers.length === 0 && artists.length === 0 ? 1 : 0;

    const selection: BggSelectionCovariates = {
      releaseEraNormalized: round4(clamp((yr - 2005) / 20, -1.2, 1.05)),
      pre2005Vintage: yr < 2005 ? 1 : 0,
      isSequelOrCollector: hasSequelMarker ? 1 : 0,
      isPureCoop: isPureCoop ? 1 : 0,
      isCollectibleOrLcg:
        cats.has('Collectible Components') ||
        raw.families.some((f) => f.includes('Living Card Game') || f.includes('Collectible'))
          ? 1
          : 0,
      isLicensedMajorIp,
      isMetaSystemUmbrella: /\bgame system\b/i.test(raw.name) ? 1 : 0,
      earlyHoneymoonScarcity,
      uncreditedEntryFlag,
    };

    const design: DeconfoundedDesignFeatures = {
      weight: round4(w),
      playTimeMinutes: t,
      briskPacing,
      minPlayers: cappedMinP,
      maxPlayers: cappedMaxP,
      community2to4Approval: approval2to4,
      community5to6Approval: approval5to6,
      scaleOverclaim,
      livingSpatialMap,
      multiUseCardCombo,
      directConflictTeeth,
      peacefulCozySignal,
      agencyControl,
      curatedLightTacticalSpark,
      arbitraryChaosRisk,
      stallApLockoutRisk,
      craftVisualPresence,
      ergonomicLegibility,
      characterSatireWarmth,
      sterileNamelessAbstract,
      fomoWithheldRisk,
      honestExpectationFraming,
    };

    const minT = clamp(raw.minPlayTime || raw.playingTime || 30, 5, 240);
    const maxT = clamp(raw.maxPlayTime || raw.playingTime || minT, minT, 300);
    const graphAndTime6 = [
      (raw.implementations?.length ?? 0) > 0 ? 1 : 0,
      round4(Math.log1p(Math.min(10, raw.integrations?.length ?? 0)) / Math.log(11)),
      (raw.compilations?.length ?? 0) > 0 ? 1 : 0,
      round4(clamp(maxT / Math.max(5, minT), 1.0, 4.0) - 1.0),
      round4(clamp((maxT - minT) / Math.max(1, cappedMaxP - cappedMinP), 0, 45) / 30),
      parseLanguageDependenceNorm(raw.suggestedLanguageDependenceRaw),
    ];

    const sampleWeight = round4(
      clamp(Math.log10(Math.max(100, raw.usersRated)) - 2.0, isTargetEnvelope ? 0.75 : 0.55, 3.0),
    );
    const churnRate = round4(clamp(raw.trading / Math.max(25, raw.owned), 0, 0.35));

    pool.push({
      id: raw.id,
      name: raw.name,
      franchiseKey: deriveFranchiseKey(raw.name, raw.families),
      yearPublished: yr,
      minAge: raw.minAge || 10,
      usersRated: raw.usersRated,
      sampleWeight,
      actualBggRating: raw.averageRating,
      actualVoterStddev: raw.stddev > 0.5 ? raw.stddev : 1.32,
      actualChurnRate: churnRate,
      isTargetEnvelope,
      design,
      selection,
      seatCurve18,
      graphAndTime6,
      exAnteTags: extractExAnteTaxonomyTags(raw),
      designers,
      publishers,
      artists,
    });
  }

  return pool.toSorted((a, b) => a.id - b.id);
}
