import type { TFunction } from 'i18next';
import { toLatinDigits } from '@/lib/digits';
import { readUnits } from '@/lib/numbers';
import { nameProblem } from './entryName';
import type { CarriedLine, CarryReason, ComparisonItem, EntryKind, EntryPaymentWay, PayLine, PayrollRun, Payslip, RunColumn, RunComparison, RunEntryInput, RunStatus } from './payrollTypes';

/** Halalas per riyal. Money never becomes a floating-point number on this side either. */
export const HALALAS_PER_SAR = 100;

/**
 * Halalas → "12,345.67" (always 2 decimals, Western digits, thousands grouped). Integer
 * arithmetic only: riyals and halalas are split before any formatting. `signed` prefixes "+".
 */
export function formatSar(halalas: number, { signed = false }: { signed?: boolean } = {}): string {
  const negative = halalas < 0;
  const abs = Math.abs(Math.trunc(halalas));
  const riyals = Math.floor(abs / HALALAS_PER_SAR);
  const cents = abs % HALALAS_PER_SAR;
  const grouped = riyals.toString().replace(/\B(?=(\d{3})+(?!\d))/g, ',');
  const sign = negative ? '-' : signed && abs > 0 ? '+' : '';
  return `${sign}${grouped}.${cents.toString().padStart(2, '0')}`;
}

/**
 * A typed amount in riyals ("1,250.5", "١٢٥٠٫٥٠", "1250") → halalas, or null when it is not a
 * positive amount with at most 2 decimals (≤ 10 million SAR).
 */
export function parseSar(input: string): number | null {
  const halalas = readUnits(input, { decimals: 2, digits: 8, money: true });
  return halalas !== null && halalas > 0 && halalas <= 1_000_000_000 ? halalas : null;
}

/** Halalas → the riyal text a form starts with ("1250.50"). */
export function sarInputValue(halalas: number): string {
  return `${Math.floor(halalas / HALALAS_PER_SAR)}.${(halalas % HALALAS_PER_SAR).toString().padStart(2, '0')}`;
}

/** "H:MM" or whole hours ("2", "2:30", "١:١٥") → minutes, or null (1 min … 200 h). */
export function parseOvertime(input: string): number | null {
  const text = toLatinDigits(input).trim();
  const match = /^(\d{1,3})(?::([0-5]\d))?$/.exec(text);
  if (!match) return null;
  const minutes = Number(match[1]) * 60 + Number(match[2] ?? 0);
  return minutes > 0 && minutes <= 200 * 60 ? minutes : null;
}

/** Whole work days, 1–31 (contract T-0198d). */
export function parseDays(input: string): number | null {
  const text = toLatinDigits(input).trim();
  const days = /^\d{1,2}$/.test(text) ? Number(text) : 0;
  return days >= 1 && days <= 31 ? days : null;
}

/** Minutes → "H:MM". */
export function formatHours(minutes: number): string {
  return `${Math.floor(minutes / 60)}:${(minutes % 60).toString().padStart(2, '0')}`;
}

// --- the run table: payslip lines in the columns the payroll team reads ----------------------------

export interface PayslipColumns {
  basic: number;
  /** Housing, other, recurring components and one-off additions. */
  allowances: number;
  overtime: number;
  /** Absence, late, unpaid leave, sick days below full pay and one-off deductions (GOSI is its own column). */
  deductions: number;
  gosi: number;
  /** Employer share — shown on the payslip, not paid to the employee. */
  employerGosi: number;
  gross: number;
  net: number;
}

export function payslipColumns(payslip: Pick<Payslip, 'lines' | 'gross_amount' | 'net_amount'>): PayslipColumns {
  const out: PayslipColumns = {
    basic: 0,
    allowances: 0,
    overtime: 0,
    deductions: 0,
    gosi: 0,
    employerGosi: 0,
    gross: payslip.gross_amount,
    net: payslip.net_amount,
  };
  for (const line of payslip.lines) {
    const group = itemGroupOf(line);
    if (group) out[group] += line.amount;
    else if (line.kind === 'EMPLOYER') out.employerGosi += line.amount;
    else if (line.kind === 'DEDUCTION') out.gosi += line.amount;
    else if (isBasicPay(line)) out.basic += line.amount;
    else out.overtime += line.amount;
  }
  return out;
}

