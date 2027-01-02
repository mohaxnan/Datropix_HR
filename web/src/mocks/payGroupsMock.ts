import type { Schemas } from '@datropix/api-client';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { monthOf, shiftMonth } from '@/modules/leave/leaveModel';
import { isMonth } from '@/modules/payroll/paths';
import type { PayrollRun } from '@/modules/payroll/payrollTypes';
import { wasLocked } from '@/modules/payroll/trial/trialModel';
import { MOCK_LEGAL_ENTITIES } from './peopleData';
import { dayRulesOf } from './calcSettingsMock';
import { type GroupSettingsMock, createPayGroupPageHandlers } from './payGroupPageMock';
import type { PayrollDb } from './payrollHandlers';

/**
 * Pay groups as `backend/crates/payroll/src/pay_groups.rs` (T-0250 S1): one default group per legal entity (always
 * on), the company's own groups, dated placements, and one run per (legal entity, group, month). The same refusals on
 * the same fields, with the same details (`unrun_month:<YYYY-MM>`, `opened_month:<YYYY-MM>`).
 */

type PayGroup = Schemas['PayGroup'];
type Placement = Schemas['PayGroupMember'];

export interface PayGroupsMock {
  groups: PayGroup[];
  /** Who is paid by which group from which month on; nobody here = the default group of his legal entity. */
  members: Array<Pick<Placement, 'employee_id' | 'pay_group_id' | 'from_month'>>;
  /** false = the caller does not hold `payroll.run.manage` (403 on every change). */
  manageAllowed: boolean;
  /** false = the caller does not hold `people.employee.read`; without the right before it he is not told who leaves and when. */
  filesAllowed: boolean;
  /** false = the caller does not hold `payroll.run.read` (403 on the list). */
  readAllowed: boolean;
  seq: number;
  /** Who approves and who works on the runs, by group (T-0250 S3); none = nobody was ever named. */
  teams: Map<string, TeamMock>;
  /** The users of the company, for the names and for who has access. */
  directory: () => readonly Schemas['Member'][];
  /** The caller holds `approvals.type.manage`. */
  mayApproval: boolean;
  /** The reader may name the attendance reviewer. */
  mayReviewer: boolean;
  /** The roles the caller may give and take. */
  assigns: readonly GroupRole[];
  /** Who may not open approval requests: no approver, but a manager. */
  cannotDecide: Set<string>;
  /** What each group chose for itself (`groupSettingsOf`). */
  settings: Map<string, GroupSettingsMock>;
  /** The caller holds `payroll.component.manage`. */
  settingsAllowed: boolean;
  /** The company's `payroll.attendance_source`. */
  companySource: Schemas['SheetAttendanceSource'];
  /** The company sends "payslip ready" by e-mail. */
  emailReady: boolean;
}

type GroupRole = Schemas['GroupRole'];
export interface TeamMock {
  version: number;
  on: boolean;
  approvers: string[];
  managers: Array<Schemas['PayGroupManagerInput']>;
  /** Membership of the attendance reviewer (T-0288). */
  reviewer?: string | null;
}

/** As the server's `GroupRole::rights`. */
export const ROLE_RIGHTS: Record<GroupRole, Array<Schemas['GroupRight']>> = {
  PAYROLL_ADMIN: ['VIEW', 'PREPARE', 'EDIT_AMOUNTS', 'LOCK', 'EXPORT', 'RECORD_PAYMENTS', 'PAY_OUTSIDE', 'CHANGE_SETTINGS'],
  RUN_EXECUTOR: ['VIEW', 'PREPARE', 'EDIT_AMOUNTS', 'LOCK', 'EXPORT'],
  RUN_VIEWER: ['VIEW', 'EXPORT'],
  PAYROLL_ACCOUNTANT: ['VIEW', 'EXPORT'],
  PAYMENT_OFFICER: ['VIEW', 'RECORD_PAYMENTS', 'PAY_OUTSIDE'],
};
export const GROUP_ROLES = Object.keys(ROLE_RIGHTS) as GroupRole[];

