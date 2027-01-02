import { isMonthDay, todayCivilDate } from '@datropix/date-utils';
import { http, HttpResponse, type RequestHandler } from 'msw';
import type { BalanceYear, EmployeeBalanceYear, EmployeeBalanceYearInput, LeaveYearEndCorrectionInput, LeaveYearEndLine } from '@/modules/leave/leaveTypes';
import type { Employee } from '@/modules/people/peopleTypes';

/**
 * MSW handlers for the T-0252 S3 leave-year routes (same paths and shapes as `contracts/openapi.yaml`): an employee's
 * year (the company's, setting `leave.balance_year`, or his own), the year he is in today, and the year ends the daily
 * job wrote (newest first; the server leaves out lines of a private type outside the reader's circle, so the mock
 * never holds any). A correction of a year end is added to its line, newest first. Synthetic data only.
 */

const REQUEST_ID = '0b8e6f5c-1d2a-4c3b-9e8f-7a6b5c4d3e30';
/** Who corrects a year end in the mock. */
const MOCK_HR_MEMBERSHIP = '5d0c2a7e-4b1f-4e69-9a33-1f2e3d4c5b6a';

export interface BalanceYearDb {
  employees: Employee[];
  company: BalanceYear;
  own: Map<string, BalanceYear>;
  lines: Map<string, LeaveYearEndLine[]>;
  /** The signed-in user's employee: setting his own year answers 400 `employee_id` OWN_BALANCE_YEAR. */
  me: string | null;
  /** A one-off refusal for the next PUT (e.g. `{ status: 409, code: 'CONFLICT' }`). */
  next: { status: number; code: string; details?: Array<{ field: string; code: string }> } | null;
  /** Every PUT body, in order. */
  sent: EmployeeBalanceYearInput[];
  /** Every correction body, in order. */
  corrected: LeaveYearEndCorrectionInput[];
  today: string;
}

export function createBalanceYearDb({
  employees,
  me = null,
  today = todayCivilDate(),
  company = { kind: 'JOINING_DATE' },
}: {
  employees: Employee[];
  me?: string | null;
  today?: string;
  company?: BalanceYear;
}): BalanceYearDb {
  return { employees, company, own: new Map(), lines: new Map(), me, next: null, sent: [], corrected: [], today };
}

/** A written year end (tests and the demo): `held` and `cap` in days; what is above the cap lapses. */
export function yearEndLine(yearEnd: string, held: number, rule: LeaveYearEndLine['rule'], cap: number | null = null): LeaveYearEndLine {
  const kept = rule === 'RESET' ? 0 : rule === 'CARRY_ALL' || cap === null ? held : Math.min(held, cap);
  return {
    leave_type_code: 'ANNUAL',
    year_end: yearEnd,
    held_x100: held * 100,
    kept_x100: kept * 100,
    lapsed_x100: (held - kept) * 100,
    rule,
    cap_days: rule === 'CARRY_UP_TO' ? cap : null,
    written_at: `${yearEnd}T00:05:00Z`,
    corrections: [],
  };
}

class MockError extends Error {
  readonly status: number;
  readonly code: string;
  readonly details: Array<{ field: string; code: string }>;

  constructor(status: number, code: string, details: Array<{ field: string; code: string }> = []) {
    super(code);
    this.status = status;
    this.code = code;
    this.details = details;
  }
}

const pad = (n: number) => String(n).padStart(2, '0');
const leap = (year: number) => (year % 4 === 0 && year % 100 !== 0) || year % 400 === 0;

/** `month`-`day` of `year`; 29 February → 28 in a common year. */
function dayOf(year: number, month: number, day: number): string {
  return `${String(year).padStart(4, '0')}-${pad(month)}-${pad(month === 2 && day === 29 && !leap(year) ? 28 : day)}`;
}

/** The first day of the year `today` is in, and of the next one, under `year` (the hire date for JOINING_DATE). */
export function yearAround(year: BalanceYear, hire: string, today: string): { start: string; next: string } {
  const [month, day] =
    year.kind === 'CALENDAR' ? [1, 1] : year.kind === 'CUSTOM' ? [year.month, year.day] : [Number(hire.slice(5, 7)), Number(hire.slice(8, 10))];
  const thisYear = Number(today.slice(0, 4));
  const here = dayOf(thisYear, month, day);
  const start = here <= today ? here : dayOf(thisYear - 1, month, day);
  const next = dayOf(Number(start.slice(0, 4)) + 1, month, day);
  // Before the first anniversary the year starts on the hire date.
  return year.kind === 'JOINING_DATE' && start < hire ? { start: hire, next: dayOf(Number(hire.slice(0, 4)) + 1, month, day) } : { start, next };
}