/** The two total columns of the run table that open into one column per item (T-0180). */
export type ItemGroup = 'allowances' | 'deductions';

/** The basic pay: also its days of annual leave, what a joiner is not paid of it, and what the days before a salary change move, where the run shows them apart. Every other fixed item is an allowance. */
const BASIC_PAY: ReadonlySet<string> = new Set(['BASIC', 'PAID_LEAVE_BASIC', 'JOINER_DIFFERENCE_BASIC', 'SALARY_CHANGE_BASIC']);
export const isBasicPay = (line: Pick<PayLine, 'code'> & Partial<Pick<PayLine, 'of_code'>> & Parted): boolean => line.of_code === 'BASIC' || partOf(line) === 'BASIC' || BASIC_PAY.has(line.code);

/** A line of a payslip, or a column of the run: one code may have a column for the basic salary and one for the allowances of earlier months (T-0278). */
export type Parted = Partial<Pick<PayLine, 'column_part'>> & Partial<Pick<RunColumn, 'part'>>;
export const partOf = ({ column_part, part }: Parted): RunColumn['part'] => column_part ?? part ?? null;

/** Shown apart, the days of annual leave and those before a salary change are still that pay (`changed_codes` in payslips.rs): a month of leave is no cut of it. */
const SAME_PAY: ReadonlySet<string> = new Set(['PAID_LEAVE_BASIC', 'PAID_LEAVE_ALLOWANCE', 'SALARY_CHANGE_BASIC', 'SALARY_CHANGE_ALLOWANCE']);
export const comparedCode = ({ code, of_code }: Pick<PayLine, 'code' | 'of_code'>): string => (SAME_PAY.has(code) && of_code) || code;

export const isSalaryChange = ({ code }: Pick<PayLine, 'code'>): boolean => code === 'SALARY_CHANGE_BASIC' || code === 'SALARY_CHANGE_ALLOWANCE';
const isCounted = ({ code, kind, unit }: Pick<PayLine, 'code' | 'kind' | 'unit'>) => code === 'OVERTIME' || code === 'WORK_DAYS_ADDED' || (kind === 'DEDUCTION' && unit !== null);
/** The pay changed inside the month, and one of these lines is of days or hours that are priced by it: then `changeNote` says how, as the PDF (`change_note` in payslip_pdf.rs). */
export const pricedAfterChange = (all: readonly PayLine[], of: readonly PayLine[] = all): boolean => all.some(isSalaryChange) && of.some(isCounted);

/** The total column a line is counted in, or null when the line has a column of its own. */
export function itemGroupOf(line: Pick<PayLine, 'code' | 'kind'> & Parted): ItemGroup | null {
  if (line.kind === 'DEDUCTION') return line.code === 'GOSI_EMPLOYEE' ? null : 'deductions';
  return line.kind === 'EARNING' && !isBasicPay(line) && line.code !== 'OVERTIME' ? 'allowances' : null;
}

/** Two codes may carry one name and one code may be paid and deducted: only both together are one item. */
export function itemKey(line: Pick<PayLine, 'code' | 'kind'> & Parted): string {
  const part = partOf(line);
  return `${line.kind}:${line.code}${part ? `/${part}` : ''}`;
}
/** The code in the key of an item. */
export const codeOfKey = (key: string): string => key.slice(key.indexOf(':') + 1).split('/')[0]!;

export type RunItem = Pick<PayLine, 'code' | 'kind' | 'name_ar' | 'name_en' | 'column_part'>;

/**
 * The items that occur in the payslips, per total column, in the order of the run's `columns`. They
 * are read from the payslips on screen, so the columns always add up to the total beside them.
 */