const CREATED = '2026-01-01T08:00:00Z';
const stores = new WeakMap<PayrollDb, PayGroupsMock>();

export function payGroupsOf(db: PayrollDb): PayGroupsMock {
  let store = stores.get(db);
  if (!store) {
    store = { groups: [], members: [], manageAllowed: true, filesAllowed: true, readAllowed: true, seq: 0, teams: new Map(), directory: () => [], mayApproval: true, mayReviewer: true, assigns: GROUP_ROLES, cannotDecide: new Set(), settings: new Map(), settingsAllowed: true, companySource: 'CONFIRMED_SHEET', emailReady: true };
    stores.set(db, store);
  }
  return store;
}

/** The default group of a legal entity, made on first use (as the server's `default_group`). */
export function defaultGroupOf(db: PayrollDb, legalEntityId: string): PayGroup {
  const store = payGroupsOf(db);
  let group = store.groups.find((candidate) => candidate.legal_entity_id === legalEntityId && candidate.is_default);
  if (!group) {
    group = {
      id: `9d000000-0000-4000-8000-${legalEntityId.slice(-12)}`,
      legal_entity_id: legalEntityId,
      name_ar: 'المجموعة الأساسية',
      name_en: 'Main group',
      is_default: true,
      active: true,
      created_at: CREATED,
    };
    store.groups.push(group);
  }
  return group;
}

/** A group of the company's own, for tests and the demo: on, not the default. */
export function addPayGroup(db: PayrollDb, input: { legal_entity_id: string; name_ar: string; name_en?: string | null; active?: boolean }): PayGroup {
  const store = payGroupsOf(db);
  defaultGroupOf(db, input.legal_entity_id);
  const group: PayGroup = {
    id: `9d100000-0000-4000-8000-${String(++store.seq).padStart(12, '0')}`,
    legal_entity_id: input.legal_entity_id,
    name_ar: input.name_ar,
    name_en: input.name_en ?? null,
    is_default: false,
    active: input.active ?? true,
    created_at: CREATED,
  };
  store.groups.push(group);
  return group;
}

/** Places somebody without the checks of the route (tests and the demo). */
export function placeInGroup(db: PayrollDb, employeeId: string, group: PayGroup, fromMonth: string): void {
  const store = payGroupsOf(db);
  store.members = store.members.filter((row) => !(row.employee_id === employeeId && row.from_month === fromMonth));
  store.members.push({ employee_id: employeeId, pay_group_id: group.id, from_month: fromMonth });
}

const namesOf = ({ name_ar, name_en, is_default }: PayGroup): Schemas['RunPayGroup'] => ({ name_ar, name_en, is_default });

/** What every run says about its group (`pay_group_id`, `pay_group`, `nobody_to_pay`): always sent by the server. */
export function runGroupFields(db: PayrollDb, legalEntityId: string, group?: PayGroup): Pick<PayrollRun, 'pay_group_id' | 'pay_group' | 'nobody_to_pay'> {
  const of = group ?? defaultGroupOf(db, legalEntityId);
  return { pay_group_id: of.id, pay_group: namesOf(of), nobody_to_pay: false };
}

/**
 * The group a run pays. A run stored without one, or with a group of another legal entity (a test's copy of a run),
 * belongs to the default group of its legal entity.
 */
export function groupIdOfRun(db: PayrollDb, run: Pick<PayrollRun, 'legal_entity_id' | 'pay_group_id'>): string {
  const own = payGroupsOf(db).groups.find((group) => group.id === run.pay_group_id && group.legal_entity_id === run.legal_entity_id);
  return own?.id ?? defaultGroupOf(db, run.legal_entity_id).id;
}

/** The group that pays an employee in a month: his latest placement up to it, else the default group. */
export function groupOfEmployee(db: PayrollDb, employeeId: string, legalEntityId: string, month: string): string {
  const rows = payGroupsOf(db)
    .members.filter((row) => row.employee_id === employeeId && row.from_month <= month)
    .sort((a, b) => a.from_month.localeCompare(b.from_month));
  return rows.at(-1)?.pay_group_id ?? defaultGroupOf(db, legalEntityId).id;
}

