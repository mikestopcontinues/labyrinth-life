import {
  getPowerThemeMeta,
  type DefenseSlot,
  type RulesetSpec,
  type SanctuaryScope,
} from '@lablife/contract';
import type { CardDef, PowerName } from '@lablife/engine';

export type ActivePowerCopy = {
  readonly label: string;
  readonly blurb: string;
  readonly description: string;
};

export type CardFacePowerOverrides = {
  readonly titleOverrides: Readonly<Record<string, string>>;
  readonly blurbOverrides: Readonly<Record<string, string>>;
};

export const getCardRolePrintText = (card: Pick<CardDef, 'roleName' | 'rolePrintName'>): string =>
  card.rolePrintName ?? card.roleName;

export const isSanctuarySlot = (power: PowerName, rs: RulesetSpec): boolean =>
  (power === 'know-how' && rs.defense.slot === 'know-how') ||
  (power === 'luck' && rs.defense.slot === 'luck') ||
  (power === 'philosophy' && rs.defense.slot === 'philosophy');

const SANCTUARY_ELIGIBLE_POWERS = ['know-how', 'luck', 'philosophy'] as const;

const defenseSanctuaryScope = (defense: DefenseSlot): SanctuaryScope | null =>
  defense.slot === 'none' ? null : defense.sanctuary;

const getSanctuaryCopy = (
  scope: SanctuaryScope | null,
): { readonly blurb: string; readonly cardBlurb: string; readonly description: string } => {
  switch (scope) {
    case 'self-and-perim':
      return {
        blurb: 'Sanctuary: shield self & 7-card ring',
        cardBlurb: 'shield self + ring',
        description:
          'Protect your explorer AND the 7-card neighborhood around you until your next turn.',
      };
    case 'card-only':
      return {
        blurb: 'Sanctuary: shield one board card',
        cardBlurb: 'shield 1 card',
        description:
          'Place a cobalt crest on any unshielded placed board card to lock it against Brawn, Logic, Deviance, Creativity, and Know-How until your next turn.',
      };
    case 'self-or-card':
      return {
        blurb: 'Sanctuary: shield self OR one card',
        cardBlurb: 'shield self or card',
        description:
          'Choose to protect your explorer OR place a cobalt crest on one unshielded board card until your next turn.',
      };
    case 'self-and-card':
      return {
        blurb: 'Sanctuary: shield self & one card',
        cardBlurb: 'shield self + card',
        description:
          'Protect your explorer AND place a cobalt crest on one unshielded board card until your next turn.',
      };
    case 'self-or-perim':
    case null:
      return {
        blurb: 'Sanctuary: shield self OR 7-card ring',
        cardBlurb: 'shield self or ring',
        description:
          'Choose to protect your explorer OR the 7-card neighborhood around you until your next turn.',
      };
    default: {
      const exhaustive: never = scope;
      return exhaustive;
    }
  }
};

