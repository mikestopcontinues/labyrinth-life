import { getPowerThemeMeta } from '@lablife/contract';
import type { CardDef, PowerName, RulesetConfig } from '@lablife/engine';

export type ActivePowerCopy = {
  readonly label: string;
  readonly blurb: string;
  readonly description: string;
};

export type CardFacePowerOverrides = {
  readonly titleOverrides: Readonly<Record<string, string>>;
  readonly blurbOverrides: Readonly<Record<string, string>>;
};

/**
 * Returns the formatted role title preserving intentional `\n` print line breaks
 * whenever available so every in-game `Card_N` Role Hexagon wraps cleanly.
 */
export const getCardRolePrintText = (card: Pick<CardDef, 'roleName' | 'rolePrintName'>): string =>
  card.rolePrintName ?? card.roleName;

/**
 * True when `power` is repurposed as the Sanctuary defensive slot under `rs`.
 */
export const isSanctuarySlot = (power: PowerName, rs: RulesetConfig): boolean =>
  (power === 'deviance' && rs.devianceMode === 'sanctuary') ||
  (power === 'know-how' && rs.knowHowMode === 'sanctuary') ||
  (power === 'luck' && rs.luckMode === 'sanctuary');

const SANCTUARY_ELIGIBLE_POWERS = ['deviance', 'know-how', 'luck'] as const;

const getSanctuaryCopy = (
  mode: RulesetConfig['sanctuaryMode'],
): { readonly blurb: string; readonly cardBlurb: string; readonly description: string } => {
  switch (mode) {
    case 'self-and-perimeter':
      return {
        blurb: 'Sanctuary: shield self & 7-card ring',
        cardBlurb: 'shield self + ring',
        description:
          'Protect your explorer from movement/rotation AND protect the 7-card neighborhood around you until your next turn.',
      };
    case 'perimeter-and-inhabitants':
      return {
        blurb: 'Sanctuary: shield 7-card ring & explorers',
        cardBlurb: 'shield ring + foes',
        description:
          'Protect the 7-card neighborhood around you AND every explorer standing inside it until your next turn.',
      };
    case 'perimeter-only':
      return {
        blurb: 'Sanctuary: shield 7-card ring',
        cardBlurb: 'shield 7-card ring',
        description:
          'Protect the 7-card neighborhood around your explorer from card mutations until your next turn.',
      };
    case 'self-only':
      return {
        blurb: 'Sanctuary: shield self',
        cardBlurb: 'shield self',
        description: 'Protect your explorer from opponent powers until your next turn.',
      };
    case 'self-or-perimeter':
    case undefined:
      return {
        blurb: 'Sanctuary: shield self OR ring',
        cardBlurb: 'shield self or ring',
        description:
          'Choose to protect your explorer or the 7-card neighborhood around you until your next turn.',
      };
  }
  return mode satisfies never;
};

/**
 * Full action-bar / tooltip copy for a power under the active ruleset.
 */
export const getActivePowerCopy = (power: PowerName, rs: RulesetConfig): ActivePowerCopy => {
  const base = getPowerThemeMeta(power);
  const displayName = base?.displayName ?? power;
  if (isSanctuarySlot(power, rs)) {
    const s = getSanctuaryCopy(rs.sanctuaryMode);
    return {
      label: `${displayName.toUpperCase()} → SANCTUARY`,
      blurb: s.blurb,
      description: s.description,
    };
  }
  if (power === 'know-how' && rs.knowHowMode === 'remove-and-draw') {
    return {
      label: displayName.toUpperCase(),
      blurb: 'Remove card & draw 1 (keep 3)',
      description: 'Remove an unoccupied board card, then draw 1 card and trim down to 3.',
    };
  }
  if (power === 'luck') {
    if (rs.luckMode === 'draw2-keep3') {
      return {
        label: displayName.toUpperCase(),
        blurb: 'Draw 2, keep 3',
        description: 'Draw 2 cards from the deck, then discard back down to 3 cards.',
      };
    }
    if (rs.luckMode === 'draw3-keep3') {
      return {
        label: displayName.toUpperCase(),
        blurb: 'Draw 3, keep 3',
        description: 'Draw 3 cards from the deck, then discard back down to 3 cards.',
      };
    }
    if (rs.luckMode === 'top-deck-power') {
      return {
        label: displayName.toUpperCase(),
        blurb: 'Flip top card & use either power',
        description: 'Flip the top card of the deck and resolve either of its two powers.',
      };
    }
  }
  if (power === 'command') {
    if (rs.commandMode === 'hijack-score') {
      return {
        label: displayName.toUpperCase(),
        blurb: `Move foe ${rs.commandSteps} steps — YOU score the walk`,
        description: `Move another explorer ${rs.commandSteps} steps; you score matches and penalties against your goal, and voids do not swap goals.`,
      };
    }
    if (rs.commandMode === 'positional-only') {
      return {
        label: displayName.toUpperCase(),
        blurb: `Move foe ${rs.commandSteps} steps (no hazard penalties)`,
        description: `Move another player ${rs.commandSteps} steps without hazard penalties (matches still score).`,
      };
    }
  }
  return {
    label: displayName.toUpperCase(),
    blurb: base?.blurb ?? '',
    description: base?.description ?? '',
  };
};

/**
 * Concise card-face title and blurb overrides sized for `Card_N` power pentagons.
 */
export const getCardFacePowerOverrides = (rs: RulesetConfig): CardFacePowerOverrides => {
  const titleOverrides: Record<string, string> = {};
  const blurbOverrides: Record<string, string> = {};

  const sanctuaryCardBlurb = getSanctuaryCopy(rs.sanctuaryMode).cardBlurb;
  for (const power of SANCTUARY_ELIGIBLE_POWERS) {
    if (isSanctuarySlot(power, rs)) {
      titleOverrides[power] = 'SANCTUARY';
      blurbOverrides[power] = sanctuaryCardBlurb;
    }
  }

  if (!isSanctuarySlot('know-how', rs) && rs.knowHowMode === 'remove-and-draw') {
    blurbOverrides['know-how'] = 'remove & draw 1';
  }

  if (!isSanctuarySlot('luck', rs)) {
    if (rs.luckMode === 'draw2-keep3') {
      blurbOverrides.luck = 'draw 2, keep 3';
    } else if (rs.luckMode === 'draw3-keep3') {
      blurbOverrides.luck = 'draw 3, keep 3';
    } else if (rs.luckMode === 'top-deck-power') {
      blurbOverrides.luck = 'flip top card power';
    } else if (rs.luckDrawCount !== undefined && rs.luckDrawCount !== 3) {
      blurbOverrides.luck = `draw ${rs.luckDrawCount} new`;
    }
  }

  if (rs.commandMode === 'hijack-score') {
    blurbOverrides.command = `hijack ${rs.commandSteps} (you score)`;
  } else if (rs.commandMode === 'positional-only') {
    blurbOverrides.command = 'move other (safe)';
  } else if (rs.commandSteps !== 5) {
    blurbOverrides.command = `move other ${rs.commandSteps}`;
  }

  return { titleOverrides, blurbOverrides };
};

/**
 * Optional compact pill label override for Goal / PowerPill displays when a power is swapped.
 */
export const getPowerPillLabel = (power: PowerName, rs: RulesetConfig): string | undefined =>
  isSanctuarySlot(power, rs) ? 'SANCTUARY' : undefined;
