import type { Schemas } from '@datropix/api-client';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { shiftMonth } from '@/modules/leave/leaveModel';
import type { CheckPerson, CheckReason, MonthCheck, MonthState, MonthStep } from '@/modules/payroll/monthModel';
import type { PayrollRun, Payslip } from '@/modules/payroll/payrollTypes';
import type { OpenDifference, OpenDifferenceSum } from '@/modules/payroll/waiting/waitingModel';
import { groupSettingsOf, payDateIn } from './payGroupPageMock';
import { defaultGroupOf, groupIdOfRun, groupOfEmployee, payGroupsOf, unrunMonthsBefore, unrunMonthsOf } from './payGroupsMock';
import { lateLeaveSum } from './lateLeaveMock';
import { type PayrollDb, calculate, contractOf, paidIn } from './payrollHandlers';
import { MOCK_LEGAL_ENTITIES, type PeopleDb } from './peopleData';

type MockEmployee = PeopleDb['employees'][number];

/**
 * MSW handlers for the two reads of T-0202 (backend `payroll::month`): the check runs the mock
 * calculation on a copy and keeps nothing; the state walks the same six steps as the server.
 */
export interface MonthMock {
  /** Reasons that other modules add, per employee (waiting requests, loans, the end of a contract). */
  reasons?: Map<string, CheckReason[]>;
  /** When the attendance sheet of the month was confirmed. */
  attendanceConfirmedAt?: string | null;
  /** Whom every open step waits for. */
  waitsFor?: MockEmployee[];
  waitsForYou?: boolean;
  /** What was done with a run, in place of what its own dates tell. */
  activity?: Map<string, Schemas['PayrollRunActivityItem'][]>;
  /** Who came to a run, in place of whom its last calculation does not have. */
  added?: Map<string, Schemas['PayrollRunAddedPerson'][]>;
  /** Who has a payslip although the run pays him nothing. */
  leftOut?: ReadonlySet<string>;
  /** A payroll step of the month is running: 409 PAYROLL_BUSY. */
  busy?: boolean;
}

const refuse = (status: number, code: string, field: string, detail: string) =>
  HttpResponse.json({ error: { code, message: 'mock', request_id: null, details: [{ field, code: detail }] } }, { status });

/** A reason as the server writes it; `over` = what it has beside code, effect and place. */
export const mockReason = (code: string, effect: CheckReason['effect'], place: CheckReason['place'], over: Partial<CheckReason> = {}): CheckReason => ({
  code,
  effect,
  place,
  record_id: null,
  approval_request_id: null,
  from: null,
  until: null,
  blocks_sending: false,
  article_37: false,
  ...over,
});

const ref = ({ id, employee_code, full_name_ar, full_name_en }: MockEmployee) => ({ id, employee_code, full_name_ar, full_name_en });
/** As the server sends it: always with which kind of out of date it is (T-0290). */
const sent = (run: PayrollRun | null) => run && { ...run, recalculation: run.needs_recalculation ? (run.recalculation ?? 'NEEDED') : null };

const isOpen = (run: PayrollRun | null) => !run || run.status === 'DRAFT' || run.status === 'CALCULATED';
const ABOUT_THE_MONTH = new Set(['ATTENDANCE_PARTIAL', 'NO_ATTENDANCE_RECORDED', 'ATTENDANCE_NOT_CONFIRMED', 'ATTENDANCE_SOURCE_CHANGED']);

/** The run of the default pay group in the month, or one that exists only for this answer. */
function runFor(db: PayrollDb, entity: string, month: string): { run: PayrollRun | null; calculated: PayrollRun } {
  const run = db.runs.find((one) => one.legal_entity_id === entity && one.month === month && groupIdOfRun(db, one) === defaultGroupOf(db, entity).id) ?? null;
  const next = shiftMonth(month, 1);
  const last = new Date(Date.parse(`${next}-01T00:00:00Z`) - 86_400_000).toISOString().slice(0, 10);
  const blank = { id: 'check-only', legal_entity_id: entity, month, period_start: `${month}-01`, period_end: last } as PayrollRun;
  return { run, calculated: { ...(run ?? blank) } };
}

