import type { Schemas } from '@datropix/api-client';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { type InviteState, type InviteView, normalizedEmail } from '@/modules/roles/users/usersModel';
import { errorBody } from './employeeFileHandlers';

type Member = Schemas['Member'];
type RoleView = Schemas['RoleView'];

/** An invitation as the server keeps it (the state is computed from the dates on every read). */
export type StoredInvite = Omit<InviteView, 'state'>;

/**
 * Users, invitations and deactivate / reactivate (T-0093 part 3) for the MSW mock: SYNTHETIC values, the server's
 * rules (`identity::service::invites`, `access::users::set_member_status`):
 * - list invitations: `platform.user.read`; every change: `platform.role.assign` (403 otherwise);
 * - grant ≤ own: every permission of an invited role (or of a role the member holds) must be one the caller
 *   holds over the whole company (`myCodes`); only an owner touches an owner (403);
 * - `owner` is never invited (400 OWNER_NOT_INVITABLE); 1–20 roles; the e-mail rule of `normalized_email`;
 * - one open invitation per address: a new one revokes it; resend = a new invitation, the old one revoked;
 *   resend / revoke of an accepted one → 409 INVITE_ACCEPTED, resend of a revoked one → 409 INVITE_REVOKED;
 * - `identityDown` = Keycloak unreachable → 503 on create / resend and nothing is written;
 * - deactivate: not one's own (409 OWN_MEMBERSHIP), never the last active owner (409 LAST_OWNER); the same
 *   status again is answered as is.
 */
export interface UsersDb {
  members: Member[];
  roles: RoleView[];
  invites: StoredInvite[];
  /** The caller's membership. */
  me: string;
  /** The caller holds the owner role over the whole company. */
  meIsOwner: boolean;
  /** The caller's codes held over the whole company; null = no effective-permissions answer (the demo). */
  myCodes: Set<string> | null;
  reader: { userRead: boolean; assign: boolean };
  identityDown: boolean;
  /** `POST /v1/auth/invite`: token → the invitation it opens (anything else: 404). */
  tokens: Map<string, string>;
  now: () => Date;
  seq: number;
}

const OWNER = 'owner';
const HOURS_48 = 48 * 60 * 60 * 1000;

export function inviteState(invite: StoredInvite, now: Date): InviteState {
  if (invite.accepted_at) return 'ACCEPTED';
  if (invite.revoked_at) return 'REVOKED';
  return new Date(invite.expires_at).getTime() <= now.getTime() ? 'EXPIRED' : 'PENDING';
}

function view(db: UsersDb, invite: StoredInvite): InviteView {
  return { ...invite, state: inviteState(invite, db.now()) };
}

function nextId(db: UsersDb): string {
  db.seq += 1;
  return `0e900000-0000-4000-8000-${String(db.seq).padStart(12, '0')}`;
}

function page<T>(items: T[], url: URL) {
  const limit = Math.min(Number(url.searchParams.get('limit') ?? 50) || 50, 200);
  const offset = Number(url.searchParams.get('cursor') ?? 0) || 0;
  const hasMore = offset + limit < items.length;
  return { items: items.slice(offset, offset + limit), page: { has_more: hasMore, next_cursor: hasMore ? String(offset + limit) : null } };
}

/** May the caller hand out this role over the whole company? */
function mayGrant(db: UsersDb, code: string): boolean {
  if (code === OWNER) return db.meIsOwner;
  if (db.meIsOwner || db.myCodes === null) return true;
  const role = db.roles.find((candidate) => candidate.code === code);
  return !!role && role.permissions.every((permission) => db.myCodes!.has(permission));
}

function newInvite(db: UsersDb, email: string, roleCodes: string[]): StoredInvite {
  const now = db.now();
  // One open invitation per address: the older one is revoked.
  for (const open of db.invites) {
    if (open.email === email && !open.accepted_at && !open.revoked_at) open.revoked_at = now.toISOString();
  }
  const invite: StoredInvite = {
    id: nextId(db),
    email,
    role_codes: [...roleCodes].sort(),
    kind: 'MEMBER',
    created_at: now.toISOString(),
    expires_at: new Date(now.getTime() + HOURS_48).toISOString(),
    accepted_at: null,
    revoked_at: null,
    invited_by_membership_id: db.me,
  };
  db.invites.unshift(invite);
  return invite;
}

const forbidden = () => errorBody(403, 'FORBIDDEN');
const unavailable = () => errorBody(503, 'SERVICE_UNAVAILABLE');
const closed = (code: string) => errorBody(409, 'CONFLICT', [{ field: 'state', code }]);

