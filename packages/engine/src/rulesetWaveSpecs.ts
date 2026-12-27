import type { RulesetVariationSpec } from './rulesetCatalogTypes';

export const WAVE_AND_TABLE_VARIATION_SPECS = {
  greedReinvention: {
    key: 'greedReinvention',
    group: 'powers',
    label: 'Greed reinvention',
    description:
      'Allows Greed to optionally swap your active Goal card instead of playing a bonus card.',
    control: 'boolean',
  },
  chaptersMode: {
    key: 'chaptersMode',
    group: 'scoring-endgame',
    label: 'Chapters of Life',
    description: 'Mandatory one-way Goal pivots triggered when crossing score-track milestones.',
    control: 'select',
    options: [
      { value: 'off', label: 'Off', description: 'Standard persistent Goal card.' },
      {
        value: 'midlife-50',
        label: 'Midlife (50%)',
        description: 'Pivot Goal once at 50% of target.',
      },
      {
        value: 'late-twist-66',
        label: 'Late twist (66%)',
        description: 'Pivot Goal once at 66% of target.',
      },
      {
        value: 'three-act-33-66',
        label: 'Three-act (33% & 66%)',
        description: 'Pivot Goal twice at 33% and 66% of target.',
      },
    ],
  },
  sideHustleMode: {
    key: 'sideHustleMode',
    group: 'powers',
    label: 'Side hustle',
    description:
      'Grants the played card’s paired power as a free follow-up for one designated power.',
    control: 'select',
    options: [
      { value: 'off', label: 'Off', description: 'Every card grants at most one power.' },
      {
        value: 'luck-only',
        label: 'Luck only',
        description: 'Using Luck also unlocks the card’s paired power as a follow-up.',
      },
      {
        value: 'know-how-only',
        label: 'Know-How only',
        description: 'Using Know-How also unlocks the card’s paired power as a follow-up.',
      },
      {
        value: 'greed-only',
        label: 'Greed only',
        description: 'Using Greed also unlocks the card’s paired power as a follow-up.',
      },
    ],
  },
  lastLapFinale: {
    key: 'lastLapFinale',
    group: 'scoring-endgame',
    label: 'Last lap finale',
    description:
      'Finish the current round once any player reaches target points so all seats take equal turns.',
    control: 'boolean',
  },
  midStridePlay: {
    key: 'midStridePlay',
    group: 'turn-setup',
    label: 'Mid-stride play',
    description: 'Allows pausing at any step 0–5 during movement to play a card, then resuming.',
    control: 'boolean',
  },
  marketMode: {
    key: 'marketMode',
    group: 'turn-setup',
    label: 'Card draw market',
    description:
      'Replaces blind end-of-turn draw with a face-up drafting river and Zero-Click conveyor.',
    control: 'select',
    options: [
      {
        value: 'blind-deck',
        label: 'Blind deck',
        description: 'Draw blindly from top of the deck.',
      },
      {
        value: 'open2',
        label: 'Open market (2)',
        description: 'Draft from 2 face-up cards or blind deck.',
      },
      {
        value: 'open3',
        label: 'Open market (3)',
        description: 'Draft from 3 face-up cards or blind deck.',
      },
    ],
  },
  creativityMode: {
    key: 'creativityMode',
    group: 'powers',
    label: 'Creativity reach',
    description:
      'Whether Creativity can swap a hand card with an Open Market card in addition to the board.',
    control: 'select',
    options: [
      {
        value: 'board-only',
        label: 'Board only',
        description: 'Swap hand card with an uninhabited board card.',
      },
      {
        value: 'board-or-market',
        label: 'Board or market',
        description: 'Swap hand card with an uninhabited board card or an Open Market card.',
      },
    ],
  },
  faithMode: {
    key: 'faithMode',
    group: 'powers',
    label: 'Faith channeling',
    description:
      'Whether Faith can fall back to another live table Goal if your own Goal has no legal powers.',
    control: 'select',
    options: [
      {
        value: 'own-goal-only',
        label: 'Own Goal only',
        description: 'Channel only powers on your own Goal card.',
      },
      {
        value: 'table-goal-fallback',
        label: 'Table Goal fallback',
        description:
          'If your own Goal yields zero legal powers, channel any live Goal on the table.',
      },
    ],
  },
  twoPlayerMode: {
    key: 'twoPlayerMode',
    group: 'turn-setup',
    label: '2-player mode',
    description:
      'Optional Twin Explorers mode where each player controls two interleaved explorers in 2P.',
    control: 'select',
    options: [
      {
        value: 'standard',
        label: 'Standard 1v1',
        description: 'Each player controls one explorer.',
      },
      {
        value: 'twin-explorers-min',
        label: 'Twin Explorers (min)',
        description:
          'Each player runs two explorers; team wins when the lower-scoring twin hits target.',
      },
      {
        value: 'twin-explorers-sum',
        label: 'Twin Explorers (sum)',
        description: 'Each player runs two explorers; team wins when combined score hits target.',
      },
    ],
  },
  boardRadiusLimit: {
    key: 'boardRadiusLimit',
    group: 'table-playmat',
    label: 'Board radius cap',
    description: 'Limit how many hex rings outward from center the maze may expand.',
    control: 'nullable-number',
    min: 1,
    max: 10,
    nullLabel: 'Unbounded table',
    unit: 'rings',
  },
  connectivityMode: {
    key: 'connectivityMode',
    group: 'table-playmat',
    label: 'Maze connectivity',
    description: 'Path connection requirement when placing, rotating, or removing cards.',
    control: 'select',
    options: [
      {
        value: 'touched-only',
        label: 'Touched cards connected',
        description: 'Only cards touched by the action must connect to another path.',
      },
      {
        value: 'all-cards',
        label: 'No isolated cards',
        description: 'No card anywhere on the board may be left with zero connections.',
      },
      {
        value: 'single-component',
        label: 'Single connected maze',
        description: 'The entire maze must remain one contiguous connected component.',
      },
    ],
  },
  placementOverflowMode: {
    key: 'placementOverflowMode',
    group: 'table-playmat',
    label: 'Bounded board overflow',
    description: 'How cards are played once a bounded table has no empty legal hex slots.',
    control: 'select',
    options: [
      {
        value: 'replace-to-discard',
        label: 'Replace to discard',
        description: 'Replace an uninhabited card and send the old card to the discard pile.',
      },
      {
        value: 'stack',
        label: 'Skyscraper stack',
        description: 'Bury the old card underneath in a stack.',
      },
    ],
  },
  boardModifyScope: {
    key: 'boardModifyScope',
    group: 'table-playmat',
    label: 'Board-mutation reach',
    description:
      'Which board cards may be targeted by Logic, Brawn, Deviance, Know-How, Creativity.',
    control: 'select',
    options: [
      {
        value: 'any-board',
        label: 'Any uninhabited card',
        description: 'Target any uninhabited, unshielded card on the table.',
      },
      {
        value: 'adjacent-to-any-player',
        label: 'Adjacent to any explorer',
        description: 'Only modify cards adjacent to an explorer.',
      },
      {
        value: 'adjacent-to-self',
        label: 'Adjacent to your explorer',
        description: 'Only modify cards adjacent to your own explorer.',
      },
    ],
  },
  placementScope: {
    key: 'placementScope',
    group: 'table-playmat',
    label: 'Placement reach',
    description: 'Where new cards may be placed relative to explorers.',
    control: 'select',
    options: [
      {
        value: 'any-board',
        label: 'Anywhere adjacent to maze',
        description: 'Place into any legal slot connected to the maze.',
      },
      {
        value: 'adjacent-to-any-player',
        label: 'Near any explorer',
        description: 'Place only into slots adjacent to an explorer.',
      },
      {
        value: 'adjacent-to-self',
        label: 'Near your explorer',
        description: 'Place only into slots adjacent to your own explorer.',
      },
    ],
  },
} as const satisfies Record<string, RulesetVariationSpec>;
