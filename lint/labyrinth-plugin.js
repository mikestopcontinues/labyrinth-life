import path from 'node:path';
import { definePlugin, defineRule } from 'vite-plus/lint/plugins';

const HARDCODED_PATH_PATTERNS = [
  { re: /\/Users\/[A-Za-z0-9._-]+\//, label: 'machine-local /Users/ path' },
  { re: /\.gemini\/antigravity\/brain/, label: 'agent brain directory path' },
  { re: /\.\.\/labyrinth-life-/, label: 'sibling worktree path' },
];

function extractStaticModuleSpecifier(node) {
  if (!node) return null;
  if (typeof node.value === 'string') return node.value;
  if (
    node.type === 'TemplateLiteral' &&
    (node.expressions?.length ?? 0) === 0 &&
    node.quasis?.length === 1
  ) {
    return node.quasis[0]?.value?.cooked ?? node.quasis[0]?.value?.raw ?? null;
  }
  return null;
}

const noThrowInPure = defineRule({
  meta: {
    type: 'problem',
    docs: {
      description:
        'Disallow throwing exceptions inside pure domain/utility modules; return typed Result values instead.',
    },
    messages: {
      noThrow: 'Pure modules must not throw; return a typed Result or fallback value instead.',
    },
  },
  create(context) {
    return {
      ThrowStatement(node) {
        context.report({ node, messageId: 'noThrow' });
      },
    };
  },
});

const noImportTimeSideEffects = defineRule({
  meta: {
    type: 'problem',
    docs: {
      description:
        'Disallow top-level call expressions in library modules to keep imports side-effect free.',
    },
    messages: {
      sideEffect:
        'Avoid import-time side effects in library modules; move executable entrypoints into CLI files.',
    },
  },
  create(context) {
    return {
      'Program > ExpressionStatement'(node) {
        if (
          node.expression?.type === 'CallExpression' ||
          (node.expression?.type === 'UnaryExpression' &&
            node.expression.operator === 'void' &&
            node.expression.argument?.type === 'CallExpression')
        ) {
          context.report({ node, messageId: 'sideEffect' });
        }
      },
    };
  },
});

const enforceWorkspaceDag = defineRule({
  meta: {
    type: 'problem',
    docs: {
      description:
        'Enforce strictly acyclic workspace package/app boundaries across apps/* and packages/*.',
    },
    messages: {
      crossApp: 'App "{{app}}" cannot import from sibling app via "{{source}}".',
      pkgToApp: 'Workspace package "{{pkg}}" cannot depend on app module "{{source}}".',
      contractLeaf:
        '@lablife/contract is a strict leaf contract package and cannot import "{{source}}".',
      uiBoundary:
        '@lablife/ui can only depend on @lablife/contract (not "{{source}}") to stay zero-WASM and portable.',
      nodeBuiltin:
        '@lablife/{{pkg}} must stay browser/WASM-portable and cannot import Node built-in "{{source}}".',
    },
  },
  create(context) {
    const rawFilename = (context.filename ?? '').replaceAll('\\', '/');
    const filename = rawFilename.startsWith('/') ? rawFilename : `/${rawFilename}`;
    const isPlaytest = filename.includes('/apps/playtest/');
    const isLllab = filename.includes('/apps/lllab/');
    const pkgMatch = filename.match(/\/packages\/([^/]+)\//);
    const pkgName = pkgMatch?.[1] ?? null;
    const isTestFile =
      filename.endsWith('.test.ts') ||
      filename.endsWith('.test.tsx') ||
      filename.endsWith('.mock.ts');

    if (!isPlaytest && !isLllab && !pkgName) return {};

    const fileDir = path.posix.dirname(filename);

    const checkSource = (node) => {
      const source = extractStaticModuleSpecifier(node);
      if (source === null) return;

      const resolved =
        source.startsWith('./') || source.startsWith('../')
          ? path.posix.normalize(`${fileDir}/${source}`)
          : null;
      const targetPkgMatch = resolved?.match(/\/packages\/([^/]+)(?:\/|$)/);
      const targetPkg = targetPkgMatch?.[1] ?? null;

      if (
        isPlaytest &&
        (source.includes('/apps/lllab') ||
          source.startsWith('@lablife/lllab') ||
          resolved?.includes('/apps/lllab/') ||
          resolved?.endsWith('/apps/lllab'))
      ) {
        context.report({ node, messageId: 'crossApp', data: { app: 'playtest', source } });
        return;
      }
      if (
        isLllab &&
        (source.includes('/apps/playtest') ||
          source.startsWith('@lablife/playtest') ||
          resolved?.includes('/apps/playtest/') ||
          resolved?.endsWith('/apps/playtest'))
      ) {
        context.report({ node, messageId: 'crossApp', data: { app: 'lllab', source } });
        return;
      }
      if (pkgName) {
        if (
          source.includes('/apps/') ||
          source.startsWith('@lablife/playtest') ||
          source.startsWith('@lablife/lllab') ||
          resolved?.includes('/apps/')
        ) {
          context.report({ node, messageId: 'pkgToApp', data: { pkg: pkgName, source } });
          return;
        }
        if (
          (pkgName === 'contract' || pkgName === 'ui') &&
          filename.includes(`/packages/${pkgName}/src/`) &&
          !isTestFile &&
          source.startsWith('node:')
        ) {
          context.report({ node, messageId: 'nodeBuiltin', data: { pkg: pkgName, source } });
          return;
        }
        if (
          pkgName === 'contract' &&
          (source.startsWith('@lablife/') || (targetPkg !== null && targetPkg !== 'contract'))
        ) {
          context.report({ node, messageId: 'contractLeaf', data: { source } });
          return;
        }
        if (
          pkgName === 'ui' &&
          ((source.startsWith('@lablife/') &&
            source !== '@lablife/contract' &&
            !source.startsWith('@lablife/contract/')) ||
            (targetPkg !== null && targetPkg !== 'ui' && targetPkg !== 'contract'))
        ) {
          context.report({ node, messageId: 'uiBoundary', data: { source } });
        }
      }
    };

    return {
      ImportDeclaration(node) {
        checkSource(node.source);
      },
      ExportAllDeclaration(node) {
        checkSource(node.source);
      },
      ExportNamedDeclaration(node) {
        checkSource(node.source);
      },
      ImportExpression(node) {
        checkSource(node.source);
      },
      CallExpression(node) {
        if (
          node.callee?.type === 'Identifier' &&
          node.callee.name === 'require' &&
          (node.arguments?.length ?? 0) > 0
        ) {
          checkSource(node.arguments[0]);
        }
      },
    };
  },
});

const noHardcodedPaths = defineRule({
  meta: {
    type: 'problem',
    docs: {
      description:
        'Disallow hardcoded developer machine paths, brain scratch paths, or sibling worktree paths.',
    },
    messages: {
      hardcodedPath:
        'Do not hardcode {{label}} in source code; resolve relative to repo root or environment config.',
    },
  },
  create(context) {
    const checkValue = (node, text) => {
      if (typeof text !== 'string' || text.length === 0) return;
      for (const { re, label } of HARDCODED_PATH_PATTERNS) {
        if (re.test(text)) {
          context.report({ node, messageId: 'hardcodedPath', data: { label } });
          return;
        }
      }
    };

    return {
      Literal(node) {
        if (typeof node.value === 'string') {
          checkValue(node, node.value);
        }
      },
      TemplateElement(node) {
        checkValue(node, node.value?.raw ?? '');
      },
    };
  },
});

export default definePlugin({
  meta: { name: 'labyrinth' },
  rules: {
    'no-throw-in-pure': noThrowInPure,
    'no-import-time-side-effects': noImportTimeSideEffects,
    'enforce-workspace-dag': enforceWorkspaceDag,
    'no-hardcoded-paths': noHardcodedPaths,
  },
});
