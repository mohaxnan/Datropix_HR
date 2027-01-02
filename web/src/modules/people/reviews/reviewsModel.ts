import { addDays, daysBetween, isCivilDate, parseCivilDate } from '@datropix/date-utils';
import type { ApiFailure } from '@/lib/apiResult';
import { toLatinDigits } from '@/lib/digits';
import { halalasToRiyals, parseRiyals } from '../contractForm';
import type { Contract } from '../peopleTypes';
import type {
  ContractDecisionInput,
  ContractEndTerms,
  RenewalInput,
  ReviewDecision,
  ReviewOpinionInput,
  ReviewRow,
  ReviewSubject,
} from './reviewsApi';

/**
 * Rules of the contract and probation decisions (T-0211 S1), a mirror of `people::contract_reviews` and
 * `people::probation`. The server checks everything again; this only says it earlier and in words.
 * Every key returned here is in the `people` namespace (`review.*`).
 */

export const REASON_MAX = 500;
export const NOTE_MAX = 500;
/** Art. 53 (M/44): all probation periods together. */
export const MAX_PROBATION_TOTAL_DAYS = 180;
/** Product limit of the server (`probation::MAX_PERIODS`). */
export const MAX_PROBATION_PERIODS = 3;
export const MAX_CLAUSE_MONTHS = 120;
/** The windows the server uses when none is asked (D1, D2). */
export const DEFAULT_PROBATION_WINDOW = 30;
export const DEFAULT_CONTRACT_WINDOW = 90;
export const WINDOW_CHOICES = [60, 180, 365] as const;

/** The decisions (and opinions) that fit each subject. */
export const DECISIONS_OF: Readonly<Record<ReviewSubject, readonly ReviewDecision[]>> = {
  PROBATION_END: ['CONFIRM', 'EXTEND', 'END'],
  CONTRACT_END: ['RENEW', 'NOT_RENEW'],
};

/** These open an exit case (T-0152) on the server, which needs `eos.exit.manage` as well. */
export const OPENS_EXIT_CASE: ReadonlySet<ReviewDecision> = new Set(['END', 'NOT_RENEW']);

export const rowKey = (row: Pick<ReviewRow, 'contract_id' | 'subject' | 'stage'>) => `${row.contract_id}:${row.subject}:${row.stage}`;

/** What the reader may record on a row: the server's `offered`, without the endings when he may not open an exit case. */
export function decisionsFor(row: ReviewRow, { mayOpenExitCase }: { mayOpenExitCase: boolean }): ReviewDecision[] {
  return row.offered.filter((decision) => mayOpenExitCase || !OPENS_EXIT_CASE.has(decision));
}

/** True when the reader's rights hide an offered decision (said under the row, so nobody wonders where it went). */
export const endingHidden = (row: ReviewRow, mayOpenExitCase: boolean) =>
  !mayOpenExitCase && row.offered.some((decision) => OPENS_EXIT_CASE.has(decision));

export type ReviewFilter = 'ALL' | 'LATE' | ReviewSubject;
export const REVIEW_FILTERS: readonly ReviewFilter[] = ['ALL', 'LATE', 'PROBATION_END', 'CONTRACT_END'];

export function filterRows(rows: readonly ReviewRow[], filter: ReviewFilter): ReviewRow[] {
  if (filter === 'ALL') return [...rows];
  if (filter === 'LATE') return rows.filter((row) => row.late);
  return rows.filter((row) => row.subject === filter);
}

export function filterCounts(rows: readonly ReviewRow[]): Record<ReviewFilter, number> {
  return {
    ALL: rows.length,
    LATE: rows.filter((row) => row.late).length,
    PROBATION_END: rows.filter((row) => row.subject === 'PROBATION_END').length,
    CONTRACT_END: rows.filter((row) => row.subject === 'CONTRACT_END').length,
  };
}

/** `YYYY-MM-DD` + whole months, the day kept or the month's last day (chrono `checked_add_months`). */
export function addMonthsClamped(civilDate: string, months: number): string {
  const parts = parseCivilDate(civilDate);
  if (!parts) return civilDate;
  const index = parts.year * 12 + (parts.month - 1) + months;
  const year = Math.floor(index / 12);
  const month = (index % 12) + 1;
  const last = new Date(Date.UTC(year, month, 0)).getUTCDate();
  const pad = (value: number, width = 2) => String(value).padStart(width, '0');
  return `${pad(year, 4)}-${pad(month)}-${pad(Math.min(parts.day, last))}`;
}

