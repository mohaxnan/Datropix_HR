import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { rolesResources } from '@datropix/i18n/roles';
import { describe, expect, it } from 'vitest';
import type { ApiFailure } from '@/lib/apiResult';
import {
  REACH_NOT_YET_CODES,
  SELF_ONLY_CODES,
  compareRoles,
  coverage,
  defaultScopeFor,
  diffGrants,
  draftOf,
  eventChanges,
  filledBlocks,
  grantAll,
  groupPermissions,
  keyOf,
  reachMode,
  refusalOf,
  scopeBody,
  searchRoles,
  sortRoles,
  validateScope,
} from './rolesModel';
import { perm, roleView } from './rolesFixtures';

function failure(details: Array<{ field: string; code: string }>, kind: ApiFailure['kind'] = 'error', code = 'VALIDATION_FAILED'): ApiFailure {
  return { kind, code, requestId: null, details };
}

describe('every permission code has an Arabic and English label (spec 06 §8.3, acceptance 11)', () => {
  // The server's catalog is the list of codes the API serves (`GET /v1/access/permissions`).
  const catalog = readFileSync(resolve(__dirname, '../../../../backend/crates/access/src/catalog.rs'), 'utf8');
  const metadata = catalog.slice(catalog.indexOf('pub const METADATA'), catalog.indexOf('];', catalog.indexOf('pub const METADATA')));
  const codes = [...metadata.matchAll(/"([a-z_]+\.[a-z_]+\.[a-z_]+)"/g)].map((match) => match[1]!);
  const unique = [...new Set(codes)];

  it('reads the server catalog', () => {
    expect(unique.length).toBeGreaterThan(60);
    expect(unique).toContain('platform.role.manage');
  });

  it.each(unique)('%s', (code) => {
    const ar = (rolesResources.ar.perm as Record<string, string>)[keyOf(code)];
    const en = (rolesResources.en.perm as Record<string, string>)[keyOf(code)];
    expect(ar, `ar label of ${code}`).toMatch(/[؀-ۿ]/);
    expect(en, `en label of ${code}`).toBeTruthy();
  });

  it('the UI-only reach lists name real codes', () => {
    for (const code of [...SELF_ONLY_CODES, ...REACH_NOT_YET_CODES]) expect(unique).toContain(code);
  });
});

describe('reach mode', () => {
  it('offers a select only for scoped codes; says plainly when a reach cannot be narrowed yet', () => {
    expect(reachMode(perm('time.attendance.read', { scoped: true }))).toBe('select');
    expect(reachMode(perm('people.employee.read'))).toBe('notYet');
    expect(reachMode(perm('leave.request.submit'))).toBe('self');
    expect(reachMode(perm('platform.settings.update'))).toBe('flat');
    // The contract wins: once the server marks a "not yet" code scoped, the select appears.
    expect(reachMode(perm('people.employee.read', { scoped: true }))).toBe('select');
  });
});

describe('grants draft', () => {
  const saved = [
    { code: 'leave.request.read', reach: 'ASSIGNED' as const },
    { code: 'time.attendance.read', reach: 'ASSIGNED' as const },
  ];

  it('diffs added, removed and reach changes', () => {
    const draft = draftOf(saved);
    draft.delete('leave.request.read');
    draft.set('time.attendance.read', 'TEAM');
    draft.set('payroll.run.lock', 'ASSIGNED');
    expect(diffGrants(saved, draft)).toEqual({
      added: [{ code: 'payroll.run.lock', reach: 'ASSIGNED' }],
      removed: ['leave.request.read'],
      reachChanged: [{ code: 'time.attendance.read', from: 'ASSIGNED', to: 'TEAM' }],
    });
  });

  it('"grant all" gives non-scoped codes ASSIGNED (the only reach the server accepts)', () => {
    const permissions = [perm('time.attendance.read', { scoped: true }), perm('time.shift.manage')];
    const next = grantAll(new Map(), permissions, 'TEAM');
    expect(next.get('time.attendance.read')).toBe('TEAM');
    expect(next.get('time.shift.manage')).toBe('ASSIGNED');
  });
});

