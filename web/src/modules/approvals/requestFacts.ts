/**
 * What the built-in request types say about themselves (`request.facts`), as a person reads it.
 * The server sends flat facts for its routing conditions: money in halalas, months as `YYYY-MM`,
 * choices as codes. Only a fact named here is shown with a label; nothing else may reach the screen
 * as a raw key, a raw code or a bare number that looks like money (T-0184).
 */

const CODES = {
  sheetEffect: ['LEFT_OUT'],
  letterType: ['SALARY_CERTIFICATE', 'EXPERIENCE', 'NOC', 'EMBASSY', 'SALARY_TRANSFER'],
  letterLanguage: ['AR', 'EN'],
  loanKind: ['LOAN', 'ADVANCE'],
  loanChange: ['POSTPONE', 'RESCHEDULE', 'SETTLE'],
  lockedPay: ['MAY_DIFFER'],
  leaveChange: ['CANCEL', 'EARLY_RETURN', 'EXTEND', 'CONFIRM_RETURN'],
  custodyKind: ['ISSUE', 'RETURN'],
  custodyCategory: ['LAPTOP', 'PHONE', 'VEHICLE', 'ACCESS_CARD', 'SIM_CARD', 'KEY', 'TOOL', 'UNIFORM', 'OTHER'],
  settleEffect: ['FULL', 'FEWER_INSTALLMENTS', 'SMALLER_INSTALLMENTS'],
  // T-0233b: the share of the wage as a reader without the payroll right sees it.
  shareBand: ['WITHIN_LIMIT', 'ABOVE_LIMIT', 'UP_TO_A_THIRD', 'ABOVE_A_THIRD'],
  loanWarning: [
    'SERVICE_MONTHS',
    'ONE_ACTIVE',
    'MIN_AMOUNT',
    'MAX_AMOUNT',
    'MAX_WAGE_MULTIPLE',
    'MAX_INSTALLMENTS',
    'INSTALLMENT_SHARE',
    'EXIT_DATE',
    'PROBATION',
    'ADVANCE_DISABLED',
    'WAGE_UNKNOWN',
  ],
  tripAllowance: ['ACCOMMODATION', 'TRANSPORT', 'FOOD'],
  yesNo: ['YES', 'NO'],
  penaltyKind: [
    'WRITTEN_WARNING',
    'DEDUCTION',
    'SUSPENSION',
    'DISMISSAL_WITH_AWARD',
    'DISMISSAL_WITHOUT_AWARD',
    'WITHHOLD_RAISE',
    'DEFER_PROMOTION',
  ],
  occurrence: ['1', '2', '3', '4', '5', '6', '7', '8', '9', '10'],
  severity: ['LOW', 'MEDIUM', 'HIGH'],
  terminationType: [
    'CONTRACT_END',
    'EMPLOYER_TERMINATION',
    'ART_80_DISMISSAL',
    'ART_81_EMPLOYEE_EXIT',
    'RESIGNATION',
    'RETIREMENT',
    'DEATH',
    'FORCE_MAJEURE',
    'RESIGNATION_ART_87',
    'ART_77_UNLAWFUL',
    'PROBATION',
    'MUTUAL_AGREEMENT',
    'CLOSURE',
  ],
} as const;

export { CODES as FACT_CODES };

export type FactCodes = { [G in keyof typeof CODES]: `${G}.${(typeof CODES)[G][number]}` }[keyof typeof CODES];

export type FactValue =
  | { kind: 'money'; halalas: number }
  | { kind: 'count'; n: number }
  | { kind: 'percent'; percent: number }
  | { kind: 'month'; month: string }
  | { kind: 'months'; months: string[] }
  | { kind: 'date'; date: string }
  /** From one clock time to another on the same work day. */
  | { kind: 'hours'; from: string; to: string }
  | { kind: 'minutes'; minutes: number }
  /** The minutes of a month with this request, beside the company's limit (null = none). */
  | { kind: 'monthMinutes'; minutes: number; limit: number | null }
  /** A name in both languages (the company's legal entity). */
  | { kind: 'name'; ar: string; en: string }
  /** A name as the company wrote it, in one language (a city). */
  | { kind: 'text'; text: string }
  /** Names of one or more choices: keys under `fact.value.` in the approvals strings. */
  | { kind: 'names'; keys: FactCodes[] }
  /** The violation is named by its own record, not by the request. */
  | { kind: 'violation' };

