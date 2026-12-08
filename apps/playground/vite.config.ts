import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { defineConfig } from 'vite';
import react from '@vitejs/plugin-react';

const __dirname = path.dirname(fileURLToPath(import.meta.url));

export default defineConfig({
  plugins: [react()],
  resolve: {
    alias: {
      '@voxlet/core': path.resolve(__dirname, '../../packages/core/src/index.ts'),
      '@voxlet/web': path.resolve(__dirname, '../../packages/web/src/index.ts'),
    },
  },
});
