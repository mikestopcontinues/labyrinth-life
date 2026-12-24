import { readdirSync, readFileSync } from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { describe, expect, it } from 'vitest';

const uiDir = path.dirname(fileURLToPath(import.meta.url));
const srcDir = path.resolve(uiDir, '..');
const repoRoot = path.resolve(srcDir, '../../..');

const DYNAMIC_INLINE_VARS = new Set(['--opt-rows', '--rank-pct']);

function walkFiles(dir: string, ext: string): string[] {
  const out: string[] = [];
  for (const entry of readdirSync(dir, { withFileTypes: true })) {
    const full = path.join(dir, entry.name);
    if (entry.isDirectory()) {
      out.push(...walkFiles(full, ext));
    } else if (full.endsWith(ext)) {
      out.push(full);
    }
  }
  return out;
}

describe('LLLab Design System integrity', () => {
  it('defines every CSS custom property referenced across apps/lllab/src', () => {
    const sharedTokens = readFileSync(path.join(repoRoot, 'packages/ui/src/tokens.css'), 'utf8');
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
});