const count = (value: unknown): FactValue | null =>
  typeof value === 'number' && Number.isSafeInteger(value) && value >= 0 ? { kind: 'count', n: value } : null;
const money = (value: unknown): FactValue | null => (typeof value === 'number' && Number.isSafeInteger(value) ? { kind: 'money', halalas: value } : null);
const matching =
  (pattern: RegExp, make: (text: string) => FactValue) =>
  (value: unknown): FactValue | null =>
    typeof value === 'string' && pattern.test(value) ? make(value) : null;
const month = matching(/^\d{4}-(0[1-9]|1[0-2])$/, (text) => ({ kind: 'month', month: text }));
/** `2027-03,2027-04`. */
const months = matching(/^\d{4}-(0[1-9]|1[0-2])(,\d{4}-(0[1-9]|1[0-2]))*$/, (text) => ({ kind: 'months', months: [...new Set(text.split(','))] }));
const date = matching(/^\d{4}-(0[1-9]|1[0-2])-(0[1-9]|[12]\d|3[01])$/, (text) => ({ kind: 'date', date: text }));
const CLOCK = /^([01]\d|2[0-3]):[0-5]\d$/;
const clock = (value: unknown): value is string => typeof value === 'string' && CLOCK.test(value);
const whole = (value: unknown): value is number => typeof value === 'number' && Number.isSafeInteger(value) && value >= 0;
const minutesIn = (value: unknown): FactValue | null => (whole(value) ? { kind: 'minutes', minutes: value } : null);
const written: FactSpec['read'] = (value) => (typeof value === 'string' && value.trim() ? { kind: 'text', text: value } : null);
const violation = matching(/\S/, () => ({ kind: 'violation' }));
/** Basis points of the monthly wage (3333 = 33.33%). */
const share = (value: unknown): FactValue | null =>
  typeof value === 'number' && Number.isFinite(value) ? { kind: 'percent', percent: value / 100 } : null;
/** One code, or several joined by commas; one unknown code makes the whole value unknown. */
const names =
  (group: keyof typeof CODES) =>
  (value: unknown): FactValue | null => {
    const codes = typeof value === 'string' || typeof value === 'number' ? String(value).split(',').map((code) => code.trim()) : [];
    const known: readonly string[] = CODES[group];
    return codes.length > 0 && codes.every((code) => known.includes(code))
      ? { kind: 'names', keys: codes.map((code) => `${group}.${code}` as FactCodes) }
      : null;
  };

/** A yes or no: as itself or as its code. */
const yesNo = (value: unknown) => names('yesNo')(typeof value === 'boolean' ? (value ? 'YES' : 'NO') : value);
/** A year is no quantity. */
const year = (value: unknown): FactValue | null => (typeof value === 'number' && Number.isSafeInteger(value) ? { kind: 'text', text: String(value) } : null);

