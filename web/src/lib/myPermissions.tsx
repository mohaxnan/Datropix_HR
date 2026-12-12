import { type ReactNode, useEffect, useState } from 'react';
import { useApiClient } from '@/lib/api';
import { callApi } from '@/lib/apiResult';
import { type Permissions, PermissionsProvider, UNKNOWN_PERMISSIONS, grantedPermissions } from '@/lib/permissions';
import { useOptionalSession } from '@/modules/auth/session';

/**
 * The signed-in user's own permissions, app-wide (T-0145w): every user may read his own effective
 * permissions (`GET /v1/access/users/{own membership}/effective-permissions`, spec 06 D4), so the menu
 * and the screens can hide what he may not open. Until it answers — or if it fails or returns an
 * unexpected shape — nothing is known and every item stays (the server still decides on every call).
 */
export function MyPermissionsProvider({ children }: { children: ReactNode }) {
  const session = useOptionalSession();
  const membershipId = session?.state.status === 'signed-in' ? session.state.session.membership_id : null;
  const client = useApiClient();
  const [permissions, setPermissions] = useState<Permissions>(UNKNOWN_PERMISSIONS);

  useEffect(() => {
    setPermissions(UNKNOWN_PERMISSIONS);
    if (!membershipId) return;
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
      setPermissions(grantedPermissions(codes));
    });
    return () => {
      active = false;
    };
  }, [client, membershipId]);

  return <PermissionsProvider value={permissions}>{children}</PermissionsProvider>;
}