export const getActivePowerCopy = (power: PowerName, rs: RulesetSpec): ActivePowerCopy => {
  const base = getPowerThemeMeta(power);
  const displayName = base?.displayName ?? power;
  if (isSanctuarySlot(power, rs)) {
    const s = getSanctuaryCopy(defenseSanctuaryScope(rs.defense));
    return {
      label: `${displayName.toUpperCase()} → SANCTUARY`,
      blurb: s.blurb,
      description: s.description,
    };
  }
  if (power === 'luck' && rs.defense.slot !== 'luck') {
    const lk = rs.defense.luck;
    if (lk === 'draw2-keep3') {
      return {
        label: displayName.toUpperCase(),
        blurb: 'Draw 2, keep 3',
        description: 'Draw 2 cards from the deck, then discard back down to 3 cards.',
      };
    }
    if (lk === 'draw3-keep3') {
      return {
        label: displayName.toUpperCase(),
        blurb: 'Draw 3, keep 3',
        description: 'Draw 3 cards from the deck, then discard back down to 3 cards.',
      };
    }
    return {
      label: displayName.toUpperCase(),
      blurb: 'Replace hand (draw 3)',
      description: 'Discard your entire hand and draw 3 fresh cards.',
    };
  }
  if (power === 'philosophy' && rs.defense.slot !== 'philosophy') {
    switch (rs.defense.philosophy) {
      case 'discard-blind-top':
        return {
          label: displayName.toUpperCase(),
          blurb: 'Discard Goal, draw top card',
          description: 'Discard your current Goal and draw a blind replacement from the deck.',
        };
      case 'discard-draw2-pick1':
        return {
          label: displayName.toUpperCase(),
          blurb: 'Discard Goal, draw 2 pick 1',
          description:
            'Discard your Goal, reveal 2 cards, keep 1 as your new Goal, discard the other.',
        };
      case 'discard-draw1-hand':
        return {
          label: displayName.toUpperCase(),
          blurb: 'Discard Goal, draw 1, pick hand',
          description:
            'Discard your Goal, draw 1 card into hand, then choose any hand card as your new Goal.',
        };
      case 'keep-goal-hand':
        return {
          label: displayName.toUpperCase(),
          blurb: 'Keep old Goal in hand, pick new',
          description:
            'Return your current Goal to your hand, then choose a different hand card as your new Goal.',
        };
      default: {
        const exhaustive: never = rs.defense.philosophy;
        return exhaustive;
      }
    }
  }
  if (power === 'charm') {
    switch (rs.charm) {
      case 'flip-only':
        break;
      case 'peek-and-swap':
        return {
          label: displayName.toUpperCase(),
          blurb: 'Peek opponent hand & swap 1',
          description:
            'Reveal an opponent’s hand and optionally swap 1 card from your hand for 1 of theirs.',
        };
      case 'flip-and-peek':
        return {
          label: displayName.toUpperCase(),
          blurb: 'Flip explorer & peek hand',
          description: 'Reverse an opponent’s explorer facing AND reveal their hand to you.',
        };
      default: {
        const exhaustive: never = rs.charm;
        return exhaustive;
      }
    }
  }
  if (power === 'stealth') {
    switch (rs.stealth) {
      case 'white-only':
        break;
      case 'white-or-same-card':
        return {
          label: displayName.toUpperCase(),
          blurb: 'Cross whitespace or same card',
          description:
            'Jump across adjacent whitespace gaps, or relocate to another tile on your current card.',
        };
      case 'same-card-only':
        return {
          label: displayName.toUpperCase(),
          blurb: 'Teleport on current card',
          description: 'Move directly to another stepping-stone tile on your current card.',
        };
      case 'local-teleport':
        return {
          label: displayName.toUpperCase(),
          blurb: 'Teleport same or adjacent card',
          description:
            'Jump directly to any stepping-stone tile on your current card or an adjacent card.',
        };
      default: {
        const exhaustive: never = rs.stealth;
        return exhaustive;
      }
    }
  }
  if (power === 'command') {
    switch (rs.command) {
      case 'hijack3':
        return {
          label: displayName.toUpperCase(),
          blurb: 'Hijack foe 3 steps (you score gains)',
          description: 'Move another explorer up to 3 steps; positive points go to you instead.',
        };
      case 'canon3':
        return {
          label: displayName.toUpperCase(),
          blurb: 'Move foe up to 3 steps',
          description: 'Move another explorer up to 3 steps with standard scoring.',
        };
      case 'canon5':
        return {
          label: displayName.toUpperCase(),
          blurb: 'Move foe up to 5 steps',
          description: 'Move another explorer up to 5 steps with standard scoring.',
        };
      default: {
        const exhaustive: never = rs.command;
        return exhaustive;
      }
    }
  }
  return {
    label: displayName.toUpperCase(),
    blurb: base?.blurb ?? '',
    description: base?.description ?? '',
  };
};

export const getCardFacePowerOverrides = (rs: RulesetSpec): CardFacePowerOverrides => {
  const titleOverrides: Record<string, string> = {};
  const blurbOverrides: Record<string, string> = {};

  const sanctuaryCardBlurb = getSanctuaryCopy(defenseSanctuaryScope(rs.defense)).cardBlurb;
  for (const power of SANCTUARY_ELIGIBLE_POWERS) {
    if (isSanctuarySlot(power, rs)) {
      titleOverrides[power] = 'SANCTUARY';
      blurbOverrides[power] = sanctuaryCardBlurb;
    }
  }

  if (rs.defense.slot !== 'luck') {
    if (rs.defense.luck === 'draw2-keep3') blurbOverrides.luck = 'draw 2, keep 3';
    else if (rs.defense.luck === 'draw3-keep3') blurbOverrides.luck = 'draw 3, keep 3';
  }

  if (rs.defense.slot !== 'philosophy') {
    if (rs.defense.philosophy === 'discard-draw2-pick1')
      blurbOverrides.philosophy = 'draw 2, pick 1';
    else if (rs.defense.philosophy === 'discard-draw1-hand') {
      blurbOverrides.philosophy = 'draw 1, pick hand';
    } else if (rs.defense.philosophy === 'keep-goal-hand') {
      blurbOverrides.philosophy = 'keep goal, swap';
    }
  }

  if (rs.command === 'hijack3') blurbOverrides.command = 'hijack 3 (you score)';
  else if (rs.command === 'canon3') blurbOverrides.command = 'move other 3';

  if (rs.charm === 'peek-and-swap') blurbOverrides.charm = 'peek & swap 1';
  else if (rs.charm === 'flip-and-peek') blurbOverrides.charm = 'flip & peek hand';

  if (rs.stealth === 'white-or-same-card') blurbOverrides.stealth = 'gap or same card';
  else if (rs.stealth === 'same-card-only') blurbOverrides.stealth = 'same-card jump';
  else if (rs.stealth === 'local-teleport') blurbOverrides.stealth = 'local teleport';

  return { titleOverrides, blurbOverrides };
};

export const getPowerPillLabel = (power: PowerName, rs: RulesetSpec): string | undefined =>
  isSanctuarySlot(power, rs) ? 'SANCTUARY' : undefined;
