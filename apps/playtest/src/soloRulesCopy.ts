import { STEPS_PER_MOVE } from '@lablife/contract';
import type { SoloPresetId } from '@lablife/engine';

interface SoloRuleStep {
  readonly heading: string;
  readonly body: string;
}

interface SoloHowToPlayGuide {
  readonly title: string;
  readonly subtitle: string;
  readonly goalLine: string;
  readonly steps: readonly SoloRuleStep[];
}

export const SOLO_CARD_BLURB_OVERRIDES: Readonly<Record<string, string>> = {
  'know-how': 'shield 1 turn',
  luck: 'draw 2, keep 3',
  command: 'move other 5',
};

/**
 * Mode-accurate power descriptions for Solo card inspection so the card face and
 * modal explanation rows never contradict each other or show MP v13 rules.
 */
export function getSoloPowerDescriptionOverrides(
  presetId: SoloPresetId,
): Readonly<Record<string, string>> {
  switch (presetId) {
    case 'shadow-hunt':
    case 'shadow-hunt-clean':
      return {
        'know-how':
          'Shield your Explorer against Hunter strikes and stall penalties until your next turn (1-turn cooldown).',
        luck: 'Draw 2 cards from the solo deck, then return cards to the bottom until you hold 3.',
        charm: 'Rotate the Hunter to face any edge.',
        command:
          'Move the Hunter up to 5 steps along corridors, replacing its end-of-turn pursuit.',
        philosophy:
          'Replace an open Goal with a card from your hand, discard the old Goal, and draw 1 card.',
      };
    case 'usurpers-wake':
    case 'usurpers-wake-clean':
      return {
        'know-how':
          'Shield yourself against Red-Handed Catches and block the Auditor from stealing this turn (1-turn cooldown).',
        luck: 'Draw 2 cards from the solo deck, then return cards to the bottom until you hold 3.',
        charm: "Rotate the Auditor's spotlight to any edge and lock it in place for the turn.",
        command: 'Move the Auditor up to 5 steps along corridors, replacing its end-of-turn march.',
        philosophy: 'Swap a card from your hand with any open Market card (zero deck cost).',
      };
    case 'the-other-you':
    case 'the-other-you-cross-twin':
      return {
        'know-how':
          'Shield both Twins against hazards, stall penalties, and collision life loss for 1 turn (1-turn cooldown).',
        luck: 'Draw 2 cards from the solo deck, then return cards to the bottom until you hold 3.',
        charm: "Flip the other Twin's facing 180°.",
        command: 'Move the other Twin up to 5 steps along corridors immediately.',
        philosophy:
          "Replace the Lead Twin's Goal with a card from your hand, discard the old Goal, and draw 1 card.",
      };
    case 'patron-tour':
    case 'patron-tour-dual-lens':
      return {
        'know-how':
          'Hold the Patron in place for the turn and prevent stall discards (1-turn cooldown).',
        luck: 'Draw 2 cards from the solo deck, then return cards to the bottom until you hold 3.',
        charm: "Pan the Patron's sightline to any edge and lock it in place for the turn.",
        command: 'Move the Patron up to 5 steps along corridors, replacing its end-of-turn stroll.',
        philosophy: 'Swap a card from your hand with any open Commission card (zero deck cost).',
      };
  }
  return presetId satisfies never;
}

/**
 * Plain-English player-facing rules tailored to the exact active 1P Solo preset.
 */
