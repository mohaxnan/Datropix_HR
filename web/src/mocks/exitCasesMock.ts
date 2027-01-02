import { addDays, daysBetween, todayCivilDate } from '@datropix/date-utils';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { type ExitCase, type ExitCaseInput, type ExitCasePatch, REASONS, fieldsOf, lawNotice } from '@/modules/eos/exit/exitModel';
import type { Schemas } from '@datropix/api-client';
import type { TerminationType } from '@/modules/eos/eosTypes';
import { type EosDb, addMockSettlement, giveMockExit } from './eosHandlers';
import { type ExitPlansDb, countExitCases, runMockExitPlan, weekOf } from './exitPlansMock';
import type { LoansDb } from './loansHandlers';
import { leaves } from './loansRules';
import { loanActor } from './loanMonths';
import { matching } from './peopleHandlers';
import type { TaskRulesDb } from './taskRulesMock';
import type { TasksDb } from './tasksHandlers';

/**
 * Exit cases (`eos/src/exit_cases.rs`): create, read, confirm, with the refusals and figures the screens meet. The cases are
 * those of the exit plans mock, so a confirmed one shows its plan. Synthetic data only.
 */
export interface ExitCasesDb {
  plans: ExitPlansDb;
  eos: EosDb;
  rules: TaskRulesDb;
  tasks: TasksDb;
  loans?: LoansDb;
  today: string;
  /** The employee record of the signed-in person. */
  me: string | null;
  /** What employees sent themselves (the kind is held off on the server for now). */
  resignations: Array<Schemas['ResignationRequest']>;
  resignationsAvailable: boolean;
  /** Off: as the release before closed nothing by itself when a case was settled. */
  closesItself: boolean;
  /** The only owner of the company: his case cannot be confirmed. */
  onlyOwner: string | null;
  /** The pay group that pays him in the month of his last working day. */
  payGroupOf: (employeeId: string) => Schemas['ExitCasePlace'] | null;
}

const SETTLEMENT_TYPE: Record<ExitCase['legal_reason'], TerminationType> = {
  RESIGNATION: 'RESIGNATION',
  RESIGNATION_FULL_AWARD: 'RESIGNATION_ART_87',
  EMPLOYEE_LEAVES_ART_81: 'ART_81_EMPLOYEE_EXIT',
  EMPLOYER_WITH_NOTICE: 'EMPLOYER_TERMINATION',
  EMPLOYER_NO_VALID_REASON: 'ART_77_UNLAWFUL',
  DISMISSAL_ART_80: 'ART_80_DISMISSAL',
  PROBATION: 'PROBATION',
  CLOSURE: 'CLOSURE',
  MUTUAL_AGREEMENT: 'MUTUAL_AGREEMENT',
  FIXED_TERM_END: 'CONTRACT_END',
  RETIREMENT: 'RETIREMENT',
  FORCE_MAJEURE: 'FORCE_MAJEURE',
  DEATH_OR_INCAPACITY: 'DEATH',
};

function error(status: number, code: string, details: Array<{ field: string; code: string }> = []) {
  return HttpResponse.json({ error: { code, message: 'mock', request_id: 'mock-request', details } }, { status });
}
const GROUP_STATUS: Record<string, ExitCase['status']> = { WAITING_TO_START: 'DRAFT', UNDER_WAY: 'IN_PROGRESS', COMPLETED: 'COMPLETED', CANCELLED: 'CANCELLED' };
const isOpen = (one: ExitCase) => one.status === 'DRAFT' || one.status === 'IN_PROGRESS';

const settlementOf = (db: ExitCasesDb, one: ExitCase) => db.eos.settlements.find(({ id }) => id === one.settlement_id);
const isSettled = (db: ExitCasesDb, one: ExitCase) => {
  const settlement = settlementOf(db, one);
  return settlement?.status === 'CONFIRMED' && (!!settlement.payment || settlement.net_amount === 0);
};
const owes = (db: ExitCasesDb, one: ExitCase) => {
  const settlement = settlementOf(db, one);
  return settlement?.status === 'CONFIRMED' && settlement.net_amount < 0 ? -settlement.net_amount : undefined;
};

