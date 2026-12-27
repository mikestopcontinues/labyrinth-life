import { describe, expect, test } from 'vitest';
import { parseCargoNormalDepsText } from '../scripts/lint-arch';
import boundariesPlugin from './boundaries.js';
import labyrinthPlugin from './labyrinth-plugin.js';
import solid2Plugin from './solid2-plugin.js';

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

describe('solid2 Oxlint plugin rules', () => {
  test('solid2/no-module-scope-signal flags top-level signals and allows component-scoped ones', () => {
    const rule = solid2Plugin.rules['no-module-scope-signal'] as unknown as RuleObject;
    expect(
      runRule(rule, '/repo/apps/lllab/src/App.tsx', [
        ['CallExpression', { callee: { type: 'Identifier', name: 'createSignal' } }],
        ['FunctionDeclaration', {}],
        ['CallExpression', { callee: { type: 'Identifier', name: 'createSignal' } }],
        ['FunctionDeclaration:exit', {}],
        ['CallExpression', { callee: { type: 'Identifier', name: 'createMemo' } }],
      ]),
    ).toEqual([
      expect.objectContaining({ messageId: 'moduleScope', data: { name: 'createSignal' } }),
      expect.objectContaining({ messageId: 'moduleScope', data: { name: 'createMemo' } }),
    ]);
  });

  test('solid2/no-removed-v1-api flags solid-js/store and removed Solid 1.x APIs', () => {
    const rule = solid2Plugin.rules['no-removed-v1-api'] as unknown as RuleObject;
    expect(
      runRule(rule, '/repo/apps/playtest/src/App.tsx', [
        ['ImportDeclaration', { source: { value: 'solid-js/store' }, specifiers: [] }],
        [
          'ImportDeclaration',
          {
            source: { value: 'solid-js' },
            specifiers: [
              { type: 'ImportSpecifier', imported: { type: 'Identifier', name: 'onMount' } },
              { type: 'ImportSpecifier', imported: { type: 'Identifier', name: 'createSignal' } },
              { type: 'ImportSpecifier', imported: { type: 'Identifier', name: 'Suspense' } },
            ],
          },
        ],
        [
          'ImportDeclaration',
          {
            source: { value: 'other-pkg' },
            specifiers: [
              { type: 'ImportSpecifier', imported: { type: 'Identifier', name: 'onMount' } },
            ],
          },
        ],
      ]),
    ).toEqual([
      expect.objectContaining({ messageId: 'removedImport', data: { source: 'solid-js/store' } }),
      expect.objectContaining({ messageId: 'removedApi', data: { name: 'onMount' } }),
      expect.objectContaining({ messageId: 'removedApi', data: { name: 'Suspense' } }),
    ]);
  });

  test('solid2/split-create-effect requires 2 args and rejects literal dummy compute', () => {
    const rule = solid2Plugin.rules['split-create-effect'] as unknown as RuleObject;
    expect(
      runRule(rule, '/repo/apps/playtest/src/App.tsx', [
        [
          'CallExpression',
          {
            callee: { type: 'Identifier', name: 'createEffect' },
            arguments: [
              { type: 'ArrowFunctionExpression', params: [], body: { type: 'BlockStatement' } },
            ],
          },
        ],
        [
          'CallExpression',
          {
            callee: { type: 'Identifier', name: 'createEffect' },
            arguments: [
              {
                type: 'ArrowFunctionExpression',
                params: [],
                body: { type: 'Literal', value: true },
              },
              { type: 'ArrowFunctionExpression', params: [], body: { type: 'BlockStatement' } },
            ],
          },
        ],
        [
          'CallExpression',
          {
            callee: { type: 'Identifier', name: 'createEffect' },
            arguments: [
              { type: 'ArrowFunctionExpression', params: [], body: { type: 'CallExpression' } },
              { type: 'ArrowFunctionExpression', params: [], body: { type: 'BlockStatement' } },
            ],
          },
        ],
      ]),
    ).toEqual([
      expect.objectContaining({ messageId: 'requireSplit' }),
      expect.objectContaining({ messageId: 'useOnSettled' }),
    ]);
  });

  test('solid2/no-undefined-server-arg flags explicit or fallback undefined passed to API functions', () => {
    const rule = solid2Plugin.rules['no-undefined-server-arg'] as unknown as RuleObject;
    expect(
      runRule(rule, '/repo/apps/lllab/src/pages/RulesPage.tsx', [
        [
          'ImportDeclaration',
          {
            source: { value: '~/lib/client/api' },
            specifiers: [{ type: 'ImportSpecifier', local: { name: 'fetchRulesData' } }],
          },
        ],
        [
          'CallExpression',
          {
            callee: { type: 'Identifier', name: 'fetchRulesData' },
            arguments: [{ type: 'Identifier', name: 'undefined' }],
          },
        ],
        [
          'CallExpression',
          {
            callee: { type: 'Identifier', name: 'fetchRulesData' },
            arguments: [
              {
                type: 'LogicalExpression',
                operator: '??',
                left: { type: 'Identifier', name: 'epoch' },
                right: { type: 'Identifier', name: 'undefined' },
              },
            ],
          },
        ],
        [
          'CallExpression',
          {
            callee: { type: 'Identifier', name: 'fetchRulesData' },
            arguments: [{ type: 'Literal', value: null }],
          },
        ],
      ]),
    ).toEqual([
      expect.objectContaining({ messageId: 'undefinedArg', data: { name: 'fetchRulesData' } }),
      expect.objectContaining({ messageId: 'undefinedArg', data: { name: 'fetchRulesData' } }),
    ]);
  });

  test('solid2/no-lowercase-jsx-events flags lowercase DOM events and allows camelCase', () => {
    const rule = solid2Plugin.rules['no-lowercase-jsx-events'] as unknown as RuleObject;
    expect(
      runRule(rule, '/repo/apps/playtest/src/App.tsx', [
        ['JSXAttribute', { name: { type: 'JSXIdentifier', name: 'onclick' } }],
        ['JSXAttribute', { name: { type: 'JSXIdentifier', name: 'onClick' } }],
        ['JSXAttribute', { name: { type: 'JSXIdentifier', name: 'onpointerdown' } }],
      ]),
    ).toEqual([
      expect.objectContaining({ messageId: 'lowercaseEvent', data: { name: 'onclick' } }),
      expect.objectContaining({ messageId: 'lowercaseEvent', data: { name: 'onpointerdown' } }),
    ]);
  });

  test('solid2/no-props-destructure flags destructured PascalCase Solid components in .tsx only', () => {
    const rule = solid2Plugin.rules['no-props-destructure'] as unknown as RuleObject;
    expect(
      runRule(rule, '/repo/apps/lllab/src/pages/RoleInsightsPage.tsx', [
        ['FunctionDeclaration', { id: { name: 'PpiTable' }, params: [{ type: 'ObjectPattern' }] }],
        [
          'FunctionDeclaration',
          { id: { name: 'GoodComp' }, params: [{ type: 'Identifier', name: 'props' }] },
        ],
        ['FunctionDeclaration', { id: { name: 'helperFn' }, params: [{ type: 'ObjectPattern' }] }],
        [
          'VariableDeclarator',
          {
            id: { type: 'Identifier', name: 'ArrowComp' },
            init: { type: 'ArrowFunctionExpression', params: [{ type: 'ObjectPattern' }] },
          },
        ],
      ]),
    ).toEqual([
      expect.objectContaining({ messageId: 'noDestructure', data: { name: 'PpiTable' } }),
      expect.objectContaining({ messageId: 'noDestructure', data: { name: 'ArrowComp' } }),
    ]);

    expect(
      runRule(rule, '/repo/apps/lllab/src/lib/domain/helper.ts', [
        ['FunctionDeclaration', { id: { name: 'NotJsx' }, params: [{ type: 'ObjectPattern' }] }],
      ]),
    ).toEqual([]);
  });

  test('solid2/no-oncleanup-in-effect-apply flags onCleanup inside onSettled/createEffect apply', () => {
    const rule = solid2Plugin.rules['no-oncleanup-in-effect-apply'] as unknown as RuleObject;

    const settledCb: Record<string, unknown> = { type: 'ArrowFunctionExpression' };
    settledCb.parent = {
      type: 'CallExpression',
      callee: { type: 'Identifier', name: 'onSettled' },
      arguments: [settledCb],
    };

    const computeCb: Record<string, unknown> = { type: 'ArrowFunctionExpression' };
    const applyCb: Record<string, unknown> = { type: 'ArrowFunctionExpression' };
    const effectCall = {
      type: 'CallExpression',
      callee: { type: 'Identifier', name: 'createEffect' },
      arguments: [computeCb, applyCb],
    };
    computeCb.parent = effectCall;
    applyCb.parent = effectCall;

    expect(
      runRule(rule, '/repo/apps/playtest/src/App.tsx', [
        // Top-level onCleanup is valid
        ['CallExpression', { callee: { type: 'Identifier', name: 'onCleanup' } }],
        // Inside onSettled apply -> invalid
        ['ArrowFunctionExpression', settledCb],
        ['CallExpression', { callee: { type: 'Identifier', name: 'onCleanup' } }],
        ['ArrowFunctionExpression:exit', settledCb],
        // Inside createEffect compute (arg 0) -> valid
        ['ArrowFunctionExpression', computeCb],
        ['CallExpression', { callee: { type: 'Identifier', name: 'onCleanup' } }],
        ['ArrowFunctionExpression:exit', computeCb],
        // Inside createEffect apply (arg 1) -> invalid
        ['ArrowFunctionExpression', applyCb],
        ['CallExpression', { callee: { type: 'Identifier', name: 'onCleanup' } }],
        ['ArrowFunctionExpression:exit', applyCb],
      ]),
    ).toEqual([
      expect.objectContaining({ messageId: 'returnCleanup', data: { parent: 'onSettled' } }),
      expect.objectContaining({ messageId: 'returnCleanup', data: { parent: 'createEffect' } }),
    ]);
  });
});

