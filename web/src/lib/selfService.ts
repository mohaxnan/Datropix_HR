import { currentMembership, useOptionalSession } from '@/modules/auth/session';

/** Role codes that only give access to one's own data (the seeded `employee` role). */
export const SELF_SERVICE_ROLES: ReadonlySet<string> = new Set(['employee']);

/**
 * True when every role the user has in this company is a self-service role: the app then shows the
 * employee home and only the "my …" menu. Any other role (or none known) → the full menu, and the
 * server decides per call. MENU SHAPING IS CONVENIENCE ONLY: every `/v1/*` call is checked server side.
 */
export function isSelfServiceOnly(roleCodes: readonly string[] | null | undefined): boolean {
  if (!roleCodes || roleCodes.length === 0) return false;
  return roleCodes.every((code) => SELF_SERVICE_ROLES.has(code));
}

/** `isSelfServiceOnly` for the signed-in session (false while loading or outside the app). */
export function useSelfServiceOnly(): boolean {
  const session = useOptionalSession();
  if (session?.state.status !== 'signed-in') return false;
  return isSelfServiceOnly(currentMembership(session.state.session)?.role_codes);
}