export const FACT_LABELS = [
  'month',
  'legal_entity',
  'employee_count',
  'gross_total',
  'deduction_total',
  'net_total',
  'left_out_people',
  'raises_without_past_count',
  'paid_net_total',
  'attendance_left_out_people',
  'attendance_left_out_days',
  'attendance_unconfirmed_people',
  'attendance_unconfirmed_sheets',
  'attendance_unconfirmed_overtime_minutes',
  'pay_group',
  'sheet_left_out',
  'days_with_punches',
  'above_half_count',
  'above_half_total',
  'earlier_salary_people',
  'earlier_salary_total',
  'outside_run_people',
  'outside_run_total',
  'outside_run_excess_people',
  'outside_run_excess',
  'letter_type',
  'language',
  'leave_type_code',
  'days',
  'leave_change_kind',
  'leave_change_days',
  'leave_start',
  'leave_end_before',
  'leave_end_after',
  'leave_return_date',
  'leave_pay_may_differ',
  'work_date',
  'loan_kind',
  'principal',
  'installment_count',
  'loan_monthly',
  'first_month',
  'installment_share_bp',
  'installment_share_band',
  'warnings',
  'loan_change_kind',
  'postponed_months',
  'postponed_amount',
  'from_month',
  'last_month',
  'monthly_amount',
  'settle_amount',
  'settle_effect',
  'intended_on',
  'violation_code',
  'occurrence',
  'severity',
  'penalty_kind',
  'deduction_amount',
  'earlier_months_paid_less',
  'earlier_months_in_settlement',
  'earlier_months_paid_outside',
  'attendance_left_out_to_pay',
  'award_below_calculated',
  'leave_below_calculated',
  'termination_type',
  'service_days',
  'net_amount',
  'award_calculated',
  'award_edited',
  'leave_calculated',
  'leave_edited',
  'award_by_formula',
  'award_raised_to_rules',
  'leave_by_formula',
  'leave_raised_to_rules',
  'compensation_by_formula',
  'compensation_raised_to_rules',
  'formulas_not_worked_out',
  'settlement_additions',
  'settlement_deductions',
  'attendance_to_pay',
  'attendance_to_take',
  'attendance_days_left_out',
  'attendance_left_out_to_take',
  'salary_to_pay',
  'salary_to_take',
  'salary_months_left_out',
  'salary_months_skipped',
  'sheet_days_left_out',
  'sheet_overtime_unpaid_minutes',
  'absence_date',
  'absence_hours',
  'absence_minutes',
  'absence_month',
  'overtime_date',
  'overtime_minutes',
  'overtime_worked',
  'custody_kind',
  'custody_category',
  'trip_city',
  'trip_first_day',
  'trip_last_day',
  'trip_allowances',
  'ticket_year',
  'ticket_count',
  'ticket_family',
  'ticket_hired',
  'ticket_paid',
] as const;
type FactLabel = (typeof FACT_LABELS)[number];

interface FactSpec {
  key: string;
  label: FactLabel;
  /** Null when the value is not what the server documents for this fact. */
  read: (value: unknown, all: Record<string, unknown>) => FactValue | null;
  /** Also in the one-line summary of the inbox row and the decision dialog; a function says when. */
  line?: true | ((all: Record<string, unknown>) => boolean);
  /** The line names the number itself ("Net 1,200.00"); a month or a choice needs no label there. */
  lineLabel?: true;
  /** The fact is left out, and not counted as kept back, when the request's own card says it another way. */
  unless?: (all: Record<string, unknown>) => boolean;
}

/** Facts the request's own card already shows (leave, attendance correction) or that only make a link. */
const ELSEWHERE: Record<string, readonly string[]> = {
  leave: ['leave_type_code', 'day_part'],
  // The type stands in the line above; the id makes the card.
  leave_change: ['leave_type_code', 'leave_request_id'],
  loan_change: ['loan_id'],
  // Read together with the start and with the minutes of the month.
  short_absence: ['to_time', 'limit_minutes'],
  // Read together with the Arabic name.
  payroll_run: ['legal_entity_name_en'],
  attendance_review: ['legal_entity_name_en', 'pay_group_name_en'],
};

const nameWith = (enKey: string): FactSpec['read'] => (ar, all) => {
  const en = all[enKey];
  return typeof ar === 'string' && ar.trim() ? { kind: 'name', ar, en: typeof en === 'string' && en.trim() ? en : ar } : null;
};

const entityName = nameWith('legal_entity_name_en');

/** The server refuses to resubmit these: the record is corrected and sent as a new request (T-0185). */
export function isSentFromRecord(typeCode: string): boolean {
  return typeCode === 'payroll_run';
}

