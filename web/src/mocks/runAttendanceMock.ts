import { todayCivilDate } from '@datropix/date-utils';
import { http, HttpResponse, type RequestHandler } from 'msw';
import type { PayLine, PayrollRun, PayslipAttendance, RunAttendance } from '@/modules/payroll/payrollTypes';
import type { PayrollDb } from './payrollHandlers';
import type { PeopleDb } from './peopleData';

type MockEmployee = PeopleDb['employees'][number];
type Detail = { field: string; code: string };

/** A confirmed sheet, as a run needs it. */
export interface ConfirmedSheet {
  version_no: number;
  confirmed_at: string;
  confirmed_by: MockEmployee | null;
  without_effect?: boolean;
}

/**
 * Where the mock payroll takes attendance from (T-0149 part 3, backend `payroll::attendance_month`). The mock
 * counts no days: a test or the demo says what the sheet pays. LIVE, the default here, changes nothing.
 */
export interface AttendanceMock {
  source: RunAttendance['source'];
  /** The sheet in force of the run's legal entity and month; null = it is open. */
  sheet: (run: Pick<PayrollRun, 'legal_entity_id' | 'month'>) => ConfirmedSheet | null;
  /** Accepted overtime minutes, by employee id. */
  overtime: Map<string, number>;
  leftOut: Set<string>;
  /** What was found on days exempt from attendance deductions, by employee id (T-0284). */
  exempt: Map<string, NonNullable<PayslipAttendance['exempt']>>;
  /** Differences of earlier months added to the month that is calculated, by employee id. */
  differences: Map<string, { month: string; amount: number; /** Overtime its month paid by hand (T-0280 S3o). */ by_hand?: number }[]>;
  /** The last locked run took attendance from another place. */
  sourceBefore: RunAttendance['source'] | null;
  /** Who can confirm the open sheet, and whether the caller is one of them. */
  waitsFor: MockEmployee[];
  waitsForYou: boolean;
  remindedAt: string | null;
  /** The days of the month are over: before that nobody can confirm its sheet. */
  monthOver: (month: string) => boolean;
  /** A run may be sent without its sheet (T-0288); false, the default here, = the server before that, which says nothing of it. */
  sendsWithout: boolean;
  /** The yes of each run: for exactly whom it was said. */
  accepted: Map<string, NonNullable<RunAttendance['attendance_accepted']>>;
  /** Of a run opened again: the days of leave that an attendance difference holds (T-0293). */
  daysLeftAlone: NonNullable<RunAttendance['days_left_alone']>;
  /** An earlier month with a confirmed sheet and no run: sending a run names it. */
  unpaidMonth: string | null;
}

export const createAttendanceMock = (over: Partial<AttendanceMock> = {}): AttendanceMock => ({
  source: 'LIVE',
  sheet: () => null,
  overtime: new Map(),
  leftOut: new Set(),
  exempt: new Map(),
  differences: new Map(),
  sourceBefore: null,
  waitsFor: [],
  waitsForYou: false,
  remindedAt: null,
  monthOver: (month) => month < todayCivilDate().slice(0, 7),
  sendsWithout: false,
  accepted: new Map(),
  daysLeftAlone: [],
  unpaidMonth: null,
  ...over,
});

const SHEET_ID = '8a000000-0000-4000-8000-000000000001';
const versionId = (no: number) => `8b000000-0000-4000-8000-${String(no).padStart(12, '0')}`;
const ref = ({ id, employee_code, full_name_ar, full_name_en }: MockEmployee) => ({ id, employee_code, full_name_ar, full_name_en });

