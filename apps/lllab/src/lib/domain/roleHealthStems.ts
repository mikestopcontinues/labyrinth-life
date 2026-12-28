import { ownLookup } from './narrow';

const STOPWORDS = new Set([
  'a',
  'an',
  'the',
  'of',
  'in',
  'on',
  'at',
  'to',
  'for',
  'with',
  'by',
  'from',
  'and',
  'or',
  'but',
  'not',
  'who',
  'that',
  'this',
  'whose',
  'you',
  'your',
  'his',
  'her',
  'its',
  'our',
  'their',
  'one',
  'two',
  'three',
  'into',
  'over',
  'under',
  'between',
  'without',
  'after',
  'before',
  'very',
  'just',
  'another',
  'other',
  'some',
  'any',
  'most',
  'least',
  'only',
  'own',
  'new',
  'old',
  'local',
  'man',
  'men',
  'woman',
  'guy',
  'fellow',
  'first',
  'last',
  'good',
  'best',
  'better',
  'high',
  'higher',
  'true',
  'truly',
  'free',
  'late',
  'back',
  'long',
  'short',
  'wrong',
  'right',
  'dead',
  'end',
  'lost',
  'found',
  'made',
  'make',
  'take',
  'taking',
  'move',
  'moving',
  'mover',
  'turn',
  'turned',
  'time',
  'life',
  'live',
  'work',
  'worker',
  'working',
  'paid',
  'pro',
  'non',
  'self',
  'half',
  'would',
  'could',
  'should',
  'will',
  'all',
  'plus',
  'someone',
  'anyone',
  'everyone',
  'nobody',
  'something',
  'anything',
  'everything',
  'nothing',
  'else',
]);

/**
 * Generic spatial or occupational nouns allowed more than once across 120 cards
 * (aligned with `deckRoleOptimizer.ts`), whereas specific named Maze-World places
 * and institutions remain hapax (`allowance = 1`).
 */
export const LORE_STEM_ALLOWANCE: Readonly<Record<string, number>> = {
  maze: 5,
  quadrangle: 2,
  corridor: 2,
  hallway: 2,
  shortcut: 2,
  detour: 2,
  theseus: 2,
  professor: 2,
  minister: 2,
};

/**
 * Extracts normalized whole-word content stems from a role's active display copy.
 * Avoids splitting contractions (`don't` -> never produces `don`) and strips
 * possessive `'s` cleanly before light plural/gerund normalization.
 */
export function extractRoleContentStems(text: string): string[] {
  const flat = text.replace(/\s+/g, ' ').trim().toLowerCase();
  if (!flat) return [];

  const normalizedLore = flat
    .replace(/[\u2018\u2019]/g, "'")
    .replace(
      /\b(?:don't|doesn't|didn't|won't|wouldn't|can't|couldn't|shouldn't|isn't|aren't|wasn't|weren't|haven't|hasn't|hadn't|it's|that's|what's|who's|there's|here's|let's)\b/g,
      ' ',
    )
    .replace(/\bl\.?\s*l\.?\s*u\.?(?=\W|$)/g, ' lore_llu ')
    .replace(/\blabyrinth\s+life\s+university\b/g, ' lore_llu ')
    .replace(/\bhallball\b/g, ' lore_hallball ')
    .replace(/\b(?:old\s+)?mazonia(?:n)?\b/g, ' lore_mazonia ')
    .replace(/\bmazeton\b/g, ' lore_mazeton ')
    .replace(/\b(?:new\s+)?mazeland\b/g, ' lore_mazeland ')
    .replace(/\bmazeman(?:\s+industries)?\b/g, ' lore_mazeman ')
    .replace(/\bbrawntown\b/g, ' lore_brawntown ')
    .replace(/\bleftward\s+province\b/g, ' lore_leftward_province ')
    .replace(/\bexit[-\s]+seekers(?:\s+society)?\b/g, ' lore_exit_seekers ')
    .replace(/\bjunior\s+maze\s+explorers\b/g, ' lore_junior_maze_explorers ')
    .replace(/\bgingerbread\s+hallways\b/g, ' lore_gingerbread_hallways ')
    .replace(/\bwhose\s+maze\s+is\s+this\s+anyway\b/g, ' lore_whose_maze_show ')
    .replace(/\bcritical\s+maze\s+theory\b/g, ' lore_critical_maze_theory ')
    .replace(/\bmaze\s+pope\b/g, ' lore_maze_pope ')
    .replace(/n\.a\.s\.t\.y\./g, 'nasty')
    .replace(/'s\b/g, '');

  const cleaned = normalizedLore.replace(/[^a-z0-9_\s-]/g, ' ').replace(/-/g, ' ');
  const tokens = cleaned
    .split(/\s+/)
    .map((t) => t.trim())
    .filter((t) => t.length >= 3 && !STOPWORDS.has(t));

  const stems = new Set<string>();
  for (const tok of tokens) {
    if (tok.startsWith('lore_')) {
      stems.add(tok);
      continue;
    }
    let s = tok;
    if (s.length > 5 && s.endsWith('ing')) s = s.slice(0, -3);
    else if (s.length > 5 && s.endsWith('ers')) s = s.slice(0, -3);
    else if (s.length > 4 && s.endsWith('es')) s = s.slice(0, -2);
    else if (s.length > 4 && s.endsWith('s') && !s.endsWith('ss') && !s.endsWith('us'))
      s = s.slice(0, -1);
    if (s.length >= 3 && !STOPWORDS.has(s)) {
      stems.add(s);
    }
  }
  return [...stems];
}

export interface RepeatedStemEntry {
  readonly stem: string;
  readonly count: number;
  readonly cardIds: readonly string[];
}

export interface LiveRepeatedStemsResult {
  readonly duplicateStems: readonly RepeatedStemEntry[];
  readonly cardIdsByStem: ReadonlyMap<string, readonly string[]>;
}

/**
 * Computes true content-stem repeats over the live 120 working card texts,
 * returning both the sorted repeated-stem list and the exact matching card IDs
 * per stem (zero substring collisions or stale pre-edit matches).
 */
export function computeLiveRepeatedStems(
  cards: readonly { readonly id: string; readonly activeText: string }[],
): LiveRepeatedStemsResult {
  const map = new Map<string, string[]>();
  for (const card of cards) {
    for (const stem of extractRoleContentStems(card.activeText)) {
      const bucket = map.get(stem);
      if (bucket) {
        bucket.push(card.id);
      } else {
        map.set(stem, [card.id]);
      }
    }
  }

  const dupes: RepeatedStemEntry[] = [];
  for (const [stem, ids] of map.entries()) {
    const allow = ownLookup(LORE_STEM_ALLOWANCE, stem) ?? 1;
    if (ids.length > allow) {
      dupes.push({ stem, count: ids.length, cardIds: ids });
    }
  }
  dupes.sort((a, b) => b.count - a.count || a.stem.localeCompare(b.stem));

  return {
    duplicateStems: dupes,
    cardIdsByStem: map,
  };
}
