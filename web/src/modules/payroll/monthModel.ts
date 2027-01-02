import type { Schemas } from '@datropix/api-client';
import { PERMISSION, type Permissions } from '@/lib/permissions';
import { APPROVALS_PATHS } from '@/modules/approvals/paths';
import { LOANS_PATHS } from '@/modules/loans/paths';
import { PEOPLE_PATHS } from '@/modules/people/paths';
import { TIME_PATHS } from '@/modules/time/paths';
import { PAYROLL_PATHS } from './paths';
import { runSheetPath } from './sheetLinks';

// The payroll month before and around its run (T-0202): where each reason is repaired, what comes next.

export type MonthCheck = Schemas['PayrollMonthCheck'];
export type MonthState = Schemas['PayrollMonthState'];
export type MonthStep = Schemas['PayrollMonthStep'];
export type CheckPerson = Schemas['PayrollCheckPerson'];
export type CheckReason = Schemas['PayrollCheckReason'];

/** Every reason with its own words. Another code (a newer server) gets a general sentence, never the code. */
export const REASON_CODES = [
  'NO_CONTRACT',
  'CONTRACT_ENDED',
  'CONSENT_MISSING',
  'CONTRACT_ENDS_IN_MONTH',
  'NO_IBAN',
  'NO_ID_NUMBER',
  'NET_NEGATIVE',
  'NET_ZERO',
  'LEAVE_WAITING',
  'CORRECTION_WAITING',
  'LOAN_NOT_PAID_OUT',
  'LOAN_CHANGE_WAITING',
  'ATTENDANCE_NOT_PRICED',
  'ATTENDANCE_LEFT_OUT',
  'ATTENDANCE_DAYS_NOT_COUNTED',
  'ATTENDANCE_OVER_SALARY',
  'OVERTIME_TWICE',
  'ADDED_DAYS_MAY_REPEAT',
  'ATTENDANCE_DIFFERENCE_NOT_PAID',
  'ATTENDANCE_DIFFERENCE_NEEDS_CONSENT',
  'PENALTIES_OVER_MONTHLY_CAP',
  'DEDUCTIONS_OVER_HALF_WAGE',
  'MANUAL_DEDUCTIONS_OVER_HALF_WAGE',
  'DEDUCTED_DAYS_MAY_REPEAT',
  'UNPAID_DAYS_OVER_EMPLOYMENT',
] as const;
export const reasonKey = (code: string): string => ((REASON_CODES as readonly string[]).includes(code) ? code : 'OTHER');

/** The notes about the whole month that have words. */
const MONTH_NOTES = ['ATTENDANCE_PARTIAL', 'NO_ATTENDANCE_RECORDED', 'ATTENDANCE_NOT_CONFIRMED', 'ATTENDANCE_SOURCE_CHANGED'];
export const isMonthNote = (code: string): boolean => MONTH_NOTES.includes(code);

/** Where a button leads, and the key of its words (`payMonth.fix.*`). */
export interface Fix {
  href: string;
  label: string;
}

type Checked = Pick<MonthCheck, 'month' | 'run_id' | 'run_status'>;

/** The exact place to repair a reason; null when this user is known to have no way in. */
export function fixOf(person: CheckPerson, reason: CheckReason, check: Checked, { can }: Permissions): Fix | null {
  const id = person.employee.id;
  if (reason.approval_request_id) {
    return can(PERMISSION.approvalsRead) ? { href: APPROVALS_PATHS.request(reason.approval_request_id), label: 'request' } : null;
  }
  const file = can(PERMISSION.employeeRead);
  const change = file && can(PERMISSION.employeeWrite);
  switch (reason.place) {
    case 'CONTRACT':
      return file ? { href: PEOPLE_PATHS.employeeContract(id), label: 'contract' } : null;
    case 'BANK_ACCOUNT':
      return change ? { href: PEOPLE_PATHS.editEmployee(id, 'iban'), label: 'iban' } : null;
    case 'IDENTITY':
      return change ? { href: PEOPLE_PATHS.editEmployee(id, 'id_number'), label: 'identity' } : null;
    case 'LOAN':
      return reason.record_id && can(PERMISSION.loansRead) ? { href: LOANS_PATHS.loan(reason.record_id), label: 'loan' } : null;
    case 'LEAVE_REQUEST':
    case 'ATTENDANCE_CORRECTION':
    case 'ATTENDANCE':
      return can(PERMISSION.timeAttendanceRead) ? { href: TIME_PATHS.employeeMonth(id, check.month), label: 'attendance' } : null;
    case 'RUN':
      // Without a run there are no entries: what he is paid comes from his file.
      if (!check.run_id) return file ? { href: PEOPLE_PATHS.employeePay(id), label: 'pay' } : null;
      // In an open run his row is the place to repair; after that the payslip says why.
      return isSent(check)
        ? { href: PAYROLL_PATHS.payslip(check.run_id, id), label: 'payslip' }
        : { href: PAYROLL_PATHS.run(check.run_id), label: 'run' };
    default:
      return null;
  }
}

