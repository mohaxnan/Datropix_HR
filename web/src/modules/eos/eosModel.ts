import { parseSar, sarInputValue } from '@/modules/payroll/payrollModel';
import type {
  CustodyCharge,
  CustodyItem,
  EosLine,
  ServicePeriod,
  Settlement,
  SettlementCustodyInput,
  SettlementExitLinesInput,
  SettlementStatus,
  TerminationType,
} from './eosTypes';

/**
 * End-of-service rules (Saudi Labour Law Art. 84, 85, 87, 80) as plain functions. The SERVER is the
 * source of truth (`backend/crates/eos/src/rules.rs`, default rules): these mirror its arithmetic
 * for the MSW mock and the display. Integer halalas; one year = 365 days.
 */

export const DAYS_PER_YEAR = 365;
export const FIRST_YEARS = 5;
export const LEAVE_DAYS_PER_MONTH = 30;

const DAY_MS = 86_400_000;
const toUtc = (civil: string) => Date.parse(`${civil}T00:00:00Z`);

/** Days from `start` to `end`, both counted (2024-01-01 → 2024-01-01 = 1; end before start = 0). */
export function daysInclusive(start: string, end: string): number {
  return Math.max(0, Math.round((toUtc(end) - toUtc(start)) / DAY_MS) + 1);
}

/** Calendar years / months / days from `start` to the day after `end` (the last day is worked). */
export function serviceLength(start: string, end: string): ServicePeriod {
  const from = new Date(toUtc(start));
  const to = toUtc(end) + DAY_MS;
  // Whole months first (a month added to the 31st ends on the month's last day), then the days left.
  const plusMonths = (count: number) => {
    const y = from.getUTCFullYear();
    const m = from.getUTCMonth() + count;
    const last = new Date(Date.UTC(y, m + 1, 0)).getUTCDate();
    return Date.UTC(y, m, Math.min(from.getUTCDate(), last));
  };
  const toDate = new Date(to);
  let months = (toDate.getUTCFullYear() - from.getUTCFullYear()) * 12 + (toDate.getUTCMonth() - from.getUTCMonth());
  if (plusMonths(months) > to) months -= 1;
  months = Math.max(0, months);
  const days = Math.max(0, Math.round((to - plusMonths(months)) / DAY_MS));
  return { years: Math.floor(months / 12), months: months % 12, days };
}

/** `value × numerator / denominator`, rounded half away from zero (the backend's `mul_div`). */
export function mulDiv(value: number, numerator: number, denominator: number): number {
  if (denominator === 0) return 0;
  const product = value * numerator;
  const rounded = Math.floor((Math.abs(product) + Math.floor(Math.abs(denominator) / 2)) / Math.abs(denominator));
  return (product >= 0) === (denominator > 0) ? rounded : -rounded;
}

/** The article the termination type falls under (display; the server applies the rules). */
export function articleOf(type: TerminationType): 'ART_84' | 'ART_85' | 'ART_87' | 'ART_80' {
  switch (type) {
    case 'RESIGNATION':
      return 'ART_85';
    case 'FORCE_MAJEURE':
    case 'RESIGNATION_ART_87':
      return 'ART_87';
    case 'ART_80_DISMISSAL':
      return 'ART_80';
    default:
      return 'ART_84';
  }
}

/** The award fraction of the default rules: Art. 85 tiers for a resignation, none under Art. 80, else all. */
export function fractionFor(type: TerminationType, serviceDays: number): [number, number] {
  if (type === 'ART_80_DISMISSAL') return [0, 1];
  if (type !== 'RESIGNATION') return [1, 1];
  if (serviceDays >= 10 * DAYS_PER_YEAR) return [1, 1];
  if (serviceDays >= 5 * DAYS_PER_YEAR) return [2, 3];
  if (serviceDays >= 2 * DAYS_PER_YEAR) return [1, 3];
  return [0, 1];
}

export interface EosFacts {
  termination_type: TerminationType;
  hire_date: string;
  last_working_day: string;
  /** `allowances`: every monthly allowance beyond the contract. It counts for the award and for the leave (T-0280 S4a). */
  wage: { basic: number; housing: number; other: number; allowances?: number };
  /** Unused annual leave in days × 100. */
  leave_days_x100: number;
  loan_outstanding: number;
  loans_in_payroll?: number;
  /** False: a company's rule that leaves the other allowances of the contract out of the award. The built-in rule counts them. */
  other_in_award?: boolean;
}

