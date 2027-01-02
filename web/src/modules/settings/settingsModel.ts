import type { Schemas } from '@datropix/api-client';

export type SettingView = Schemas['SettingView'];
export type SettingGroup = Schemas['SettingGroup'];
export type SettingChange = Schemas['SettingChange'];

/** Screen order of the groups (contract `SettingGroup`). */
export const GROUP_ORDER: readonly SettingGroup[] = [
  'GENERAL',
  'DATES',
  'WORK_DAYS',
  'ATTENDANCE',
  'LEAVE',
  'PAYROLL',
  'LOANS',
  'DISCIPLINE',
  'SECURITY',
  'ALERTS',
  'TODAY',
  'SETUP',
];

/** A draft change: a new value, or `null` = restore the default. */
export type Draft = { readonly value: unknown };
export type Drafts = Readonly<Record<string, Draft>>;

/** i18n keys cannot contain dots (i18next nesting): `general.timezone` → `general_timezone`. */
export function i18nKeyOf(settingKey: string): string {
  return settingKey.replaceAll('.', '_');
}

export function sameValue(a: unknown, b: unknown): boolean {
  return JSON.stringify(a) === JSON.stringify(b);
}

/** The value the screen shows: the draft when there is one (`null` draft → the default). */
export function shownValue(setting: SettingView, drafts: Drafts): unknown {
  const draft = drafts[setting.key];
  if (!draft) return setting.value;
  return draft.value === null ? setting.default_value : draft.value;
}

/** Whether the shown value is the default (stored "default" or a pending restore). */
export function shownIsDefault(setting: SettingView, drafts: Drafts): boolean {
  const draft = drafts[setting.key];
  if (!draft) return setting.is_default;
  return draft.value === null;
}

/** Drafts of one group that really change something, as a PATCH body (`changes`, in a stable order). */
export function changesFor(settings: readonly SettingView[], drafts: Drafts): SettingChange[] {
  const changes: SettingChange[] = [];
  for (const setting of settings) {
    const draft = drafts[setting.key];
    if (!draft) continue;
    if (draft.value === null) {
      if (!setting.is_default) changes.push({ key: setting.key, value: null });
    } else if (!sameValue(draft.value, setting.value)) {
      changes.push({ key: setting.key, value: draft.value });
    }
  }
  return changes;
}

/**
 * Server `details` point at `changes[i].key` / `changes[i].value`: map them back to setting keys.
 * Returns setting key → error code.
 */
export function errorsByKey(
  details: ReadonlyArray<{ field: string; code: string }>,
  changes: readonly SettingChange[],
): Record<string, string> {
  const out: Record<string, string> = {};
  for (const { field, code } of details) {
    const match = /^changes\[(\d+)\]/.exec(field);
    const change = match ? changes[Number(match[1])] : undefined;
    if (change) out[change.key] = code;
  }
  return out;
}

// --- Ramadan dates (`work.ramadan_ranges`: `YYYY-MM-DD/YYYY-MM-DD` strings, T-0144 B7) ----------

export const RAMADAN_KEY = 'work.ramadan_ranges';
/** Server limits (tenancy `check_ramadan_ranges`); the client only hints, the server decides. */
export const RAMADAN_MAX_COUNT = 20;
export const RAMADAN_MAX_DAYS = 40;

export interface RamadanRow {
  readonly from: string;
  readonly to: string;
}

export type RamadanProblem = 'MISSING' | 'ORDER' | 'TOO_LONG' | 'OVERLAP';

const CIVIL = /^\d{4}-\d{2}-\d{2}$/;

/** The stored list → editable rows (a malformed entry keeps what it has, so nothing is lost silently). */
export function ramadanRows(value: unknown): RamadanRow[] {
  if (!Array.isArray(value)) return [];
  return value.map((entry) => {
    const [from = '', to = ''] = typeof entry === 'string' ? entry.split('/') : [];
    return { from, to };
  });
}

/** Rows → the stored list. */
export function ramadanValue(rows: readonly RamadanRow[]): string[] {
  return rows.map((row) => `${row.from}/${row.to}`);
}

/** Days from `from` to `to`, both counted (UTC dates, no time zone shift). */
function inclusiveDays(from: string, to: string): number {
  return Math.round((Date.parse(`${to}T00:00:00Z`) - Date.parse(`${from}T00:00:00Z`)) / 86_400_000) + 1;
}

