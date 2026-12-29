import { describe, expect, test } from 'vitest';
import { isExcludedWalkDir, parseCargoNormalDepsText } from '../scripts/lint-arch';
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

function member(obj: string, ...props: readonly string[]): Record<string, unknown> {
  let node: Record<string, unknown> = { type: 'Identifier', name: obj };
  for (const prop of props) {
    node = {
      type: 'MemberExpression',
      computed: false,
      object: node,
      property: { type: 'Identifier', name: prop },
    };
  }
  return node;
}

describe('custom Oxlint architecture & boundary plugins', () => {
  test('labyrinth/no-throw-in-pure reports throw statements', () => {
    const rule = labyrinthPlugin.rules['no-throw-in-pure'] as unknown as RuleObject;
    expect(runRule(rule, '/repo/packages/contract/src/axes.ts', [['ThrowStatement', {}]])).toEqual([
      expect.objectContaining({ messageId: 'noThrow' }),
    ]);
    expect(runRule(rule, '/repo/packages/contract/src/axes.ts', [])).toEqual([]);
  });

  test('labyrinth/no-import-time-side-effects flags top-level calls and side-effectful initializers while allowing pure builders', () => {
    const rule = labyrinthPlugin.rules['no-import-time-side-effects'] as unknown as RuleObject;

    const exprCall = {
      type: 'CallExpression',
      callee: member('JSON', 'parse'),
      arguments: [],
    };

    expect(
      runRule(rule, '/repo/packages/engine/src/example.ts', [
        // Imports for named valibot / node:fs checks
        [
          'ImportDeclaration',
          {
            source: { value: 'valibot' },
            specifiers: [
              {
                type: 'ImportSpecifier',
                imported: { type: 'Identifier', name: 'parse' },
                local: { name: 'vParse' },
              },
            ],
          },
        ],
        [
          'ImportDeclaration',
          {
            source: { value: 'node:fs' },
            specifiers: [
              { type: 'ImportDefaultSpecifier', local: { name: 'fsMod' } },
              {
                type: 'ImportSpecifier',
                imported: { type: 'Identifier', name: 'readFileSync' },
                local: { name: 'readFileSync' },
              },
            ],
          },
        ],
        // Top-level ExpressionStatement reported once even when its child CallExpression is visited
        ['Program > ExpressionStatement', { expression: exprCall }],
        ['CallExpression', exprCall],
        // Top-level side-effectful initializers
        ['CallExpression', { callee: member('JSON', 'parse') }],
        ['CallExpression', { callee: member('globalThis', 'JSON', 'parse') }],
        ['CallExpression', { callee: member('v', 'parse') }],
        ['CallExpression', { callee: member('v', 'safeParse') }],
        ['CallExpression', { callee: { type: 'Identifier', name: 'vParse' } }],
        ['CallExpression', { callee: member('fs', 'readFileSync') }],
        ['CallExpression', { callee: member('fs', 'promises', 'readFile') }],
        ['CallExpression', { callee: member('fsMod', 'existsSync') }],
        ['CallExpression', { callee: { type: 'Identifier', name: 'readFileSync' } }],
        ['CallExpression', { callee: { type: 'Identifier', name: 'fetch' } }],
        ['NewExpression', { callee: { type: 'Identifier', name: 'Date' } }],
        ['NewExpression', { callee: member('globalThis', 'Date') }],
        ['CallExpression', { callee: member('Date', 'now') }],
        ['CallExpression', { callee: member('Math', 'random') }],
        ['CallExpression', { callee: member('document', 'querySelector') }],
        ['CallExpression', { callee: member('document', 'body', 'appendChild') }],
        ['CallExpression', { callee: member('window', 'matchMedia') }],
        ['CallExpression', { callee: member('localStorage', 'getItem') }],
        ['CallExpression', { callee: member('process', 'exit') }],
        // Pure builders & factories at top level are allowed
        ['CallExpression', { callee: member('v', 'object') }],
        ['NewExpression', { callee: { type: 'Identifier', name: 'Set' } }],
        ['NewExpression', { callee: { type: 'Identifier', name: 'Map' } }],
        ['CallExpression', { callee: { type: 'Identifier', name: 'createSignal' } }],
        ['CallExpression', { callee: { type: 'Identifier', name: 'buildHelper' } }],
        // Lazy calls inside functions / non-static class fields are allowed
        ['ArrowFunctionExpression', {}],
        ['CallExpression', { callee: member('JSON', 'parse') }],
        ['CallExpression', { callee: member('v', 'parse') }],
        ['NewExpression', { callee: { type: 'Identifier', name: 'Date' } }],
        ['ArrowFunctionExpression:exit', {}],
        ['PropertyDefinition', { static: false }],
        ['NewExpression', { callee: { type: 'Identifier', name: 'Date' } }],
        ['PropertyDefinition:exit', { static: false }],
      ]),
    ).toEqual([
      expect.objectContaining({ messageId: 'sideEffect' }),
      expect.objectContaining({ messageId: 'sideEffectInit', data: { callee: 'JSON.parse()' } }),
      expect.objectContaining({ messageId: 'sideEffectInit', data: { callee: 'JSON.parse()' } }),
      expect.objectContaining({ messageId: 'sideEffectInit', data: { callee: 'v.parse()' } }),
      expect.objectContaining({ messageId: 'sideEffectInit', data: { callee: 'v.safeParse()' } }),
      expect.objectContaining({ messageId: 'sideEffectInit', data: { callee: 'vParse()' } }),
      expect.objectContaining({
        messageId: 'sideEffectInit',
        data: { callee: 'fs.readFileSync()' },
      }),
      expect.objectContaining({
        messageId: 'sideEffectInit',
        data: { callee: 'fs.promises.readFile()' },
      }),
      expect.objectContaining({
        messageId: 'sideEffectInit',
        data: { callee: 'fsMod.existsSync()' },
      }),
      expect.objectContaining({ messageId: 'sideEffectInit', data: { callee: 'readFileSync()' } }),
      expect.objectContaining({ messageId: 'sideEffectInit', data: { callee: 'fetch()' } }),
      expect.objectContaining({ messageId: 'sideEffectInit', data: { callee: 'new Date()' } }),
      expect.objectContaining({ messageId: 'sideEffectInit', data: { callee: 'new Date()' } }),
      expect.objectContaining({ messageId: 'sideEffectInit', data: { callee: 'Date.now()' } }),
      expect.objectContaining({ messageId: 'sideEffectInit', data: { callee: 'Math.random()' } }),
      expect.objectContaining({
        messageId: 'sideEffectInit',
        data: { callee: 'document.querySelector()' },
      }),
      expect.objectContaining({
        messageId: 'sideEffectInit',
        data: { callee: 'document.body.appendChild()' },
      }),
      expect.objectContaining({
        messageId: 'sideEffectInit',
        data: { callee: 'window.matchMedia()' },
      }),
      expect.objectContaining({
        messageId: 'sideEffectInit',
        data: { callee: 'localStorage.getItem()' },
      }),
      expect.objectContaining({ messageId: 'sideEffectInit', data: { callee: 'process.exit()' } }),
    ]);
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

    // Dynamic import(), require(), and relative cross-app/cross-package bypasses
    expect(
      runRule(rule, '/repo/apps/playtest/src/App.tsx', [
        ['ImportExpression', { source: { value: '@lablife/lllab' } }],
        [
          'CallExpression',
          {
            callee: { type: 'Identifier', name: 'require' },
            arguments: [{ value: '../../lllab/src/pages/RulesPage' }],
          },
        ],
        ['ImportDeclaration', { source: { value: '../../lllab/src/App' } }],
      ]),
    ).toEqual([
      expect.objectContaining({
        messageId: 'crossApp',
        data: { app: 'playtest', source: '@lablife/lllab' },
      }),
      expect.objectContaining({ messageId: 'crossApp' }),
      expect.objectContaining({ messageId: 'crossApp' }),
    ]);

    expect(
      runRule(rule, '/repo/apps/lllab/src/pages/RulesPage.tsx', [
        ['ImportExpression', { source: { value: '../../../playtest/src/search' } }],
      ]),
    ).toEqual([
      expect.objectContaining({
        messageId: 'crossApp',
        data: { app: 'lllab', source: '../../../playtest/src/search' },
      }),
    ]);

    expect(
      runRule(rule, '/repo/packages/ui/src/CardSvg.tsx', [
        ['ImportDeclaration', { source: { value: '../../engine/src/deck' } }],
        ['ImportExpression', { source: { value: 'node:fs' } }],
        ['ImportDeclaration', { source: { value: './CornerPentagon' } }],
      ]),
    ).toEqual([
      expect.objectContaining({ messageId: 'uiBoundary' }),
      expect.objectContaining({ messageId: 'nodeBuiltin', data: { pkg: 'ui', source: 'node:fs' } }),
    ]);

    expect(
      runRule(rule, '/repo/packages/contract/src/index.ts', [
        ['ImportDeclaration', { source: { value: '../../ui/src/CardSvg' } }],
        ['ImportDeclaration', { source: { value: 'node:path' } }],
        ['ImportDeclaration', { source: { value: './generated/types' } }],
      ]),
    ).toEqual([
      expect.objectContaining({ messageId: 'contractLeaf' }),
      expect.objectContaining({
        messageId: 'nodeBuiltin',
        data: { pkg: 'contract', source: 'node:path' },
      }),
    ]);

    // node:* remains allowed in test files under contract/ui
    expect(
      runRule(rule, '/repo/packages/contract/src/axes.test.ts', [
        ['ImportDeclaration', { source: { value: 'node:fs' } }],
      ]),
    ).toEqual([]);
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

    // Relative ../server, dynamic import(), require(), and node:/server-only in playtest & ui
    expect(
      runRule(rule, '/repo/apps/playtest/src/controllers/usePlaySession.ts', [
        ['ImportDeclaration', { source: { value: '../server' } }],
        ['ImportExpression', { source: { value: '../server/deckApi' } }],
        [
          'CallExpression',
          {
            callee: { type: 'Identifier', name: 'require' },
            arguments: [{ value: 'node:fs' }],
          },
        ],
        ['ImportDeclaration', { source: { value: 'server-only' } }],
        ['ImportDeclaration', { source: { value: 'virtual:solid-env/server' } }],
      ]),
    ).toHaveLength(5);

    expect(
      runRule(rule, '/repo/packages/ui/src/CardSvg.tsx', [
        ['ImportDeclaration', { source: { value: 'node:path' } }],
        ['ImportExpression', { source: { value: 'server-only' } }],
        ['ImportDeclaration', { source: { value: 'virtual:solid-env/server' } }],
      ]),
    ).toHaveLength(3);

    // Server dir and tests are exempt
    expect(
      runRule(rule, '/repo/apps/playtest/src/server/deckApi.ts', [
        ['ImportDeclaration', { source: { value: 'node:fs/promises' } }],
      ]),
    ).toEqual([]);
    expect(
      runRule(rule, '/repo/apps/playtest/src/components/useHexBoardCamera.test.ts', [
        ['ImportDeclaration', { source: { value: 'node:path' } }],
      ]),
    ).toEqual([]);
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
        ['ImportDeclaration', { source: { value: 'solid-js/web' }, specifiers: [] }],
        ['ExportNamedDeclaration', { source: { value: 'solid-js/store' }, specifiers: [] }],
        ['ExportAllDeclaration', { source: { value: 'solid-js/store' } }],
        ['ImportExpression', { source: { value: 'solid-js/store' } }],
        ['ImportExpression', { source: { value: 'solid-js/web' } }],
      ]),
    ).toEqual([
      expect.objectContaining({ messageId: 'removedImport', data: { source: 'solid-js/store' } }),
      expect.objectContaining({ messageId: 'removedApi', data: { name: 'onMount' } }),
      expect.objectContaining({ messageId: 'removedApi', data: { name: 'Suspense' } }),
      expect.objectContaining({ messageId: 'removedImport', data: { source: 'solid-js/web' } }),
      expect.objectContaining({ messageId: 'removedImport', data: { source: 'solid-js/store' } }),
      expect.objectContaining({ messageId: 'removedImport', data: { source: 'solid-js/store' } }),
      expect.objectContaining({ messageId: 'removedImport', data: { source: 'solid-js/store' } }),
      expect.objectContaining({ messageId: 'removedImport', data: { source: 'solid-js/web' } }),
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
        // Additional constant dummy computes: () => undefined, () => void 0, () => [], () => ({})
        [
          'CallExpression',
          {
            callee: { type: 'Identifier', name: 'createEffect' },
            arguments: [
              {
                type: 'ArrowFunctionExpression',
                params: [],
                body: { type: 'Identifier', name: 'undefined' },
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
              {
                type: 'ArrowFunctionExpression',
                params: [],
                body: {
                  type: 'UnaryExpression',
                  operator: 'void',
                  argument: { type: 'Literal', value: 0 },
                },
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
              {
                type: 'ArrowFunctionExpression',
                params: [],
                body: { type: 'ArrayExpression', elements: [] },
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
              {
                type: 'ArrowFunctionExpression',
                params: [],
                body: { type: 'ObjectExpression', properties: [] },
              },
              { type: 'ArrowFunctionExpression', params: [], body: { type: 'BlockStatement' } },
            ],
          },
        ],
        // Non-constant void expression tracking a signal is valid
        [
          'CallExpression',
          {
            callee: { type: 'Identifier', name: 'createEffect' },
            arguments: [
              {
                type: 'ArrowFunctionExpression',
                params: [],
                body: {
                  type: 'UnaryExpression',
                  operator: 'void',
                  argument: { type: 'CallExpression' },
                },
              },
              { type: 'ArrowFunctionExpression', params: [], body: { type: 'BlockStatement' } },
            ],
          },
        ],
      ]),
    ).toEqual([
      expect.objectContaining({ messageId: 'requireSplit' }),
      expect.objectContaining({ messageId: 'useOnSettled' }),
      expect.objectContaining({ messageId: 'useOnSettled' }),
      expect.objectContaining({ messageId: 'useOnSettled' }),
      expect.objectContaining({ messageId: 'useOnSettled' }),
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

    // Relative ./api and ../client/api imports, void 0, and ternary returning undefined
    expect(
      runRule(rule, '/repo/apps/lllab/src/lib/client/queries.ts', [
        [
          'ImportDeclaration',
          {
            source: { value: './api' },
            specifiers: [{ type: 'ImportSpecifier', local: { name: 'fetchSoloData' } }],
          },
        ],
        [
          'CallExpression',
          {
            callee: { type: 'Identifier', name: 'fetchSoloData' },
            arguments: [
              {
                type: 'UnaryExpression',
                operator: 'void',
                argument: { type: 'Literal', value: 0 },
              },
            ],
          },
        ],
        [
          'CallExpression',
          {
            callee: { type: 'Identifier', name: 'fetchSoloData' },
            arguments: [
              {
                type: 'ConditionalExpression',
                test: { type: 'Identifier', name: 'hasDataset' },
                consequent: { type: 'Literal', value: 'wave5' },
                alternate: { type: 'Identifier', name: 'undefined' },
              },
            ],
          },
        ],
        [
          'CallExpression',
          {
            callee: { type: 'Identifier', name: 'fetchSoloData' },
            arguments: [
              {
                type: 'ConditionalExpression',
                test: { type: 'Identifier', name: 'hasDataset' },
                consequent: { type: 'Literal', value: 'wave5' },
                alternate: { type: 'Literal', value: null },
              },
            ],
          },
        ],
      ]),
    ).toEqual([
      expect.objectContaining({ messageId: 'undefinedArg', data: { name: 'fetchSoloData' } }),
      expect.objectContaining({ messageId: 'undefinedArg', data: { name: 'fetchSoloData' } }),
    ]);

    expect(
      runRule(rule, '/repo/apps/lllab/src/lib/components/Toolbar.tsx', [
        [
          'ImportDeclaration',
          {
            source: { value: '../client/api' },
            specifiers: [{ type: 'ImportSpecifier', local: { name: 'fetchIconStudioData' } }],
          },
        ],
        [
          'CallExpression',
          {
            callee: { type: 'Identifier', name: 'fetchIconStudioData' },
            arguments: [{ type: 'Identifier', name: 'undefined' }],
          },
        ],
      ]),
    ).toEqual([
      expect.objectContaining({
        messageId: 'undefinedArg',
        data: { name: 'fetchIconStudioData' },
      }),
    ]);
  });

  test('solid2/no-lowercase-jsx-events flags lowercase DOM events and allows camelCase', () => {
    const rule = solid2Plugin.rules['no-lowercase-jsx-events'] as unknown as RuleObject;
    expect(
      runRule(rule, '/repo/apps/playtest/src/App.tsx', [
        ['JSXAttribute', { name: { type: 'JSXIdentifier', name: 'onclick' } }],
        ['JSXAttribute', { name: { type: 'JSXIdentifier', name: 'onClick' } }],
        ['JSXAttribute', { name: { type: 'JSXIdentifier', name: 'onpointerdown' } }],
        ['JSXAttribute', { name: { type: 'JSXIdentifier', name: 'ontouchstart' } }],
        ['JSXAttribute', { name: { type: 'JSXIdentifier', name: 'oncontextmenu' } }],
        ['JSXAttribute', { name: { type: 'JSXIdentifier', name: 'onanimationend' } }],
        ['JSXAttribute', { name: { type: 'JSXIdentifier', name: 'once' } }],
      ]),
    ).toEqual([
      expect.objectContaining({ messageId: 'lowercaseEvent', data: { name: 'onclick' } }),
      expect.objectContaining({ messageId: 'lowercaseEvent', data: { name: 'onpointerdown' } }),
      expect.objectContaining({ messageId: 'lowercaseEvent', data: { name: 'ontouchstart' } }),
      expect.objectContaining({ messageId: 'lowercaseEvent', data: { name: 'oncontextmenu' } }),
      expect.objectContaining({ messageId: 'lowercaseEvent', data: { name: 'onanimationend' } }),
    ]);
  });

  test('solid2/no-props-destructure flags destructured PascalCase Solid components in .tsx only', () => {
    const rule = solid2Plugin.rules['no-props-destructure'] as unknown as RuleObject;
    expect(
      runRule(rule, '/repo/apps/lllab/src/pages/RoleInsightsPage.tsx', [
        ['FunctionDeclaration', { id: { name: 'PpiTable' }, params: [{ type: 'ObjectPattern' }] }],
        [
          'FunctionDeclaration',
          {
            id: { name: 'DefaultedComp' },
            params: [{ type: 'AssignmentPattern', left: { type: 'ObjectPattern' } }],
          },
        ],
        [
          'ExportDefaultDeclaration',
          {
            declaration: {
              type: 'FunctionDeclaration',
              id: null,
              params: [{ type: 'ObjectPattern' }],
            },
          },
        ],
        [
          'ExportDefaultDeclaration',
          {
            declaration: {
              type: 'ArrowFunctionExpression',
              params: [{ type: 'AssignmentPattern', left: { type: 'ObjectPattern' } }],
            },
          },
        ],
        [
          'ExportDefaultDeclaration',
          {
            declaration: {
              type: 'FunctionDeclaration',
              id: null,
              params: [{ type: 'Identifier', name: 'props' }],
            },
          },
        ],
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
      expect.objectContaining({ messageId: 'noDestructure', data: { name: 'DefaultedComp' } }),
      expect.objectContaining({ messageId: 'noDestructure', data: { name: 'default export' } }),
      expect.objectContaining({ messageId: 'noDestructure', data: { name: 'default export' } }),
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

  test('parses TOML 1.0 dotted keys, quoted strings with #, and ignores commented packages', () => {
    const dottedCargoToml = `
[dependencies]
burn.workspace = true
"lablife-train".path = "../lablife-train"
aliased.package = "sqlx"
aliased.version = "0.8"
safe = { path = "../dir#with-hash" } # package = "fake-from-comment"

[target.'cfg(feature = "a#b")'.dependencies]
"objc2-metal".workspace = true
tricky = { path = "../p#1", package = "axum" }

[target.'cfg(unix)']
dependencies.tokio.version = "1"
`;
    const deps = parseCargoNormalDepsText(dottedCargoToml);
    expect(deps).toEqual(
      expect.arrayContaining([
        'burn',
        'lablife-train',
        'aliased',
        'sqlx',
        'safe',
        'objc2-metal',
        'tricky',
        'axum',
        'tokio',
      ]),
    );
    expect(deps).not.toContain('fake-from-comment');
  });

  test('isExcludedWalkDir excludes only explicit generated/build paths and standard tool dirs', () => {
    expect(isExcludedWalkDir('packages/contract/src/generated', 'generated')).toBe(true);
    expect(isExcludedWalkDir('packages/engine/dist-wasm', 'dist-wasm')).toBe(true);
    expect(isExcludedWalkDir('crates/lablife-worker/pkg', 'pkg')).toBe(true);
    expect(isExcludedWalkDir('apps/playtest/dist', 'dist')).toBe(true);
    expect(isExcludedWalkDir('apps/lllab/dist', 'dist')).toBe(true);
    expect(isExcludedWalkDir('apps/lllab/node_modules', 'node_modules')).toBe(true);

    // Arbitrary directories named generated/dist/pkg inside src must NOT be skipped
    expect(isExcludedWalkDir('apps/lllab/src/generated', 'generated')).toBe(false);
    expect(isExcludedWalkDir('apps/playtest/src/pkg', 'pkg')).toBe(false);
    expect(isExcludedWalkDir('packages/ui/src/dist', 'dist')).toBe(false);
  });
});
