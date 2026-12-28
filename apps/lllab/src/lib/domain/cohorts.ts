import { ownLookup } from './narrow';

export interface CohortMeta {
  readonly id: string;
  readonly shortName: string;
  readonly role: 'core' | 'swing' | 'guardrail';
  readonly roleLabel: string;
}

export const COHORT_META: Record<string, CohortMeta> = {
  C1_combinatorial_power_tacticians: {
    id: 'C1_combinatorial_power_tacticians',
    shortName: 'C1 Power Tacticians',
    role: 'core',
    roleLabel: 'Core target',
  },
  C2_spatial_mischief_racers: {
    id: 'C2_spatial_mischief_racers',
    shortName: 'C2 Mischief Racers',
    role: 'core',
    roleLabel: 'Core target',
  },
  C3_theme_seeking_card_comboists: {
    id: 'C3_theme_seeking_card_comboists',
    shortName: 'C3 Card Comboists',
    role: 'swing',
    roleLabel: 'Swing',
  },
  C4_design_spatial_strategists: {
    id: 'C4_design_spatial_strategists',
    shortName: 'C4 Design Strategists',
    role: 'swing',
    roleLabel: 'Swing',
  },
  C5_chaos_allergic_euro_purists: {
    id: 'C5_chaos_allergic_euro_purists',
    shortName: 'C5 Euro Purists',
    role: 'guardrail',
    roleLabel: 'Guardrail (avoid alienating)',
  },
  C6_cozy_gateway_tile_layers: {
    id: 'C6_cozy_gateway_tile_layers',
    shortName: 'C6 Cozy Tile-Layers',
    role: 'guardrail',
    roleLabel: 'Guardrail',
  },
};

export function getCohortMeta(id: string): CohortMeta {
  return (
    ownLookup(COHORT_META, id) ?? {
      id,
      shortName: id.replace(/^C\d+_/, '').replaceAll('_', ' '),
      role: 'swing',
      roleLabel: 'Cohort',
    }
  );
}

export const COHORT_ORDER = [
  'C1_combinatorial_power_tacticians',
  'C2_spatial_mischief_racers',
  'C3_theme_seeking_card_comboists',
  'C4_design_spatial_strategists',
  'C6_cozy_gateway_tile_layers',
  'C5_chaos_allergic_euro_purists',
] as const;

export function verdictLabel(verdict: string): string {
  switch (verdict) {
    case 'best':
      return 'Best';
    case 'recommended':
      return 'Rec';
    case 'situational':
      return 'Sit.';
    default:
      return 'Not rec';
  }
}
