import { type ApiClient, createApiClient } from '@datropix/api-client';
import { createContext, type ReactNode, useContext } from 'react';

/**
 * The web app talks to the API on its own origin: in development Vite proxies `/health` and `/v1`
 * to the API (vite.config.ts, WEB_API_PROXY_TARGET); in staging/production the same reverse proxy
 * serves both. Same origin = no CORS and no API address baked into the bundle.
 */
export function createWebApiClient(baseUrl: string = window.location.origin): ApiClient {
  return createApiClient({ baseUrl });
}

const ApiClientContext = createContext<ApiClient | null>(null);

/** Provides the generated API client to the app (tests pass a client with a stub `fetch`). */
export function ApiClientProvider({ client, children }: { client: ApiClient; children: ReactNode }) {
  return <ApiClientContext.Provider value={client}>{children}</ApiClientContext.Provider>;
}

/** The ONLY way screens reach the API (PROTOCOL §4: generated client, never a hand-written fetch). */
export function useApiClient(): ApiClient {
  const client = useContext(ApiClientContext);
  if (!client) throw new Error('useApiClient must be used inside <ApiClientProvider>');
  return client;
}
