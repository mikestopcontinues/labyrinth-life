import { definePlugin, defineRule } from 'vite-plus/lint/plugins';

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
        'Avoid import-time side effects in library modules; move executable entrypoints into src/commands/*.sh.ts.',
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

export default definePlugin({
  meta: { name: 'labyrinth' },
  rules: {
    'no-throw-in-pure': noThrowInPure,
    'no-import-time-side-effects': noImportTimeSideEffects,
  },
});
