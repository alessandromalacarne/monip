import adapter from '@sveltejs/adapter-static';
import { sveltekit } from '@sveltejs/kit/vite';
import { defineConfig } from 'vitest/config';

export default defineConfig({
  // Vitest must resolve Svelte's browser build (mount) instead of the
  // server build; production builds keep default conditions.
  resolve: process.env.VITEST ? { conditions: ['browser'] } : undefined,
  plugins: [
    sveltekit({
      adapter: adapter({
        pages: 'dist',
        assets: 'dist',
        fallback: 'index.html',
        precompress: false,
        strict: true,
      }),
    }),
  ],
  server: {
    proxy: {
      '/api': 'http://127.0.0.1:3000',
      '/health': 'http://127.0.0.1:3000',
    },
  },
  test: {
    include: ['src/**/*.{test,spec}.{ts,js}'],
  },
});