/** What attendance adds to one payslip: minutes paid with the entered ones, lines, facts and warnings. */
export function attendanceOf(db: PayrollDb, run: PayrollRun, employeeId: string, entered: { overtime: number; daysAdded: number }) {
  const { source, sheet, overtime, leftOut, differences, sourceBefore } = db.attendance;
  const fromSheet = source === 'CONFIRMED_SHEET';
  const version = fromSheet ? sheet(run) : null;
  const left = fromSheet && leftOut.has(employeeId);
  const agreed = fromSheet && !version && db.attendance.accepted.has(run.id);
  const shown = fromSheet && !left ? (overtime.get(employeeId) ?? 0) : 0;
  const minutes = agreed ? 0 : shown;
  const all = fromSheet ? (differences.get(employeeId) ?? []) : [];
  // Against him it waits for the date of his written consent (T-0229).
  const consentOf = (one: { month: string; amount: number }) => (one.amount < 0 ? db.law.consents.get(`${employeeId}|${one.month}|${one.amount}`) : undefined);
  const waits = all.filter((one) => one.amount < 0 && !consentOf(one));
  const due = all.filter((one) => !waits.includes(one));
  const facts: PayslipAttendance = {
    source,
    sheets: fromSheet ? [{ legal_entity_id: run.legal_entity_id, version_id: version ? versionId(version.version_no) : null, version_no: version?.version_no ?? null }] : [],
    left_out: left,
    excused_days: 0,
    excused_minutes: 0,
    overtime_minutes: minutes,
    overtime_waiting_minutes: agreed ? shown : 0,
    not_priced: [],
    ...(fromSheet && !left && db.attendance.exempt.has(employeeId) ? { exempt: db.attendance.exempt.get(employeeId)! } : {}),
    differences: due.map(({ month, amount, by_hand }) => ({ month, amount, ...(by_hand ? { by_hand } : {}), sheet_id: SHEET_ID, difference_ids: [SHEET_ID], consent_on: consentOf({ month, amount }) ?? null })),
    waiting: waits.map(({ month, amount }) => ({ difference: { month, amount, sheet_id: SHEET_ID, difference_ids: [SHEET_ID] }, reason: 'CONSENT_MISSING' as const })),
  };
  const lines = due
    .filter(({ amount }) => amount !== 0)
    .map(({ month, amount }): PayLine => ({
      code: `ATTENDANCE_DIFFERENCE_${month.replace('-', '_')}`,
      kind: amount > 0 ? 'EARNING' : 'DEDUCTION',
      name_ar: `فرق حضور ${month}`,
      name_en: `Attendance difference, ${month}`,
      amount: Math.abs(amount),
      quantity: null,
      unit: null,
      rate_bp: null,
    }));
  const warnings = [
    fromSheet && !version ? 'ATTENDANCE_NOT_CONFIRMED' : null,
    sourceBefore && sourceBefore !== source ? 'ATTENDANCE_SOURCE_CHANGED' : null,
    left ? 'ATTENDANCE_LEFT_OUT' : null,
    waits.length > 0 ? 'ATTENDANCE_DIFFERENCE_NEEDS_CONSENT' : null,
    entered.overtime > 0 && minutes > 0 ? 'OVERTIME_TWICE' : null,
    entered.daysAdded > 0 && due.some(({ amount }) => amount > 0) ? 'ADDED_DAYS_MAY_REPEAT' : null,
  ].filter((code) => code !== null);
  return { minutes, lines, facts, warnings };
}

/** What the last calculation used; null = never calculated. */
function usedBy(db: PayrollDb, run: PayrollRun) {
  const facts = db.payslips.get(run.id)?.[0]?.facts.attendance;
  return run.calculated_at && facts ? { source: facts.source, version: facts.sheets[0]?.version_no ?? null } : null;
}

function stateOf(db: PayrollDb, run: PayrollRun): RunAttendance['state'] {
  const used = usedBy(db, run);
  const source = isOpen(run) ? db.attendance.source : (used?.source ?? db.attendance.source);
  const version = isOpen(run) ? (db.attendance.sheet(run)?.version_no ?? null) : (used?.version ?? null);
  if (source === 'CONFIRMED_SHEET' && version === null) return 'OPEN';
  if (used && (used.source !== source || used.version !== version)) return 'CHANGED';
  return source === 'CONFIRMED_SHEET' ? (used ? 'USED' : 'READY') : source;
}

const isOpen = (run: PayrollRun) => run.status === 'DRAFT' || run.status === 'CALCULATED';

/** As the server reads a run: a sheet confirmed or opened since makes its numbers old. */
export function markOutdated(db: PayrollDb, run: PayrollRun): void {
  const used = usedBy(db, run);
  if (run.status !== 'CALCULATED' || !used) return;
  const moved = used.source !== db.attendance.source || (used.source === 'CONFIRMED_SHEET' && used.version !== (db.attendance.sheet(run)?.version_no ?? null));
  if (moved) run.needs_recalculation = true;
}

/** The people of the run who stand on the open sheet, as the last calculation has them; undefined = the server before T-0288. */
function unconfirmedOf(db: PayrollDb, run: PayrollRun): RunAttendance['unconfirmed'] {
  if (!db.attendance.sendsWithout) return undefined;
  const slips = (db.payslips.get(run.id) ?? []).filter(({ facts }) => facts.attendance?.source === 'CONFIRMED_SHEET' && facts.attendance.sheets.some((one) => one.version_id === null));
  if (slips.length === 0) return null;
  return {
    people: slips.length,
    employees: slips.slice(0, 10).flatMap(({ employee_id }) => db.people.employees.filter(({ id }) => id === employee_id).map(ref)),
    check: `open${slips.map(({ employee_id }) => employee_id.slice(-4)).join('')}`,
    overtime_minutes: slips.reduce((sum, { facts }) => sum + facts.attendance!.overtime_minutes + facts.attendance!.overtime_waiting_minutes, 0),
  };
}