export function createUsersHandlers(db: UsersDb): RequestHandler[] {
  const findInvite = (id: unknown) => db.invites.find((invite) => invite.id === id);

  const setStatus = (membershipId: unknown, active: boolean) => {
    if (!db.reader.assign) return forbidden();
    if (membershipId === db.me) return errorBody(409, 'CONFLICT', [{ field: 'membership_id', code: 'OWN_MEMBERSHIP' }]);
    const member = db.members.find((candidate) => candidate.membership_id === membershipId);
    if (!member) return errorBody(404, 'NOT_FOUND');
    const status = active ? 'ACTIVE' : 'SUSPENDED';
    if (member.status === status) return HttpResponse.json({ membership_id: member.membership_id, status });
    if (!member.roles.every((role) => mayGrant(db, role.role_code))) return forbidden();
    const owners = db.members.filter((candidate) => candidate.status === 'ACTIVE' && candidate.roles.some((role) => role.role_code === OWNER));
    if (!active && owners.length === 1 && owners[0]!.membership_id === member.membership_id) {
      return errorBody(409, 'CONFLICT', [{ field: 'membership_id', code: 'LAST_OWNER' }]);
    }
    member.status = status;
    return HttpResponse.json({ membership_id: member.membership_id, status });
  };

  const handlers: RequestHandler[] = [
    http.get('*/v1/access/invites', ({ request }) => {
      if (!db.reader.userRead) return forbidden();
      return HttpResponse.json(page(db.invites.map((invite) => view(db, invite)), new URL(request.url)));
    }),
    http.post('*/v1/access/invites', async ({ request }) => {
      if (!db.reader.assign) return forbidden();
      const body = (await request.json()) as Partial<Schemas['InviteCreateInput']>;
      const problems: Array<{ field: string; code: string }> = [];
      const email = normalizedEmail(typeof body.email === 'string' ? body.email : '');
      if (!email) problems.push({ field: 'email', code: 'INVALID_EMAIL' });
      const codes = [...new Set(Array.isArray(body.role_codes) ? body.role_codes : [])];
      if (codes.length === 0 || codes.length > 20) problems.push({ field: 'role_codes', code: 'COUNT_OUT_OF_RANGE' });
      else if (codes.includes(OWNER)) problems.push({ field: 'role_codes', code: 'OWNER_NOT_INVITABLE' });
      if (problems.length > 0) return errorBody(400, 'VALIDATION_FAILED', problems);
      if (codes.some((code) => !db.roles.some((role) => role.code === code))) {
        return errorBody(400, 'VALIDATION_FAILED', [{ field: 'role_codes', code: 'UNKNOWN_ROLE' }]);
      }
      if (!codes.every((code) => mayGrant(db, code))) return forbidden();
      if (db.identityDown) return unavailable();
      return HttpResponse.json(view(db, newInvite(db, email!, codes)), { status: 201 });
    }),
    http.post('*/v1/access/invites/:id/resend', ({ params }) => {
      if (!db.reader.assign) return forbidden();
      const invite = findInvite(params.id);
      if (!invite) return errorBody(404, 'NOT_FOUND');
      const state = inviteState(invite, db.now());
      if (state === 'ACCEPTED') return closed('INVITE_ACCEPTED');
      if (state === 'REVOKED') return closed('INVITE_REVOKED');
      if (!invite.role_codes.every((code) => mayGrant(db, code))) return forbidden();
      if (db.identityDown) return unavailable();
      return HttpResponse.json(view(db, newInvite(db, invite.email, invite.role_codes)), { status: 201 });
    }),
    http.post('*/v1/access/invites/:id/revoke', ({ params }) => {
      if (!db.reader.assign) return forbidden();
      const invite = findInvite(params.id);
      if (!invite) return errorBody(404, 'NOT_FOUND');
      if (invite.accepted_at) return closed('INVITE_ACCEPTED');
      invite.revoked_at ??= db.now().toISOString();
      return HttpResponse.json(view(db, invite));
    }),
    http.post('*/v1/access/users/:id/deactivate', ({ params }) => setStatus(params.id, false)),
    http.post('*/v1/access/users/:id/reactivate', ({ params }) => setStatus(params.id, true)),
    http.get('*/v1/access/users', ({ request }) => {
      if (!db.reader.userRead) return forbidden();
      return HttpResponse.json(page(db.members, new URL(request.url)));
    }),
    http.get('*/v1/access/roles', () => HttpResponse.json({ roles: db.roles })),
    // The invite link (pre-session): one generic 404 for every link that is not an open invitation.
    http.post('*/v1/auth/invite', async ({ request }) => {
      const body = (await request.json()) as Partial<Schemas['InviteAcceptRequest']>;
      const invite = findInvite(db.tokens.get(typeof body.token === 'string' ? body.token : ''));
      if (!invite || inviteState(invite, db.now()) !== 'PENDING') return errorBody(404, 'NOT_FOUND');
      return HttpResponse.json({
        authorize_url: 'https://id.example.test/realms/datropix/protocol/openid-connect/auth?prompt=login',
        csrf_token: 'mock-invite-csrf',
        email: invite.email,
        expires_at: invite.expires_at,
        tenant_name_ar: 'شركة تجريبية',
        tenant_name_en: 'Demo Co.',
      } satisfies Schemas['InviteAcceptStart']);
    }),
  ];
  if (db.myCodes !== null) {
    const codes = db.myCodes;
    handlers.push(
      http.get(`*/v1/access/users/${db.me}/effective-permissions`, () =>
        HttpResponse.json({
          membership_id: db.me,
          items: [...codes].sort().map((code) => ({
            code,
            scoped: false,
            scopes: [{ kind: 'ALL', legal_entity_id: null, org_unit_id: null }],
            via: [],
          })),
        }),
      ),
    );
  }
  return handlers;
}