/** Client hint per row (same rules as the server): missing date, end before start, too long, overlap. */
export function ramadanProblems(rows: readonly RamadanRow[]): Array<RamadanProblem | null> {
  return rows.map((row, index) => {
    if (!CIVIL.test(row.from) || !CIVIL.test(row.to)) return 'MISSING';
    if (row.to < row.from) return 'ORDER';
    if (inclusiveDays(row.from, row.to) > RAMADAN_MAX_DAYS) return 'TOO_LONG';
    const overlaps = rows.some(
      (other, j) =>
        j !== index && CIVIL.test(other.from) && CIVIL.test(other.to) && other.from <= row.to && row.from <= other.to,
    );
    return overlaps ? 'OVERLAP' : null;
  });
}

/** ISO weekdays (1 = Monday … 7 = Sunday) starting from `weekStart`. */
export function weekdaysFrom(weekStart: number): number[] {
  const start = weekStart >= 1 && weekStart <= 7 ? weekStart : 7;
  return Array.from({ length: 7 }, (_, index) => ((start - 1 + index) % 7) + 1);
}

export interface Choice {
  /** Labels are `settings.value.<i18n>.<value>`. */
  readonly i18n: string;
  readonly values: ReadonlyArray<string | number>;
  /** Many values: a list to pick from instead of radio buttons. */
  readonly list?: boolean;
}

/** Allowed choices per enum-like key (contract `updateCompanySettings` description). */
export const CHOICES: Readonly<Record<string, Choice>> = {
  'general.currency': { i18n: 'currency', values: ['SAR'] },
  'general.default_language': { i18n: 'language', values: ['ar', 'en'] },
  'display.calendar': { i18n: 'calendar', values: ['HIJRI_FIRST', 'GREGORIAN_FIRST', 'BOTH'] },
  'display.digits': { i18n: 'digits', values: ['WESTERN', 'ARABIC_INDIC'] },
  'security.mfa_policy': { i18n: 'mfa', values: ['ADMINS', 'ALL_USERS'] },
  'payroll.late_deduction': { i18n: 'late', values: ['NONE', 'MINUTE_RATE'] },
  'payroll.overtime_day_hours': { i18n: 'overtime_day', values: ['EIGHT_OR_CONTRACT', 'CONTRACT'] },
  // The monthly attendance sheet (T-0149, spec ux/15 §8). UNSET deducts nothing and is not the same as NONE.
  'payroll.attendance_source': { i18n: 'attendance_source', values: ['CONFIRMED_SHEET', 'LIVE', 'NONE'] },
  'payroll.early_leave_deduction': { i18n: 'deduction', values: ['UNSET', 'NONE', 'MINUTE_RATE'] },
  'payroll.short_hours_deduction': { i18n: 'deduction', values: ['UNSET', 'NONE', 'MINUTE_RATE'] },
  'payroll.missing_punch_deduction': { i18n: 'deduction', values: ['UNSET', 'NONE', 'DAY_RATE'] },
  'payroll.attendance_difference_recovery': { i18n: 'difference_recovery', values: ['ONE_BY_ONE', 'OFF'] },
  // The wage the largest loan is a multiple of (T-0279 S4).
  'loans.wage_basis': { i18n: 'wage_basis', values: ['FULL_WAGE', 'BASIC_WAGE'] },
  'time.sheet_open_exceptions': { i18n: 'open_exceptions', values: ['WARN', 'STOP'] },
  // What an annual-leave request may use, checked on its last day (T-0252 S2).
  'leave.annual_availability': { i18n: 'annual_availability', values: ['ACCRUED', 'FULL_YEAR'] },
  // How leave years are cut and what happens at a year end (T-0252 S3).
  'leave.balance_year': { i18n: 'balance_year', values: ['JOINING_DATE', 'CALENDAR', 'CUSTOM'] },
  'leave.annual_year_end': { i18n: 'annual_year_end', values: ['CARRY_UP_TO', 'CARRY_ALL', 'RESET'] },
  'time.sheet_close_day': {
    i18n: 'close_day',
    values: ['MONTH_END', '20', '21', '22', '23', '24', '25', '26', '27', '28'],
    list: true,
  },
  'time.late_rounding_minutes': { i18n: 'late_rounding', values: [0, 5, 10, 15] },
  'time.short_absence_over_limit': { i18n: 'short_absence_over', values: ['WARN', 'STOP'] },
  // Phone binding (T-0242 S3): changed only with `time.device.manage` (the server's `can_change` says so).
  'time.device_binding.mode': { i18n: 'device_binding', values: ['OFF', 'BLOCK_PUNCH', 'BLOCK_APP'] },
};

