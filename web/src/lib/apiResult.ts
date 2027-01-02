import type { ErrorResponse } from '@datropix/api-client';
import { type DependencyList, useCallback, useEffect, useMemo, useRef, useState } from 'react';

/**
 * How a screen sees a failed API call: the HTTP status class decides the state it shows
 * (401 → session ended, 403 → denied, else → error with the request reference).
 */
export interface ApiFailure {
  readonly kind: 'unauthenticated' | 'denied' | 'error';
  /** Contract `ErrorCode`, or `NETWORK` when the request never got an answer. */
  readonly code: string;
  readonly requestId: string | null;
  /** Field-level problems (`VALIDATION_FAILED`, `CONFLICT`). */
  readonly details: ReadonlyArray<{ field: string; code: string }>;
}

/** The result shape of every generated-client call (`openapi-fetch`). */
export interface ClientResult<T> {
  data?: T;
  error?: ErrorResponse | unknown;
  response: Response;
}

function isErrorResponse(value: unknown): value is ErrorResponse {
  if (!value || typeof value !== 'object') return false;
  const body = (value as { error?: unknown }).error;
  return !!body && typeof body === 'object' && typeof (body as { code?: unknown }).code === 'string';
}

export function failureFromResponse(response: Response, body: unknown): ApiFailure {
  const kind = response.status === 401 ? 'unauthenticated' : response.status === 403 ? 'denied' : 'error';
  if (isErrorResponse(body)) {
    return {
      kind,
      code: body.error.code,
      requestId: body.error.request_id ?? null,
      details: Array.isArray(body.error.details) ? body.error.details : [],
    };
  }
  const code = kind === 'unauthenticated' ? 'UNAUTHENTICATED' : kind === 'denied' ? 'FORBIDDEN' : 'INTERNAL';
  return { kind, code, requestId: response.headers.get('x-request-id'), details: [] };
}

export const NETWORK_FAILURE: ApiFailure = { kind: 'error', code: 'NETWORK', requestId: null, details: [] };

/** No answer, or one that does not say whether anything was saved. */
export const isUnsure = ({ code }: Pick<ApiFailure, 'code'>): boolean => ['NETWORK', 'INTERNAL', 'SERVICE_UNAVAILABLE'].includes(code);

export type CallOutcome<T> = { ok: true; data: T } | { ok: false; failure: ApiFailure };

/** Runs one generated-client call and folds every failure (HTTP or network) into an `ApiFailure`. */
export async function callApi<T>(run: () => Promise<ClientResult<T>>): Promise<CallOutcome<T>> {
  try {
    const result = await run();
    if (result.response.ok && result.data !== undefined) return { ok: true, data: result.data };
    return { ok: false, failure: failureFromResponse(result.response, result.error) };
  } catch {
    return { ok: false, failure: NETWORK_FAILURE };
  }
}

export type LoadState<T> =
  | { status: 'loading' }
  | { status: 'ready'; data: T }
  | { status: 'failed'; failure: ApiFailure };

/**
 * Loads data for a screen: `loading` → `ready` | `failed`, with `reload()` for the retry button
 * and `setData()` to show a saved result without refetching. A response that arrives after the
 * inputs changed (or the screen left) is dropped, and so is what a `setData` of earlier inputs is given: a late answer
 * about one thing never stands under another. `setData` says whether it was taken.
 */
export function useApiLoad<T>(load: () => Promise<ClientResult<T>>, deps: DependencyList) {
  const [state, setState] = useState<LoadState<T>>({ status: 'loading' });
  const [attempt, setAttempt] = useState(0);
  const loadRef = useRef(load);
  /** One for each set of inputs; `current` is that of the inputs shown now. */
  // eslint-disable-next-line react-hooks/exhaustive-deps -- the caller lists the inputs of `load`
  const inputs = useMemo(() => ({}), deps);
  const current = useRef<object>(inputs);
  // Declared before the loading effect, so it runs first: the effect below always calls the latest `load`.
  useEffect(() => {
    loadRef.current = load;
    current.current = inputs;
  });

  useEffect(() => {
    let active = true;
    setState({ status: 'loading' });
    void callApi(() => loadRef.current()).then((outcome) => {
      if (!active) return;
      setState(outcome.ok ? { status: 'ready', data: outcome.data } : { status: 'failed', failure: outcome.failure });
    });
    return () => {
      active = false;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps -- the caller lists the inputs of `load`
  }, [...deps, attempt]);

  const reload = useCallback(() => setAttempt((n) => n + 1), []);
  const setData = useCallback(
    (data: T) => {
      if (current.current !== inputs) return false;
      setState({ status: 'ready', data });
      return true;
    },
    [inputs],
  );
  return { state, reload, setData };
}
