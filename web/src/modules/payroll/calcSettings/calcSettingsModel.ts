import type { Schemas } from '@datropix/api-client';
import type { ApiFailure } from '@/lib/apiResult';

/**
 * Payroll calculation settings (T-0251 S1), as the server rules them (`/v1/payroll/calculation-settings` and
 * `/v1/payroll/pay-groups/{id}/calculation-settings`). Pure: no React, no client.
 *
 * Three settings: the day basis (what the monthly wage is divided by for the wage of a day), the proration (how a
 * month worked in part is paid: joined or left inside it, never the unpaid days, which follow the day basis) and how
 * the days before joining are shown (T-0278 S7), which changes no net and is chosen at the run's table too. A pay
 * group that states nothing follows the company; the company that states nothing has the value the system starts
 * with. Only the values the answer lists as offered may be chosen; the screen never names another one as a choice.
 */

export type CalculationSettings = Schemas['CalculationSettings'];
export type CalculationSettingsInput = Schemas['CalculationSettingsInput'];
export type DayRules = Schemas['DayRules'];

export const SETTINGS = ['day_basis', 'proration', 'joiner_difference'] as const;
export type Setting = (typeof SETTINGS)[number];

/** The values that have words (`payroll:calc.<setting>.value.<value>`); another one (a newer server) is never offered or printed. */
const WORDED: Record<Setting, readonly string[]> = {
  day_basis: ['DAYS_30', 'CALENDAR_DAYS'],
  proration: ['CALENDAR_DAYS', 'DAY_BASIS'],
  joiner_difference: ['IN_PAY', 'OWN_LINES'],
};
export const hasWords = (setting: Setting, value: string): boolean => WORDED[setting].includes(value);

/** The value in force for the next run opened. The generated client has the joiner's as optional: without it the days before are in the pay. */
export const valueOf = (settings: CalculationSettings | DayRules, setting: Setting): string => settings[setting] ?? 'IN_PAY';

/** Not stated in this scope: a group follows the company, the company the value the system starts with. */
export const isInherited = (settings: CalculationSettings, setting: Setting): boolean =>
  (setting === 'day_basis' ? settings.day_basis_inherited : setting === 'proration' ? settings.proration_inherited : settings.joiner_difference_inherited) ?? true;

/** What the server offers for a setting, in its order, without what the screen has no words for. */
export function offeredOf(settings: CalculationSettings, setting: Setting): string[] {
  const offered: readonly string[] = (setting === 'day_basis' ? settings.offered_day_bases : setting === 'proration' ? settings.offered_prorations : settings.offered_joiner_differences) ?? [];
  return [...new Set(offered)].filter((value) => hasWords(setting, value));
}

/**
 * There is something to choose: more than one offered value, or an offered value that is not the one in force.
 * With the one offered value in force the screen only says what holds.
 */
export function hasChoice(settings: CalculationSettings, setting: Setting): boolean {
  const offered = offeredOf(settings, setting);
  return offered.length > 1 || (offered.length === 1 && offered[0] !== valueOf(settings, setting));
}

/** What a scope states per setting: a value, or null = not stated (inherited). */
export type Stated = Record<Setting, string | null>;

export const statedOf = (settings: CalculationSettings): Stated => {
  const own = (setting: Setting) => (isInherited(settings, setting) ? null : valueOf(settings, setting));
  return { day_basis: own('day_basis'), proration: own('proration'), joiner_difference: own('joiner_difference') };
};

/** What was touched: the settings that no longer say what was read. */
export const changeOf = (read: CalculationSettings, draft: Stated): Partial<Stated> => {
  const before = statedOf(read);
  return Object.fromEntries(SETTINGS.filter((setting) => draft[setting] !== before[setting]).map((setting) => [setting, draft[setting]]));
};

const INHERITED = '_inherited';

/**
 * The body of a save. It replaces everything the scope stated, so whatever the answer marks as the scope's own goes
 * back as it was read, also a setting this screen does not know (a newer server); only what was touched changes.
 */
export function inputOf(now: CalculationSettings, change: Partial<Stated>): CalculationSettingsInput {
  const read = now as unknown as Record<string, unknown>;
  const own = Object.keys(read)
    .filter((key) => key.endsWith(INHERITED) && read[key] === false)
    .map((key) => key.slice(0, -INHERITED.length));
  return { ...Object.fromEntries(own.map((name) => [name, read[name]])), ...statedOf(now), ...change } as CalculationSettingsInput;
}

/** 400 NOT_OFFERED on the name of a setting: the settings the server refused the value of. */
export function notOffered(failure: ApiFailure | null | undefined): Setting[] {
  if (!failure) return [];
  return SETTINGS.filter((setting) => failure.details.some((detail) => detail.field === setting && detail.code === 'NOT_OFFERED'));
}

/** A run was opened with other values than its group's settings say now: it keeps its own. */
export const differsFrom = (rules: DayRules, settings: CalculationSettings): Setting[] =>
  SETTINGS.filter((setting) => valueOf(rules, setting) !== valueOf(settings, setting));
