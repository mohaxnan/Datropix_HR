import { addDays } from '@datropix/date-utils';
import { toLatinDigits } from '@/lib/digits';

/**
 * The date window of a leave request (T-0254 S1): how many days before and after today its start date may lie. The
 * company sets it (`leave.request_max_past_days` / `leave.request_max_future_days`, -1 = no limit, the default); a leave
 * type version may replace either value (null = the company's, -1 = no limit for the type). Mirror of backend
 * `leave::window`. A start outside is refused unless the sender holds `leave.request.outside_window` on the employee and
 * gives a reason; nobody is assumed to hold it — it follows the company's roles.
 */

export const WINDOW_PAST_KEY = 'leave.request_max_past_days';
export const WINDOW_FUTURE_KEY = 'leave.request_max_future_days';
export const WINDOW_KEYS: ReadonlySet<string> = new Set([WINDOW_PAST_KEY, WINDOW_FUTURE_KEY]);
/** The stored "no limit". */
export const WINDOW_NO_LIMIT = -1;
export const WINDOW_DAYS_MAX = 3650;
/** The right that lets a sender pass the window, with a reason. */
export const OUTSIDE_WINDOW_PERMISSION = 'leave.request.outside_window';
export const WINDOW_REASON_MAX = 500;

/** The company's two values (-1 = no limit). */
export interface CompanyWindow {
  readonly past: number;
  readonly future: number;
}

/**
 * The start dates a request may take: a civil date, `null` = no limit on that side, `undefined` = this screen cannot
 * know (the type follows the company and the reader may not read the company settings).
 */
export interface StartWindow {
  readonly earliest: string | null | undefined;
  readonly latest: string | null | undefined;
}

export type WindowMiss = 'BEFORE' | 'AFTER';

/** The type's own value replaces the company's: null / absent = the company's (undefined when unknown), -1 = none. */
function daysOf(own: number | null | undefined, company: number | undefined): number | null | undefined {
  const days = own === null || own === undefined ? company : own;
  if (days === undefined) return undefined;
  return days < 0 ? null : days;
}

/** The company values from the settings list; null when one of them is not listed (the reader may not read them). */
export function companyWindowOf(settings: ReadonlyArray<{ key: string; value: unknown }>): CompanyWindow | null {
  const value = (key: string) => settings.find((setting) => setting.key === key)?.value;
  const past = value(WINDOW_PAST_KEY);
  const future = value(WINDOW_FUTURE_KEY);
  return typeof past === 'number' && typeof future === 'number' ? { past, future } : null;
}

type WindowSource = {
  request_max_past_days?: number | null;
  request_max_future_days?: number | null;
  earliest_start_date?: string | null;
  latest_start_date?: string | null;
};

/**
 * The window of one type on `today`. The caller's own `requestable_types` carry the server's dates (q700-1: those follow
 * the type version in force today); otherwise it is worked out from the type's own values and the company's.
 */
export function startWindowOf(type: WindowSource | undefined, company: CompanyWindow | null, today: string): StartWindow {
  if (!type) return { earliest: undefined, latest: undefined };
  if (type.earliest_start_date !== undefined || type.latest_start_date !== undefined) {
    return { earliest: type.earliest_start_date ?? null, latest: type.latest_start_date ?? null };
  }
  const past = daysOf(type.request_max_past_days, company?.past);
  const future = daysOf(type.request_max_future_days, company?.future);
  return {
    earliest: past === undefined || past === null ? past : addDays(today, -past),
    latest: future === undefined || future === null ? future : addDays(today, future),
  };
}

/** On which side `start` misses the window; null = inside (or the side is not known here: the server decides). */
export function windowMiss(start: string | null, window: StartWindow): WindowMiss | null {
  if (!start) return null;
  if (window.earliest && start < window.earliest) return 'BEFORE';
  if (window.latest && start > window.latest) return 'AFTER';
  return null;
}

/** The window as a sentence key with its dates; null when there is no limit or a side is not known here. */
export function windowSentence(window: StartWindow): { form: 'between' | 'from' | 'until'; from?: string; to?: string } | null {
  const { earliest, latest } = window;
  if (earliest === undefined || latest === undefined) return null;
  if (earliest && latest) return { form: 'between', from: earliest, to: latest };
  if (earliest) return { form: 'from', from: earliest };
  if (latest) return { form: 'until', to: latest };
  return null;
}

/** The reason as the server counts it (trimmed, characters); a message key when it cannot go. */
export function windowReasonError(reason: string): string | null {
  const length = [...reason.trim()].length;
  if (length === 0) return 'leave:form.required';
  return length > WINDOW_REASON_MAX ? 'leave:window.reasonTooLong' : null;
}

/** The server's word on `outside_window_reason` (REQUIRED / TOO_LONG); null when it said nothing of it. */
export function windowReasonRefusal(details: ReadonlyArray<{ field: string; code: string }>): string | null {
  const found = details.find(({ field }) => field === 'outside_window_reason');
  if (!found) return null;
  return found.code === 'REQUIRED' ? 'leave:form.required' : found.code === 'TOO_LONG' ? 'leave:window.reasonTooLong' : 'leave:form.invalid';
}

// --- the per-type values in the type form ----------------------------------------------------------

/** How a type sets one side: as the company, no limit, or a number of days. */
export type WindowMode = 'COMPANY' | 'NONE' | 'DAYS';

export interface WindowRule {
  readonly mode: WindowMode;
  /** The typed days (kept when switching modes). */
  readonly days: string;
}

export const COMPANY_RULE: WindowRule = { mode: 'COMPANY', days: '' };

/** A stored type value → the form's rule. */
export function windowRuleOf(value: number | null | undefined): WindowRule {
  if (value === null || value === undefined) return COMPANY_RULE;
  if (value < 0) return { mode: 'NONE', days: '' };
  return { mode: 'DAYS', days: String(value) };
}

/** The days of a DAYS rule, when they are a whole number 0–3650. */
function ruleDays(rule: WindowRule): number | null {
  const text = toLatinDigits(rule.days.trim());
  if (!/^\d{1,4}$/.test(text)) return null;
  const days = Number(text);
  return days <= WINDOW_DAYS_MAX ? days : null;
}

/** The form's rule → the contract value: null = company, -1 = no limit, else the days. Only call when valid. */
export function windowRuleValue(rule: WindowRule): number | null {
  if (rule.mode === 'COMPANY') return null;
  if (rule.mode === 'NONE') return WINDOW_NO_LIMIT;
  return ruleDays(rule);
}

/** A message key when the days of a DAYS rule are missing or out of 0–3650. */
export function windowRuleError(rule: WindowRule): string | null {
  if (rule.mode !== 'DAYS') return null;
  if (!rule.days.trim()) return 'leave:form.required';
  return ruleDays(rule) === null ? 'leave:window.daysRange' : null;
}
