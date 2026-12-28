import path from 'node:path';
import { definePlugin, defineRule } from 'vite-plus/lint/plugins';

const REACTIVE_PRIMITIVES = new Set([
  'createSignal',
  'createStore',
  'createMemo',
  'createEffect',
  'createProjection',
  'createDeferred',
]);

const REMOVED_SOLID1_IMPORTS = new Set(['solid-js/store', 'solid-js/web']);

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

const LOWERCASE_JSX_EVENT_RE = /^on[a-z]{3,}$/;

function isFunctionNode(node) {
  return (
    node.type === 'FunctionDeclaration' ||
    node.type === 'FunctionExpression' ||
    node.type === 'ArrowFunctionExpression'
  );
}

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

function unwrapParens(node) {
  let cur = node;
  while (cur?.type === 'ParenthesizedExpression') {
    cur = cur.expression;
  }
  return cur;
}

function isConstantDummyExpr(rawNode) {
  if (rawNode === null) return true;
  const node = unwrapParens(rawNode);
  if (!node) return false;
  if (node.type === 'Literal') return true;
  if (node.type === 'Identifier' && node.name === 'undefined') return true;
  if (node.type === 'UnaryExpression' && node.operator === 'void') {
    return isConstantDummyExpr(node.argument);
  }
  if (node.type === 'ArrayExpression' && (node.elements?.length ?? 0) === 0) return true;
  if (node.type === 'ObjectExpression' && (node.properties?.length ?? 0) === 0) return true;
  return false;
}

function isConstantDummyCompute(fnNode) {
  if (
    !fnNode ||
    (fnNode.type !== 'ArrowFunctionExpression' && fnNode.type !== 'FunctionExpression') ||
    (fnNode.params?.length ?? 0) !== 0
  ) {
    return false;
  }
  if (fnNode.body?.type === 'BlockStatement') {
    const stmts = fnNode.body.body ?? [];
    if (stmts.length === 1 && stmts[0]?.type === 'ReturnStatement') {
      return isConstantDummyExpr(stmts[0].argument ?? null);
    }
    return false;
  }
  return isConstantDummyExpr(fnNode.body);
}

function isExplicitUndefinedExpr(rawNode) {
  const node = unwrapParens(rawNode);
  if (!node) return false;
  if (node.type === 'Identifier' && node.name === 'undefined') return true;
  if (node.type === 'UnaryExpression' && node.operator === 'void') return true;
  if (
    node.type === 'LogicalExpression' &&
    (node.operator === '??' || node.operator === '||' || node.operator === '&&') &&
    isExplicitUndefinedExpr(node.right)
  ) {
    return true;
  }
  if (
    node.type === 'ConditionalExpression' &&
    (isExplicitUndefinedExpr(node.consequent) || isExplicitUndefinedExpr(node.alternate))
  ) {
    return true;
  }
  return false;
}

function isDestructuredPropsParam(param) {
  if (!param) return false;
  if (param.type === 'ObjectPattern') return true;
  if (param.type === 'AssignmentPattern' && param.left?.type === 'ObjectPattern') return true;
  return false;
}