type Calculated = Pick<
  Settlement,
  | 'service_days'
  | 'service'
  | 'wage_base'
  | 'full_award'
  | 'award_fraction'
  | 'award_amount'
  | 'leave_days_x100'
  | 'leave_encashment'
  | 'loan_deduction'
  | 'loans_in_payroll'
  | 'net_amount'
  | 'lines'
  | 'warnings'
>;

/** The settlement amounts and lines, as the backend's `calculate` builds them (default rules). */
export function calculateSettlement(facts: EosFacts): Calculated {
  const days = daysInclusive(facts.hire_date, facts.last_working_day);
  const leaveWage = facts.wage.basic + facts.wage.housing + facts.wage.other + (facts.wage.allowances ?? 0);
  const wageBase = leaveWage - (facts.other_in_award === false ? facts.wage.other : 0);
  const firstDays = Math.min(days, FIRST_YEARS * DAYS_PER_YEAR);
  const laterDays = days - firstDays;
  const first = mulDiv(wageBase, 5_000 * firstDays, DAYS_PER_YEAR * 10_000);
  const later = mulDiv(wageBase, 10_000 * laterDays, DAYS_PER_YEAR * 10_000);
  const fullAward = first + later;
  const [numerator, denominator] = fractionFor(facts.termination_type, days);
  const award = mulDiv(fullAward, numerator, denominator);
  const leaveX100 = Math.max(0, facts.leave_days_x100);
  const leave = mulDiv(leaveWage, leaveX100, LEAVE_DAYS_PER_MONTH * 100);
  const loans = Math.max(0, facts.loan_outstanding);
  const lines: EosLine[] = [{ code: 'EOS_FIRST_PERIOD', kind: 'EARNING', amount: first, quantity: firstDays, unit: 'DAYS', rate: '5000bp' }];
  if (laterDays > 0) lines.push({ code: 'EOS_LATER_PERIOD', kind: 'EARNING', amount: later, quantity: laterDays, unit: 'DAYS', rate: '10000bp' });
  if (award !== fullAward) {
    lines.push({
      code: numerator === 0 && facts.termination_type !== 'RESIGNATION' ? 'NO_AWARD' : 'RESIGNATION_REDUCTION',
      kind: 'DEDUCTION',
      amount: fullAward - award,
      quantity: null,
      unit: null,
      rate: `${numerator}/${denominator}`,
    });
  }
  if (leave > 0) lines.push({ code: 'LEAVE_ENCASHMENT', kind: 'EARNING', amount: leave, quantity: leaveX100, unit: 'DAYS_X100', rate: null });
  if (loans > 0) lines.push({ code: 'LOAN_OUTSTANDING', kind: 'DEDUCTION', amount: loans, quantity: null, unit: null, rate: null });
  const net = award + leave - loans;
  const warnings: string[] = [];
  if ((facts.loans_in_payroll ?? 0) > 0) warnings.push('LOANS_IN_PAYROLL');
  if (net < 0) warnings.push('NET_NEGATIVE');
  return {
    service_days: days,
    service: serviceLength(facts.hire_date, facts.last_working_day),
    wage_base: wageBase,
    full_award: fullAward,
    award_fraction: `${numerator}/${denominator}`,
    award_amount: award,
    leave_days_x100: leaveX100,
    leave_encashment: leave,
    loan_deduction: loans,
    loans_in_payroll: facts.loans_in_payroll ?? 0,
    net_amount: net,
    lines,
    warnings,
  };
}

/** Days → years × 1000 (365-day years), for "5.200 years". */
export function yearsX1000(days: number): number {
  return Math.round((days * 1000) / DAYS_PER_YEAR);
}

/** Years × 1000 → "5.200" (3 decimals, Western digits). */
export function formatYears(x1000: number): string {
  return `${Math.floor(x1000 / 1000)}.${(x1000 % 1000).toString().padStart(3, '0')}`;
}

