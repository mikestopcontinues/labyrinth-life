export interface SharedBoxCohort {
  readonly id: string;
  readonly name: string;
  readonly boxBuyerShare: number;
  readonly soloRaterPropensity: number;
  readonly effectiveSoloShare: number;
  readonly profile: string;
  readonly rulebookSkimBudget: string;
}

export const SHARED_BOX_COHORTS: readonly SharedBoxCohort[] = [
  {
    id: 'C6_CozySpatial',
    name: 'Cozy Spatial Tile-Layers (Cascadia / Harmonies / Dorfromantik)',
    boxBuyerShare: 0.266,
    soloRaterPropensity: 1.25,
    effectiveSoloShare: 0.318,
    profile:
      'Buys 1-6P spatial/tile games equally for relaxed 2P/family nights and 20-minute solo coffee-table sessions. Values quick setup, intuitive spatial flow, forgiving entry difficulty with optional mastery goals, and low rules friction. Dislikes punishing starvation clocks with no accessible entry level or heavy upkeep.',
    rulebookSkimBudget:
      'Willing to read ~1-1.5 solo rulebook pages before first play; bounces or sticks purely to Mode 1 if faced with 3-4 dense pages of separate bot/exception rules on a coffee-table weeknight.',
  },
  {
    id: 'C5_EuroPurist',
    name: 'Clean-Efficiency Euro Purists (Azul / Calico / Nusfjord)',
    boxBuyerShare: 0.195,
    soloRaterPropensity: 1.17,
    effectiveSoloShare: 0.219,
    profile:
      'Values tight deterministic planning, clean rules where printed card abilities mean what they say without awkward exceptions, meaningful multi-turn optimization, and losses caused by own planning choices rather than pure late-deck flip luck.',
    rulebookSkimBudget:
      'Happy to read 1.5-2 crisp, exception-free solo pages, especially when modes share one clean spatial rule system; docks rulebooks bloated with patched overrides or disjoint mini-games.',
  },
  {
    id: 'C3_ThemeComboist',
    name: 'Theme-Seeking Card-Comboists (SCOUT / Regicide / Bullet)',
    boxBuyerShare: 0.194,
    soloRaterPropensity: 1.17,
    effectiveSoloShare: 0.218,
    profile:
      'Loves multi-use card chaining, clever tactical bursts, and distinctive character personality. Wants solo opponents or scenarios to bring the cards and characters to life so repeat plays tell memorable stories rather than feeling like a dry spreadsheet.',
    rulebookSkimBudget:
      'Enjoys 2+ solo modes or distinct opponent setups if each mode delivers a genuinely different dramatic arc and showcases the character cards.',
  },
  {
    id: 'C4_AbstractStrategist',
    name: 'Design-Conscious Abstract Strategists (Hive / Santorini / Tak)',
    boxBuyerShare: 0.139,
    soloRaterPropensity: 0.82,
    effectiveSoloShare: 0.109,
    profile:
      'Appreciates geometric elegance, readable board topology, crisp positional maneuvering, and zero extraneous bookkeeping or component clutter.',
    rulebookSkimBudget:
      'Strongly prefers parsimony: 1 or 2 geometrically distinct modes derived from one minimal rule axiom beats 4 fiddly variants full of conditional triggers.',
  },
  {
    id: 'C2_SpatialMischief',
    name: 'Spatial Mischief Racers (Survive / Carcassonne Cutthroat)',
    boxBuyerShare: 0.156,
    soloRaterPropensity: 0.53,
    effectiveSoloShare: 0.079,
    profile:
      'Primarily a multiplayer group buyer who pulls out solo only if it is fast, punchy, and feels like outwitting or escaping a lively opponent rather than doing quiet solitaire homework.',
    rulebookSkimBudget:
      'Impatient 60-second rulebook skimmer: wants a punchy half-page rival/chase mode right up front; ignores extra quiet puzzle modes unless clearly signposted and effortless to skip.',
  },
  {
    id: 'C1_PowerTactician',
    name: 'Deep Power-Combo Tacticians (Innovation / Spirit Island / Mottainai)',
    boxBuyerShare: 0.05,
    soloRaterPropensity: 1.19,
    effectiveSoloShare: 0.057,
    profile:
      'Craves high tactical ceiling, deep card-power synergies, scalable high-difficulty challenges, and varied opponent puzzles that stay fresh across 15+ plays.',
    rulebookSkimBudget:
      'Happily digests 3-4 solo pages and multiple modes/ladders so long as every mode has high skill expression and deep replayability rather than shallow filler.',
  },
];

export interface Benchmark30Spec {
  readonly code: string;
  readonly bggId: number;
  readonly isCornerstoneAnchor: boolean;
  readonly isLegitSoloRatingAnchor: boolean; // true for the 26 in-domain <=60m spatial/card/clockwork rating anchors (5.935..8.036 BGG)
  readonly isOutOfDomainHeavyOrIpDiagnostic?: boolean; // true for the 4 >=60m/heavy-sheet/app/miniatures-IP diagnostic controls (BM_33..BM_36)
  readonly cellGroup: 'anchor' | 'bm_cell_1' | 'bm_cell_2' | 'bm_cell_3' | 'bm_cell_4' | 'bm_cell_5';
  readonly summary: string; // Strictly brand-blinded, neutral mechanical summary of the 1P experience!
}

export const BENCHMARK_30_SPECS: readonly Benchmark30Spec[] = [
  // === 4 FIXED CORNERSTONE ANCHORS (included in EVERY cell for King-et-al. Common-Item Vignette Equating) ===
  {
    code: 'BM_01',
    bggId: 258244, // Discover: Lands Unknown (5.785, 71.1% 1P Rec+)
    isCornerstoneAnchor: true,
    isLegitSoloRatingAnchor: true,
    cellGroup: 'anchor',
    summary:
      '1-4P survival exploration box (45-60m solo) where each retail copy mixes random terrain tiles, items, and enemies. Solo survivor flips hexes, manages hunger/thirst/stamina counters, draws random night-event hazards, and searches blindly for scenario triggers to escape before meters hit zero.',
  },
  {
    code: 'BM_03',
    bggId: 191925, // Bandido (6.417, 72.7% 1P Rec+)
    isCornerstoneAnchor: true,
    isLegitSoloRatingAnchor: true,
    cellGroup: 'anchor',
    summary:
      '1-4P pocket tunnel-card puzzle (12-15m solo). Start with a 6-exit central tile; hold 3 tunnel cards and place 1 per turn to seal all open tunnel branches before the draw deck runs out. Pure topological closure with draw-order luck, no card powers, and no difficulty or boss variants.',
  },
  {
    code: 'BM_12',
    bggId: 251658, // Sprawlopolis (7.297, 98.8% 1P Rec+)
    isCornerstoneAnchor: true,
    isLegitSoloRatingAnchor: true,
    cellGroup: 'anchor',
    summary:
      '1-4P 18-card spatial city-builder (15m solo). At setup, flip 3 random cards face-up to set both the game-specific scoring rules and the target score threshold (sum of the 3 card numbers). Overlap multi-block cards to connect zones, minimize road tax, and beat the combinatorial target.',
  },
  {
    code: 'BM_23',
    bggId: 295947, // Cascadia (7.928, 79.9% 1P Rec+)
    isCornerstoneAnchor: true,
    isLegitSoloRatingAnchor: true,
    cellGroup: 'anchor',
    summary:
      '1-4P hex habitat & wildlife pattern puzzle (20m solo). Draft tile+token pairs over 20 turns as the shifting display cycles out unpicked items; score variable wildlife cards A-D plus largest contiguous corridors, paired with a 15-scenario standalone progression table imposing specific score thresholds and pattern requirements.',
  },

  // === BENCHMARK CELL 1 (7 diverse real BGG games across full quality/poll range) ===
  {
    code: 'BM_02',
    bggId: 138788, // Dungeon Roll (6.084, 91.7% 1P Rec+)
    isCornerstoneAnchor: false,
    isLegitSoloRatingAnchor: true,
    cellGroup: 'bm_cell_1',
    summary:
      '1-4P press-your-luck dice delve filler (15-20m solo). Pick 1 hero card with a basic specialty, roll a pool of party dice against random dungeon monster/chest/potion dice across up to three delves, and bank treasure tokens to compare your total against a static solo score chart.',
  },
  {
    code: 'BM_06',
    bggId: 156336, // Onirim 2e (7.043, 98.2% 1P Rec+)
    isCornerstoneAnchor: false,
    isLegitSoloRatingAnchor: true,
    cellGroup: 'bm_cell_1',
    summary:
      '1-2P labyrinth hand-management card game (15m solo). Manage a 5-card hand of four colored suits and three symbols, chaining alternating symbols or key discards to unlock 8 door cards before the deck runs out while dodging Nightmare hazard draws that force painful discards and frequent deck reshuffling.',
  },
  {
    code: 'BM_09',
    bggId: 265736, // Tiny Towns (7.215, 69.9% 1P Rec+)
    isCornerstoneAnchor: false,
    isLegitSoloRatingAnchor: true,
    cellGroup: 'bm_cell_1',
    summary:
      '1-6P 4x4 grid spatial polyomino builder (20m solo). Draw from a small resource deck where you pick 1 of 3 face-up resource cards (cycling it to the bottom) to place cubes on your 4x4 town grid and compress exact geometric patterns into variable building cards before your grid clogs up, comparing points to a solo grading table.',
  },
  {
    code: 'BM_14',
    bggId: 307002, // Regicide (7.419, 82.7% 1P Rec+)
    isCornerstoneAnchor: false,
    isLegitSoloRatingAnchor: true,
    cellGroup: 'bm_cell_1',
    summary:
      '1-4P boss-gauntlet card game played with a standard 52-card deck (20m solo). Fight through a 12-boss ladder of Jacks, Queens, and Kings; each suit triggers a distinct tactical power (heal deck, draw, double attack, shield) suppressed by the active boss suit, with two optional jester hand-refreshes creating Bronze/Silver/Gold victory tiers.',
  },
  {
    code: 'BM_18',
    bggId: 307305, // Bullet♥ (7.627, 92.3% 1P Rec+)
    isCornerstoneAnchor: false,
    isLegitSoloRatingAnchor: true,
    cellGroup: 'bm_cell_1',
    summary:
      '1-4P spatial pattern-clearing heroine puzzle (15-20m solo). In Score Attack or Boss Mode, draw colored tokens from a bag onto 5 columns, spend action points to shift tokens into matching card patterns to clear them, and battle asymmetric bosses whose unique shield tracks and attack patterns demand different spatial counters.',
  },
  {
    code: 'BM_25',
    bggId: 21241, // Neuroshima Hex (7.387 MP box, 14.4% 1P Rec+ control!)
    isCornerstoneAnchor: false,
    isLegitSoloRatingAnchor: false,
    cellGroup: 'bm_cell_1',
    summary:
      '1-4P tactical hex-battle tile game whose 1P option replaces the dynamic 2P bluffing/timing duel either with playing two factions two-handed against yourself or running a rigid priority tie-break script on a cramped 19-hex board where the bot telegraphs sub-optimal placements.',
  },
  {
    code: 'BM_29',
    bggId: 357563, // Akropolis (7.475 MP box, 40.0% 1P Rec+ control!)
    isCornerstoneAnchor: false,
    isLegitSoloRatingAnchor: false,
    cellGroup: 'bm_cell_1',
    summary:
      '1-4P 3D hex city-stacking tile game adapted for 1P via a simple stone-hungry dummy architect that automatically collects every unpicked plaza/district tile from the market according to a fixed color priority and scores flat multipliers at game end.',
  },

  // === BENCHMARK CELL 2 (7 diverse real BGG games) ===
  {
    code: 'BM_04',
    bggId: 43443, // Castle Panic (6.654, 74.3% 1P Rec+)
    isCornerstoneAnchor: false,
    isLegitSoloRatingAnchor: true,
    cellGroup: 'bm_cell_2',
    summary:
      '1-6P radial tower-defense card game (35m solo). Draw a hand of ring/color attack cards each turn, hit advancing monster tokens marching inward down 6 pie wedges toward 6 central castle walls, and survive until the monster token pile empties.',
  },
  {
    code: 'BM_07',
    bggId: 43570, // Friday (7.113, 99.5% 1P Rec+)
    isCornerstoneAnchor: false,
    isLegitSoloRatingAnchor: true,
    cellGroup: 'bm_cell_2',
    summary:
      '1P-only deck-thinning survival card game (25m). Guide a castaway through three escalating hazard rounds by intentionally losing early encounters to pay life tokens and trash weak starting cards, culminating in two randomly drawn pirate boss fights across four difficulty levels.',
  },
  {
    code: 'BM_10',
    bggId: 290236, // Canvas (7.228, 71.2% 1P Rec+)
    isCornerstoneAnchor: false,
    isLegitSoloRatingAnchor: true,
    cellGroup: 'bm_cell_2',
    summary:
      '1-5P transparent card-layering art puzzle (20m solo). Draft transparent icon sleeves from a sliding row using inspiration tokens (or vs. an automated brush bot removing market cards), sleeve 3 cards together into 3 paintings so visible bottom icons satisfy 4 variable scoring ribbon cards, and compare against a target score.',
  },
  {
    code: 'BM_15',
    bggId: 283155, // Calico (7.511, 84.3% 1P Rec+)
    isCornerstoneAnchor: false,
    isLegitSoloRatingAnchor: true,
    cellGroup: 'bm_cell_2',
    summary:
      '1-4P tight hex-patch quilt puzzle (25m solo). Draft 1 of 3 market hex tiles onto a fixed 22-space board as the furthest tile slides out, simultaneously satisfying 3 central color/pattern design goals, variable cat pattern clusters, and color rainbows, backed by a 10-scenario standalone checklist with hard constraints.',
  },
  {
    code: 'BM_19',
    bggId: 370591, // Dorfromantik (7.635, 97.6% 1P Rec+)
    isCornerstoneAnchor: false,
    isLegitSoloRatingAnchor: true,
    cellGroup: 'bm_cell_2',
    summary:
      '1-6P tranquil open-table hex landscape builder (30m solo). Flip and place hex terrain tiles one by one with zero threat or defeat damage, keeping 3 active task tiles on the board (exact group sizes of forest, grain, village, track, or stream) to extend your tile stack and climb an achievement score sheet.',
  },
  {
    code: 'BM_22',
    bggId: 334590, // For Northwood! (7.868, 100% 1P Rec+)
    isCornerstoneAnchor: false,
    isLegitSoloRatingAnchor: true,
    cellGroup: 'bm_cell_2',
    summary:
      '1P precision trick-taking puzzle (20m). Visit 8 kingdoms where each face-card Ruler sets an exact number of tricks (0 to 7) you must win; activate 4 animal allies once per visit to manipulate hand, lead, or trump, backed by a 16-challenge scenario booklet and Bronze/Silver/Gold win thresholds.',
  },
  {
    code: 'BM_26',
    bggId: 69789, // Ascension (7.038 MP box, 20.5% 1P Rec+ control!)
    isCornerstoneAnchor: false,
    isLegitSoloRatingAnchor: false,
    cellGroup: 'bm_cell_2',
    summary:
      '1-4P center-row fantasy deckbuilder whose 1P variant shifts the 6-card center row 1 slot right each end of turn so a passive dummy pile automatically claims the rightmost card\'s honor points with zero interaction, powers, or difficulty tuning until the honor pool runs dry.',
  },

  // === BENCHMARK CELL 3 (6 diverse real BGG games) ===
  {
    code: 'BM_05',
    bggId: 173090, // The Game (6.711, 64.2% 1P Rec+)
    isCornerstoneAnchor: false,
    isLegitSoloRatingAnchor: true,
    cellGroup: 'bm_cell_3',
    summary:
      '1-5P ascending/descending number-pile card filler (15m solo). Hold 8 numbered cards (2-99) and play at least 2 cards per turn onto two ascending (1->99) and two descending (100->2) piles (using exact +/-10 backwards jumps to reset piles), aiming to empty all 98 cards.',
  },
  {
    code: 'BM_08',
    bggId: 245654, // Railroad Ink: Deep Blue (7.170, 74.8% 1P Rec+)
    isCornerstoneAnchor: false,
    isLegitSoloRatingAnchor: true,
    cellGroup: 'bm_cell_3',
    summary:
      '1-6P 7-round route-drawing dice puzzle (15m solo). Roll 4 rail/highway dice each round (plus optional river/lake expansion dice), sketch all 4 faces onto your 7x7 grid plus up to 3 once-per-game special junctions to connect edge exits and minimize dead-end penalties, and compare your final score to a solo rank table.',
  },
  {
    code: 'BM_11',
    bggId: 284435, // Nova Luna (7.271, 64.0% 1P Rec+)
    isCornerstoneAnchor: false,
    isLegitSoloRatingAnchor: true,
    cellGroup: 'bm_cell_3',
    summary:
      '1-4P abstract moon-wheel tile puzzle (20m solo). Draft colored tiles of time cost 1-7 from up to 3 steps ahead of the moon marker and arrange them orthogonally so adjacent colors fulfill printed task bubbles; in 1P you split your 21 disks across two pools and race to empty all disks in two phases to beat your leftover time score.',
  },
  {
    code: 'BM_16',
    bggId: 233867, // Welcome To... (7.524, 78.5% 1P Rec+)
    isCornerstoneAnchor: false,
    isLegitSoloRatingAnchor: true,
    cellGroup: 'bm_cell_3',
    summary:
      '1-100P flip-and-write street planner (20m solo). Draw 3 neighborhood cards each turn, pick 2 to pair one house number with one action (fences, pools, parks, temp agencies) and feed the unpicked card to an automated rival stack, racing to claim Level-1 city plans before the solo milestone card flips in the bottom half of the deck.',
  },
  {
    code: 'BM_20',
    bggId: 306735, // Under Falling Skies (7.636, 100% 1P Rec+)
    isCornerstoneAnchor: false,
    isLegitSoloRatingAnchor: true,
    cellGroup: 'bm_cell_3',
    summary:
      '1P dice-placement threat defense (25-30m). Place 5 rolled dice onto base rooms where higher pips yield stronger fighter/research/energy actions but pull alien ships further down that sky column (white dice trigger mandatory rerolls), across flippable threat-level sky tiles and variable city powers.',
  },
  {
    code: 'BM_24',
    bggId: 414317, // Harmonies (8.023, 86.3% 1P Rec+)
    isCornerstoneAnchor: false,
    isLegitSoloRatingAnchor: true,
    cellGroup: 'bm_cell_3',
    summary:
      '1-4P 3D hex-token habitat & animal pattern puzzle (20m solo). Draft 1 of 3 river token trios each turn while discarding the remaining 2 trios to shrink the finite pouch clock, stack trees/mountains/buildings/water to seat animal cubes onto up to 4 drafted habitat cards, and chase Bronze/Silver/Gold sun targets or optional Nature\'s Spirit cards.',
  },
  {
    code: 'BM_27',
    bggId: 209778, // Magic Maze (6.949 MP box, 21.5% 1P Rec+ control!)
    isCornerstoneAnchor: false,
    isLegitSoloRatingAnchor: false,
    cellGroup: 'bm_cell_3',
    summary:
      '1-8P real-time mall heist game whose 1P rules drop the signature silent multi-player coordination gimmick and hand you a deck of directional action tiles you cycle one at a time against a sand timer while moving all 4 colored pawns yourself.',
  },

  // === BENCHMARK CELL 4 (5 diverse real BGG games) ===
  {
    code: 'BM_13',
    bggId: 336986, // Flamecraft (7.415, 60.9% 1P Rec+)
    isCornerstoneAnchor: false,
    isLegitSoloRatingAnchor: true,
    cellGroup: 'bm_cell_4',
    summary:
      '1-5P cozy town-street card & resource engine (35m solo). Visit shop cards to gather goods, place artisan dragon cards, or cast enchantments while an automated rival chart clears goods and flips shop/enchantment slots on a countdown deck toward a tiered reputation threshold.',
  },
  {
    code: 'BM_17',
    bggId: 263918, // Cartographers (7.583, 78.8% 1P Rec+)
    isCornerstoneAnchor: false,
    isLegitSoloRatingAnchor: true,
    cellGroup: 'bm_cell_4',
    summary:
      '1-100P four-season polyomino map-drawing game (25m solo). Flip explore cards across Spring-Winter seasons to draw terrain shapes onto an 11x11 map satisfying 4 rotating A-D scoring edicts (forests, villages, water, borderlands), while Ambush cards drop monster clusters onto empty corners and subtract the printed edict minimums from your final title rank.',
  },
  {
    code: 'BM_21',
    bggId: 350933, // The Guild of Merchant Explorers (7.680, 90.9% 1P Rec+)
    isCornerstoneAnchor: false,
    isLegitSoloRatingAnchor: true,
    cellGroup: 'bm_cell_4',
    summary:
      '1-4P four-era hex-map route & village network builder (30m solo). Flip terrain explore cards to expand cubes outward from your capital and permanently founded villages (un-villaged cubes wipe between eras!), draft asymmetric era-specific movement power cards, and complete all 3 face-up public goal cards across 4 maps before Era IV ends to win.',
  },
  {
    code: 'BM_28',
    bggId: 359970, // Challengers! (7.096 MP box, 24.8% 1P Rec+ control!)
    isCornerstoneAnchor: false,
    isLegitSoloRatingAnchor: false,
    cellGroup: 'bm_cell_4',
    summary:
      '1-8P simultaneous tournament auto-battler party card game whose 1P mode replaces the 7 human tournament rivals with a single scripted bot deck that flips cards mechanically across 7 rounds and adds random trophy buffs with minimal adaptation decisions.',
  },
  {
    code: 'BM_30',
    bggId: 199561, // Sagrada (7.473 MP box, 56.1% 1P Rec+ control!)
    isCornerstoneAnchor: false,
    isLegitSoloRatingAnchor: false,
    cellGroup: 'bm_cell_4',
    summary:
      '1-4P stained-glass dice-drafting puzzle whose 1P rules discard public favor tokens and turn every leftover unpicked die from each of the 10 rounds directamente into the target score you must beat—meaning rolling high leftover pips punishes you with an unwinnable target threshold.',
  },

  // === BENCHMARK CELL 5: 6 VERIFIED 7.79-8.20 UPPER-ANCHOR SHARED-BOX SOLO GAMES (SOLOCQR V3.2) ===
  {
    code: 'BM_31',
    bggId: 356123, // Turing Machine (7.786 deconfounded 1P, 97.8% 1P Rec+)
    isCornerstoneAnchor: false,
    isLegitSoloRatingAnchor: true,
    cellGroup: 'bm_cell_5',
    summary:
      '1-4P mechanical code-breaking logic deduction puzzle (20m solo). Select a 3-digit proposal each round and test it physically against up to 3 of 4-6 punch-card verifiers (each checking one hidden arithmetic or parity law), racing to deduce the unique 3-digit solution in fewer rounds and verifier queries than the par benchmark with zero bot upkeep.',
  },
  {
    code: 'BM_32',
    bggId: 366013, // Heat: Pedal to the Metal (8.027 deconfounded 1P, 73.9% 1P Rec+)
    isCornerstoneAnchor: false,
    isLegitSoloRatingAnchor: true,
    cellGroup: 'bm_cell_5',
    summary:
      '1-6P hand-management gear-shifting race game (45-60m solo). Manage speed cards, risky cornering checks, and engine heat cards in your deck while 5 color-coded rival cars advance deterministically each round off a single flipped 10-card movement deck referenced against one printed pre-corner line on each bend, across standalone race or multi-track championship modes.',
  },
  {
    code: 'BM_33',
    bggId: 336382, // Marvel United: X-Men (8.035, miniatures/IP box diagnostic control)
    isCornerstoneAnchor: false,
    isLegitSoloRatingAnchor: false,
    isOutOfDomainHeavyOrIpDiagnostic: true,
    cellGroup: 'bm_cell_5',
    summary:
      '1-5P circular-ring tactical card battler (35-40m solo). Shuffle three asymmetric 12-card character decks into one solo command deck (holding 5 cards), chain your played action symbols with the previous card in the shared storyline to move around 6 ring locations, clear threats, and defeat asymmetric boss dashboards whose unique movement and trigger rules reshape every fight.',
  },
  {
    code: 'BM_34',
    bggId: 304783, // Hadrian's Wall (8.070, wt 3.16 heavy double-sheet Euro diagnostic control)
    isCornerstoneAnchor: false,
    isLegitSoloRatingAnchor: false,
    isOutOfDomainHeavyOrIpDiagnostic: true,
    cellGroup: 'bm_cell_5',
    summary:
      '1-6P six-year resource-conversion & combo-chain defense puzzle (45-60m solo). Spend colored worker/soldier meeples and stone across paired sheet tracks to trigger cascading bonus checks, scout contiguous map shapes, and block left/center/right border raid cards at escalating round counts, backed by a 16-scenario standalone challenge ladder with distinct setup restrictions and win goals.',
  },
  {
    code: 'BM_35',
    bggId: 279537, // The Search for Planet X (8.106, 75m companion-app deduction diagnostic control)
    isCornerstoneAnchor: false,
    isLegitSoloRatingAnchor: false,
    isOutOfDomainHeavyOrIpDiagnostic: true,
    cellGroup: 'bm_cell_5',
    summary:
      '1-4P 12-sector sky-ring spatial logic race (45-60m solo). Spend variable time costs around a circular sun track to survey sky arcs, target individual sectors, and submit peer-reviewed theories on adjacency rules for asteroids, comets, and gas clouds while an automated rival token advances whenever behind you to publish competing theories and trigger research checkpoints.',
  },
  {
    code: 'BM_36',
    bggId: 266192, // Wingspan (8.197, 70m non-spatial bird-engine big-box diagnostic control)
    isCornerstoneAnchor: false,
    isLegitSoloRatingAnchor: false,
    isOutOfDomainHeavyOrIpDiagnostic: true,
    cellGroup: 'bm_cell_5',
    summary:
      '1-5P four-round habitat card-tableau engine builder (45m solo). Activate forest/grassland/wetland rows right-to-left to chain food, egg, and card-tucking powers across 170 unique cards while a fast 10-card solo opponent deck removes face-up tray cards or feeder dice in 5 seconds per turn and contests 4 variable end-of-round goal tiles across 3 difficulty multipliers.',
  },
];

