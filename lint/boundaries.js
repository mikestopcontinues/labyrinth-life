import { definePlugin, defineRule } from 'vite-plus/lint/plugins';

const noClientServerImport = defineRule({
  meta: {
    type: 'problem',
    messages: {
      forbidden:
        'Client/shared module cannot import server or Node-only module "{{source}}"; call the Rust HTTP API instead.',
    },
  },
  create(context) {
    const filename = (context.filename ?? '').replaceAll('\\', '/');
    const isLllabClient =
      filename.includes('/apps/lllab/src/') &&
      !filename.endsWith('.test.ts') &&
      !filename.endsWith('.test.tsx');
    const isPlaytestClient =
      filename.includes('/apps/playtest/src/') && !filename.includes('/apps/playtest/src/server/');

    if (!isLllabClient && !isPlaytestClient) return {};

    const checkSource = (node) => {
      if (!node || typeof node.value !== 'string') return;
      const source = node.value;
      if (isLllabClient) {
        const isForbidden =
          source === 'virtual:solid-env/server' ||
          source === 'server-only' ||
          source.startsWith('node:') ||
          source.startsWith('~/lib/server/') ||
          source.includes('/lib/server/');
        if (isForbidden) {
          context.report({ node, messageId: 'forbidden', data: { source } });
        }
      } else if (isPlaytestClient) {
        if (
          source === './server' ||
          source.startsWith('./server/') ||
          source.includes('/server/')
        ) {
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
    };
  },
});

export default definePlugin({
  meta: { name: 'lllab' },
  rules: {
    'no-client-server-import': noClientServerImport,
  },
});
