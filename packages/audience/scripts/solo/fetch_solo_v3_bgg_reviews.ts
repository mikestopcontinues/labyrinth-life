import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import readline from 'node:readline';
import {
  parseBggDetailedCsv,
  supplementToRawGame,
  type BggSupplementRecord,
  type RawBggCatalogGame,
} from '/Users/mike/Code/labyrinth-life/packages/audience/src/catalog.ts';

const AUD = '/Users/mike/Code/labyrinth-life-audience';
const SCRATCH = '/Users/mike/.gemini/antigravity/brain/3ad82ad2-1db0-4b42-95f1-b86cfaaa2e67/scratch';
const EXTRA_JSONL = path.join(SCRATCH, 'solo_v3_bgg_reviews.jsonl');
const CORPUS_OUT = path.join(SCRATCH, 'solo_v3_empirical_1p_corpus.json');

export const BENCHMARK_30_BGG_IDS = [
  // 24 Legitimate-Solo Benchmarks (p1RecPlus >= 60.9%, tot1P >= 45)
  258244, 138788, 191925, 43443, 173090, 156336, 43570, 245654, 265736, 290236, 284435, 251658,
  336986, 307002, 283155, 233867, 263918, 307305, 370591, 306735, 350933, 334590, 295947, 414317,
  // 6 Shared-Box Weak / Tacked-On / Mid-Low 1P Controls (p1RecPlus 14.4% .. 56.1%, tot1P >= 90)
  21241, 69789, 209778, 359970, 357563, 199561,
] as const;

interface ReviewRow {
  readonly u: string;
  readonly g: number;
  readonly r: number;
  readonly c: string;
}

const sleep = (ms: number): Promise<void> => new Promise((r) => setTimeout(r, ms));

function decodeXmlEntities(raw: string): string {
  return raw
    .replace(/&#x([0-9a-fA-F]+);/g, (_, hex: string) => String.fromCodePoint(Number.parseInt(hex, 16)))
    .replace(/&#(\d+);/g, (_, dec: string) => String.fromCodePoint(Number.parseInt(dec, 10)))
    .replaceAll('&quot;', '"')
    .replaceAll('&apos;', "'")
    .replaceAll('&lt;', '<')
    .replaceAll('&gt;', '>')
    .replaceAll('&amp;', '&');
}

function parseBatchRatingCommentsXml(xml: string): Map<number, ReviewRow[]> {
  const byGame = new Map<number, ReviewRow[]>();
  const itemRegex = /<item\b[^>]*\bid="(\d+)"[^>]*>([\s\S]*?)<\/item>/g;
  let itemMatch: RegExpExecArray | null = null;
  while ((itemMatch = itemRegex.exec(xml)) !== null) {
    const gid = Number(itemMatch[1]);
    const body = itemMatch[2] ?? '';
    const rows: ReviewRow[] = [];
    const tagRegex = /<comment\b([^>]*?)\/>/g;
    let cm: RegExpExecArray | null = null;
    while ((cm = tagRegex.exec(body)) !== null) {
      const attrs = cm[1] ?? '';
      const rMatch = /\brating="([^"]*)"/.exec(attrs);
      if (!rMatch) continue;
      const r = Number(rMatch[1]);
      if (!Number.isFinite(r) || r <= 0 || r > 10) continue;
      const vMatch = /\bvalue="([^"]*)"/.exec(attrs);
      const rawVal = vMatch?.[1] ?? '';
      if (rawVal.length < 12) continue;
      const c = decodeXmlEntities(rawVal).replace(/\s+/g, ' ').trim();
      if (c.length < 12) continue;
      const uMatch = /\busername="([^"]*)"/.exec(attrs);
      const u = decodeXmlEntities(uMatch?.[1] ?? '').trim();
      if (!u) continue;
      rows.push({ u, g: gid, r, c });
    }
    byGame.set(gid, rows);
  }
  return byGame;
}