export interface LabyrinthSingleTargetSpec {
  readonly code: string;
  readonly kind:
    | 'negative_control'
    | 'll_baseline'
    | 'll_wave2'
    | 'll_wave3'
    | 'll_wave35'
    | 'll_wave4'
    | 'll_wave45'
    | 'll_wave5';
  readonly archetype: string;
  readonly engineLabel: string | null;
  readonly summary: string; // Strictly neutral, telemetry-free, 100% Rust-verified rules summary!
  readonly turn10PlayTraceVignette?: string; // Authentic mid-game turn-10 board & decision vignette using real base.json roles!
}

export const LL_SINGLE_TARGET_SPECS: readonly LabyrinthSingleTargetSpec[] = [
  // Negative Controls (Strip-91 neutral vs hyped marketing)
  {
    code: 'CTRL_NEUTRAL',
    kind: 'negative_control',
    archetype: 'strip-91-control',
    engineLabel: null,
    summary:
      '1-6P satirical hex-maze card game solo ruleset (18m). Before setup, sort through the 120-card deck to remove all 29 cards carrying either of the two opponent-targeting powers. Play a 32-card draw clock placing hex tiles, moving 1 pawn up to 3 steps, matching Goal cards, and tallying your final point score with no win/loss threshold or opponent.',
  },
  {
    code: 'CTRL_HYPED',
    kind: 'negative_control',
    archetype: 'strip-91-control',
    engineLabel: null,
    summary:
      '1-6P satirical hex-maze card game — ULTIMATE ZEN MASTER SOLO EDITION (18m)! Curate a pure 91-card solo deck by removing the 29 multiplayer-conflict cards, then enjoy an exhilarating, ultra-crisp 32-card spatial flow where you chain brilliant maze routes, bank dazzling Goal combos, and chase your personal all-time high score!',
  },

  // 5 Deconfounded Archetype Baselines
  {
    code: 'LL_WAKE_BASE',
    kind: 'll_baseline',
    archetype: 'usurpers-wake',
    engineLabel: 'wake-final/ctrl-d48',
    summary:
      '1-6P satirical hex-maze card game (120 unique C(16,2) character cards, 16 powers) — Solo Mode "Usurper\'s Wake" Baseline (16m, full 120 cards). Display 3 open Contracts from a 48-card draw clock; a Rival pawn perches above Slot 1. Place/rotate 1 hex card, move your Explorer up to 3 steps, and fire powers. Entering a hex matching an open Contract claims it (up to 2 claims per turn on distinct entries) and refills the slot; via footprint wake collapse, whenever you claim on a hex, that hex card collapses out of the maze the moment your pawn steps off it (leaving gaps or +1 debt if stranded). Printed interaction powers steer the Rival directly: CHARM shifts the Rival 1 slot; COMMAND shifts the Rival and discards that Contract. Each end of turn, the Rival advances 1 slot (1->2->3->2->1) and on wrap steals that Contract. Win at deck exhaustion if your net claims (claims minus debt) both reach 10 and beat the Rival\'s pile.',
  },
  {
    code: 'LL_SHADOW_BASE',
    kind: 'll_baseline',
    archetype: 'shadow-hunt',
    engineLabel: 'shadow-hunt/p15-loud-1hex-t12-e2-d40',
    summary:
      '1-6P satirical hex-maze card game (120 unique C(16,2) character cards, 16 powers) — Solo Mode "Shadow Hunt" Baseline (20m, full 120 cards). Explore a growing hex maze on a 40-card draw clock with 3 Torches (spare pawns) while a Hunter pawn stalks the maze. Place a hex card, move up to 3 steps, and match powers against 1 active Goal card (1 pt per fresh hex match; every 2 matches banks the Goal for 2 clean pts; reach 12 clean pts = 6 banked Goals before deck empty to win). Quiet turns leave the Hunter still; Loud turns (scoring a match or firing Gusto, Greed, or Stealth) wake the Hunter to step 1 occupied hex closer along maze paths (on capture: lose 1 Torch and Hunter leaps 2 hexes away). Printed CHARM aims the Hunter toward an adjacent occupied hex; COMMAND moves the Hunter along paths and suppresses its automatic pursuit that turn.',
  },
  {
    code: 'LL_DEVIL_BASE',
    kind: 'll_baseline',
    archetype: 'devils-arithmetic',
    engineLabel: 'devil-final/ctrl-345-d24',
    summary:
      '1-6P satirical hex-maze card game (120 unique C(16,2) character cards, 16 powers) — Solo Mode "Restless Devil\'s Arithmetic" Baseline (14m, full 120 cards). Deal 3 face-up Contracts from a 24-card draw clock and assign tribute stacks of 3, 4, and 5 face-down cards onto them (12 tributes total, 2 lives). Place a hex, move up to 3 steps, and pay 1 tribute off every Contract matching your entered hex (footprint wake collapse discards a paid hex card the moment your pawn steps off it). Once a Contract reaches 0, its two powers become Poison: entering any hex sharing a zeroed power without an active Sanctuary shield costs 1 life (and repeated rotary stalling on the same loop also costs 1 life). CHARM is overridden to shift 1 tribute between Contracts; COMMAND is overridden to step your own pawn +2 hexes. Win the instant all three Contracts hit exact 0.',
  },
  {
    code: 'LL_BOTH5_BASE',
    kind: 'll_baseline',
    archetype: 'the-other-you',
    engineLabel: 'other-you/p1-q3-e2-l4-d42',
    summary:
      '1-6P satirical hex-maze card game (120 unique C(16,2) character cards, 16 powers) — Solo Mode "The Other You" Baseline (17m, full 120 cards). Guide two Explorer pawns (Self and Partner, each holding a separate Goal card) across a shared maze on a 42-card draw clock with 4 shared lives. Lead alternates automatically each turn; place 1 card and move BOTH pawns up to 5 steps each. Printed CHARM reorients Partner; COMMAND moves Partner 5 bonus steps ignoring hazards. Three constraints bind the pair: ending >4 hex-steps apart costs 1 life (tether), colliding on the same hex costs 1 life (and repeated stalling costs 1 life), and neither Explorer can advance more than 1 banked Goal ahead of the other. Bank 3 Goals on each Explorer (6 total) to win.',
  },
  {
    code: 'LL_PATRON_BASE',
    kind: 'll_baseline',
    archetype: 'patron-tour',
    engineLabel: 'w3-patron/turnaway-3open-t11-d34',
    summary:
      '1-6P satirical hex-maze card game (120 unique C(16,2) character cards, 16 powers) — Solo Mode "Patron Tour" Baseline (16m, full 120 cards). Build an intact, non-eroding hex maze on a 34-card draw clock (zero lives/damage; lingering on the same hex 2 turns discards 1 clock card) with your Explorer and a stationary Patron pawn whose arrow projects a straight occupied-hex Camera Sightline (blocked by empty gaps) and flips 180 degrees after each photo. Display 3 open Commissions (no Patron\'s Taste character card and no difficulty ladder). Entering a matching hex inside the Camera Sightline banks that Commission (Distance 1 = 1 pt, Distance >=2 = 2 pts). CHARM rotates the camera arrow; COMMAND moves the Patron up to 5 steps. Reach 11 points before deck exhaustion to win.',
  },

  // Key Wave-2 & Wave-3 Champions (for stationary cross-wave comparison!)
  {
    code: 'LL_WAKE_W2',
    kind: 'll_wave2',
    archetype: 'usurpers-wake',
    engineLabel: 'wake-final/r3-obs-simple-r4-d48',
    summary:
      '1-6P satirical hex-maze card game (120 unique C(16,2) character cards, 16 powers) — Solo Mode "Usurper\'s Wake: Redirect & Coup" (16m, full 120 cards, zero extra components). Display 3 open Contracts from a 48-card draw clock with a Rival pawn above the market row, footprint wake collapse (a claimed hex card collapses out of the maze the moment your pawn steps off it, up to 2 claims/turn), and CHARM/COMMAND steering or discarding market slots. Flip 1 unused character card as today\'s Usurper (120 satirical rivals): denying a Contract sharing either Usurper power stuns the Rival for 1 turn, and after collection if exactly 1 remaining open Contract matches the Usurper, the Rival slides directly onto it. Clinch an immediate Simple Coup win at >=10 net claims with a >=6 lead over the Rival (or win ahead with >=10 net claims at deck empty), across a 4-rung starting Rival-claim handicap ladder (0 / 2 / 3 / 4).',
    turn10PlayTraceVignette:
      'Turn 10 table snapshot: Claims 6 vs Rival 2 (Usurper: "the self-righteous emperor of the western quadrangle" [COMMAND + DEVIANCE]); Rival perches over Slot 2 ("a cellphone cyclist" [FAITH + LUCK], 1 turn from wrap-stealing!). You place "the hallball team captain" [BRAWN + COMMAND] at (1,-1), step onto Slot 1 match "an esoteric character" [CURIOSITY + WIT] (7th claim), step off so that hex collapses into a gap behind you, and fire COMMAND to slide the Rival off Slot 2 and trash an unwanted Contract—stunning the Emperor because Slot 1 shared no power, or holding COMMAND to deny a DEVIANCE slot next turn for a 10-2 Coup!',
  },
  {
    code: 'LL_DEVIL_W2',
    kind: 'll_wave2',
    archetype: 'devils-arithmetic',
    engineLabel: 'devil-final/r2-monopoly-transfer-246-d24',
    summary:
      '1-6P satirical hex-maze card game (120 unique C(16,2) character cards, 16 powers) — Solo Mode "Devil\'s Arithmetic: Lowest Monopoly" (15m, full 120 cards, zero extra components). Deal 3 face-up Contracts on a 22-26 card draw clock (3 lives, footprint wake collapse where a paid hex card collapses out of the maze the moment your pawn steps off it, repeated stalling costs 1 life) and place asymmetric tribute stacks of 2, 4, and 6 face-down cards onto them (3/4/5 on Rung 1). Lowest Monopoly: entering a matching hex pays 1 tribute ONLY off the matching open Contract(s) currently holding the smallest remaining stack, so early clears require careful stack choreography. Soft Reopen: matching an already-zeroed (0) Contract without Sanctuary no longer causes sudden-death life loss—instead it moves 1 card from the draw clock back onto that Contract (0 -> 1). CHARM locks a Contract to 1 chosen power for the turn; COMMAND transfers 1 tribute card between two Contracts; PHILOSOPHY swaps an open Contract with a hand card keeping its stack. Win when all 3 Contracts stand at 0 simultaneously across a 3-rung ladder.',
  },
  {
    code: 'LL_BOTH5_W2_GAP1',
    kind: 'll_wave2',
    archetype: 'the-other-you',
    engineLabel: 'other-final/r3-harmonic-orbit-q4-l2-d30',
    summary:
      '1-6P satirical hex-maze card game (120 unique C(16,2) character cards, 16 powers) — Solo Mode "The Other You: Harmonic Orbit (Balanced Twin Sync)" (14m, full 120 cards, zero extra components). Guide two Explorer pawns (each holding an active Goal card) across an intact shared hex maze on a 30-34 card draw clock, moving BOTH pawns up to 5 steps each turn. Choose Your Lead: each turn you freely choose which Explorer moves first and acts as lead for verbatim CHARM ("reorient other") and COMMAND ("move other" 5 bonus steps). Zero tether damage + Harmonic Orbit: drifting apart no longer bleeds lives (only pawn collision or repeated stalling costs a life, and neither twin can bank >1 Goal ahead); instead, whenever the two Explorers stand 2 to 3 hex-steps apart (Harmonic Orbit), they share each other\'s active Goals so either twin scores matches toward both Goals! Bank 4 Goals per Explorer (8 total) across a 3-rung ladder (4 lives / 34-card -> 3 lives / 32-card -> 2 lives / 30-card).',
    turn10PlayTraceVignette:
      'Turn 10 table snapshot: Twin A (2 banked, Goal [CURIOSITY + FAITH]) stands at (0,1); Twin B (1 banked, Goal [KNOW-HOW + GREED]) stands 4 hexes away at (2,-2), 14 clock cards left. You place "the housewife-turned-alchemist" [CURIOSITY + KNOW-HOW] at (1,-1), choose Twin B as Lead to glide 2 steps onto (1,-1)—entering 2-hex Harmonic Orbit so that single entry simultaneously scores KNOW-HOW for Twin B (banking B\'s 2nd Goal to stay within the +/-1 sync rule!) AND CURIOSITY for Twin A—then move Twin A 2 steps to preserve the 2-hex orbit for next turn!',
  },
  {
    code: 'LL_SHADOW_W3_OPEN3',
    kind: 'll_wave3',
    archetype: 'shadow-hunt',
    engineLabel: 'w3-shadow/open3-t11-d28-l3',
    summary:
      '1-6P satirical hex-maze card game (120 unique C(16,2) character cards, 16 powers) — Solo Mode "Shadow Hunt: Open-Goal Gaze & Dare (Mixed-Burn Ladder)" (13m, full 120 cards, zero extra components). Explore an intact growing hex maze while a directional Hunter pawn stalks the board and 1 flipped Stalker character card (120 satirical predators) sets today\'s 2 Loud trigger powers (scoring a match or activating either Stalker power wakes the Hunter 1 hex). Display 3 Face-Up Open Goals on the table (2 on Rung 1; max 1 hit/entry, max 1 bank/turn). The Hunter\'s physical pawn arrow projects a straight occupied-hex Gaze sightline (empty table gaps block sight!), rotated verbatim by CHARM ("reorient other") and moved/suppressed by COMMAND; scoring adjacent to the Hunter without COMMAND awards a 2-point Dare. 4-Rung Ladder: Cozy Rung 1 "Lantern Walk" (4 Torches, 32-card clock, zero deck-card burn on strike—only -1 Torch + 1-turn Hunter stun) up through Standard (11 pts, 28-card clock, 3 Torches, -1 Torch & 1 clock card burned on strike) and Merciless (2 Torches).',
  },
  {
    code: 'LL_PATRON_W3_SWEEP',
    kind: 'll_wave3',
    archetype: 'patron-tour',
    engineLabel: 'w3-patron/sweep60-taste-t12-d34',
    summary:
      '1-6P satirical hex-maze card game (120 unique C(16,2) character cards, 16 powers) — Solo Mode "The Grand Tour: Stationary Sweep Camera" (16m, full 120 cards, zero extra components). A constructive, zero-threat, intact-labyrinth puzzle (zero erosion, zero lives, zero damage; staying on the same hex 2 turns in a row discards 1 clock card). Build an expanding hex maze on a 34-card draw clock with your Explorer (Guide) and a stationary Patron / Photographer pawn whose facing arrow projects a straight occupied-hex Camera Sightline (blocked by empty gaps) and rotates 60 degrees clockwise each end of turn. Display 3 face-up Commissions plus 1 tilted Patron\'s Taste character card (120 satirical patrons). Entering a hex matching an open Commission WHILE standing inside the Patron\'s Camera Sightline banks that Commission: Distance 1 (Portrait) = +1 pt, Distance >=2 (Grand Vista) = +2 pts, plus +1 bonus pt if matching either power on Patron\'s Taste. Printed CHARM pans the camera arrow; COMMAND marches the Patron up to 5 steps; Sanctuary ("Hold Pose") freezes rotation for the turn. Reach 12 points before the deck expires.',
  },

  // === ALL 8 WAVE-3.5 CONTENDERS (evaluated individually in isolated 1+4 cells!) ===
  {
    code: 'LL_PATRON_W35_WANDER',
    kind: 'll_wave35',
    archetype: 'patron-tour',
    engineLabel: 'w35-patron/wander-taste2-t15-d30',
    summary:
      '1-6P satirical hex-maze card game (120 unique C(16,2) character cards, 16 powers) — Solo Mode "The Grand Tour: Wandering Celebrity" (14m, full 120 cards, zero extra components). A constructive, zero-threat, intact-labyrinth puzzle (zero erosion, zero lives, zero damage; lingering on the same hex 2 turns in a row burns 2 clock cards). Build an expanding hex maze with your Explorer (Guide) and an on-board Patron / Photographer pawn. Zero-BFS Wandering Celebrity: each end of turn, the Patron strolls 1 hex straight ahead along its facing arrow (if blocked by the board rim or your Explorer, or upon stepping onto a rim edge facing empty table, its camera arrow automatically pans clockwise to look back down an interior corridor). Display 3 face-up Commissions plus 1 tilted Patron\'s Taste character card (120 satirical patrons). Entering a hex matching an open Commission WHILE standing inside the Patron\'s straight occupied-hex Camera Sightline (blocked by empty gaps) banks that Commission: Distance 1 (Portrait) = +1 pt, Distance >=2 (Grand Vista) = +2 pts, plus +2 bonus pts if the Commission matches either power on Patron\'s Taste! Verbatim CHARM pans & locks the camera arrow; COMMAND escorts the Patron up to 5 steps down a corridor; Sanctuary ("Hold Pose") freezes the Patron\'s stroll for the turn. Explicit 3-Rung Tour Ladder: Rung 1 Casual (12 pts, 32-card clock) -> Rung 2 Standard (15 pts, 30-card clock) -> Rung 3 Virtuoso (16 pts, 30-card clock).',
    turn10PlayTraceVignette:
      'Turn 10 table snapshot: Score 9/15 pts, 14 clock cards left; Patron\'s Taste is "an optimistic omniversalist" [CREATIVITY + PHILOSOPHY]. The Patron pawn stands at (0,0) facing NE down a 2-hex corridor toward empty rim (0,-2); open Commission 2 is "that pesky social darwinist" [BRAWN + PHILOSOPHY]. You place "the hallball team captain" [BRAWN + COMMAND] at (0,-3) extending the NE corridor to 3 contiguous hexes (leaving no sight-breaking gap!), glide your Explorer onto (0,-3) inside the Patron\'s distance-3 Camera Sightline to frame a Grand Vista (+2 pts) matching the Patron\'s PHILOSOPHY Taste (+2 bonus = +4 pts in one shot -> 13/15!), then watch the Patron stroll 1 hex NE onto (0,-1) ready for the closing Portrait!',
  },
  {
    code: 'LL_SHADOW_W35_CLEAN_NOBURN',
    kind: 'll_wave35',
    archetype: 'shadow-hunt',
    engineLabel: 'w35-shadow/open3-noburn-t11-d28-l3',
    summary:
      '1-6P satirical hex-maze card game (120 unique C(16,2) character cards, 16 powers) — Solo Mode "Shadow Hunt: Open-Goal Gaze & Dare (Unified Zero-Burn)" (13m, full 120 cards, zero extra components). Explore an intact growing hex maze while a directional Hunter pawn stalks the board and 1 flipped Stalker character card (120 satirical predators) sets today\'s 2 Loud trigger powers (scoring a match or activating either Stalker power wakes the Hunter 1 hex). Display 3 Face-Up Open Goals on the table (max 1 hit/entry, max 1 bank/turn; end-of-turn refill), letting you plan multi-turn stealth routes across visible Goals. The Hunter\'s physical pawn arrow projects a straight occupied-hex Gaze sightline (empty table gaps block sight!), rotated verbatim by CHARM ("reorient other") and moved/suppressed by COMMAND; scoring adjacent to the Hunter without COMMAND awards a 2-point Dare. Unified Zero-Burn Strike Rule across ALL rungs: getting caught in the Gaze or struck NEVER burns cards from your draw clock on any difficulty—every rung uses one clean rule (-1 Torch + 1-turn Hunter stun in place), scaling cleanly via Torches and clock across Rung 1 Lantern Walk (4 Torches, 11 pts, 30-card clock), Rung 2 Standard (3 Torches, 11 pts, 28-card clock), and Rung 3 Merciless (2 Torches, 12 pts, 26-card clock).',
    turn10PlayTraceVignette:
      'Turn 10 table snapshot: Score 7/11 pts, 2 of 3 Torches lit, 13 clock cards left; Stalker is "a cellphone cyclist" [FAITH + LUCK] (so FAITH and LUCK are Loud!). The Hunter stands at (1,0) aiming its Gaze arrow East down (2,0)->(3,0); Open Goal 1 needs 1 hit on [CURIOSITY + KNOW-HOW] and Open Goal 2 needs 2 hits on [BRAWN + FAITH]. You intentionally leave hex (2,-1) empty as a sight-blocking table gap, place "the housewife-turned-alchemist" [CURIOSITY + KNOW-HOW] at (1,-1) right beside the Hunter, step onto (1,-1) outside its East Gaze beam to score a 2-point adjacent Dare (banking Goal 1 to reach 9/11 pts without burning any FAITH/LUCK trigger!), and fire CHARM from hand to twist the waking Hunter\'s Gaze arrow harmlessly into the empty (2,-1) void!',
  },
  {
    code: 'LL_SHADOW_W35_BOUNTY',
    kind: 'll_wave35',
    archetype: 'shadow-hunt',
    engineLabel: 'w35-shadow/open3-noburn-bounty-r2-t12-d28-l3',
    summary:
      '1-6P satirical hex-maze card game (120 unique C(16,2) character cards, 16 powers) — Solo Mode "Shadow Hunt: Open-Goal Zero-Burn & Stalker Bounty" (13m, full 120 cards, zero extra components). Same intact growing hex maze, directional Hunter pawn with gap-blocked Gaze sightline, flipped Stalker character card setting 2 Loud trigger powers, 3 Face-Up Open Goals (max 1 hit/entry, max 1 bank/turn), verbatim CHARM/COMMAND steering, and Unified Zero-Burn Strike Rule across all 3 rungs (-1 Torch + 1-turn stun, zero deck-card burn anywhere)—plus Dare-Only Stalker Bounty: scoring an adjacent 2-point Dare (without COMMAND) that banks an open Goal sharing either power with today\'s Stalker awards +1 extra Bounty point (3 pts total; target 12 pts on Standard Rung 2).',
  },
  {
    code: 'LL_SPOTLIGHT_W35_INTACT',
    kind: 'll_wave35',
    archetype: 'usurpers-wake',
    engineLabel: 'w35-rival/spotlight-cw-intact-t12-r6-d28',
    summary:
      '1-6P satirical hex-maze card game (120 unique C(16,2) character cards, 16 powers) — Solo Mode "Auditor\'s Spotlight: Clockwork Advance (Intact Maze)" (13m, full 120 cards, zero extra components). Display 3 face-up Contracts plus 1 tilted satirical Auditor Obsession card, and place the directional Auditor Rival pawn physically ON the intact, non-eroding hex maze opposite your Explorer (zero lives/damage; staying on the same hex 2 turns in a row discards 1 clock card). Zero-BFS Clockwork Advance: zero shortest-path counting or tie-breaks—each end of turn (unless stunned by denying an Obsession Contract, embargoed by Sanctuary, or already moved by COMMAND), the Auditor simply steps 1 hex straight ahead along its physical pawn arrow (if blocked by the board rim or your Explorer, it turns clockwise to the first occupied neighbor and steps 1 hex; on reaching a rim edge facing empty table, its arrow automatically pans clockwise down an interior corridor), stealing an open Contract whenever it lands on a matching hex. Double-Edged Spotlight Sightline: its arrow projects a straight occupied-hex beam (blocked by empty gaps); claiming an open Contract INSIDE the beam during your move scores a Spotlight Heist (+2 pts, or +3 pts if matching the Auditor\'s Obsession!), whereas ENDING your turn inside the beam gets you caught (the Auditor confiscates 1 open Contract and pans clockwise). Verbatim CHARM rotates and locks the Auditor\'s arrow; COMMAND shoves the Auditor along maze paths. Race to reach 12 points before the Auditor steals 6 Contracts (5 on Expert) or the 28-card clock expires.',
    turn10PlayTraceVignette:
      'Turn 10 table snapshot: Score 8/12 pts vs Auditor 3/6 steals, 12 clock cards left; Auditor Obsession is "the bombastic bassoonist of the branching brass band" [BRAWN + KNOW-HOW]. The Auditor pawn stands on intact hex (0,0) pointing SE down occupied corridor (1,0)->(2,0), where (1,0) carries BRAWN matching Open Contract 3! Using your 3 movement steps, you dart INTO the SE Spotlight beam onto (1,0) mid-move—pulling off an Obsession Spotlight Heist for +3 pts (11/12 pts!) and stunning the Auditor because you denied its BRAWN Obsession—then use your 3rd step to duck sideways onto (1,-1) outside the beam before turn\'s end so you aren\'t caught!',
  },
  {
    code: 'LL_SPOTLIGHT_W35_WAKE',
    kind: 'll_wave35',
    archetype: 'usurpers-wake',
    engineLabel: 'w35-rival/spotlight-cw-wake-t11-r6-d28',
    summary:
      '1-6P satirical hex-maze card game (120 unique C(16,2) character cards, 16 powers) — Solo Mode "Auditor\'s Spotlight: Clockwork Advance (Footprint Wake Collapse)" (13m, full 120 cards, zero extra components). Place the directional Auditor Rival pawn physically ON the hex maze opposite your Explorer with 3 face-up Contracts and 1 tilted satirical Auditor Obsession card (zero lives/damage; 28-card clock). Zero-BFS Clockwork Advance: each end of turn (unless stunned by an Obsession denial, embargoed by Sanctuary, or moved by COMMAND), the Auditor steps 1 hex straight ahead along its physical arrow (turning clockwise to the first occupied neighbor if blocked, and auto-panning clockwise down an interior corridor at rim edges), stealing an open Contract when landing on a match. Double-Edged Spotlight Sightline: claiming an open Contract INSIDE the Auditor\'s straight occupied-hex beam during your move scores a Spotlight Heist (+2 pts, or +3 pts on an Obsession match), while ENDING your turn inside the beam gets you caught (1 Contract confiscated). Paired with Footprint Wake Collapse: whenever you claim on a hex, that hex card collapses out of the maze the moment your pawn steps off it—letting you deliberately carve empty table gaps that sever the Auditor\'s Spotlight beam and deflect its clockwork march! Verbatim CHARM rotates/locks the arrow; COMMAND shoves the Auditor. Race to 11 points before 6 Rival steals (5 on Expert).',
    turn10PlayTraceVignette:
      'Turn 10 table snapshot: Score 7/11 pts vs Auditor 3/6 steals, 12 clock cards left; Auditor stands at (0,0) marching East down (1,0)->(2,0)->(3,0) straight toward a GREED tile at (3,0) that would give the Auditor its 4th steal. You step onto middle bridge hex (1,0) inside the East Spotlight beam to claim an open WIT Contract (+2 Spotlight Heist -> 9/11 pts!), then step North onto (1,-1): Footprint Wake Collapse immediately removes (1,0) from the table, opening a 1-hex chasm that BOTH severs the Auditor\'s East Spotlight ray AND forces its clockwork arrow to deflect clockwise away from (3,0) at end of turn!',
  },
  {
    code: 'LL_ORBIT_W35_MENTOR',
    kind: 'll_wave35',
    archetype: 'the-other-you',
    engineLabel: 'w35-orbit/nogap-mentor-d28',
    summary:
      '1-6P satirical hex-maze card game (120 unique C(16,2) character cards, 16 powers) — Solo Mode "The Other You: Harmonic Orbit & Mentor" (13m, full 120 cards, zero extra components). Guide two Explorer pawns (each holding an active Goal card) across an intact growing hex maze on a 28-32 card draw clock, freely choosing which Explorer leads each turn (both move up to 5 steps; printed CHARM reorients your other Explorer and COMMAND moves them 5 bonus steps verbatim). Both tether damage AND the bank-ahead restriction are removed (only pawn collision or repeated stalling costs a life). Whenever the two Explorers stand 2 to 3 hex-steps apart (Harmonic Orbit), they share each other\'s active Goals. Mentor Persona: flip 1 unused character card face-up beside the maze (120 satirical mentors); activating either of the Mentor\'s 2 printed powers while in Harmonic Orbit scores +1 bonus Goal hit (max 1/turn). Bank 4 Goals per Explorer (8 total) across a 3-rung life/clock ladder (4 / 3 / 2 lives).',
    turn10PlayTraceVignette:
      'Turn 10 table snapshot: 5/8 Goals banked, 11 cards left on the 28-card clock, 2 lives; Mentor card is "an optimistic omniversalist" [CREATIVITY + PHILOSOPHY]. Explorer A and Explorer B stand 3 hexes apart in Harmonic Orbit at (-1,1) and (2,-1). You place a new hex, choose Explorer A as Lead to sweep 4 steps to (-1,-1) (still distance 2 from B—preserving Harmonic Orbit so A scores a shared hit onto B\'s active Goal!), and fire CREATIVITY from the maze to replace a dead-end tile—triggering the Omniversalist Mentor\'s CREATIVITY affinity for +1 bonus Goal hit that banks A\'s 6th Goal on the spot!',
  },
  {
    code: 'LL_ORBIT_W35_NOGAP_L5S3',
    kind: 'll_wave35',
    archetype: 'the-other-you',
    engineLabel: 'w35-orbit/nogap-lead5-shadow3-d30',
    summary:
      '1-6P satirical hex-maze card game (120 unique C(16,2) character cards, 16 powers) — Solo Mode "The Other You: Harmonic Orbit (5-Lead / 3-Follow Pure Geometry)" (13m, full 120 cards, zero extra components, zero extra side cards). Guide two Explorer pawns (each holding 1 active Goal card) across an intact growing hex maze on a 30-card draw clock. Asymmetric Lead/Follow Stride: each turn you freely choose which Explorer acts as Lead (moves up to 5 steps) while your other Explorer acts as Follow (moves up to 3 steps); printed CHARM ("reorient other") reorients your twin and COMMAND ("move other") slingshots them 5 bonus steps verbatim! Both tether damage AND the bank-ahead cap are removed (only pawn collision or repeated stalling costs a life). Whenever the two Explorers stand 2 to 3 hex-steps apart (Harmonic Orbit), they share each other\'s active Goals so either Explorer scores hits toward both Goals. Bank 4 Goals per Explorer (8 total) across a 3-rung life/clock ladder (4 / 3 / 2 lives).',
    turn10PlayTraceVignette:
      'Turn 10 table snapshot: 5/8 Goals banked, 13 cards left on the 30-card clock, zero side cards on the table—just your two Explorers on an intact 17-card hex labyrinth. Explorer A stands at (-2,1) needing a 5-step flank around a cul-de-sac, while Explorer B stands at (0,0). You designate A as today\'s 5-step Lead to arc all the way around to (1,-1) (landing at exact distance 2 from B to lock in Harmonic Orbit and double-score!), use B\'s compact 3-step Follow stride to pivot to (2,-2) (maintaining distance 2!), and fire COMMAND from "the hallball team captain" to slingshot B 5 bonus steps across the eastern wing!',
  },
  {
    code: 'LL_ORBIT_W35_GAP1_L5S3',
    kind: 'll_wave35',
    archetype: 'the-other-you',
    engineLabel: 'w35-orbit/gap1-lead5-shadow3-d32',
    summary:
      '1-6P satirical hex-maze card game (120 unique C(16,2) character cards, 16 powers) — Solo Mode "The Other You: Harmonic Orbit (5-Lead / 3-Follow + Balanced Twin Sync)" (14m, full 120 cards, zero extra components, zero extra side cards). Guide two Explorer pawns (each holding 1 active Goal card) across an intact growing hex maze on a 30-34 card draw clock. Each turn you freely choose which Explorer acts as Lead (up to 5 steps) while the other acts as Follow (up to 3 steps), with verbatim CHARM ("reorient other") and 5-step COMMAND ("move other") slingshot and zero tether damage (only pawn collision or repeated stalling costs a life). Keeping the pair 2 to 3 hex-steps apart (Harmonic Orbit) lets both Explorers share each other\'s active Goals, while maintaining balanced twin progression: neither Explorer may bank more than 1 Goal ahead of their twin. Bank 4 Goals per Explorer (8 total) across a 3-rung life/clock ladder (4 / 3 / 2 lives).',
  },

  // === WAVE-4 RULE-PRUNING BREAKTHROUGHS & NEW WILDCARD ARCHETYPES (100% RUST-VERIFIED, ZERO TELEMETRY) ===
  {
    code: 'LL_SHADOW_W4_S1A_NO_STALKER',
    kind: 'll_wave4',
    archetype: 'shadow-hunt',
    engineLabel: 'w4-shadow/s1a-always1hex-nostalker-t12-d28-l3',
    summary:
      '1-6P satirical hex-maze card game (120 unique C(16,2) character cards, 16 powers) — Solo Mode "Shadow Hunt: Relentless Gaze (Streamlined Zero-Stalker Rules)" (13m, full 120 cards, zero extra components, zero Persona side cards). Display 3 face-up Open Goals on an intact growing hex maze (28-card clock, 4/3/2 Torches across 3 difficulty rungs) opposite 1 directional Hunter pawn. No Stalker Signature card and no "Loud power" lookup table: at the end of EVERY turn (unless stunned or already moved by COMMAND), the Hunter simply steps 1 occupied hex closer to you and projects its straight occupied-hex Gaze sightline along its facing arrow (empty table gaps block line of sight!). Banking a Goal adjacent to the Hunter scores a +2 Dare bonus; printed CHARM rotates the Hunter\'s arrow and COMMAND pushes the Hunter along maze paths. Unified Strike Rule across all rungs: sharing a hex or ending in The Gaze simply costs 1 Torch and stuns the Hunter in place for 1 turn (zero deck-card burn!). Reach 12 points before losing all Torches or exhausting the draw deck.',
    turn10PlayTraceVignette:
      'Turn 10 table snapshot: Score 8/12 pts, 2 Torches lit, 11 cards left; zero side-card lookup tables—just 3 Open Goals and the directional Hunter pawn 2 hexes south at (0,2) facing North straight up your corridor. Because the Hunter reliably advances 1 hex every turn with no Loud-icon checking, you place a lateral hex at (1,1) to open an east-west gap pocket, fire CHARM from "a charming cult leader" to twist the Hunter\'s arrow West into an empty table gap, and step right alongside the Hunter at (0,1) to finish an Open Goal for a +2 Dare burst (10/12 pts!) while standing completely outside its West-facing Gaze!',
  },
  {
    code: 'LL_SHADOW_W4_S3_GAZEDARE_UNIFIED',
    kind: 'll_wave4',
    archetype: 'shadow-hunt',
    engineLabel: 'w4-shadow/s3-gazedare-unified-t12-d28-l3',
    summary:
      '1-6P satirical hex-maze card game (120 unique C(16,2) character cards, 16 powers) — Solo Mode "Shadow Hunt: Single-Grammar Gaze Dare" (13m, full 120 cards, zero extra components, zero Persona side cards). Display 3 face-up Open Goals on an intact growing hex maze (28-card clock, 4/3/2 Torches) opposite 1 directional Hunter pawn that advances 1 hex toward you at the end of every turn (unless stunned or moved by COMMAND). One Unified Sightline Rule replaces both Stalker Loud triggers and adjacency Dare exceptions: the Hunter\'s arrow projects a straight occupied-hex Gaze beam (blocked by empty gaps); banking an Open Goal WHILE standing inside an unstunned Hunter\'s Gaze beam during your move scores +2 Points (Gaze Dare!), whereas ENDING your turn inside the Gaze beam or on the Hunter\'s hex costs 1 Torch and stuns the Hunter for 1 turn (zero card burn!). Verbatim CHARM rotates the Hunter\'s Gaze arrow and COMMAND pushes the Hunter. Reach 12 points.',
    turn10PlayTraceVignette:
      'Turn 10 table snapshot: Score 8/12 pts, 2 Torches lit, 10 cards left; the Hunter stands at (-1,1) projecting an unbroken NE Gaze beam across (0,0)->(1,-1), where (0,0) matches your third Open Goal. Using 4 of your 5 movement steps, you sprint INTO the Hunter\'s NE Gaze beam at (0,0) mid-turn to bank the Open Goal for +2 Gaze-Dare points (10/12 pts!), then spend your final 5th step ducking SE onto (1,0) out of the beam before turn\'s end so the Hunter advances harmlessly behind you!',
  },
  {
    code: 'LL_SHADOW_W4_S2_ONE_ENTRY',
    kind: 'll_wave4',
    archetype: 'shadow-hunt',
    engineLabel: 'w4-shadow/s2-1entry-goals-t10-d26-l3',
    summary:
      '1-6P satirical hex-maze card game (120 unique C(16,2) character cards, 16 powers) — Solo Mode "Shadow Hunt: Instant One-Visit Open Goals" (12m, full 120 cards, zero extra components). Display 3 face-up Open Goals and 1 face-up Stalker Signature card on an intact growing hex maze (26-card clock, 4/3/2 Torches across 3 rungs). Zero Partial-Hit Memory: entering a hex matching an Open Goal banks it IMMEDIATELY in a single visit (+1 Point, or +2 Points on an adjacent Dare, max 1 Goal banked per turn) and refills a fresh Open Goal—eliminating all 1-of-2 partial hit tracking across the 3 Goal cards! Playing a Stalker power, board-altering power, or scoring wakes the Hunter 1 hex toward you; its straight occupied-hex Gaze beam is blocked by empty gaps, and strikes cost 1 Torch + 1-turn stun (zero card burn). Printed CHARM rotates the Hunter\'s arrow and COMMAND pushes it. Reach 10 points.',
    turn10PlayTraceVignette:
      'Turn 10 table snapshot: Score 7/10 pts, 2 Torches lit, 9 cards left; Stalker is "a caffeinated conspiracy theorist" [GUSTO + CURIOSITY], and zero partial-hit counters clutter the 3 Open Goals because every Goal banks cleanly on a single visit. You place a new hex bridging past an empty sight-blocking gap to (1,1) right beside the Hunter at (0,1), twist the Hunter\'s Gaze arrow away with CHARM, and step onto (1,1) to bank an untouched LOGIC Open Goal in one clean visit for a +2 adjacent Dare (9/10 pts)!',
  },
  {
    code: 'LL_PATRON_W4_P1_DIVA_SELFIE',
    kind: 'll_wave4',
    archetype: 'patron-tour',
    engineLabel: 'w4-patron/p1-diva-selfie-t14-d30',
    summary:
      '1-6P satirical hex-maze card game (120 unique C(16,2) character cards, 16 powers) — Solo Mode "The Grand Tour: Wandering Celebrity & Diva Selfie" (14m, full 120 cards, zero extra components). Intact, non-eroding hex maze with zero player lives or damage: display 3 face-up Character Commissions + 1 tilted Patron\'s Taste card on a 30-card draw clock (32 on Casual). Escort a directional Celebrity Patron pawn whose arrow projects a straight occupied-hex Camera Sightline (empty gaps block the lens); entering a Commission-matching hex inside the beam banks +1 Point (distance 1 Portrait) or +2 Points (distance >=2 Grand Vista), plus +2 bonus Points if matching the Patron\'s Taste. Each end of turn (unless CHARM-rotated, COMMAND-moved, or held via Sanctuary), the Celebrity strolls 1 hex forward along its arrow (panning clockwise down an interior corridor at edges)—AND if the strolling Celebrity steps onto a hex matching an Open Commission before you photograph it, the impatient Diva snaps a selfie, discarding and replacing that Commission from the draw deck (spoiling Taste matches first!). Reach 14 points across a 3-rung ladder.',
    turn10PlayTraceVignette:
      'Turn 10 table snapshot: Score 10/14 pts, 11 cards left on the 30-card clock; Patron\'s Taste is "an avant-garde arsonist" [CREATIVITY + LUST], and a juicy +4-point CREATIVITY Commission sits open in the market—but the strolling Celebrity Patron at (0,0) is facing straight toward a CREATIVITY tile at (1,0) and will step onto it at turn\'s end to spoil that Commission with a Diva Selfie! You play a corridor hex at (2,0) to extend the East vista, use COMMAND ("move other") to march the Celebrity backward to (-1,0) away from (1,0), and step your Explorer onto (1,0) at distance 2 inside the East Camera Sightline to rescue and bank the +4 Grand Vista yourself (14/14 pts—victory)!',
  },
  {
    code: 'LL_PATRON_W4_P3_PANORAMA',
    kind: 'll_wave4',
    archetype: 'patron-tour',
    engineLabel: 'w4-patron/p3-panorama-notaste-t15-d30',
    summary:
      '1-6P satirical hex-maze card game (120 unique C(16,2) character cards, 16 powers) — Solo Mode "The Grand Tour: Panorama Corridors (Streamlined Zero-Persona Rules)" (15m, full 120 cards, zero extra components, zero Persona side cards). Intact, non-eroding hex maze with zero lives or damage: display 3 face-up Character Commissions on a 30-card draw clock alongside 1 strolling directional Patron pawn (1 hex forward along its arrow at end of turn, panning clockwise down an interior corridor at maze edges; verbatim CHARM rotates and locks its camera arrow, COMMAND marches it up to 5 steps). Pure Distance-Scaled Panorama Scoring (no Taste side card to cross-check): entering a Commission-matching hex along an unbroken straight line of occupied hexes in front of the Patron\'s arrow immediately banks Points equal to the exact hex distance along the Sightline from +1 up to +4 Points (1 / 2 / 3 / 4+ hexes away—empty gaps break the beam!). Reach 15 points across a 3-rung ladder.',
    turn10PlayTraceVignette:
      'Turn 10 table snapshot: Score 11/15 pts, 10 cards left on the 30-card clock, zero side-card modifiers—just your sprawling 18-card intact labyrinth and a 4-hex straight NW corridor you engineered from (2,-2) all the way to (-2,2). You fire CHARM to aim and lock the Patron\'s camera arrow NW from (2,-2) down that unbroken 4-card boulevard, then walk your Explorer onto the far (-2,2) STEALTH tile matching Open Commission 2 to snap a full 4-hex Panorama shot for +4 Points in one pure geometric play (15/15 pts)!',
  },
  {
    code: 'LL_SPOTLIGHT_W4_R3_GAPPAUSE',
    kind: 'll_wave4',
    archetype: 'usurpers-wake',
    engineLabel: 'w4-rival/r3-wake-gappause-t11-r6-d28',
    summary:
      '1-6P satirical hex-maze card game (120 unique C(16,2) character cards, 16 powers) — Solo Mode "Auditor\'s Spotlight: Moat-Pause Wake Collapse" (13m, full 120 cards, zero extra components). Race an on-maze Zero-BFS Clockwork Auditor across 3 face-up Contracts + 1 tilted Obsession card on a 28-card clock (zero lives/damage). Claiming a Contract inside the Auditor\'s straight occupied-hex Spotlight beam mid-move scores a +2 Spotlight Heist (+3 and stuns the Auditor if matching its Obsession), while ending your turn inside the beam gets a Contract confiscated—and Footprint Wake Collapse removes each claimed hex as soon as you step off it. Tactical Moat-Pause Rule: whenever the marching Auditor reaches an empty collapsed gap or board rim ahead of its arrow, instead of pivoting and stepping immediately, it pauses on its current hex and spends its entire move rotating clockwise down the next corridor—turning every collapsed hex you carve in front of the Auditor into a reliable 1-turn moat delay! Verbatim CHARM rotates/locks the arrow; COMMAND shoves the Auditor. Reach 11 points before 6 Rival steals.',
    turn10PlayTraceVignette:
      'Turn 10 table snapshot: Score 8/11 pts vs Auditor 4/6 steals, 11 clock cards left; the Auditor at (0,0) is aimed East down (1,0)->(2,0) where (2,0) would hand it a 5th Contract steal. You step onto bridge hex (1,0) inside the East Spotlight beam to heist an open LOGIC Contract (+2 pts -> 10/11 pts!), then step off onto (1,-1) so (1,0) collapses into an empty moat directly ahead of the Auditor\'s arrow: thanks to Moat-Pause, hitting that empty chasm stops the Auditor dead at (0,0) for the entire turn as it rotates clockwise instead of advancing toward (2,0)!',
  },
  {
    code: 'LL_ORBIT_W4_O3_TWINSIGHTLINE',
    kind: 'll_wave4',
    archetype: 'the-other-you',
    engineLabel: 'w4-orbit/o3-twinsightline-d30-l3',
    summary:
      '1-6P satirical hex-maze card game (120 unique C(16,2) character cards, 16 powers) — Solo Mode "The Other You: Twin Sightline & Eye Contact" (14m, full 120 cards, zero extra components, zero Persona side cards, zero hex-distance counting). Guide two directional Explorer pawns (each holding 1 active Goal card) across an intact growing hex maze on a 30-card draw clock (3 Shared Lives on Standard), freely choosing which Twin leads each turn (both move up to 5 steps; printed CHARM reorients your other Twin\'s arrow and COMMAND moves them 5 bonus steps verbatim). Sightline Resonance replaces both the Mentor card and 2-3 hex range counting: whenever a Twin enters a hex while standing on an unbroken straight line of occupied hexes illuminated by EITHER Twin\'s physical facing arrow (empty gaps block sightline), that step credits hits toward BOTH Twins\' Goals simultaneously—and Mutual Eye Contact (both Twins facing directly at each other along the same unbroken corridor!) awards +1 bonus Goal hit (max 1/turn). Bank 4 Goals per Twin (8 total).',
    turn10PlayTraceVignette:
      'Turn 10 table snapshot: 5/8 Goals banked, 11 cards left on the 30-card clock, 3 lives, zero side cards and zero step-distance counting—you simply read the two pawn arrows straight across the hex grid! Twin A stands at (-1,0) facing East down (-1,0)->(0,0)->(1,0)->(2,0); you move Twin B onto (2,0) and use CHARM to aim Twin B\'s arrow West straight back at Twin A—locking in Mutual Eye Contact along the unbroken East-West corridor so B\'s entry simultaneously double-credits both Twins\' Goals AND triggers +1 Eye-Contact bonus hit to bank two Goals in one turn!',
  },
  {
    code: 'LL_ORBIT_W4_O2_CROSSTWIN',
    kind: 'll_wave4',
    archetype: 'the-other-you',
    engineLabel: 'w4-orbit/o2-crosstwin-nomentor-d30-l3',
    summary:
      '1-6P satirical hex-maze card game (120 unique C(16,2) character cards, 16 powers) — Solo Mode "The Other You: Cross-Twin Goal Resonance" (13m, full 120 cards, zero extra components, zero extra Mentor side cards). Guide two Explorer pawns (each holding 1 active face-up Goal card) across an intact growing hex maze on a 30-card draw clock (3 Shared Lives), freely choosing Lead Twin each turn (both move up to 5 steps; verbatim CHARM reorients your other Twin and COMMAND moves them 5 bonus steps). Keeping the Twins 2 to 3 hexes apart (Harmonic Orbit) lets either Twin\'s movement score shared hits on BOTH active Goals—and instead of an extra Mentor side card, triggering a printed card Power that matches your OTHER Twin\'s active Goal card while in Harmonic Orbit immediately scores +1 bonus Goal hit (max 1/turn), refreshing your combo affinities every time a Goal is banked! Bank 4 Goals per Twin (8 total).',
  },
  {
    code: 'LL_ORBIT_W4_O4_ZERODEATH',
    kind: 'll_wave4',
    archetype: 'the-other-you',
    engineLabel: 'w4-orbit/o4-zerodeath-burn2-swap-d32',
    summary:
      '1-6P satirical hex-maze card game (120 unique C(16,2) character cards, 16 powers) — Solo Mode "The Other You: Zero-Death Goal-Swap Orbit" (13m, full 120 cards, zero extra components, zero Lives counter, zero side cards). Guide two Explorer pawns (each holding 1 active Goal card) across an intact growing hex maze against a single 32-card draw clock (zero player death!). Freely choose Lead Twin each turn (5 steps each; verbatim CHARM/COMMAND); standing 2 to 3 hexes apart in Harmonic Orbit shares both Twins\' Goals, bumping the two Twins onto the same hex playfully swaps their two active Goal cards instead of costing a life, and lingering 2 turns on the same hex discards 2 clock cards. Bank 4 Goals per Twin (8 total) before the draw deck runs out.',
  },
  {
    code: 'LL_WILDCARD_W4_WATCHMAN_HEIST',
    kind: 'll_wave4',
    archetype: 'no-honor-among-thieves',
    engineLabel: 'w4-heist/watchman-intact-t12-d28',
    summary:
      '1-6P satirical hex-maze card game (120 unique C(16,2) character cards, 16 powers) — Solo Mode "Double-Cross Heist: Watchman Spotlight" (13m, full 120 cards, zero extra components, zero Lives or Persona cards). Start your Thief pawn at central Escape Hatch (0,0) opposite a Zero-BFS Clockwork Watchman pawn with 3 face-up Vault cards on an intact growing hex maze (28-card draw clock). Push-Your-Luck Satchel: entering a hex matching an open Vault card stashes that card into your carried Satchel (max 1/turn)—but if a newly stashed card shares ANY of its 2 printed Powers with a card already in your Satchel, you Bust (discarding your Satchel)! Return to (0,0) (or Void-leap back to (0,0)) to cash out 1 / 2 / 3+ Satchel cards for +1 / +3 / +6 triangular Points. Watchman Spotlight: each end of turn, if you end inside the Watchman\'s straight occupied-hex Spotlight beam while carrying loot, the Watchman confiscates your Satchel; otherwise it marches 1 hex forward along its arrow (panning clockwise at edges; manipulable via verbatim CHARM and COMMAND). Bank 12 points before the deck expires.',
    turn10PlayTraceVignette:
      'Turn 10 table snapshot: 6/12 banked pts, 10 cards left on the 28-card clock, and your Thief already carries 2 disjoint cards in your Satchel ([LOGIC + FAITH] and [BRAWN + WIT]—worth +3 pts right now, or +6 pts to win instantly if you dare grab a 3rd disjoint card without getting caught!). Open Vault 1 is [STEALTH + GREED] (0 overlapping powers—safe from Bust!) sitting on hex (1,0) right inside the Clockwork Watchman\'s Spotlight beam: you use steps 1-2 to dart onto (1,0) and stash that 3rd card, then fire STEALTH ("take shortcut") to hop across an acute corner straight onto Escape Hatch (0,0) outside the beam—cashing out all 3 Satchel cards for +6 triangular points (12/12 pts—heist complete)!',
  },
  {
    code: 'LL_WILDCARD_W4_SLEEPWALKER',
    kind: 'll_wave4',
    archetype: 'patron-tour',
    engineLabel: 'w4-sleepwalk/lantern-t11-d30',
    summary:
      '1-6P satirical hex-maze card game (120 unique C(16,2) character cards, 16 powers) — Solo Mode "Sleepwalker\'s Lantern: Inverted Sightline Escort" (15m, full 120 cards, zero extra components, zero Lives or Persona cards). Intact non-eroding hex maze with 3 face-up Commissions on a 30-card draw clock and 2 directional pawns (your Lantern-Bearer Explorer + a wandering Clockwork Sleepwalker). Inverted Sightline: YOUR Explorer\'s physical facing arrow casts the unbroken straight occupied-hex Lantern beam across the maze (blocked by empty gaps)! Each end of turn, the Sleepwalker strolls 1 occupied hex forward along its arrow (panning clockwise down an interior corridor at edges)—or is directly steered on your turn using printed CHARM ("reorient other") and COMMAND ("move other"); whenever the Sleepwalker lands on a Commission-matching hex illuminated inside YOUR Lantern beam, you bank +1 Point (distance 1) or +2 Points (distance >=2). Reach 11 points before the deck runs out.',
  },

  // === WAVE-4.5 STACKED CHAMPIONS (100% RUST-VERIFIED IN SOLO-WAVE45.SQLITE, ZERO TELEMETRY) ===
  {
    code: 'LL_SHADOW_W45_S3_CW_RECENTER',
    kind: 'll_wave45',
    archetype: 'shadow-hunt',
    engineLabel: 'w45-shadow/s3-recenter-t10-d30-l3',
    summary:
      '1-6P satirical hex-maze card game (120 unique C(16,2) character cards, 16 powers) — Solo Mode "Shadow Hunt: Single-Grammar Gaze Dare (Zero-BFS Clockwise Step)" (12m, full 120 cards, zero extra components, zero Persona side cards). Display 3 face-up Open Goals on an intact growing hex maze (30-card draw clock, 4/3/2 Torches across 3 difficulty rungs) opposite 1 directional Hunter pawn. Zero-BFS Clockwise Pursuit (zero shortest-path counting, zero Stalker card, zero Loud table): at the end of every turn (unless stunned or already moved by COMMAND), the Hunter steps onto the adjacent occupied hex closest in straight table hex-distance to you, breaking ties first clockwise from its physical facing arrow! One Unified Sightline Rule: the Hunter\'s arrow projects a straight occupied-hex Gaze beam (empty table gaps block sight); banking an Open Goal WHILE standing inside an unstunned Hunter\'s Gaze beam mid-move scores +2 Points (Gaze Dare!), whereas ENDING your turn inside the Gaze beam or on the Hunter\'s hex costs 1 Torch and stuns the Hunter for 1 turn (zero card burn!). Verbatim CHARM rotates the Hunter\'s Gaze arrow and COMMAND pushes the Hunter. Reach 10 points on Standard (11 on Expert).',
    turn10PlayTraceVignette:
      'Turn 10 table snapshot: Score 8/10 pts, 2 of 3 Torches lit, 14 cards left on the 30-card clock; the Hunter stands at (-1,1) aiming its Gaze arrow NE across (0,0)->(1,-1), where (0,0) finishes Open Goal 2. Because Hunter pursuit is pure straight table hex-distance with a clockwise-from-arrow tie-break (zero path-counting!), you know the instant move: sprint INTO the NE Gaze beam at (0,0) on step 2 to bank Open Goal 2 for a +2 Gaze Dare (10/10 pts—victory!), or duck SE onto (1,0) behind an empty table gap where the clockwise tie-break predictably pulls the Hunter onto (0,1) out of sight!',
  },
  {
    code: 'LL_SHADOW_W45_S3_S2_STACK',
    kind: 'll_wave45',
    archetype: 'shadow-hunt',
    engineLabel: 'w45-shadow/s3-s2-1entry-t13-d28-l3',
    summary:
      '1-6P satirical hex-maze card game (120 unique C(16,2) character cards, 16 powers) — Solo Mode "Shadow Hunt: Instant One-Visit Gaze Dare" (13m, full 120 cards, zero extra components, zero Persona side cards, zero partial-hit tracking). Display 3 face-up Open Goals on an intact growing hex maze (28-card clock, 4/3/2 Torches) opposite 1 directional Hunter pawn that steps 1 adjacent occupied hex closer in straight table hex-distance each end of turn (ties broken first clockwise from its facing arrow; unless stunned or moved by COMMAND). Instant One-Visit Goals + Single-Grammar Gaze Dare: entering a hex matching an Open Goal banks it IMMEDIATELY in a single visit (+1 Point outside the Gaze, or +2 Gaze-Dare Points if banked while standing inside an unstunned Hunter\'s straight gap-blocked Gaze beam mid-move; max 1 Goal banked/turn, zero 1-of-2 partial ticks across the 3 Goals!), whereas ending your turn inside the Gaze beam or on the Hunter\'s hex costs 1 Torch + 1-turn stun (zero card burn). Verbatim CHARM rotates the Gaze arrow; COMMAND pushes the Hunter. Reach 13 points before deck empty.',
    turn10PlayTraceVignette:
      'Turn 10 table snapshot: Score 9/13 pts, 2 Torches lit, 11 cards left on the 28-card clock; zero Stalker lookup tables and zero partial-hit memory counters on the 3 Open Goals—every Goal banks cleanly on contact. The Hunter at (0,1) projects a North Gaze beam across (0,0)->(0,-1); you place "a charming cult leader" [CHARM + FAITH] at (1,-1), dart through (0,0) inside the North Gaze beam on step 2 to one-shot bank an open FAITH Goal for +2 Gaze-Dare points (11/13 pts!), then finish on (1,-1) outside the beam!',
  },
  {
    code: 'LL_PATRON_W45_PANORAMA_DIVA_NOTASTE',
    kind: 'll_wave45',
    archetype: 'patron-tour',
    engineLabel: 'w45-patron/r2-panorama-diva-notaste-t15-d30',
    summary:
      '1-6P satirical hex-maze card game (120 unique C(16,2) character cards, 16 powers) — Solo Mode "The Grand Tour: Panorama Corridors & Diva Selfie (Zero-Persona Ladder)" (15m, full 120 cards, zero extra components, zero Persona side cards). Intact, non-eroding hex maze with zero player lives or damage: display 3 face-up Character Commissions on a 30-card draw clock alongside 1 strolling directional Celebrity Patron pawn. Distance-Scaled Panorama Scoring: entering a Commission-matching hex along an unbroken straight line of occupied hexes in front of the Patron\'s camera arrow banks Points equal to exact hex distance along the Sightline from +1 up to +4 Points (1 / 2 / 3 / 4+ hexes away—empty table gaps break the beam!). 3-Rung Tour Ladder: Rung 1 Casual (13 pts, 32-card clock, Peaceful Panorama—zero Diva spoiling); on Rung 2 Standard (15 pts, 30 cards) and Rung 3 Virtuoso (16 pts, 30 cards), Diva Selfie turns ON: each end of turn as the Celebrity strolls 1 hex forward along its arrow (panning clockwise at edges unless CHARM-rotated, COMMAND-moved, or Sanctuary-held), if she steps onto a hex matching an Open Commission before you shoot it, she snaps a selfie and discards/replaces that Commission! Verbatim CHARM pans & locks the arrow; COMMAND escorts the Patron up to 5 steps.',
    turn10PlayTraceVignette:
      'Turn 10 table snapshot (Standard Rung 2): Score 11/15 pts, 11 cards left on the 30-card clock, zero side-card modifiers—just pure corridor geometry and a dramatic race for your 4-hex East boulevard (0,0)->(1,0)->(2,0)->(3,0)->(4,0)! The strolling Celebrity Patron at (0,0) faces East and is 1 step away from walking onto BRAWN tile (1,0) to spoil Open Commission 1 with a Diva Selfie—so you extend (4,0) with a matching BRAWN hex, sprint your Explorer onto (4,0) at distance 4 inside the East Camera Sightline to rescue Commission 1 for a +4 Panorama shot (15/15 pts—tour triumph)!',
  },
  {
    code: 'LL_PATRON_W45_PANORAMA_DIVA_TASTE1',
    kind: 'll_wave45',
    archetype: 'patron-tour',
    engineLabel: 'w45-patron/alt-panorama-diva-taste1-t16-d30',
    summary:
      '1-6P satirical hex-maze card game (120 unique C(16,2) character cards, 16 powers) — Solo Mode "The Grand Tour: Panorama Corridors, Diva Selfie & Subtle +1 Taste" (15m, full 120 cards, zero extra components). Intact, non-eroding hex maze with zero player lives or damage: display 3 face-up Character Commissions plus 1 tilted Patron\'s Taste character card (120 satirical celebrities) on a 30-card draw clock alongside 1 strolling directional Celebrity Patron pawn. Distance-Scaled Panorama + Subtle +1 Taste: entering a Commission-matching hex along an unbroken straight line of occupied hexes in front of the Patron\'s arrow banks +1 to +4 Panorama Points equal to exact hex distance (1..4+ hexes; empty gaps block sight), plus +1 bonus Point if the Commission shares either power with today\'s Patron\'s Taste (so satirical persona flavor rewards thematic framing without overpowering 3-4 hex vistas!). Each end of turn (unless CHARM-rotated, COMMAND-moved, or Sanctuary-held), the Celebrity strolls 1 hex forward along its arrow (panning clockwise at edges), and on Standard/Virtuoso snaps a Diva Selfie that discards and replaces an Open Commission (spoiling Taste matches first!) if she steps onto a matching hex before you shoot it. Reach 16 points on Standard.',
    turn10PlayTraceVignette:
      'Turn 10 table snapshot: Score 11/16 pts, 12 cards left on the 30-card clock; Patron\'s Taste is "an avant-garde arsonist" [CREATIVITY + LUST] (+1 subtle Taste bonus). You engineered a 4-hex straight SE gallery from (0,0) to (0,4), but the strolling Arsonist Patron at (0,0) is about to step onto a LUST hex at (0,1) and Diva-Selfie spoil your open LUST Commission! You fire CHARM to lock the Patron\'s camera arrow SE at (0,0) and glide onto (0,4) to capture a 4-hex Panorama (+4 pts) plus the Arsonist\'s +1 LUST Taste bonus (+5 pts total -> 16/16 pts)!',
  },
  {
    code: 'LL_SPOTLIGHT_W45_MOAT_R4',
    kind: 'll_wave45',
    archetype: 'usurpers-wake',
    engineLabel: 'w45-rival/r3-moatpause-t12-r4-d30',
    summary:
      '1-6P satirical hex-maze card game (120 unique C(16,2) character cards, 16 powers) — Solo Mode "Auditor\'s Spotlight: Moat-Pause Race Ladder" (14m, full 120 cards, zero extra components). Race an on-maze Zero-BFS Clockwork Auditor pawn across 3 face-up Contracts + 1 tilted satirical Auditor Obsession card on a 30-card draw clock (zero lives/damage). Claiming a Contract inside the Auditor\'s straight occupied-hex Spotlight beam mid-move scores a +2 Spotlight Heist (+3 and stuns the Auditor for 1 turn if matching its Obsession), whereas ending your turn inside the beam gets 1 Contract confiscated. Unified 3-Rung Spotlight Ladder: Rung 1 Casual (Intact Maze, 11 pts before 6 steals, 32-card clock—zero tile collapse for relaxed onboarding); Rung 2 Standard (12 pts before 5 steals, 30 cards) and Rung 3 Cutthroat (12 pts before 4 steals, 30 cards) activate Footprint Wake Collapse + Moat-Pause: each claimed hex collapses out of the maze when you step off it, and whenever the marching Auditor faces an empty collapsed gap or board rim ahead of its arrow, it pauses on its current hex and spends its entire move rotating clockwise down the next corridor! Verbatim CHARM rotates/locks the arrow; COMMAND shoves the Auditor.',
    turn10PlayTraceVignette:
      'Turn 10 table snapshot (Cutthroat 12-vs-4 Race): Score 9/12 pts vs Auditor 3/4 steals—one more Auditor steal loses the game! The Auditor at (0,0) faces East down (1,0)->(2,0) toward a COMMAND Contract at (2,0), while its Obsession is "the hallball team captain" [BRAWN + COMMAND]. You dart INTO the East Spotlight beam onto bridge hex (1,0) mid-move to heist the BRAWN/COMMAND Contract (+3 Obsession Heist -> 12/12 pts AND stunning the Auditor!), or on an ordinary +2 claim step off (1,0) onto (1,-1) so (1,0) collapses into a Moat-Pause chasm that freezes the Auditor at (0,0) while rotating away from its 4th steal!',
  },
  {
    code: 'LL_ORBIT_W45_O3_L5S3',
    kind: 'll_wave45',
    archetype: 'the-other-you',
    engineLabel: 'w45-orbit/o3-lead5-shadow3-d32-l3',
    summary:
      '1-6P satirical hex-maze card game (120 unique C(16,2) character cards, 16 powers) — Solo Mode "The Other You: Twin Sightline & 5-Lead / 3-Follow Choreography" (14m, full 120 cards, zero extra components, zero Persona side cards, zero hex-distance counting). Guide two directional Explorer pawns (each holding 1 active Goal card) across an intact growing hex maze on a 32-card draw clock (4/3/2 Shared Lives across 3 rungs). Crisp Asymmetric Stride: each turn you freely choose which Twin acts as Lead (moves up to 5 steps) while your other Twin acts as Follow (moves up to 3 steps—cutting twin movement branching while printed CHARM reorients your other Twin\'s arrow and COMMAND slingshots them 5 bonus steps verbatim!). Sightline Resonance & Mutual Eye Contact: whenever a Twin enters a hex illuminated along an unbroken straight line of occupied hexes by EITHER Twin\'s physical facing arrow (empty table gaps block sightline), that step credits hits toward BOTH Twins\' Goals simultaneously—and Mutual Eye Contact (both Twins facing directly at each other down the same unbroken corridor!) awards +1 bonus Goal hit (max 1/turn). Bank 4 Goals per Twin (8 total).',
    turn10PlayTraceVignette:
      'Turn 10 table snapshot: 6/8 Goals banked, 13 cards left on the 32-card clock, 2 lives; zero side cards, zero distance counting, and crisp 5-Lead / 3-Follow pacing instead of two sprawling 5-step searches. You designate Twin A as 5-step Lead to sweep around the northern bend onto (-1,0) facing East, then spend Twin B\'s snappy 3-step Follow stride sliding onto (2,0) and firing CHARM to aim B\'s arrow West straight back at A—locking Mutual Eye Contact across (-1,0)..(2,0) to double-credit both Goals and trigger +1 Eye-Contact bonus hit in one clean turn!',
  },
  {
    code: 'LL_ORBIT_W45_O3_ZERODEATH',
    kind: 'll_wave45',
    archetype: 'the-other-you',
    engineLabel: 'w45-orbit/o3-zerodeath-burn2-d28',
    summary:
      '1-6P satirical hex-maze card game (120 unique C(16,2) character cards, 16 powers) — Solo Mode "The Other You: Zero-Death Twin Sightline & Goal-Swap" (13m, full 120 cards, zero extra components, zero Lives counter, zero Persona side cards, zero distance counting). Guide two directional Explorer pawns (each holding 1 active Goal card) across an intact growing hex maze against a single 28-card draw clock (zero player elimination!). Each turn choose one Twin as 5-step Lead and the other as 3-step Follow (verbatim CHARM rotates your other Twin\'s arrow; COMMAND slingshots them 5 bonus steps). Entering any hex along an unbroken straight occupied-hex corridor illuminated by either Twin\'s facing arrow double-credits BOTH Twins\' Goals (plus +1 bonus hit on Mutual Eye Contact when both arrows face each other down the corridor!); bumping both Twins onto the same hex playfully swaps their two active Goal cards instead of costing a life, and lingering 2 turns on the same hex discards 2 clock cards. Bank 4 Goals per Twin (8 total) before the clock runs out.',
    turn10PlayTraceVignette:
      'Turn 10 table snapshot: 5/8 Goals banked, 10 cards left on the 28-card clock, zero life tokens to track. Twin A stands near a cluster of GREED tiles while Twin B holds the [GREED + WIT] Goal: you use Twin A\'s 5-step Lead to bump right onto Twin B\'s hex—playfully swapping their active Goal cards with zero life penalty!—then use Twin B\'s 3-step Follow to step down the corridor facing back toward Twin A for Mutual Eye Contact so next turn\'s GREED sweep banks both Goals!',
  },

  // === WAVE-5 ZERO-LOOKUP NEMESIS & RE-CENTERED CHAMPIONS (100% RUST-VERIFIED IN SOLO-WAVE5.SQLITE, ZERO TELEMETRY) ===
  {
    code: 'LL_SHADOW_W5_S5_STALKER_STUN_2E',
    kind: 'll_wave5',
    archetype: 'shadow-hunt',
    engineLabel: 'w5-shadow/s5-stalker-stun-2entry-t11-d30-l3',
    summary:
      '1-6P satirical hex-maze card game (120 unique C(16,2) character cards, 16 powers) — Solo Mode "Shadow Hunt: Gaze Dare & Stalker Outwit" (13m, full 120 cards, zero extra components). Display 3 face-up Open Goals on an intact growing hex maze (30-card draw clock, 4/3/2 Torches across 3 rungs) opposite 1 directional Hunter pawn that steps 1 occupied hex along the shortest path toward you at the end of every turn, breaking ties clockwise from its front (unless stunned or moved by COMMAND). One Unified Sightline Rule: the Hunter\'s arrow projects a straight occupied-hex Gaze beam (empty table gaps block sight!); banking an Open Goal WHILE standing inside an unstunned Hunter\'s Gaze beam mid-move scores +2 Points (Gaze Dare!), whereas ENDING your turn inside the Gaze beam or on the Hunter\'s hex costs 1 Torch and stuns the Hunter for 1 turn (zero card burn!). Progressive 3-Rung Ladder: Rung 1 Casual (4 Torches, 10 pts, 30 cards) plays pure Gaze Dare with no side card; on Rung 2 Standard (3 Torches, 11 pts, 30 cards) and Rung 3 Merciless, flip 1 unused satirical character card as today\'s Stalker (120 unique adversaries, zero per-turn Loud power lookup—checked ONLY when you bank a Goal: banking an Open Goal that shares either printed power with today\'s Stalker stuns the Hunter in place for 1 turn!). Verbatim CHARM rotates the Hunter\'s arrow; COMMAND pushes the Hunter.',
    turn10PlayTraceVignette:
      'Turn 10 table snapshot (Standard Rung 2): Score 9/11 pts, 2 of 3 Torches lit, 14 cards left on the 30-card clock; today\'s Stalker is "a caffeinated conspiracy theorist" [GUSTO + CURIOSITY]—giving zero per-turn Loud icons to police, just a juicy stun payoff whenever you bank a GUSTO or CURIOSITY Goal! The Hunter at (-1,1) projects a NE Gaze beam across (0,0)->(1,-1); you sprint INTO the NE Gaze beam onto (0,0) mid-move to finish Open Goal 2 ("the housewife-turned-alchemist" [CURIOSITY + KNOW-HOW]) for a +2 Gaze Dare (11/11 pts—victory, or stunning the Conspiracy Theorist dead in his tracks because you solved his CURIOSITY obsession)!',
  },
  {
    code: 'LL_SHADOW_W5_S5_STALKER_STUN_1E',
    kind: 'll_wave5',
    archetype: 'shadow-hunt',
    engineLabel: 'w55-shadow/s5-stalker-stun-1entry-t11-d30-l3',
    summary:
      '1-6P satirical hex-maze card game (120 unique C(16,2) character cards, 16 powers) — Solo Mode "Shadow Hunt: Instant One-Visit Gaze Dare & Stalker Outwit" (12m, full 120 cards, zero extra components, zero partial-hit counters). Display 3 face-up Open Goals on an intact growing hex maze (30-card draw clock, 4/3/2 Torches across 3 rungs) opposite 1 directional Hunter pawn that steps 1 occupied hex toward you each end of turn, breaking ties clockwise from its front (unless stunned or moved by COMMAND). Instant One-Visit Goals + Single-Grammar Gaze Dare: entering a hex matching an Open Goal banks it IMMEDIATELY in a single visit (+1 Point outside the Gaze, or +2 Gaze-Dare Points if banked while standing inside an unstunned Hunter\'s straight gap-blocked Gaze beam mid-move; max 1 Goal banked/turn, zero 1-of-2 partial ticks!), whereas ending your turn inside the beam or on the Hunter\'s hex costs 1 Torch + 1-turn stun (zero card burn). Rung 1 Casual (4 Torches, 10 pts) plays with no side card; on Rungs 2-3 (3/2 Torches, 10 pts, 30 cards), flip 1 satirical Stalker character card at setup (zero per-turn lookup—checked ONLY when banking: banking any Open Goal sharing a power with today\'s Stalker stuns the Hunter for 1 turn!). Verbatim CHARM rotates the Gaze arrow; COMMAND pushes the Hunter.',
    turn10PlayTraceVignette:
      'Turn 10 table snapshot: Score 8/10 pts, 2 Torches lit, 14 cards left on the 30-card clock; zero partial-hit counters on the 3 Open Goals and zero per-turn Loud checks—today\'s Stalker is "Minotaur Jackson" [CHARM + GUSTO]. You place a hex at (1,-1) leaving (0,-1) empty as a sight-blocking gap, dart through (0,0) inside the Hunter\'s Gaze beam on step 2 to one-visit bank an open GUSTO Goal for +2 Gaze-Dare points (10/10 pts!) while simultaneously stunning Minotaur Jackson for matching his GUSTO flair!',
  },
  {
    code: 'LL_SHADOW_W5_S3_S2_RECENTER_T9',
    kind: 'll_wave5',
    archetype: 'shadow-hunt',
    engineLabel: 'w5-shadow/s3-s2-1entry-t9-d30-l3',
    summary:
      '1-6P satirical hex-maze card game (120 unique C(16,2) character cards, 16 powers) — Solo Mode "Shadow Hunt: Instant One-Visit Gaze Dare (Streamlined 9-Goal Clock)" (12m, full 120 cards, zero extra components, zero side cards, zero partial-hit tracking). Display 3 face-up Open Goals on an intact growing hex maze (roomy 30-card draw clock, 4/3/2 Torches across 3 rungs) opposite 1 directional Hunter pawn that steps 1 occupied hex toward you each end of turn, breaking ties clockwise from its front (unless stunned or moved by COMMAND). Instant One-Visit Goals + Single-Grammar Gaze Dare: entering a hex matching an Open Goal banks it IMMEDIATELY in a single visit (+1 Point outside the Gaze, or +2 Gaze-Dare Points if banked while standing inside an unstunned Hunter\'s straight gap-blocked Gaze beam mid-move; max 1 Goal/turn), while ending your turn inside the beam or on the Hunter\'s hex costs 1 Torch + 1-turn stun (zero card burn). Verbatim CHARM rotates the Gaze arrow and COMMAND pushes the Hunter. Reach 9 points on Standard (10 on Expert) before the 30-card clock runs out.',
    turn10PlayTraceVignette:
      'Turn 10 table snapshot: Score 7/9 pts, 2 Torches lit, 15 cards still left on the roomy 30-card clock; zero side cards and zero partial-hit counters—every Goal banks cleanly on contact. The Hunter at (0,1) projects a North Gaze beam across (0,0)->(0,-1); you step onto (0,0) inside the beam mid-move to one-shot bank an open FAITH Goal for +2 Gaze-Dare points (9/9 pts—clean victory!), using your remaining steps to slip behind an empty table gap!',
  },
  {
    code: 'LL_PATRON_W5_PROGRESSIVE_TASTE1_T14',
    kind: 'll_wave5',
    archetype: 'patron-tour',
    engineLabel: 'w5-patron/r2-panorama-diva-taste1-t14-d30',
    summary:
      '1-6P satirical hex-maze card game (120 unique C(16,2) character cards, 16 powers) — Solo Mode "The Grand Tour: Panorama Corridors & Celebrity Connoisseur Ladder" (15m, full 120 cards, zero extra components). Intact, non-eroding hex maze with zero player lives or damage: display 3 face-up Character Commissions alongside 1 strolling directional Celebrity Patron pawn. Distance-Scaled Panorama Scoring: entering a Commission-matching hex along an unbroken straight line of occupied hexes in front of the Patron\'s camera arrow banks +1 to +4 Panorama Points equal to exact hex distance (1 / 2 / 3 / 4+ hexes away—empty table gaps block the lens!). Progressive 3-Rung Tour Ladder: Rung 1 Casual (13 pts, 32-card clock) is Peaceful Panorama—no Diva spoiling and no side card, pure relaxed corridor building; Rung 2 Standard (14 pts, 30 cards) and Rung 3 Virtuoso (15 pts, 30 cards) turn on Diva Selfie (as the Celebrity strolls 1 hex forward along her arrow each end of turn, panning clockwise at edges, if she steps onto a hex matching an Open Commission before you shoot it, she snaps a selfie and replaces that Commission!) plus 1 tilted satirical Patron\'s Taste card (120 celebrities) awarding a subtle +1 bonus Point on matching Commissions! Verbatim CHARM pans & locks the arrow; COMMAND escorts the Patron up to 5 steps.',
    turn10PlayTraceVignette:
      'Turn 10 table snapshot (Standard Rung 2): Score 10/14 pts, 13 cards left on the 30-card clock; casual nights start on Rung 1 Peaceful Panorama, while tonight on Standard you\'re escorting "an avant-garde arsonist" [CREATIVITY + LUST] (+1 subtle Taste bonus). The strolling Arsonist at (0,0) faces SE down your 3-hex gallery (0,1)->(0,2)->(0,3) and is 1 step from Diva-Selfie spoiling your open LUST Commission at (0,1)—so you fire CHARM to lock her camera arrow SE at (0,0) and glide onto (0,3) for a 3-hex Panorama (+3 pts) plus her +1 LUST Taste bonus (+4 pts -> 14/14 pts)!',
  },
  {
    code: 'LL_PATRON_W5_PANORAMA_DIVA_NOTASTE_T13',
    kind: 'll_wave5',
    archetype: 'patron-tour',
    engineLabel: 'w5-patron/r2-panorama-diva-notaste-t13-d30',
    summary:
      '1-6P satirical hex-maze card game (120 unique C(16,2) character cards, 16 powers) — Solo Mode "The Grand Tour: Panorama Corridors & Diva Selfie (Tuned 13-Pt Zero-Persona Ladder)" (15m, full 120 cards, zero extra components, zero Persona side cards). Intact, non-eroding hex maze with zero player lives or damage: display 3 face-up Character Commissions on a 30-card draw clock alongside 1 strolling directional Celebrity Patron pawn. Distance-Scaled Panorama Scoring: entering a Commission-matching hex along an unbroken straight line of occupied hexes in front of the Patron\'s camera arrow banks +1 to +4 Panorama Points equal to exact hex distance (1 / 2 / 3 / 4+ hexes—empty table gaps break the beam!). 3-Rung Tour Ladder: Rung 1 Casual (13 pts, 32-card clock, Peaceful Panorama—zero Diva spoiling); Rung 2 Standard (13 pts, 30 cards) and Rung 3 Virtuoso (14 pts, 30 cards) turn on Diva Selfie: each end of turn as the Celebrity strolls 1 hex forward along her arrow (panning clockwise at edges unless CHARM-rotated, COMMAND-moved, or Sanctuary-held), stepping onto a hex matching an Open Commission spoils and replaces that Commission! Verbatim CHARM pans & locks the arrow; COMMAND escorts the Patron.',
    turn10PlayTraceVignette:
      'Turn 10 table snapshot (Standard Rung 2): Score 9/13 pts, 12 cards left on the 30-card clock, zero side-card modifiers—just crisp 13-point corridor pacing across your 4-hex East boulevard (0,0)..(4,0). With the Celebrity at (0,0) facing East one step from Diva-Selfie spoiling Open Commission 1 on (1,0), you extend (4,0) with a matching BRAWN hex and walk your Explorer onto (4,0) at distance 4 inside the East Sightline to bank a +4 Panorama shot (13/13 pts)!',
  },
  {
    code: 'LL_SPOTLIGHT_W5_R4_BURN2',
    kind: 'll_wave5',
    archetype: 'usurpers-wake',
    engineLabel: 'w5-rival/r4-moatpause-burn2-t12-r4-d30',
    summary:
      '1-6P satirical hex-maze card game (120 unique C(16,2) character cards, 16 powers) — Solo Mode "Auditor\'s Spotlight: Moat-Pause & Crisp Anti-Stall Clock" (14m, full 120 cards, zero extra components). Race an on-maze Zero-BFS Clockwork Auditor pawn across 3 face-up Contracts + 1 tilted satirical Auditor Obsession card on a 30-card draw clock (zero lives/damage; lingering in place 2 consecutive turns burns 2 clock cards so outward maze expansion always beats stalling!). Claiming a Contract inside the Auditor\'s straight occupied-hex Spotlight beam mid-move scores a +2 Spotlight Heist (+3 and stuns the Auditor for 1 turn if matching its Obsession—zero per-turn lookup, checked only on claim!), whereas ending your turn inside the beam gets 1 Contract confiscated. Unified 3-Rung Spotlight Ladder: Rung 1 Casual (Intact Maze, 11 pts before 6 steals, 32-card clock—zero tile collapse for relaxed onboarding); Rung 2 Standard (12 pts before 5 steals, 30 cards) and Rung 3 Cutthroat (12 pts before 4 steals, 30 cards) activate Footprint Wake Collapse + Moat-Pause, where each claimed hex collapses when you step off it and any empty gap or rim ahead of the marching Auditor pauses it for a full turn to rotate clockwise! Verbatim CHARM rotates/locks the arrow; COMMAND shoves the Auditor.',
    turn10PlayTraceVignette:
      'Turn 10 table snapshot (Standard 12-vs-5 / Cutthroat 12-vs-4): Score 9/12 pts vs Auditor 3 steals, 13 cards left on the 30-card clock; Auditor Obsession is "the hallball team captain" [BRAWN + COMMAND]. Rather than lingering in place and burning clock cards, you expand outward onto bridge hex (1,0) right inside the Auditor\'s East Spotlight beam to heist the COMMAND Contract (+3 Obsession Heist -> 12/12 pts AND stunning the Auditor!), or step off (1,0) so it collapses into a Moat-Pause chasm that freezes the Auditor for a full rotation turn!',
  },
  {
    code: 'LL_ORBIT_W5_O5_MUSE_LIVES',
    kind: 'll_wave5',
    archetype: 'the-other-you',
    engineLabel: 'w5-orbit/o5-muse-lives-53-d32-l3',
    summary:
      '1-6P satirical hex-maze card game (120 unique C(16,2) character cards, 16 powers) — Solo Mode "The Other You: Twin Sightline & Bank-Time Muse" (14m, full 120 cards, zero extra components, zero hex-distance counting). Guide two directional Explorer pawns (each holding 1 active Goal card) across an intact growing hex maze on a roomy 32-card draw clock (4/3/2 Shared Lives across 3 rungs). Crisp 5-Lead / 3-Follow Stride: each turn freely choose which Twin leads (up to 5 steps) while your other Twin follows (up to 3 steps; printed CHARM rotates your other Twin\'s arrow and COMMAND slingshots them 5 bonus steps verbatim). Sightline Resonance & Mutual Eye Contact: entering a hex illuminated along an unbroken straight line of occupied hexes by either Twin\'s facing arrow credits hits toward BOTH Twins\' Goals simultaneously (empty gaps block sight), plus +1 bonus hit on Mutual Eye Contact! Progressive Muse Hook: Rung 1 Casual (4 Lives, 34 cards) plays with no side card; on Rungs 2-3 (3/2 Lives, 32 cards), flip 1 satirical Twin Muse character card at setup (zero per-turn lookup—checked ONLY when a Twin banks a Goal: banking a Goal that shares either printed power with today\'s Muse immediately awards +1 bonus hit onto your OTHER Twin\'s active Goal!). Bank 4 Goals per Twin (8 total).',
    turn10PlayTraceVignette:
      'Turn 10 table snapshot (Standard Rung 2): 6/8 Goals banked, 13 cards left on the 32-card clock, 3 lives; today\'s Twin Muse is "an optimistic omniversalist" [CREATIVITY + PHILOSOPHY]—zero per-turn icon policing, checked only when a Goal banks! Twin A takes the 5-step Lead onto (-1,0) facing East while Twin B takes the snappy 3-step Follow onto (2,0) facing West for Mutual Eye Contact: banking Twin A\'s PHILOSOPHY Goal triggers the Omniversalist Muse to immediately gift +1 bonus hit onto Twin B\'s fresh Goal, setting up a 2-Goal cascade!',
  },
  {
    code: 'LL_ORBIT_W5_ZERODEATH_D32',
    kind: 'll_wave5',
    archetype: 'the-other-you',
    engineLabel: 'w5-orbit/r2-zerodeath-53-burn2-d32',
    summary:
      '1-6P satirical hex-maze card game (120 unique C(16,2) character cards, 16 powers) — Solo Mode "The Other You: Zero-Death Twin Sightline & Goal-Swap (Roomy 34/32-Card Ladder)" (14m, full 120 cards, zero extra components, zero Lives counter, zero side cards, zero distance counting). Guide two directional Explorer pawns (each holding 1 active Goal card) across an intact growing hex maze with zero player death! Each turn freely choose one Twin as 5-step Lead and the other as 3-step Follow (verbatim CHARM rotates your other Twin\'s arrow; COMMAND slingshots them 5 bonus steps). Entering any hex along an unbroken straight occupied-hex corridor illuminated by either Twin\'s facing arrow double-credits BOTH Twins\' Goals (plus +1 bonus hit on Mutual Eye Contact when both arrows face each other!), and bumping both Twins onto the same hex playfully swaps their two active Goal cards with zero penalty. 3-Rung Clock Ladder: Rung 1 Casual (roomy 34-card clock, gentle 1-card linger tick if stationary 2 turns) -> Rung 2 Standard (32-card clock, 2-card linger burn) -> Rung 3 Virtuoso (30-card clock, 2-card linger burn). Bank 4 Goals per Twin (8 total).',
    turn10PlayTraceVignette:
      'Turn 10 table snapshot (Standard 32-Card Clock): 6/8 Goals banked, 14 cards still left on the roomy 32-card clock (after learning on Casual\'s gentle 34-card 1-burn clock!), zero life tokens to worry about. Twin A uses the 5-step Lead to bump onto Twin B\'s hex—playfully swapping their active Goal cards so B inherits the [GREED + WIT] Goal right beside a GREED cluster—then Twin B uses the 3-step Follow to pivot down the corridor facing back at A for Mutual Eye Contact!',
  },
  {
    code: 'LL_ORBIT_W5_O5_MUSE_ZERODEATH',
    kind: 'll_wave5',
    archetype: 'the-other-you',
    engineLabel: 'w55-orbit/o5-muse-zerodeath-53-burn2-d30',
    summary:
      '1-6P satirical hex-maze card game (120 unique C(16,2) character cards, 16 powers) — Solo Mode "The Other You: Zero-Death Twin Sightline, Goal-Swap & Bank-Time Muse" (14m, full 120 cards, zero extra components, zero Lives counter, zero distance counting). Guide two directional Explorer pawns (each holding 1 active Goal card) across an intact growing hex maze with zero player elimination (5-Lead / 3-Follow stride; verbatim CHARM rotates your other Twin\'s arrow and COMMAND slingshots them 5 bonus steps). Unbroken straight occupied-hex sightlines from either Twin\'s arrow double-credit both Twins\' Goals (+1 bonus hit on Mutual Eye Contact), and bumping both Twins onto the same hex playfully swaps their active Goal cards! Progressive 3-Rung Ladder: Rung 1 Casual (34-card clock, gentle 1-card linger tick, no side card); on Rungs 2-3 (32/30-card clock), flip 1 satirical Twin Muse character card at setup (zero per-turn lookup—checked ONLY when a Twin banks a Goal: banking a Goal sharing either power with today\'s Muse immediately credits +1 bonus hit onto your OTHER Twin\'s active Goal!). Bank 4 Goals per Twin (8 total).',
    turn10PlayTraceVignette:
      'Turn 10 table snapshot: 6/8 Goals banked, 14 cards left on the 32-card clock, zero life tokens, and today\'s satirical Twin Muse is "that pesky social darwinist" [BRAWN + PHILOSOPHY]. Twin A bumps onto Twin B\'s hex to playfully swap the [BRAWN + WIT] Goal onto B, then B takes 3 Follow steps down A\'s East sightline onto a BRAWN tile—banking B\'s Goal on Mutual Eye Contact AND firing the Social Darwinist Muse to immediately gift +1 bonus hit onto Twin A\'s Goal!',
  },
];

