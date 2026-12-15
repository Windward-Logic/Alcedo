import js from '@eslint/js';
import reactHooks from 'eslint-plugin-react-hooks';
import globals from 'globals';
import tseslint from 'typescript-eslint';

import {
  ignores,
  nodeFiles,
  noTauriImports,
  presets,
  sourceFiles,
  tauriAllowedFiles,
  testFiles,
  testRules,
} from './eslint.rules.js';

export default tseslint.config(
  { ignores },
  js.configs[presets.js],
  ...tseslint.configs[presets.typescript],
  {
    files: sourceFiles,
    languageOptions: { globals: globals.browser },
    plugins: { 'react-hooks': reactHooks },
    rules: {
      ...reactHooks.configs[presets.reactHooks].rules,
      'no-restricted-imports': noTauriImports,
    },
  },
  {
    files: tauriAllowedFiles,
    rules: { 'no-restricted-imports': 'off' },
  },
  {
    files: testFiles,
    rules: testRules,
  },
  {
    files: nodeFiles,
    languageOptions: { globals: globals.node },
  },
);