/** A case closes when it is settled and opens again when that payment is undone (`exit_close`); here it is seen on reading. */
function follow(db: ExitCasesDb, one: ExitCase): void {
  if (!db.closesItself || !one.settlement_id) return;
  const closes = one.status === 'IN_PROGRESS' && isSettled(db, one);
  if (!closes && !(one.status === 'COMPLETED' && !one.close_reason && !isSettled(db, one))) return;
  const to = closes ? 'COMPLETED' : 'IN_PROGRESS';
  addEvent(db, one, closes ? 'COMPLETED' : 'REOPENED', { status: { from: one.status, to } });
  Object.assign(one, { status: to, completed_at: closes ? new Date().toISOString() : undefined, version: one.version + 1 });
}

/** `ExitCase.overdue`, of the list only. */
const isOverdue = (db: ExitCasesDb, one: ExitCase) => isOpen(one) && db.today > one.due_by && !isSettled(db, one) && !owes(db, one);
function unitOf(db: ExitCasesDb, one: ExitCase): Schemas['ExitCasePlace'] | undefined {
  const his = db.plans.people.employees.find(({ id }) => id === one.employee_id)?.business_unit_id;
  const unit = db.plans.people.catalogues.units.find(({ id }) => id === his);
  return unit ? { id: unit.id, name_ar: unit.name_ar, name_en: unit.name_en ?? null } : undefined;
}

/** The tasks its plan opened, as they stand. */
function tasksOf(db: ExitCasesDb, one: ExitCase): ExitCase['tasks'] {
  const opened = db.tasks.tasks.filter((task) => one.settlement_id && task.record?.id === one.settlement_id && task.state !== 'CANCELLED');
  return opened.length > 0 ? { done: opened.filter((task) => task.state === 'DONE').length, total: opened.length } : undefined;
}

/** The case with what the server works out of it. */
function view(db: ExitCasesDb, one: ExitCase): ExitCase {
  follow(db, one);
  const contract = db.plans.people.contracts.get(one.employee_id)?.at(-1);
  const fixed = contract?.contract_type === 'FIXED';
  const side = fixed ? null : REASONS[one.legal_reason].notice;
  const required = side ? Math.max(lawNotice(one.legal_reason) ?? 0, one.notice_days ?? 0) : 0;
  const given = Math.max(0, daysBetween(one.notice_date, one.last_working_day));
  const short = Math.max(0, required - given);
  const owedBy = required > 0 ? side : null;
  const dueBy = addDays(one.last_working_day, one.initiated_by === 'EMPLOYEE' ? 14 : 7);
  const warnings = [
    ...(contract ? [] : ['NO_CONTRACT']),
    ...(owedBy && !fixed ? ['MONTHLY_PAY_ASSUMED'] : []),
    ...(owedBy === 'EMPLOYER' ? ['JOB_SEARCH_DAY'] : []),
    ...(short > 0 && owedBy === 'EMPLOYER' ? ['NOTICE_PAY_OWED'] : []),
    ...(short > 0 && owedBy === 'EMPLOYEE' ? [one.consent_on ? 'RELEASED_BY_CONSENT' : 'NOTICE_OWED_BY_EMPLOYEE'] : []),
    ...(short > 0 && one.legal_reason === 'EMPLOYER_NO_VALID_REASON' ? ['NOTICE_AND_COMPENSATION_BOTH'] : []),
    ...(one.legal_reason === 'DISMISSAL_ART_80' && !one.objection_heard_on ? ['OBJECTION_DATE_MISSING'] : []),
    ...(one.legal_reason === 'MUTUAL_AGREEMENT' && !one.consent_on ? ['CONSENT_DATE_MISSING'] : []),
    ...(one.legal_reason === 'RESIGNATION_FULL_AWARD' && !one.art87_case ? ['ART87_CASE_MISSING'] : []),
    ...(isOpen(one) && db.today > dueBy && !isSettled(db, one) && !owes(db, one) ? ['PAYMENT_OVERDUE'] : []),
    ...(isOpen(one) && owes(db, one) ? ['EMPLOYEE_OWES'] : []),
    ...(isOpen(one) && db.onlyOwner === one.employee_id ? ['ONLY_ADMIN'] : []),
  ];
  const submitted = one.resignation_submitted_on;
  return {
    ...one,
    notice_required_days: required,
    notice_given_days: given,
    notice_shortfall_days: short,
    notice_owed_by: owedBy,
    due_by: dueBy,
    deemed_accepted_on: submitted ? (one.deferred_until ?? addDays(submitted, 30)) : null,
    withdrawal_open_until: submitted ? addDays(submitted, 7) : null,
    settlement_status: settlementOf(db, one)?.status ?? null,
    employee_owes: owes(db, one),
    tasks: tasksOf(db, one),
    warnings,
  };
}