/** A run pays the people its group holds in its month, and nobody else. */
export const runPaysEmployee = (db: PayrollDb, run: PayrollRun, employeeId: string): boolean =>
  groupOfEmployee(db, employeeId, run.legal_entity_id, run.month) === groupIdOfRun(db, run);

/** A live run of the group was ever locked: no trial run of it any more (judged per pay group, d852-4). */
export const groupEverLocked = (db: PayrollDb, groupId: string): boolean =>
  db.runs.some((run) => groupIdOfRun(db, run) === groupId && wasLocked(run));

function error(status: number, code: string, details: Array<{ field: string; code: string }> = []) {
  return HttpResponse.json({ error: { code, message: 'mock', request_id: 'mock-request', details } }, { status });
}
const conflict = (field: string, code: string, extra: Array<{ field: string; code: string }> = []) =>
  error(409, 'CONFLICT', [{ field, code }, ...extra]);
const invalid = (field: string, code: string) => error(400, 'VALIDATION_FAILED', [{ field, code }]);

/** Trimmed, 1-100 characters (as the server's `name`); null = LENGTH. */
function nameOf(value: unknown): string | null {
  const text = typeof value === 'string' ? value.trim() : '';
  return text.length >= 1 && [...text].length <= 100 ? text : null;
}

/**
 * Every month before `before`, the oldest first, in which somebody was placed in the group (from his row up to his next move) and
 * the group has no live run, a skipped one counted as a run and a trial run not (as the server's `unrun_months` of the overview).
 */
export function unrunMonthsBefore(db: PayrollDb, groupId: string, before: string): string[] {
  const { members } = payGroupsOf(db);
  const unrun: string[] = [];
  for (const row of members.filter((one) => one.pay_group_id === groupId && one.from_month < before)) {
    const next = members
      .filter((other) => other.employee_id === row.employee_id && other.from_month > row.from_month)
      .map((other) => other.from_month)
      .sort()[0];
    const until = next && next < before ? next : before;
    for (let month = row.from_month; month < until; month = shiftMonth(month, 1)) {
      if (!db.runs.some((run) => groupIdOfRun(db, run) === groupId && run.month === month && !run.is_trial)) unrun.push(month);
    }
  }
  return [...new Set(unrun)].sort();
}

/** As the server's `oldest_unrun_month`. */
export const oldestUnrunMonth = (db: PayrollDb, groupId: string, before: string): string | null => unrunMonthsBefore(db, groupId, before)[0] ?? null;

/** 409 `month` MEMBER_MONTH_UNRUN for a live run of `month` (as `refuse_after_unrun_month`, u866-14); null = it may be made. */
export function refuseAfterUnrunMonth(db: PayrollDb, groupId: string, month: string) {
  const unrun = oldestUnrunMonth(db, groupId, month);
  return unrun ? conflict('month', 'MEMBER_MONTH_UNRUN', [{ field: `unrun_month:${unrun}`, code: 'NO_RUN' }]) : null;
}

/**
 * The pay groups of a legal entity that have somebody placed for a month up to `month` and no live run of it, each
 * with its oldest such month; the default group first, then by Arabic name (as `unrun_months`, q852-6).
 */
export function unrunMonthsOf(db: PayrollDb, legalEntityId: string, month: string): Array<Schemas['PayGroupUnrunMonth']> {
  const { groups, members } = payGroupsOf(db);
  const after = shiftMonth(month, 1);
  return groups
    .filter((group) => group.legal_entity_id === legalEntityId && members.some((row) => row.pay_group_id === group.id && row.from_month <= month))
    .sort((a, b) => Number(b.is_default) - Number(a.is_default) || a.name_ar.localeCompare(b.name_ar, 'ar') || a.id.localeCompare(b.id))
    .flatMap((group) => {
      const unrun = oldestUnrunMonth(db, group.id, after);
      return unrun ? [{ pay_group_id: group.id, name_ar: group.name_ar, name_en: group.name_en ?? null, is_default: group.is_default, month: unrun }] : [];
    });
}