/** The days of the period `probation_end_date` closes (day 1 = the start). */
export function firstPeriodDays(contract: Pick<Contract, 'start_date' | 'probation_end_date'>): number | null {
  return contract.probation_end_date ? daysBetween(contract.start_date, contract.probation_end_date) + 1 : null;
}

/**
 * EXTEND before it is recorded: the next period the contract names, and the earliest new end. Only the days that
 * already moved the end are known here; an Eid, National Day, Founding Day or sick day inside the next period moves it
 * further (the server answers the exact date). Null when the contract names no next period.
 */
export function nextPeriodPreview(
  row: Pick<ReviewRow, 'stage' | 'contract_start_date' | 'moved_days'>,
  terms: ContractEndTerms | null,
): { days: number; earliest: string } | null {
  const periods = terms?.probation_periods;
  if (!periods || periods.length <= row.stage + 1) return null;
  const total = periods.slice(0, row.stage + 2).reduce((sum, days) => sum + days, 0);
  return { days: periods[row.stage + 1]!, earliest: addDays(row.contract_start_date, total - 1 + row.moved_days.length) };
}

// --- the decision form ---------------------------------------------------------------------------

export const RENEWAL_FIELDS = ['contract_type', 'end_date', 'weekly_hours', 'basic_salary', 'housing_allowance', 'other_allowances'] as const;
const MONEY_FIELDS = ['basic_salary', 'housing_allowance', 'other_allowances'] as const;
export type RenewalField = (typeof RENEWAL_FIELDS)[number];
export type RenewalValues = Record<RenewalField, string>;
export type DecisionField = 'decision' | 'reason' | 'last_working_day' | RenewalField;
export type DecisionErrors = Partial<Record<DecisionField, string>>;

export interface DecisionValues {
  decision: ReviewDecision | '';
  reason: string;
  /** END / NOT_RENEW; empty = the server's default (shown in the hint). */
  last_working_day: string;
  renewal: RenewalValues;
}

/** The next contract starts the day after this one ends (R-CT-08). */
export const renewalStart = (row: Pick<ReviewRow, 'due_date'>) => addDays(row.due_date, 1);

/** The server's end of a FIXED renewal when none is typed: the clause's months, else the same length as now. */
export function defaultRenewalEnd(
  row: Pick<ReviewRow, 'due_date'>,
  contract: Pick<Contract, 'start_date' | 'end_date'> | null,
  clauseMonths: number | null,
): string | null {
  const start = renewalStart(row);
  if (clauseMonths) return addDays(addMonthsClamped(start, clauseMonths), -1);
  if (!contract?.end_date) return null;
  return addDays(start, daysBetween(contract.start_date, contract.end_date));
}

/** The last working day the server takes when none is given: END today, NOT_RENEW the end date (today once it passed). */
export function defaultLastDay(row: Pick<ReviewRow, 'due_date'>, decision: ReviewDecision, today: string): string | null {
  if (decision === 'END') return today;
  if (decision === 'NOT_RENEW') return row.due_date < today ? today : row.due_date;
  return null;
}

/**
 * The latest last working day a decision allows: END the end of probation; NOT_RENEW the end date while it has not
 * passed (a later day means work goes on after the end, Art. 55). None once the end passed.
 */
export function lastDayCap(row: Pick<ReviewRow, 'due_date'>, decision: ReviewDecision, today: string): string | null {
  if (decision === 'END') return row.due_date;
  if (decision === 'NOT_RENEW' && row.due_date >= today) return row.due_date;
  return null;
}

/** NOT_RENEW with a last working day before an end that has not passed: ending a fixed term early (Art. 77). */
export function notRenewEarly(row: Pick<ReviewRow, 'due_date'>, lastDay: string, today: string): boolean {
  const day = lastDay.trim();
  return row.due_date >= today && isCivilDate(day) && day >= today && day < row.due_date;
}

/** The three amounts of a contract. */
export type ContractPay = Pick<Contract, (typeof MONEY_FIELDS)[number]>;

