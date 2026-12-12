/// <reference types="vitest/config" />
import { fileURLToPath, URL } from 'node:url';
import tailwindcss from '@tailwindcss/vite';
import react from '@vitejs/plugin-react';
import { defineConfig } from 'vite';

// The browser calls the API on the web origin (no CORS, no API address in the bundle).
// `vite dev` / `vite preview` forward API paths to the local API (default = the API's default bind address).
const apiProxyTarget = process.env.WEB_API_PROXY_TARGET ?? 'http://127.0.0.1:8080';
const apiProxy = { '/health': apiProxyTarget, '/v1': apiProxyTarget };

// The Keycloak account console of the realm (T-0095): the account menu links to its pages. Public,
// not a secret; empty = the links are hidden.
const idpAccountUrl = process.env.WEB_IDP_ACCOUNT_URL ?? '';

export default defineConfig({
  plugins: [react(), tailwindcss()],
  define: { 'import.meta.env.VITE_IDP_ACCOUNT_URL': JSON.stringify(idpAccountUrl) },
  resolve: {
    alias: { '@': fileURLToPath(new URL('./src', import.meta.url)) },
  },
  build: {
    rolldownOptions: {
      output: {
        // T-0134: React (react-dom = ~45 % of the start-up JS) gets its own file. It changes only on a
        // dependency bump, so browsers keep it cached across deploys. The entry imports it statically → Vite
        // emits <link rel="modulepreload"> for it in index.html: fetched in parallel with the entry, never
        // later. Only React: a group for libraries that lazy pages also use (i18next, tailwind-merge, cva)
        // pulled their lazy-only parts into start-up (+12 kB measured), so the rest is left to Rolldown.
        // Budgets: scripts/check-bundle-budget.js.
        codeSplitting: {
          groups: [{ name: 'vendor-react', test: /[\\/]node_modules[\\/](react|react-dom|scheduler)[\\/]/ }],
        },
      },
    },
  },
  server: { proxy: apiProxy },
  preview: { proxy: apiProxy },
  test: {
    environment: 'jsdom',
    setupFiles: ['./src/test/setup.ts'],
    include: ['src/**/*.test.{ts,tsx}', 'lint-rules/**/*.test.js', 'keycloak-theme/**/*.test.ts'],
    css: false,
  },
});
