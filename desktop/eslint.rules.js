// The public lint rules as plain data, with no imports, so a build that adds
// its own files (Pro) can take them from this checkout without resolving this
// folder's packages. `eslint.config.js` applies them here; the other build's
// config applies the same names with its own copies of the plugins.

/** Folders no config lints. `dist-test-ext` is the test extension's build. */
export const ignores = ['dist', 'dist-test-ext', 'node_modules', 'src-tauri', 'src/bindings', 'test-screens'];

/** Presets applied by name: `js.configs[presets.js]`, `tseslint.configs[presets.typescript]`
 * and `reactHooks.configs[presets.reactHooks].rules`. */
export const presets = { js: 'recommended', typescript: 'strict', reactHooks: 'recommended' };

export const sourceFiles = ['**/*.{ts,tsx}'];

/** Only src/ipc may talk to Tauri; everything else goes through it. */
export const noTauriImports = ['error', { patterns: [{ group: ['@tauri-apps/*'], message: 'Use src/ipc instead.' }] }];

/** Where importing Tauri is allowed. */
export const tauriAllowedFiles = ['src/ipc/**', 'scripts/**', 'src/test/**'];

/** Tests index into known fixtures; a wrong index fails the test anyway. */
export const testFiles = ['**/*.test.{ts,tsx}', 'src/test/**'];
export const testRules = { '@typescript-eslint/no-non-null-assertion': 'off' };

/** Files that run in Node, not the browser. */
export const nodeFiles = ['scripts/**', 'e2e/**'];