export function itemColumns(
  payslips: ReadonlyArray<Pick<Payslip, 'lines'>>,
  order: ReadonlyArray<Pick<RunColumn, 'code' | 'kind'> & Parted>,
): Record<ItemGroup, RunItem[]> {
  const sorted = runItems(payslips, order);
  return {
    allowances: sorted.filter((item) => itemGroupOf(item) === 'allowances'),
    deductions: sorted.filter((item) => itemGroupOf(item) === 'deductions'),
  };
}

/** One item over several lines: with their name when all of them have the same, otherwise with the name of its code. */
export const withName = <L extends NamedLine>(item: L, line: NamedLine): L => {
  const one = item.name_ar === line.name_ar ? item : { ...item, name_ar: null, name_en: null };
  // The days before joining of several allowances are not those of the first one.
  return one.of_code === line.of_code ? one : { ...one, of_code: null };
};
type NamedLine = Pick<PayLine, 'name_ar' | 'name_en' | 'of_code'>;

/** Every item that occurs in the payslips, each once, in the order of the run's `columns` (the others after them). */
export function runItems(
  payslips: ReadonlyArray<Pick<Payslip, 'lines'>>,
  order: ReadonlyArray<Pick<RunColumn, 'code' | 'kind'> & Parted>,
): RunItem[] {
  const items = new Map<string, RunItem>();
  for (const line of payslips.flatMap((payslip) => payslip.lines)) {
    const item = items.get(itemKey(line));
    items.set(itemKey(line), item ? withName(item, line) : line);
  }
  const place = new Map(order.map((column, index) => [itemKey(column), index]));
  return [...items.entries()]
    .sort(([a], [b]) => (place.get(a) ?? order.length) - (place.get(b) ?? order.length))
    .map(([, item]) => item);
}

/** One payslip's amount per {@link itemKey} (sick pay comes in several lines of one code). */
export function itemAmounts(payslip: Pick<Payslip, 'lines'>): Map<string, number> {
  const out = new Map<string, number>();
  for (const line of payslip.lines) out.set(itemKey(line), (out.get(itemKey(line)) ?? 0) + line.amount);
  return out;
}

/** The second of two equal labels becomes «name (2)», so two columns are never read as one. */
export function distinctLabels(labels: readonly string[]): string[] {
  const seen = new Map<string, number>();
  return labels.map((label) => {
    const n = (seen.get(label) ?? 0) + 1;
    seen.set(label, n);
    return n === 1 ? label : `${label} (${n})`;
  });
}

/** Codes with their own label; any other code (a recurring component or a one-off entry) is shown as is. */
export const KNOWN_LINE_CODES = [
  'BASIC',
  'HOUSING',
  'OTHER',
  'OVERTIME',
  'ABSENCE',
  'UNPAID_LEAVE',
  'SICK_LEAVE_REDUCED',
  'LATE',
  'EARLY_LEAVE',
  'SHORT_HOURS',
  'MISSING_PUNCH',
  'GOSI_EMPLOYEE',
  'GOSI_EMPLOYER',
  'ADDITION',
  'DEDUCTION',
  'WORK_DAYS_ADDED',
  'WORK_DAYS_DEDUCTED',
] as const;

/**
 * The listed types of a one-off addition / deduction (T-0167); beside them HR may write any name
 * (T-0180, `entryName.ts`). A short fixed list, each a stable code the
 * server stores and a name in `payroll:line.<code>`. The PDF prints the same names (backend
 * `payslip_pdf.rs` ENTRY_LABELS). The last type of each kind is "other": it needs the note.
 * ADVANCE_RECOVERY is the loans crate's own code: a manual one reads the same on the payslip.
 */
