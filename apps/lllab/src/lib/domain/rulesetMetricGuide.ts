export interface MetricGuideItem {
  readonly key: string;
  readonly name: string;
  readonly group: 'ai' | 'audience' | 'evidence' | 'roles';
  readonly unit: string;
  readonly direction: string;
  readonly plainEnglish: string;
  readonly caveat?: string;
}

export const METRIC_GUIDE: readonly MetricGuideItem[] = [
  {
    key: 'eb246',
    name: 'AI Score (2·4P Anchor)',
    group: 'ai',
    unit: '0–100',
    direction: 'Higher is better',
    plainEnglish:
      'Sample-size-adjusted AI balance score across 2P and 4P anchor counts (averaging Skill, Pacing, Drama, and Fairness). Pulls noisy small-sample spikes back toward the average.',
    caveat:
      'Rank by the full 2P–5P adjusted score rather than unadjusted averages so small-sample flukes do not outrank confirmed winners.',
  },
  {
    key: 'eb5',
    name: 'AI Score (2P–5P)',
    group: 'ai',
    unit: '0–100',
    direction: 'Higher is better',
    plainEnglish:
      'Adjusted AI balance score across all four multiplayer box counts (2P, 3P, 4P, and 5P).',
  },
  {
    key: 'raw',
    name: 'Unadjusted AI Score',
    group: 'ai',
    unit: '0–100',
    direction: 'Higher is better',
    plainEnglish:
      'Plain observed average across all tested player counts before sample-size adjustment.',
    caveat:
      'Low-sample runs (24–36 games) bounce around; compare with the adjusted score before trusting a jump.',
  },
  {
    key: 'avgN',
    name: 'Games / Match',
    group: 'evidence',
    unit: 'games',
    direction: 'Higher = more certain',
    plainEnglish:
      'Average paired games tested per player count. Runs with 36 or fewer games are flagged as low sample; finalists are confirmed at 180 games.',
  },
  {
    key: 'skill',
    name: 'Skill Depth',
    group: 'ai',
    unit: '0–100',
    direction: 'Higher is better',
    plainEnglish:
      'Rewards playing smarter: measures how reliably stronger AI beats weaker AI on identical deals.',
  },
  {
    key: 'pacing',
    name: 'Pacing & Length',
    group: 'ai',
    unit: '0–100',
    direction: 'Higher is better',
    plainEnglish:
      'Targets a crisp ~30–48 turn game with tight worst-case length (95th percentile) and almost zero Sudden Death stalls.',
  },
  {
    key: 'arc',
    name: 'Drama & Comebacks',
    group: 'ai',
    unit: '0–100',
    direction: 'Higher is better',
    plainEnglish:
      'Measures late lead changes, tense second-half decisions, and close runner-up finishes.',
  },
  {
    key: 'fairness',
    name: 'Seat & Power Fairness',
    group: 'ai',
    unit: '0–100',
    direction: 'Higher is better',
    plainEnglish:
      'Equal win rates across turn positions, all 16 powers staying useful, and low pure-grief turns.',
  },
  {
    key: 'lossPct',
    name: 'Turn Setbacks',
    group: 'ai',
    unit: '%',
    direction: 'Lower = gentler',
    plainEnglish: 'Share of turns that lose points from a mismatch, dead-end, or Void penalty.',
  },
  {
    key: 'ded',
    name: 'Dead-End Dodges',
    group: 'ai',
    unit: 'per 100 turns',
    direction: 'Ideal: 0.00',
    plainEnglish:
      'How often players intentionally ram a 0-point dead-end wall to bail out of a risky move.',
    caveat:
      'Rules without a dead-end penalty let players abuse this exploit without paying for it.',
  },
  {
    key: 'vl',
    name: 'Void Loops',
    group: 'ai',
    unit: 'per 100 turns',
    direction: 'Lower is cleaner',
    plainEnglish: 'How often players step into a Void while still holding an active Goal card.',
  },
  {
    key: 'coalition',
    name: 'Expected BGG Rating',
    group: 'audience',
    unit: '1–10 BGG',
    direction: 'Higher is better',
    plainEnglish:
      'Weighted expected BoardGameGeek rating across our six target player groups based on game pace, sting, teach time, and player-count fit.',
    caveat:
      'Rules with zero hazard stakes can look artificially kind — toggle "Require hazard stakes" to filter them out.',
  },
  {
    key: 'lossAversion',
    name: 'Sting Feel (Loss Aversion)',
    group: 'audience',
    unit: '0–0.85',
    direction: 'Lower = kinder',
    plainEnglish:
      'How painful negative-point setbacks, forced pushes, and sub-zero scores feel to human players.',
  },
  {
    key: 'teachMin',
    name: 'Estimated Teach Time',
    group: 'audience',
    unit: 'minutes',
    direction: 'Lower = easier entry',
    plainEnglish:
      'Projected rules-explanation time based on active powers, turn-order choices, and edge-case exceptions.',
  },
  {
    key: 'churnPct',
    name: 'Predicted Bounce Rate',
    group: 'audience',
    unit: '%',
    direction: 'Lower is better',
    plainEnglish: 'Share of target players projected to rate the game 5 or below and walk away.',
  },
  {
    key: 'jointScore',
    name: 'Combined Score (Anchor)',
    group: 'audience',
    unit: '0–100',
    direction: 'Reference only',
    plainEnglish:
      'Blends anchor AI Balance with Expected BGG Rating into one summary number. Use it as a quick guide, not the sole truth — always inspect both axes.',
  },
  {
    key: 'jointScore5p',
    name: 'Combined Score (2P–5P)',
    group: 'audience',
    unit: '0–100',
    direction: 'Reference only',
    plainEnglish:
      'Blends full 4-player-count AI Balance (2P–5P) with Expected BGG Rating across all active multiplayer counts.',
  },
  {
    key: 'role_comp',
    name: 'Role Deck Score',
    group: 'roles',
    unit: '0–100',
    direction: 'Higher is better',
    plainEnglish:
      'Overall 0–100 quality score combining the active jury panel (Fable, Astra, and Playtest on live evaluations; Grok and Helium retained on legacy 5-model deck audits) plus full-deck fit (power match, distinct wording, and balanced themes).',
  },
  {
    key: 'role_delta',
    name: 'Score Change vs. Original',
    group: 'roles',
    unit: '−100 to +100 pts',
    direction: 'Higher is better',
    plainEnglish:
      'How many points a replacement role gains or loses compared with the original card.',
  },
  {
    key: 'role_optimal',
    name: 'Top Pick Badge',
    group: 'roles',
    unit: 'deck recommendation',
    direction: 'Best whole-deck fit',
    plainEnglish:
      'Marks the strongest replacement for this card when balancing the full deck without repeating words or themes.',
  },
  {
    key: 'role_punch_appeal',
    name: 'Punch & Appeal',
    group: 'roles',
    unit: '1.0–10.0',
    direction: 'Higher is better',
    plainEnglish:
      'Critic ratings for phrasing sharpness and wit (Punch) alongside how fun and evocative the character feels with its two powers (Appeal).',
  },
  {
    key: 'role_clr',
    name: 'Print Margin (Clearance)',
    group: 'roles',
    unit: 'mm',
    direction: '≥ 2.20 mm required',
    plainEnglish:
      'Tightest physical gap between the printed role letters and the border of the center hexagon on a physical card.',
  },
  {
    key: 'role_set_gradient',
    name: 'Overall Deck Health Score',
    group: 'roles',
    unit: '0–100',
    direction: 'Higher is better',
    plainEnglish:
      'Whole-deck score combining average card quality across all roles minus penalties for skewed variety across the 5 theme dimensions and repeated root words.',
  },
];
