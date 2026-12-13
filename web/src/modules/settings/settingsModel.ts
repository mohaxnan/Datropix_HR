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

/** ISO weekdays (1 = Monday … 7 = Sunday) starting from `weekStart`. */
export function weekdaysFrom(weekStart: number): number[] {
  const start = weekStart >= 1 && weekStart <= 7 ? weekStart : 7;
  return Array.from({ length: 7 }, (_, index) => ((start - 1 + index) % 7) + 1);
}

/** Allowed choices per enum-like key (contract `updateCompanySettings` description). */
export const CHOICES: Readonly<Record<string, { i18n: string; values: readonly string[] }>> = {
  'general.currency': { i18n: 'currency', values: ['SAR'] },
  'general.default_language': { i18n: 'language', values: ['ar', 'en'] },
  'display.calendar': { i18n: 'calendar', values: ['HIJRI_FIRST', 'GREGORIAN_FIRST', 'BOTH'] },
  'display.digits': { i18n: 'digits', values: ['WESTERN', 'ARABIC_INDIC'] },
  'security.mfa_policy': { i18n: 'mfa', values: ['ADMINS', 'ALL_USERS'] },
  'payroll.late_deduction': { i18n: 'late', values: ['NONE', 'MINUTE_RATE'] },
};

/** Number limits per integer key (client hint only; the server is the authority). */
export const RANGES: Readonly<Record<string, { min: number; max: number }>> = {
  'work.weekly_hours': { min: 1, max: 48 },
  // Same bounds as the server (tenancy settings, platform-core §13 G4).
  'security.session_idle_minutes': { min: 5, max: 60 },
  'security.session_absolute_minutes': { min: 60, max: 1440 },
  'security.password_min_length': { min: 12, max: 128 },
  'leave.annual_carry_over_max_days': { min: 0, max: 366 },
  'payroll.late_allowance_minutes': { min: 0, max: 600 },
  'alerts.custody_ack_days': { min: 1, max: 90 },
  'alerts.approval_pending_days': { min: 1, max: 90 },
  'discipline.statement_window_days': { min: 1, max: 30 },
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