/** "2/3" → the label key: NONE, THIRD, TWO_THIRDS, FULL, or OTHER (a tenant's own rules). */
export function fractionKey(fraction: string): 'NONE' | 'THIRD' | 'TWO_THIRDS' | 'FULL' | 'OTHER' {
  const match = /^(\d+)\/(\d+)$/.exec(fraction);
  if (!match) return 'OTHER';
  const [n, d] = [Number(match[1]), Number(match[2])];
  if (n === 0) return 'NONE';
  if (n === d) return 'FULL';
  if (n * 3 === d) return 'THIRD';
  if (n * 3 === d * 2) return 'TWO_THIRDS';
  return 'OTHER';
}

/** "5000bp" → 5000 (null when the rate is not in basis points). */
export function rateBp(rate: string | null): number | null {
  const match = /^(\d+)bp$/.exec(rate ?? '');
  return match ? Number(match[1]) : null;
}

// --- the calculator form ----------------------------------------------------------------------

export interface CalculatorValues {
  employee_id: string;
  termination_type: TerminationType | '';
  last_working_day: string;
  note: string;
}

export const EMPTY_CALCULATOR: CalculatorValues = { employee_id: '', termination_type: '', last_working_day: '', note: '' };
export const NOTE_MAX = 500;

export type CalculatorErrors = Partial<Record<keyof CalculatorValues, string>>;

const CIVIL = /^\d{4}-\d{2}-\d{2}$/;

/** Checks before the server call; `hireDate` (when known) must not be after the last working day. */
export function validateCalculator(values: CalculatorValues, hireDate?: string | null): CalculatorErrors {
  const errors: CalculatorErrors = {};
  if (!values.employee_id) errors.employee_id = 'form.required';
  if (!values.termination_type) errors.termination_type = 'form.required';
  if (!values.last_working_day) errors.last_working_day = 'form.required';
  else if (!CIVIL.test(values.last_working_day)) errors.last_working_day = 'form.date';
  else if (hireDate && values.last_working_day < hireDate) errors.last_working_day = 'calc.error.beforeHire';
  if (values.note.length > NOTE_MAX) errors.note = 'form.tooLong';
  return errors;
}

/** Status → what the screen offers (the server re-checks). */
export function settlementActions(status: SettlementStatus): Array<'recalculate' | 'submit' | 'cancel'> {
  return status === 'DRAFT' ? ['recalculate', 'submit', 'cancel'] : [];
}

// --- un-returned custody (T-0125) ---------------------------------------------------------------

/** Waiver reason length (contract `SettlementCustodyInput.override_reason`, trimmed). */
export const WAIVER_MIN = 10;
export const WAIVER_MAX = 1000;
/** The server's limit on charges in one resolution. */
export const MAX_CHARGES = 100;

/** The custody form: the charge typed per item (riyals, empty = not charged) + one waiver reason. */
export interface CustodyFormValues {
  amounts: Record<string, string>;
  reason: string;
}

export interface CustodyErrors {
  /** By assignment id. */
  amounts: Record<string, string>;
  reason?: string;
}

/** The form as the settlement stands (saved charges back in riyals, the saved reason). */
export function custodyFormOf(settlement: Pick<Settlement, 'custody' | 'custody_override_reason'>): CustodyFormValues {
  const amounts: Record<string, string> = {};
  for (const item of settlement.custody) amounts[item.assignment_id] = item.charge !== null ? sarInputValue(item.charge) : '';
  return { amounts, reason: settlement.custody_override_reason ?? '' };
}

/** Items with no charge typed: they need the waiver reason before the settlement can be sent. */
export function uncharged(items: CustodyItem[], values: CustodyFormValues): CustodyItem[] {
  return items.filter((item) => !(values.amounts[item.assignment_id] ?? '').trim());
}

/**
 * Checks the form before the PUT. Each typed charge must be a positive amount (2 decimals at most);
 * a waiver reason (10–1000 characters) is required only while an item is left uncharged, and is
 * not sent when every item is charged.
 */