export function getSoloHowToPlayGuide(presetId: SoloPresetId): SoloHowToPlayGuide {
  switch (presetId) {
    case 'shadow-hunt-clean':
      return {
        title: 'Shadow Hunt',
        subtitle: '1P Solo · 9 pts · 3 Torches · 26-Card Deck',
        goalLine: 'Score 9 points before the 26-card deck runs out or you lose all 3 torches.',
        steps: [
          {
            heading: 'Setup on the table',
            body: 'Deal 1 card face-up in the center, then place 6 cards around it in a ring, rotating each until at least one corridor connects (or orient freely as long as every card links into the maze). Place your Explorer in the center and the Hunter centered on an outer card pointing inward along its line of sight. Deal 3 face-up Goal cards, 3 reserve Crossroads cards, 3 cards in hand, and a 26-card draw deck.',
          },
          {
            heading: 'Your turn',
            body: `Choose Play then Move or Move then Play. Place 1 hex card (optionally using 1 of its powers) and walk up to ${String(STEPS_PER_MOVE)} steps along corridors. Entering a card that shares a power with an open Goal banks that Goal (max 1 per turn) for +1 point — or +2 points if you bank it while standing anywhere along the Hunter's unbroken straight line of sight across contiguous placed cards.`,
          },
          {
            heading: 'Hunter pursuit & torches',
            body: 'At end of turn, empty Goals refill from Crossroads first and then the deck. Unless stunned or moved by Command, the Hunter steps 1 card closer to you (turning to face the way it stepped). Ending your turn on the Hunter or anywhere along its unbroken straight line of sight (empty gaps block it) costs 1 torch and stuns it for 1 turn. Staying on the same card two turns in a row costs −1 point.',
          },
          {
            heading: 'How powers work solo',
            body: 'Charm rotates the Hunter to face any edge. Command moves the Hunter up to 5 steps along corridors instead of letting it pursue. Know-How shields you from strikes and stall penalties for 1 turn (1-turn cooldown). Philosophy replaces an open Goal with a hand card, discards the old Goal, and draws 1 card.',
          },
        ],
      };

    case 'shadow-hunt':
      return {
        title: 'Shadow Hunt',
        subtitle: '1P Solo · 11 pts · 3 Torches · 30-Card Deck',
        goalLine: 'Score 11 points before the 30-card deck runs out or you lose all 3 torches.',
        steps: [
          {
            heading: 'Setup on the table',
            body: 'Deal 1 card face-up in the center, then place 6 cards around it in a ring, rotating each until at least one corridor connects (or orient freely as long as every card links into the maze). Place your Explorer in the center and the Hunter centered on an outer card pointing inward along its line of sight. Deal 3 face-up Goal cards, 1 tilted Stalker card, 3 reserve Crossroads cards, 3 cards in hand, and a 30-card draw deck.',
          },
          {
            heading: 'Your turn & Stalker stun',
            body: `Choose Play then Move or Move then Play. Place 1 card (optionally using 1 power) and move up to ${String(STEPS_PER_MOVE)} steps. Entering a card matching an open Goal banks it (max 1 per turn) for +1 point — or +2 points anywhere along the Hunter's unbroken straight line of sight. If that banked Goal card also shares a power with the tilted Stalker card, the Hunter is stunned for 1 turn.`,
          },
          {
            heading: 'Hunter pursuit & torches',
            body: 'At end of turn, empty Goals refill from Crossroads first and then the deck. Unless stunned or moved by Command, the Hunter steps 1 card closer to you. Ending your turn on the Hunter or anywhere along its unbroken straight line of sight (empty gaps block it) costs 1 torch and stuns it for 1 turn. Staying on the same card two turns in a row costs −1 point.',
          },
          {
            heading: 'How powers work solo',
            body: 'Charm turns the Hunter to face any edge. Command pushes the Hunter up to 5 steps along corridors instead of letting it pursue. Know-How shields you for 1 turn (1-turn cooldown). Philosophy replaces an open Goal with a hand card, discards the old Goal, and draws 1 card.',
          },
        ],
      };

    case 'usurpers-wake-clean':
      return {
        title: "Auditor's Spotlight",
        subtitle: '1P Solo · Race to 11 vs 4 Claims · 28-Card Deck',
        goalLine:
          'Reach 11 points before the Auditor claims 4 market cards or the 28-card deck runs out.',
        steps: [
          {
            heading: 'Setup on the table',
            body: 'Deal 1 card face-up in the center, then place 6 cards around it in a ring, rotating each until at least one corridor connects (or orient freely so every card links). Place your Explorer and the Auditor on opposite outer cards with the Auditor centered on its card facing straight across the center. Deal 3 face-up Market cards, 3 Crossroads cards, 3 cards in hand, and a 28-card draw deck.',
          },
          {
            heading: 'Your turn & Spotlight heists',
            body: `Choose Play then Move or Move then Play. Place 1 card (optionally using 1 power) and walk up to ${String(STEPS_PER_MOVE)} steps. Entering a hex matching a Market card claims it (max 1 per turn) for +1 point — or +2 points if you claim it while inside the Auditor's straight spotlight beam.`,
          },
          {
            heading: 'End of turn & red-handed catches',
            body: 'If you end your turn inside the Auditor’s unbroken spotlight without a shield, you are caught red-handed and it steals 1 Market card. Otherwise, the Auditor steps 1 card forward along its arrow (turning clockwise if blocked) and steals any Market card matching the hex it lands on. Staying on the same hex two turns in a row discards 1 deck card.',
          },
          {
            heading: 'How powers work solo',
            body: 'Charm rotates the Auditor’s spotlight to any edge and locks it in place for the turn. Command moves the Auditor up to 5 steps along corridors (skipping its normal march). Know-How shields you from catches and steals for 1 turn. Philosophy swaps a hand card with a Market card.',
          },
        ],
      };

    case 'usurpers-wake':
      return {
        title: "Auditor's Spotlight",
        subtitle: '1P Solo · Race to 12 vs 4 Claims · 30-Card Deck',
        goalLine:
          'Reach 12 points before the Auditor claims 4 market cards or the 30-card deck runs out.',
        steps: [
          {
            heading: 'Setup on the table',
            body: 'Deal 1 card face-up in the center, then place 6 cards around it in a ring, rotating each until at least one corridor connects (or orient freely so every card links). Place your Explorer and the Auditor on opposite outer cards with the Auditor centered on its card facing inward. Deal 3 face-up Market cards, 1 tilted Obsession card, 3 Crossroads cards, 3 cards in hand, and a 30-card draw deck.',
          },
          {
            heading: 'Heists, Obsession & crumbling tiles',
            body: `Play 1 card and walk up to ${String(STEPS_PER_MOVE)} steps in either order. Claiming a Market card scores +1 point, +2 inside the Auditor's spotlight, or +3 if that Market card also shares a power with the tilted Obsession card (which pauses the Auditor's march when contested). Stepping off a card you claimed this turn crumbles it into an empty gap.`,
          },
          {
            heading: 'End of turn & gap pauses',
            body: 'Ending your turn inside the Auditor’s spotlight without a shield lets it steal 1 Market card. Otherwise, if it faces a placed card it advances; if it faces an empty gap or edge it pauses in place and turns clockwise. Staying on the same hex two turns in a row discards 2 deck cards.',
          },
          {
            heading: 'How powers work solo',
            body: 'Charm turns the Auditor’s spotlight to any edge and locks it for the turn. Command moves the Auditor up to 5 steps along corridors. Know-How shields you from catches and steals for 1 turn. Philosophy swaps a hand card with a Market card.',
          },
        ],
      };

    case 'the-other-you-cross-twin':
      return {
        title: 'Twin Sightline',
        subtitle: '1P Solo · 5 Goals per Twin · 29-Card Deck',
        goalLine:
          'Finish 5 Goals for Twin A and 5 Goals for Twin B before the 29-card deck runs out or you lose all 3 lives.',
        steps: [
          {
            heading: 'Setup on the table',
            body: 'Deal 1 card face-up in the center, then place 6 cards around it in a ring, rotating each until at least one corridor connects (or orient freely so every card links). Place Twin A in the center and Twin B on an outer card. Deal 1 face-up Goal for Twin A, 1 for Twin B, 1 tilted Muse card, 3 Crossroads cards, 3 cards in hand, and a 29-card draw deck. You share 3 lives.',
          },
          {
            heading: 'Lead & follow movement',
            body: `Each turn, pick which Twin leads (${String(STEPS_PER_MOVE)} steps + card powers) and which follows (3 steps), then choose Play then Move or Move then Play. Each Goal takes 2 matching hex entries to bank.`,
          },
          {
            heading: 'Orbit link & Muse bonus',
            body: 'While the Twins are 2 or 3 hexes apart, entering a matching hex credits BOTH Twins’ Goals at once—and activating a card power matching the other Twin’s Goal also grants it +1 hit (once per turn). When a banked Goal card shares a power with the tilted Muse card, the other Twin gains +1 bonus hit. Bumping Twins swaps their Goals (once per turn); stalling 2 turns on the same hex costs 1 life.',
          },
          {
            heading: 'How powers work solo',
            body: 'Charm flips the other Twin’s facing 180°. Command moves the other Twin up to 5 steps immediately. Know-How shields both Twins from hazards and stall life loss for 1 turn. Philosophy replaces the Lead Twin’s Goal with a hand card, discards the old Goal, and draws 1 card.',
          },
        ],
      };

    case 'the-other-you':
      return {
        title: 'Twin Sightline',
        subtitle: '1P Solo · 4 Goals per Twin · 30-Card Deck',
        goalLine:
          'Finish 4 Goals for Twin A and 4 Goals for Twin B before the 30-card deck runs out.',
        steps: [
          {
            heading: 'Setup on the table',
            body: 'Deal 1 card face-up in the center, then place 6 cards around it in a ring, rotating each until at least one corridor connects (or orient freely so every card links). Place Twin A in the center and Twin B on an outer card. Deal 1 face-up Goal for Twin A, 1 for Twin B, 1 tilted Muse card, 3 Crossroads cards, 3 cards in hand, and a 30-card draw deck. There are no lives—the deck is your sole clock.',
          },
          {
            heading: 'Lead & follow movement',
            body: `Each turn, pick which Twin leads (${String(STEPS_PER_MOVE)} steps + card powers) and which follows (3 steps), then choose Play then Move or Move then Play. Each Goal takes 2 matching hex entries to bank.`,
          },
          {
            heading: 'Straight sightlines & Muse bonus',
            body: 'Whenever either Twin stands along the other’s unbroken straight line of sight, a matching hex credits BOTH Twins’ Goals (mutual face-to-face eye contact grants +1 extra hit once per turn). When a banked Goal card shares a power with the tilted Muse card, the other Twin gains +1 bonus hit. Colliding swaps the Twins’ Goals (once per turn); stalling 2 turns on the same hex discards 2 deck cards.',
          },
          {
            heading: 'How powers work solo',
            body: 'Charm flips the other Twin’s facing 180° to snap a sightline. Command moves the other Twin up to 5 steps along corridors. Know-How shields both Twins from hazards and stall discards for 1 turn. Philosophy replaces the Lead Twin’s Goal with a hand card, discards the old Goal, and draws 1 card.',
          },
        ],
      };

    case 'patron-tour-dual-lens':
      return {
        title: 'The Grand Tour',
        subtitle: '1P Solo · 13 pts · 3 Commissions · 26-Card Deck',
        goalLine: 'Score 13 points before the 26-card draw deck runs out.',
        steps: [
          {
            heading: 'Setup on the table',
            body: 'Deal 1 card face-up in the center, then place 6 cards around it in a ring, rotating each until at least one corridor connects (or orient freely so every card links). Place the Patron centered on the middle card facing outward, and your Explorer on an adjacent card outside its sightline. Deal 3 face-up Commission cards, 3 Crossroads cards, 3 cards in hand, and a 26-card draw deck.',
          },
          {
            heading: 'Framing commissions in sightline',
            body: `Choose Play then Move or Move then Play. Place 1 card (optionally using 1 power) and move up to ${String(STEPS_PER_MOVE)} steps. Entering a hex matching an open Commission while standing along an unbroken straight line of placed cards directly in front of the Patron banks that Commission (max 1 per turn): score 1, 2, or 3 points equal to your straight-line distance (capped at 3).`,
          },
          {
            heading: 'The wandering Patron',
            body: 'At end of turn, unless held or moved by a power, the Patron steps 1 placed card forward along its arrow (it cannot step onto you). If blocked or facing empty space, it turns clockwise down the next corridor. Staying on the same hex two turns in a row discards 1 deck card.',
          },
          {
            heading: 'How powers work solo',
            body: 'Charm pans the Patron’s arrow to any edge and locks it in place for the turn. Command marches the Patron up to 5 steps along corridors to set up a long sightline. Know-How holds the Patron in place and prevents stall penalties for 1 turn. Philosophy swaps a hand card with an open Commission.',
          },
        ],
      };

    case 'patron-tour':
      return {
        title: 'The Grand Tour',
        subtitle: '1P Solo · 14 pts · 3 Commissions · 30-Card Deck',
        goalLine: 'Score 14 points before the 30-card draw deck runs out.',
        steps: [
          {
            heading: 'Setup on the table',
            body: 'Deal 1 card face-up in the center, then place 6 cards around it in a ring, rotating each until at least one corridor connects (or orient freely so every card links). Place the Patron centered on the middle card facing outward, and your Explorer on an adjacent card outside its sightline. Deal 3 face-up Commission cards, 1 tilted Taste card, 3 Crossroads cards, 3 cards in hand, and a 30-card draw deck.',
          },
          {
            heading: 'Distance vistas & Taste bonus',
            body: `Play 1 card and walk up to ${String(STEPS_PER_MOVE)} steps in either order. Entering a hex matching an open Commission along an unbroken straight line in front of the Patron banks it (max 1 per turn) for 1–3 points equal to your straight-line distance, plus +1 bonus point if that banked Commission card shares a power with the tilted Taste card.`,
          },
          {
            heading: 'The wandering Patron & Selfie turnover',
            body: 'At end of turn, unless held or moved by a power, the Patron steps 1 card forward along its arrow (turning clockwise if blocked). If the Patron lands on a hex matching an open Commission, it snaps a selfie—discarding and refilling that Commission from the deck. Staying on the same hex two turns in a row discards 2 deck cards.',
          },
          {
            heading: 'How powers work solo',
            body: 'Charm pans the Patron’s arrow to any edge and locks it in place for the turn. Command moves the Patron up to 5 steps along corridors. Know-How holds the Patron in place (blocking selfies and stall penalties) for 1 turn. Philosophy swaps a hand card with an open Commission.',
          },
        ],
      };
  }
  return presetId satisfies never;
}
