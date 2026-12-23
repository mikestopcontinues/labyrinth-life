import { definePlugin, defineRule } from 'vite-plus/lint/plugins';

const REACTIVE_PRIMITIVES = new Set([
  'createSignal',
  'createStore',
  'createMemo',
  'createEffect',
  'createProjection',
  'createDeferred',
]);

const REMOVED_SOLID1_APIS = new Set([
  'onMount',
  'createResource',
  'createComputed',
  'createSelector',
  'batch',
  'startTransition',
  'useTransition',
  'Suspense',
  'SuspenseList',
  'ErrorBoundary',
  'Index',
  'Dynamic',
  'mergeProps',
  'splitProps',
  'unwrap',
  'produce',
  'createMutable',
]);

const LOWERCASE_JSX_EVENTS = new Set([
  'onclick',
  'ondblclick',
  'oninput',
  'onchange',
  'onkeydown',
  'onkeyup',
  'onkeypress',
  'onsubmit',
  'onfocus',
  'onblur',
  'onmousedown',
  'onmouseup',
  'onmouseenter',
  'onmouseleave',
  'onmousemove',
  'onpointerdown',
  'onpointerup',
  'onpointermove',
  'onscroll',
  'onwheel',
]);

function isFunctionNode(node) {
  return (
    node.type === 'FunctionDeclaration' ||
    node.type === 'FunctionExpression' ||
    node.type === 'ArrowFunctionExpression'
  );
}

const noModuleScopeSignal = defineRule({
  meta: {
    type: 'problem',
    docs: {
      description:
        'Disallow creating reactive Solid signals/stores/effects at module top level (SSR cross-request leak risk).',
    },
    messages: {
      moduleScope:
        'Do not call "{{name}}()" at module scope; create reactive primitives inside components, hooks, or a Solid Context.',
    },
  },
  create(context) {
    let fnDepth = 0;
    return {
      FunctionDeclaration() {
        fnDepth++;
      },
      'FunctionDeclaration:exit'() {
        fnDepth--;
      },
      FunctionExpression() {
        fnDepth++;
      },
      'FunctionExpression:exit'() {
        fnDepth--;
      },
      ArrowFunctionExpression() {
        fnDepth++;
      },
      'ArrowFunctionExpression:exit'() {
        fnDepth--;
      },
      CallExpression(node) {
        if (fnDepth > 0) return;
        if (node.callee?.type === 'Identifier' && REACTIVE_PRIMITIVES.has(node.callee.name)) {
          context.report({
            node,
            messageId: 'moduleScope',
            data: { name: node.callee.name },
          });
        }
      },
    };
  },
});

const noRemovedV1Api = defineRule({
  meta: {
    type: 'problem',
    docs: {
      description: 'Disallow importing removed Solid 1.x APIs or solid-js/store in Solid 2.0 code.',
    },
    messages: {
      removedImport:
        'Do not import "{{source}}"; in Solid 2.0 store APIs live on "solid-js" directly.',
      removedApi: 'Removed Solid 1.x API "{{name}}" cannot be used in Solid 2.0.',
    },
  },
  create(context) {
    return {
      ImportDeclaration(node) {
        const source = node.source?.value;
        if (source === 'solid-js/store') {
          context.report({ node: node.source, messageId: 'removedImport', data: { source } });
          return;
        }
        if (source !== 'solid-js' && source !== '@solidjs/web') return;
        for (const spec of node.specifiers ?? []) {
          if (
            spec.type === 'ImportSpecifier' &&
            spec.imported?.type === 'Identifier' &&
            REMOVED_SOLID1_APIS.has(spec.imported.name)
          ) {
            context.report({
              node: spec,
              messageId: 'removedApi',
              data: { name: spec.imported.name },
            });
          }
        }
      },
    };
  },
});

const splitCreateEffect = defineRule({
  meta: {
    type: 'problem',
    docs: {
      description:
        'Require Solid 2.0 split createEffect(compute, apply) and disallow constant dummy computes (use onSettled instead).',
    },
    messages: {
      requireSplit:
        'Use Solid 2.0 split createEffect(compute, apply) with two functions instead of a single callback.',
      useOnSettled:
        'Constant compute in createEffect(() => literal, apply) should be onSettled(() => { ...; return cleanup; }) instead.',
    },
  },
  create(context) {
    return {
      CallExpression(node) {
        if (node.callee?.type !== 'Identifier' || node.callee.name !== 'createEffect') return;
        const args = node.arguments ?? [];
        if (args.length < 2) {
          context.report({ node, messageId: 'requireSplit' });
          return;
        }
        const first = args[0];
        if (
          first?.type === 'ArrowFunctionExpression' &&
          first.params.length === 0 &&
          first.body?.type === 'Literal'
        ) {
          context.report({ node: first, messageId: 'useOnSettled' });
        }
      },
    };
  },
});