export function validateCustody(items: CustodyItem[], values: CustodyFormValues): { errors: CustodyErrors; body: SettlementCustodyInput | null } {
  const errors: CustodyErrors = { amounts: {} };
  const charges: CustodyCharge[] = [];
  for (const item of items) {
    const text = (values.amounts[item.assignment_id] ?? '').trim();
    if (!text) continue;
    const amount = parseSar(text);
    if (amount === null) errors.amounts[item.assignment_id] = 'custody.error.amount';
    else charges.push({ assignment_id: item.assignment_id, amount });
  }
  const left = uncharged(items, values).length;
  const reason = values.reason.trim();
  if (left > 0) {
    if (!reason) errors.reason = 'custody.error.reasonRequired';
    else if (reason.length < WAIVER_MIN) errors.reason = 'custody.error.reasonShort';
    else if (reason.length > WAIVER_MAX) errors.reason = 'custody.error.reasonLong';
  }
  if (Object.keys(errors.amounts).length > 0 || errors.reason) return { errors, body: null };
  return { errors, body: { charges, override_reason: left > 0 ? reason : null } };
}

/**
 * Server field errors of the PUT (`charges[i].amount`, `charges[i].assignment_id`, `override_reason`)
 * → the form's errors; `charges[i]` is the i-th charge of the body that was sent.
 */
export function custodyServerErrors(details: ReadonlyArray<{ field: string; code: string }>, sent: SettlementCustodyInput): CustodyErrors | null {
  const errors: CustodyErrors = { amounts: {} };
  let any = false;
  for (const detail of details) {
    const charge = /^charges\[(\d+)\]\.(amount|assignment_id)$/.exec(detail.field);
    if (charge) {
      const id = sent.charges?.[Number(charge[1])]?.assignment_id;
      if (!id) continue;
      errors.amounts[id] = detail.code === 'NOT_OUTSTANDING' ? 'custody.error.notOutstanding' : 'custody.error.amount';
      any = true;
    } else if (detail.field === 'override_reason') {
      errors.reason = detail.code === 'TOO_LONG' ? 'custody.error.reasonLong' : 'custody.error.reasonShort';
      any = true;
    }
  }
  return any ? errors : null;
}

/** True when the failure is the submit refusal for unresolved custody (409 `custody: CUSTODY_OUTSTANDING`). */
export function isCustodyOutstanding(failure: { code: string; details: ReadonlyArray<{ field: string; code: string }> }): boolean {
  return failure.code === 'CUSTODY_OUTSTANDING' || failure.details.some((detail) => detail.code === 'CUSTODY_OUTSTANDING');
}

/**
 * True when the failure is the submit refusal for amounts that changed after HR confirmed them (409 `exit_lines:
 * CONFIRMATION_OUTDATED`, q917-5): nothing was sent; HR recalculates, checks, confirms again and sends.
 */
export function isConfirmationOutdated(failure: { details: ReadonlyArray<{ field: string; code: string }> }): boolean {
  return failure.details.some((detail) => detail.code === 'CONFIRMATION_OUTDATED');
}

// --- the exit lines (T-0152 S2) -----------------------------------------------------------------

type Refusal = { details: ReadonlyArray<{ field: string; code: string }> };

/** The submit refusal while both the notice pay and the Art. 77 compensation wait for HR (409 `exit_lines`). */
export function isBothLinesUnconfirmed(failure: Refusal): boolean {
  return failure.details.some((detail) => detail.code === 'NOTICE_AND_COMPENSATION_BOTH');
}

/** An amount set by hand was made for another calculated amount (409 `award` / `leave`, T-0290 S-G). Nothing of the recalculation is stored then. */
export const isEditOutdated = (failure: Refusal): boolean => failure.details.some((detail) => detail.code === 'EDIT_OUTDATED');

/** A salary that is not paid yet pays him a loan (409 `loans`, T-0279 S5): what he owes is not final. */
export const isLoanPayoutInPayroll = (failure: Refusal): boolean => failure.details.some((detail) => detail.code === 'LOAN_PAYOUT_IN_PAYROLL');

/**
 * What a warning says also once the settlement is closed: a fact about its amounts or its payment, which is recorded only
 * then. The others say what to do before that.
 */
const CLOSED_FACTS: readonly string[] = ['CUSTODY_WAIVED', 'GROUP_FORMULA_RAISED', 'GROUP_FORMULA_STOPPED', 'LOANS_IN_PAYROLL', 'NO_ANNUAL_LEAVE_TYPE', 'NOTICE_OWED_NOT_DEDUCTED', 'PAID_BEFORE_LAST_DAY'];

