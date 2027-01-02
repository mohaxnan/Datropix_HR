import {
  addDays,
  civilDateToHijri,
  daysBetween,
  formatHijriParts,
  hijriToCivilDate,
  isCivilDate,
  isExistingHijriDate,
  parseCivilDate,
} from '@datropix/date-utils';
import { type HeldFile, unsentIds, unsentProblem } from '@/components/attachments';
import { toLatinDigits } from '@/lib/digits';
import { readUnits } from '@/lib/numbers';
import { isDayPart } from './halfDayModel';
import {
  type BalanceRule,
  type DayCount,
  type DayPart,
  type EventRule,
  type LeaveRequest,
  type LeaveRequestInput,
  type LeaveType,
  type LeaveTypeVersionInput,
  type PayTier,
  PRIVATE_LEAVE_CODE,
  type RequestableLeaveType,
} from './leaveTypes';
import { type StartWindow, type WindowRule, windowRuleError, windowRuleOf, windowRuleValue, windowSentence } from './requestWindowModel';

/** Form errors: field → i18n key (`leave:…`). */
export type Errors<F extends string> = Partial<Record<F, string>>;

const REQUIRED = 'leave:form.required';
const INVALID = 'leave:form.invalid';

// --- type names ----------------------------------------------------------------------------------

/**
 * The words for a leave type code, the one rule every screen uses (T-0247): the masked code `private` is
 * `privateWord` («إجازة» / "Leave") whether or not the types loaded; a known code is its name; an unknown code
 * (types not loaded or failed) stays the code. Empty for no code.
 */
export function leaveTypeLabel(
  code: string | null | undefined,
  types: readonly Pick<LeaveType, 'code' | 'name_ar' | 'name_en'>[],
  pick: (ar: string, en: string) => string,
  privateWord: string,
): string {
  if (!code) return '';
  if (code === PRIVATE_LEAVE_CODE) return privateWord;
  const type = types.find((candidate) => candidate.code === code);
  return type ? pick(type.name_ar, type.name_en) : code;
}

/**
 * The leave types a condition on the request's `leave_type_code` fact can name. A private type is written into the
 * facts as `private` for everyone (backend `requests::shown_code`), so its own code would never match: the private
 * types fold into one choice `private`, offered only when the company has one.
 */
export function leaveTypeChoices(
  types: readonly Pick<LeaveType, 'code' | 'name_ar' | 'name_en' | 'private'>[],
  privateWords: { ar: string; en: string },
): Array<{ code: string; label_ar: string; label_en: string }> {
  const open = types.filter((type) => !type.private).map((type) => ({ code: type.code, label_ar: type.name_ar, label_en: type.name_en }));
  return types.some((type) => type.private)
    ? [...open, { code: PRIVATE_LEAVE_CODE, label_ar: privateWords.ar, label_en: privateWords.en }]
    : open;
}

// --- numbers -------------------------------------------------------------------------------------

/** Hundredths of a day → "21", "12.5", "-3.25" (Western digits, at most two decimals). */
export function formatDaysX100(x100: number): string {
  const sign = x100 < 0 ? '-' : '';
  const abs = Math.abs(Math.trunc(x100));
  const whole = Math.floor(abs / 100);
  const rest = abs % 100;
  if (rest === 0) return `${sign}${whole}`;
  const decimals = String(rest).padStart(2, '0').replace(/0$/, '');
  return `${sign}${whole}.${decimals}`;
}

/** The counted days need more than the balance a request for these dates may use (`available_x100`, hundredths). */
export function needsMoreThan(countedDays: number | null, availableX100: number | undefined): boolean {
  return countedDays !== null && availableX100 !== undefined && countedDays * 100 > availableX100;
}

/** `n` as written and the `count` that picks its plural form («يومان», "1 day"). A minus must stay readable: "-2", never «يومان». */
export function dayWords(n: string | number): { n: string | number; count: number } {
  const value = Number(n);
  // 100 takes the general form in both languages.
  return { n, count: value < 0 ? 100 : value };
}

/** "2.5", "-1", "٣" → hundredths of a day; null when not a number with at most two decimals. */
export const parseDaysX100 = (text: string): number | null => readUnits(text, { decimals: 2, digits: 6, signed: true });

/** Pay in basis points → percent (10000 → 100). */
export function payPercent(payBp: number): number {
  return Math.round(payBp) / 100;
}