// 14 Counterbalanced AB/BA Wave-5 Championship Matchups (9 anchored vs Wave-3.5 TOURNAMENT_8 baselines + 5 direct intra-Wave-5 tie-breakers!)
export const WAVE5_FORK_14_PAIRS: readonly (readonly [string, string])[] = [
  // 9 Anchored to TOURNAMENT_8_CODES for common-scale Bradley-Terry Avatar equating:
  ['LL_SHADOW_W5_S5_STALKER_STUN_2E', 'LL_SHADOW_W35_CLEAN_NOBURN'],
  ['LL_SHADOW_W5_S5_STALKER_STUN_1E', 'LL_SHADOW_W35_CLEAN_NOBURN'],
  ['LL_SHADOW_W5_S3_S2_RECENTER_T9', 'LL_SHADOW_W35_CLEAN_NOBURN'],
  ['LL_PATRON_W5_PROGRESSIVE_TASTE1_T14', 'LL_PATRON_W35_WANDER'],
  ['LL_PATRON_W5_PANORAMA_DIVA_NOTASTE_T13', 'LL_PATRON_W35_WANDER'],
  ['LL_SPOTLIGHT_W5_R4_BURN2', 'LL_SPOTLIGHT_W35_WAKE'],
  ['LL_ORBIT_W5_O5_MUSE_LIVES', 'LL_ORBIT_W35_MENTOR'],
  ['LL_ORBIT_W5_ZERODEATH_D32', 'LL_ORBIT_W35_MENTOR'],
  ['LL_ORBIT_W5_O5_MUSE_ZERODEATH', 'LL_ORBIT_W35_MENTOR'],
  // 5 Direct Intra-Wave-5 Championship Tie-Breakers requested by LL Rules Solo:
  ['LL_SHADOW_W5_S5_STALKER_STUN_2E', 'LL_SHADOW_W5_S3_S2_RECENTER_T9'], // S5 Stalker Stun (SS 94.1) vs Persona-Free S3+S2 (SS 93.2)
  ['LL_SHADOW_W5_S5_STALKER_STUN_1E', 'LL_SHADOW_W5_S5_STALKER_STUN_2E'], // S5 Stalker Stun 1-Visit (SS 93.6) vs 2-Visit (SS 94.1)
  ['LL_PATRON_W5_PROGRESSIVE_TASTE1_T14', 'LL_PATRON_W5_PANORAMA_DIVA_NOTASTE_T13'], // Unified R1 Peaceful -> R2/3 +1 Taste (SS 91.0) vs Zero-Taste t13 (SS 89.0)
  ['LL_ORBIT_W5_O5_MUSE_LIVES', 'LL_ORBIT_W5_ZERODEATH_D32'], // O5 Twin Muse + Lives (SS 87.3) vs Re-Centered Zero-Death d32 (SS 87.2)
  ['LL_ORBIT_W5_O5_MUSE_ZERODEATH', 'LL_ORBIT_W5_O5_MUSE_LIVES'], // O5 Twin Muse + Zero-Death Goal-Swap vs O5 Twin Muse + 3 Lives (Wave-5.5 gate!)
];