let nextSlotMs = 0;
let cooldownUntilMs = 0;
async function acquireSlot(spacingMs = 220): Promise<void> {
  const now = Date.now();
  if (now < cooldownUntilMs) {
    await sleep(cooldownUntilMs - now);
    return acquireSlot(spacingMs);
  }
  const sched = Math.max(now, nextSlotMs);
  nextSlotMs = sched + spacingMs;
  if (sched > now) await sleep(sched - now);
}

async function fetchBatchPage(ids: readonly number[], page: number, token: string): Promise<Map<number, ReviewRow[]>> {
  const url = `https://boardgamegeek.com/xmlapi2/thing?id=${ids.join(',')}&ratingcomments=1&pagesize=100&page=${String(page)}`;
  for (let attempt = 0; attempt < 5; attempt++) {
    await acquireSlot();
    const ac = new AbortController();
    const timer = setTimeout(() => ac.abort(), 15_000);
    try {
      const res = await fetch(url, {
        signal: ac.signal,
        headers: {
          Authorization: `Bearer ${token}`,
          Accept: 'application/xml, text/xml',
          'User-Agent': 'LabyrinthLifeResearch/1.0 (empirical-1p-solo-calibration)',
        },
      });
      if (res.status === 429 || res.status === 202 || res.status >= 500) {
        const retrySec = Number(res.headers.get('retry-after')) || 0;
        cooldownUntilMs = Math.max(cooldownUntilMs, Date.now() + Math.max(retrySec * 1000, 1800 * (attempt + 1)));
      } else if (res.ok) {
        return parseBatchRatingCommentsXml(await res.text());
      }
    } catch {
      cooldownUntilMs = Math.max(cooldownUntilMs, Date.now() + 1200 * (attempt + 1));
    } finally {
      clearTimeout(timer);
    }
  }
  return new Map();
}