/** Optional whole number from a text box: '' → null, else the integer, or NaN when not one. */
export function optionalInt(text: string): number | null {
  const value = toLatinDigits(text.trim());
  if (value === '') return null;
  return /^\d{1,4}$/.test(value) ? Number(value) : Number.NaN;
}

// --- dates ---------------------------------------------------------------------------------------

export type CalendarChoice = 'GREGORIAN' | 'HIJRI';

/** A typed date in the chosen calendar → civil (Gregorian) date, or null when it is not a real date. */
export function toCivil(value: string, calendar: CalendarChoice): string | null {
  const typed = toLatinDigits(value.trim());
  if (!typed) return null;
  if (calendar === 'HIJRI') return isExistingHijriDate(typed) ? hijriToCivilDate(typed) : null;
  return isCivilDate(typed) ? typed : null;
}

/** Re-types a date for the other calendar (keeps what it cannot read). */
export function convertTyped(value: string, from: CalendarChoice, to: CalendarChoice): string {
  if (from === to) return value;
  const civil = toCivil(value, from);
  if (!civil) return value;
  return to === 'HIJRI' ? formatHijriParts(civilDateToHijri(civil)) : civil;
}

/** True when the leave `[start, end]` shares at least one day with `[from, to]`. */
export function overlaps(request: Pick<LeaveRequest, 'start_date' | 'end_date'>, from: string, to: string): boolean {
  return request.start_date <= to && request.end_date >= from;
}

/** `YYYY-MM` of a civil date. */
export function monthOf(civilDate: string): string {
  return civilDate.slice(0, 7);
}

/** First and last civil date of a `YYYY-MM` month. */
export function monthRange(month: string): { from: string; to: string } {
  const from = `${month}-01`;
  const parts = parseCivilDate(from)!;
  const nextMonth = parts.month === 12 ? `${parts.year + 1}-01-01` : `${parts.year}-${String(parts.month + 1).padStart(2, '0')}-01`;
  return { from, to: addDays(nextMonth, -1) };
}

/** Every civil date of a `YYYY-MM` month. */
export function monthDays(month: string): string[] {
  const { from, to } = monthRange(month);
  const count = daysBetween(from, to) + 1;
  return Array.from({ length: count }, (_, i) => addDays(from, i));
}

/** `YYYY-MM` moved by `delta` months. */
export function shiftMonth(month: string, delta: number): string {
  const [year, mon] = month.split('-').map(Number) as [number, number];
  const index = year * 12 + (mon - 1) + delta;
  return `${Math.floor(index / 12)}-${String((index % 12) + 1).padStart(2, '0')}`;
}

/** Day of week of a civil date, 0 = Sunday … 6 = Saturday. */
export function weekday(civilDate: string): number {
  const parts = parseCivilDate(civilDate)!;
  return new Date(Date.UTC(parts.year, parts.month - 1, parts.day)).getUTCDay();
}

/** Saudi default weekend (Friday + Saturday) until the tenant setting is exposed to the web. */
export const DEFAULT_WEEKEND: readonly number[] = [5, 6];

// --- leave types ---------------------------------------------------------------------------------

/** Types an employee may pick: enabled and not limited to the other gender. */
export function requestableTypes(types: readonly LeaveType[], gender?: string | null): LeaveType[] {
  return types.filter((type) => type.enabled && (!type.gender || !gender || type.gender === gender));
}

/**
 * Types HR may record for one employee (u645-12): `requestableTypes` with his gender, as the leave balances page does.
 * `undefined` = his record could not be read: a type limited to one gender is then left out rather than offered to the
 * wrong person (the server would refuse it NOT_ELIGIBLE).
 */
export function typesForEmployee(types: readonly LeaveType[], gender: string | null | undefined): LeaveType[] {
  return gender === undefined ? requestableTypes(types).filter((type) => !type.gender) : requestableTypes(types, gender);
}

/**
 * A type the request form can offer: the full listing (HR on behalf) or the caller's own `requestable_types` joined
 * with the listing where it is readable (T-0248 S4). Only the code, names and day count are sure. The allowed start
 * dates (T-0254 S1) come only with the caller's own list.
 */
export type OfferedType = Pick<LeaveType, 'code' | 'name_ar' | 'name_en' | 'day_count'> &
  Partial<LeaveType> &
  Partial<Pick<RequestableLeaveType, 'earliest_start_date' | 'latest_start_date'>>;