/** `pay` = what a renewal goes on with: the pay of the contract's last day; null = not known here, and the boxes stay empty. */
export function emptyRenewal(contract: Contract | null, pay: ContractPay | null = contract): RenewalValues {
  return {
    contract_type: 'FIXED',
    end_date: '',
    weekly_hours: contract ? String(contract.weekly_hours) : '',
    basic_salary: pay ? halalasToRiyals(pay.basic_salary) : '',
    housing_allowance: pay ? halalasToRiyals(pay.housing_allowance) : '',
    other_allowances: pay ? halalasToRiyals(pay.other_allowances) : '',
  };
}

export function emptyDecision(contract: Contract | null, decision: ReviewDecision | '' = '', pay: ContractPay | null = contract): DecisionValues {
  return { decision, reason: '', last_working_day: '', renewal: emptyRenewal(contract, pay) };
}

const codePoints = (text: string) => [...text].length;

/** An empty term means "as in the contract renewed" (not sent); only what is typed is checked. */
function validateRenewal(values: RenewalValues, start: string, saudi: boolean): DecisionErrors {
  const errors: DecisionErrors = {};
  if (values.contract_type === 'INDEFINITE' && !saudi) errors.contract_type = 'review.error.nonSaudiFixed';
  const end = values.end_date.trim();
  if (values.contract_type === 'FIXED' && end) {
    if (!isCivilDate(end)) errors.end_date = 'form.error.date';
    else if (end < start) errors.end_date = 'review.error.renewalBeforeStart';
  }
  const hours = toLatinDigits(values.weekly_hours.trim());
  if (hours && (!/^[0-9]{1,2}$/.test(hours) || Number(hours) < 1 || Number(hours) > 72)) errors.weekly_hours = 'contractForm.error.hours';
  for (const field of MONEY_FIELDS) {
    const raw = values[field].trim();
    if (raw && parseRiyals(raw) === null) errors[field] = 'contractForm.error.money';
  }
  return errors;
}

/** Field → `people` key of the problem, checked like the server (`check_decision`). */
export function validateDecision(
  values: DecisionValues,
  row: ReviewRow,
  { today }: { today: string },
): DecisionErrors {
  const errors: DecisionErrors = {};
  if (!values.decision) errors.decision = 'review.error.chooseDecision';
  const reason = values.reason.trim();
  if (!reason) errors.reason = 'review.error.reasonRequired';
  else if (codePoints(reason) > REASON_MAX) errors.reason = 'review.error.reasonTooLong';
  const lastDay = values.last_working_day.trim();
  if (values.decision && OPENS_EXIT_CASE.has(values.decision) && lastDay) {
    if (!isCivilDate(lastDay)) errors.last_working_day = 'form.error.date';
    else if (lastDay < today) errors.last_working_day = 'review.error.lastDayBeforeToday';
    else if (values.decision === 'END' && lastDay > row.due_date) errors.last_working_day = 'review.error.lastDayAfterProbation';
    else if (values.decision === 'NOT_RENEW' && row.due_date >= today && lastDay > row.due_date) {
      errors.last_working_day = 'review.error.lastDayAfterEnd';
    }
  }
  if (values.decision === 'RENEW') Object.assign(errors, validateRenewal(values.renewal, renewalStart(row), row.saudi));
  return errors;
}

/**
 * Only the terms that differ from the contract renewed are sent: an unset value is taken from it by the server. Its amounts are
 * today's, so once the pay changes from a date (T-0278) every amount in the form is sent as it stands there.
 */
function toRenewalInput(values: RenewalValues, contract: Contract | null): RenewalInput {
  const fixed = values.contract_type === 'FIXED';
  const input: RenewalInput = { contract_type: fixed ? 'FIXED' : 'INDEFINITE', end_date: fixed && values.end_date.trim() ? values.end_date.trim() : null };
  const hours = toLatinDigits(values.weekly_hours.trim());
  if (hours && Number(hours) !== contract?.weekly_hours) input.weekly_hours = Number(hours);
  for (const field of MONEY_FIELDS) {
    const amount = values[field].trim() ? parseRiyals(values[field]) : null;
    if (amount !== null && (contract?.pay_is_dated || amount !== contract?.[field])) input[field] = amount;
  }
  return input;
}