/** Why the group is not turned off, in the server's order (`refuse_off`); null = it may be. */
function refuseOff(db: PayrollDb, group: PayGroup) {
  if (group.is_default) return conflict('active', 'DEFAULT_GROUP');
  const { members } = payGroupsOf(db);
  const thisMonth = monthOf(db.today);
  const mine = members.filter((row) => row.pay_group_id === group.id);
  // Somebody whose latest placement up to this month, or any later one, names the group.
  const held = mine.some(
    (row) => row.from_month > thisMonth || groupOfEmployee(db, row.employee_id, group.legal_entity_id, thisMonth) === group.id,
  );
  if (held) return conflict('active', 'HAS_MEMBERS');
  // A past month somebody spent in the group, without a live run of it: that month would never be paid (q852-5).
  const unrun = oldestUnrunMonth(db, group.id, thisMonth);
  if (unrun) return conflict('active', 'GROUP_HAS_UNRUN_MONTHS', [{ field: `unrun_month:${unrun}`, code: 'NO_RUN' }]);
  const open = db.runs.some((run) => groupIdOfRun(db, run) === group.id && run.status !== 'LOCKED' && run.status !== 'SKIPPED');
  return open ? conflict('active', 'OPEN_RUN') : null;
}

export function teamOf(db: PayrollDb, groupId: string): TeamMock {
  const { teams } = payGroupsOf(db);
  const team = teams.get(groupId) ?? { version: 1, on: false, approvers: [], managers: [] };
  teams.set(groupId, team);
  return team;
}

/** The answer of `GET .../people`. */
function teamView(db: PayrollDb, groupId: string): Schemas['PayGroupPeople'] {
  const store = payGroupsOf(db);
  const team = teamOf(db, groupId);
  const person = (id: string) => {
    const member = store.directory().find(({ membership_id: own }) => own === id);
    return { membership_id: id, employee: member?.employee ?? null, active: member?.status === 'ACTIVE' };
  };
  return {
    pay_group_id: groupId,
    version: team.version,
    approval_required: team.on,
    approvers: team.approvers.map((id, index) => ({ position: index + 1, ...person(id), can_decide: !store.cannotDecide.has(id) })),
    managers: team.managers.map(({ membership_id: id, role }) => ({ ...person(id), role })),
    roles: GROUP_ROLES.map((role) => ({ role, rights: [...ROLE_RIGHTS[role]], may_assign: store.assigns.includes(role) })),
    may_change_approval: store.mayApproval,
    attendance_reviewer: team.reviewer ? person(team.reviewer) : null,
    may_change_attendance_reviewer: store.mayReviewer,
  };
}