/**
 * The types the employee may ask for himself: the server's `requestable_types` (in force, enabled, not HR-only, open
 * to him by gender, service and the company's audience), with the rest of each type from the listing when known. An
 * older answer without the list falls back to the enabled types.
 */
export function myOfferedTypes(requestable: readonly RequestableLeaveType[] | undefined, list: readonly LeaveType[]): OfferedType[] {
  if (!requestable) return requestableTypes(list);
  return requestable.map((one) => ({ ...list.find((type) => type.code === one.code), ...one }));
}

/** True for a request whose type the reader may not see (T-0247): nothing type-specific opens for it. */
export const isMaskedLeave = (request: Pick<LeaveRequest, 'leave_type_code'>) => request.leave_type_code === PRIVATE_LEAVE_CODE;

// --- the event of a request (T-0178 R1–R7) ---------------------------------------------------------

/** What the event date of a type is called: by the statutory code, `general` for any other. */
export type EventKind = 'death' | 'birth' | 'expectedBirth' | 'exam' | 'marriage' | 'general';

export function eventKind(code: string): EventKind {
  const c = code.toLowerCase();
  if (c.startsWith('bereavement') || c.startsWith('iddah')) return 'death';
  if (c.startsWith('maternity')) return 'expectedBirth';
  if (c === 'paternity' || c.startsWith('newborn_care')) return 'birth';
  if (c.startsWith('exam')) return 'exam';
  if (c === 'marriage') return 'marriage';
  return 'general';
}

/** Keys (with values) of what the server checks against the event date of this type, mirror of backend `events.rs`. */
export function eventRuleHints(type: Pick<OfferedType, 'code' | 'event_rule' | 'event_window_days'>): Array<{ key: string; n?: number }> {
  const hints: Array<{ key: string; n?: number }> = [];
  const c = type.code.toLowerCase();
  if (type.event_rule === 'REQUIRED') {
    if (c === 'maternity') hints.push({ key: 'request.event.rule.maternity' });
    else if (c === 'iddah' || c === 'iddah_short') hints.push({ key: 'request.event.rule.onTheDay' });
    else if (c === 'maternity_unpaid' || c === 'iddah_unpaid' || c.startsWith('newborn_care')) hints.push({ key: 'request.event.rule.follows' });
    else hints.push({ key: 'request.event.rule.fromEvent' });
  }
  if (typeof type.event_window_days === 'number' && type.event_window_days > 0) {
    hints.push({ key: 'request.event.rule.window', n: type.event_window_days });
  }
  return hints;
}

/** `Art. 151(1)`, `Arts. 109-111` → the article number to put in the reader's words; null when the reference has another shape. */
export function articleNumber(ref: string): string | null {
  const found = /^Arts?\.\s*(.+)$/.exec(ref.trim());
  return found ? found[1]! : null;
}

/**
 * Where a type's rule comes from, as a key with values for the reader's language (u635-2, u645-4). The server sends
 * `law_ref` as text in two shapes: `Art. 109` or `Arts. 109-111` (the labour law) and `Annex 1 Art. 42` (an annex of the law's
 * implementing regulation, `knowledge/saudi-labor-rules.md` source S5). Any other text is shown as it was sent.
 */
export function lawSource(ref: string): { key: string; n?: string; annex?: string; to?: string; ref?: string } {
  const annex = /^Annex\s+(\d+)\s+Art\.\s*(.+)$/.exec(ref.trim());
  if (annex) return { key: 'request.law.regulation', annex: annex[1]!, n: annex[2]! };
  const article = articleNumber(ref);
  // Several articles: what joins them is said in words, so that the numbers keep their order in Arabic.
  const range = article ? /^(\d+)\s*[-–]\s*(\d+)$/.exec(article) : null;
  if (range) return { key: 'request.law.articles', n: range[1]!, to: range[2]! };
  return article ? { key: 'request.law.article', n: article } : { key: 'request.law.statutory', ref };
}