/** What the server refuses on the terms (400), as far as the form lets it through. */
function problems(db: ExitCasesDb, input: ExitCaseInput): Array<{ field: string; code: string }> {
  const found: Array<{ field: string; code: string }> = [];
  const employee = db.plans.people.employees.find(({ id }) => id === input.employee_id);
  if (!employee) return [{ field: 'employee_id', code: 'NOT_FOUND' }];
  const fixed = db.plans.people.contracts.get(employee.id)?.at(-1)?.contract_type === 'FIXED';
  if (!REASONS[input.legal_reason].by.includes(input.initiated_by)) found.push({ field: 'initiated_by', code: 'NOT_FOR_REASON' });
  if (input.last_working_day < input.notice_date) found.push({ field: 'last_working_day', code: 'BEFORE_NOTICE_DATE' });
  if (input.last_working_day < employee.hire_date) found.push({ field: 'last_working_day', code: 'BEFORE_HIRE_DATE' });
  if (typeof input.notice_days === 'number' && (fixed || !REASONS[input.legal_reason].notice)) found.push({ field: 'notice_days', code: 'NOT_FOR_REASON' });
  if (input.legal_reason.startsWith('RESIGNATION') && !input.resignation_submitted_on) found.push({ field: 'resignation_submitted_on', code: 'REQUIRED' });
  if (input.art87_case && input.art87_case !== 'FORCE_MAJEURE' && employee.gender !== 'FEMALE') found.push({ field: 'art87_case', code: 'NOT_FOR_GENDER' });
  return found;
}

const TRACKED = ['access_ends', 'rehire_eligible', 'takeover_employee_id', 'notice_days', 'initiated_by', 'legal_reason', 'notice_date', 'last_working_day', 'resignation_submitted_on', 'deferred_until', 'objection_heard_on', 'consent_on', 'art87_case', 'art87_date'] as const;

function addEvent(db: ExitCasesDb, one: ExitCase, kind: ExitCase['events'][number]['kind'], changes: object): void {
  db.plans.seq += 1;
  one.updated_at = new Date().toISOString();
  one.events = [...one.events, { id: `7e310000-0000-4000-8000-${String(db.plans.seq).padStart(12, '0')}`, kind, changes: changes as Record<string, never>, actor_membership_id: '7e320000-0000-4000-8000-000000000001', actor: loanActor(db.eos.loans), created_at: new Date().toISOString() }];
}

