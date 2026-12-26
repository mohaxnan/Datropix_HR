import { describe, expect, it } from 'vitest';
import type { ApiFailure } from '@/lib/apiResult';
import { roleView } from '../rolesFixtures';
import type { EffectivePermission } from '../rolesModel';
import {
  type InviteView,
  afterCreate,
  canResend,
  canRevoke,
  hiddenRoleCount,
  inviteBody,
  invitableRoles,
  myGrantsOf,
  normalizedEmail,
  sortInvites,
  usersRefusal,
  validateInvite,
  withInvite,
} from './usersModel';

function failure(details: Array<{ field: string; code: string }>, kind: ApiFailure['kind'] = 'error', code = 'CONFLICT'): ApiFailure {
  return { kind, code, requestId: null, details };
}

function held(code: string, kind: EffectivePermission['scopes'][number]['kind'] = 'ALL'): EffectivePermission {
  return { code, scoped: true, scopes: [{ kind, legal_entity_id: null, org_unit_id: null }], via: [] };
}

function invite(id: string, state: InviteView['state'], email = `${id}@example.test`): InviteView {
  return {
    id,
    email,
    state,
    role_codes: ['employee'],
    kind: 'MEMBER',
    created_at: '2026-12-26T08:00:00Z',
    expires_at: '2026-12-28T08:00:00Z',
    accepted_at: null,
    revoked_at: null,
    invited_by_membership_id: null,
  };
}

describe('e-mail rule = the server\'s normalized_email', () => {
  it.each([
    ['  Name.Last@Example.COM ', 'name.last@example.com'],
    ['a@b.co', 'a@b.co'],
  ])('%s → %s', (raw, expected) => expect(normalizedEmail(raw)).toBe(expected));

  it.each(['', 'no-at.example.com', '@example.com', 'a@@example.com', 'a@b@example.com', 'a@example', 'a@.example.com', 'a@example.com.', 'a b@example.com', 'سارة@example.com', `${'a'.repeat(250)}@b.co`])(
    'refuses %j',
    (raw) => expect(normalizedEmail(raw)).toBeNull(),
  );
});

describe('invite form checks', () => {
  it('needs an address and 1–20 roles; the body carries the stored address and sorted codes', () => {
    expect(validateInvite({ email: '', roleCodes: [] })).toEqual({ email: 'emailRequired', roles: 'rolesRequired' });
    expect(validateInvite({ email: 'x', roleCodes: ['a'] })).toEqual({ email: 'emailInvalid' });
    expect(validateInvite({ email: 'x@y.co', roleCodes: Array.from({ length: 21 }, (_, i) => `r${i}`) })).toEqual({ roles: 'rolesTooMany' });
    expect(validateInvite({ email: 'x@y.co', roleCodes: ['a'] })).toEqual({});
    expect(inviteBody({ email: ' X@Y.co ', roleCodes: ['manager', 'employee'] })).toEqual({ email: 'x@y.co', role_codes: ['employee', 'manager'] });
  });
});

describe('roles offered in an invitation (grant ≤ own at scope ALL, never owner)', () => {
  const owner = roleView({ code: 'owner', permissions: ['platform.role.manage'] });
  const officer = roleView({ code: 'hr_officer', permissions: ['people.employee.read'] });
  const payroll = roleView({ code: 'payroll_maker', permissions: ['payroll.run.manage'] });
  const empty = roleView({ code: 'c_empty', permissions: [] });

  it('offers a role only when every permission is held over the whole company', () => {
    const mine = myGrantsOf([held('people.employee.read'), held('payroll.run.manage', 'LEGAL_ENTITY')]);
    expect(invitableRoles([owner, officer, payroll, empty], mine).map((role) => role.code)).toEqual(['hr_officer', 'c_empty']);
    expect(hiddenRoleCount([owner, officer, payroll, empty], mine)).toBe(1);
  });

  it('unknown own permissions → every role but owner (the server decides)', () => {
    expect(invitableRoles([owner, officer, payroll], null).map((role) => role.code)).toEqual(['hr_officer', 'payroll_maker']);
    expect(hiddenRoleCount([owner, officer, payroll], null)).toBe(0);
    expect(myGrantsOf(undefined)).toBeNull();
  });
});