export const ENTRY_TYPES = {
  ADDITION: [
    'BONUS',
    'COMMISSION',
    'ADD_READY_SPECIAL_ALLOWANCE',
    'ADD_READY_SALES_INCENTIVE',
    'ADD_READY_PERFORMANCE',
    'ADD_READY_KPI',
    'ADD_READY_RETENTION',
    'ADD_READY_RAMADAN',
    'ADD_READY_EID',
    'ADD_READY_TRIP_EXPENSES',
    'ADD_READY_BUSINESS_TRIP',
    'ADD_READY_FLIGHT_TICKET',
    'ADD_READY_EXPENSE_CLAIM',
    'ALLOWANCE_DIFFERENCE',
    'PRIOR_UNDERPAYMENT',
    'OTHER_ADDITION',
  ],
  DEDUCTION: ['ADVANCE_RECOVERY', 'DAMAGE_OR_LOSS', 'TRAFFIC_FINE', 'PHONE_BILL', 'PRIOR_OVERPAYMENT', 'DED_READY_PENALTY', 'DED_READY_ADJUSTMENT', 'OTHER_DEDUCTION'],
} as const;

/** The code the server gives an addition / deduction sent without one (backend `runs.rs`). */
export const OTHER_ENTRY_CODE = { ADDITION: 'OTHER_ADDITION', DEDUCTION: 'OTHER_DEDUCTION' } as const;

/**
 * Lines the loans, discipline and custody modules and the corrections of earlier payslips add, what the days before joining take off, the days of annual leave,
 * plus TRANSPORT (named on the PDF too).
 * Not reserved for company components (unchanged rule; see T-0116 t167-2).
 */
const MODULE_LINE_CODES = [
  'JOINER_DIFFERENCE_BASIC',
  'JOINER_DIFFERENCE_ALLOWANCE',
  'PAID_LEAVE_BASIC',
  'PAID_LEAVE_ALLOWANCE',
  'SALARY_CHANGE_BASIC',
  'SALARY_CHANGE_ALLOWANCE',
  'LOAN_INSTALLMENT',
  'SALARY_ADVANCE',
  'ADVANCE_RECOVERY',
  'LOAN_PAYOUT',
  'DISCIPLINARY_DEDUCTION',
  'SUSPENSION_UNPAID',
  'DISCIPLINARY_REFUND',
  'CUSTODY_DAMAGE',
  'CORRECTION_ADDED',
  'CORRECTION_DEDUCTED',
  'EARLIER_MONTH_PAY',
  'SALARY_HELD',
  'TRANSPORT',
] as const;

/** Every code with a name in `payroll:line.*`: THE one list for the entries table, the run and the payslip. */
const NAMED_LINE_CODES: ReadonlySet<string> = new Set<string>([
  ...KNOWN_LINE_CODES,
  ...MODULE_LINE_CODES,
  ...ENTRY_TYPES.ADDITION,
  ...ENTRY_TYPES.DEDUCTION,
]);

export function isKnownLineCode(code: string): boolean {
  return NAMED_LINE_CODES.has(code);
}

/** A line the system writes: the company has no name of its own for it (server: `payslip_pdf::SYSTEM_LABELS`). */
export function isSystemLine(code: string): boolean {
  const typed = [...ENTRY_TYPES.ADDITION, ...ENTRY_TYPES.DEDUCTION].some((type) => type === code && type !== 'ADVANCE_RECOVERY');
  return isKnownLineCode(code) && !typed && code !== 'TRANSPORT';
}

/** An unknown (older, free) code made readable: `BONUS_Q4` → `BONUS Q4`. */
export function readableCode(code: string): string {
  return code.replace(/_+/g, ' ').trim() || code;
}

export function isOtherEntryCode(code: string): boolean {
  return code === OTHER_ENTRY_CODE.ADDITION || code === OTHER_ENTRY_CODE.DEDUCTION;
}

/**
 * What a payslip carries to next month because of the legal caps (T-0125): Art. 70 (penalties ≤ 5
 * days' wage a month) and Art. 93 (deductions ≤ half the wage). Old payslips have no list → empty.
 */
export function carriedOf(payslip: Pick<Payslip, 'facts'>): CarriedLine[] {
  return (payslip.facts.carried_forward ?? []).filter((line) => line.amount > 0);
}

/** The carried amount in halalas. */
export function carriedTotal(lines: readonly CarriedLine[]): number {
  return lines.reduce((total, line) => total + line.amount, 0);
}