/** The run was sent: the check reads its payslips, and nothing in it can be changed. */
export const isSent = ({ run_status: status }: Pick<MonthCheck, 'run_status'>): boolean =>
  status !== null && status !== 'DRAFT' && status !== 'CALCULATED';

// --- the list ----------------------------------------------------------------------------------------

/** "Everything that waits for a decision": one choice for three codes. */
export const WAITING = 'WAITING';
const isWaiting = ({ code }: CheckReason) => code === 'LEAVE_WAITING' || code === 'CORRECTION_WAITING' || code === 'LOAN_CHANGE_WAITING';

const hasReason = (person: CheckPerson, wanted: string): boolean =>
  person.reasons.some((reason) => (wanted === WAITING ? isWaiting(reason) : reasonKey(reason.code) === wanted));

const stops = (person: CheckPerson) => person.reasons.some((reason) => reason.effect === 'STOPS');

/** The run of the month cannot be sent before he is repaired (T-0229). */
export const blocks = (person: CheckPerson) => person.reasons.some((reason) => reason.blocks_sending);

/** Who stops the whole run, then who is not paid, then who is paid but maybe not rightly; `wanted` '' = every reason. */
export function groupsOf(items: readonly CheckPerson[], wanted: string): { blocking: CheckPerson[]; stopped: CheckPerson[]; changed: CheckPerson[] } {
  const shown = wanted ? items.filter((person) => hasReason(person, wanted)) : items;
  const rest = shown.filter((person) => !blocks(person));
  return { blocking: shown.filter(blocks), stopped: rest.filter(stops), changed: rest.filter((person) => !stops(person)) };
}

/** The reasons that occur, with how many people have each; what stops a salary first. */
export function reasonChoices(items: readonly CheckPerson[]): Array<{ value: string; count: number }> {
  const all = items.flatMap((person) => person.reasons);
  const ordered = [...all.filter(({ effect }) => effect === 'STOPS'), ...all.filter(({ effect }) => effect !== 'STOPS')];
  const values = [...new Set(ordered.map(({ code }) => reasonKey(code)))];
  if (all.some(isWaiting)) values.push(WAITING);
  return values.map((value) => ({ value, count: items.filter((person) => hasReason(person, value)).length }));
}

// --- the next step -----------------------------------------------------------------------------------

/** A step as it is shown. `APART`: the pay of this company does not depend on it. */
export type ShownStep = Omit<MonthStep, 'state'> & { state: MonthStep['state'] | 'APART' };
export type ShownMonth = Omit<MonthState, 'steps'> & { steps: ShownStep[] };

/**
 * A company that pays from live attendance, or without any, has no sheet to confirm (T-0230): the server then
 * says that the step is not `required`. Waiting requests still change the pay, so that step stays as it is.
 */
export function shownMonth(state: MonthState): ShownMonth {
  const apart = state.steps.find(({ step, state: at, required }) => step === 'ATTENDANCE' && !required && (at === 'NOW' || at === 'LATER'));
  if (!apart) return state;
  const steps = state.steps.map((step): ShownStep => (step === apart ? { ...step, state: 'APART' } : step));
  if (apart.state !== 'NOW') return { ...state, steps };
  const next = steps.find((step) => step.state === 'LATER') ?? null;
  return { ...state, next_step: next?.step ?? null, steps: steps.map((step) => (step === next ? { ...step, state: 'NOW' } : step)) };
}

/** Where the one main action leads. `list` = the requests stand in the list of this page. */
export type NextAction = Fix | { label: 'list' } | null;

export function nextAction(state: ShownMonth, { can }: Permissions): NextAction {
  const { run, legal_entity_id: entity, month } = state;
  const openRun = run ? { href: PAYROLL_PATHS.run(run.id), label: 'openRun' } : null;
  const step = state.steps.find(({ step: code }) => code === state.next_step);
  switch (step?.step) {
    case 'ATTENDANCE':
      return can(PERMISSION.timeAttendanceRead) ? { href: run ? runSheetPath(run) : TIME_PATHS.sheet(entity, month), label: 'sheet' } : null;
    case 'REQUESTS':
      return step.waits_for_you ? { href: APPROVALS_PATHS.inbox, label: 'inbox' } : { label: 'list' };
    case 'CALCULATE':
      if (run) return openRun;
      return can(PERMISSION.payrollRunManage) ? { href: PAYROLL_PATHS.newRun(entity, month), label: 'newRun' } : null;
    case 'APPROVE':
      return step.waits_for_you && run?.approval_request_id ? { href: APPROVALS_PATHS.request(run.approval_request_id), label: 'request' } : openRun;
    default:
      return openRun;
  }
}

/** The sentence about the next step (`payMonth.now.*`). */
export function nextKey({ next_step: next, run }: ShownMonth): string {
  if (!next) return 'LOCKED';
  if (next !== 'CALCULATE') return next;
  if (!run) return 'CREATE';
  return run.status === 'DRAFT' ? 'CALCULATE' : 'RECALCULATE';
}
