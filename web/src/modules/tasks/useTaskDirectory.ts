import { useMemo } from 'react';
import { useApiClient } from '@/lib/api';
import { useApiLoad } from '@/lib/apiResult';
import type { Member } from '@/modules/approvals/approvalsTypes';
import { usePersonLabel, usePick } from '@/modules/approvals/approvalsUi';
import type { MentionCandidate } from './tasksModel';
import { tasksApi } from './tasksApi';
import type { TaskRoleRef } from './tasksTypes';

/**
 * People and role pools for the task pickers: `GET /v1/tasks/assignees` (T-0148, G1) — exactly whom the
 * caller may give a task to under D6 (himself, his direct manager, his team; with `tasks.task.create_any`
 * everyone it covers), by name; roles only when he may use pools. Shaped as access `Member`s so the shared
 * `MemberField` picker works unchanged. `undefined` = still loading, `null` = refused (the picker then
 * falls back to a reference box; the server still checks reach).
 */
export function useTaskDirectory() {
  const client = useApiClient();
  const options = useApiLoad(() => tasksApi.assignees(client), [client]);
  const pick = usePick();
  const person = usePersonLabel();
  const ready = options.state.status === 'ready' ? options.state.data : null;
  const loading = options.state.status === 'loading';
  const members = useMemo<readonly Member[] | null | undefined>(() => {
    if (loading) return undefined;
    if (!ready || !Array.isArray(ready.people)) return null;
    return ready.people.map((m) => ({
      membership_id: m.membership_id,
      user_id: m.membership_id,
      employee: m.employee,
      roles: [],
      status: 'ACTIVE' as const,
      created_at: '',
    }));
  }, [ready, loading]);
  const roleList: readonly TaskRoleRef[] | null | undefined = loading
    ? undefined
    : ready && Array.isArray(ready.roles)
      ? ready.roles
      : null;
  const mentionCandidates = useMemo<MentionCandidate[]>(
    () =>
      (members ?? [])
        .filter((m) => m.employee)
        .map((m) => ({ membershipId: m.membership_id, label: person(m.employee!) })),
    // eslint-disable-next-line react-hooks/exhaustive-deps -- `person` follows the language only
    [members],
  );
  return {
    members,
    roles: roleList,
    roleName: (role: Pick<TaskRoleRef, 'name_ar' | 'name_en'>) => pick(role.name_ar, role.name_en),
    mentionCandidates,
  };
}
