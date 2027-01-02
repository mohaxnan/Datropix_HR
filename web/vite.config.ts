/// <reference types="vitest/config" />
import { fileURLToPath, URL } from 'node:url';
import tailwindcss from '@tailwindcss/vite';
import react from '@vitejs/plugin-react';
import { type Plugin, defineConfig } from 'vite';
import { WORD_PARTS, type WordPart, type Words, wordsOf } from './src/modules/payroll/words/table.ts';

// The browser calls the API on the web origin (no CORS, no API address in the bundle).
// `vite dev` / `vite preview` forward API paths to the local API (default = the API's default bind address).
const apiProxyTarget = process.env.WEB_API_PROXY_TARGET ?? 'http://127.0.0.1:8080';
const apiProxy = { '/health': apiProxyTarget, '/v1': apiProxyTarget };

// The Keycloak account console of the realm (T-0095): the account menu links to its pages. Public,
// not a secret; empty = the links are hidden.
const idpAccountUrl = process.env.WEB_IDP_ACCOUNT_URL ?? '';

/** Folder of a module for the report: the npm package, or the source folder two levels deep. */
function moduleGroup(id: string): string {
  const path = id.replace(/\\/g, '/').replace(/\?.*$/, '');
  const pkg = path.match(/node_modules\/((?:@[^/]+\/)?[^/]+)/);
  if (pkg?.[1]) return pkg[1];
  const source = path.match(/\/(web\/src|packages)\/(.*)$/);
  if (!source?.[2]) return path;
  return `${source[1]}/${source[2].split('/').slice(0, 2).join('/')}`;
}

/**
 * Build log: what the start-up JS is made of (the entry + every chunk it imports statically = what index.html
 * preloads; scripts/check-bundle-budget.js checks the total). Sizes are before minification, largest first, so
 * the next lazy cut is easy to find when the budget fails.
 */
function startUpReport(): Plugin {
  return {
    name: 'datropix-start-up-report',
    apply: 'build',
    generateBundle(_options, bundle) {
      const chunks = new Map(
        Object.values(bundle).flatMap((output) => (output.type === 'chunk' ? [[output.fileName, output] as const] : [])),
      );
      const queue = [...chunks.values()].filter((chunk) => chunk.isEntry).map((chunk) => chunk.fileName);
      const seen = new Set<string>();
      const groups = new Map<string, number>();
      while (queue.length > 0) {
        const name = queue.shift() as string;
        const chunk = chunks.get(name);
        if (!chunk || seen.has(name)) continue;
        seen.add(name);
        queue.push(...chunk.imports);
        for (const [id, module] of Object.entries(chunk.modules)) {
          const group = moduleGroup(id);
          groups.set(group, (groups.get(group) ?? 0) + module.renderedLength);
        }
      }
      const largest = [...groups].sort((a, b) => b[1] - a[1]).slice(0, 30);
      console.log(`start-up report: ${[...seen].join(', ')}`);
      for (const [group, bytes] of largest) console.log(`start-up report: ${(bytes / 1000).toFixed(1).padStart(7)} kB ${group}`);
    },
  };
}

/**
 * Every lazy `import()` carries the list of the files its page needs, so that the browser fetches them side by side.
 * With about 120 lazy pages these lists were a third of the entry chunk, and much of them named files that start-up has
 * already loaded (React, the strings of the shell, the button). Those are left out: asking for them again fetches nothing.
 */
const startUpFiles = new Set<string>();

function knowStartUpFiles(): Plugin {
  return {
    name: 'datropix-know-start-up-files',
    apply: 'build',
    generateBundle: {
      // Before Vite writes the lists in its own generateBundle.
      order: 'pre',
      handler(_options, bundle) {
        startUpFiles.clear();
        for (const output of Object.values(bundle)) {
          if (output.type === 'chunk' && output.isEntry) startUpFiles.add(output.fileName);
        }
        // A Set visits what is added while it is walked: the entry, what it imports, and so on.
        for (const name of startUpFiles) {
          const chunk = bundle[name];
          if (chunk?.type === 'chunk') for (const imported of chunk.imports) startUpFiles.add(imported);
        }
      },
    },
  };
}

/**
 * `payroll.json?words=run` is the payroll words of one part (src/modules/payroll/words/table.ts). Tests render single
 * components, not pages: there `base` is the whole file, and words.test.ts checks what each page loads.
 */
function payrollWords(): Plugin {
  return {
    name: 'datropix-payroll-words',
    enforce: 'pre',
    transform(code, id) {
      const part = id.match(/[\\/]payroll\.json\?words=(\w+)$/)?.[1];
      if (!part) return null;
      if (!WORD_PARTS.includes(part as WordPart)) return this.error(`no part of the payroll words is called ${part}`);
      const whole = JSON.parse(code) as Words;
      const words = process.env.VITEST ? (part === 'base' ? whole : {}) : wordsOf(whole, part as WordPart);
      // Written as a script here: Vite's own JSON step leaves an address with `?words=` alone.
      return { code: `export default JSON.parse(${JSON.stringify(JSON.stringify(words))});`, map: null, moduleType: 'js' };
    },
  };
}

export default defineConfig({
  plugins: [payrollWords(), react(), tailwindcss(), startUpReport(), knowStartUpFiles()],
  define: { 'import.meta.env.VITE_IDP_ACCOUNT_URL': JSON.stringify(idpAccountUrl) },
  resolve: {
    alias: { '@': fileURLToPath(new URL('./src', import.meta.url)) },
  },
  build: {
    modulePreload: {
      // index.html (`html`) keeps its own list: those are the start-up files themselves.
      resolveDependencies: (_file, deps, { hostType }) => (hostType === 'js' ? deps.filter((dep) => !startUpFiles.has(dep)) : deps),
    },
    rolldownOptions: {
      output: {
        // T-0134: React (react-dom = ~45 % of the start-up JS) gets its own file. It changes only on a
        // dependency bump, so browsers keep it cached across deploys. The entry imports it statically → Vite
        // emits <link rel="modulepreload"> for it in index.html: fetched in parallel with the entry, never
        // later. Only React: a group for libraries that lazy pages also use (i18next, tailwind-merge, cva)
        // pulled their lazy-only parts into start-up (+12 kB measured), so the rest is left to Rolldown.
        // Budgets: scripts/check-bundle-budget.js.
        codeSplitting: {
          groups: [
            { name: 'vendor-react', test: /[\\/]node_modules[\\/](react|react-dom|scheduler)[\\/]/ },
            // T-0280: one file for each part and language of the payroll words. Both languages are still downloaded (the
            // settings search looks in both); loading only the chosen language is the next step.
            ...WORD_PARTS.flatMap((part) =>
              ['ar', 'en'].map((locale) => ({
                name: `payroll-words-${part}-${locale}`,
                test: new RegExp(`[\\\\/]locales[\\\\/]${locale}[\\\\/]payroll\\.json\\?words=${part}$`),
              })),
            ),
          ],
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
    // Room for a few waits of `asyncUtilTimeout` (src/test/setup.ts) in one test; the default is 5000 ms.
    testTimeout: 20_000,
  },
});