/** The request body; call only after `validateDecision` found nothing. */
export function toDecisionInput(row: ReviewRow, values: DecisionValues, contract: Contract | null): ContractDecisionInput {
  const decision = values.decision as ReviewDecision;
  return {
    employee_id: row.employee_id,
    contract_id: row.contract_id,
    subject: row.subject,
    decision,
    reason: values.reason.trim(),
    last_working_day: OPENS_EXIT_CASE.has(decision) && values.last_working_day.trim() ? values.last_working_day.trim() : null,
    renewal: decision === 'RENEW' ? toRenewalInput(values.renewal, contract) : null,
  };
}

/** A refusal of the server, in words: field errors under their fields, or one sentence; `reread` = the row changed. */
export interface Refusal {
  errors: DecisionErrors;
  message: string | null;
  reread: boolean;
}

const RENEWAL_DETAIL: Readonly<Record<string, RenewalField>> = {
  'renewal.contract_type': 'contract_type',
  'renewal.end_date': 'end_date',
  'renewal.weekly_hours': 'weekly_hours',
  'renewal.basic_salary': 'basic_salary',
  'renewal.housing_allowance': 'housing_allowance',
  housing_allowance: 'housing_allowance',
  'renewal.other_allowances': 'other_allowances',
};

function renewalProblem(field: RenewalField, code: string): string {
  if (code === 'NON_SAUDI_FIXED_ONLY') return 'review.error.nonSaudiFixed';
  if (field === 'end_date') return code === 'BEFORE_START_DATE' ? 'review.error.renewalBeforeStart' : code === 'NOT_ALLOWED' ? 'review.error.endNotAllowed' : 'form.error.invalid';
  if (field === 'weekly_hours') return 'contractForm.error.hours';
  if (field === 'contract_type') return 'form.error.invalid';
  return code === 'ITEM_OFF' ? 'contractForm.error.housingOff' : 'contractForm.error.money';
}

/** One sentence per conflict or rule the server names (`people::contract_reviews`, `eos::exit_cases::create`). */
const MESSAGE_OF: ReadonlyArray<readonly [field: string, code: string, key: string, reread: boolean]> = [
  ['decision', 'ALREADY_DECIDED', 'review.error.ALREADY_DECIDED', true],
  ['subject', 'NOT_DUE', 'review.error.NOT_DUE', true],
  ['decision', 'PROBATION_OVER', 'review.error.PROBATION_OVER', true],
  ['decision', 'NO_NEXT_PERIOD', 'review.error.NO_NEXT_PERIOD', true],
  ['decision', 'NOT_FOR_SUBJECT', 'review.error.NOT_FOR_SUBJECT', true],
  ['opinion', 'NOT_FOR_SUBJECT', 'review.error.NOT_FOR_SUBJECT', true],
  ['employee_id', 'OWN_RECORD', 'review.error.OWN_RECORD', false],
  ['employee_id', 'OPEN_CASE', 'review.error.OPEN_CASE', false],
];

export function decisionRefusal(failure: ApiFailure): Refusal {
  if (failure.code === 'NOT_FOUND') return { errors: {}, message: 'review.error.NOT_FOUND', reread: true };
  const errors: DecisionErrors = {};
  for (const { field, code } of failure.details) {
    const known = MESSAGE_OF.find(([f, c]) => f === field && c === code);
    if (known) return { errors: {}, message: known[2], reread: known[3] };
    if (field === 'reason') errors.reason = 'review.error.reasonRequired';
    else if (field === 'note') errors.reason = 'review.error.noteTooLong';
    else if (field === 'last_working_day') {
      errors.last_working_day =
        code === 'BEFORE_TODAY'
          ? 'review.error.lastDayBeforeToday'
          : code === 'PROBATION_OVER'
            ? 'review.error.lastDayAfterProbation'
            : code === 'LAST_DAY_AFTER_END'
              ? 'review.error.lastDayAfterEnd'
              : 'review.error.lastDayRefused';
    } else if (RENEWAL_DETAIL[field]) {
      const renewalField = RENEWAL_DETAIL[field]!;
      errors[renewalField] = renewalProblem(renewalField, code);
    }
  }
  return { errors, message: null, reread: false };
}

// --- the opinion ---------------------------------------------------------------------------------