export function createBalanceYearHandlers(db: BalanceYearDb): RequestHandler[] {
  const employee = (id: unknown) => {
    const found = db.employees.find((one) => one.id === id);
    if (!found) throw new MockError(404, 'NOT_FOUND');
    return found;
  };
  const viewOf = (person: Employee): EmployeeBalanceYear => {
    const own = db.own.get(person.id) ?? null;
    const { start, next } = yearAround(own ?? db.company, person.hire_date, db.today);
    return {
      employee_id: person.id,
      company: db.company,
      own,
      year_start: start,
      next_year_start: next,
      lines: [...(db.lines.get(person.id) ?? [])].sort((a, b) => b.year_end.localeCompare(a.year_end)),
    };
  };
  const guard = async (work: () => Response | Promise<Response>): Promise<Response> => {
    try {
      return await work();
    } catch (error) {
      if (error instanceof MockError) {
        return HttpResponse.json({ error: { code: error.code, message: error.code, request_id: REQUEST_ID, details: error.details } }, { status: error.status });
      }
      throw error;
    }
  };
  return [
    http.get('*/v1/leave/employees/:id/balance-year', ({ params }) => guard(() => HttpResponse.json(viewOf(employee(params.id))))),
    http.put('*/v1/leave/employees/:id/balance-year', ({ params, request }) =>
      guard(async () => {
        const body = (await request.json()) as EmployeeBalanceYearInput;
        db.sent.push(body);
        const forced = db.next;
        if (forced) {
          db.next = null;
          throw new MockError(forced.status, forced.code, forced.details);
        }
        const own = body.own ?? null;
        if (own?.kind === 'CUSTOM' && !isMonthDay(own)) throw new MockError(400, 'VALIDATION_FAILED', [{ field: 'own', code: 'INVALID_VALUE' }]);
        const person = employee(params.id);
        if (person.id === db.me) throw new MockError(400, 'VALIDATION_FAILED', [{ field: 'employee_id', code: 'OWN_BALANCE_YEAR' }]);
        if (own) db.own.set(person.id, own);
        else db.own.delete(person.id);
        return HttpResponse.json(viewOf(person));
      }),
    ),
    http.post('*/v1/leave/employees/:id/year-end-corrections', ({ params, request }) =>
      guard(async () => {
        const body = (await request.json()) as LeaveYearEndCorrectionInput;
        db.corrected.push(body);
        const forced = db.next;
        if (forced) {
          db.next = null;
          throw new MockError(forced.status, forced.code, forced.details);
        }
        const refuse = (field: string, code: string) => new MockError(400, 'VALIDATION_FAILED', [{ field, code }]);
        const reason = body.reason.trim();
        if ([...reason].length < 3 || [...reason].length > 300) throw refuse('reason', 'INVALID_VALUE');
        const person = employee(params.id);
        if (person.id === db.me) throw refuse('employee_id', 'OWN_BALANCE_YEAR');
        const lines = db.lines.get(person.id) ?? [];
        const line = lines.find((one) => one.leave_type_code === body.leave_type_code && one.year_end === body.year_end);
        if (!line) throw refuse('year_end', 'NOT_FOUND');
        if (body.lapsed_x100 < 0 || body.lapsed_x100 > Math.max(0, line.held_x100)) throw refuse('lapsed_x100', 'OUT_OF_RANGE');
        const correction = {
          lapsed_x100: body.lapsed_x100,
          kept_x100: line.held_x100 - body.lapsed_x100,
          reason,
          corrected_by_membership_id: MOCK_HR_MEMBERSHIP,
          leave_request_id: null,
          corrected_at: `${db.today}T09:00:00Z`,
        };
        db.lines.set(
          person.id,
          lines.map((one) => (one === line ? { ...one, corrections: [correction, ...one.corrections] } : one)),
        );
        return HttpResponse.json(viewOf(person));
      }),
    ),
  ];
}