/** A charge he may object to without a last day: he was not told of it yet (T-0154), which needs words of its own. */
export type CarryWhy = CarryReason | 'NOT_TOLD';
export const carryWhy = (line: CarriedLine): CarryWhy => (line.reason === 'OBJECTION_WINDOW' && !line.until ? 'NOT_TOLD' : line.reason);

/** The distinct reasons behind the carried lines, in a stable order: the legal caps first. */
export function carryReasons(lines: readonly CarriedLine[]): CarryWhy[] {
  const order: CarryWhy[] = ['ART_70_MONTHLY_PENALTY_CAP', 'ART_91_MONTHLY_DAMAGE_CAP', 'ART_93_HALF_WAGE_CAP', 'CONSENT_MISSING', 'NOT_TOLD', 'OBJECTION_WINDOW', 'OBJECTION_PENDING', 'NO_CONTRACT'];
  return order.filter((reason) => lines.some((line) => carryWhy(line) === reason));
}

/** What attendance counted for an employee but changed no pay (T-0169, T-0149): minutes, and days with a missing punch. */
export interface NotPriced {
  early: number;
  short: number;
  missing: number;
  overtime: number;
}

/**
 * The counts behind the ATTENDANCE_NOT_PRICED warning (0 on payslips calculated before T-0169). A payslip with
 * `facts.attendance` names them itself: the others were deducted, or the company chose to deduct nothing.
 */
export function notPricedOf(payslip: Pick<Payslip, 'facts'>): NotPriced {
  const { early_leave_minutes: early = 0, short_minutes: short = 0, missing_punch_days: missing = 0, attendance } = payslip.facts;
  if (!attendance) return { early, short, missing, overtime: 0 };
  const named = (what: (typeof attendance.not_priced)[number], counted: number) => (attendance.not_priced.includes(what) ? counted : 0);
  return {
    early: named('EARLY_LEAVE', early),
    short: named('SHORT_HOURS', short),
    missing: named('MISSING_PUNCH', missing),
    overtime: named('OVERTIME', attendance.overtime_waiting_minutes),
  };
}

/** "Early leave: 120 min · Overtime not paid: 2:00 h": only what is there. */
export function notPricedText(t: TFunction, { early, short, missing, overtime }: NotPriced): string {
  return [
    early > 0 ? t('notPriced.EARLY_LEAVE', { n: early }) : null,
    short > 0 ? t('notPriced.SHORT_HOURS', { n: short }) : null,
    missing > 0 ? t('notPriced.MISSING_PUNCH', { n: missing }) : null,
    overtime > 0 ? t('notPriced.OVERTIME', { n: formatHours(overtime) }) : null,
  ]
    .filter(Boolean)
    .join(' · ');
}

/** Said once the run is sent or locked: the same without what to do before that. */
const SAID_CLOSED: ReadonlySet<string> = new Set([
  'ATTENDANCE_NOT_PRICED',
  'NO_ATTENDANCE_RECORDED',
  'ATTENDANCE_PARTIAL',
  'ATTENDANCE_NOT_CONFIRMED',
  'ATTENDANCE_SOURCE_CHANGED',
  'OVERTIME_TWICE',
  'NET_NEGATIVE',
  'MANUAL_DEDUCTIONS_OVER_HALF_WAGE',
  'ATTENDANCE_DIFFERENCE_NEEDS_CONSENT',
  'LOAN_PAYOUT_WAITS',
  'JOINED_IN_CLOSED_MONTH',
  'FORMULA_STOPPED',
]);
export const warningKey = (code: string, open: boolean): string => `${!open && SAID_CLOSED.has(code) ? 'warningClosed' : 'warning'}.${code}`;

/** A warning of a payslip in words; an unknown code is shown as it is, never dropped. `open` = the run can still be changed. */
export function warningText(t: TFunction, payslip: Pick<Payslip, 'facts'>, code: string, open: boolean): string {
  return t(warningKey(code, open), { defaultValue: code, items: code === 'ATTENDANCE_NOT_PRICED' ? notPricedText(t, notPricedOf(payslip)) : '' });
}