/** In reading order. Keys: `submit_in` calls of the payroll, loans, discipline, eos, letters, leave and attendance services. */
const SPECS: Record<string, readonly FactSpec[]> = {
  payroll_run: [
    // Entity, gross and deductions: only in requests sent since T-0185.
    { key: 'legal_entity_name_ar', label: 'legal_entity', read: entityName, line: true },
    { key: 'month', label: 'month', read: month, line: true },
    { key: 'employee_count', label: 'employee_count', read: count },
    { key: 'gross_total', label: 'gross_total', read: money },
    { key: 'deduction_total', label: 'deduction_total', read: money },
    // Whom the run pays and their net, as sent (T-0288 S2c). A request of before has neither: its net is of the whole run.
    { key: 'paid_net_total', label: 'paid_net_total', read: money, line: true, lineLabel: true },
    { key: 'left_out_people', label: 'left_out_people', read: count, line: (all) => all.left_out_people !== 0, lineLabel: true },
    // Raises whose closed months were left unpaid on purpose: who approves from the list reads of them too (q1140-3). Absent = none, or an older request.
    { key: 'raises_without_past_count', label: 'raises_without_past_count', read: count, line: (all) => all.raises_without_past_count !== 0, unless: (all) => all.raises_without_past_count === 0, lineLabel: true },
    { key: 'net_total', label: 'net_total', read: money, line: (all) => money(all.paid_net_total) === null, lineLabel: true },
    // Said by the server only when there are any.
    { key: 'attendance_unconfirmed_people', label: 'attendance_unconfirmed_people', read: count },
    { key: 'attendance_unconfirmed_sheets', label: 'attendance_unconfirmed_sheets', read: count },
    { key: 'attendance_unconfirmed_overtime_minutes', label: 'attendance_unconfirmed_overtime_minutes', read: minutesIn, unless: (all) => all.attendance_unconfirmed_overtime_minutes === 0 },
    { key: 'attendance_left_out_people', label: 'attendance_left_out_people', read: count },
    { key: 'attendance_left_out_days', label: 'attendance_left_out_days', read: count },
    // Unpaid salaries of earlier months paid with this run, apart from its net (T-0150 slice 3).
    { key: 'earlier_salary_people', label: 'earlier_salary_people', read: count },
    { key: 'earlier_salary_total', label: 'earlier_salary_total', read: money },
    // Additions paid by hand outside the run, in none of its totals (T-0280 S3f).
    { key: 'outside_run_people', label: 'outside_run_people', read: count },
    { key: 'outside_run_total', label: 'outside_run_total', read: money },
    // What was recorded by hand beyond what is due, never taken off the total (s3m4-1).
    { key: 'outside_run_excess_people', label: 'outside_run_excess_people', read: count },
    { key: 'outside_run_excess', label: 'outside_run_excess', read: money },
    { key: 'above_half_count', label: 'above_half_count', read: count },
    { key: 'above_half_total', label: 'above_half_total', read: money },
  ],
  // The attendance sheet of a month, before it counts for pay. The group only where it has a sheet of its own (T-0288).
  attendance_review: [
    { key: 'pay_group_name_ar', label: 'pay_group', read: nameWith('pay_group_name_en'), line: true },
    { key: 'legal_entity_name_ar', label: 'legal_entity', read: entityName, line: (all) => !all.pay_group_name_ar },
    { key: 'month', label: 'month', read: month, line: true },
    { key: 'employee_count', label: 'employee_count', read: count },
    // Said by the server only when the whole sheet is asked to be left out of pay.
    { key: 'left_out', label: 'sheet_left_out', read: (value) => (value === true ? { kind: 'names', keys: ['sheetEffect.LEFT_OUT'] } : null), line: true },
    { key: 'days_with_punches', label: 'days_with_punches', read: count },
  ],
  letter: [
    { key: 'letter_type', label: 'letter_type', read: names('letterType'), line: true },
    { key: 'language', label: 'language', read: names('letterLanguage') },
  ],
  // A half-day leave (T-0253) carries `days: 1`, the counted date: the leave card says "half a day", so the "1" is not shown (q880-2).
  leave: [{ key: 'days', label: 'days', read: count, unless: (all) => all.day_part === 'FIRST_HALF' || all.day_part === 'SECOND_HALF' }],
  // A change of an approved leave (T-0153): what is asked and until when.
  leave_change: [
    { key: 'kind', label: 'leave_change_kind', read: names('leaveChange'), line: true },
    { key: 'start_date', label: 'leave_start', read: date },
    { key: 'end_date_before', label: 'leave_end_before', read: date },
    // For the two returns the day back says it.
    { key: 'end_date_after', label: 'leave_end_after', read: date, line: (all) => all.kind === 'EXTEND', lineLabel: true },
    { key: 'return_date', label: 'leave_return_date', read: date, line: true, lineLabel: true },
    { key: 'days', label: 'leave_change_days', read: count, unless: (all) => all.days === 0 },
    // As it was when the change was sent (q1182-5).
    { key: 'pay_may_differ', label: 'leave_pay_may_differ', read: (value) => (value === true ? { kind: 'names', keys: ['lockedPay.MAY_DIFFER'] } : null), unless: (all) => all.pay_may_differ === false, line: true },
  ],
  attendance_correction: [{ key: 'work_date', label: 'work_date', read: date }],
  // When, how long and how many this month: the approver decides from the line (T-0207).
  short_absence: [
    { key: 'work_date', label: 'absence_date', read: date, line: true },
    { key: 'from_time', label: 'absence_hours', read: (from, all) => (clock(from) && clock(all.to_time) ? { kind: 'hours', from, to: all.to_time } : null), line: true },
    { key: 'minutes', label: 'absence_minutes', read: (value) => (whole(value) ? { kind: 'minutes', minutes: value } : null), line: true },
    {
      key: 'month_minutes',
      label: 'absence_month',
      read: (value, all) => (whole(value) ? { kind: 'monthMinutes', minutes: value, limit: whole(all.limit_minutes) ? all.limit_minutes : null } : null),
      line: true,
      lineLabel: true,
    },
  ],
  // Which day, how much, and what attendance had counted when it was asked (T-0207 slice 2).
  overtime_request: [
    { key: 'work_date', label: 'overtime_date', read: date, line: true },
    { key: 'minutes', label: 'overtime_minutes', read: (value) => (whole(value) ? { kind: 'minutes', minutes: value } : null), line: true },
    { key: 'worked_minutes', label: 'overtime_worked', read: (value) => (whole(value) ? { kind: 'minutes', minutes: value } : null), line: true, lineLabel: true },
  ],
  loan: [
    { key: 'kind', label: 'loan_kind', read: names('loanKind') },
    { key: 'principal', label: 'principal', read: money, line: true },
    { key: 'installment_count', label: 'installment_count', read: count, line: true, lineLabel: true },
    // The largest installment, as on the printed request (T-0279 S3).
    { key: 'monthly_amount', label: 'loan_monthly', read: money },
    // Only in requests sent since T-0194; for an older one the page reads it from the loan.
    { key: 'first_month', label: 'first_month', read: month },
    { key: 'installment_share_bp', label: 'installment_share_bp', read: share },
    // T-0233b: without the payroll right the server sends only the band.
    { key: 'installment_share_band', label: 'installment_share_band', read: names('shareBand') },
    { key: 'warnings', label: 'warnings', read: names('loanWarning') },
  ],
  // What is asked, beside the kind: only in requests sent since T-0193.
  loan_change: [
    { key: 'kind', label: 'loan_change_kind', read: names('loanChange'), line: true },
    { key: 'months', label: 'postponed_months', read: months },
    { key: 'postponed_amount', label: 'postponed_amount', read: money, line: true },
    { key: 'from_month', label: 'from_month', read: month },
    { key: 'last_month', label: 'last_month', read: month },
    { key: 'installment_count', label: 'installment_count', read: count, line: true, lineLabel: true },
    { key: 'monthly_amount', label: 'monthly_amount', read: money },
    { key: 'settle_amount', label: 'settle_amount', read: money, line: true },
    { key: 'effect', label: 'settle_effect', read: names('settleEffect') },
    { key: 'intended_on', label: 'intended_on', read: date },
  ],
  // Where, when and with which allowances; what it pays is on its own card (T-0270).
  business_trip: [
    { key: 'city', label: 'trip_city', read: written, line: true },
    { key: 'first_day', label: 'trip_first_day', read: date, line: true },
    { key: 'last_day', label: 'trip_last_day', read: date },
    { key: 'days', label: 'days', read: count, line: true, lineLabel: true },
    { key: 'allowances', label: 'trip_allowances', read: names('tripAllowance') },
  ],
  // For which year and how many, and what the system does not check but the approver may (T-0297).
  flight_ticket: [
    { key: 'ticket_year', label: 'ticket_year', read: year, line: true },
    { key: 'ticket_count', label: 'ticket_count', read: count, line: true, lineLabel: true },
    { key: 'family_members', label: 'ticket_family', read: count },
    { key: 'hire_date', label: 'ticket_hired', read: date },
    { key: 'ticket_paid_this_year', label: 'ticket_paid', read: yesNo },
  ],
  custody_request: [
    { key: 'kind', label: 'custody_kind', read: names('custodyKind') },
    { key: 'category', label: 'custody_category', read: names('custodyCategory'), line: true },
  ],
  discipline_penalty: [
    { key: 'violation_code', label: 'violation_code', read: violation },
    { key: 'occurrence', label: 'occurrence', read: names('occurrence') },
    { key: 'penalty_kind', label: 'penalty_kind', read: names('penaltyKind'), line: true },
    { key: 'deduction_amount', label: 'deduction_amount', read: money, line: true },
  ],
  // No words of the report and no day: whoever decides reads them from the report itself (T-0299).
  violation_report: [
    { key: 'violation_code', label: 'violation_code', read: violation },
    { key: 'severity', label: 'severity', read: names('severity'), line: true, lineLabel: true },
  ],
  eos_settlement: [
    // Less than the calculated amount by hand: before anything else, in the line too (T-0290).
    // So are additions below what was decided for earlier months (T-0280 S7).
    { key: 'earlier_months_paid_less', label: 'earlier_months_paid_less', read: money, line: true, lineLabel: true },
    // And what he is owed for changed attendance days that was left out with a reason.
    { key: 'attendance_left_out_to_pay', label: 'attendance_left_out_to_pay', read: money, line: true, lineLabel: true },
    // And months of his salary that the settlement does not pay.
    { key: 'salary_months_left_out', label: 'salary_months_left_out', read: count, line: true, lineLabel: true },
    { key: 'salary_months_skipped', label: 'salary_months_skipped', read: count, line: true, lineLabel: true },
    // What the settlement is without because its attendance sheet was dismissed (T-0326).
    { key: 'sheet_days_left_out', label: 'sheet_days_left_out', read: count, line: true, lineLabel: true },
    { key: 'sheet_overtime_unpaid_minutes', label: 'sheet_overtime_unpaid_minutes', read: minutesIn, line: true, lineLabel: true },
    { key: 'award_below_calculated', label: 'award_below_calculated', read: money, line: true, lineLabel: true },
    { key: 'leave_below_calculated', label: 'leave_below_calculated', read: money, line: true, lineLabel: true },
    { key: 'termination_type', label: 'termination_type', read: names('terminationType'), line: true },
    { key: 'service_days', label: 'service_days', read: count },
    { key: 'net_amount', label: 'net_amount', read: money, line: true, lineLabel: true },
    // Amounts set by hand, each beside the calculated one, and what was added by hand: sent only when there is any.
    { key: 'award_calculated', label: 'award_calculated', read: money },
    { key: 'award_edited', label: 'award_edited', read: money },
    { key: 'leave_calculated', label: 'leave_calculated', read: money },
    { key: 'leave_edited', label: 'leave_edited', read: money },
    // A formula of the pay group paid more than the rules, gave less than they do, or could not be worked out (T-0290 S-B).
    { key: 'award_by_formula', label: 'award_by_formula', read: money },
    { key: 'award_raised_to_rules', label: 'award_raised_to_rules', read: money },
    { key: 'leave_by_formula', label: 'leave_by_formula', read: money },
    { key: 'leave_raised_to_rules', label: 'leave_raised_to_rules', read: money },
    { key: 'compensation_by_formula', label: 'compensation_by_formula', read: money },
    { key: 'compensation_raised_to_rules', label: 'compensation_raised_to_rules', read: money },
    { key: 'formulas_not_worked_out', label: 'formulas_not_worked_out', read: count },
    { key: 'settlement_additions', label: 'settlement_additions', read: money },
    { key: 'settlement_deductions', label: 'settlement_deductions', read: money },
    { key: 'salary_to_pay', label: 'salary_to_pay', read: money },
    { key: 'salary_to_take', label: 'salary_to_take', read: money },
    { key: 'attendance_to_pay', label: 'attendance_to_pay', read: money },
    { key: 'attendance_to_take', label: 'attendance_to_take', read: money },
    { key: 'attendance_days_left_out', label: 'attendance_days_left_out', read: count },
    { key: 'attendance_left_out_to_take', label: 'attendance_left_out_to_take', read: money },
    { key: 'earlier_months_in_settlement', label: 'earlier_months_in_settlement', read: count },
    { key: 'earlier_months_paid_outside', label: 'earlier_months_paid_outside', read: count },
  ],
};