/** The law line of a type, as keys with values: source, days, yearly limit, pay (only what is known). */
export function lawLineParts(
  type: Pick<OfferedType, 'law_ref' | 'origin' | 'max_days' | 'max_days_per_year' | 'pay_bp' | 'balance_rule'>,
): Array<{ key: string; ref?: string; days?: number; pay?: number }> {
  const parts: Array<{ key: string; ref?: string; days?: number; pay?: number }> = [];
  if (type.law_ref) parts.push({ key: 'request.law.statutory', ref: type.law_ref });
  else if (type.origin === 'COMPANY') parts.push({ key: 'request.law.company' });
  if (typeof type.max_days === 'number') parts.push({ key: 'request.law.upTo', days: type.max_days });
  if (typeof type.max_days_per_year === 'number') parts.push({ key: 'request.law.perYear', days: type.max_days_per_year });
  if (type.balance_rule === 'SICK_TIERS') parts.push({ key: 'request.law.payTiers' });
  else if (type.pay_bp === 10000) parts.push({ key: 'request.law.payFull' });
  else if (type.pay_bp === 0) parts.push({ key: 'request.law.payNone' });
  else if (typeof type.pay_bp === 'number') parts.push({ key: 'request.law.payPart', pay: payPercent(type.pay_bp) });
  return parts;
}

/**
 * The words for a refusal on a request field: the server's key, made exact with the type's own numbers where the
 * message can say them (window, notice, yearly limit, the allowed start dates of T-0254), and said to the employee
 * himself where it reads otherwise. `from` / `to` are civil dates for the screen to format.
 */
export function refusalMessage(
  field: string,
  key: string,
  type: Pick<OfferedType, 'event_window_days' | 'min_notice_days' | 'max_days_per_year'> | undefined,
  mine: boolean,
  window?: StartWindow,
): { key: string; days?: number; from?: string; to?: string } {
  const code = key.replace(/^leave:error\./, '');
  if (code === 'BEFORE_REQUEST_WINDOW' || code === 'AFTER_REQUEST_WINDOW') {
    const range = window ? windowSentence(window) : null;
    return range ? { key: `leave:error.REQUEST_WINDOW_${range.form}`, from: range.from, to: range.to } : { key };
  }
  if (field === 'event_date' && code === 'OUT_OF_RANGE') return { key: 'leave:error.EVENT_OUT_OF_RANGE' };
  if (code === 'NOT_ELIGIBLE' && mine) return { key: 'leave:error.NOT_ELIGIBLE_MINE' };
  if (code === 'OUTSIDE_EVENT_WINDOW' && type?.event_window_days) return { key: 'leave:error.OUTSIDE_EVENT_WINDOW_n', days: type.event_window_days };
  if (code === 'NOTICE_TOO_SHORT' && type?.min_notice_days) return { key: 'leave:error.NOTICE_TOO_SHORT_n', days: type.min_notice_days };
  if (code === 'ABOVE_YEARLY_LIMIT' && type?.max_days_per_year) return { key: 'leave:error.ABOVE_YEARLY_LIMIT_n', days: type.max_days_per_year };
  return { key };
}

/**
 * The approvals facts of a leave request (`{ leave_type_code, days }`), when present. A half-day request (T-0253) also
 * carries `day_part`; its `days` is then 1, the counted date.
 */
export function leaveFacts(facts: unknown): { leaveTypeCode: string | null; days: number | null; dayPart: DayPart | null } {
  const record = (facts && typeof facts === 'object' ? facts : {}) as Record<string, unknown>;
  return {
    leaveTypeCode: typeof record.leave_type_code === 'string' ? record.leave_type_code : null,
    days: typeof record.days === 'number' ? record.days : null,
    dayPart: isDayPart(record.day_part) ? record.day_part : null,
  };
}

// --- request form --------------------------------------------------------------------------------

export interface LeaveFormValues {
  leave_type_code: string;
  calendar: CalendarChoice;
  start_date: string;
  end_date: string;
  /** The event (death, birth, exam…), typed in the chosen calendar; sent only for a type with an event rule. */
  event_date: string;
  note: string;
  /** T-0253: '' = whole days; a half = the one day `start_date` (the end date is then not asked). */
  day_part: DayPart | '';
}

export type LeaveFormField = 'leave_type_code' | 'event_date' | 'start_date' | 'end_date' | 'note';

export const EMPTY_LEAVE_FORM: LeaveFormValues = {
  leave_type_code: '',
  calendar: 'GREGORIAN',
  start_date: '',
  end_date: '',
  event_date: '',
  note: '',
  day_part: '',
};

export const NOTE_MAX = 500;

