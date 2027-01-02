import { withoutPersonalParams } from '@/lib/personalParams';

/**
 * Where to go after signing in. Only an in-app path is accepted (no open redirect): it must start
 * with one `/`, stay on this origin and not point back into the sign-in pages. Anything else → `/`.
 */
export function safeReturnPath(raw: string | null | undefined): string {
  if (!raw || !raw.startsWith('/') || raw.startsWith('//') || raw.startsWith('/\\')) return '/';
  const base = 'https://app.invalid';
  try {
    const url = new URL(raw, base);
    if (url.origin !== base) return '/';
    if (url.pathname === '/auth' || url.pathname.startsWith('/auth/')) return '/';
    return `${url.pathname}${url.search}${url.hash}`;
  } catch {
    return '/';
  }
}

/**
 * The current in-app location (path + query), e.g. to come back here after signing in. Without what this person chose on
 * the page: somebody else may sign in, or the same person in another company.
 */
export function currentLocation(): string {
  return `${window.location.pathname}${withoutPersonalParams()}`;
}

function withNext(path: string, next: string, extra: Record<string, string> = {}): string {
  const params = new URLSearchParams(extra);
  const safeNext = safeReturnPath(next);
  if (safeNext !== '/') params.set('next', safeNext);
  const query = params.toString();
  return query ? `${path}?${query}` : path;
}

export const AUTH_PATHS = {
  login: '/auth/login',
  callback: '/auth/callback',
  chooseCompany: '/auth/choose-company',
  signedOut: '/auth/signed-out',
} as const;

export function loginPath(next: string): string {
  return withNext(AUTH_PATHS.login, next);
}

export function chooseCompanyPath(next: string): string {
  return withNext(AUTH_PATHS.chooseCompany, next);
}

export function signedOutPath(reason: 'expired' | 'signed-out', next = '/'): string {
  return reason === 'expired' ? withNext(AUTH_PATHS.signedOut, next, { reason: 'expired' }) : AUTH_PATHS.signedOut;
}

export function isAuthPath(pathname: string): boolean {
  return pathname === '/auth' || pathname.startsWith('/auth/');
}

/**
 * The invite link Keycloak's e-mail ends on (`{WEB_ORIGIN}/invite/accept?token=…`, T-0093 part 3). Outside
 * `/auth/` because the address is fixed by the server; like the sign-in pages it needs no session.
 */
export const INVITE_ACCEPT_PATH = '/invite/accept';

export function isInvitePath(pathname: string): boolean {
  return pathname.replace(/\/+$/, '') === INVITE_ACCEPT_PATH;
}
