import type { ApiClient } from '@datropix/api-client';
import { useCallback, useEffect, useRef, useState } from 'react';

/**
 * - `checking`: first check in flight;
 * - `ok`: the API answered 200 with status OK (and the database is fine, if reported);
 * - `degraded`: the API answered but reports the database as unavailable (T-0035 shape);
 * - `down`: no answer, a network error, or any non-2xx response.
 */
export type ApiHealthState = 'checking' | 'ok' | 'degraded' | 'down';

/** How often the shell re-checks the API while the page is open. */
export const API_HEALTH_INTERVAL_MS = 60_000;

/**
 * Reads the optional `db` field without depending on it: today's contract has no `db`;
 * T-0035 adds `db: "ok" | "unavailable"` (and answers 503 when it is unavailable).
 */
function databaseUnavailable(body: unknown): boolean {
  return typeof body === 'object' && body !== null && 'db' in body && body.db === 'unavailable';
}

export async function checkApiHealth(client: ApiClient, signal?: AbortSignal): Promise<Exclude<ApiHealthState, 'checking'>> {
  try {
    const { data, error, response } = await client.GET('/health', { signal });
    if (databaseUnavailable(data ?? error)) return 'degraded';
    return response.ok && data?.status === 'OK' ? 'ok' : 'down';
  } catch {
    // Network failure (server stopped, offline, proxy error) — never a crash.
    return 'down';
  }
}

/** Checks the API on mount, then every `intervalMs`; `recheck()` runs a check now. */
export function useApiHealth(client: ApiClient, intervalMs: number = API_HEALTH_INTERVAL_MS) {
  const [state, setState] = useState<ApiHealthState>('checking');
  const controller = useRef<AbortController | null>(null);

  const recheck = useCallback(() => {
    controller.current?.abort();
    const current = new AbortController();
    controller.current = current;
    void checkApiHealth(client, current.signal).then((result) => {
      if (!current.signal.aborted) setState(result);
    });
  }, [client]);

  useEffect(() => {
    recheck();
    const timer = window.setInterval(recheck, intervalMs);
    return () => {
      window.clearInterval(timer);
      controller.current?.abort();
    };
  }, [recheck, intervalMs]);

  return { state, recheck };
}