/** Demo and tests: a DRAFT case as `POST /v1/eos/exit-cases` saves it. */
export function addMockExitCase(db: ExitCasesDb, input: ExitCaseInput): ExitCase {
  db.plans.seq += 1;
  const at = new Date().toISOString();
  const one = {
    internal_reason: null,
    rehire_eligible: null,
    notice_days: null,
    resignation_submitted_on: null,
    deferred_until: null,
    deferral_reason: null,
    objection_heard_on: null,
    consent_on: null,
    art87_case: null,
    art87_date: null,
    takeover_employee_id: null,
    ...input,
    access_ends: input.access_ends ?? 'END_OF_LAST_DAY',
    id: `7e300000-0000-4000-8000-${String(db.plans.seq).padStart(12, '0')}`,
    articles: '',
    settlement_type: SETTLEMENT_TYPE[input.legal_reason],
    status: 'DRAFT',
    version: 1,
    settlement_id: null,
    settlement_status: null,
    cancel_reason: null,
    cancel_note: null,
    confirmed_at: null,
    cancelled_at: null,
    created_at: at,
    updated_at: at,
    events: [{ id: `7e310000-0000-4000-8000-${String(db.plans.seq).padStart(12, '0')}`, kind: 'CREATED', changes: {}, actor_membership_id: '7e320000-0000-4000-8000-000000000001', actor: loanActor(db.eos.loans), created_at: at }],
  } as unknown as ExitCase;
  db.plans.cases.unshift(one);
  return one;
}

export function createExitCasesDb(parts: Pick<ExitCasesDb, 'plans' | 'eos' | 'rules' | 'tasks' | 'loans'>): ExitCasesDb {
  return { ...parts, today: todayCivilDate(), me: null, onlyOwner: null, closesItself: true, resignations: [], resignationsAvailable: false, payGroupOf: () => null };
}

/** DRAFT → IN_PROGRESS: the settlement draft is made and the plan that fits runs. */
export function confirmMockExitCase(db: ExitCasesDb, one: ExitCase): void {
  const shown = view(db, one);
  const settlement = addMockSettlement(db.eos, { employee_id: one.employee_id, termination_type: one.settlement_type, last_working_day: one.last_working_day });
  giveMockExit(db.eos, settlement, { initiated_by: one.initiated_by, notice_owed_by: shown.notice_owed_by, required: shown.notice_required_days, given: shown.notice_given_days });
  if (db.loans) leaves(db.loans, one.employee_id);
  addEvent(db, one, 'CONFIRMED', { status: { from: 'DRAFT', to: 'IN_PROGRESS' } });
  Object.assign(one, { status: 'IN_PROGRESS', settlement_id: settlement.id, confirmed_at: new Date().toISOString(), version: one.version + 1 });
  runMockExitPlan(db.plans, db.rules, db.tasks, one.id, one.employee_id, settlement.id);
}

