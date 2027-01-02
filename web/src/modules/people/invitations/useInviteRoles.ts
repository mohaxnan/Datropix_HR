import { useMemo } from 'react';
import { useApiClient } from '@/lib/api';
import { type ClientResult, useApiLoad } from '@/lib/apiResult';
import { rolesApi } from '@/modules/roles/rolesApi';
import { useMyMembershipId } from '@/modules/roles/rolesUi';
import { myGrantsOf } from '@/modules/roles/users/usersModel';

const nobody = (): Promise<ClientResult<null>> => Promise.resolve({ data: null, response: new Response() });

/** The company's roles and what the caller holds: who invites may hand out only what he holds himself. */
export function useInviteRoles() {
  const client = useApiClient();
  const me = useMyMembershipId();
  const { state: roles } = useApiLoad(() => rolesApi.roles(client), [client]);
  const { state: own } = useApiLoad<{ items: Parameters<typeof myGrantsOf>[0] } | null>(
    () => (me ? rolesApi.effective(client, me) : nobody()),
    [client, me],
  );
  return useMemo(
    () => ({
      // Known only when both are: else a role he may not hand out would be offered for a moment.
      roles: roles.status === 'loading' || own.status === 'loading' ? undefined : roles.status === 'ready' ? roles.data.roles : null,
      mine: own.status === 'ready' ? myGrantsOf(own.data?.items) : null,
    }),
    [roles, own],
  );
}