describe('roles list', () => {
  it('sorts default roles in fixed order, then custom roles by name', () => {
    const roles = [
      roleView({ code: 'c_2', name_ar: 'ب', is_system: false }),
      roleView({ code: 'employee', name_ar: 'موظف', is_system: true }),
      roleView({ code: 'owner', name_ar: 'مالك', is_system: true }),
      roleView({ code: 'c_1', name_ar: 'أ', is_system: false }),
    ];
    expect(sortRoles(roles, (role) => role.name_ar).map((role) => role.code)).toEqual(['owner', 'employee', 'c_1', 'c_2']);
  });

  it('searches by role name and by permission label, returning the matched codes', () => {
    const role = roleView({ grants: [{ code: 'payroll.run.lock', reach: 'ASSIGNED' }] });
    const label = (code: string) => (code === 'payroll.run.lock' ? 'اعتماد مسير الرواتب' : code);
    expect(searchRoles([role], 'اعتماد', label)).toEqual([{ role, matched: ['payroll.run.lock'] }]);
    expect(searchRoles([role], 'مشرف', label)).toEqual([{ role, matched: [] }]);
    expect(searchRoles([role], 'لا شيء', label)).toEqual([]);
  });

  it('counts module coverage and turns it into 0–5 blocks', () => {
    const groups = groupPermissions([perm('time.attendance.read'), perm('time.punch.manage'), perm('leave.request.read')]);
    expect(groups.map((group) => group.group)).toEqual(['time', 'leave']);
    const role = roleView({ grants: [{ code: 'time.attendance.read', reach: 'ASSIGNED' }] });
    expect(coverage(role, groups)).toEqual([
      { group: 'time', total: 2, granted: 1 },
      { group: 'leave', total: 1, granted: 0 },
    ]);
    expect(filledBlocks(0, 5)).toBe(0);
    expect(filledBlocks(1, 9)).toBe(1);
    expect(filledBlocks(5, 5)).toBe(5);
  });

  it('compares two roles code by code', () => {
    const a = roleView({ grants: [{ code: 'leave.request.read', reach: 'ASSIGNED' }] });
    const b = roleView({ grants: [{ code: 'leave.request.read', reach: 'TEAM' }, { code: 'time.attendance.read', reach: 'SELF' }] });
    expect(compareRoles(a, b, [perm('time.attendance.read'), perm('leave.request.read')])).toEqual([
      { code: 'time.attendance.read', a: null, b: 'SELF', same: false },
      { code: 'leave.request.read', a: 'ASSIGNED', b: 'TEAM', same: false },
    ]);
  });
});

describe('assignment reach', () => {
  it('defaults per role and checks entity / unit / owner on the client', () => {
    expect(defaultScopeFor('owner')).toBe('ALL');
    expect(defaultScopeFor('manager')).toBe('TEAM');
    expect(defaultScopeFor('c_x')).toBe('SELF');
    expect(validateScope({ scope: 'TEAM', legalEntityId: '', orgUnitId: '' }, 'owner')).toEqual({ scope: 'OWNER_REQUIRES_ALL' });
    expect(validateScope({ scope: 'LEGAL_ENTITY', legalEntityId: '', orgUnitId: '' }, 'c_x')).toEqual({ legalEntityId: 'REQUIRED' });
    expect(scopeBody({ scope: 'ORG_UNIT', legalEntityId: 'x', orgUnitId: 'u' })).toEqual({ scope: 'ORG_UNIT', legal_entity_id: null, org_unit_id: 'u' });
  });
});