export function createExitCasesHandlers(db: ExitCasesDb): RequestHandler[] {
  const { plans } = db;
  const find = (id: unknown) => plans.cases.find((one) => one.id === id);
  const own = (employeeId: string) => (db.me === employeeId ? error(403, 'FORBIDDEN', [{ field: 'employee_id', code: 'SELF_EXIT_CASE' }]) : null);
  /** What stops a change: the version, the state, his own case, a settlement that was sent. */
  const refusal = (one: ExitCase, version: number) => {
    if (one.version !== version) return error(409, 'CONFLICT', [{ field: 'version', code: 'STALE_VERSION' }]);
    if (!isOpen(one)) return error(409, 'CONFLICT', [{ field: 'status', code: 'NOT_OPEN' }]);
    const status = view(db, one).settlement_status;
    if (status === 'PENDING_APPROVAL' || status === 'CONFIRMED') return error(409, 'CONFLICT', [{ field: 'settlement', code: status === 'CONFIRMED' ? 'SETTLEMENT_CONFIRMED' : 'SETTLEMENT_PENDING' }]);
    return own(one.employee_id);
  };
  return [
    http.get('*/v1/people/employees/:id/exit-case', ({ params }) => {
      if (!plans.mayReadExit) return error(403, 'FORBIDDEN');
      const his = plans.cases.filter((item) => item.employee_id === params.id && view(db, item));
      const one = his.find(isOpen) ?? his.find(({ status }) => status === 'COMPLETED');
      return one ? HttpResponse.json(view(db, one)) : error(404, 'NOT_FOUND');
    }),
    http.get('*/v1/eos/exit-cases', ({ request }) => {
      if (!plans.mayReadExit) return error(403, 'FORBIDDEN');
      const query = new URL(request.url).searchParams;
      const limit = Number(query.get('limit') ?? 50);
      const from = Number(query.get('cursor') ?? 0);
      const [dayFrom, dayTo] = [query.get('last_day_from'), query.get('last_day_to')];
      if (dayFrom && dayTo && dayTo < dayFrom) return error(400, 'VALIDATION_FAILED', [{ field: 'last_day_to', code: 'BEFORE_FROM' }]);
      const who = new URLSearchParams([...query].filter(([key]) => ['q', 'legal_entity_id', 'org_unit_id', 'position_id', 'work_location_id', 'business_unit_id'].includes(key)));
      const people = new Set(matching(plans.people, who).map(({ id }) => id));
      const among = (key: string, value: string) => !query.get(key) || query.get(key)!.split(',').includes(value);
      const his = plans.cases
        .map((one) => view(db, one))
        .filter(
          (one) =>
            people.has(one.employee_id) &&
            among('employee_id', one.employee_id) &&
            among('legal_reason', one.legal_reason) &&
            among('initiated_by', one.initiated_by) &&
            among('settlement', one.settlement_status ?? 'NONE') &&
            among('source', one.resignation_request_id ? 'RESIGNATION' : 'HR') &&
            (!query.get('pay_group_id') || db.payGroupOf(one.employee_id)?.id === query.get('pay_group_id')) &&
            (query.get('overdue') !== 'true' || isOverdue(db, one)) &&
            (!dayFrom || one.last_working_day >= dayFrom) &&
            (!dayTo || one.last_working_day <= dayTo),
        );
      // The counts are those of every other filter: the state never changes them.
      const week = weekOf(db.today);
      const inGroup = (one: ExitCase) =>
        !query.get('group') ||
        query.get('group')!.split(',').some((group) => (group === 'LAST_DAY_THIS_WEEK' ? one.status !== 'CANCELLED' && one.last_working_day >= week.from && one.last_working_day <= week.to : GROUP_STATUS[group] === one.status));
      const sign = query.get('order') === 'ASC' ? 1 : -1;
      const sort = query.get('sort');
      const named = (one: ExitCase) => plans.people.employees.find(({ id }) => id === one.employee_id)?.[sort === 'NAME_EN' ? 'full_name_en' : 'full_name_ar'] ?? '';
      const part = ({ tasks }: ExitCase) => (tasks ? tasks.done / tasks.total : null);
      const compare = (a: ExitCase, b: ExitCase): number => {
        if (sort === 'LAST_WORKING_DAY') return sign * a.last_working_day.localeCompare(b.last_working_day);
        if (sort?.startsWith('NAME_')) return sign * named(a).localeCompare(named(b));
        // Cases without tasks come last either way.
        const [x, y] = [part(a), part(b)];
        return sort !== 'PROGRESS' || x === y ? 0 : x === null ? 1 : y === null ? -1 : sign * (x - y);
      };
      const at = (one: ExitCase) => plans.cases.findIndex(({ id }) => id === one.id);
      const all = his.filter((one) => among('status', one.status) && inGroup(one)).sort((a, b) => compare(a, b) || -sign * (at(a) - at(b)));
      // A list never carries the private reason nor the history.
      const items = all.slice(from, from + limit).map((one) => ({ ...one, internal_reason: null, events: [], overdue: isOverdue(db, one), business_unit: unitOf(db, one), pay_group: db.payGroupOf(one.employee_id) ?? undefined }));
      const more = from + limit < all.length;
      return HttpResponse.json({ items, total: all.length, counts: countExitCases(his, db.today), page: { has_more: more, next_cursor: more ? String(from + limit) : null } } satisfies Schemas['ExitCasePage']);
    }),
    http.patch('*/v1/eos/exit-cases/:id', async ({ params, request }) => {
      const one = find(params.id);
      const { version, ...patch } = (await request.json()) as ExitCasePatch;
      if (!one) return error(404, 'NOT_FOUND');
      const no = refusal(one, version);
      if (no) return no;
      const after = { ...one, ...patch } as ExitCase;
      const wrong = problems(db, after as ExitCaseInput);
      if (one.status === 'IN_PROGRESS' && after.legal_reason === 'DISMISSAL_ART_80' && !after.objection_heard_on) wrong.push({ field: 'objection_heard_on', code: 'REQUIRED' });
      if (wrong.length > 0) return error(400, 'VALIDATION_FAILED', wrong);
      addEvent(db, one, 'CHANGED', {
        ...Object.fromEntries(TRACKED.filter((field) => one[field] !== after[field]).map((field) => [field, { from: one[field], to: after[field] }])),
        ...Object.fromEntries((['internal_reason', 'deferral_reason'] as const).filter((field) => one[field] !== after[field]).map((field) => [field, { changed: true }])),
      });
      Object.assign(one, patch, { settlement_type: SETTLEMENT_TYPE[after.legal_reason], version: one.version + 1 });
      return HttpResponse.json(view(db, one));
    }),
    http.post('*/v1/eos/exit-cases/:id/cancel', async ({ params, request }) => {
      const one = find(params.id);
      const input = (await request.json()) as Schemas['ExitCancelInput'];
      if (!one) return error(404, 'NOT_FOUND');
      if (one.version === input.version && one.status === 'IN_PROGRESS' && db.today > one.last_working_day) return error(409, 'CONFLICT', [{ field: 'status', code: 'AFTER_LAST_DAY' }]);
      const no = refusal(one, input.version);
      if (no) return no;
      const approved = db.resignations.some((item) => item.exit_case_id === one.id && item.status === 'APPROVED');
      if (approved) {
        if (input.reason !== 'WITHDRAWN') return error(409, 'CONFLICT', [{ field: 'reason', code: 'RESIGNATION_APPROVED_NEEDS_CASE' }]);
        if (!input.note) return error(400, 'VALIDATION_FAILED', [{ field: 'note', code: 'REQUIRED' }]);
      } else if (input.reason === 'WITHDRAWN') {
        if (!fieldsOf(one.legal_reason).resignation) return error(400, 'VALIDATION_FAILED', [{ field: 'reason', code: 'NOT_FOR_REASON' }]);
        if (one.status !== 'DRAFT') return error(409, 'CONFLICT', [{ field: 'status', code: 'ALREADY_ACCEPTED' }]);
        if (db.today > view(db, one).withdrawal_open_until!) return error(409, 'CONFLICT', [{ field: 'reason', code: 'WITHDRAWAL_CLOSED' }]);
      }
      const settlement = db.eos.settlements.find(({ id }) => id === one.settlement_id);
      if (settlement) settlement.status = 'CANCELLED';
      addEvent(db, one, 'CANCELLED', { status: { from: one.status, to: 'CANCELLED' } });
      Object.assign(one, { status: 'CANCELLED', cancel_reason: input.reason, cancel_note: input.note ?? null, cancelled_at: new Date().toISOString(), version: one.version + 1 });
      return HttpResponse.json(view(db, one));
    }),
    http.post('*/v1/eos/exit-cases/:id/close', async ({ params, request }) => {
      const one = find(params.id);
      const input = (await request.json()) as Schemas['ExitCloseInput'];
      const size = [...input.note.trim()].length;
      if (size < 10 || size > 500) return error(400, 'VALIDATION_FAILED', [{ field: 'note', code: 'LENGTH' }]);
      if (!one) return error(404, 'NOT_FOUND');
      follow(db, one);
      if (one.version !== input.version) return error(409, 'CONFLICT', [{ field: 'version', code: 'STALE_VERSION' }]);
      if (!isOpen(one)) return error(409, 'CONFLICT', [{ field: 'status', code: 'NOT_OPEN' }]);
      const mine = own(one.employee_id);
      if (mine) return mine;
      if (one.status !== 'IN_PROGRESS' || !(owes(db, one) || isSettled(db, one))) return error(409, 'CONFLICT', [{ field: 'settlement', code: 'NOTHING_OWED' }]);
      addEvent(db, one, 'COMPLETED', { status: { from: one.status, to: 'COMPLETED' }, close_reason: { from: null, to: input.reason }, close_note: { changed: true } });
      Object.assign(one, { status: 'COMPLETED', completed_at: new Date().toISOString(), close_reason: input.reason, close_note: input.note.trim(), version: one.version + 1 });
      return HttpResponse.json({ ...view(db, one), tasks: undefined });
    }),
    http.get('*/v1/eos/resignation-settings', () =>
      plans.mayReadExit ? HttpResponse.json({ enabled: db.resignationsAvailable, active_chains: db.resignationsAvailable ? 1 : 0, available: db.resignationsAvailable, request_type_id: '7e330000-0000-4000-8000-000000000001' }) : error(403, 'FORBIDDEN'),
    ),
    http.get('*/v1/eos/resignation-requests', () =>
      plans.mayReadExit ? HttpResponse.json({ items: db.resignations.map((one) => ({ ...one, reason_note: null })), page: { has_more: false, next_cursor: null } }) : error(403, 'FORBIDDEN'),
    ),
    http.get('*/v1/eos/resignation-requests/:id', ({ params }) => {
      if (!plans.mayReadExit) return error(403, 'FORBIDDEN');
      const one = db.resignations.find(({ id }) => id === params.id);
      return one ? HttpResponse.json(one) : error(404, 'NOT_FOUND');
    }),
    http.get('*/v1/eos/exit-cases/:id', ({ params }) => {
      if (!plans.mayReadExit) return error(403, 'FORBIDDEN');
      const one = find(params.id);
      return one ? HttpResponse.json(view(db, one)) : error(404, 'NOT_FOUND');
    }),
    http.post('*/v1/eos/exit-cases', async ({ request }) => {
      const input = (await request.json()) as ExitCaseInput;
      const mine = own(input.employee_id);
      if (mine) return mine;
      const wrong = problems(db, input);
      if (wrong.length > 0) return error(400, 'VALIDATION_FAILED', wrong);
      if (plans.cases.some((one) => one.employee_id === input.employee_id && isOpen(one))) return error(409, 'CONFLICT', [{ field: 'employee_id', code: 'OPEN_CASE' }]);
      if (plans.cases.some((one) => one.employee_id === input.employee_id && one.status === 'COMPLETED')) return error(409, 'CONFLICT', [{ field: 'employee_id', code: 'CASE_COMPLETED' }]);
      return HttpResponse.json(view(db, addMockExitCase(db, input)), { status: 201 });
    }),
    http.post('*/v1/eos/exit-cases/:id/confirm', async ({ params, request }) => {
      const one = find(params.id);
      const { version } = (await request.json()) as { version: number };
      if (!one) return error(404, 'NOT_FOUND');
      if (one.version !== version) return error(409, 'CONFLICT', [{ field: 'version', code: 'STALE_VERSION' }]);
      if (one.status !== 'DRAFT') return error(409, 'CONFLICT', [{ field: 'status', code: 'NOT_DRAFT' }]);
      const mine = own(one.employee_id);
      if (mine) return mine;
      if (view(db, one).warnings.some((code) => code.endsWith('_MISSING'))) return error(400, 'VALIDATION_FAILED', [{ field: 'objection_heard_on', code: 'REQUIRED' }]);
      if (db.onlyOwner === one.employee_id) return error(409, 'CONFLICT', [{ field: 'employee_id', code: 'LAST_ADMIN' }]);
      const sent = db.eos.settlements.find((item) => item.employee_id === one.employee_id && (item.status === 'PENDING_APPROVAL' || item.status === 'CONFIRMED'));
      if (sent) return error(409, 'CONFLICT', [{ field: 'settlement', code: sent.status === 'CONFIRMED' ? 'SETTLEMENT_CONFIRMED' : 'SETTLEMENT_PENDING' }]);
      confirmMockExitCase(db, one);
      return HttpResponse.json(view(db, one));
    }),
  ];
}