function check(db: PayrollDb, entity: string, month: string): MonthCheck {
  const { run, calculated } = runFor(db, entity, month);
  const copy: PayrollDb = { ...db, payslips: new Map(db.payslips) };
  if (isOpen(run)) calculate(copy, calculated);
  const slips = copy.payslips.get(calculated.id) ?? [];
  const people = paidIn(db, calculated);
  const found = (employee: MockEmployee): CheckReason[] => {
    const slip: Payslip | undefined = slips.find((one) => one.employee_id === employee.id);
    const reasons: CheckReason[] = [];
    if (!contractOf(db, employee.id)) reasons.push(mockReason('NO_CONTRACT', 'STOPS', 'CONTRACT'));
    if (!employee.iban) reasons.push(mockReason('NO_IBAN', 'STOPS', 'BANK_ACCOUNT'));
    if (!employee.national_id && !employee.iqama_number) reasons.push(mockReason('NO_ID_NUMBER', 'STOPS', 'IDENTITY'));
    if (slip && slip.net_amount <= 0) reasons.push(mockReason(slip.net_amount < 0 ? 'NET_NEGATIVE' : 'NET_ZERO', 'STOPS', 'RUN'));
    for (const code of slip?.warnings ?? []) {
      if (!ABOUT_THE_MONTH.has(code) && !['NO_IBAN', 'NET_NEGATIVE'].includes(code)) {
        reasons.push(mockReason(code, 'CHANGES', ['ATTENDANCE_NOT_PRICED', 'ATTENDANCE_LEFT_OUT', 'ATTENDANCE_DIFFERENCE_NOT_PAID'].includes(code) ? 'ATTENDANCE' : 'RUN'));
      }
    }
    reasons.push(...(db.month?.reasons?.get(employee.id) ?? []));
    return [...reasons.filter(({ effect }) => effect === 'STOPS'), ...reasons.filter(({ effect }) => effect !== 'STOPS')];
  };
  const items: CheckPerson[] = people
    .map((employee) => ({ employee: ref(employee), reasons: found(employee) }))
    .filter(({ reasons }) => reasons.length > 0)
    .sort((a, b) => Number(!!b.reasons[0]?.blocks_sending) - Number(!!a.reasons[0]?.blocks_sending) || a.employee.employee_code.localeCompare(b.employee.employee_code));
  const notes = new Set(slips.flatMap((slip) => slip.warnings).filter((code) => ABOUT_THE_MONTH.has(code)));
  if (db.today <= calculated.period_end) notes.add('ATTENDANCE_PARTIAL');
  // As `open_differences.rs`: of earlier months, whatever month they wait for; not those this month's run already has.
  const waiting = (db.openDifferences ?? []).filter(
    (item) => item.legal_entity_id === entity && item.month < month && !(item.salary_month === month && item.state === 'IN_RUN'),
  );
  return {
    legal_entity_id: entity,
    month,
    run_id: run?.id ?? null,
    run_status: run?.status ?? null,
    employee_count: people.length,
    stopped_count: items.filter(({ reasons }) => reasons[0]?.effect === 'STOPS').length,
    month_notes: [...notes].sort(),
    items,
    open_differences: waiting,
    open_differences_sum: sumOf(waiting),
    late_unpaid_leave: lateLeaveSum((db.lateLeave ?? []).filter((row) => row.state === 'OPEN' && row.legal_entity_id === entity && row.month < month)),
    unrun_pay_group_months: unrunMonthsOf(db, entity, month),
  };
}

/** Both sides apart, never set off; those without an amount are only counted. */
export function sumOf(items: ReadonlyArray<Pick<OpenDifference, 'amount'>>): OpenDifferenceSum {
  const amounts = items.map(({ amount }) => amount).filter((amount): amount is number => amount !== null);
  return {
    count: items.length,
    to_pay: amounts.filter((amount) => amount > 0).reduce((total, amount) => total + amount, 0),
    to_take: amounts.filter((amount) => amount < 0).reduce((total, amount) => total + amount, 0),
    without_amount: items.length - amounts.length,
  };
}

/** A page of a list filtered on the server's terms: the cursor is the index of the next row. */
export function pageOf<T>(rows: readonly T[], url: URL): { items: T[]; page: { has_more: boolean; next_cursor: string | null } } {
  const limit = Number(url.searchParams.get('limit') ?? 50);
  const from = Number(url.searchParams.get('cursor') ?? 0);
  const items = rows.slice(from, from + limit);
  const more = from + limit < rows.length;
  return { items, page: { has_more: more, next_cursor: more ? String(from + limit) : null } };
}