function cleanTrue1PMention(raw: string): boolean {
  const cleaned = raw
    .replace(/\bmulti[- ]?player\s+solitaire\b/gi, ' ')
    .replace(/\bgroup\s+solitaire\b/gi, ' ')
    .replace(
      /\b(?:haven't|have not|never|not yet|yet to)\s+(?:tried|played|tested)\s+(?:it\s+|this\s+)?(?:solo|1p|solitaire)\b/gi,
      ' ',
    );
  return /\b(solo|1p|1-player|one-player|single[- ]player|solitaire|automa)\b/i.test(cleaned);
}

async function main() {
  const t0 = Date.now();
  const rawCsv = parseBggDetailedCsv(fs.readFileSync(path.join(AUD, '.cache/bgg/games_detailed_info2025.csv'), 'utf8'));
  const rawSupp = (
    JSON.parse(fs.readFileSync(path.join(AUD, 'data/audience/bgg-2025-supplement.json'), 'utf8')) as BggSupplementRecord[]
  ).map(supplementToRawGame);

  const byId = new Map<number, RawBggCatalogGame>();
  for (const g of rawCsv) byId.set(g.id, g);
  for (const g of rawSupp) {
    const ex = byId.get(g.id);
    if (ex && !g.suggestedNumPlayersRaw && ex.suggestedNumPlayersRaw) {
      byId.set(g.id, { ...g, suggestedNumPlayersRaw: ex.suggestedNumPlayersRaw });
    } else {
      byId.set(g.id, g);
    }
  }

  const block1P =
    /'@numplayers':\s*'1'[\s\S]*?'@value':\s*'Best',\s*'@numvotes':\s*'(\d+)'[\s\S]*?'@value':\s*'Recommended',\s*'@numvotes':\s*'(\d+)'[\s\S]*?'@value':\s*'Not Recommended',\s*'@numvotes':\s*'(\d+)'/;

  const soloCap = new Map<
    number,
    { g: RawBggCatalogGame; b: number; r: number; nr: number; tot: number; p1RecPlus: number; p1Best: number }
  >();
  for (const g of byId.values()) {
    if (
      g.minPlayers !== 1 ||
      g.maxPlayers < 1 ||
      g.categories.includes('Wargame') ||
      g.playingTime < 8 ||
      g.playingTime > 120 ||
      g.averageWeight < 1.0 ||
      g.averageWeight > 3.6 ||
      g.usersRated < 500
    ) {
      continue;
    }
    const m = block1P.exec(g.suggestedNumPlayersRaw);
    const b = m ? Number(m[1]) : 0;
    const r = m ? Number(m[2]) : 0;
    const nr = m ? Number(m[3]) : 0;
    const tot = b + r + nr;
    if (tot < 10) continue;
    soloCap.set(g.id, { g, b, r, nr, tot, p1RecPlus: (b + r) / tot, p1Best: b / tot });
  }

  // Count how many existing substantive reviews each soloCap game already has on disk
  const existingCounts = new Map<number, number>();
  const existingSources = [
    path.join(AUD, '.cache/bgg/envelope_1078_reviews.jsonl'),
    path.join(AUD, '.cache/bgg/top50_reviews.jsonl'),
    ...(fs.existsSync(EXTRA_JSONL) ? [EXTRA_JSONL] : []),
  ];
  for (const fp of existingSources) {
    const rl = readline.createInterface({ input: fs.createReadStream(fp), crlfDelay: Infinity });
    for await (const line of rl) {
      if (line.length < 8) continue;
      const o = JSON.parse(line) as { g?: number; c?: string };
      if (o.g && soloCap.has(o.g) && o.c && o.c.length >= 15) {
        existingCounts.set(o.g, (existingCounts.get(o.g) ?? 0) + 1);
      }
    }
  }

  // Prioritize all 30 benchmark IDs + top 200 solo-vote spatial/tile/card games with < 120 cached comments!
  const benchSet = new Set<number>(BENCHMARK_30_BGG_IDS);
  const targetsToFetch = [...soloCap.values()]
    .filter(({ g }) => {
      const cnt = existingCounts.get(g.id) ?? 0;
      if (benchSet.has(g.id)) return cnt < 180;
      const mSet = new Set(g.mechanics);
      const relevant =
        mSet.has('Hexagon Grid') ||
        mSet.has('Tile Placement') ||
        mSet.has('Pattern Building') ||
        mSet.has('Grid Movement') ||
        mSet.has('Modular Board') ||
        mSet.has('Multi-Use Cards') ||
        mSet.has('Hand Management') ||
        mSet.has('Chaining') ||
        mSet.has('Solo / Solitaire Game');
      return relevant && cnt < 90;
    })
    .sort((a, b) => Number(benchSet.has(b.g.id)) - Number(benchSet.has(a.g.id)) || b.tot - a.tot)
    .slice(0, 180)
    .map((x) => x.g)
    // Sort strictly by usersRated so each 12-game batch has closely matched page spans!
    .sort((a, b) => a.usersRated - b.usersRated);

  if (targetsToFetch.length > 0) {
    const token = execFileSync('op', ['read', 'op://Ethership/bgg-api/credential'], { encoding: 'utf8' }).trim();
    const batches: RawBggCatalogGame[][] = [];
    for (let i = 0; i < targetsToFetch.length; i += 12) {
      batches.push(targetsToFetch.slice(i, i + 12));
    }
    console.log(
      `[SoloCQR v3 BGG Fetcher] Fetching quantile-stratified rated comments for ${String(targetsToFetch.length)} solo-capable games (${String(batches.length)} batches)...`,
    );
    const fd = fs.openSync(EXTRA_JSONL, 'a');
    let addedRows = 0;
    let cursor = 0;
    const workers = Array.from({ length: Math.min(3, batches.length) }, async () => {
      while (cursor < batches.length) {
        const batch = batches[cursor++]!;
        const minPages = Math.max(1, Math.ceil(batch[0]!.usersRated / 100));
        const medPages = Math.max(1, Math.ceil(batch[Math.floor(batch.length / 2)]!.usersRated / 100));
        const span = Math.max(1, Math.min(minPages, medPages));
        const quantiles = benchSet.has(batch[0]!.id) || batch.some((g) => benchSet.has(g.id))
          ? [0.06, 0.20, 0.35, 0.50, 0.65, 0.80, 0.94]
          : [0.10, 0.30, 0.50, 0.70, 0.90];
        const pages =
          span <= quantiles.length
            ? Array.from({ length: span }, (_, i) => i + 1)
            : [...new Set(quantiles.map((q) => Math.max(1, Math.min(minPages, Math.round(1 + q * (medPages - 1))))))];
        const ids = batch.map((g) => g.id);
        const pageResults = await Promise.all(pages.map((p) => fetchBatchPage(ids, p, token)));
        const dedup = new Map<string, ReviewRow>();
        for (const pm of pageResults) {
          for (const rows of pm.values()) {
            for (const row of rows) dedup.set(`${String(row.g)}:${row.u}`, row);
          }
        }
        if (dedup.size > 0) {
          const buf = [...dedup.values()].map((r) => JSON.stringify(r)).join('\n') + '\n';
          fs.writeSync(fd, buf);
          addedRows += dedup.size;
        }
      }
    });
    await Promise.all(workers);
    fs.closeSync(fd);
    console.log(`[SoloCQR v3 BGG Fetcher] Appended ${String(addedRows)} quantile-stratified rated comments in ${((Date.now() - t0) / 1000).toFixed(1)}s`);
  }

  // Now perform full User-FE + Empirical-Bayes 1P Differential & Multi-Mode Bloat Analysis across all reviews!
  const allSources = [
    path.join(AUD, '.cache/bgg/envelope_1078_reviews.jsonl'),
    path.join(AUD, '.cache/bgg/top50_reviews.jsonl'),
    ...(fs.existsSync(EXTRA_JSONL) ? [EXTRA_JSONL] : []),
  ];

  const only1PRe =
    /\b(only\s+(?:played|play)\s+(?:it\s+|this\s+)?solo|exclusively\s+solo|purely\s+solo|bought\s+(?:it\s+|this\s+)?for\s+solo|solo\s+only|100%\s+solo|strictly\s+solo)\b/i;
  const bloatUpkeepRe =
    /\b(upkeep|fiddly|flowchart|bookkeeping|bloated|convoluted|too many rules|exceptions|tedious|chore|admin|micromanage)\b/i;
  const tackedByosRe =
    /\b(beat your own score|byos|tacked[- ]?on|afterthought|high[- ]?score|pointless solo|no tension|boring solo)\b/i;
  const ladderVarietyRe =
    /\b(scenarios?|challenges?|difficulty|levels?|modes?|rivals?|boss(?:es)?|opponents?|achievements?|replayab\w*|one more game)\b/i;

  const seen = new Set<string>();
  const userAgg = new Map<string, { n: number; sum: number }>();
  const soloCapRevs: Array<{
    u: string;
    g: number;
    r: number;
    is1P: boolean;
    only1P: boolean;
    upkeep: boolean;
    tacked: boolean;
    variety: boolean;
  }> = [];

  for (const fp of allSources) {
    const rl = readline.createInterface({ input: fs.createReadStream(fp), crlfDelay: Infinity });
    for await (const line of rl) {
      if (line.length < 8) continue;
      const o = JSON.parse(line) as { u?: string; g?: number; r?: number; c?: string };
      if (!o.u || !o.g || typeof o.r !== 'number' || o.r < 1 || o.r > 10) continue;
      const key = `${String(o.g)}:${o.u}`;
      if (seen.has(key)) continue;
      seen.add(key);

      let ua = userAgg.get(o.u);
      if (!ua) {
        ua = { n: 0, sum: 0 };
        userAgg.set(o.u, ua);
      }
      ua.n++;
      ua.sum += o.r;

      if (soloCap.has(o.g) && o.c && o.c.length >= 12) {
        const is1P = cleanTrue1PMention(o.c);
        soloCapRevs.push({
          u: o.u,
          g: o.g,
          r: o.r,
          is1P,
          only1P: is1P && only1PRe.test(o.c),
          upkeep: is1P && bloatUpkeepRe.test(o.c),
          tacked: is1P && tackedByosRe.test(o.c),
          variety: is1P && ladderVarietyRe.test(o.c),
        });
      }
    }
  }

  let globalSum = 0;
  let globalN = 0;
  for (const ua of userAgg.values()) {
    globalSum += ua.sum;
    globalN += ua.n;
  }
  const globalMean = globalSum / Math.max(1, globalN);

  const perGame = new Map<
    number,
    {
      n1P: number;
      raw1PSum: number;
      fe1PSum: number;
      nOnly1P: number;
      feOnly1PSum: number;
      nMp: number;
      rawMpSum: number;
      feMpSum: number;
      upkeepN: number;
      tackedN: number;
      varietyN: number;
    }
  >();

  let upkeepRatingSum = 0;
  let upkeepRatingN = 0;
  let tackedRatingSum = 0;
  let tackedRatingN = 0;
  let varietyRatingSum = 0;
  let varietyRatingN = 0;
  let clean1PBaselineSum = 0;
  let clean1PBaselineN = 0;

  for (const rv of soloCapRevs) {
    const ua = userAgg.get(rv.u)!;
    const bias = (ua.n / (ua.n + 5)) * (ua.sum / ua.n - globalMean);
    const rFe = rv.r - bias;
    let pg = perGame.get(rv.g);
    if (!pg) {
      pg = {
        n1P: 0,
        raw1PSum: 0,
        fe1PSum: 0,
        nOnly1P: 0,
        feOnly1PSum: 0,
        nMp: 0,
        rawMpSum: 0,
        feMpSum: 0,
        upkeepN: 0,
        tackedN: 0,
        varietyN: 0,
      };
      perGame.set(rv.g, pg);
    }
    if (rv.is1P) {
      pg.n1P++;
      pg.raw1PSum += rv.r;
      pg.fe1PSum += rFe;
      clean1PBaselineSum += rFe;
      clean1PBaselineN++;
      if (rv.only1P) {
        pg.nOnly1P++;
        pg.feOnly1PSum += rFe;
      }
      if (rv.upkeep) {
        pg.upkeepN++;
        upkeepRatingSum += rFe;
        upkeepRatingN++;
      }
      if (rv.tacked) {
        pg.tackedN++;
        tackedRatingSum += rFe;
        tackedRatingN++;
      }
      if (rv.variety) {
        pg.varietyN++;
        varietyRatingSum += rFe;
        varietyRatingN++;
      }
    } else {
      pg.nMp++;
      pg.rawMpSum += rv.r;
      pg.feMpSum += rFe;
    }
  }

  const base1PFeMean = clean1PBaselineSum / Math.max(1, clean1PBaselineN);
  const empiricalLexicalDeltas = {
    totalUniqueUserGameRatings: seen.size,
    totalSoloCapSubstantiveReviews: soloCapRevs.length,
    totalCleanTrue1PReviews: clean1PBaselineN,
    soloGamesWith1PReviews: [...perGame.values()].filter((x) => x.n1P >= 1).length,
    soloGamesWith5Plus1PReviews: [...perGame.values()].filter((x) => x.n1P >= 5).length,
    soloGamesWith10Plus1PReviews: [...perGame.values()].filter((x) => x.n1P >= 10).length,
    base1PUserFeMean: Number(base1PFeMean.toFixed(4)),
    upkeepBloatPenaltyBgg: Number(((upkeepRatingSum / Math.max(1, upkeepRatingN)) - base1PFeMean).toFixed(4)),
    upkeepCount: upkeepRatingN,
    tackedByosPenaltyBgg: Number(((tackedRatingSum / Math.max(1, tackedRatingN)) - base1PFeMean).toFixed(4)),
    tackedCount: tackedRatingN,
    ladderVarietyLiftBgg: Number(((varietyRatingSum / Math.max(1, varietyRatingN)) - base1PFeMean).toFixed(4)),
    varietyCount: varietyRatingN,
  };

  // Per-game summary record for all 1,014 soloCap games
  const gameRecords: Record<
    string,
    {
      id: number;
      name: string;
      maxPlayers: number;
      boxBgg: number;
      p1RecPlus: number;
      p1Best: number;
      tot1PVotes: number;
      n1PReviews: number;
      nMpReviews: number;
      userFe1PDiffVsMp: number | null;
      ebShrunk1PDiff: number;
      upkeepComplaintShare: number;
      tackedComplaintShare: number;
      varietyPraiseShare: number;
      deconfounded1PBgg: number;
    }
  > = {};

  for (const [id, meta] of soloCap.entries()) {
    const pg = perGame.get(id);
    const n1P = pg?.n1P ?? 0;
    const nMp = pg?.nMp ?? 0;
    const feDiff =
      n1P >= 2 && nMp >= 3 ? pg!.fe1PSum / n1P - pg!.feMpSum / nMp : null;
    // Empirical-Bayes shrinkage (k = 10 reviews) on within-box user-FE 1P minus MP differential
    const ebDiff = feDiff != null ? (n1P / (n1P + 10)) * feDiff : 0;
    // Poll-implied structural 1P drag when a shared box has weak 1P poll (< 0.72 Rec+), zero on pure-1P boxes
    const sharedFrac = meta.g.maxPlayers > 1 ? 1 - 0.75 * meta.p1Best : 0;
    const poll1PAdjustment =
      sharedFrac * (0.65 * (meta.p1RecPlus - 0.74) + 0.18 * (meta.p1Best - 0.22));
    const deconf1P = Math.max(
      4.5,
      Math.min(9.2, meta.g.averageRating + 0.65 * ebDiff + 0.55 * poll1PAdjustment),
    );

    gameRecords[String(id)] = {
      id,
      name: meta.g.name,
      maxPlayers: meta.g.maxPlayers,
      boxBgg: Number(meta.g.averageRating.toFixed(4)),
      p1RecPlus: Number(meta.p1RecPlus.toFixed(4)),
      p1Best: Number(meta.p1Best.toFixed(4)),
      tot1PVotes: meta.tot,
      n1PReviews: n1P,
      nMpReviews: nMp,
      userFe1PDiffVsMp: feDiff != null ? Number(feDiff.toFixed(4)) : null,
      ebShrunk1PDiff: Number(ebDiff.toFixed(4)),
      upkeepComplaintShare: n1P > 0 ? Number((pg!.upkeepN / n1P).toFixed(4)) : 0,
      tackedComplaintShare: n1P > 0 ? Number((pg!.tackedN / n1P).toFixed(4)) : 0,
      varietyPraiseShare: n1P > 0 ? Number((pg!.varietyN / n1P).toFixed(4)) : 0,
      deconfounded1PBgg: Number(deconf1P.toFixed(4)),
    };
  }

  fs.writeFileSync(
    CORPUS_OUT,
    JSON.stringify({ generatedAt: new Date().toISOString(), empiricalLexicalDeltas, gameRecords }, null, 2) + '\n',
  );
  console.log('[SoloCQR v3 Empirical 1P Corpus]:', JSON.stringify(empiricalLexicalDeltas, null, 2));
  console.log('\nSample Benchmark 30 Coverage:');
  for (const id of BENCHMARK_30_BGG_IDS) {
    const rec = gameRecords[String(id)]!;
    console.log(
      `  ${String(id).padEnd(7)} ${rec.name.slice(0, 33).padEnd(34)} box=${rec.boxBgg.toFixed(3)} deconf1P=${rec.deconfounded1PBgg.toFixed(3)} Rec+=${(rec.p1RecPlus * 100).toFixed(1)}% n1P=${String(rec.n1PReviews).padStart(3)} nMP=${String(rec.nMpReviews).padStart(4)} ebDiff=${(rec.ebShrunk1PDiff >= 0 ? '+' : '') + rec.ebShrunk1PDiff.toFixed(3)}`,
    );
  }
}

main().catch((err) => {
  console.error(err);
  process.exit(1);
});
