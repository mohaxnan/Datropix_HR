import type { Schemas } from '@datropix/api-client';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { shiftMonth } from '@/modules/leave/leaveModel';
import type { CheckPerson, CheckReason, MonthCheck, MonthState, MonthStep } from '@/modules/payroll/monthModel';
import type { PayrollRun, Payslip } from '@/modules/payroll/payrollTypes';
import type { OpenDifference, OpenDifferenceSum } from '@/modules/payroll/waiting/waitingModel';
import { groupSettingsOf, payDateIn } from './payGroupPageMock';
import { defaultGroupOf, groupIdOfRun, payGroupsOf, unrunMonthsOf } from './payGroupsMock';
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
    unrun_pay_group_months: unrunMonthsOf(db, entity, month),
  };
}

/** Both sides apart, never set off; those without an amount are only counted. */
export function sumOf(items: readonly OpenDifference[]): OpenDifferenceSum {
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

const matchesName = (employee: { employee_code: string; full_name_ar: string | null; full_name_en: string | null }, q: string | null) =>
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
      const own = db.runs.filter((run) => groupIdOfRun(db, run) === group.id);
      const unclosed = own.filter((run) => run.month < month && !run.is_trial && run.status !== 'LOCKED' && run.status !== 'SKIPPED').sort((a, b) => a.month.localeCompare(b.month))[0];
      return {
        pay_group_id: group.id,
        legal_entity_id: group.legal_entity_id,
        name_ar: group.name_ar,
        name_en: group.name_en,
        is_default: group.is_default,
        people_count: paidIn(db, { legal_entity_id: group.legal_entity_id, pay_group_id: group.id, month } as PayrollRun).length,
        run: own.find((run) => run.month === month) ?? null,
        pay_date: own.find((run) => run.month === month)?.pay_date ?? payDateIn(month, groupSettingsOf(db, group.id).pay_day),
        left_out: null,
        attendance_unconfirmed: own.some((run) => run.month === month && !isOpen(run) && db.attendance.accepted.has(run.id) && !db.attendance.sheet(run)),
        next_step: null,
        blocked_by: unclosed ? { run_id: unclosed.id, month: unclosed.month, status: unclosed.status } : null,
      };
    }),
  };
}

function state(db: PayrollDb, entity: string, month: string): MonthState {
  const { run, calculated } = runFor(db, entity, month);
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
  const answer = steps.map(([step, done, at]): MonthStep => {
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
  return {
    legal_entity_id: entity,
    month,
    month_over: db.today > calculated.period_end,
    run,
    next_step: next,
    steps: answer,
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
  return [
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
