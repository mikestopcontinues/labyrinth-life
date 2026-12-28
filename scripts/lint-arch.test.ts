import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { describe, expect, test } from 'vitest';
import {
  checkFileSizeCeilings,
  checkHardcodedPaths,
  findHardcodedPathViolations,
  isSizedScriptFile,
  MAX_NEW_FILE_LINES,
} from './lint-arch/checks';

describe('lint-arch scripts/ guardrails', () => {
  test('isSizedScriptFile includes production scripts/**/*.ts and excludes test/declaration files', () => {
    expect(isSizedScriptFile('scripts/lint-arch.ts')).toBe(true);
    expect(isSizedScriptFile('scripts/lint-arch/checks.ts')).toBe(true);
    expect(isSizedScriptFile('scripts/worker-local/helpers.ts')).toBe(true);

    expect(isSizedScriptFile('scripts/migrate-data.test.ts')).toBe(false);
    expect(isSizedScriptFile('scripts/lint-arch.test.ts')).toBe(false);
    expect(isSizedScriptFile('scripts/types.d.ts')).toBe(false);
    expect(isSizedScriptFile('scripts/fixture.mock.ts')).toBe(false);
    expect(isSizedScriptFile('apps/playtest/src/main.ts')).toBe(false);
  });

  test('enforces 650-LOC size ceiling and hardcoded-path bans inside scripts/**/*.ts', () => {
    const tmpRoot = fs.mkdtempSync(path.join(os.tmpdir(), 'lablife-lint-arch-'));
    try {
      const scriptsDir = path.join(tmpRoot, 'scripts/sub');
      fs.mkdirSync(scriptsDir, { recursive: true });

      const oversizeContent = 'const x = 1;\n'.repeat(MAX_NEW_FILE_LINES + 1);
      fs.writeFileSync(path.join(scriptsDir, 'too-big.ts'), oversizeContent, 'utf8');
      // Test files in scripts/ are exempt from the 650-LOC ceiling just like packages/ and apps/
      fs.writeFileSync(path.join(scriptsDir, 'too-big.test.ts'), oversizeContent, 'utf8');

      const sizeResult = checkFileSizeCeilings(tmpRoot);
      expect(sizeResult.checkedCount).toBe(1);
      expect(sizeResult.violations).toHaveLength(1);
      expect(sizeResult.violations[0]).toContain('scripts/sub/too-big.ts');

      // Construct forbidden path strings dynamically so this test file itself stays clean
      const userHomePath = ['', 'Users', 'alice', 'repo'].join('/');
      const brainPath = ['.gemini', 'antigravity', 'brain', 'abc'].join('/');
      const siblingPath = ['..', 'labyrinth-life-wt-other'].join('/');

      fs.writeFileSync(
        path.join(scriptsDir, 'leaks.ts'),
        `const a = "${userHomePath}";\nconst b = "${brainPath}";\nconst c = "${siblingPath}";\n`,
        'utf8',
      );

      const pathViolations = checkHardcodedPaths(tmpRoot, []);
      expect(pathViolations).toHaveLength(3);
      expect(pathViolations.every((v) => v.includes('scripts/sub/leaks.ts'))).toBe(true);

      expect(findHardcodedPathViolations('scripts/clean.ts', 'const ok = "./relative";')).toEqual(
        [],
      );
    } finally {
      fs.rmSync(tmpRoot, { recursive: true, force: true });
    }
  });
});