/** The run's totals over the payslips with that warning, or null when there is none. */
export function notPricedInRun(payslips: ReadonlyArray<Pick<Payslip, 'facts' | 'warnings'>>): (NotPriced & { employees: number }) | null {
  const flagged = payslips.filter((payslip) => payslip.warnings.includes('ATTENDANCE_NOT_PRICED'));
  if (flagged.length === 0) return null;
  const total = { employees: flagged.length, early: 0, short: 0, missing: 0, overtime: 0 };
  for (const payslip of flagged) {
    const counts = notPricedOf(payslip);
    total.early += counts.early;
    total.short += counts.short;
    total.missing += counts.missing;
    total.overtime += counts.overtime;
  }
  return total;
}

export function linesOfKind(lines: readonly PayLine[], kind: PayLine['kind']): PayLine[] {
  return lines.filter((line) => line.kind === kind);
}

// --- status → what the user can do -----------------------------------------------------------------

export type RunAction = 'calculate' | 'review' | 'lock' | 'wps' | 'entries' | 'handover' | 'payments';

/** The actions a run offers in its status (the server re-checks every one). */
export function actionsFor(status: RunStatus): RunAction[] {
  switch (status) {
    case 'DRAFT':
      return ['calculate', 'entries'];
    case 'CALCULATED':
      return ['calculate', 'review', 'entries'];
    case 'REVIEWED':
      return [];
    case 'APPROVED':
      // No bank file before the lock: the amounts may still change (T-0150).
      return ['lock', 'handover'];
    case 'LOCKED':
      return ['payments', 'handover', 'wps'];
    case 'SKIPPED':
      // T-0244 S5: nothing until the skip is taken back (the screen for it is claude-web's).
      return [];
  }
}

// --- comparison with the previous month ------------------------------------------------------------

/**
 * The people to compare with last month. Nothing without a run there, and nothing when that run was never calculated:
 * the server then marks everybody as new (it also names those who are only in the month before).
 */
export function comparedItems(comparison: Pick<RunComparison, 'previous_run_id' | 'items'> | null): ComparisonItem[] | undefined {
  if (!comparison?.previous_run_id || comparison.items.every((item) => item.change === 'NEW')) return undefined;
  return comparison.items;
}

export function comparisonByEmployee(items: readonly ComparisonItem[] | undefined): Map<string, ComparisonItem> {
  return new Map((items ?? []).map((item) => [item.employee_id, item]));
}

/** True when the employee's pay differs from last month (new, changed, or a net difference). */
export function isChanged(item: ComparisonItem | undefined): boolean {
  return !!item && (item.change === 'NEW' || item.change === 'CHANGED' || item.net_difference !== 0);
}

// --- one-off entries -----------------------------------------------------------------------------

export interface EntryValues {
  employee_id: string;
  kind: EntryKind;
  /** The code of the offered name that was picked; '' while the name is only typed. */
  code: string;
  /** The name as it stands in the field. */
  name: string;
  /** Only asked for a new Arabic name, and optional. */
  name_en: string;
  /** An addition or a deduction is an amount with a name, or a number of work days. */
  unit: 'AMOUNT' | 'DAYS';
  amount: string;
  days: string;
  hours: string;
  note: string;
  /** Why it is entered or changed, for HR only (T-0278 S3). */
  reason: string;
  /** Only asked for money overpaid in an earlier month (T-0229); '' = not recorded yet. */
  consent_on: string;
  /** How an addition is paid (T-0280 S3f); null = nobody chose, so the default of the item. */
  way: EntryPaymentWay | null;
}

/** "Overpaid in an earlier month": taking it back needs the employee's written consent. */
export const PRIOR_OVERPAYMENT = 'PRIOR_OVERPAYMENT';

