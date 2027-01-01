import { readdirSync, readFileSync } from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { describe, expect, it } from 'vitest';

const uiDir = path.dirname(fileURLToPath(import.meta.url));
const srcDir = path.resolve(uiDir, '..');
const repoRoot = path.resolve(srcDir, '../../..');

const DYNAMIC_INLINE_VARS = new Set(['--opt-rows', '--rank-pct']);

const BANNED_LEGACY_CLASSES =
  /\b(plate|plate-soft|btn|btn-active|btn-baseline|btn-quiet|mark-tag|mark-tag-caution|mark-tag-select|mark-tag-baseline|low-conf-mark|power-swatch|ledger)\b/;

function walkFiles(dir: string, ext: string, excludeDir?: string): string[] {
  const out: string[] = [];
  for (const entry of readdirSync(dir, { withFileTypes: true })) {
    const full = path.join(dir, entry.name);
    if (entry.isDirectory()) {
      if (excludeDir && full === excludeDir) continue;
      out.push(...walkFiles(full, ext, excludeDir));
    } else if (full.endsWith(ext)) {
      out.push(full);
    }
  }
  return out;
}

describe('LLLab Design System integrity', () => {
  it('defines every CSS custom property referenced across apps/lllab/src', () => {
    const uiTokensEntry = readFileSync(path.join(repoRoot, 'packages/ui/src/tokens.css'), 'utf8');
    expect(uiTokensEntry).toContain("@import '@lablife/contract/tokens.css';");
    const sharedTokens = readFileSync(
      path.join(repoRoot, 'packages/contract/src/generated/tokens.css'),
      'utf8',
    );
    const lllabTokens = readFileSync(path.join(uiDir, 'tokens.css'), 'utf8');

    const definedTokens = new Set<string>([
      ...[...sharedTokens.matchAll(/(--[a-z0-9-]+)\s*:/gi)].map((m) => m[1]!),
      ...[...lllabTokens.matchAll(/(--[a-z0-9-]+)\s*:/gi)].map((m) => m[1]!),
    ]);

    const cssFiles = walkFiles(srcDir, '.css');
    const undefinedUsages: { file: string; token: string }[] = [];

    for (const file of cssFiles) {
      const content = readFileSync(file, 'utf8');
      const localDefs = new Set([...content.matchAll(/(--[a-z0-9-]+)\s*:/gi)].map((m) => m[1]!));
      const used = new Set([...content.matchAll(/var\(\s*(--[a-z0-9-]+)/gi)].map((m) => m[1]!));
      for (const token of used) {
        if (!definedTokens.has(token) && !localDefs.has(token) && !DYNAMIC_INLINE_VARS.has(token)) {
          undefinedUsages.push({ file: path.relative(repoRoot, file), token });
        }
      }
    }

    expect(undefinedUsages).toEqual([]);
  });

  it('bans legacy global ad-hoc UI classes outside src/ui/', () => {
    const svelteFiles = walkFiles(srcDir, '.svelte', uiDir);
    const violations: { file: string; classes: string[] }[] = [];

    for (const file of svelteFiles) {
      const content = readFileSync(file, 'utf8');
      const found = new Set<string>();
      for (const match of content.matchAll(/class=(?:\{[^}]+\}|"[^"]+")/g)) {
        for (const hit of match[0].matchAll(new RegExp(BANNED_LEGACY_CLASSES, 'g'))) {
          found.add(hit[0]);
        }
      }
      if (found.size > 0) {
        violations.push({ file: path.relative(repoRoot, file), classes: [...found] });
      }
    }

    expect(violations).toEqual([]);
  });

  it('requires pages and feature components to use <Select> and <DataTable> from ~/ui', () => {
    const svelteFiles = walkFiles(srcDir, '.svelte', uiDir);
    const violations: { file: string; tag: string }[] = [];

    for (const file of svelteFiles) {
      const content = readFileSync(file, 'utf8');
      if (/<select\b/.test(content)) {
        violations.push({ file: path.relative(repoRoot, file), tag: '<select>' });
      }
      if (/<table\b/.test(content)) {
        violations.push({ file: path.relative(repoRoot, file), tag: '<table>' });
      }
    }

    expect(violations).toEqual([]);
  });

  it('keeps role suggestion rank numbers on an OKLCH green-to-red hue sweep', () => {
    const tokens = readFileSync(path.join(uiDir, 'tokens.css'), 'utf8');
    const roleCardCss = readFileSync(
      path.join(srcDir, 'pages/roles/RoleCardPlate.module.css'),
      'utf8',
    );
    const bestMatch = /--rank-best:\s*oklch\([^)]*\s([\d.]+)\)/.exec(tokens);
    const worstMatch = /--rank-worst:\s*oklch\([^)]*\s([\d.]+)\)/.exec(tokens);
    expect(bestMatch).not.toBeNull();
    expect(worstMatch).not.toBeNull();
    const bestHue = Number(bestMatch![1]);
    const worstHue = Number(worstMatch![1]);
    expect(bestHue).toBeGreaterThanOrEqual(135);
    expect(bestHue).toBeLessThanOrEqual(155);
    expect(worstHue).toBeGreaterThanOrEqual(20);
    expect(worstHue).toBeLessThanOrEqual(35);
    // Arc < 180° guarantees `shorter hue` passes through yellow (~90°) and orange (~60°), never blue/purple.
    expect(bestHue - worstHue).toBeLessThan(180);
    expect(roleCardCss).toContain(
      'color-mix(in oklch shorter hue, var(--rank-best), var(--rank-worst) var(--rank-pct, 0%))',
    );
  });
});