/** The refusals of `set_approval` and `set_managers` (`pay_group_people.rs`), in the server's order. */
function createTeamHandlers(db: PayrollDb): RequestHandler[] {
  const store = payGroupsOf(db);
  const known = (id: unknown) => store.groups.some((group) => group.id === String(id));
  const twice = (field: string, ids: readonly string[]) => ids.flatMap((id, index) => (ids.indexOf(id) < index ? [{ field: `${field}[${index}]`, code: 'DUPLICATE' }] : []));
  const isActive = (id: string) => store.directory().some((one) => one.membership_id === id && one.status === 'ACTIVE');
  const refuse = (details: Array<{ field: string; code: string }>) => (details.length > 0 ? error(400, 'VALIDATION_FAILED', details) : null);
  return [
    http.get('*/v1/payroll/pay-groups/:groupId/people', ({ params }) => {
      if (!store.readAllowed) return error(403, 'FORBIDDEN');
      return known(params.groupId) ? HttpResponse.json(teamView(db, String(params.groupId))) : error(404, 'NOT_FOUND');
    }),
    http.put('*/v1/payroll/pay-groups/:groupId/approval', async ({ params, request }) => {
      const { approval_required: on, approver_membership_ids: ids, expected_version: version } = (await request.json()) as Schemas['PayGroupApprovalInput'];
      if (!store.mayApproval) return error(403, 'FORBIDDEN');
      if (ids.length > 20) return invalid('approver_membership_ids', 'TOO_MANY');
      const doubled = refuse(twice('approver_membership_ids', ids));
      if (doubled) return doubled;
      if (on && ids.length === 0) return invalid('approver_membership_ids', 'REQUIRED');
      if (!known(params.groupId)) return error(404, 'NOT_FOUND');
      const groupId = String(params.groupId);
      const team = teamOf(db, groupId);
      if (version !== team.version) return conflict('expected_version', 'STALE_VERSION');
      const sameList = ids.join() === team.approvers.join();
      if (sameList && on === team.on) return HttpResponse.json(teamView(db, groupId));
      const gone = on || !sameList ? refuse(ids.flatMap((id, index) => (isActive(id) ? [] : [{ field: `approver_membership_ids[${index}]`, code: 'NOT_FOUND' }]))) : null;
      if (gone) return gone;
      const unable = on || !sameList ? refuse(ids.flatMap((id, index) => (store.cannotDecide.has(id) ? [{ field: `approver_membership_ids[${index}]`, code: 'CANNOT_DECIDE' }] : []))) : null;
      if (unable) return unable;
      Object.assign(team, { on, approvers: [...ids], version: team.version + 1 });
      return HttpResponse.json(teamView(db, groupId));
    }),
    http.put('*/v1/payroll/pay-groups/:groupId/attendance-reviewer', async ({ params, request }) => {
      const { membership_id: id, expected_version: version } = (await request.json()) as Schemas['PayGroupAttendanceReviewerInput'];
      if (!store.mayReviewer) return error(403, 'FORBIDDEN');
      if (!known(params.groupId)) return error(404, 'NOT_FOUND');
      const groupId = String(params.groupId);
      const team = teamOf(db, groupId);
      if (version !== team.version) return conflict('expected_version', 'STALE_VERSION');
      if (id === (team.reviewer ?? null)) return HttpResponse.json(teamView(db, groupId));
      if (id && !isActive(id)) return invalid('membership_id', 'NOT_FOUND');
      Object.assign(team, { reviewer: id, version: team.version + 1 });
      return HttpResponse.json(teamView(db, groupId));
    }),
    http.put('*/v1/payroll/pay-groups/:groupId/managers', async ({ params, request }) => {
      const { managers, expected_version: version } = (await request.json()) as Schemas['PayGroupManagersInput'];
      if (store.assigns.length === 0) return error(403, 'FORBIDDEN');
      if (managers.length > 100) return invalid('managers', 'TOO_MANY');
      const doubled = refuse(twice('managers', managers.map(({ membership_id: id }) => id)));
      if (doubled) return doubled;
      if (!known(params.groupId)) return error(404, 'NOT_FOUND');
      const groupId = String(params.groupId);
      const team = teamOf(db, groupId);
      if (version !== team.version) return conflict('expected_version', 'STALE_VERSION');
      const holds = (list: TeamMock['managers'], one: TeamMock['managers'][number]) => list.some(({ membership_id: id, role }) => id === one.membership_id && role === one.role);
      const out = team.managers.filter((one) => !holds(managers, one));
      const added = managers.filter((one) => !holds(team.managers, one));
      // The order is kept, so another one is a change.
      if (JSON.stringify(managers.map(({ membership_id: id, role }) => [id, role])) === JSON.stringify(team.managers.map(({ membership_id: id, role }) => [id, role]))) return HttpResponse.json(teamView(db, groupId));
      if ([...out, ...added].some(({ role }) => !store.assigns.includes(role))) return error(403, 'FORBIDDEN');
      const gone = refuse(managers.flatMap((one, index) => (added.includes(one) && !isActive(one.membership_id) ? [{ field: `managers[${index}]`, code: 'NOT_FOUND' }] : [])));
      if (gone) return gone;
      Object.assign(team, { managers: [...managers], version: team.version + 1 });
      return HttpResponse.json(teamView(db, groupId));
    }),
  ];
}