/** What the request says of them to the approver; nothing when there are none. */
export function unconfirmedFacts(db: PayrollDb, run: PayrollRun) {
  const now = unconfirmedOf(db, run);
  return now ? { attendance_unconfirmed_people: now.people, attendance_unconfirmed_sheets: 1, attendance_unconfirmed_overtime_minutes: now.overtime_minutes } : {};
}

/** The yes of a calculation is kept with the run, and a calculation without it takes it back. 409 = the people are others. */
export function acceptUnconfirmed(db: PayrollDb, run: PayrollRun, mark: string | null, calculate: () => void): Detail[] | null {
  const now = unconfirmedOf(db, run);
  if (mark !== null && now && now.check !== mark) return unconfirmedDetails({ field: 'accept_unconfirmed', code: 'CHANGED' }, now);
  db.attendance.accepted.delete(run.id);
  if (mark !== null && now) db.attendance.accepted.set(run.id, { check: mark, people: now.people, at: new Date().toISOString(), by: null });
  calculate();
  return null;
}

const unconfirmedDetails = (first: Detail, now: NonNullable<RunAttendance['unconfirmed']>): Detail[] => [
  first,
  { field: `unconfirmed_people:${now.people}`, code: first.code },
  { field: `unconfirmed_check:${now.check}`, code: first.code },
];

/** 409 of sending: the sheet is open and that was not agreed to (`accepted` = the mark), or it is not the one the run used. */
export function attendanceRefusal(db: PayrollDb, run: PayrollRun, accepted: string | null): Detail[] | null {
  const state = stateOf(db, run);
  if (db.attendance.unpaidMonth) return ['run', `days:${run.period_start}/${run.period_end}`, `unpaid_month:${db.attendance.unpaidMonth}`].map((field) => ({ field, code: 'ATTENDANCE_CHANGED' }));
  if (state === 'OPEN') {
    const now = unconfirmedOf(db, run);
    if (!now) return now === null ? null : [{ field: 'run', code: 'ATTENDANCE_NOT_CONFIRMED' }];
    const agreed = db.attendance.accepted.get(run.id)?.check;
    if (accepted === null || agreed === undefined) return unconfirmedDetails({ field: 'run', code: 'ATTENDANCE_NOT_CONFIRMED' }, now);
    return accepted === agreed && agreed === now.check ? null : unconfirmedDetails({ field: 'accept_unconfirmed', code: 'CHANGED' }, now);
  }
  return state === 'CHANGED' ? [{ field: 'run', code: 'ATTENDANCE_CHANGED' }] : null;
}

/** 409 of locking: the sheet the run used is not in force any more. What the company chose since does not matter. */
export function sheetMoved(db: PayrollDb, run: PayrollRun): boolean {
  const used = usedBy(db, run);
  return used?.source === 'CONFIRMED_SHEET' && used.version !== (db.attendance.sheet(run)?.version_no ?? null);
}

/** The mark of who may be paid twice, for what and how much; null = nobody. */
function repeatsCheck(db: PayrollDb, run: PayrollRun): string | null {
  const list = (db.payslips.get(run.id) ?? [])
    .filter(({ warnings }) => warnings.includes('OVERTIME_TWICE') || warnings.includes('ADDED_DAYS_MAY_REPEAT'))
    .map(({ employee_id, warnings, lines, facts }) => [employee_id, warnings, facts.overtime_minutes, facts.attendance, lines.filter(({ code }) => code === 'OVERTIME' || code === 'WORK_DAYS_ADDED')]);
  if (list.length === 0) return null;
  let hash = 5381;
  for (const char of JSON.stringify(list)) hash = ((hash * 33) ^ char.charCodeAt(0)) >>> 0;
  return `mark${hash.toString(16)}`;
}

/** 409 of sending unless `accepted` is the mark of the list of now. */
export function paidTwice(db: PayrollDb, run: PayrollRun, accepted: string | null): Detail[] | null {
  const mark = repeatsCheck(db, run);
  if (mark === null || mark === accepted) return null;
  const people = (db.payslips.get(run.id) ?? []).flatMap(({ employee_code, warnings }) =>
    warnings.filter((code) => code === 'OVERTIME_TWICE' || code === 'ADDED_DAYS_MAY_REPEAT').map((code) => ({ field: `employee:${employee_code}`, code })),
  );
  const first = accepted === null ? { field: 'run', code: 'MAY_PAY_TWICE' } : { field: 'accept_repeats', code: 'CHANGED' };
  return [first, { field: `repeats_check:${mark}`, code: 'REPEATS_CHECK' }, ...people];
}

/** Whom the open sheet waits for: only while the run can still be calculated. */
function waiting(db: PayrollDb, run: PayrollRun) {
  const { waitsFor, waitsForYou, remindedAt } = db.attendance;
  const people = isOpen(run) && stateOf(db, run) === 'OPEN' ? waitsFor : [];
  return { waits_for: people.slice(0, 10).map(ref), waits_for_count: people.length, waits_for_you: people.length > 0 && waitsForYou, reminded_at: people.length > 0 ? remindedAt : null };
}