function isClientApiModule(src, filename) {
  const noExt = src.replace(/\.(?:[cm]?[jt]sx?)$/, '');
  if (
    noExt === '~/lib/client/api' ||
    noExt.endsWith('/lib/client/api') ||
    noExt.endsWith('/client/api')
  ) {
    return true;
  }
  if (noExt.startsWith('./') || noExt.startsWith('../')) {
    const normalizedFile = filename.startsWith('/') ? filename : `/${filename}`;
    const resolved = path.posix.normalize(`${path.posix.dirname(normalizedFile)}/${noExt}`);
    return resolved.endsWith('/lib/client/api') || resolved.endsWith('/client/api');
  }
  return false;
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
      description:
        'Disallow importing removed Solid 1.x APIs or solid-js/store and solid-js/web in Solid 2.0 code.',
    },
    messages: {
      removedImport:
        'Do not import "{{source}}"; in Solid 2.0 store APIs live on "solid-js" and web APIs live on "@solidjs/web".',
      removedApi: 'Removed Solid 1.x API "{{name}}" cannot be used in Solid 2.0.',
    },
  },
  create(context) {
    const checkRemovedSubpath = (sourceNode) => {
      const source = extractStaticModuleSpecifier(sourceNode);
      if (source !== null && REMOVED_SOLID1_IMPORTS.has(source)) {
        context.report({ node: sourceNode, messageId: 'removedImport', data: { source } });
        return true;
      }
      return false;
    };

    return {
      ImportDeclaration(node) {
        if (checkRemovedSubpath(node.source)) return;
        const source = extractStaticModuleSpecifier(node.source);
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
      ExportNamedDeclaration(node) {
        if (!node.source) return;
        if (checkRemovedSubpath(node.source)) return;
        const source = extractStaticModuleSpecifier(node.source);
        if (source !== 'solid-js' && source !== '@solidjs/web') return;
        for (const spec of node.specifiers ?? []) {
          if (
            spec.type === 'ExportSpecifier' &&
            spec.local?.type === 'Identifier' &&
            REMOVED_SOLID1_APIS.has(spec.local.name)
          ) {
            context.report({
              node: spec,
              messageId: 'removedApi',
              data: { name: spec.local.name },
            });
          }
        }
      },
      ExportAllDeclaration(node) {
        checkRemovedSubpath(node.source);
      },
      ImportExpression(node) {
        checkRemovedSubpath(node.source);
      },
      CallExpression(node) {
        if (
          node.callee?.type === 'Identifier' &&
          node.callee.name === 'require' &&
          (node.arguments?.length ?? 0) > 0
        ) {
          checkRemovedSubpath(node.arguments[0]);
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
        'Constant compute in createEffect(() => constant, apply) should be onSettled(() => { ...; return cleanup; }) instead.',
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
        if (isConstantDummyCompute(first)) {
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
        'Disallow passing explicit undefined (or void 0 / fallback / ternary undefined) as an argument to Solid 2 server functions.',
    },
    messages: {
      undefinedArg:
        'Do not pass explicit undefined to server function "{{name}}"; normalize optional arguments to null.',
    },
  },
  create(context) {
    const filename = (context.filename ?? '').replaceAll('\\', '/');
    const rpcImports = new Set();
    const rpcNamespaces = new Set();
    return {
      ImportDeclaration(node) {
        const src = extractStaticModuleSpecifier(node.source);
        if (src === null) return;
        if (isClientApiModule(src, filename)) {
          for (const spec of node.specifiers ?? []) {
            if (spec.type === 'ImportSpecifier' && spec.local?.name) {
              rpcImports.add(spec.local.name);
            } else if (spec.type === 'ImportNamespaceSpecifier' && spec.local?.name) {
              rpcNamespaces.add(spec.local.name);
            }
          }
        }
      },
      CallExpression(node) {
        let calledName = null;
        if (node.callee?.type === 'Identifier' && rpcImports.has(node.callee.name)) {
          calledName = node.callee.name;
        } else if (
          node.callee?.type === 'MemberExpression' &&
          !node.callee.computed &&
          node.callee.object?.type === 'Identifier' &&
          rpcNamespaces.has(node.callee.object.name) &&
          node.callee.property?.type === 'Identifier'
        ) {
          calledName = `${node.callee.object.name}.${node.callee.property.name}`;
        }
        if (calledName === null) return;

        for (const arg of node.arguments ?? []) {
          if (isExplicitUndefinedExpr(arg)) {
            context.report({
              node: arg,
              messageId: 'undefinedArg',
              data: { name: calledName },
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
        if (node.name?.type === 'JSXIdentifier' && LOWERCASE_JSX_EVENT_RE.test(node.name.name)) {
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
        'Disallow destructuring the props parameter in PascalCase or default-exported Solid components (breaks reactive getter tracking).',
    },
    messages: {
      noDestructure:
        'Do not destructure props in Solid component "{{name}}"; read props.<field> inside tracking scopes.',
    },
  },
  create(context) {
    const filename = (context.filename ?? '').replaceAll('\\', '/');
    if (!filename.endsWith('.tsx')) return {};

    function checkParams(name, fnNode) {
      const firstParam = fnNode.params?.[0];
      if (isDestructuredPropsParam(firstParam)) {
        context.report({
          node: firstParam,
          messageId: 'noDestructure',
          data: { name },
        });
      }
    }

    function checkComponent(name, fnNode) {
      if (!name || !/^[A-Z]/.test(name)) return;
      checkParams(name, fnNode);
    }

    return {
      FunctionDeclaration(node) {
        if (node.id?.name) checkComponent(node.id.name, node);
      },
      ExportDefaultDeclaration(node) {
        const decl = node.declaration;
        if (decl && isFunctionNode(decl) && !decl.id?.name) {
          checkParams('default export', decl);
        }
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
