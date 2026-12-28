import { describe, expect, it } from 'vitest';
import { COHORT_META, COHORT_ORDER, getCohortMeta, verdictLabel } from './cohorts';

describe('cohorts domain helpers', () => {
  it('returns canonical metadata for known cohorts and formats unknown cohort IDs cleanly', () => {
    expect(COHORT_ORDER).toHaveLength(6);
    for (const id of COHORT_ORDER) {
      expect(getCohortMeta(id)).toEqual(COHORT_META[id]);
    }

    expect(getCohortMeta('C7_experimental_speedrunners')).toEqual({
      id: 'C7_experimental_speedrunners',
      shortName: 'experimental speedrunners',
      role: 'swing',
      roleLabel: 'Cohort',
    });
  });

  it('maps player-count poll verdicts to compact labels', () => {
    expect(verdictLabel('best')).toBe('Best');
    expect(verdictLabel('recommended')).toBe('Rec');
    expect(verdictLabel('situational')).toBe('Sit.');
    expect(verdictLabel('not_recommended')).toBe('Not rec');
  });

  it('ignores Object.prototype keys like constructor and toString', () => {
    expect(getCohortMeta('constructor')).toEqual({
      id: 'constructor',
      shortName: 'constructor',
      role: 'swing',
      roleLabel: 'Cohort',
    });
    expect(getCohortMeta('toString')).toEqual({
      id: 'toString',
      shortName: 'toString',
      role: 'swing',
      roleLabel: 'Cohort',
    });
  });
});