/** A half day is one day: the form's values with the end date on the start date. Whole days: as they are. */
export function withHalfDay(values: LeaveFormValues): LeaveFormValues {
  return values.day_part ? { ...values, end_date: values.start_date } : values;
}

/** The civil date range the form describes, when both dates are valid and in order. */
export function formRange(values: LeaveFormValues): { start: string; end: string } | null {
  const start = toCivil(values.start_date, values.calendar);
  const end = toCivil(values.end_date, values.calendar);
  if (!start || !end || end < start) return null;
  return { start, end };
}

export function validateLeaveForm(values: LeaveFormValues, eventRule: EventRule = 'NONE'): Errors<LeaveFormField> {
  const errors: Errors<LeaveFormField> = {};
  if (!values.leave_type_code) errors.leave_type_code = REQUIRED;
  const dateError = values.calendar === 'HIJRI' ? 'leave:form.hijriInvalid' : 'leave:form.dateInvalid';
  const start = toCivil(values.start_date, values.calendar);
  const end = toCivil(values.end_date, values.calendar);
  if (!values.start_date.trim()) errors.start_date = REQUIRED;
  else if (!start) errors.start_date = dateError;
  if (!values.end_date.trim()) errors.end_date = REQUIRED;
  else if (!end) errors.end_date = dateError;
  else if (start && end < start) errors.end_date = 'leave:error.BEFORE_START_DATE';
  else if (start && daysBetween(start, end) > 365) errors.end_date = 'leave:error.SPAN_TOO_LONG';
  if (eventRule !== 'NONE') {
    if (!values.event_date.trim()) {
      if (eventRule === 'REQUIRED') errors.event_date = REQUIRED;
    } else if (!toCivil(values.event_date, values.calendar)) errors.event_date = dateError;
  }
  if (values.note.length > NOTE_MAX) errors.note = 'leave:form.noteTooLong';
  return errors;
}

/** `windowReason`: why the start lies outside the request window (T-0254 S1); sent only when given. */
export function toLeaveRequestInput(
  values: LeaveFormValues,
  employeeId?: string | null,
  paperIds: readonly string[] = [],
  eventRule: EventRule = 'NONE',
  windowReason: string | null = null,
): LeaveRequestInput {
  const range = formRange(values)!;
  const note = values.note.trim();
  const event = eventRule === 'NONE' ? null : toCivil(values.event_date, values.calendar);
  return {
    leave_type_code: values.leave_type_code,
    start_date: range.start,
    end_date: range.end,
    note: note || null,
    ...(event ? { event_date: event } : {}),
    ...(values.day_part ? { day_part: values.day_part } : {}),
    ...(employeeId ? { employee_id: employeeId } : {}),
    ...(paperIds.length > 0 ? { paper_file_ids: [...paperIds] } : {}),
    ...(windowReason?.trim() ? { outside_window_reason: windowReason.trim() } : {}),
  };
}

// --- the paper of a request (T-0208) ---------------------------------------------------------------

/** Files one request can hold. */
export const PAPER_FILES_MAX = 10;

/** Must a paper come with a request of so many counted days? `after` is the type's rule (none = never). */
export function paperRequired(after: number | null | undefined, days: number | null): boolean {
  return typeof after === 'number' && (after === 0 || (days !== null && days > after));
}

/** Why the request cannot go with these files now; null = it can. */
export function paperError(files: readonly HeldFile[], required: boolean): string | null {
  const problem = unsentProblem(files);
  if (problem) return `leave:paper.error.${problem}`;
  if (unsentIds(files).length > PAPER_FILES_MAX) return 'leave:paper.error.over_limit';
  return required && unsentIds(files).length === 0 ? 'leave:paper.error.required' : null;
}

const PAPER_REFUSALS: Readonly<Record<string, string>> = {
  REQUIRED: 'leave:paper.error.required',
  TOO_MANY: 'leave:paper.error.over_limit',
  NOT_FOUND: 'leave:paper.error.gone',
  NOT_UPLOADED: 'leave:paper.error.not_uploaded',
  HARMFUL: 'leave:paper.error.unusable',
  CHECK_FAILED: 'leave:paper.error.unusable',
};