export const matchesName = (employee: { employee_code: string; full_name_ar: string | null; full_name_en: string | null }, q: string | null) =>
  !q || [employee.employee_code, employee.full_name_ar ?? '', employee.full_name_en ?? ''].some((text) => text.toLowerCase().includes(q.toLowerCase()));

function openDifferences(db: PayrollDb, url: URL) {
  const query = url.searchParams;
  for (const key of ['month', 'salary_month'] as const) {
    const value = query.get(key);
    if (value !== null && !/^\d{4}-\d{2}$/.test(value)) return refuse(400, 'VALIDATION_FAILED', key, 'INVALID_FORMAT');
  }
  if ((query.get('q') ?? '').length > 100) return refuse(400, 'VALIDATION_FAILED', 'q', 'TOO_LONG');
  const wanted = (key: string, value: string | null) => query.get(key) === null || query.get(key) === value;
  const rows = (db.openDifferences ?? []).filter(
    (item) =>
      wanted('legal_entity_id', item.legal_entity_id) &&
      wanted('month', item.month) &&
      wanted('salary_month', item.salary_month) &&
      wanted('state', item.state) &&
      wanted('employee_id', item.employee.id) &&
      matchesName(item.employee, query.get('q')),
  );
  return HttpResponse.json({ sum: sumOf(rows), ...pageOf(rows, url) });
}

/** As `month_overview.rs`: the groups that are on, their people and their run. `left_out` and `next_step` are not worked out here: no page reads them. */
function overview(db: PayrollDb, month: string, only: string | null): Schemas['PayrollMonthOverview'] {
  for (const entity of MOCK_LEGAL_ENTITIES) defaultGroupOf(db, entity.id);
  const groups = payGroupsOf(db)
    .groups.filter((group) => group.active && (!only || group.legal_entity_id === only))
    .sort((a, b) => a.legal_entity_id.localeCompare(b.legal_entity_id) || Number(b.is_default) - Number(a.is_default) || a.name_ar.localeCompare(b.name_ar, 'ar'));
  return {
    month,
    month_over: db.today >= `${shiftMonth(month, 1)}-01`,
    items: groups.map((group) => {
      const thisRun = db.runs.find((run) => run.month === month && groupIdOfRun(db, run) === group.id) ?? null;
      const own = db.runs.filter((run) => groupIdOfRun(db, run) === group.id);
      const unclosed = own.filter((run) => run.month < month && !run.is_trial && run.status !== 'LOCKED' && run.status !== 'SKIPPED').sort((a, b) => a.month.localeCompare(b.month))[0];
      return {
        pay_group_id: group.id,
        legal_entity_id: group.legal_entity_id,
        name_ar: group.name_ar,
        name_en: group.name_en,
        is_default: group.is_default,
        people_count: paidIn(db, { legal_entity_id: group.legal_entity_id, pay_group_id: group.id, month } as PayrollRun).length,
        run: sent(own.find((run) => run.month === month) ?? null),
        pay_date: own.find((run) => run.month === month)?.pay_date ?? payDateIn(month, groupSettingsOf(db, group.id).pay_day),
        left_out: null,
        steps: stepsOfGroup(db, thisRun),
        unrun_months: unrunMonthsBefore(db, group.id, shiftMonth(month, 1)),
        health: healthOf(db, thisRun),
        attendance_unconfirmed: own.some((run) => run.month === month && !isOpen(run) && db.attendance.accepted.has(run.id) && !db.attendance.sheet(run)),
        next_step: null,
        blocked_by: unclosed ? { run_id: unclosed.id, month: unclosed.month, status: unclosed.status } : null,
      };
    }),
  };
}