const noUndefinedServerArg = defineRule({
  meta: {
    type: 'problem',
    docs: {
      description:
        'Disallow passing explicit undefined (or x ?? undefined / x || undefined) as an argument to Solid 2 server functions.',
    },
    messages: {
      undefinedArg:
        'Do not pass explicit undefined to server function "{{name}}"; normalize optional arguments to null.',
    },
  },
  create(context) {
    const rpcImports = new Set();
    return {
      ImportDeclaration(node) {
        const src = node.source?.value;
        if (typeof src !== 'string') return;
        if (src === '~/lib/server/rpc' || src.endsWith('/lib/server/rpc')) {
          for (const spec of node.specifiers ?? []) {
            if (spec.type === 'ImportSpecifier' && spec.local?.name) {
              rpcImports.add(spec.local.name);
            }
          }
        }
      },
      CallExpression(node) {
        if (node.callee?.type !== 'Identifier' || !rpcImports.has(node.callee.name)) return;
        for (const arg of node.arguments ?? []) {
          const isLiteralUndefined = arg.type === 'Identifier' && arg.name === 'undefined';
          const isFallbackUndefined =
            arg.type === 'LogicalExpression' &&
            (arg.operator === '??' || arg.operator === '||') &&
            arg.right?.type === 'Identifier' &&
            arg.right.name === 'undefined';
          if (isLiteralUndefined || isFallbackUndefined) {
            context.report({
              node: arg,
              messageId: 'undefinedArg',
              data: { name: node.callee.name },
            });
          }
        }
      },
    };
  },
});

const noLowercaseJsxEvents = defineRule({
  meta: {
    type: 'problem',
    docs: {
      description:
        'Disallow lowercase DOM event attributes in Solid 2.0 JSX (they become plain HTML attributes and never fire).',
    },
    messages: {
      lowercaseEvent:
        'Use camelCase event handler instead of lowercase "{{name}}" in Solid 2.0 JSX.',
    },
  },
  create(context) {
    return {
      JSXAttribute(node) {
        if (node.name?.type === 'JSXIdentifier' && LOWERCASE_JSX_EVENTS.has(node.name.name)) {
          context.report({
            node: node.name,
            messageId: 'lowercaseEvent',
            data: { name: node.name.name },
          });
        }
      },
    };
  },
});

const noPropsDestructure = defineRule({
  meta: {
    type: 'problem',
    docs: {
      description:
        'Disallow destructuring the props parameter in PascalCase Solid components (breaks reactive getter tracking).',
    },
    messages: {
      noDestructure:
        'Do not destructure props in Solid component "{{name}}"; read props.<field> inside tracking scopes.',
    },
  },
  create(context) {
    const filename = (context.filename ?? '').replaceAll('\\', '/');
    if (!filename.endsWith('.tsx')) return {};

    function checkComponent(name, fnNode) {
      if (!name || !/^[A-Z]/.test(name)) return;
      const firstParam = fnNode.params?.[0];
      if (firstParam?.type === 'ObjectPattern') {
        context.report({
          node: firstParam,
          messageId: 'noDestructure',
          data: { name },
        });
      }
    }

    return {
      FunctionDeclaration(node) {
        if (node.id?.name) checkComponent(node.id.name, node);
      },
      VariableDeclarator(node) {
        if (node.id?.type === 'Identifier' && node.init && isFunctionNode(node.init)) {
          checkComponent(node.id.name, node.init);
        }
      },
    };
  },
});

const noOnCleanupInEffectApply = defineRule({
  meta: {
    type: 'problem',
    docs: {
      description:
        'Disallow calling onCleanup() inside onSettled() or createEffect() apply callbacks; return a cleanup function instead.',
    },
    messages: {
      returnCleanup:
        'Do not call onCleanup() inside {{parent}}() apply callbacks in Solid 2.0 (it never runs); return a cleanup function instead.',
    },
  },
  create(context) {
    const stack = [];
    return {
      CallExpression(node) {
        if (node.callee?.type === 'Identifier' && node.callee.name === 'onCleanup') {
          const active = stack.at(-1);
          if (active) {
            context.report({ node, messageId: 'returnCleanup', data: { parent: active } });
          }
        }
      },
      FunctionExpression(node) {
        const parent = node.parent;
        if (
          parent?.type === 'CallExpression' &&
          parent.callee?.type === 'Identifier' &&
          ((parent.callee.name === 'onSettled' && parent.arguments[0] === node) ||
            (parent.callee.name === 'createEffect' && parent.arguments[1] === node))
        ) {
          stack.push(parent.callee.name);
        } else {
          stack.push(null);
        }
      },
      'FunctionExpression:exit'() {
        stack.pop();
      },
      ArrowFunctionExpression(node) {
        const parent = node.parent;
        if (
          parent?.type === 'CallExpression' &&
          parent.callee?.type === 'Identifier' &&
          ((parent.callee.name === 'onSettled' && parent.arguments[0] === node) ||
            (parent.callee.name === 'createEffect' && parent.arguments[1] === node))
        ) {
          stack.push(parent.callee.name);
        } else {
          stack.push(null);
        }
      },
      'ArrowFunctionExpression:exit'() {
        stack.pop();
      },
    };
  },
});

export default definePlugin({
  meta: { name: 'solid2' },
  rules: {
    'no-module-scope-signal': noModuleScopeSignal,
    'no-removed-v1-api': noRemovedV1Api,
    'split-create-effect': splitCreateEffect,
    'no-undefined-server-arg': noUndefinedServerArg,
    'no-lowercase-jsx-events': noLowercaseJsxEvents,
    'no-props-destructure': noPropsDestructure,
    'no-oncleanup-in-effect-apply': noOnCleanupInEffectApply,
  },
});
