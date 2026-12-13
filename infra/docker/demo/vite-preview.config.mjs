// Fast demo web server (T-0155): `vite preview` serving the BUILT web app instead of the dev server.
//   started by scripts/demo-up.sh --release | --prebuilt <dir>;  checked by .github/workflows/perf.yml
//
// Vite's preview server already compresses text responses (brotli/gzip, @polka/compression) and proxies the api
// paths; this file only points it at a dist folder anywhere on disk and adds cache headers:
//   /assets/*  file names carry a content hash  -> "public, max-age=31536000, immutable" (never asked again)
//   anything else (index.html, the SPA fallback) -> "no-cache" (revalidated with the ETag, so a new build shows)
// No import of web/vite.config.ts on purpose: preview needs none of its build plugins, and keeping them out keeps
// this file free of the web package's dependencies.
//
// Environment: DEMO_WEB_DIST (absolute path of the built web app, default <repo>/web/dist),
//              WEB_API_PROXY_TARGET (the api, e.g. http://127.0.0.1:58300).
import { fileURLToPath } from 'node:url';
import path from 'node:path';

const repo = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '../../..');
const webRoot = path.join(repo, 'web');
const dist = path.resolve(process.env.DEMO_WEB_DIST || path.join(webRoot, 'dist'));
const apiTarget = process.env.WEB_API_PROXY_TARGET || 'http://127.0.0.1:8080';
const apiProxy = { '/health': apiTarget, '/v1': apiTarget };

export const IMMUTABLE = 'public, max-age=31536000, immutable';
export const REVALIDATE = 'no-cache';

/** Cache-Control for a request path of the built app (exported for the unit test). */
export function cacheControlFor(url) {
  const pathname = (url || '/').split('?')[0];
  if (pathname.startsWith('/v1/') || pathname === '/health') return null; // api answers set their own
  return pathname.startsWith('/assets/') ? IMMUTABLE : REVALIDATE;
}

const cacheHeaders = {
  name: 'datropix-demo-cache-headers',
  configurePreviewServer(server) {
    // Runs before Vite's own middlewares (proxy, compression, static files); sirv in preview mode sets no
    // Cache-Control of its own, so this header reaches the browser.
    server.middlewares.use((req, res, next) => {
      const value = cacheControlFor(req.url);
      if (value) res.setHeader('Cache-Control', value);
      next();
    });
  },
};

export default {
  root: webRoot,
  appType: 'spa',
  logLevel: 'info',
  build: { outDir: dist },
  preview: { proxy: apiProxy },
  plugins: [cacheHeaders],
};
