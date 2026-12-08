import type { ApiClient } from '@datropix/api-client';
import { useCallback, useEffect, useRef, useState } from 'react';

/**
 * - `checking`: first check in flight;
 * - `ok`: the API answered 200 with `status: "OK"` (and `database: "OK"` when the field is present);
 * - `degraded`: the API is running but its database is not: the T-0035 contract answers
 *   503 SERVICE_UNAVAILABLE with `details: [{ field: "database", code: "UNAVAILABLE" }]`;
 * - `down`: no answer, a network error, or any other non-2xx response.
 */
export type ApiHealthState = 'checking' | 'ok' | 'degraded' | 'down';

/** How often the shell re-checks the API while the page is open and visible. */
export const API_HEALTH_INTERVAL_MS = 60_000;

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null;
}

/**
 * True for the T-0035 "database unavailable" answer: a 503 standard error body whose
 * `details` names the `database` check. Read defensively so a proxy page or any other
 * 503 body still counts as `down`.
 */
function isDatabaseUnavailable(status: number, body: unknown): boolean {
  if (status !== 503 || !isRecord(body) || !isRecord(body.error)) return false;
  const { code, details } = body.error;
  return (
    code === 'SERVICE_UNAVAILABLE' &&
    Array.isArray(details) &&
    details.some((detail) => isRecord(detail) && detail.field === 'database')
  );
}

/** 200 body check: `status` must be OK; `database` (required by T-0035) must be OK when present. */
function isHealthy(body: unknown): boolean {
  if (!isRecord(body) || body.status !== 'OK') return false;
  return !('database' in body) || body.database === 'OK';
}

export async function checkApiHealth(client: ApiClient, signal?: AbortSignal): Promise<Exclude<ApiHealthState, 'checking'>> {
  try {
    const { data, error, response } = await client.GET('/health', { signal });
    if (response.ok) return isHealthy(data) ? 'ok' : 'down';
    return isDatabaseUnavailable(response.status, error) ? 'degraded' : 'down';
  } catch {
    // Network failure (server stopped, offline, proxy error) — never a crash.
    return 'down';
  }
}

/**
 * Checks the API on mount, then every `intervalMs` while the tab is visible; a tab that
 * becomes visible again re-checks at once. `recheck()` runs a check now (background checks keep the
 * last state shown); `manualRecheck()` is for the user's button: it shows `checking` until the answer.
 */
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
    let timer: number | undefined;
    const start = () => {
      if (timer === undefined) timer = window.setInterval(recheck, intervalMs);
    };
    const stop = () => {
      window.clearInterval(timer);
      timer = undefined;
    };
    const onVisibilityChange = () => {
      if (document.visibilityState === 'hidden') {
        stop();
      } else {
        recheck();
        start();
      }
    };

    recheck();
    if (document.visibilityState !== 'hidden') start();
    document.addEventListener('visibilitychange', onVisibilityChange);
    return () => {
      stop();
      document.removeEventListener('visibilitychange', onVisibilityChange);
      controller.current?.abort();
    };
  }, [recheck, intervalMs]);

  const manualRecheck = useCallback(() => {
    setState('checking');
    recheck();
  }, [recheck]);

  return { state, recheck, manualRecheck };
}
