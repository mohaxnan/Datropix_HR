import type { ApiClient, Schemas } from '@datropix/api-client';
import { type CallOutcome, callApi } from '@/lib/apiResult';
import type { Member } from './rolesModel';

const role = (code: string) => ({ params: { path: { role_code: code } } });
const member = (id: string) => ({ params: { path: { membership_id: id } } });

/** Every call of the roles screens: the generated client only (contract T-0145, `/v1/access/*`). */
export const rolesApi = {
  permissions: (client: ApiClient) => client.GET('/v1/access/permissions'),
  roles: (client: ApiClient) => client.GET('/v1/access/roles'),
  role: (client: ApiClient, code: string) => client.GET('/v1/access/roles/{role_code}', role(code)),
  createRole: (client: ApiClient, body: Schemas['RoleCreateInput']) => client.POST('/v1/access/roles', { body }),
  updateRole: (client: ApiClient, code: string, body: Schemas['RoleUpdateInput']) =>
    client.PATCH('/v1/access/roles/{role_code}', { ...role(code), body }),
  deleteRole: async (client: ApiClient, code: string) => {
    const result = await client.DELETE('/v1/access/roles/{role_code}', role(code));
    // 204 has no body: callApi needs `data` to count it a success.
    return { ...result, data: result.response.ok ? true : undefined };
  },
  replaceGrants: (client: ApiClient, code: string, body: Schemas['RoleGrantsInput']) =>
    client.PUT('/v1/access/roles/{role_code}/grants', { ...role(code), body }),
  restoreDefaults: (client: ApiClient, code: string, body: Schemas['RestoreDefaultsInput']) =>
    client.POST('/v1/access/roles/{role_code}/restore-defaults', { ...role(code), body }),
  usersPage: (client: ApiClient, cursor?: string) =>
    client.GET('/v1/access/users', { params: { query: { limit: 200, ...(cursor ? { cursor } : {}) } } }),
  assign: (client: ApiClient, membershipId: string, body: Schemas['RoleAssignmentInput']) =>
    client.POST('/v1/access/users/{membership_id}/roles', { ...member(membershipId), body }),
  changeScope: (client: ApiClient, membershipId: string, roleCode: string, body: Schemas['AssignmentScopeInput']) =>
    client.PUT('/v1/access/users/{membership_id}/roles/{role_code}', {
      params: { path: { membership_id: membershipId, role_code: roleCode } },
      body,
    }),
  unassign: async (client: ApiClient, membershipId: string, roleCode: string) => {
    const result = await client.DELETE('/v1/access/users/{membership_id}/roles/{role_code}', {
      params: { path: { membership_id: membershipId, role_code: roleCode } },
    });
    return { ...result, data: result.response.ok ? true : undefined };
  },
  preview: (client: ApiClient, membershipId: string, body: Schemas['RoleAssignmentInput']) =>
    client.POST('/v1/access/users/{membership_id}/roles/preview', { ...member(membershipId), body }),
  effective: (client: ApiClient, membershipId: string) =>
    client.GET('/v1/access/users/{membership_id}/effective-permissions', member(membershipId)),
  holders: (client: ApiClient, code: string, employeeId?: string) =>
    client.GET('/v1/access/permissions/{code}/holders', {
      params: { path: { code }, query: employeeId ? { employee_id: employeeId } : {} },
    }),
  exportHolders: (client: ApiClient, code: string, employeeId?: string) =>
    client.GET('/v1/access/permissions/{code}/holders/export', {
      params: { path: { code }, query: employeeId ? { employee_id: employeeId } : {} },
    }),
  roleLog: (client: ApiClient, roleId: string, query: { from?: string; to?: string; action?: string; cursor?: string }) =>
    client.GET('/v1/audit/events', {
      params: { query: { entity_type: 'role', entity_id: roleId, limit: 50, ...query } },
    }),
  assignmentLog: (client: ApiClient, assignmentId: string) =>
    client.GET('/v1/audit/events', {
      params: { query: { entity_type: 'membership_role', entity_id: assignmentId, limit: 50 } },
    }),
  legalEntities: (client: ApiClient) => client.GET('/v1/tenancy/legal-entities', { params: { query: { limit: 100 } } }),
  orgUnits: (client: ApiClient) => client.GET('/v1/people/org-units'),
  employees: (client: ApiClient) => client.GET('/v1/people/employees', { params: { query: { limit: 200 } } }),
};

/** Most pages a users list follows before giving up (200 per page → 4 000 users). */
const MAX_USER_PAGES = 20;

/** Every user of the company (the access users list is cursor-paged; a role's holders can be on any page). */
export async function loadAllMembers(client: ApiClient): Promise<CallOutcome<Member[]>> {
  const items: Member[] = [];
  let cursor: string | undefined;
  for (let page = 0; page < MAX_USER_PAGES; page += 1) {
    const outcome = await callApi(() => rolesApi.usersPage(client, cursor));
    if (!outcome.ok) return outcome;
    items.push(...outcome.data.items);
    if (!outcome.data.page.next_cursor) break;
    cursor = outcome.data.page.next_cursor;
  }
  return { ok: true, data: items };
}
