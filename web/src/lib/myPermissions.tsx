import { type ReactNode, useEffect, useMemo, useState } from 'react';
import { useApiClient } from '@/lib/api';
import { callApi } from '@/lib/apiResult';
import { type Permissions, PermissionsProvider, UNKNOWN_PERMISSIONS, grantedPermissions } from '@/lib/permissions';
import { useOptionalSession } from '@/modules/auth/session';

/**
 * The signed-in user's own permissions, app-wide.
 *
 * T-0141 (UAT L6): the session carries the caller's effective permission codes (`SessionView.permissions`,
 * T-0140) → no extra call. When that list is missing or empty (an older server), the fallback is the
 * T-0145w call every user may make: `GET /v1/access/users/{own membership}/effective-permissions`. Until one
 * answers — or if it fails or returns an unexpected shape — nothing is known and every item stays (the
 * server still decides on every call).
 */
export function MyPermissionsProvider({ children }: { children: ReactNode }) {
  const session = useOptionalSession();
  const signedIn = session?.state.status === 'signed-in' ? session.state.session : null;
  const membershipId = signedIn?.membership_id ?? null;
  const sessionCodes = signedIn?.permissions;
  const fromSession = Array.isArray(sessionCodes) && sessionCodes.length > 0 ? sessionCodes : null;
  const sessionKey = fromSession ? fromSession.join(' ') : null;
  const client = useApiClient();
  const [fetched, setFetched] = useState<Permissions>(UNKNOWN_PERMISSIONS);
  const known = useMemo(() => (sessionKey === null ? null : grantedPermissions(sessionKey.split(' '))), [sessionKey]);

  useEffect(() => {
    setFetched(UNKNOWN_PERMISSIONS);
    if (!membershipId || sessionKey !== null) return;
    let active = true;
    void callApi(() =>
      client.GET('/v1/access/users/{membership_id}/effective-permissions', {
        params: { path: { membership_id: membershipId } },
      }),
    ).then((outcome) => {
      if (!active || !outcome.ok) return;
      const items: unknown = (outcome.data as { items?: unknown }).items;
      if (!Array.isArray(items)) return;
      const codes = items.flatMap((item) =>
        item && typeof item === 'object' && typeof (item as { code?: unknown }).code === 'string'
          ? [(item as { code: string }).code]
          : [],
      );
      setFetched(grantedPermissions(codes));
    });
    return () => {
      active = false;
    };
  }, [client, membershipId, sessionKey]);

  return <PermissionsProvider value={known ?? fetched}>{children}</PermissionsProvider>;
}