// 9 Counterbalanced AB/BA Wave-4.5 Stacked Design-Fork Matchups (7 anchored vs Wave-3.5 TOURNAMENT_8 baselines + 2 direct intra-Wave-4.5 tie-breakers!)
export const WAVE45_FORK_9_PAIRS: readonly (readonly [string, string])[] = [
  ['LL_SHADOW_W45_S3_CW_RECENTER', 'LL_SHADOW_W35_CLEAN_NOBURN'], // Re-centered S3 Gaze Dare + Explicit CW Zero-BFS Tie-Break vs W3.5 Stalker Loud
  ['LL_SHADOW_W45_S3_S2_STACK', 'LL_SHADOW_W35_CLEAN_NOBURN'], // Stacked S3 Gaze Dare + S2 Instant 1-Visit Goals vs W3.5 Stalker Loud
  ['LL_PATRON_W45_PANORAMA_DIVA_NOTASTE', 'LL_PATRON_W35_WANDER'], // Zero-Taste Panorama (1-4pt) + Diva Selfie (Peaceful R1) vs W3.5 Wandering Celebrity
  ['LL_PATRON_W45_PANORAMA_DIVA_TASTE1', 'LL_PATRON_W35_WANDER'], // Panorama (1-4pt) + Diva Selfie + Subtle +1 Taste vs W3.5 Wandering Celebrity
  ['LL_SPOTLIGHT_W45_MOAT_R4', 'LL_SPOTLIGHT_W35_WAKE'], // Unified 3-Rung Moat-Pause Wake Race (12 vs 5/4) vs W3.5 Clockwork Wake
  ['LL_ORBIT_W45_O3_L5S3', 'LL_ORBIT_W35_MENTOR'], // Twin Sightline + 5-Lead/3-Follow Stride vs W3.5 Harmonic Orbit + Mentor
  ['LL_ORBIT_W45_O3_ZERODEATH', 'LL_ORBIT_W35_MENTOR'], // Twin Sightline + 5/3 + Zero-Death Goal-Swap vs W3.5 Harmonic Orbit + Mentor
  // Direct Intra-Wave-4.5 Design Tie-Breakers requested by LL Rules Solo!
  ['LL_PATRON_W45_PANORAMA_DIVA_NOTASTE', 'LL_PATRON_W45_PANORAMA_DIVA_TASTE1'], // Zero-Taste Panorama+Diva vs Subtle +1 Taste Panorama+Diva
  ['LL_ORBIT_W45_O3_L5S3', 'LL_ORBIT_W4_O3_TWINSIGHTLINE'], // Twin Sightline 5-Lead/3-Follow vs Twin Sightline 5/5
];

