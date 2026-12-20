// Linting for .ts/.svelte, and the parser mido's size/analysis gates measure
// through (it injects the max-lines/complexity/sonarjs rules — lint rules
// here are the real ones it also runs).
import tsParser from '@typescript-eslint/parser';
import sonarjs from 'eslint-plugin-sonarjs';
import svelte from 'eslint-plugin-svelte';

export default [
  ...svelte.configs['flat/recommended'],
  {
    files: ['src/**/*.ts', '*.ts'],
    languageOptions: { parser: tsParser },
    plugins: { sonarjs },
  },
  {
    files: ['src/**/*.svelte'],
    languageOptions: {
      parserOptions: { parser: tsParser },
    },
    rules: {
      // Navigation uses plain hrefs/goto() strings (no typed resolve()).
      'svelte/no-navigation-without-resolve': 'off',
      // svelte-ignore comments silence svelte-check, which owns their validity.
      'svelte/no-unused-svelte-ignore': 'off',
    },
  },
  {
    ignores: ['dist/', '.svelte-kit/', 'coverage/'],
  },
];