/** A small synthetic company: the caller (HR admin), an owner, an officer, a deactivated member; three invitations. */
export function createUsersDb(overrides: Partial<UsersDb> = {}): UsersDb {
  const now = overrides.now ?? (() => new Date('2026-12-26T09:00:00Z'));
  const assignment = (membershipId: string, roleCode: string, n: number): Schemas['RoleAssignment'] => ({
    id: `0e910000-0000-4000-8000-${String(n).padStart(12, '0')}`,
    membership_id: membershipId,
    role_code: roleCode,
    scope: 'ALL',
    legal_entity_id: null,
    org_unit_id: null,
    created_at: '2026-11-01T08:00:00Z',
  });
  const person = (n: number, ar: string, en: string): Schemas['EmployeeRef'] => ({
    id: `0e920000-0000-4000-8000-${String(n).padStart(12, '0')}`,
    employee_code: `EMP-${String(n).padStart(4, '0')}`,
    full_name_ar: ar,
    full_name_en: en,
  });
  const member = (id: string, roles: string[], employee: Schemas['EmployeeRef'] | null, status: Member['status'] = 'ACTIVE'): Member => ({
    membership_id: id,
    user_id: id.replace(/^0e93/, '0e94'),
    status,
    created_at: '2026-11-01T08:00:00Z',
    employee,
    roles: roles.map((code, i) => assignment(id, code, Number.parseInt(id.slice(-2), 10) * 10 + i)),
  });
  let roleNo = 0;
  const role = (code: string, nameAr: string, nameEn: string, permissions: string[]): RoleView => ({
    id: `0e950000-0000-4000-8000-${String((roleNo += 1)).padStart(12, '0')}`,
    code,
    name_ar: nameAr,
    name_en: nameEn,
    description_ar: null,
    description_en: null,
    is_system: true,
    customized: false,
    version: 1,
    user_count: 0,
    permissions,
    grants: permissions.map((permission) => ({ code: permission, reach: 'ASSIGNED' as const })),
    new_codes: [],
    created_at: '2026-11-01T08:00:00Z',
    created_by_membership_id: null,
    created_by: null,
  });
  const me = '0e930000-0000-4000-8000-000000000001';
  const at = (hours: number) => new Date(now().getTime() + hours * 3600_000).toISOString();
  return {
    members: [
      member(me, ['hr_admin'], person(1, 'سارة خالد', 'Sara Khalid')),
      member('0e930000-0000-4000-8000-000000000002', ['owner'], person(2, 'عبدالله سالم', 'Abdullah Salem')),
      member('0e930000-0000-4000-8000-000000000003', ['hr_officer'], person(3, 'نورة علي', 'Noura Ali')),
      member('0e930000-0000-4000-8000-000000000004', ['employee'], person(4, 'ماجد حسن', 'Majed Hassan'), 'SUSPENDED'),
    ],
    roles: [
      role('owner', 'مالك الحساب', 'Account owner', ['platform.role.assign', 'platform.role.manage', 'platform.user.read']),
      role('hr_admin', 'مدير الموارد البشرية', 'HR admin', ['platform.role.assign', 'platform.user.read', 'people.employee.read']),
      role('hr_officer', 'أخصائي الموارد البشرية', 'HR officer', ['people.employee.read']),
      role('employee', 'موظف', 'Employee', ['leave.request.submit']),
      role('payroll_maker', 'معدّ الرواتب', 'Payroll maker', ['payroll.run.manage', 'payroll.run.edit_amounts', 'payroll.run.pay_outside']),
    ],
    invites: [
      {
        id: '0e960000-0000-4000-8000-000000000001',
        email: 'new.hire@example.test',
        role_codes: ['employee'],
        kind: 'MEMBER',
        created_at: at(-10),
        expires_at: at(38),
        accepted_at: null,
        revoked_at: null,
        invited_by_membership_id: me,
      },
      {
        id: '0e960000-0000-4000-8000-000000000002',
        email: 'late.reply@example.test',
        role_codes: ['hr_officer'],
        kind: 'MEMBER',
        created_at: at(-72),
        expires_at: at(-24),
        accepted_at: null,
        revoked_at: null,
        invited_by_membership_id: '0e930000-0000-4000-8000-000000000002',
      },
      {
        id: '0e960000-0000-4000-8000-000000000003',
        email: 'joined@example.test',
        role_codes: ['hr_officer'],
        kind: 'MEMBER',
        created_at: at(-200),
        expires_at: at(-152),
        accepted_at: at(-190),
        revoked_at: null,
        invited_by_membership_id: me,
      },
    ],
    me,
    meIsOwner: false,
    myCodes: new Set(['platform.role.assign', 'platform.user.read', 'people.employee.read', 'leave.request.submit']),
    reader: { userRead: true, assign: true },
    identityDown: false,
    tokens: new Map([['tok-open-0001', '0e960000-0000-4000-8000-000000000001']]),
    now,
    seq: 0,
    ...overrides,
  };
}