describe('every server refusal gets its own sentence', () => {
  it.each([
    [[{ field: 'grants', code: 'SELF_ESCALATION' }], 'SELF_ESCALATION'],
    [[{ field: 'expected_version', code: 'STALE_VERSION' }], 'STALE_VERSION'],
    [[{ field: 'role_code', code: 'READ_ONLY' }], 'READ_ONLY'],
    [[{ field: 'copy_from_role_code', code: 'READ_ONLY' }], 'COPY_OWNER'],
    [[{ field: 'role_code', code: 'NOT_SYSTEM_ROLE' }], 'NOT_SYSTEM_ROLE'],
    [[{ field: 'role_code', code: 'SYSTEM_ROLE' }], 'SYSTEM_ROLE_DELETE'],
    [[{ field: 'name_ar', code: 'SYSTEM_ROLE' }], 'SYSTEM_ROLE_RENAME'],
    [[{ field: 'role_code', code: 'ROLE_IN_USE' }], 'ROLE_IN_USE'],
    [[{ field: 'role_code', code: 'ROLE_ON_TASK' }], 'ROLE_ON_TASK'],
    [[{ field: 'role_code', code: 'ROLE_NAMED' }], 'ROLE_NAMED'],
    [[{ field: 'name_ar', code: 'TAKEN' }], 'TAKEN'],
    [[{ field: 'people.employee.read', code: 'NOT_SCOPED' }], 'NOT_SCOPED'],
    [[{ field: 'x.y.z', code: 'UNKNOWN_PERMISSION' }], 'UNKNOWN_PERMISSION'],
    [[{ field: 'x.y.z', code: 'DUPLICATE' }], 'DUPLICATE'],
    [[{ field: 'role_code', code: 'UNKNOWN_ROLE' }], 'UNKNOWN_ROLE'],
    [[{ field: 'copy_from_role_code', code: 'NOT_ALLOWED' }], 'COPY_AND_TEMPLATE'],
    [[{ field: 'role_code', code: 'ALREADY_ASSIGNED' }], 'ALREADY_ASSIGNED'],
    [[{ field: 'role_code', code: 'LAST_OWNER' }], 'LAST_OWNER'],
    [[{ field: 'scope', code: 'OWNER_REQUIRES_ALL' }], 'OWNER_REQUIRES_ALL'],
    [[{ field: 'reason', code: 'TOO_LONG' }], 'TOO_LONG'],
    [[{ field: 'legal_entity_id', code: 'UNKNOWN' }], 'UNKNOWN_ENTITY'],
    [[{ field: 'org_unit_id', code: 'UNKNOWN' }], 'UNKNOWN_UNIT'],
  ])('%j → %s', (details, key) => {
    const refusal = refusalOf(failure(details));
    expect(refusal?.key).toBe(key);
    expect((rolesResources.ar.refusal as Record<string, string>)[key]).toMatch(/[؀-ۿ]/);
    expect((rolesResources.en.refusal as Record<string, string>)[key]).toBeTruthy();
  });

  it('NOT_HELD lists every code the caller lacks', () => {
    const refusal = refusalOf(
      failure(
        [
          { field: 'payroll.run.lock', code: 'NOT_HELD' },
          { field: 'payroll.run.export', code: 'NOT_HELD' },
        ],
        'denied',
        'FORBIDDEN',
      ),
    );
    expect(refusal).toEqual({ key: 'NOT_HELD', codes: ['payroll.run.lock', 'payroll.run.export'] });
  });

  it('a bare 403 / 404 still gets a sentence', () => {
    expect(refusalOf(failure([], 'denied', 'FORBIDDEN'))?.key).toBe('FORBIDDEN');
    expect(refusalOf(failure([], 'error', 'NOT_FOUND'))?.key).toBe('NOT_FOUND');
    expect(refusalOf(failure([], 'error', 'INTERNAL'))).toBeNull();
  });
});

describe('history details', () => {
  it('turns before/after grant lists into the review lists', () => {
    expect(
      eventChanges(
        { grants: [{ code: 'a.b.c', reach: 'ASSIGNED' }] },
        { grants: [{ code: 'a.b.c', reach: 'TEAM' }, { code: 'd.e.f', reach: 'ASSIGNED' }], reason: 'x' },
      ),
    ).toEqual({
      added: [{ code: 'd.e.f', reach: 'ASSIGNED' }],
      removed: [],
      reachChanged: [{ code: 'a.b.c', from: 'ASSIGNED', to: 'TEAM' }],
    });
    expect(eventChanges({ name_ar: 'x' }, { name_ar: 'y' })).toBeNull();
  });
});
