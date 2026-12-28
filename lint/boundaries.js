import path from 'node:path';
import { definePlugin, defineRule } from 'vite-plus/lint/plugins';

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

const noClientServerImport = defineRule({
  meta: {
    type: 'problem',
    messages: {
      forbidden:
        'Client/shared module cannot import server or Node-only module "{{source}}"; call the Rust HTTP API instead.',
    },
  },
  create(context) {
    const rawFilename = (context.filename ?? '').replaceAll('\\', '/');
    const filename = rawFilename.startsWith('/') ? rawFilename : `/${rawFilename}`;
    const isTestFile =
      filename.endsWith('.test.ts') ||
      filename.endsWith('.test.tsx') ||
      filename.endsWith('.mock.ts');
    const isLllabClient = filename.includes('/apps/lllab/src/') && !isTestFile;
    const isPlaytestClient =
      filename.includes('/apps/playtest/src/') &&
      !filename.includes('/apps/playtest/src/server/') &&
      !isTestFile;
    const isUiPackage = filename.includes('/packages/ui/src/') && !isTestFile;

    if (!isLllabClient && !isPlaytestClient && !isUiPackage) return {};

    const fileDir = path.posix.dirname(filename);

    const checkSource = (node) => {
      const source = extractStaticModuleSpecifier(node);
      if (source === null) return;

      const resolved =
        source.startsWith('./') || source.startsWith('../')
          ? path.posix.normalize(`${fileDir}/${source}`)
          : null;

      if (
        source === 'virtual:solid-env/server' ||
        source === 'server-only' ||
        source.startsWith('node:')
      ) {
        context.report({ node, messageId: 'forbidden', data: { source } });
        return;
      }

      if (isLllabClient) {
        const isForbidden =
          source === '~/lib/server' ||
          source.startsWith('~/lib/server/') ||
          source.includes('/lib/server/') ||
          source.endsWith('/lib/server') ||
          Boolean(
            resolved &&
            (resolved.includes('/apps/lllab/src/lib/server/') ||
              resolved.endsWith('/apps/lllab/src/lib/server')),
          );
        if (isForbidden) {
          context.report({ node, messageId: 'forbidden', data: { source } });
        }
      } else if (isPlaytestClient) {
        const isForbidden =
          source === './server' ||
          source.startsWith('./server/') ||
          source === '../server' ||
          source.startsWith('../server/') ||
          source.includes('/server/') ||
          source.endsWith('/server') ||
          Boolean(
            resolved &&
            (resolved.includes('/apps/playtest/src/server/') ||
              resolved.endsWith('/apps/playtest/src/server')),
          );
        if (isForbidden) {
          context.report({ node, messageId: 'forbidden', data: { source } });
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

export default definePlugin({
  meta: { name: 'lllab' },
  rules: {
    'no-client-server-import': noClientServerImport,
  },
});