/** The six steps of a month for the run of a group, or for none yet. */
function stepsOf(db: PayrollDb, run: PayrollRun | null): { next: MonthStep['step'] | null; items: MonthStep[] } {
  const waiting = [...(db.month?.reasons?.values() ?? [])].flat().filter(({ code }) => /^(LEAVE|CORRECTION|LOAN_CHANGE)_WAITING$/.test(code)).length;
  const sent = !isOpen(run);
  const confirmed = db.month?.attendanceConfirmedAt ?? null;
  const steps: Array<[MonthStep['step'], boolean, string | null | undefined]> = [
    ['ATTENDANCE', confirmed !== null, confirmed],
    ['REQUESTS', waiting === 0, null],
    ['CALCULATE', sent || (run?.status === 'CALCULATED' && !run.needs_recalculation), run?.calculated_at],
    ['SEND', sent, run?.reviewed_at],
    ['APPROVE', run?.status === 'APPROVED' || run?.status === 'LOCKED', run?.approved_at],
    ['LOCK', run?.status === 'LOCKED', run?.locked_at],
  ];
  let next: MonthStep['step'] | null = null;
  const items = steps.map(([step, done, at]): MonthStep => {
    const required = step === 'ATTENDANCE' ? db.attendance.source === 'CONFIRMED_SHEET' : step !== 'REQUESTS';
    const now = !done && !(sent && !required) && !next;
    if (now) next = step;
    const status = done ? 'DONE' : sent && !required ? 'PASSED' : now ? 'NOW' : 'LATER';
    // Nobody knows the approver before the run is sent.
    const people = status === 'DONE' || status === 'PASSED' || (step === 'APPROVE' && !sent) ? [] : (db.month?.waitsFor ?? []);
    return {
      step,
      state: status,
      required,
      done_at: done ? (at ?? null) : null,
      waiting_count: step === 'REQUESTS' ? waiting : 0,
      waits_for: people.slice(0, 10).map(ref),
      waits_for_count: people.length,
      waits_for_you: people.length > 0 && db.month?.waitsForYou === true,
    };
  });
  return { next, items };
}

/** In the overview a trial run has no more than its calculation before it, and a skipped month nothing. */
function stepsOfGroup(db: PayrollDb, run: PayrollRun | null): MonthStep[] {
  if (run?.status === 'SKIPPED' || (run?.is_trial && run.calculated_at)) return [];
  const { items } = stepsOf(db, run);
  return run?.is_trial ? items.slice(0, 3) : items;
}

/** The salaries of a calculated run that are in order; null without one, and once it is locked. */
function healthOf(db: PayrollDb, run: PayrollRun | null): Schemas['PayrollMonthHealth'] | null {
  if (!run?.calculated_at || run.status === 'LOCKED' || run.status === 'SKIPPED') return null;
  const slips = db.payslips.get(run.id) ?? [];
  const stopped = slips.filter(({ employee_id: id, net_amount: net }) => {
    const person = db.people.employees.find((one) => one.id === id);
    return !contractOf(db, id) || !person?.iban || (!person.national_id && !person.iqama_number) || net <= 0 || !!db.month?.reasons?.get(id)?.some(({ effect }) => effect === 'STOPS');
  });
  return { people_count: slips.length, stopped_count: stopped.length, calculated_at: run.calculated_at };
}

/** As `run_activity.rs`, from the dates of the run. */
function activityOf(db: PayrollDb, run: PayrollRun): Schemas['PayrollRunActivityItem'][] {
  const of = (action: Schemas['PayrollRunActivityAction'], at: string | null | undefined, over: Partial<Schemas['PayrollRunActivityItem']> = {}) =>
    at ? [{ at, action, actor_kind: 'USER' as const, by: null, step: null, people_count: null, net_total: null, reason_code: null, reason: null, reason_withheld: false, ...over }] : [];
  return (
    db.month?.activity?.get(run.id) ??
    [
      ...of('CREATED', run.created_at),
      ...of('CALCULATED', run.calculated_at, { people_count: run.employee_count, net_total: run.net_total }),
      ...of('SENT', run.reviewed_at),
      ...of('APPROVED', run.approved_at, { step: 1 }),
      ...of('LOCKED', run.locked_at),
    ].reverse()
  );
}

function addedTo(db: PayrollDb, run: PayrollRun): Schemas['PayrollRunAddedPerson'][] {
  if (run.status === 'LOCKED' || run.status === 'SKIPPED') return [];
  const known = new Set((db.payslips.get(run.id) ?? []).map((slip) => slip.employee_id));
  return db.month?.added?.get(run.id) ?? (run.calculated_at ? paidIn(db, run).filter(({ id }) => !known.has(id)).map((one) => ({ employee: ref(one), hire_date: one.hire_date, moved_from_group: null })) : []);
}

