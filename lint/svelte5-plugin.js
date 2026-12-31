import { existsSync } from 'node:fs';
import { dirname, resolve } from 'node:path';
import { definePlugin, defineRule } from 'vite-plus/lint/plugins';

const SVELTE4_CORE_APIS = new Set(['createEventDispatcher', 'beforeUpdate', 'afterUpdate']);

// Top-level .svelte declarations with these names collide with core Svelte 5 rune syntax
// ($state, $derived, $effect, $bindable) because Svelte parses $name as store
// auto-subscription (triggering store_rune_conflict). Intentionally excludes `props`
// (`let props = $props()` is valid).
const SVELTE_CORE_RUNE_SHADOW_NAMES = new Set(['state', 'derived', 'effect', 'bindable']);

// Common domain/DOM identifiers that only collide when `$inspect` or `$host` is actually
// referenced in the same `.svelte` script.
const SVELTE_CONDITIONAL_RUNE_SHADOW_NAMES = new Set(['inspect', 'host']);

const TS_RUNTIME_EXPRESSION_TYPES = new Set([
  'TSAsExpression',
  'TSTypeAssertion',
  'TSSatisfiesExpression',
  'TSNonNullExpression',
]);

const OBJECT_STRING_KEY_METHODS = new Set(['entries', 'keys', 'getOwnPropertyNames']);
const SNIPPET_PROPS_IDENT_RE = /^(?:props|rawProps|triggerProps|childProps|snippetProps)$|Props$/;
const BITS_UI_SANITIZE_IDENT_RE =
  /^(?:props|raw|attrs|rest|rawProps|triggerProps|childProps|snippetProps)$|Props$/;

const CLEANUP_CONSTRUCTORS = new Set([
  'EventSource',
  'ResizeObserver',
  'MutationObserver',
  'IntersectionObserver',
]);

// Empirically verified against runed@0.38.0: classes whose constructor eagerly calls
// $effect() or watch() (crashing with effect_orphan when instantiated at module scope).
// Lazy createSubscriber classes (ActiveElement, ElementSize, PersistedState, PressedKeys)
// are intentionally excluded.
const RUNED_EAGER_EFFECT_CLASSES = new Set([
  'AnimationFrames',
  'Debounced',
  'ElementRect',
  'IsDocumentVisible',
  'IsIdle',
  'IsMounted',
  'StateHistory',
  'TextareaAutosize',
  'Throttled',
]);

// Empirically verified against runed@0.38.0: functions that call $effect() or watch()
// directly without wrapping themselves in $effect.root().
const RUNED_EAGER_EFFECT_FUNCTIONS = new Set([
  'onCleanup',
  'onClickOutside',
  'resource',
  'resourcePre',
  'useEventListener',
  'useGeolocation',
  'useInterval',
  'useSearchParams',
  'watch',
]);

const DEPRECATED_GOTO_OPTIONS = new Map([
  ['replaceState', 'SvelteKit 3 deprecated goto option "replaceState"; use "replace" instead.'],
  ['keepFocus', 'SvelteKit 3 removed goto option "keepFocus"; use "reset: false" instead.'],
  ['noScroll', 'SvelteKit 3 removed goto option "noScroll"; use "reset: false" instead.'],
  [
    'invalidateAll',
    'SvelteKit 3 deprecated goto option "invalidateAll"; use "refreshAll" instead.',
  ],
]);

const NON_AST_KEYS = new Set(['parent', 'loc', 'range', 'start', 'end', 'tokens', 'comments']);
const NESTED_FUNCTION_TYPES = new Set([
  'FunctionDeclaration',
  'FunctionExpression',
  'ArrowFunctionExpression',
  'ClassDeclaration',
  'ClassExpression',
]);
const THIS_REBINDING_TYPES = new Set([
  'FunctionDeclaration',
  'FunctionExpression',
  'ClassDeclaration',
  'ClassExpression',
]);

