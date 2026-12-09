import js from '@eslint/js';
import reactHooks from 'eslint-plugin-react-hooks';
import globals from 'globals';
import tseslint from 'typescript-eslint';

export default tseslint.config(
  { ignores: ['dist', 'node_modules', 'src-tauri', 'src/bindings', 'test-screens'] },
  js.configs.recommended,
  ...tseslint.configs.strict,
  {
    files: ['**/*.{ts,tsx}'],
    languageOptions: { globals: globals.browser },
    plugins: { 'react-hooks': reactHooks },
    rules: {
      ...reactHooks.configs.recommended.rules,
      // Only src/ipc may talk to Tauri; everything else goes through it.
      'no-restricted-imports': ['error', { patterns: [{ group: ['@tauri-apps/*'], message: 'Use src/ipc instead.' }] }],
    },
  },
  {
    files: ['src/ipc/**', 'scripts/**', 'src/test/**'],
    rules: { 'no-restricted-imports': 'off' },
  },
  {
    // Tests index into known fixtures; a wrong index fails the test anyway.
    files: ['**/*.test.{ts,tsx}', 'src/test/**'],
    rules: { '@typescript-eslint/no-non-null-assertion': 'off' },
  },
  {
    files: ['scripts/**', 'e2e/**'],
    languageOptions: { globals: globals.node },
  },
);
