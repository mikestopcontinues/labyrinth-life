import { describe, expect, test } from 'vitest';
import boundariesPlugin from './boundaries.js';
import labyrinthPlugin from './labyrinth-plugin.js';

type ReportEntry = {
  readonly messageId: string;
  readonly data?: Record<string, string>;
};

type AstVisitor = Record<string, (node: Record<string, unknown>) => void>;

type RuleObject = {
  create: (context: { filename: string; report: (entry: ReportEntry) => void }) => AstVisitor;
};

function runRule(
  rule: RuleObject,
  filename: string,
  events: readonly (readonly [string, Record<string, unknown>])[],
): ReportEntry[] {
  const reports: ReportEntry[] = [];
  const visitor = rule.create({
    filename,
    report: (entry) => reports.push(entry),
  });
  for (const [handler, node] of events) {
    visitor[handler]?.(node);
  }
  return reports;
}

describe('custom Oxlint architecture & boundary plugins', () => {
  test('labyrinth/no-throw-in-pure reports throw statements', () => {
    const rule = labyrinthPlugin.rules['no-throw-in-pure'] as unknown as RuleObject;
    expect(runRule(rule, '/repo/packages/contract/src/axes.ts', [['ThrowStatement', {}]])).toEqual([
      expect.objectContaining({ messageId: 'noThrow' }),
    ]);
    expect(runRule(rule, '/repo/packages/contract/src/axes.ts', [])).toEqual([]);
  });

  test('labyrinth/enforce-workspace-dag enforces acyclic app/package boundaries', () => {
    const rule = labyrinthPlugin.rules['enforce-workspace-dag'] as unknown as RuleObject;

    expect(
      runRule(rule, '/repo/apps/playtest/src/App.tsx', [
        ['ImportDeclaration', { source: { value: '@lablife/lllab' } }],
      ]),
    ).toEqual([expect.objectContaining({ messageId: 'crossApp' })]);

    expect(
      runRule(rule, '/repo/packages/ui/src/CardSvg.tsx', [
        ['ImportDeclaration', { source: { value: '@lablife/contract' } }],
      ]),
    ).toEqual([]);

    expect(
      runRule(rule, '/repo/packages/ui/src/CardSvg.tsx', [
        ['ImportDeclaration', { source: { value: '@lablife/engine' } }],
      ]),
    ).toEqual([expect.objectContaining({ messageId: 'uiBoundary' })]);

    expect(
      runRule(rule, '/repo/packages/contract/src/index.ts', [
        ['ImportDeclaration', { source: { value: '@lablife/ui' } }],
      ]),
    ).toEqual([expect.objectContaining({ messageId: 'contractLeaf' })]);

    expect(
      runRule(rule, '/repo/packages/engine/src/deck.ts', [
        ['ImportDeclaration', { source: { value: '../../apps/playtest/src/search' } }],
      ]),
    ).toEqual([expect.objectContaining({ messageId: 'pkgToApp' })]);
  });

  test('labyrinth/no-hardcoded-paths flags machine, brain, and sibling worktree paths', () => {
    const rule = labyrinthPlugin.rules['no-hardcoded-paths'] as unknown as RuleObject;
    const usersPath = ['', 'Users', 'alice', 'project'].join('/');
    const brainPath = ['.gemini', 'antigravity', 'brain', 'abc'].join('/');
    const worktreePath = ['..', 'labyrinth-life-solo', 'data'].join('/');

    expect(
      runRule(rule, '/repo/apps/lllab/src/lib/client/api.ts', [
        ['Literal', { value: usersPath }],
        ['TemplateElement', { value: { raw: brainPath } }],
        ['Literal', { value: worktreePath }],
        ['Literal', { value: 'data/models/manifest.toml' }],
      ]),
    ).toHaveLength(3);
  });

  test('lllab/no-client-server-import enforces pure SPA boundary in LLLab and Playtest', () => {
    const rule = boundariesPlugin.rules['no-client-server-import'] as unknown as RuleObject;

    expect(
      runRule(rule, '/repo/apps/lllab/src/pages/RulesPage.tsx', [
        ['ImportDeclaration', { source: { value: '~/lib/server/data' } }],
        ['ImportDeclaration', { source: { value: 'virtual:solid-env/server' } }],
        ['ImportDeclaration', { source: { value: 'node:fs' } }],
        ['ImportDeclaration', { source: { value: '~/lib/client/api' } }],
      ]),
    ).toHaveLength(3);

    expect(
      runRule(rule, '/repo/apps/playtest/src/pages/PlayPage.tsx', [
        ['ImportDeclaration', { source: { value: '../server/deckStore' } }],
        ['ImportDeclaration', { source: { value: '../search' } }],
      ]),
    ).toHaveLength(1);
  });
});