// 8 Direct Counterbalanced AB/BA Wave-4 vs. Wave-3.5 Champion Design-Fork Matchups (System 1 + 3-Model System 2 Turn-10 Play-Trace Vignettes!)
export const WAVE4_FORK_8_PAIRS: readonly (readonly [string, string])[] = [
  ['LL_SHADOW_W4_S1A_NO_STALKER', 'LL_SHADOW_W35_CLEAN_NOBURN'], // Delete Stalker & Loud table (Always-1-Hex, Solo 92.1) vs W3.5 Stalker Loud
  ['LL_SHADOW_W4_S2_ONE_ENTRY', 'LL_SHADOW_W35_CLEAN_NOBURN'], // 1-Visit Instant Open Goals vs 2-Visit Partial Goal Ticks
  ['LL_SHADOW_W4_S3_GAZEDARE_UNIFIED', 'LL_SHADOW_W35_CLEAN_NOBURN'], // Unified Gaze-Beam Dare vs Adjacent Dare + Stalker
  ['LL_PATRON_W4_P1_DIVA_SELFIE', 'LL_PATRON_W35_WANDER'], // Diva Selfie Commission Turnover (Solo 90.3) vs Peaceful Wandering Celebrity
  ['LL_PATRON_W4_P3_PANORAMA', 'LL_PATRON_W35_WANDER'], // 1-4 pt Panorama No-Taste vs Taste +2 Wandering Celebrity
  ['LL_SPOTLIGHT_W4_R3_GAPPAUSE', 'LL_SPOTLIGHT_W35_WAKE'], // Moat-Pause Wake Collapse vs Standard Clockwork Wake
  ['LL_ORBIT_W4_O3_TWINSIGHTLINE', 'LL_ORBIT_W35_MENTOR'], // Zero-Card Twin Sightline & Eye Contact vs Harmonic Orbit + Mentor
  ['LL_WILDCARD_W4_WATCHMAN_HEIST', 'LL_SPOTLIGHT_W35_INTACT'], // Wildcard Double-Cross Satchel Heist vs Clockwork Spotlight Intact
];