/** Minutes of short absence a month (T-0207); 0 = no limit. */
/** The four punch reminders (T-0265): minutes, 0 = that reminder is off. */
export const PUNCH_REMINDER_KEYS: ReadonlySet<string> = new Set([
  'time.punch_reminder.before_start_minutes',
  'time.punch_reminder.before_late_minutes',
  'time.punch_reminder.before_end_minutes',
  'time.punch_reminder.after_end_minutes',
]);
export const SHORT_ABSENCE_LIMIT_KEY = 'time.short_absence_month_minutes';

/** The hours of a day when the overtime hour is priced (T-0218). */
export const OVERTIME_DAY_KEY = 'payroll.overtime_day_hours';
/** Whether the whole formula of overtime can be written (T-0280 S3n). */
export const OVERTIME_WHOLE_KEY = 'payroll.overtime_whole_formula';
/** Where payroll takes attendance from (T-0149). */
export const ATTENDANCE_SOURCE_KEY = 'payroll.attendance_source';

/** Self-punch on (T-0242) and the privacy contact its notice names (spec ux/18 §5.2, IR 4(1)(a)). */
export const SELF_PUNCH_KEY = 'time.self_punch.enabled';
export const PRIVACY_CONTACT_KEY = 'privacy.contact';

/**
 * True when self-punch is (or is about to be) on while the privacy contact is empty: the employees' privacy notice
 * then has nobody to name for access, correction and deletion requests (u648-10). Read over every listed setting,
 * with the unsaved values; says nothing when the caller cannot see one of the two keys.
 */
export function privacyContactMissing(settings: readonly SettingView[], drafts: Drafts): boolean {
  const selfPunch = settings.find((setting) => setting.key === SELF_PUNCH_KEY);
  const contact = settings.find((setting) => setting.key === PRIVACY_CONTACT_KEY);
  if (!selfPunch || !contact) return false;
  const shown = shownValue(contact, drafts);
  return shownValue(selfPunch, drafts) === true && (typeof shown !== 'string' || shown.trim() === '');
}

/** A day of every year as `MM-DD` (T-0252 S3): shown with a month and a day list. */
export const MONTH_DAY_KEYS: ReadonlySet<string> = new Set(['leave.balance_year_start']);

/**
 * A key that means something only while another key has one of some values (T-0252 S3): the first day of a custom
 * leave year, and the carry-over cap of "carry up to". Hidden otherwise, and its unsaved value is not sent.
 */
export const SHOWN_WHEN: Readonly<Record<string, { readonly key: string; readonly values: readonly unknown[] }>> = {
  'leave.balance_year_start': { key: 'leave.balance_year', values: ['CUSTOM'] },
  'leave.annual_carry_over_max_days': { key: 'leave.annual_year_end', values: ['CARRY_UP_TO'] },
  'leave.return_confirmation_types': { key: 'leave.return_confirmation_required', values: [true] },
};

/** A list of the company's leave types, by code: the screen reads their names (T-0153). */
export const LEAVE_TYPES_KEY = 'leave.return_confirmation_types';

/** Whether the key is shown with the values on screen (unsaved ones included). Shown when the deciding key is unlisted. */
export function isShown(setting: SettingView, settings: readonly SettingView[], drafts: Drafts): boolean {
  const rule = SHOWN_WHEN[setting.key];
  if (!rule) return true;
  const deciding = settings.find((other) => other.key === rule.key);
  return !deciding || rule.values.includes(shownValue(deciding, drafts));
}

/** Screen order: each key of `SHOWN_WHEN` right after the key that decides it; everything else keeps its order. */
export function dependentsAfterDeciding(settings: readonly SettingView[]): SettingView[] {
  const listed = new Set(settings.map((setting) => setting.key));
  const follows = (setting: SettingView) => {
    const rule = SHOWN_WHEN[setting.key];
    return rule !== undefined && listed.has(rule.key);
  };
  const out: SettingView[] = [];
  for (const setting of settings) {
    if (follows(setting)) continue;
    out.push(setting, ...settings.filter((other) => follows(other) && SHOWN_WHEN[other.key]!.key === setting.key));
  }
  return out;
}

/**
 * The request window of leave (T-0254 S1): days before / after the day of the request a leave may start, -1 = no limit
 * (the default), 0 = not before / after that day. Shown as "no limit" or a number of days.
 */
export const REQUEST_WINDOW_KEYS: ReadonlySet<string> = new Set(['leave.request_max_past_days', 'leave.request_max_future_days']);
export const NO_LIMIT = -1;
/** The right that passes the window, with a reason; the screen says nobody passes it without (d700-3). */
export const OUTSIDE_WINDOW_PERMISSION = 'leave.request.outside_window';