/** The state of now, whatever became of the settlement: also once it is paid or cancelled. */
const STATE_OF_NOW: readonly string[] = ['ATTENDANCE_DIFFERENCES_OPEN', 'PAID_WITHOUT_SHEET', 'BUSINESS_TRIPS_UNPAID', 'BUSINESS_TRIPS_NO_AMOUNT', 'FLIGHT_TICKETS_UNPAID', 'LATE_UNPAID_LEAVE', 'LEAVE_WAITING'];

/** What is still to be done once it is confirmed: agree how the employee pays the rest, and see that no trip or ticket is paid twice. */
const LEFT_TO_DO: readonly string[] = ['NET_NEGATIVE', 'BUSINESS_TRIP_BY_HAND', 'FLIGHT_TICKET_BY_HAND'];

/** The warnings to show: a draft whose rules were below the law and corrected since says both in one. A confirmed or cancelled settlement says nothing of what was to be done before. */
export function shownWarnings(s: Pick<Settlement, 'status' | 'warnings' | 'notice_and_compensation_confirmed'>): string[] {
  if (s.status === 'DRAFT' && s.warnings.includes('RULES_BELOW_LAW')) return s.warnings.filter((code) => code !== 'RULES_CORRECTED');
  if (s.status === 'DRAFT' || s.status === 'PENDING_APPROVAL') return s.warnings;
  return s.warnings.filter((code) => CLOSED_FACTS.includes(code) || STATE_OF_NOW.includes(code) || (s.status === 'CONFIRMED' && LEFT_TO_DO.includes(code)) || (code === 'NOTICE_AND_COMPENSATION_BOTH' && s.notice_and_compensation_confirmed));
}

/** A value of the rules version is below the legal minimum (409 `rules`, T-0290): it is not sent under that version. */
export const isRulesBelowLaw = (failure: Refusal): boolean => failure.details.some((detail) => detail.code === 'RULES_BELOW_LAW');

/**
 * What puts rules below the law right for this settlement. `sent`: it waits for a decision, and the rules stop nothing any
 * more. `corrected`: done already, only calculate again. Else the version is corrected for its own day, or a new one starts
 * in time; on the last working day itself (`same`) only the correction can.
 */
export function correctedRules(s: Pick<Settlement, 'rules_effective_from' | 'last_working_day' | 'status' | 'warnings'>): 'sent' | 'corrected' | 'between' | 'before' | 'same' {
  if (s.status === 'PENDING_APPROVAL') return 'sent';
  if (s.warnings.includes('RULES_CORRECTED')) return 'corrected';
  if (s.rules_effective_from === s.last_working_day) return 'same';
  return s.rules_effective_from < s.last_working_day ? 'between' : 'before';
}

/** The last wage is not known (409 `wage`, T-0280 S4a): no contract covers the last working day, or a formula stopped. */
export function wageRefusal(failure: Refusal): 'NO_CONTRACT' | 'FORMULA_STOPPED' | null {
  const code = failure.details.find((detail) => detail.field === 'wage')?.code;
  return code === 'NO_CONTRACT' || code === 'FORMULA_STOPPED' ? code : null;
}

/**
 * What the wage is made of, as the server calculated it: the parts of the award's wage, and the wage of the leave balance
 * where it is another one. Null for a settlement calculated before the server kept the parts: nothing is known of them then.
 */
export function wagePartsOf(s: Pick<Settlement, 'wage_parts'>) {
  if (!s.wage_parts) return null;
  const parts = s.wage_parts;
  const leave = parts.filter((part) => part.in_leave);
  return {
    // Settlements calculated before T-0280 S4b may have one allowance twice, each with the entered amount of the first: that says nothing of a formula.
    award: parts.filter((part) => part.in_award).map((part) => ({ ...part, byFormula: part.amount !== part.entered && parts.filter(({ code }) => code === part.code).length === 1 })),
    otherLeaveWage: parts.some((part) => part.in_award !== part.in_leave) ? { parts: leave, amount: leave.reduce((sum, { amount }) => sum + amount, 0) } : null,
  };
}

/** The settlement was sent or cancelled by somebody else meanwhile (409 `status: NOT_DRAFT`). */
export function isNotDraft(failure: Refusal): boolean {
  return failure.details.some((detail) => detail.code === 'NOT_DRAFT');
}