/** The server's word about the paper (`paper_file_ids`, `paper_file_ids[0]`); null when it said nothing of it. */
export function paperRefusal(details: ReadonlyArray<{ field: string; code: string }>): string | null {
  const found = details.find(({ field }) => /^paper_file_ids(\[\d+\])?$/.test(field));
  return found ? (PAPER_REFUSALS[found.code] ?? INVALID) : null;
}

/** Papers may still be added (and removed by HR) while the request waits or after it was approved. */
export const paperOpen = (request: Pick<LeaveRequest, 'status'>) => request.status === 'PENDING' || request.status === 'APPROVED';

/** Server `details` → `{ field: message key }` for the fields a form shows (others are ignored). */
export function serverFieldErrors<F extends string>(
  details: ReadonlyArray<{ field: string; code: string }>,
  fields: readonly F[],
): Errors<F> {
  const errors: Errors<F> = {};
  for (const { field, code } of details) {
    if (!(fields as readonly string[]).includes(field)) continue;
    errors[field as F] = code === 'REQUIRED' ? REQUIRED : KNOWN_CODES.has(code) ? `leave:error.${code}` : INVALID;
  }
  return errors;
}

/** Validation codes the leave API answers with that have their own message. */
export const KNOWN_CODES: ReadonlySet<string> = new Set([
  'NOT_LINKED',
  'INACTIVE',
  'ABOVE_MAX_DAYS',
  'BELOW_MIN_DAYS',
  'AFTER_EMPLOYMENT_END',
  'BEFORE_START_DATE',
  'BEFORE_HIRE_DATE',
  'NO_LEAVE_DAYS',
  'SPAN_TOO_LONG',
  'ALREADY_TAKEN',
  'INSUFFICIENT_BALANCE',
  'NOT_ELIGIBLE',
  'NOT_FOUND',
  'SERVICE_TOO_SHORT',
  'OVERLAPS',
  'DUPLICATE',
  'OUT_OF_RANGE',
  'NOT_ADJUSTABLE',
  'FIELDS_DO_NOT_MATCH_RULE',
  'GREATER_THAN_MAX',
  'INVALID_FORMAT',
  // T-0178 / T-0248: the event date, who sends the type, notice, yearly limit.
  'BEFORE_EVENT',
  'TOO_EARLY',
  'NOT_EVENT_DATE',
  'NOT_AFTER_PREVIOUS',
  'OUTSIDE_EVENT_WINDOW',
  'MANDATORY_AFTER_BIRTH',
  'NO_MATERNITY',
  'NO_PREVIOUS_LEAVE',
  'HR_ONLY',
  'NOTICE_TOO_SHORT',
  'ABOVE_YEARLY_LIMIT',
  // T-0254 S1: the start date outside the type's request window.
  'BEFORE_REQUEST_WINDOW',
  'AFTER_REQUEST_WINDOW',
]);

// --- balance adjustment --------------------------------------------------------------------------

export const ADJUST_MAX_X100 = 36_600;

export interface AdjustValues {
  leave_type_code: string;
  days: string;
}

export function validateAdjust(values: AdjustValues): Errors<'leave_type_code' | 'days'> {
  const errors: Errors<'leave_type_code' | 'days'> = {};
  if (!values.leave_type_code) errors.leave_type_code = REQUIRED;
  const x100 = parseDaysX100(values.days);
  if (!values.days.trim()) errors.days = REQUIRED;
  else if (x100 === null) errors.days = 'leave:adjust.daysInvalid';
  else if (x100 === 0 || Math.abs(x100) > ADJUST_MAX_X100) errors.days = 'leave:adjust.daysRange';
  return errors;
}

// --- days a final settlement counted (T-0153) ------------------------------------------------------

/** The sentence when a final settlement that was sent or confirmed holds these days already, else null. The employee is only sent to HR. */
export function settledRefusal(details: ReadonlyArray<{ field: string; code: string }>, own: boolean): 'leave:settled.mine' | 'leave:settled.hr' | null {
  if (!details.some(({ field, code }) => field === 'settlement' && code === 'SETTLED')) return null;
  return own ? 'leave:settled.mine' : 'leave:settled.hr';
}

// --- taking back an approved leave (T-0221) --------------------------------------------------------

export const CANCEL_REASON_MIN = 10;
export const CANCEL_REASON_MAX = 300;

/** The reason as the server counts it: trimmed, in characters (not UTF-16 units). */
export function cancelReasonError(reason: string): string | null {
  const length = [...reason.trim()].length;
  if (length === 0) return 'leave:form.required';
  return length < CANCEL_REASON_MIN || length > CANCEL_REASON_MAX ? 'leave:takeBack.refused.LENGTH' : null;
}