describe('lint-arch Cargo.toml dependency parser', () => {
  test('parses standard, target-scoped, inline subtable, and package-aliased normal deps', () => {
    const sampleCargoToml = `
[package]
name = "lablife-sample"
version = "0.1.0"

[dependencies]
serde = "1"
renamed = { package = "burn", version = "0.22" }

[dependencies.lablife-core]
path = "../lablife-core"

[dependencies."lablife-train"]
path = "../lablife-train"

[dependencies.alias_dep]
package = "sqlx"
version = "0.8"

[target.'cfg(target_os = "macos")'.dependencies]
core-foundation = "0.9"

[target.'cfg(target_os = "macos")'.dependencies.objc2-metal]
version = "0.3"

[target.'cfg(unix)'.dependencies."tokio"]
version = "1"

[dev-dependencies]
proptest = "1"

[dev-dependencies.reqwest]
version = "0.13"

[build-dependencies]
cc = "1"
`;
    const deps = parseCargoNormalDepsText(sampleCargoToml);
    expect(deps).toEqual(
      expect.arrayContaining([
        'serde',
        'renamed',
        'burn',
        'lablife-core',
        'lablife-train',
        'alias_dep',
        'sqlx',
        'core-foundation',
        'objc2-metal',
        'tokio',
      ]),
    );
    expect(deps).not.toContain('proptest');
    expect(deps).not.toContain('reqwest');
    expect(deps).not.toContain('cc');
  });
});