/** Amounts of money, kept in halalas. */
export const MONEY_KEYS: ReadonlySet<string> = new Set(['loans.min_amount', 'loans.max_amount']);

/** A day as `YYYY-MM-DD`, or empty (T-0229): shown with a date field. */
export const DATE_KEYS: ReadonlySet<string> = new Set(['payroll.cash_exemption_date']);

/** Deductions from pay: choosing a value of `DEDUCTING` asks to check the legal basis first (spec ux/15 §8). */
export const DEDUCTION_KEYS: ReadonlySet<string> = new Set([
  'payroll.late_deduction',
  'payroll.early_leave_deduction',
  'payroll.short_hours_deduction',
  'payroll.missing_punch_deduction',
]);
export const DEDUCTING: ReadonlySet<unknown> = new Set(['MINUTE_RATE', 'DAY_RATE']);

/** Number limits per integer key (client hint only; the server is the authority). */
export const RANGES: Readonly<Record<string, { min: number; max: number }>> = {
  'work.weekly_hours': { min: 1, max: 48 },
  // Same bounds as the server (tenancy settings, platform-core §13 G4).
  'security.session_idle_minutes': { min: 5, max: 60 },
  'security.session_absolute_minutes': { min: 60, max: 1440 },
  'security.password_min_length': { min: 12, max: 128 },
  'leave.annual_carry_over_max_days': { min: 0, max: 366 },
  // -1 = no limit (T-0254 S1).
  'leave.request_max_past_days': { min: -1, max: 3650 },
  'leave.request_max_future_days': { min: -1, max: 3650 },
  'leave.follow_up_days': { min: 0, max: 30 },
  'payroll.late_allowance_minutes': { min: 0, max: 600 },
  'time.short_absence_month_minutes': { min: 0, max: 6000 },
  'time.overtime_time_off_valid_days': { min: 1, max: 365 },
  'alerts.custody_ack_days': { min: 1, max: 90 },
  'alerts.approval_pending_days': { min: 1, max: 90 },
  // 0 = no automatic reminder (T-0206).
  'approvals.remind_before_days': { min: 0, max: 14 },
  'discipline.statement_window_days': { min: 1, max: 30 },
  // Labour Law Art. 68: never more than 180 (T-0327).
  'discipline.violation_expiry_days': { min: 1, max: 180 },
  'custody.objection_days': { min: 15, max: 90 },
  // Days before an employee is asked again whether his salary arrived (T-0150).
  'payroll.receipt_reminder_days': { min: 1, max: 30 },
  // Self check-in (T-0242 S2 / S4): the same bounds as tenancy settings; a company may keep less than 180 days, never more.
  'time.self_punch.max_accuracy_m': { min: 20, max: 500 },
  'time.punch.position.retention_days': { min: 30, max: 180 },
  // Punch reminders (T-0265): 0 = off.
  'time.punch_reminder.before_start_minutes': { min: 0, max: 120 },
  'time.punch_reminder.before_late_minutes': { min: 0, max: 120 },
  'time.punch_reminder.before_end_minutes': { min: 0, max: 120 },
  'time.punch_reminder.after_end_minutes': { min: 0, max: 120 },
};

/**
 * Zones customers pick most, listed first and named by city (`settings.tz.<Area_City>`). Every other
 * IANA zone follows, shown as its code.
 */
export const PREFERRED_TIME_ZONES = [
  'Asia/Riyadh',
  'Asia/Dubai',
  'Asia/Kuwait',
  'Asia/Bahrain',
  'Asia/Qatar',
  'Asia/Muscat',
  'Asia/Amman',
  'Africa/Cairo',
  'Europe/London',
  'UTC',
] as const;

/** i18n key of a zone's city name: `Asia/Riyadh` → `Asia_Riyadh`. */
export function timeZoneKey(zone: string): string {
  return zone.replaceAll('/', '_');
}

/** IANA time zones the browser knows, preferred ones first (falls back to the Saudi zone only). */
export function timeZones(current: string): string[] {
  const intl = Intl as typeof Intl & { supportedValuesOf?: (key: 'timeZone') => string[] };
  const known = intl.supportedValuesOf ? intl.supportedValuesOf('timeZone') : ['Asia/Riyadh'];
  return [...new Set<string>([current, ...PREFERRED_TIME_ZONES, ...known])].filter(Boolean);
}
