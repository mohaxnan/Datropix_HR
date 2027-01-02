import type { ApiClient, Schemas } from '@datropix/api-client';
import { createContext, type ReactNode, useCallback, useContext, useEffect, useMemo, useRef, useState } from 'react';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi } from '@/lib/apiResult';
import { forgetThisTab } from '@/lib/thisTab';

export type SessionView = Schemas['SessionView'];
export type MembershipView = Schemas['MembershipView'];

/** Header the contract requires on every state-changing request (securitySchemes.csrf). */
export const CSRF_HEADER = 'X-CSRF-Token';
const SAFE_METHODS = new Set(['GET', 'HEAD', 'OPTIONS']);

/**
 * - `none`: no session (never signed in, or the cookie is gone) → the guard starts a sign-in.
 * - `expired`: an API call answered 401 while signed in (idle/absolute timeout, revoked).
 * - `signed-out`: the user signed out here.
 */
export type SignedOutReason = 'none' | 'expired' | 'signed-out';

export type SessionState =
  | { status: 'loading' }
  | { status: 'signed-in'; session: SessionView }
  | { status: 'signed-out'; reason: SignedOutReason }
  | { status: 'failed'; failure: ApiFailure };

export interface SessionContextValue {
  readonly state: SessionState;
  /** Ask the server again (`GET /v1/auth/session`). */
  readonly reload: () => void;
  /** A callback or company switch returned a new session. */
  readonly signedIn: (session: SessionView) => void;
  readonly signedOut: (reason: SignedOutReason) => void;
}

const SessionContext = createContext<SessionContextValue | null>(null);

type Middleware = Parameters<ApiClient['use']>[0];

/**
 * Holds the signed-in session for the app. The session itself is the HttpOnly `__Host-` cookie the
 * browser sends; this provider only keeps the server's `SessionView` IN MEMORY — never in
 * localStorage/sessionStorage — and plugs one middleware into the generated client that:
 * - adds `X-CSRF-Token` (the session's token) to every state-changing request, and
 * - notices a 401 on a normal API call while signed in → the session ended (`expired`).
 */
export function SessionProvider({ children }: { children: ReactNode }) {
  const client = useApiClient();
  const [state, setState] = useState<SessionState>({ status: 'loading' });
  const csrfToken = useRef<string | null>(null);
  // Every change bumps the version; a session load that started before it is dropped (no race
  // between the first `GET /session` and the callback page signing in).
  const version = useRef(0);

  const apply = useCallback((next: SessionState) => {
    version.current += 1;
    csrfToken.current = next.status === 'signed-in' ? next.session.csrf_token : null;
    // What another person or company left in this tab is not for who is signed in now (q1029-13).
    if (next.status === 'signed-in') forgetThisTab(next.session.membership_id);
    setState(next);
  }, []);

  useEffect(() => {
    const middleware: Middleware = {
      onRequest({ request }) {
        const token = csrfToken.current;
        if (token && !SAFE_METHODS.has(request.method.toUpperCase()) && !request.headers.has(CSRF_HEADER)) {
          request.headers.set(CSRF_HEADER, token);
        }
        return request;
      },
      onResponse({ request, response }) {
        if (response.status !== 401 || !csrfToken.current) return undefined;
        if (new URL(request.url).pathname.startsWith('/v1/auth/')) return undefined;
        apply({ status: 'signed-out', reason: 'expired' });
        return undefined;
      },
    };
    client.use(middleware);
    return () => client.eject(middleware);
  }, [client, apply]);

  const reload = useCallback(() => {
    version.current += 1;
    const started = version.current;
    setState({ status: 'loading' });
    void callApi(() => client.GET('/v1/auth/session')).then((outcome) => {
      if (started !== version.current) return;
      if (outcome.ok) apply({ status: 'signed-in', session: outcome.data });
      else if (outcome.failure.kind === 'unauthenticated') apply({ status: 'signed-out', reason: 'none' });
      else apply({ status: 'failed', failure: outcome.failure });
    });
  }, [client, apply]);

  useEffect(() => {
    reload();
  }, [reload]);

  const value = useMemo<SessionContextValue>(
    () => ({
      state,
      reload,
      signedIn: (session) => apply({ status: 'signed-in', session }),
      signedOut: (reason) => apply({ status: 'signed-out', reason }),
    }),
    [state, reload, apply],
  );

  return <SessionContext.Provider value={value}>{children}</SessionContext.Provider>;
}

export function useSession(): SessionContextValue {
  const value = useContext(SessionContext);
  if (!value) throw new Error('useSession must be used inside <SessionProvider>');
  return value;
}

/** For shared chrome (top bar) that may also render outside the app (tests, error pages). */
export function useOptionalSession(): SessionContextValue | null {
  return useContext(SessionContext);
}

/** The membership this session acts for. */
export function currentMembership(session: SessionView): MembershipView | undefined {
  return session.memberships.find((membership) => membership.tenant_id === session.tenant_id);
}

/** The company name in the UI language (Arabic first; English falls back to Arabic when empty). */
export function companyName(membership: MembershipView, locale: string): string {
  return locale === 'en' && membership.tenant_name_en ? membership.tenant_name_en : membership.tenant_name_ar;
}
