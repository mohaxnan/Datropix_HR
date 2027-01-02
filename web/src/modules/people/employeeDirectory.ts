import type { ApiClient } from '@datropix/api-client';
import { useApiClient } from '@/lib/api';
import { type ClientResult, useApiLoad } from '@/lib/apiResult';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { peopleApi } from './peopleApi';
import type { EmployeeSummary } from './peopleTypes';

/**
 * An employee as pickers, name lookups and team lists need him. The company list gives the full summary;
 * the caller's team (`GET /v1/people/team`) gives names and code only, so the rest is optional.
 */
export type DirectoryEmployee = Pick<EmployeeSummary, 'id' | 'employee_code' | 'full_name_ar' | 'full_name_en'> &
  Partial<EmployeeSummary>;

export interface EmployeeDirectory {
  items: DirectoryEmployee[];
  /** More employees exist than the one page loaded (company list only). */
  truncated: boolean;
  /** `company`: everyone the caller may read; `team`: his own reporting line only. */
  scope: 'company' | 'team';
  /** The company list has only the employees the caller may read, not everybody. */
  limited?: boolean;
}

/** Up to this many employees for pickers and name lookups (a lookup-by-ids endpoint is backlog w118-2). */
export const DIRECTORY_LIMIT = 200;

/**
 * The employees the caller may see (T-0141, UAT L7 + L16). With `people.employee.read` (or while his
 * permissions are unknown) the company list; when the permission is KNOWN to be missing — or the server
 * answers 403 — his own team instead. So a manager sees his team by name, and an employee's page never
 * calls `/v1/people/employees` only to be refused. The server still scopes both calls.
 */
export async function loadEmployeeDirectory(
  client: ApiClient,
  { mayReadCompany, activeOnly }: { mayReadCompany: boolean; activeOnly: boolean },
): Promise<ClientResult<EmployeeDirectory>> {
  if (mayReadCompany) {
    const all = await peopleApi.listEmployees(client, { limit: DIRECTORY_LIMIT, status: activeOnly ? 'ACTIVE' : undefined });
    if (all.response.status !== 403) {
      return {
        response: all.response,
        error: all.error,
        data: all.data && { items: all.data.items, truncated: all.data.page.has_more, scope: 'company', limited: all.data.limited },
      };
    }
  }
  const team = await peopleApi.listMyTeam(client);
  return {
    response: team.response,
    error: team.error,
    data: team.data && { items: team.data.items, truncated: false, scope: 'team' },
  };
}

/** `loadEmployeeDirectory` for a screen (loading / ready / failed + reload). */
export function useVisibleEmployees({ activeOnly = false }: { activeOnly?: boolean } = {}) {
  const client = useApiClient();
  const mayReadCompany = usePermissions().can(PERMISSION.employeeRead);
  return useApiLoad(() => loadEmployeeDirectory(client, { mayReadCompany, activeOnly }), [client, mayReadCompany, activeOnly]);
}
