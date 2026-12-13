import { useMemo } from 'react';
import { useApiClient } from '@/lib/api';
import { useApiLoad } from '@/lib/apiResult';
import type { Member, RoleView } from '@/modules/approvals/approvalsTypes';
import { usePersonLabel, usePick } from '@/modules/approvals/approvalsUi';
import type { MentionCandidate } from './tasksModel';
import { tasksApi } from './tasksApi';

/**
 * People and roles for the task pickers (access module: `GET /v1/access/users`, `GET /v1/access/roles`).
 * Either may be refused (reading users needs `platform.user.read`): `null` then, and the person picker
 * becomes a reference box (the server still checks reach, D6). `undefined` = still loading.
 * Contract gap (card W1): no "people I may assign to" list for managers and employees.
 */
export function useTaskDirectory() {
  const client = useApiClient();
  const users = useApiLoad(() => tasksApi.users(client), [client]);
  const roles = useApiLoad(() => tasksApi.roles(client), [client]);
  const pick = usePick();
  const person = usePersonLabel();
  const members: readonly Member[] | null | undefined =
    users.state.status === 'ready' && Array.isArray(users.state.data.items)
      ? users.state.data.items
      : users.state.status === 'loading'
        ? undefined
        : null;
  const roleList: readonly RoleView[] | null | undefined =
    roles.state.status === 'ready' && Array.isArray(roles.state.data.roles)
      ? roles.state.data.roles
      : roles.state.status === 'loading'
        ? undefined
        : null;
  const mentionCandidates = useMemo<MentionCandidate[]>(
    () =>
      (members ?? [])
        .filter((m) => m.status === 'ACTIVE' && m.employee)
        .map((m) => ({ membershipId: m.membership_id, label: person(m.employee!) })),
    // eslint-disable-next-line react-hooks/exhaustive-deps -- `person` follows the language only
    [members],
  );
  return {
    members,
    roles: roleList,
    roleName: (role: Pick<RoleView, 'name_ar' | 'name_en'>) => pick(role.name_ar, role.name_en),
    mentionCandidates,
  };
}
