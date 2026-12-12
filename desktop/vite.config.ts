import react from '@vitejs/plugin-react';
import { loadEnv } from 'vite';
import { defineConfig } from 'vitest/config';

// Tauri expects a fixed port in dev and serves `dist/` in builds.
export default defineConfig(({ mode }) => {
  // `tauri build --debug` sets TAURI_ENV_DEBUG for its build command: only
  // then does the test-only editor page (`e2e/editor-guard.mjs`) go into dist/.
  const isDebugBuild = loadEnv(mode, '.', 'TAURI_ENV_').TAURI_ENV_DEBUG === 'true';
  const pages = { index: 'index.html', ...(isDebugBuild ? { editorHarness: 'editor-harness.html' } : {}) };
  return {
    plugins: [react()],
    clearScreen: false,
    server: { port: 1420, strictPort: true, watch: { ignored: ['**/src-tauri/**'] } },
    build: { target: 'es2022', sourcemap: false, rollupOptions: { input: pages } },
    test: {
      environment: 'jsdom',
      globals: true,
      setupFiles: ['./src/test/setup.ts'],
      include: ['src/**/*.test.{ts,tsx}'],
    },
  };
});
