import { definePlugin, defineRule } from 'vite-plus/lint/plugins';

const SVELTEKIT_PREFIXES = ['$lib', '$app', '$env'];

const noSveltekitAlias = defineRule({
  meta: {
    type: 'problem',
    messages: {
      forbidden: 'Do not use SvelteKit alias "{{source}}"; use "~/" or relative imports instead.',
    },
  },
  create(context) {
    const checkSource = (node) => {
      if (!node || typeof node.value !== 'string') return;
      const source = node.value;
      if (SVELTEKIT_PREFIXES.some((p) => source === p || source.startsWith(`${p}/`))) {
        context.report({ node, messageId: 'forbidden', data: { source } });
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

const noClientServerImport = defineRule({
  meta: {
    type: 'problem',
    messages: {
      forbidden:
        'Client/shared module cannot import server module "{{source}}"; cross the boundary via "~/lib/server/rpc".',
    },
  },
  create(context) {
    const filename = (context.filename ?? '').replaceAll('\\', '/');
    if (!filename.includes('/apps/lllab/src/')) return {};
    if (
      filename.includes('/apps/lllab/src/lib/server/') ||
      filename.endsWith('/apps/lllab/src/middleware.ts')
    ) {
      return {};
    }
    const checkSource = (node) => {
      if (!node || typeof node.value !== 'string') return;
      const source = node.value;
      const isServerEnv = source === 'virtual:solid-env/server';
      const isServerLib =
        (source.startsWith('~/lib/server/') || source.includes('/lib/server/')) &&
        source !== '~/lib/server/rpc' &&
        !source.endsWith('/lib/server/rpc');
      if (isServerEnv || isServerLib) {
        context.report({ node, messageId: 'forbidden', data: { source } });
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
    'no-sveltekit-alias': noSveltekitAlias,
    'no-client-server-import': noClientServerImport,
  },
});
