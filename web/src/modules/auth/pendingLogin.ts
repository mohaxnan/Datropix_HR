/**
 * The one thing the browser must carry across the Keycloak round trip: the PRE-SESSION CSRF token
 * (contract `LoginStartResponse.csrf_token`), plus where to go afterwards.
 *
 * Why sessionStorage is acceptable here (T-0095 decision D3): this token is not a credential. It is
 * single-use, lives 10 minutes, and is worthless without the HttpOnly `__Host-` pre-session cookie
 * it is bound to; its only job is to prove the callback POST comes from this tab (AC-C3). Session
 * tokens are NEVER stored by the web app — the session lives only in the HttpOnly cookie, and the
 * session CSRF token lives only in memory (SessionProvider). The entry is removed as soon as the
 * callback is answered.
 */
export interface PendingLogin {
  readonly csrfToken: string;
  /** In-app path to open after signing in (already checked by `safeReturnPath`). */
  readonly returnTo: string;
  /** Set when a company switch needs a step-up: the callback POST names this company. */
  readonly tenantId: string | null;
  readonly createdAt: number;
}

export const PENDING_LOGIN_KEY = 'datropix.auth.pending';
/** Same lifetime as the server's login state (contract: 10 minutes). */
export const PENDING_LOGIN_TTL_MS = 10 * 60 * 1000;

export function savePendingLogin(value: Omit<PendingLogin, 'createdAt'>, now = Date.now()): boolean {
  try {
    window.sessionStorage.setItem(PENDING_LOGIN_KEY, JSON.stringify({ ...value, createdAt: now }));
    return true;
  } catch {
    return false;
  }
}

function isPendingLogin(value: unknown): value is PendingLogin {
  if (!value || typeof value !== 'object') return false;
  const entry = value as Record<string, unknown>;
  return (
    typeof entry.csrfToken === 'string' &&
    entry.csrfToken.length > 0 &&
    typeof entry.returnTo === 'string' &&
    (entry.tenantId === null || typeof entry.tenantId === 'string') &&
    typeof entry.createdAt === 'number'
  );
}

/** The pending login of this tab, or null when there is none, it is malformed or it expired. */
export function readPendingLogin(now = Date.now()): PendingLogin | null {
  try {
    const raw = window.sessionStorage.getItem(PENDING_LOGIN_KEY);
    if (!raw) return null;
    const parsed: unknown = JSON.parse(raw);
    if (!isPendingLogin(parsed)) return null;
    if (now - parsed.createdAt > PENDING_LOGIN_TTL_MS || parsed.createdAt > now + 60_000) return null;
    return parsed;
  } catch {
    return null;
  }
}

export function clearPendingLogin(): void {
  try {
    window.sessionStorage.removeItem(PENDING_LOGIN_KEY);
  } catch {
    // Storage unavailable: nothing was stored.
  }
}