/** An amount of the exit lines is another one now (409 AMOUNTS_CHANGED); nothing was stored. */
export const exitAmountsChanged = (failure: Refusal): boolean => failure.details.some((detail) => detail.code === 'AMOUNTS_CHANGED');

/** What the settlement carries of the exit lines, read from the server's fields (nothing is calculated here). */
export function exitLinesOf(s: Settlement) {
  const owed = s.exit?.notice_owed_calculated ?? 0;
  const pay = s.notice_pay ?? 0;
  const compensation = s.compensation ?? 0;
  const unlawful = s.termination_type === 'ART_77_UNLAWFUL';
  return { owed, pay, compensation, unlawful, both: pay > 0 && compensation > 0, shown: Boolean(s.exit) || unlawful || compensation > 0 };
}

export interface ExitLinesValues {
  deduct: boolean;
  both: boolean;
  /** Riyals as typed; empty = the law's amount. */
  contract: string;
}

export type ExitLinesErrors = Partial<Record<keyof ExitLinesValues, string>>;

/** The form as the settlement stands. */
export function exitLinesFormOf(s: Settlement): ExitLinesValues {
  return {
    deduct: s.notice_owed_confirmed ?? false,
    both: s.notice_and_compensation_confirmed ?? false,
    contract: s.contract_compensation != null ? sarInputValue(s.contract_compensation) : '',
  };
}

export function exitLinesDirty(s: Settlement, values: ExitLinesValues): boolean {
  const saved = exitLinesFormOf(s);
  return saved.deduct !== values.deduct || saved.both !== values.both || saved.contract !== values.contract.trim();
}

/**
 * The PUT body: it replaces everything said before, so all three always go; a line that is not there is never confirmed.
 * With the amounts on the screen: the server stores nothing when they are not those of now.
 */
export function validateExitLines(s: Settlement, values: ExitLinesValues): { errors: ExitLinesErrors; body: SettlementExitLinesInput | null } {
  const lines = exitLinesOf(s);
  const text = lines.unlawful ? values.contract.trim() : '';
  const typed = text ? parseSar(text) : null;
  if (text && typed === null) return { errors: { contract: 'exitLines.error.amount' }, body: null };
  return {
    errors: {},
    body: {
      deduct_notice_owed: lines.owed > 0 && values.deduct,
      confirm_notice_and_compensation: lines.both && values.both,
      contract_compensation: typed,
      seen_notice_owed: lines.owed,
      seen_notice_pay: lines.pay,
      seen_compensation: lines.compensation,
    },
  };
}

const EXIT_LINE_ERRORS: Record<string, [keyof ExitLinesValues, string]> = {
  'deduct_notice_owed:NOTHING_OWED': ['deduct', 'exitLines.error.nothingOwed'],
  'confirm_notice_and_compensation:NOT_BOTH_LINES': ['both', 'exitLines.error.notBoth'],
  'contract_compensation:OUT_OF_RANGE': ['contract', 'exitLines.error.outOfRange'],
  'contract_compensation:NOT_FOR_TYPE': ['contract', 'exitLines.error.notForType'],
};

/** Server refusals of the PUT → the form's errors (null when none belongs to a field). */
export function exitLinesServerErrors(details: Refusal['details']): ExitLinesErrors | null {
  const errors: ExitLinesErrors = {};
  for (const { field, code } of details) {
    const known = EXIT_LINE_ERRORS[`${field}:${code}`];
    if (known) errors[known[0]] = known[1];
  }
  return Object.keys(errors).length > 0 ? errors : null;
}

/**
 * The server recalculates while it saves and confirms the amounts of its answer. True when a confirmed amount is not
 * the one that was on the screen: HR must look again before sending.
 */
export function confirmedOtherAmounts(before: Settlement, sent: SettlementExitLinesInput, after: Settlement): boolean {
  const [a, b] = [exitLinesOf(before), exitLinesOf(after)];
  const expected = sent.contract_compensation ?? a.compensation;
  return (sent.deduct_notice_owed && a.owed !== b.owed) || (sent.confirm_notice_and_compensation && (a.pay !== b.pay || expected !== b.compensation));
}