/** As the server refuses a reminder: `[field, code]`; null = it is sent. */
function reminderRefusal(db: PayrollDb, run: PayrollRun): [string, string] | null {
  const { source, sheet, waitsFor, waitsForYou, remindedAt, monthOver } = db.attendance;
  if (!isOpen(run)) return ['status', 'RUN_NOT_OPEN'];
  if (source !== 'CONFIRMED_SHEET') return ['sheet', 'SHEET_NOT_USED'];
  if (sheet(run)) return ['sheet', 'SHEET_CONFIRMED'];
  if (!monthOver(run.month)) return ['month', 'NOT_OVER'];
  if (waitsFor.length <= (waitsForYou ? 1 : 0)) return ['reminder', 'NOBODY_TO_REMIND'];
  return remindedAt && todayCivilDate(undefined, new Date(remindedAt)) === todayCivilDate() ? ['reminder', 'REMINDED_RECENTLY'] : null;
}

function read(db: PayrollDb, run: PayrollRun): RunAttendance {
  const used = usedBy(db, run);
  const source = isOpen(run) ? db.attendance.source : (used?.source ?? db.attendance.source);
  const version = source === 'CONFIRMED_SHEET' ? db.attendance.sheet(run) : null;
  const slips = db.payslips.get(run.id) ?? [];
  const person = (id: string) => ref(db.people.employees.find((employee) => employee.id === id)!);
  return {
    source,
    state: stateOf(db, run),
    sheets:
      source === 'CONFIRMED_SHEET'
        ? [
            {
              legal_entity_id: run.legal_entity_id,
              status: version ? 'CONFIRMED' : 'OPEN',
              version_no: version?.version_no ?? null,
              confirmed_at: version?.confirmed_at ?? null,
              confirmed_by: version?.confirmed_by ? ref(version.confirmed_by) : null,
              without_effect: version?.without_effect ?? false,
              pay_group_id: null,
              from: run.attendance_window?.from ?? run.period_start,
              to: run.attendance_window?.to ?? run.period_end,
              left_out: null,
            },
          ]
        : [],
    overtime: slips.flatMap(({ employee_id, facts }) =>
      facts.attendance?.overtime_minutes
        ? [{ employee: person(employee_id), accepted_minutes: facts.attendance.overtime_minutes, entered_minutes: facts.overtime_minutes }]
        : [],
    ),
    ...waiting(db, run),
    ...(db.attendance.sendsWithout ? { unconfirmed: unconfirmedOf(db, run), attendance_accepted: db.attendance.accepted.get(run.id) ?? null } : {}),
    days_left_alone: db.attendance.daysLeftAlone,
    repeats_check: repeatsCheck(db, run),
    left_out: slips.filter(({ facts }) => facts.attendance?.left_out).map(({ employee_id }) => person(employee_id)),
    differences: slips.flatMap(({ employee_id, facts }) =>
      (facts.attendance?.differences ?? []).map(({ month, amount, by_hand, consent_on }) => ({ employee: person(employee_id), month, amount, ...(by_hand ? { by_hand } : {}), ...(consent_on ? { consent_on } : {}) })),
    ),
    waiting_differences: slips.flatMap(({ employee_id, facts }) =>
      (facts.attendance?.waiting ?? []).map(({ difference: { month, amount }, reason }) => ({ employee: person(employee_id), month, amount, reason })),
    ),
  };
}

export const runAttendanceHandlers = (db: PayrollDb): RequestHandler[] => [
  http.get('*/v1/payroll/runs/:runId/attendance', ({ params }) => {
    const run = db.runs.find((candidate) => candidate.id === params.runId);
    if (!run) return HttpResponse.json({ error: { code: 'NOT_FOUND', message: 'mock', request_id: null, details: [] } }, { status: 404 });
    return HttpResponse.json(read(db, run));
  }),
  http.post('*/v1/payroll/runs/:runId/attendance/remind', ({ params }) => {
    const run = db.runs.find((candidate) => candidate.id === params.runId);
    if (!run) return HttpResponse.json({ error: { code: 'NOT_FOUND', message: 'mock', request_id: null, details: [] } }, { status: 404 });
    const refused = reminderRefusal(db, run);
    if (refused) return HttpResponse.json({ error: { code: 'CONFLICT', message: 'mock', request_id: null, details: [{ field: refused[0], code: refused[1] }] } }, { status: 409 });
    db.attendance.remindedAt = new Date().toISOString();
    return HttpResponse.json({ run_id: run.id, reminded_at: db.attendance.remindedAt, recipient_count: db.attendance.waitsFor.length - (db.attendance.waitsForYou ? 1 : 0) });
  }),
];