export function createPayGroupHandlers(db: PayrollDb, newRun: (legalEntityId: string, month: string) => PayrollRun): RequestHandler[] {
  const store = payGroupsOf(db);
  const find = (id: unknown) => store.groups.find((group) => group.id === String(id));
  const taken = (legalEntityId: string, nameAr: string, except?: string) =>
    store.groups.some((group) => group.legal_entity_id === legalEntityId && group.name_ar === nameAr && group.id !== except);
  const denied = () => (store.manageAllowed ? null : error(403, 'FORBIDDEN'));

  return [
    ...createPayGroupPageHandlers(db),
    ...createTeamHandlers(db),
    http.get('*/v1/payroll/pay-groups', ({ request }) => {
      if (!store.readAllowed) return error(403, 'FORBIDDEN');
      // Every legal entity of the company gets its default group (`ensure_defaults`).
      for (const entity of MOCK_LEGAL_ENTITIES) defaultGroupOf(db, entity.id);
      const only = new URL(request.url).searchParams.get('legal_entity_id');
      const items = store.groups
        .filter((group) => !only || group.legal_entity_id === only)
        .sort(
          (a, b) =>
            a.legal_entity_id.localeCompare(b.legal_entity_id) || Number(b.is_default) - Number(a.is_default) || a.name_ar.localeCompare(b.name_ar, 'ar'),
        );
      return HttpResponse.json({ items: items.map((group) => ({ ...group, pay_day: store.settings.get(group.id)?.pay_day ?? null })) });
    }),
    http.post('*/v1/payroll/pay-groups', async ({ request }) => {
      const input = (await request.json()) as Schemas['PayGroupInput'];
      const refused = denied();
      if (refused) return refused;
      const nameAr = nameOf(input.name_ar);
      const nameEn = input.name_en == null ? null : nameOf(input.name_en);
      if (!nameAr) return invalid('name_ar', 'LENGTH');
      if (input.name_en != null && !nameEn) return invalid('name_en', 'LENGTH');
      if (!MOCK_LEGAL_ENTITIES.some((entity) => entity.id === input.legal_entity_id)) return invalid('legal_entity_id', 'NOT_FOUND');
      if (taken(input.legal_entity_id, nameAr)) return conflict('name_ar', 'DUPLICATE');
      return HttpResponse.json(addPayGroup(db, { legal_entity_id: input.legal_entity_id, name_ar: nameAr, name_en: nameEn }), { status: 201 });
    }),
    http.patch('*/v1/payroll/pay-groups/:groupId', async ({ params, request }) => {
      const patch = (await request.json()) as Schemas['PayGroupPatch'];
      const refused = denied();
      if (refused) return refused;
      const group = find(params.groupId);
      if (!group) return error(404, 'NOT_FOUND');
      const nameAr = patch.name_ar == null ? null : nameOf(patch.name_ar);
      const nameEn = patch.name_en == null ? null : nameOf(patch.name_en);
      if (patch.name_ar != null && !nameAr) return invalid('name_ar', 'LENGTH');
      if (patch.name_en != null && !nameEn) return invalid('name_en', 'LENGTH');
      if (nameAr && taken(group.legal_entity_id, nameAr, group.id)) return conflict('name_ar', 'DUPLICATE');
      if (patch.active === false && group.active) {
        const kept = refuseOff(db, group);
        if (kept) return kept;
      }
      // A field left out stays (COALESCE on the server).
      Object.assign(group, { name_ar: nameAr ?? group.name_ar, name_en: nameEn ?? group.name_en, active: patch.active ?? group.active });
      // The runs show the names of their group as they are now.
      for (const run of db.runs) if (run.pay_group_id === group.id) run.pay_group = namesOf(group);
      return HttpResponse.json(group);
    }),
    http.post('*/v1/payroll/pay-groups/:groupId/members', async ({ params, request }) => {
      const input = (await request.json()) as Schemas['PayGroupMemberInput'];
      const refused = denied();
      if (refused) return refused;
      const group = find(params.groupId);
      if (!group) return error(404, 'NOT_FOUND');
      if (!isMonth(input.from_month)) return invalid('from_month', 'INVALID_FORMAT');
      const employee = db.people.employees.find((candidate) => candidate.id === input.employee_id);
      if (!group.active) return conflict('pay_group_id', 'GROUP_OFF');
      if (!employee || employee.legal_entity_id !== group.legal_entity_id || (employee.end_date && employee.end_date < `${input.from_month}-01`)) return invalid('employee_id', 'NOT_IN_LEGAL_ENTITY');
      const old = groupOfEmployee(db, employee.id, group.legal_entity_id, input.from_month);
      if (input.expected_pay_group_id && input.expected_pay_group_id !== old) return conflict('expected_pay_group_id', 'MOVED_MEANWHILE');
      if (old === group.id) return conflict('pay_group_id', 'ALREADY_IN_GROUP');
      // A run of his old or new group covers that month, or a later one before his next move.
      const next = store.members
        .filter((row) => row.employee_id === employee.id && row.from_month > input.from_month)
        .map((row) => row.from_month)
        .sort()[0];
      const opened = db.runs
        .filter((run) => [old, group.id].includes(groupIdOfRun(db, run)) && run.month >= input.from_month && (!next || run.month < next))
        .sort((a, b) => a.month.localeCompare(b.month))[0];
      if (opened) return conflict('from_month', 'MONTH_OPENED', [{ field: `opened_month:${opened.month}`, code: opened.status }]);
      // Nobody joins a group before its latest live run, whatever his next move is (q919-4): the group never adds a
      // run before its latest one. A skipped month counts, a trial run does not; the detail names the latest run.
      const latest = db.runs
        .filter((run) => groupIdOfRun(db, run) === group.id && !run.is_trial && run.month > input.from_month)
        .sort((a, b) => b.month.localeCompare(a.month))[0];
      if (latest) return conflict('from_month', 'MONTH_OPENED', [{ field: `opened_month:${latest.month}`, code: latest.status }]);
      placeInGroup(db, employee.id, group, input.from_month);
      const body: Placement = { employee_id: employee.id, pay_group_id: group.id, from_month: input.from_month, previous_pay_group_id: old };
      return HttpResponse.json(body);
    }),
    http.post('*/v1/payroll/pay-groups/:groupId/runs', async ({ params, request }) => {
      const input = (await request.json()) as Schemas['PayGroupRunInput'];
      const refused = denied();
      if (refused) return refused;
      const group = find(params.groupId);
      if (!group) return error(404, 'NOT_FOUND');
      if (!isMonth(input.month)) return invalid('month', 'INVALID_FORMAT');
      if (!group.active) return conflict('pay_group_id', 'GROUP_OFF');
      if (input.is_trial && groupEverLocked(db, group.id)) return conflict('legal_entity_id', 'LIVE_RUN_LOCKED');
      if (db.runs.some((run) => groupIdOfRun(db, run) === group.id && run.month === input.month)) return conflict('month', 'DUPLICATE');
      // A trial run is not checked (the server checks live runs only).
      const unrun = input.is_trial ? null : refuseAfterUnrunMonth(db, group.id, input.month);
      if (unrun) return unrun;
      const run: PayrollRun = {
        ...newRun(group.legal_entity_id, input.month),
        ...runGroupFields(db, group.legal_entity_id, group),
        // A run takes the day rules of its group when it is opened (T-0251 S1).
        day_rules: dayRulesOf(db, group.id),
        is_trial: input.is_trial === true,
      };
      db.runs.push(run);
      return HttpResponse.json(run, { status: 201 });
    }),
  ];
}