/** Request types the product itself submits: their facts come from a module, never from a person. */
export function isBuiltInType(typeCode: string): boolean {
  return Object.hasOwn(SPECS, typeCode);
}

/** The label (`fact.label.…`) of one fact of a built-in type, as its request page names it. */
export function factLabelOf(typeCode: string, key: string): FactLabel | null {
  return (Object.hasOwn(SPECS, typeCode) ? SPECS[typeCode]! : []).find((spec) => spec.key === key)?.label ?? null;
}

export interface FactRow {
  key: string;
  label: FactLabel;
  value: FactValue;
  line: boolean;
  lineLabel: boolean;
}

export interface ReadFacts {
  rows: FactRow[];
  /** Words a person typed into a fact this page has no name for: shown without the key. */
  texts: string[];
  /** How many facts exist but cannot be named here. They are counted, never printed. */
  hidden: number;
}

/** Copies of the answers of a request form (`f1`, `f2`, …): the answers are shown on their own. */
const ANSWER_COPY = /^f\d+$/;
const CODE_LIKE = /^[A-Z0-9_,.:-]+$/;
const ID_LIKE = /^[0-9a-f]{8}-[0-9a-f-]{27}$/i;

/** True for words a person wrote; false for a code, an id, a date or a number in text form. */
function isWords(value: unknown): value is string {
  return typeof value === 'string' && /\p{L}/u.test(value) && !CODE_LIKE.test(value) && !ID_LIKE.test(value) && !/^[a-z0-9]+([_.][a-z0-9]+)+$/.test(value);
}