describe('invitation actions and list', () => {
  it('resend / revoke only while open or expired', () => {
    expect([canResend(invite('a', 'PENDING')), canResend(invite('a', 'EXPIRED')), canResend(invite('a', 'ACCEPTED')), canResend(invite('a', 'REVOKED'))]).toEqual([
      true,
      true,
      false,
      false,
    ]);
    expect(canRevoke(invite('a', 'ACCEPTED'))).toBe(false);
    expect(canRevoke(invite('a', 'PENDING'))).toBe(true);
  });

  it('open invitations first, the server order kept inside each group', () => {
    const list = [invite('1', 'ACCEPTED'), invite('2', 'PENDING'), invite('3', 'EXPIRED'), invite('4', 'PENDING'), invite('5', 'REVOKED')];
    expect(sortInvites(list).map((one) => one.id)).toEqual(['2', '4', '3', '1', '5']);
  });

  it('a new invitation revokes the open one to the same address; a resend revokes the one it replaces', () => {
    const list = [invite('1', 'PENDING', 'p@example.test'), invite('2', 'ACCEPTED', 'p@example.test'), invite('3', 'PENDING')];
    const created = afterCreate(list, invite('9', 'PENDING', 'p@example.test'));
    expect(created.map((one) => [one.id, one.state])).toEqual([
      ['9', 'PENDING'],
      ['1', 'REVOKED'],
      ['2', 'ACCEPTED'],
      ['3', 'PENDING'],
    ]);
    const resent = withInvite(list, invite('8', 'PENDING', 'p@example.test'), '1');
    expect(resent.map((one) => [one.id, one.state])).toEqual([
      ['8', 'PENDING'],
      ['1', 'REVOKED'],
      ['2', 'ACCEPTED'],
      ['3', 'PENDING'],
    ]);
    expect(withInvite(list, { ...list[2]!, state: 'REVOKED' }).map((one) => [one.id, one.state])[0]).toEqual(['3', 'REVOKED']);
  });
});

describe('server refusals → one sentence each', () => {
  it.each([
    [failure([{ field: 'membership_id', code: 'OWN_MEMBERSHIP' }]), 'OWN_MEMBERSHIP'],
    [failure([{ field: 'membership_id', code: 'LAST_OWNER' }]), 'LAST_OWNER'],
    [failure([{ field: 'state', code: 'INVITE_ACCEPTED' }]), 'INVITE_ACCEPTED'],
    [failure([{ field: 'state', code: 'INVITE_REVOKED' }]), 'INVITE_REVOKED'],
    [failure([{ field: 'role_codes', code: 'OWNER_NOT_INVITABLE' }], 'error', 'VALIDATION_FAILED'), 'OWNER_NOT_INVITABLE'],
    [failure([{ field: 'role_codes', code: 'UNKNOWN_ROLE' }], 'error', 'VALIDATION_FAILED'), 'UNKNOWN_ROLE'],
    [failure([{ field: 'role_codes', code: 'INVALID_VALUE' }], 'error', 'VALIDATION_FAILED'), 'UNKNOWN_ROLE'],
    [failure([{ field: 'role_codes', code: 'COUNT_OUT_OF_RANGE' }], 'error', 'VALIDATION_FAILED'), 'ROLE_COUNT'],
    [failure([{ field: 'email', code: 'INVALID_EMAIL' }], 'error', 'VALIDATION_FAILED'), 'INVALID_EMAIL'],
    [failure([], 'error', 'SERVICE_UNAVAILABLE'), 'IDENTITY_UNAVAILABLE'],
    [failure([], 'denied', 'FORBIDDEN'), 'FORBIDDEN'],
    [failure([], 'error', 'NOT_FOUND'), 'NOT_FOUND'],
    [failure([], 'error', 'INTERNAL'), null],
  ])('%#', (input, key) => expect(usersRefusal(input)).toBe(key));
});