const REFUSALS = {
  'leave_request_id.OWN_LEAVE': 'OWN_LEAVE',
  'status.NOT_APPROVED': 'NOT_APPROVED',
  'settlement.SETTLED': 'SETTLED',
  'pay_run.PAYROLL_LOCKED': 'PAYROLL_LOCKED',
  'month.PAYROLL_BUSY': 'PAYROLL_BUSY',
  'balance.DAYS_NOT_COUNTED': 'DAYS_NOT_COUNTED',
} as const;
export type CancelRefusal = (typeof REFUSALS)[keyof typeof REFUSALS];

/** Why the server refused to take the leave back; null when it is another failure. */
export function cancelRefusal(details: ReadonlyArray<{ field: string; code: string }>): CancelRefusal | null {
  for (const { field, code } of details) {
    const known = REFUSALS[`${field}.${code}` as keyof typeof REFUSALS];
    if (known) return known;
  }
  return null;
}

/** The `YYYY-MM` of a period that is exactly one calendar month, else null. */
export function wholeMonth(start: string, end: string): string | null {
  const range = monthRange(monthOf(start));
  return range.from === start && range.to === end ? monthOf(start) : null;
}

// --- leave type version --------------------------------------------------------------------------

export interface TypeVersionValues {
  effective_from: string;
  name_ar: string;
  name_en: string;
  enabled: boolean;
  balance_rule: BalanceRule;
  day_count: DayCount;
  annual_days: string;
  annual_days_after: string;
  threshold_years: string;
  pay_percent: string;
  min_days: string;
  max_days: string;
  once_per_employment: boolean;
  min_service_days: string;
  gender: '' | 'MALE' | 'FEMALE';
  /** When a paper must come with a request (T-0208): for more than `paper_days` days, always, or never. */
  paper_rule: 'NEVER' | 'ALWAYS' | 'AFTER';
  paper_days: string;
  /** SICK_TIERS only: kept as they are (editing tiers is not offered in v1). */
  pay_tiers: PayTier[] | null;
  /** T-0178 / T-0248: the event date a request carries, who sends it, who sees its type, the yearly limit. */
  event_rule: EventRule;
  self_service: boolean;
  private: boolean;
  max_days_per_year: string;
  /** T-0254 S1: the type's own request window, kept from the version before unless changed. */
  request_max_past_days: WindowRule;
  request_max_future_days: WindowRule;
  /** T-0253: a request of the type may be for half a day (when the company switch is on too). */
  half_day_allowed: boolean;
}

export type TypeVersionField = Exclude<
  keyof TypeVersionValues,
  'enabled' | 'once_per_employment' | 'paper_rule' | 'pay_tiers' | 'event_rule' | 'self_service' | 'private' | 'half_day_allowed'
>;

const text = (value: number | null | undefined) => (value === null || value === undefined ? '' : String(value));

/** A type's current version → form values for its next version (effective from `today`). */
export function typeToVersionValues(type: LeaveType, today: string): TypeVersionValues {
  return {
    effective_from: today,
    name_ar: type.name_ar,
    name_en: type.name_en,
    enabled: type.enabled,
    balance_rule: type.balance_rule,
    day_count: type.day_count,
    annual_days: text(type.annual_days),
    annual_days_after: text(type.annual_days_after),
    threshold_years: text(type.threshold_years),
    pay_percent: String(payPercent(type.pay_bp)),
    min_days: text(type.min_days),
    max_days: text(type.max_days),
    once_per_employment: type.once_per_employment,
    min_service_days: String(type.min_service_days),
    gender: type.gender === 'MALE' || type.gender === 'FEMALE' ? type.gender : '',
    paper_rule: typeof type.paper_after_days !== 'number' ? 'NEVER' : type.paper_after_days === 0 ? 'ALWAYS' : 'AFTER',
    paper_days: type.paper_after_days ? String(type.paper_after_days) : '',
    pay_tiers: type.pay_tiers ?? null,
    event_rule: type.event_rule ?? 'NONE',
    self_service: type.self_service ?? true,
    private: type.private ?? false,
    max_days_per_year: text(type.max_days_per_year),
    request_max_past_days: windowRuleOf(type.request_max_past_days),
    request_max_future_days: windowRuleOf(type.request_max_future_days),
    half_day_allowed: type.half_day_allowed ?? false,
  };
}

