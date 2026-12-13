import type { PermissionView, RoleView } from './rolesModel';

/** Test data for the roles screens (synthetic, no real people). */
export function perm(code: string, overrides: Partial<PermissionView> = {}): PermissionView {
  const module = code.split('.')[0]!;
  return {
    code,
    module,
    description: code,
    group: module === 'alerts' ? 'today' : module,
    scoped: false,
    sensitive: false,
    requires: [],
    ...overrides,
  };
}

export function roleView(overrides: Partial<RoleView> = {}): RoleView {
  const grants = overrides.grants ?? [];
  return {
    id: '0193a000-0000-7000-8000-000000000001',
    code: 'c_ab12cd34',
    name_ar: 'مشرف الفرع',
    name_en: 'Branch supervisor',
    description_ar: null,
    description_en: null,
    is_system: false,
    customized: false,
    version: 3,
    user_count: 0,
    permissions: grants.map((grant) => grant.code),
    grants,
    new_codes: [],
    created_at: '2026-11-01T08:00:00Z',
    created_by_membership_id: null,
    created_by: null,
    ...overrides,
  };
}