export const EMPTY_ENTRY: EntryValues = { employee_id: '', kind: 'ADDITION', code: '', name: '', name_en: '', unit: 'AMOUNT', amount: '', days: '', hours: '', note: '', reason: '', consent_on: '', way: null };

/** 3 to 300 characters say why an amount is added, changed or deleted; the server asks the same. An i18n key, or null. */
export function reasonError(reason: string, of: 'add' | 'edit' | 'delete'): string | null {
  const length = [...reason.trim()].length;
  if (length === 0) return `reason.error.${of}`;
  return length < 3 || length > 300 ? 'reason.error.length' : null;
}

export type EntryErrors = Partial<Record<keyof EntryValues, string>>;

/**
 * Client checks (the server repeats them); errors are i18n keys in the `payroll` namespace. An
 * addition / deduction needs a name: an offered one goes by its code, a typed one as it is (the server
 * finds its spelling variants). "Other" needs the note (it says what it is).
 */
export function validateEntry(values: EntryValues): { errors: EntryErrors; body?: RunEntryInput } {
  const errors: EntryErrors = {};
  if (!values.employee_id) errors.employee_id = 'form.required';
  const note = values.note.trim();
  if (note.length > 200) errors.note = 'form.tooLong';
  let amount: number | null = null;
  let minutes: number | null = null;
  let code: string | null = null;
  let free: Pick<RunEntryInput, 'name_ar' | 'name_en'> = {};
  if (values.kind === 'OVERTIME') {
    minutes = parseOvertime(values.hours);
    if (minutes === null) errors.hours = values.hours.trim() ? 'entries.error.hours' : 'form.required';
  } else if (values.unit === 'DAYS') {
    const days = parseDays(values.days);
    if (days === null) errors.days = values.days.trim() ? 'entries.error.days' : 'form.required';
    if (!note && !errors.note) errors.note = 'entries.error.daysNote';
    if (Object.keys(errors).length > 0) return { errors };
    // No amount, code or name beside the days: the server refuses them.
    return { errors, body: { employee_id: values.employee_id, kind: values.kind, days, note } };
  } else {
    code = values.code || null;
    if (!code) {
      const problem = nameProblem(values.name);
      if (problem) errors.name = problem;
      const english = values.name_en.trim();
      const englishProblem = english ? nameProblem(english) : null;
      if (englishProblem) errors.name_en = englishProblem;
      free = { name_ar: values.name.trim(), name_en: english || null };
    } else if (isOtherEntryCode(code) && !note && !errors.note) errors.note = 'entries.error.otherNote';
    amount = parseSar(values.amount);
    if (amount === null) errors.amount = values.amount.trim() ? 'form.amount' : 'form.required';
  }
  if (Object.keys(errors).length > 0) return { errors };
  return {
    errors,
    body: {
      employee_id: values.employee_id,
      kind: values.kind,
      code,
      ...free,
      amount,
      overtime_minutes: minutes,
      note: note || null,
      ...(values.kind !== 'DEDUCTION' && values.way ? { payment_way: values.way } : {}),
      ...(code === PRIOR_OVERPAYMENT && values.consent_on ? { consent_on: values.consent_on } : {}),
    },
  };
}

// --- recurring pay components --------------------------------------------------------------------

export interface ComponentValues {
  name_ar: string;
  name_en: string;
  amount: string;
  effective_from: string;
  effective_to: string;
}

export type ComponentErrors = Partial<Record<keyof ComponentValues, string>>;

const CIVIL_DATE = /^\d{4}-\d{2}-\d{2}$/;