/** Sorts the facts of a request into labelled rows, plain words, and a count of what cannot be named. */
export function readFacts(typeCode: string, facts: unknown): ReadFacts {
  const all = facts && typeof facts === 'object' && !Array.isArray(facts) ? (facts as Record<string, unknown>) : {};
  const specs = isBuiltInType(typeCode) ? SPECS[typeCode]! : [];
  const result: ReadFacts = { rows: [], texts: [], hidden: 0 };
  const named = new Set<string>(Object.hasOwn(ELSEWHERE, typeCode) ? ELSEWHERE[typeCode] : []);
  for (const spec of specs) {
    if (!Object.hasOwn(all, spec.key)) continue;
    named.add(spec.key);
    if (spec.unless?.(all)) continue;
    const raw = all[spec.key];
    // "No warnings", "no deduction": nothing to say, and nothing is kept back.
    if (raw === null || raw === '') continue;
    const value = spec.read(raw, all);
    if (value) result.rows.push({ key: spec.key, label: spec.label, value, line: typeof spec.line === 'function' ? spec.line(all) : !!spec.line, lineLabel: !!spec.lineLabel });
    else result.hidden += 1;
  }
  for (const [key, value] of Object.entries(all)) {
    if (named.has(key) || ANSWER_COPY.test(key) || value === null || value === '') continue;
    if (isWords(value)) result.texts.push(value);
    else result.hidden += 1;
  }
  return result;
}