// Top 8 Contenders entering the Complete K_8 Pairwise AB/BA Tournament (56 ordered pairs in System 1 + 14 Championship Matchups = 28 ordered AB/BA pairs in 3-Model System 2!)
export const TOURNAMENT_8_CODES = [
  'LL_PATRON_W35_WANDER',
  'LL_SHADOW_W35_CLEAN_NOBURN',
  'LL_SPOTLIGHT_W35_INTACT',
  'LL_SPOTLIGHT_W35_WAKE',
  'LL_WAKE_W2',
  'LL_ORBIT_W35_MENTOR',
  'LL_BOTH5_W2_GAP1',
  'LL_ORBIT_W35_NOGAP_L5S3',
] as const;

export const SYSTEM2_CHAMPIONSHIP_14_PAIRS: readonly (readonly [string, string])[] = [
  // Cross-family championship matchups (covering every link across the 4 families)
  ['LL_PATRON_W35_WANDER', 'LL_SHADOW_W35_CLEAN_NOBURN'],
  ['LL_PATRON_W35_WANDER', 'LL_SPOTLIGHT_W35_WAKE'],
  ['LL_PATRON_W35_WANDER', 'LL_SPOTLIGHT_W35_INTACT'],
  ['LL_PATRON_W35_WANDER', 'LL_ORBIT_W35_MENTOR'],
  ['LL_PATRON_W35_WANDER', 'LL_WAKE_W2'],
  ['LL_SHADOW_W35_CLEAN_NOBURN', 'LL_SPOTLIGHT_W35_WAKE'],
  ['LL_SHADOW_W35_CLEAN_NOBURN', 'LL_SPOTLIGHT_W35_INTACT'],
  ['LL_SHADOW_W35_CLEAN_NOBURN', 'LL_ORBIT_W35_MENTOR'],
  ['LL_SHADOW_W35_CLEAN_NOBURN', 'LL_WAKE_W2'],
  // Within-family decisive design forks!
  ['LL_SPOTLIGHT_W35_INTACT', 'LL_SPOTLIGHT_W35_WAKE'], // Intact vs Footprint Wake Collapse on Zero-BFS Spotlight
  ['LL_SPOTLIGHT_W35_WAKE', 'LL_WAKE_W2'], // On-Maze Clockwork Spotlight vs Off-Board Usurper's Wake
  ['LL_ORBIT_W35_MENTOR', 'LL_ORBIT_W35_NOGAP_L5S3'], // Mentor Persona vs Pure-Geometry 5-Lead/3-Follow
  ['LL_ORBIT_W35_MENTOR', 'LL_BOTH5_W2_GAP1'], // No-Gap Mentor vs Gap-1 Balanced Sync
  ['LL_ORBIT_W35_NOGAP_L5S3', 'LL_BOTH5_W2_GAP1'], // Pure-Geometry No-Gap 5/3 vs Gap-1 5/5
];