function extractStaticSpecifier(node) {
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

function unwrapExpression(node) {
  let cur = node;
  while (
    cur &&
    (cur.type === 'ChainExpression' ||
      cur.type === 'ParenthesizedExpression' ||
      cur.type === 'TSAsExpression' ||
      cur.type === 'TSTypeAssertion' ||
      cur.type === 'TSSatisfiesExpression' ||
      cur.type === 'TSNonNullExpression')
  ) {
    cur = cur.expression;
  }
  return cur;
}

function getCalleeChain(rawNode) {
  const parts = [];
  let cur = unwrapExpression(rawNode);
  while (cur?.type === 'MemberExpression') {
    if (cur.computed || cur.property?.type !== 'Identifier') return null;
    parts.push(cur.property.name);
    cur = unwrapExpression(cur.object);
  }
  if (cur?.type !== 'Identifier') return null;
  parts.push(cur.name);
  parts.reverse();
  if (parts[0] === 'globalThis' && parts.length > 1) {
    parts.shift();
  }
  return parts;
}

function isSvelteEffectCall(node) {
  const chain = getCalleeChain(node.callee);
  if (!chain) return false;
  if (chain.length === 1 && chain[0] === '$effect') return true;
  if (chain.length === 2 && chain[0] === '$effect' && chain[1] === 'pre') return true;
  return false;
}

function isSvelteDerivedCall(node) {
  if (!node || node.type !== 'CallExpression') return false;
  const chain = getCalleeChain(node.callee);
  if (!chain) return false;
  if (chain.length === 1 && chain[0] === '$derived') return true;
  if (chain.length === 2 && chain[0] === '$derived' && chain[1] === 'by') return true;
  return false;
}

function isSvelteStateCall(node) {
  if (!node || node.type !== 'CallExpression') return false;
  const chain = getCalleeChain(node.callee);
  if (!chain) return false;
  if (chain.length === 1 && chain[0] === '$state') return true;
  if (chain.length === 2 && chain[0] === '$state' && chain[1] === 'raw') return true;
  return false;
}

function collectPatternIdentifiers(pattern, out) {
  if (!pattern || typeof pattern !== 'object') return;
  switch (pattern.type) {
    case 'Identifier':
      out.push(pattern);
      return;
    case 'AssignmentPattern':
      collectPatternIdentifiers(pattern.left, out);
      return;
    case 'RestElement':
      collectPatternIdentifiers(pattern.argument, out);
      return;
    case 'ArrayPattern':
      for (const el of pattern.elements ?? []) {
        collectPatternIdentifiers(el, out);
      }
      return;
    case 'ObjectPattern':
      for (const prop of pattern.properties ?? []) {
        if (prop.type === 'RestElement') {
          collectPatternIdentifiers(prop.argument, out);
        } else if (prop.type === 'Property') {
          collectPatternIdentifiers(prop.value, out);
        }
      }
      return;
    default:
      return;
  }
}

function isUntrackCall(node, untrackLocals) {
  const chain = getCalleeChain(node.callee);
  if (!chain) return false;
  return chain.length === 1 && untrackLocals.has(chain[0]);
}

function scanEffectStateAccess(root, stateVars, untrackLocals) {
  const firstReadOrder = new Map();
  const lastWrite = new Map();
  const compoundWrite = new Map();
  let order = 0;

  const recordRead = (name) => {
    order += 1;
    if (!firstReadOrder.has(name)) {
      firstReadOrder.set(name, order);
    }
  };

  const recordWrite = (name, node, isCompound) => {
    order += 1;
    lastWrite.set(name, { order, node });
    if (isCompound && !compoundWrite.has(name)) {
      compoundWrite.set(name, node);
    }
  };

  const visit = (node) => {
    if (!node || typeof node !== 'object' || typeof node.type !== 'string') return;
    if (NESTED_FUNCTION_TYPES.has(node.type)) return;
    if (node.type.startsWith('TS') && !TS_RUNTIME_EXPRESSION_TYPES.has(node.type)) {
      return;
    }
    if (node.type === 'BreakStatement' || node.type === 'ContinueStatement') {
      return;
    }
    if (node.type === 'LabeledStatement') {
      visit(node.body);
      return;
    }

    if (node.type === 'CallExpression' && isUntrackCall(node, untrackLocals)) {
      return;
    }

    if (node.type === 'AssignmentExpression') {
      visit(node.right);
      const lhs = unwrapExpression(node.left);
      if (lhs?.type === 'Identifier' && stateVars.has(lhs.name)) {
        const isCompound = node.operator !== '=';
        if (isCompound) {
          recordRead(lhs.name);
        }
        recordWrite(lhs.name, node, isCompound);
        return;
      }
      visit(node.left);
      return;
    }

    if (node.type === 'UpdateExpression') {
      const arg = unwrapExpression(node.argument);
      if (arg?.type === 'Identifier' && stateVars.has(arg.name)) {
        recordRead(arg.name);
        recordWrite(arg.name, node, true);
        return;
      }
      visit(node.argument);
      return;
    }

    if (node.type === 'MemberExpression') {
      visit(node.object);
      if (node.computed) visit(node.property);
      return;
    }

    if (node.type === 'Property') {
      if (node.computed) visit(node.key);
      visit(node.value);
      return;
    }

    if (node.type === 'VariableDeclarator') {
      visit(node.init);
      return;
    }

    if (node.type === 'Identifier') {
      if (stateVars.has(node.name)) {
        recordRead(node.name);
      }
      return;
    }

    for (const key of Object.keys(node)) {
      if (NON_AST_KEYS.has(key)) continue;
      const child = node[key];
      if (!child || typeof child !== 'object') continue;
      if (Array.isArray(child)) {
        for (const item of child) {
          visit(item);
        }
      } else {
        visit(child);
      }
    }
  };

  visit(root);
  return { firstReadOrder, lastWrite, compoundWrite };
}

function isHistoryPushStateCall(node) {
  const chain = getCalleeChain(node.callee);
  if (!chain) return false;
  if (chain.length === 2 && chain[0] === 'history' && chain[1] === 'pushState') return true;
  if (
    chain.length === 3 &&
    chain[0] === 'window' &&
    chain[1] === 'history' &&
    chain[2] === 'pushState'
  ) {
    return true;
  }
  return false;
}

function isSetIntervalCall(node) {
  const chain = getCalleeChain(node.callee);
  if (!chain) return false;
  if (chain.length === 1 && chain[0] === 'setInterval') return true;
  if (chain.length === 2 && chain[0] === 'window' && chain[1] === 'setInterval') return true;
  return false;
}

function getCleanupConstructorKind(node) {
  const chain = getCalleeChain(node.callee);
  if (!chain) return null;
  if (chain.length === 1 && CLEANUP_CONSTRUCTORS.has(chain[0])) {
    return `new ${chain[0]}()`;
  }
  if (chain.length === 2 && chain[0] === 'window' && CLEANUP_CONSTRUCTORS.has(chain[1])) {
    return `new ${chain[1]}()`;
  }
  return null;
}

function getStaticExportOrImportName(node) {
  if (!node) return null;
  if (node.type === 'Identifier') return node.name;
  if (node.type === 'Literal' && typeof node.value === 'string') return node.value;
  return null;
}

function getStaticPropertyKey(prop) {
  if (!prop || prop.type !== 'Property' || prop.computed) return null;
  if (prop.key?.type === 'Identifier') return prop.key.name;
  if (prop.key?.type === 'Literal' && typeof prop.key.value === 'string') return prop.key.value;
  return null;
}

function hasOnceTrueOption(optionsArg) {
  const obj = unwrapExpression(optionsArg);
  if (obj?.type !== 'ObjectExpression') return false;
  for (const prop of obj.properties ?? []) {
    if (getStaticPropertyKey(prop) !== 'once') continue;
    const val = unwrapExpression(prop.value);
    if (val?.type === 'Literal' && val.value === true) {
      return true;
    }
  }
  return false;
}

function isNonOnceAddEventListenerCall(node) {
  const callee = unwrapExpression(node.callee);
  if (
    callee?.type !== 'MemberExpression' ||
    callee.computed ||
    callee.property?.type !== 'Identifier' ||
    callee.property.name !== 'addEventListener'
  ) {
    return false;
  }
  return !hasOnceTrueOption(node.arguments?.[2]);
}

function isNonUndefinedReturnValue(rawArg) {
  if (!rawArg) return false;
  const arg = unwrapExpression(rawArg);
  if (!arg) return false;
  if (arg.type === 'Identifier' && arg.name === 'undefined') return false;
  if (arg.type === 'Literal' && arg.value === null) return false;
  if (arg.type === 'UnaryExpression' && arg.operator === 'void') return false;
  return true;
}

function walkAst(root, skipTypes, visitor) {
  if (!root || typeof root !== 'object') return;
  const stack = [root];
  while (stack.length > 0) {
    const node = stack.pop();
    if (!node || typeof node !== 'object') continue;
    visitor(node);
    for (const key of Object.keys(node)) {
      if (NON_AST_KEYS.has(key)) continue;
      const child = node[key];
      if (!child || typeof child !== 'object') continue;
      if (Array.isArray(child)) {
        for (let i = child.length - 1; i >= 0; i -= 1) {
          const item = child[i];
          if (item && typeof item === 'object' && typeof item.type === 'string') {
            if (!skipTypes.has(item.type)) {
              stack.push(item);
            }
          }
        }
      } else if (typeof child.type === 'string' && !skipTypes.has(child.type)) {
        stack.push(child);
      }
    }
  }
}

function getPropertyFieldName(prop) {
  if (prop.type !== 'PropertyDefinition' || prop.static) return null;
  if (prop.key?.type === 'PrivateIdentifier') {
    return `#${prop.key.name}`;
  }
  if (!prop.computed && prop.key?.type === 'Identifier') {
    return prop.key.name;
  }
  return null;
}

function trackAppNavigationGotoImport(node, gotoLocals, navNamespaces) {
  const source = extractStaticSpecifier(node.source);
  if (source !== '$app/navigation') return;
  for (const spec of node.specifiers ?? []) {
    if (
      spec.type === 'ImportSpecifier' &&
      spec.imported?.type === 'Identifier' &&
      spec.imported.name === 'goto' &&
      spec.local?.type === 'Identifier'
    ) {
      gotoLocals.add(spec.local.name);
    } else if (spec.type === 'ImportNamespaceSpecifier' && spec.local?.type === 'Identifier') {
      navNamespaces.add(spec.local.name);
    }
  }
}

function isAppNavigationGotoCall(node, gotoLocals, navNamespaces) {
  if (gotoLocals.size === 0 && navNamespaces.size === 0) return false;
  const chain = getCalleeChain(node.callee);
  if (!chain) return false;
  if (chain.length === 1 && gotoLocals.has(chain[0])) return true;
  if (chain.length === 2 && navNamespaces.has(chain[0]) && chain[1] === 'goto') return true;
  return false;
}

const noSvelte4Legacy = defineRule({
  meta: {
    type: 'problem',
    docs: {
      description:
        'Enforce Svelte 5 Runes by banning svelte/store, createEventDispatcher, beforeUpdate/afterUpdate, export let props, and $: reactive labels.',
    },
    messages: {
      svelteStore:
        'Legacy "svelte/store" is disallowed in Svelte 5; use Runes ($state, $derived, *.svelte.ts) instead.',
      legacyApi:
        'Legacy Svelte 4 API "{{name}}" is disallowed; use callback props or $effect/$effect.pre instead.',
      exportLet:
        'Legacy Svelte 4 "export let" is disallowed in .svelte files; use `let { ... } = $props()` for props (or `export const` in `<script module>`).',
      reactiveLabel:
        'Legacy Svelte 4 "$:" reactive label is disallowed; use `$derived(...)` or `$effect(...)` instead.',
    },
  },
  create(context) {
    const filename = (context.filename ?? '').replaceAll('\\', '/');
    const isSvelteComponent = filename.endsWith('.svelte');

    const checkStoreSpecifier = (node) => {
      const source = extractStaticSpecifier(node);
      if (source === 'svelte/store') {
        context.report({ node, messageId: 'svelteStore' });
      }
    };

    return {
      ImportDeclaration(node) {
        const source = extractStaticSpecifier(node.source);
        if (source === 'svelte/store') {
          context.report({ node: node.source, messageId: 'svelteStore' });
          return;
        }
        if (source === 'svelte') {
          for (const spec of node.specifiers ?? []) {
            if (
              spec.type === 'ImportSpecifier' &&
              spec.imported?.type === 'Identifier' &&
              SVELTE4_CORE_APIS.has(spec.imported.name)
            ) {
              context.report({
                node: spec,
                messageId: 'legacyApi',
                data: { name: spec.imported.name },
              });
            }
          }
        }
      },
      ExportNamedDeclaration(node) {
        checkStoreSpecifier(node.source);
        const source = extractStaticSpecifier(node.source);
        if (source === 'svelte') {
          for (const spec of node.specifiers ?? []) {
            if (
              spec.type === 'ExportSpecifier' &&
              spec.local?.type === 'Identifier' &&
              SVELTE4_CORE_APIS.has(spec.local.name)
            ) {
              context.report({
                node: spec,
                messageId: 'legacyApi',
                data: { name: spec.local.name },
              });
            }
          }
        }
        if (
          isSvelteComponent &&
          node.declaration?.type === 'VariableDeclaration' &&
          node.declaration.kind === 'let'
        ) {
          context.report({ node, messageId: 'exportLet' });
        }
      },
      ExportAllDeclaration(node) {
        checkStoreSpecifier(node.source);
      },
      ImportExpression(node) {
        checkStoreSpecifier(node.source);
      },
      LabeledStatement(node) {
        if (node.label?.type === 'Identifier' && node.label.name === '$') {
          context.report({ node, messageId: 'reactiveLabel' });
        }
      },
    };
  },
});

const noPushStateInEffect = defineRule({
  meta: {
    type: 'problem',
    docs: {
      description:
        'Disallow calling history.pushState inside $effect or $effect.pre, which overwrites browser history on popstate.',
    },
    messages: {
      pushStateInEffect:
        'Do not call history.pushState() inside $effect/$effect.pre; push history only in user-triggered actions and sync popstate separately.',
    },
  },
  create(context) {
    let effectDepth = 0;

    return {
      CallExpression(node) {
        if (isSvelteEffectCall(node)) {
          effectDepth += 1;
          return;
        }
        if (effectDepth > 0 && isHistoryPushStateCall(node)) {
          context.report({ node, messageId: 'pushStateInEffect' });
        }
      },
      'CallExpression:exit'(node) {
        if (isSvelteEffectCall(node)) {
          effectDepth -= 1;
        }
      },
    };
  },
});

function allImportSpecifiersTypeOnly(node) {
  const specs = node.specifiers ?? [];
  return specs.length > 0 && specs.every((spec) => spec.importKind === 'type');
}

function allExportSpecifiersTypeOnly(node) {
  const specs = node.specifiers ?? [];
  return specs.length > 0 && specs.every((spec) => spec.exportKind === 'type');
}

function collectTopLevelClasses(programBody) {
  const classes = new Map();
  const recordDecl = (decl) => {
    if (!decl) return;
    if (decl.type === 'ClassDeclaration' && decl.id?.type === 'Identifier') {
      classes.set(decl.id.name, decl);
    } else if (decl.type === 'VariableDeclaration') {
      for (const item of decl.declarations ?? []) {
        const init = unwrapExpression(item.init);
        if (item.id?.type === 'Identifier' && init?.type === 'ClassExpression') {
          classes.set(item.id.name, init);
        }
      }
    }
  };

  for (const stmt of programBody) {
    if (stmt.type === 'ExportNamedDeclaration' || stmt.type === 'ExportDefaultDeclaration') {
      recordDecl(stmt.declaration);
    } else {
      recordDecl(stmt);
    }
  }
  return classes;
}

function hasSvelteScriptSibling(basePath) {
  return (
    existsSync(`${basePath}.ts`) ||
    existsSync(`${basePath}.js`) ||
    existsSync(`${basePath}.mts`) ||
    existsSync(`${basePath}.mjs`)
  );
}

function resolvesToSvelteTsModule(source, filename) {
  if (!filename) return false;
  const dir = dirname(filename);
  if (source.startsWith('.')) {
    const base = resolve(dir, source);
    return !existsSync(base) && hasSvelteScriptSibling(base);
  }
  const aliasPrefixes = [
    { prefix: '~/', subdir: ['src'] },
    { prefix: '@/', subdir: ['src'] },
    { prefix: '$lib/', subdir: ['src', 'lib'] },
    { prefix: '#lib/', subdir: ['src', 'lib'] },
  ];
  for (const { prefix, subdir } of aliasPrefixes) {
    if (!source.startsWith(prefix)) continue;
    const rel = source.slice(prefix.length);
    let cur = dir;
    for (let i = 0; i < 8; i += 1) {
      const candidate = resolve(cur, ...subdir, rel);
      if (hasSvelteScriptSibling(candidate)) {
        return !existsSync(candidate);
      }
      const parent = dirname(cur);
      if (parent === cur) break;
      cur = parent;
    }
  }
  return false;
}

function getSvelteComponentSource(node, filename) {
  const source = extractStaticSpecifier(node);
  if (source === null || !source.endsWith('.svelte')) return null;
  if (resolvesToSvelteTsModule(source, filename)) return null;
  return source;
}

function isObjectStringKeyCall(node) {
  const chain = getCalleeChain(node.callee);
  if (!chain || chain.length !== 2 || chain[0] !== 'Object') return null;
  return OBJECT_STRING_KEY_METHODS.has(chain[1]) ? chain[1] : null;
}

const noLucideBarrelImport = defineRule({
  meta: {
    type: 'problem',
    docs: {
      description:
        'Disallow barrel imports from @lucide/svelte or @lucide/svelte/icons; import individual icons from @lucide/svelte/icons/<kebab-name> to avoid transforming 5,000+ icon modules.',
    },
    messages: {
      barrelImport:
        'Avoid barrel import "{{source}}"; import individual icons via "@lucide/svelte/icons/<kebab-name>" to keep builds fast.',
    },
  },
  create(context) {
    const checkSource = (node) => {
      const source = extractStaticSpecifier(node);
      if (source === null) return;
      const normalized = source.replace(/\/+$/, '');
      if (normalized === '@lucide/svelte' || normalized === '@lucide/svelte/icons') {
        context.report({ node, messageId: 'barrelImport', data: { source } });
      }
    };

    return {
      ImportDeclaration(node) {
        if (node.importKind === 'type' || allImportSpecifiersTypeOnly(node)) return;
        checkSource(node.source);
      },
      ExportNamedDeclaration(node) {
        if (node.exportKind === 'type' || allExportSpecifiersTypeOnly(node)) return;
        checkSource(node.source);
      },
      ExportAllDeclaration(node) {
        if (node.exportKind === 'type') return;
        checkSource(node.source);
      },
      ImportExpression(node) {
        checkSource(node.source);
      },
    };
  },
});

const noUncleanedTimerInEffect = defineRule({
  meta: {
    type: 'problem',
    docs: {
      description:
        'Require returning a teardown cleanup closure from $effect / $effect.pre when registering setInterval, addEventListener, EventSource, ResizeObserver, MutationObserver, or IntersectionObserver.',
    },
    messages: {
      uncleanedResource:
        '{{kind}} inside $effect/$effect.pre without returning a cleanup function leaks timers, listeners, or observers on re-run and unmount; return a teardown closure.',
    },
  },
  create(context) {
    return {
      CallExpression(node) {
        if (!isSvelteEffectCall(node)) return;
        const cb = unwrapExpression(node.arguments?.[0]);
        if (
          !cb ||
          (cb.type !== 'ArrowFunctionExpression' && cb.type !== 'FunctionExpression') ||
          cb.body?.type !== 'BlockStatement'
        ) {
          return;
        }

        let hasCleanupReturn = false;
        const resourceCalls = [];

        walkAst(cb.body, NESTED_FUNCTION_TYPES, (child) => {
          if (child.type === 'ReturnStatement') {
            if (isNonUndefinedReturnValue(child.argument)) {
              hasCleanupReturn = true;
            }
            return;
          }
          if (child.type === 'CallExpression') {
            if (isSetIntervalCall(child)) {
              resourceCalls.push({ node: child, kind: 'setInterval()' });
            } else if (isNonOnceAddEventListenerCall(child)) {
              resourceCalls.push({ node: child, kind: 'addEventListener()' });
            }
          } else if (child.type === 'NewExpression') {
            const ctorKind = getCleanupConstructorKind(child);
            if (ctorKind !== null) {
              resourceCalls.push({ node: child, kind: ctorKind });
            }
          }
        });

        if (!hasCleanupReturn && resourceCalls.length > 0) {
          for (const hit of resourceCalls) {
            context.report({
              node: hit.node,
              messageId: 'uncleanedResource',
              data: { kind: hit.kind },
            });
          }
        }
      },
    };
  },
});

const noDerivedBeforeStateField = defineRule({
  meta: {
    type: 'problem',
    docs: {
      description:
        'Require class fields referenced by $derived / $derived.by initializers to be declared above the derived field (prevents TS 7 useDefineForClassFields initialization errors).',
    },
    messages: {
      derivedBeforeField:
        '$derived field "{{derivedName}}" references "this.{{targetName}}", which is declared later in the class; declare state/dependency fields above $derived fields.',
    },
  },
  create(context) {
    return {
      ClassBody(node) {
        const body = node.body ?? [];
        const fieldOrder = new Map();
        for (let i = 0; i < body.length; i += 1) {
          const name = getPropertyFieldName(body[i]);
          if (name !== null) {
            fieldOrder.set(name, i);
          }
        }
        if (fieldOrder.size < 2) return;

        for (let i = 0; i < body.length; i += 1) {
          const prop = body[i];
          const derivedName = getPropertyFieldName(prop);
          if (derivedName === null || !prop.value) continue;
          const init = unwrapExpression(prop.value);
          if (!isSvelteDerivedCall(init)) continue;

          walkAst(init, THIS_REBINDING_TYPES, (child) => {
            if (child.type !== 'MemberExpression' || child.computed) return;
            const obj = unwrapExpression(child.object);
            if (obj?.type !== 'ThisExpression') return;
            const targetName =
              child.property?.type === 'PrivateIdentifier'
                ? `#${child.property.name}`
                : child.property?.type === 'Identifier'
                  ? child.property.name
                  : null;
            if (targetName === null) return;
            const targetIdx = fieldOrder.get(targetName);
            if (targetIdx !== undefined && targetIdx > i) {
              context.report({
                node: child,
                messageId: 'derivedBeforeField',
                data: { derivedName, targetName },
              });
            }
          });
        }
      },
    };
  },
});

const noLegacyAppStores = defineRule({
  meta: {
    type: 'problem',
    docs: {
      description:
        'Disallow legacy SvelteKit "$app/stores" in favor of Svelte 5 runes-based "$app/state".',
    },
    messages: {
      legacyAppStores:
        'Legacy SvelteKit "$app/stores" is disallowed in Svelte 5 / SvelteKit 3; use runes-based "$app/state" instead.',
    },
  },
  create(context) {
    const checkSource = (node) => {
      if (extractStaticSpecifier(node) === '$app/stores') {
        context.report({ node, messageId: 'legacyAppStores' });
      }
    };

    return {
      ImportDeclaration(node) {
        checkSource(node.source);
      },
      ExportNamedDeclaration(node) {
        checkSource(node.source);
      },
      ExportAllDeclaration(node) {
        checkSource(node.source);
      },
      ImportExpression(node) {
        checkSource(node.source);
      },
    };
  },
});

const noGotoInEffect = defineRule({
  meta: {
    type: 'problem',
    docs: {
      description:
        "Disallow calling SvelteKit's goto() directly inside $effect or $effect.pre, which clobbers browser Back/Forward history.",
    },
    messages: {
      gotoInEffect:
        'Do not call goto() directly inside $effect/$effect.pre; navigate from user-triggered event handlers (or use $app/state) so browser Back/Forward history is not clobbered.',
    },
  },
  create(context) {
    const gotoLocals = new Set();
    const navNamespaces = new Set();
    const pendingEffects = [];

    return {
      ImportDeclaration(node) {
        trackAppNavigationGotoImport(node, gotoLocals, navNamespaces);
      },
      CallExpression(node) {
        if (isSvelteEffectCall(node)) {
          pendingEffects.push(node);
        }
      },
      'Program:exit'() {
        if (gotoLocals.size === 0 && navNamespaces.size === 0) return;
        for (const effectCall of pendingEffects) {
          const cb = unwrapExpression(effectCall.arguments?.[0]);
          if (
            !cb ||
            (cb.type !== 'ArrowFunctionExpression' && cb.type !== 'FunctionExpression') ||
            !cb.body
          ) {
            continue;
          }
          walkAst(cb.body, NESTED_FUNCTION_TYPES, (child) => {
            if (
              child.type === 'CallExpression' &&
              isAppNavigationGotoCall(child, gotoLocals, navNamespaces)
            ) {
              context.report({ node: child, messageId: 'gotoInEffect' });
            }
          });
        }
      },
    };
  },
});

const noDeprecatedGotoOptions = defineRule({
  meta: {
    type: 'problem',
    docs: {
      description:
        'Disallow SvelteKit 2 goto() options (replaceState, keepFocus, noScroll, invalidateAll) in favor of SvelteKit 3 options (replace, reset, refreshAll).',
    },
    messages: {
      deprecatedOption: '{{message}}',
    },
  },
  create(context) {
    const gotoLocals = new Set();
    const navNamespaces = new Set();
    const pendingCalls = [];

    return {
      ImportDeclaration(node) {
        trackAppNavigationGotoImport(node, gotoLocals, navNamespaces);
      },
      CallExpression(node) {
        pendingCalls.push(node);
      },
      'Program:exit'() {
        if (gotoLocals.size === 0 && navNamespaces.size === 0) return;
        for (const node of pendingCalls) {
          if (!isAppNavigationGotoCall(node, gotoLocals, navNamespaces)) continue;
          const opts = unwrapExpression(node.arguments?.[1]);
          if (opts?.type !== 'ObjectExpression') continue;
          for (const prop of opts.properties ?? []) {
            const key = getStaticPropertyKey(prop);
            if (key === null) continue;
            const message = DEPRECATED_GOTO_OPTIONS.get(key);
            if (message) {
              context.report({
                node: prop.key ?? prop,
                messageId: 'deprecatedOption',
                data: { message },
              });
            }
          }
        }
      },
    };
  },
});

const noModuleScopeRunedEffect = defineRule({
  meta: {
    type: 'problem',
    docs: {
      description:
        'Disallow calling eager-$effect runed utilities (or instantiating local classes that construct them) at module top level in .ts/.svelte.ts files, which crashes with effect_orphan at import time.',
    },
    messages: {
      moduleScopeRuned:
        '{{kind}} eagerly invokes $effect() and throws effect_orphan at module scope; instantiate it inside a component <script> or $effect.root().',
      moduleScopeSingleton:
        'Instantiating "{{className}}" at module scope throws effect_orphan because it eagerly calls {{kind}}; instantiate it inside a component <script> or $effect.root().',
    },
  },
  create(context) {
    const filename = (context.filename ?? '').replaceAll('\\', '/');
    // Top-level <script> in .svelte files runs during component initialization where $effect() is valid.
    if (filename.endsWith('.svelte')) {
      return {};
    }

    const eagerClassLocals = new Map();
    const eagerFnLocals = new Map();
    const runedNamespaces = new Set();

    const matchEagerRunedNode = (node) => {
      if (node.type === 'NewExpression') {
        const chain = getCalleeChain(node.callee);
        if (!chain) return null;
        if (chain.length === 1 && eagerClassLocals.has(chain[0])) {
          return `new ${eagerClassLocals.get(chain[0])}()`;
        }
        if (
          chain.length === 2 &&
          runedNamespaces.has(chain[0]) &&
          RUNED_EAGER_EFFECT_CLASSES.has(chain[1])
        ) {
          return `new ${chain[1]}()`;
        }
        return null;
      }
      if (node.type === 'CallExpression') {
        const chain = getCalleeChain(node.callee);
        if (!chain) return null;
        if (chain.length === 1 && eagerFnLocals.has(chain[0])) {
          return `${eagerFnLocals.get(chain[0])}()`;
        }
        if (chain.length === 2 && eagerFnLocals.get(chain[0]) === 'watch' && chain[1] === 'pre') {
          return 'watch.pre()';
        }
        if (
          chain.length === 2 &&
          runedNamespaces.has(chain[0]) &&
          RUNED_EAGER_EFFECT_FUNCTIONS.has(chain[1])
        ) {
          return `${chain[1]}()`;
        }
        if (
          chain.length === 3 &&
          runedNamespaces.has(chain[0]) &&
          chain[1] === 'watch' &&
          chain[2] === 'pre'
        ) {
          return 'watch.pre()';
        }
      }
      return null;
    };

    const findClassEagerEffect = (classNode, knownEagerClasses) => {
      const members = classNode.body?.body ?? [];
      for (const member of members) {
        let root = null;
        if (member.type === 'PropertyDefinition' && !member.static && member.value) {
          root = member.value;
        } else if (
          member.type === 'MethodDefinition' &&
          member.kind === 'constructor' &&
          member.value?.body
        ) {
          root = member.value.body;
        }
        if (!root) continue;

        let found = null;
        walkAst(root, NESTED_FUNCTION_TYPES, (child) => {
          if (found !== null) return;
          const direct = matchEagerRunedNode(child);
          if (direct !== null) {
            found = direct;
            return;
          }
          if (child.type === 'NewExpression') {
            const callee = unwrapExpression(child.callee);
            if (callee?.type === 'Identifier' && knownEagerClasses.has(callee.name)) {
              found = knownEagerClasses.get(callee.name);
            }
          }
        });
        if (found !== null) return found;
      }
      return null;
    };

    return {
      ImportDeclaration(node) {
        if (node.importKind === 'type') return;
        const source = extractStaticSpecifier(node.source);
        if (source !== 'runed') return;
        for (const spec of node.specifiers ?? []) {
          if (spec.importKind === 'type') continue;
          if (spec.type === 'ImportSpecifier' && spec.local?.type === 'Identifier') {
            const imported = getStaticExportOrImportName(spec.imported);
            if (imported && RUNED_EAGER_EFFECT_CLASSES.has(imported)) {
              eagerClassLocals.set(spec.local.name, imported);
            } else if (imported && RUNED_EAGER_EFFECT_FUNCTIONS.has(imported)) {
              eagerFnLocals.set(spec.local.name, imported);
            }
          } else if (
            spec.type === 'ImportNamespaceSpecifier' &&
            spec.local?.type === 'Identifier'
          ) {
            runedNamespaces.add(spec.local.name);
          }
        }
      },
      'Program:exit'(program) {
        if (eagerClassLocals.size === 0 && eagerFnLocals.size === 0 && runedNamespaces.size === 0) {
          return;
        }

        const programBody = program.body ?? [];
        const localClasses = collectTopLevelClasses(programBody);
        const localEagerClasses = new Map();

        // Fixed-point scan handles local wrapper classes composing another eager class.
        let changed = true;
        while (changed) {
          changed = false;
          for (const [name, classNode] of localClasses) {
            if (localEagerClasses.has(name)) continue;
            const kind = findClassEagerEffect(classNode, localEagerClasses);
            if (kind !== null) {
              localEagerClasses.set(name, kind);
              changed = true;
            }
          }
        }

        for (const stmt of programBody) {
          if (NESTED_FUNCTION_TYPES.has(stmt.type)) continue;
          walkAst(stmt, NESTED_FUNCTION_TYPES, (child) => {
            const direct = matchEagerRunedNode(child);
            if (direct !== null) {
              context.report({
                node: child,
                messageId: 'moduleScopeRuned',
                data: { kind: direct },
              });
              return;
            }
            if (child.type === 'NewExpression') {
              const callee = unwrapExpression(child.callee);
              if (callee?.type === 'Identifier' && localEagerClasses.has(callee.name)) {
                context.report({
                  node: child,
                  messageId: 'moduleScopeSingleton',
                  data: {
                    className: callee.name,
                    kind: localEagerClasses.get(callee.name),
                  },
                });
              }
            }
          });
        }
      },
    };
  },
});

const noNamedImportFromSvelte = defineRule({
  meta: {
    type: 'problem',
    docs: {
      description:
        'Disallow named or namespace imports/re-exports from .svelte files inside .ts/.svelte.ts modules; vp check (tsrs) uses ambient *.svelte default-only declarations and fails TS2614.',
    },
    messages: {
      namedImport:
        'Do not import/re-export named symbol "{{name}}" from "{{source}}" in a TS/JS module; vp check (tsrs) uses ambient default-only *.svelte declarations (TS2614). Move shared types and helpers into a .ts module.',
      namespaceImport:
        'Do not namespace-import or wildcard-re-export "{{source}}" in a TS/JS module; import the default component and move shared types/helpers into a .ts module.',
    },
  },
  create(context) {
    const filename = (context.filename ?? '').replaceAll('\\', '/');
    // Allow .svelte -> .svelte <script module> imports (e.g. shared Snippets checked by svelte-check).
    if (filename.endsWith('.svelte')) {
      return {};
    }

    return {
      ImportDeclaration(node) {
        const source = getSvelteComponentSource(node.source, filename);
        if (source === null) return;
        for (const spec of node.specifiers ?? []) {
          if (spec.type === 'ImportSpecifier') {
            const imported = getStaticExportOrImportName(spec.imported);
            if (imported !== 'default') {
              context.report({
                node: spec,
                messageId: 'namedImport',
                data: { name: imported ?? '?', source },
              });
            }
          } else if (spec.type === 'ImportNamespaceSpecifier') {
            context.report({
              node: spec,
              messageId: 'namespaceImport',
              data: { source },
            });
          }
        }
      },
      ExportNamedDeclaration(node) {
        const source = getSvelteComponentSource(node.source, filename);
        if (source === null) return;
        for (const spec of node.specifiers ?? []) {
          if (spec.type === 'ExportSpecifier') {
            const local = getStaticExportOrImportName(spec.local);
            if (local !== 'default') {
              context.report({
                node: spec,
                messageId: 'namedImport',
                data: { name: local ?? '?', source },
              });
            }
          }
        }
      },
      ExportAllDeclaration(node) {
        const source = getSvelteComponentSource(node.source, filename);
        if (source === null) return;
        context.report({
          node,
          messageId: 'namespaceImport',
          data: { source },
        });
      },
    };
  },
});

const noObjectEntriesOnSnippetProps = defineRule({
  meta: {
    type: 'problem',
    docs: {
      description:
        'Disallow Object.entries/Object.keys/Object.getOwnPropertyNames on bits-ui or Svelte snippet props, which silently strips Symbol-keyed Svelte 5 {@attach} attachments (detaching Floating UI positioning).',
    },
    messages: {
      stripsSymbolAttachments:
        'Avoid Object.{{method}}({{ident}}) on snippet/bits-ui props — string-key enumeration silently strips Symbol-keyed Svelte 5 {@attach} attachments (e.g. Floating UI anchors). Use object-rest destructuring (`const { type: _type, ...rest } = {{ident}};`) instead.',
    },
  },
  create(context) {
    const filename = (context.filename ?? '').replaceAll('\\', '/');
    const isSvelteComponent = filename.endsWith('.svelte');
    let importsBitsUi = false;
    const pendingCalls = [];

    return {
      ImportDeclaration(node) {
        const source = extractStaticSpecifier(node.source);
        if (source === 'bits-ui' || source?.startsWith('bits-ui/')) {
          importsBitsUi = true;
        }
      },
      CallExpression(node) {
        const method = isObjectStringKeyCall(node);
        if (method === null) return;
        const firstArg = unwrapExpression(node.arguments?.[0]);
        if (firstArg?.type !== 'Identifier') return;
        pendingCalls.push({ node, method, ident: firstArg.name });
      },
      'Program:exit'() {
        if (!importsBitsUi && !isSvelteComponent) return;
        const pattern = importsBitsUi ? BITS_UI_SANITIZE_IDENT_RE : SNIPPET_PROPS_IDENT_RE;
        for (const call of pendingCalls) {
          if (pattern.test(call.ident)) {
            context.report({
              node: call.node,
              messageId: 'stripsSymbolAttachments',
              data: { method: call.method, ident: call.ident },
            });
          }
        }
      },
    };
  },
});

const noRuneShadowing = defineRule({
  meta: {
    type: 'problem',
    docs: {
      description:
        'Disallow top-level bindings named state, derived, effect, or bindable (and inspect/host when $inspect/$host is used) in .svelte files, which shadow Svelte 5 runes via $store auto-subscription syntax (store_rune_conflict).',
    },
    messages: {
      shadowsRune:
        'Top-level identifier "{{name}}" in a .svelte file shadows the "${{name}}" rune (Svelte 5 parses "${{name}}" as a store auto-subscription, triggering store_rune_conflict); rename the binding.',
    },
  },
  create(context) {
    const filename = (context.filename ?? '').replaceAll('\\', '/');
    if (!filename.endsWith('.svelte')) {
      return {};
    }

    const conditionalDecls = [];
    const usedConditionalRunes = new Set();

    const checkBindingIdent = (ident) => {
      if (ident?.type !== 'Identifier') return;
      if (SVELTE_CORE_RUNE_SHADOW_NAMES.has(ident.name)) {
        context.report({
          node: ident,
          messageId: 'shadowsRune',
          data: { name: ident.name },
        });
      } else if (SVELTE_CONDITIONAL_RUNE_SHADOW_NAMES.has(ident.name)) {
        conditionalDecls.push(ident);
      }
    };

    const checkDecl = (decl) => {
      if (!decl) return;
      if (decl.type === 'VariableDeclaration') {
        const ids = [];
        for (const item of decl.declarations ?? []) {
          collectPatternIdentifiers(item.id, ids);
        }
        for (const id of ids) {
          checkBindingIdent(id);
        }
      } else if (decl.type === 'FunctionDeclaration' || decl.type === 'ClassDeclaration') {
        checkBindingIdent(decl.id);
      }
    };

    return {
      Program(program) {
        for (const stmt of program.body ?? []) {
          if (stmt.type === 'ImportDeclaration') {
            if (stmt.importKind === 'type') continue;
            for (const spec of stmt.specifiers ?? []) {
              if (spec.importKind === 'type') continue;
              checkBindingIdent(spec.local);
            }
          } else if (stmt.type === 'ExportNamedDeclaration') {
            if (stmt.exportKind === 'type') continue;
            checkDecl(stmt.declaration);
          } else {
            checkDecl(stmt);
          }
        }
      },
      Identifier(node) {
        if (node.name === '$inspect') {
          usedConditionalRunes.add('inspect');
        } else if (node.name === '$host') {
          usedConditionalRunes.add('host');
        }
      },
      'Program:exit'() {
        for (const ident of conditionalDecls) {
          if (usedConditionalRunes.has(ident.name)) {
            context.report({
              node: ident,
              messageId: 'shadowsRune',
              data: { name: ident.name },
            });
          }
        }
      },
    };
  },
});

const noStateEffectGuard = defineRule({
  meta: {
    type: 'problem',
    docs: {
      description:
        'Disallow reading and then writing the same $state variable directly inside $effect/$effect.pre (e.g. first-run/shadow guards), which causes the effect to track its own write and immediately re-run or loop.',
    },
    messages: {
      stateEffectGuard:
        '$state variable "{{name}}" is read and then written directly inside $effect/$effect.pre, causing the effect to track and immediately re-run on its own write. Use a plain `let` variable for first-run/shadow guards or wrap the read in `untrack(() => ...)`.',
    },
  },
  create(context) {
    const stateVars = new Set();
    const untrackLocals = new Set(['untrack']);
    const pendingEffects = [];

    return {
      ImportDeclaration(node) {
        if (node.importKind === 'type') return;
        if (extractStaticSpecifier(node.source) !== 'svelte') return;
        for (const spec of node.specifiers ?? []) {
          if (
            spec.type === 'ImportSpecifier' &&
            spec.importKind !== 'type' &&
            getStaticExportOrImportName(spec.imported) === 'untrack' &&
            spec.local?.type === 'Identifier'
          ) {
            untrackLocals.add(spec.local.name);
          }
        }
      },
      Program(program) {
        for (const stmt of program.body ?? []) {
          const decl = stmt.type === 'ExportNamedDeclaration' ? stmt.declaration : stmt;
          if (decl?.type !== 'VariableDeclaration') continue;
          for (const item of decl.declarations ?? []) {
            if (item.id?.type === 'Identifier' && isSvelteStateCall(unwrapExpression(item.init))) {
              stateVars.add(item.id.name);
            }
          }
        }
      },
      CallExpression(node) {
        if (isSvelteEffectCall(node)) {
          pendingEffects.push(node);
        }
      },
      'Program:exit'() {
        if (stateVars.size === 0 || pendingEffects.length === 0) return;
        for (const effectCall of pendingEffects) {
          const cb = unwrapExpression(effectCall.arguments?.[0]);
          if (
            !cb ||
            (cb.type !== 'ArrowFunctionExpression' && cb.type !== 'FunctionExpression') ||
            !cb.body
          ) {
            continue;
          }
          const { firstReadOrder, lastWrite, compoundWrite } = scanEffectStateAccess(
            cb.body,
            stateVars,
            untrackLocals,
          );
          for (const [name, writeInfo] of lastWrite) {
            const compoundNode = compoundWrite.get(name);
            const firstRead = firstReadOrder.get(name);
            if (compoundNode !== undefined) {
              context.report({
                node: compoundNode,
                messageId: 'stateEffectGuard',
                data: { name },
              });
            } else if (firstRead !== undefined && firstRead < writeInfo.order) {
              context.report({
                node: writeInfo.node,
                messageId: 'stateEffectGuard',
                data: { name },
              });
            }
          }
        }
      },
    };
  },
});

export default definePlugin({
  meta: { name: 'svelte5' },
  rules: {
    'no-svelte4-legacy': noSvelte4Legacy,
    'no-pushstate-in-effect': noPushStateInEffect,
    'no-lucide-barrel-import': noLucideBarrelImport,
    'no-uncleaned-timer-in-effect': noUncleanedTimerInEffect,
    'no-derived-before-state-field': noDerivedBeforeStateField,
    'no-legacy-app-stores': noLegacyAppStores,
    'no-goto-in-effect': noGotoInEffect,
    'no-deprecated-goto-options': noDeprecatedGotoOptions,
    'no-module-scope-runed-effect': noModuleScopeRunedEffect,
    'no-named-import-from-svelte': noNamedImportFromSvelte,
    'no-object-entries-on-snippet-props': noObjectEntriesOnSnippetProps,
    'no-rune-shadowing': noRuneShadowing,
    'no-state-effect-guard': noStateEffectGuard,
  },
});