export function validateOpinion(opinion: ReviewDecision | '', note: string): { opinion?: string; note?: string } {
  const errors: { opinion?: string; note?: string } = {};
  if (!opinion) errors.opinion = 'review.error.chooseOpinion';
  if (codePoints(note.trim()) > NOTE_MAX) errors.note = 'review.error.noteTooLong';
  return errors;
}

export function toOpinionInput(row: ReviewRow, opinion: ReviewDecision, note: string): ReviewOpinionInput {
  return { employee_id: row.employee_id, contract_id: row.contract_id, subject: row.subject, opinion, note: note.trim() || null };
}

// --- the end terms of a contract -----------------------------------------------------------------

export interface EndTermsValues {
  /** The periods after the first one, as typed (at most two). */
  more: string[];
  renews: boolean;
  months: string;
}
export type EndTermsErrors = Partial<Record<'periods' | 'months', string>>;

/** The first period: the named one, or the one `probation_end_date` closes. */
export function firstPeriodOf(contract: Pick<Contract, 'start_date' | 'probation_end_date'>, terms: ContractEndTerms): number | null {
  return terms.probation_periods?.[0] ?? firstPeriodDays(contract);
}

export function endTermsValues(terms: ContractEndTerms): EndTermsValues {
  return {
    more: (terms.probation_periods ?? []).slice(1).map(String),
    renews: terms.renewal_clause_months !== null,
    months: terms.renewal_clause_months === null ? '' : String(terms.renewal_clause_months),
  };
}

const positiveWhole = (raw: string) => {
  const value = toLatinDigits(raw.trim());
  return /^[0-9]{1,4}$/.test(value) ? Number(value) : null;
};

export function validateEndTerms(values: EndTermsValues, first: number | null): EndTermsErrors {
  const errors: EndTermsErrors = {};
  const more = values.more.filter((raw) => raw.trim());
  if (more.length > 0) {
    if (first === null) errors.periods = 'review.terms.error.NO_PROBATION';
    else if (more.some((raw) => !positiveWhole(raw))) errors.periods = 'review.terms.error.NOT_POSITIVE';
    else if (more.length + 1 > MAX_PROBATION_PERIODS) errors.periods = 'review.terms.error.COUNT';
    else if (first + more.reduce((sum, raw) => sum + positiveWhole(raw)!, 0) > MAX_PROBATION_TOTAL_DAYS) errors.periods = 'review.terms.error.TOO_LONG';
  }
  if (values.renews) {
    const months = positiveWhole(values.months);
    if (months === null || months < 1 || months > MAX_CLAUSE_MONTHS) errors.months = 'review.terms.error.months';
  }
  return errors;
}

export function toEndTerms(values: EndTermsValues, first: number | null): ContractEndTerms {
  const more = values.more.filter((raw) => raw.trim()).map((raw) => positiveWhole(raw)!);
  return {
    probation_periods: more.length > 0 && first !== null ? [first, ...more] : null,
    renewal_clause_months: values.renews ? positiveWhole(values.months) : null,
  };
}

export const probationTotal = (first: number | null, values: EndTermsValues) =>
  (first ?? 0) + values.more.reduce((sum, raw) => sum + (positiveWhole(raw) ?? 0), 0);

export function endTermsRefusal(failure: ApiFailure): { errors: EndTermsErrors; message: string | null } {
  if (failure.code === 'NOT_FOUND') return { errors: {}, message: 'review.error.NOT_FOUND' };
  const errors: EndTermsErrors = {};
  for (const { field, code } of failure.details) {
    if (field === 'probation_periods' && code === 'DECIDED') return { errors: {}, message: 'review.terms.error.DECIDED' };
    if (field === 'employee_id' && code === 'OWN_RECORD') return { errors: {}, message: 'review.error.OWN_RECORD' };
    if (field === 'probation_periods') {
      errors.periods = ['COUNT', 'NOT_POSITIVE', 'TOO_LONG', 'FIRST_PERIOD_MISMATCH', 'NO_PROBATION'].includes(code)
        ? `review.terms.error.${code}`
        : 'form.error.invalid';
    }
    if (field === 'renewal_clause_months') errors.months = 'review.terms.error.months';
  }
  return { errors, message: null };
}