export function validateComponent(values: ComponentValues) {
  const errors: ComponentErrors = {};
  for (const field of ['name_ar', 'name_en'] as const) {
    const value = values[field].trim();
    // Without an English name the server shows the Arabic one (T-0226).
    if (!value && field === 'name_ar') errors[field] = 'form.required';
    else if (value.length > 100) errors[field] = 'form.tooLong';
  }
  const amount = parseSar(values.amount);
  if (amount === null) errors.amount = values.amount.trim() ? 'form.amount' : 'form.required';
  if (!CIVIL_DATE.test(values.effective_from)) errors.effective_from = 'form.required';
  if (values.effective_to && !CIVIL_DATE.test(values.effective_to)) errors.effective_to = 'form.date';
  else if (values.effective_to && values.effective_to < values.effective_from) errors.effective_to = 'pay.error.toBeforeFrom';
  if (Object.keys(errors).length > 0) return { errors };
  return {
    errors,
    body: {
      name_ar: values.name_ar.trim(),
      name_en: values.name_en.trim() || null,
      amount: amount!,
      effective_from: values.effective_from,
      effective_to: values.effective_to || null,
    },
  };
}

const SERVER_PROBLEMS: Record<string, string> = {
  DUPLICATE: 'form.duplicate',
  REQUIRED: 'form.required',
  TOO_LONG: 'form.tooLong',
  RESERVED_CODE: 'pay.error.reserved',
  RESERVED_NAME: 'entries.error.nameReserved',
  NAME_STOPPED: 'entries.error.nameStopped',
};

/** Server field problems → the form's error keys. */
export function serverErrors(details: ReadonlyArray<{ field: string; code: string }>): Record<string, string> {
  const out: Record<string, string> = {};
  for (const { field, code } of details) {
    const name = field.split('.').pop() ?? field;
    out[name] = SERVER_PROBLEMS[code] ?? 'form.invalid';
  }
  return out;
}

/** {@link serverErrors} for the entry form: what is said about the name stands under the name. */
export function entryServerErrors(details: ReadonlyArray<{ field: string; code: string }>): EntryErrors {
  const { name_ar, code, overtime_minutes, days, payment_way, ...fields } = serverErrors(details) as Record<string, string | undefined>;
  const nameCodes: Record<string, string> = {
    TOO_LONG: 'entries.error.nameLong',
    INVALID_VALUE: 'entries.error.nameSymbols',
    NOT_FOUND: 'entries.error.nameGone',
    RESERVED_CODE: 'entries.error.nameReserved',
    NAME_STOPPED: 'entries.error.nameStopped',
  };
  const named = (field: string, fallback: string | undefined) => {
    const found = details.find((detail) => detail.field.split('.').pop() === field);
    return found ? (nameCodes[found.code] ?? fallback) : undefined;
  };
  const out: EntryErrors = { ...fields };
  const name = named('name_ar', name_ar) ?? named('code', code);
  if (name) out.name = name;
  const english = named('name_en', fields.name_en);
  if (english) out.name_en = english;
  if (details.some((detail) => detail.field === 'note' && detail.code === 'REQUIRED')) out.note = 'entries.error.otherNote';
  if (overtime_minutes) out.hours = 'entries.error.hours';
  if (days) out.days = 'entries.error.days';
  if (payment_way) out.way = 'entries.error.way';
  if (details.some((detail) => detail.field === 'reason')) out.reason = 'reason.error.length';
  if (details.some((detail) => detail.field === 'consent_on' && detail.code === 'IN_THE_FUTURE')) out.consent_on = 'consent.future';
  return out;
}

// --- downloads -----------------------------------------------------------------------------------

/** Saves text as a file in the browser (WPS SIF file). */
export function downloadText(fileName: string, content: string, type = 'text/plain;charset=utf-8'): void {
  const blob = new Blob([content], { type });
  const url = URL.createObjectURL(blob);
  const link = document.createElement('a');
  link.href = url;
  link.download = fileName;
  document.body.append(link);
  link.click();
  link.remove();
  URL.revokeObjectURL(url);
}

type Recalculated = Pick<PayrollRun, 'needs_recalculation' | 'recalculation'>;
/** It may be sent as it is: whether the pay really moved is found out then (T-0290). */
export const mayBeOutdated = (run: Recalculated): boolean => run.needs_recalculation && run.recalculation === 'POSSIBLE';
/** It is not sent before it is calculated again. An older server does not say which of the two it is: then always. */
export const mustRecalculate = (run: Recalculated): boolean => run.needs_recalculation && !mayBeOutdated(run);