export function validateTypeVersion(values: TypeVersionValues): Errors<TypeVersionField> {
  const errors: Errors<TypeVersionField> = {};
  if (!values.effective_from) errors.effective_from = REQUIRED;
  else if (!isCivilDate(values.effective_from)) errors.effective_from = 'leave:form.dateInvalid';
  if (!values.name_ar.trim()) errors.name_ar = REQUIRED;
  if (!values.name_en.trim()) errors.name_en = REQUIRED;
  const numbers: Array<[TypeVersionField, string]> = [
    ['annual_days', values.annual_days],
    ['annual_days_after', values.annual_days_after],
    ['threshold_years', values.threshold_years],
    ['min_days', values.min_days],
    ['max_days', values.max_days],
  ];
  for (const [field, value] of numbers) if (Number.isNaN(optionalInt(value))) errors[field] = 'leave:types.wholeNumber';
  if (values.balance_rule === 'ACCRUAL') {
    if (!values.annual_days.trim()) errors.annual_days ??= REQUIRED;
  }
  const min = optionalInt(values.min_days);
  const max = optionalInt(values.max_days);
  if (min !== null && max !== null && !Number.isNaN(min) && !Number.isNaN(max) && min > max) {
    errors.min_days = 'leave:error.GREATER_THAN_MAX';
  }
  if (values.paper_rule === 'AFTER') {
    const days = optionalInt(values.paper_days);
    if (days === null) errors.paper_days = REQUIRED;
    else if (Number.isNaN(days) || days < 1 || days > 366) errors.paper_days = 'leave:types.paperRange';
  }
  const yearly = optionalInt(values.max_days_per_year);
  if (yearly !== null && (Number.isNaN(yearly) || yearly < 1 || yearly > 366)) errors.max_days_per_year = 'leave:types.dayRange';
  for (const field of ['request_max_past_days', 'request_max_future_days'] as const) {
    const problem = windowRuleError(values[field]);
    if (problem) errors[field] = problem;
  }
  const service = optionalInt(values.min_service_days);
  if (service === null) errors.min_service_days = REQUIRED;
  else if (Number.isNaN(service)) errors.min_service_days = 'leave:types.wholeNumber';
  const pay = Number(toLatinDigits(values.pay_percent.trim()));
  if (!values.pay_percent.trim()) errors.pay_percent = REQUIRED;
  else if (!Number.isFinite(pay) || pay < 0 || pay > 100) errors.pay_percent = 'leave:types.payRange';
  return errors;
}

export function toTypeVersionInput(values: TypeVersionValues): LeaveTypeVersionInput {
  const accrual = values.balance_rule === 'ACCRUAL';
  return {
    effective_from: values.effective_from,
    name_ar: values.name_ar.trim(),
    name_en: values.name_en.trim(),
    enabled: values.enabled,
    balance_rule: values.balance_rule,
    day_count: values.day_count,
    annual_days: accrual ? optionalInt(values.annual_days) : null,
    annual_days_after: accrual ? optionalInt(values.annual_days_after) : null,
    threshold_years: accrual ? optionalInt(values.threshold_years) : null,
    pay_bp: Math.round(Number(toLatinDigits(values.pay_percent.trim())) * 100),
    pay_tiers: values.balance_rule === 'SICK_TIERS' ? values.pay_tiers : null,
    min_days: optionalInt(values.min_days),
    max_days: optionalInt(values.max_days),
    once_per_employment: values.once_per_employment,
    min_service_days: optionalInt(values.min_service_days) ?? 0,
    gender: values.gender || null,
    // Always said: a version without it has no rule, also when the one before had.
    paper_after_days: values.paper_rule === 'NEVER' ? null : values.paper_rule === 'ALWAYS' ? 0 : optionalInt(values.paper_days),
    event_rule: values.event_rule,
    self_service: values.self_service,
    private: values.private,
    max_days_per_year: optionalInt(values.max_days_per_year),
    // Always said: the values of the version before are kept by sending them again.
    request_max_past_days: windowRuleValue(values.request_max_past_days),
    request_max_future_days: windowRuleValue(values.request_max_future_days),
    half_day_allowed: values.half_day_allowed,
  };
}