export interface PortfolioPackageSpec {
  readonly packageId: string;
  readonly label: string;
  readonly modeCount: number;
  readonly modeCodes: readonly string[];
  readonly soloRulebookPages: number;
  readonly distinctSpatialGrammars: number;
  readonly rulebookInsertStimulus: string;
}

export const PORTFOLIO_PACKAGE_SPECS: readonly PortfolioPackageSpec[] = [
  {
    packageId: 'PKG_1A_GRAND_TOUR_ONLY',
    label: '1 Mode Only · The Grand Tour (Wandering Celebrity, 3-Rung Ladder)',
    modeCount: 1,
    modeCodes: ['LL_PATRON_W35_WANDER'],
    soloRulebookPages: 1.0,
    distinctSpatialGrammars: 1,
    rulebookInsertStimulus:
      '1-6P Box Solo Section (1.0 page total, zero extra components): Ships ONE official 1-Player mode — "The Grand Tour: Wandering Celebrity" (3-rung difficulty ladder: Casual 12 pts / Standard 15 pts / Virtuoso 16 pts). Intact non-eroding hex maze; escort a strolling Patron pawn (1 hex forward along arrow / clockwise turn at edges) and step into its straight occupied-hex Camera Sightline to bank 3 open Commissions (+1 Portrait, +2 Grand Vista, +2 Patron\'s Taste bonus) with verbatim CHARM/COMMAND.',
  },
  {
    packageId: 'PKG_1B_SHADOW_HUNT_ONLY',
    label: '1 Mode Only · Shadow Hunt (Open-Goal Unified Zero-Burn, 3-Rung Ladder)',
    modeCount: 1,
    modeCodes: ['LL_SHADOW_W35_CLEAN_NOBURN'],
    soloRulebookPages: 1.0,
    distinctSpatialGrammars: 1,
    rulebookInsertStimulus:
      '1-6P Box Solo Section (1.0 page total, zero extra components): Ships ONE official 1-Player mode — "Shadow Hunt: Open-Goal Gaze & Dare" (3-rung Torch ladder: Lantern Walk 4 Torches / Standard 3 Torches / Merciless 2 Torches, unified zero-card-burn strike rule). Intact growing hex maze with 3 open Goals; evade or bait a directional Hunter pawn whose arrow projects a gap-blocked Gaze sightline, waking 1 hex on Loud turns (scoring or using either of today\'s Stalker powers), with 2-pt adjacent Dares and verbatim CHARM/COMMAND.',
  },
  {
    packageId: 'PKG_2A_TOUR_PLUS_SPOTLIGHT_WAKE',
    label: '2 Modes (Shared Sightline Grammar) · Grand Tour (Cozy/Constructive) + Clockwork Spotlight Wake (Cutthroat Rival)',
    modeCount: 2,
    modeCodes: ['LL_PATRON_W35_WANDER', 'LL_SPOTLIGHT_W35_WAKE'],
    soloRulebookPages: 1.5,
    distinctSpatialGrammars: 1,
    rulebookInsertStimulus:
      '1-6P Box Solo Section (1.5 pages total, zero extra components — ONE shared "Clockwork Sightline Pawn" core box + two half-page modes): Both modes use the exact same 3-card Open Display, 1 tilted Persona card, verbatim CHARM/COMMAND on the second pawn, and the identical zero-BFS movement & gap-blocked straight sightline ray! Choose your mood: (Mode A — Constructive / Relaxed) "The Grand Tour": intact maze, zero threats, frame Portraits & Grand Vistas inside your strolling Patron\'s camera beam (3-rung ladder). (Mode B — Cutthroat Race) "Auditor\'s Spotlight": race an on-maze Auditor stealing Contracts where ducking INTO the beam mid-move scores a +2/+3 Heist, ending in the beam gets a Contract confiscated, and Footprint Wake Collapse lets you carve gaps behind you to sever sightlines.',
  },
  {
    packageId: 'PKG_2B_TOUR_PLUS_SHADOW_NOBURN',
    label: '2 Modes (Shared Intact-Sightline Grammar) · Grand Tour (Constructive) + Open-Goal Shadow Hunt (Stealth Predator)',
    modeCount: 2,
    modeCodes: ['LL_PATRON_W35_WANDER', 'LL_SHADOW_W35_CLEAN_NOBURN'],
    soloRulebookPages: 1.6,
    distinctSpatialGrammars: 1,
    rulebookInsertStimulus:
      '1-6P Box Solo Section (1.6 pages total, zero extra components — shared Intact-Maze + Gap-Blocked Sightline rules): Both modes keep your growing hex labyrinth 100% intact, display 3 face-up target cards + 1 Persona card, project a gap-blocked directional sightline from the second pawn, and use printed CHARM/COMMAND verbatim! Choose your mood: (Mode A — Constructive / Cozy) "The Grand Tour": zero lives/damage, guide a strolling Patron to frame distance >=2 Grand Vistas and Taste bonuses across 3 rungs. (Mode B — Tense Stealth) "Shadow Hunt": 4/3/2-Torch survival where Loud turns wake a stalking Hunter, gaps block its Gaze, and scoring adjacent awards a 2-pt Dare (unified zero-card-burn strike rule).',
  },
  {
    packageId: 'PKG_2C_TOUR_PLUS_ORBIT',
    label: '2 Modes (Dual Spatial Grammars) · Grand Tour (Sightline) + Harmonic Orbit (Two-Explorer Geometry)',
    modeCount: 2,
    modeCodes: ['LL_PATRON_W35_WANDER', 'LL_ORBIT_W35_MENTOR'],
    soloRulebookPages: 2.0,
    distinctSpatialGrammars: 2,
    rulebookInsertStimulus:
      '1-6P Box Solo Section (2.0 pages total, zero extra components — two distinct intact-maze solo puzzles): (Mode A — Constructive Sightlines, 1 page) "The Grand Tour": escort a strolling Patron pawn and step into its straight occupied-hex Camera Sightline to bank 3 open Commissions (+2 Grand Vistas, +2 Taste). (Mode B — Dual-Pawn Choreography, 1 page) "Harmonic Orbit": control TWO Explorer pawns (both moving up to 5 steps, freely choosing Lead each turn for verbatim CHARM & 5-step COMMAND slingshots) where keeping the twins 2 to 3 hexes apart shares both active Goals and triggers Mentor power bonuses.',
  },
  {
    packageId: 'PKG_4_FULL_ARCADE',
    label: '4 Modes (Full Solo Suite) · Grand Tour + Open-Goal Shadow Hunt + Clockwork Spotlight + Harmonic Orbit',
    modeCount: 4,
    modeCodes: [
      'LL_PATRON_W35_WANDER',
      'LL_SHADOW_W35_CLEAN_NOBURN',
      'LL_SPOTLIGHT_W35_WAKE',
      'LL_ORBIT_W35_MENTOR',
    ],
    soloRulebookPages: 3.5,
    distinctSpatialGrammars: 2,
    rulebookInsertStimulus:
      '1-6P Box Solo Booklet Section (3.5 pages total, zero extra components — "4 Ways to Solo the Labyrinth", signposted by mood & complexity): Includes a 3-line Quick-Start Callout ("First solo game? Start with Mode 1: The Grand Tour!") followed by 4 complete 3-rung modes: (1) "The Grand Tour" (constructive sightline photography, intact maze); (2) "Shadow Hunt" (intact-maze stealth vs. Loud-triggered Gaze Hunter + 2-pt Dares); (3) "Auditor\'s Spotlight" (cutthroat Contract race vs. clockwork Rival + Footprint Wake Collapse bridge-burning); and (4) "Harmonic Orbit" (dual-Explorer 2-to-3 hex shared-Goal choreography with Mentor card).',
  },
];
