// import

import globals from 'globals';
import js from '@eslint/js';
import ts from 'typescript-eslint';
import tsParser from '@typescript-eslint/parser';
import stylistic from '@stylistic/eslint-plugin';
import { defineConfig, Config } from 'eslint/config';

// export

/** @type {import('eslint').Linter.Config} */
export default defineConfig([
  {
    plugins: {
      '@stylistic': stylistic,
    },
    languageOptions: {
      globals: globals.browser,
      parser: tsParser,
      parserOptions: {
        project: './tsconfig.json',
      },
    },
    ignores: [
      'node_modules',
      'archive',
    ],
  },
  js.configs.recommended,
  ...ts.configs.recommendedTypeChecked,
  stylistic.configs['recommended-flat'],
  stylistic.configs.customize({
    braceStyle: '1tbs',
    commaDangle: 'only-multiline',
    semi: true,
  }),
  {
    rules: {
      '@typescript-eslint/no-unused-vars': ['error', { argsIgnorePattern: '(one|many)' }],
      '@typescript-eslint/no-unused-vars': 'off',
    },
  }
]);
