import { AXIS_CATALOG } from '@lablife/contract';
import { describe, expect, it } from 'vitest';
import {
  contractAxisDescription,
  contractOptionDescription,
  getContractAxisSpec,
  SWEEP_TO_CONTRACT_AXIS_ID,
  type ContractBackedAxisKey,
} from './axisContract';
import { EDITABLE_AXES } from './ruleset';

describe('axisContract <-> @lablife/contract single source of truth', () => {
  it('covers all 23 Rust-generated AXIS_CATALOG axes 1-to-1', () => {
    const mappedIds = new Set(Object.values(SWEEP_TO_CONTRACT_AXIS_ID));
    const catalogIds = new Set(AXIS_CATALOG.axes.map((a) => a.id));
    expect(mappedIds).toEqual(catalogIds);

    for (const key of Object.keys(SWEEP_TO_CONTRACT_AXIS_ID) as ContractBackedAxisKey[]) {
      const spec = getContractAxisSpec(key);
      expect(spec).toBeDefined();
      expect(spec!.description.length).toBeGreaterThan(10);
      expect(contractAxisDescription(key)).toBe(spec!.description);
    }
  });

  it('keeps LLLab EDITABLE_AXES descriptions synced to @lablife/contract', () => {
    for (const axis of EDITABLE_AXES) {
      if (axis.key === 'move_steps' || axis.key === 'target_offset') continue;
      expect(axis.description).toBe(contractAxisDescription(axis.key));
    }
    expect(contractOptionDescription('side_hustle_mode', 'luck-only')).toContain('paired power');
    expect(contractOptionDescription('greed_reinvention', 'on')).toContain('bonus play');
    expect(contractOptionDescription('creativity_mode', 'board-or-market')).toContain('hand card');
    expect(contractOptionDescription('faith_mode', 'table-goal-fallback')).toContain('Goal');
  });
});
