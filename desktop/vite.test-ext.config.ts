import react from '@vitejs/plugin-react';
import { defineConfig } from 'vite';

// The test binary's front end (test-extension/web), built into dist-test-ext/.
// It imports the app's own src/main, so it carries the same page plus the echo extension.
export default defineConfig({
  root: 'test-extension/web',
  plugins: [react()],
  clearScreen: false,
  build: { target: 'es2022', sourcemap: false, outDir: '../../dist-test-ext', emptyOutDir: true },
});