/** As `months_of_employee.rs`: a month in which no group pays him is not there. */
function monthsOfEmployee(db: PayrollDb, query: URLSearchParams) {
  const employee = db.people.employees.find(({ id }) => id === query.get('employee_id'));
  if (!employee) return refuse(404, 'NOT_FOUND', 'employee_id', 'NOT_FOUND');
  const [from, to] = [query.get('from') ?? '', query.get('to') ?? ''];
  if (!/^\d{4}-\d{2}$/.test(from) || !/^\d{4}-\d{2}$/.test(to) || from > to || shiftMonth(from, 23) < to) return refuse(400, 'VALIDATION_FAILED', 'to', 'INVALID');
  defaultGroupOf(db, employee.legal_entity_id);
  const items: Schemas['PayrollEmployeeMonth'][] = [];
  for (let month = from; month <= to; month = shiftMonth(month, 1)) {
    const group = payGroupsOf(db).groups.find(({ id }) => id === groupOfEmployee(db, employee.id, employee.legal_entity_id, month));
    if (!group || !paidIn(db, { legal_entity_id: group.legal_entity_id, pay_group_id: group.id, month } as PayrollRun).some(({ id }) => id === employee.id)) continue;
    const run = db.runs.find((one) => one.month === month && groupIdOfRun(db, one) === group.id) ?? null;
    items.push({
      month,
      pay_group_id: group.id,
      legal_entity_id: group.legal_entity_id,
      name_ar: group.name_ar,
      name_en: group.name_en ?? null,
      is_default: group.is_default,
      run_id: run?.id ?? null,
      run_status: run?.status ?? null,
      is_trial: !!run?.is_trial,
      left_out: !!db.month?.leftOut?.has(employee.id),
      has_payslip: !!run && (db.payslips.get(run.id) ?? []).some((slip) => slip.employee_id === employee.id),
    });
  }
  return HttpResponse.json({ employee: ref(employee), items } satisfies Schemas['PayrollEmployeeMonths']);
}

function state(db: PayrollDb, entity: string, month: string): MonthState {
  const { run, calculated } = runFor(db, entity, month);
  const { next, items } = stepsOf(db, run);
  return {
    legal_entity_id: entity,
    month,
    month_over: db.today > calculated.period_end,
    run: sent(run),
    next_step: next,
    steps: items,
    unrun_pay_group_months: unrunMonthsOf(db, entity, month),
  };
}

export function createPayrollMonthHandlers(db: PayrollDb): RequestHandler[] {
  const read = (url: string, answer: (db: PayrollDb, entity: string, month: string) => MonthCheck | MonthState) => {
    const query = new URL(url).searchParams;
    const month = query.get('month') ?? '';
    const entity = query.get('legal_entity_id') ?? '';
    if (!/^\d{4}-\d{2}$/.test(month)) return refuse(400, 'VALIDATION_FAILED', 'month', 'INVALID_FORMAT');
    return HttpResponse.json(answer(db, entity, month));
  };
  const ofRun = (id: unknown, answer: (run: PayrollRun) => object) => {
    const run = db.runs.find((one) => one.id === id);
    return run ? HttpResponse.json({ run_id: run.id, ...answer(run) }) : refuse(404, 'NOT_FOUND', 'run_id', 'NOT_FOUND');
  };
  return [
    http.get('*/v1/payroll/runs/:run/activity', ({ params }) => ofRun(params.run, (run) => ({ items: activityOf(db, run) }))),
    http.get('*/v1/payroll/runs/:run/added-people', ({ params }) => ofRun(params.run, (run) => ({ run_status: run.status, since: run.status === 'DRAFT' ? run.created_at : (run.calculated_at ?? run.created_at), items: addedTo(db, run) }))),
    http.get('*/v1/payroll/months/of-employee', ({ request }) => monthsOfEmployee(db, new URL(request.url).searchParams)),
    http.get('*/v1/payroll/months/check', ({ request }) => (db.month?.busy ? refuse(409, 'CONFLICT', 'month', 'PAYROLL_BUSY') : read(request.url, check))),
    http.get('*/v1/payroll/months/overview', ({ request }) => {
      const query = new URL(request.url).searchParams;
      const month = query.get('month') ?? '';
      return /^\d{4}-\d{2}$/.test(month) ? HttpResponse.json(overview(db, month, query.get('legal_entity_id'))) : refuse(400, 'VALIDATION_FAILED', 'month', 'INVALID_FORMAT');
    }),
    http.get('*/v1/payroll/months/state', ({ request }) => read(request.url, state)),
    http.get('*/v1/payroll/open-differences', ({ request }) => openDifferences(db, new URL(request.url))),
  ];
}
