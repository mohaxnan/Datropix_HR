import type { Schemas } from '@datropix/api-client';
import type { ApiFailure } from '@/lib/apiResult';

/**
 * Payroll calculation settings (T-0251 S1), as the server rules them (`/v1/payroll/calculation-settings` and
 * `/v1/payroll/pay-groups/{id}/calculation-settings`). Pure: no React, no client.
 *
 * Five settings: the day basis (what the monthly wage is divided by for the wage of a day), the proration (how a
 * month worked in part is paid: joined or left inside it, never the unpaid days, which follow the day basis), and how
 * the days before joining (T-0278 S7) and the days of annual leave (T-0280 S7) are shown, which changes no net; and what a salary that
 * changes inside the month pays for the days before (T-0280 S7), which changes it. These three are chosen at the run's table too. A pay
 * group that states nothing follows the company; the company that states nothing has the value the system starts
 * with. Only the values the answer lists as offered may be chosen; the screen never names another one as a choice.
 *
 * The proration BY_PARTS (T-0287) has a part of its own, how the worked days are counted (`worked_days`), stated and inherited with
 * it. Here the two are one value: BY_PARTS = by the calendar, BY_PARTS_26 = at most 26 days ({@link partsOf}, {@link statedParts}).
 */

export type CalculationSettings = Schemas['CalculationSettings'];
export type CalculationSettingsInput = Schemas['CalculationSettingsInput'];
export type DayRules = Schemas['DayRules'];

export const SETTINGS = ['day_basis', 'proration', 'joiner_difference', 'paid_leave_difference', 'salary_change_in_month'] as const;
export type Setting = (typeof SETTINGS)[number];

/** The values that have words (`payroll:calc.<setting>.value.<value>`); another one (a newer server) is never offered or printed. */
const WORDED: Record<Setting, readonly string[]> = {
  day_basis: ['DAYS_30', 'CALENDAR_DAYS', 'DAYS_24', 'DAYS_26'],
  proration: ['CALENDAR_DAYS', 'DAY_BASIS', 'BY_PARTS', 'BY_PARTS_24', 'BY_PARTS_26', 'BY_PARTS_30'],
  joiner_difference: ['IN_PAY', 'OWN_LINES'],
  paid_leave_difference: ['IN_PAY', 'OWN_LINES'],
  salary_change_in_month: ['WHOLE_MONTH', 'FROM_ITS_DAY'],
};
export const hasWords = (setting: Setting, value: string): boolean => WORDED[setting].includes(value);

export type WorkedDays = Schemas['WorkedDays'];
const BY_PARTS = 'BY_PARTS';
export const isByParts = (proration: string): boolean => proration === BY_PARTS || proration.startsWith(`${BY_PARTS}_`);
const partsOf = (worked: WorkedDays | null | undefined): string => (worked?.by === 'FIXED' ? `${BY_PARTS}_${worked.days}` : BY_PARTS);
/** The fixed number of worked days in a value of `proration`; null = the calendar. */
export const workedDaysIn = (proration: string): number | null => Number(/^BY_PARTS_(\d+)$/.exec(proration)?.[1] ?? 0) || null;
/** The two fields of the server behind a value of `proration`. The worked days are sent with BY_PARTS only. */
export function statedParts(proration: string): { proration: Schemas['Proration']; worked_days?: WorkedDays } {
  if (!isByParts(proration)) return { proration: proration as Schemas['Proration'] };
  const days = workedDaysIn(proration);
  return { proration: BY_PARTS, worked_days: days === null ? { by: 'CALENDAR', days: null } : { by: 'FIXED', days } };
}

/** The value in force for the next run opened. The newer settings are optional in the generated client: without them their built-in value holds. */
export const valueOf = (settings: CalculationSettings | DayRules, setting: Setting): string =>
  setting === 'proration' && settings.proration === BY_PARTS ? partsOf(settings.worked_days) : (settings[setting] ?? (setting === 'salary_change_in_month' ? 'WHOLE_MONTH' : 'IN_PAY'));

/** Not stated in this scope: a group follows the company, the company the value the system starts with. */
export const isInherited = (settings: CalculationSettings, setting: Setting): boolean =>
  settings[`${setting}_inherited`] ?? true;

const OFFERED = {
  day_basis: 'offered_day_bases',
  proration: 'offered_prorations',
  joiner_difference: 'offered_joiner_differences',
  paid_leave_difference: 'offered_paid_leave_differences',
  salary_change_in_month: 'offered_salary_changes_in_month',
} as const satisfies Record<Setting, keyof CalculationSettings>;

/** What the server offers for a setting, in its order, without what the screen has no words for. */
export function offeredOf(settings: CalculationSettings, setting: Setting): string[] {
  const offered: readonly string[] = settings[OFFERED[setting]] ?? [];
  // Each way to count the worked days is a value of its own.
  const ways = (settings.offered_worked_days ?? []).map(partsOf);
  const values = setting === 'proration' ? offered.flatMap((value) => (value === BY_PARTS ? ways : [value])) : offered;
  return [...new Set(values)].filter((value) => hasWords(setting, value));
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
  return { day_basis: own('day_basis'), proration: own('proration'), joiner_difference: own('joiner_difference'), paid_leave_difference: own('paid_leave_difference'), salary_change_in_month: own('salary_change_in_month') };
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
  const stated = { ...statedOf(now), ...change };
  return {
    ...Object.fromEntries(own.map((name) => [name, read[name]])),
    ...stated,
    ...(stated.proration ? statedParts(stated.proration) : {}),
    expected_version: now.version ?? 0,
  } as CalculationSettingsInput;
}

const isRefused = (failure: ApiFailure | null | undefined, field: string, code: string): boolean => !!failure?.details.some((detail) => detail.field === field && detail.code === code);

/** 400 NOT_OFFERED on the name of a setting: the settings the server refused the value of. */
export function notOffered(failure: ApiFailure | null | undefined): Setting[] {
  return SETTINGS.filter((setting) => isRefused(failure, setting, 'NOT_OFFERED') || (setting === 'proration' && isRefused(failure, 'worked_days', 'NOT_OFFERED')));
}

/** 400 PAIR_NOT_OFFERED: BY_PARTS with a day of 24 or 26 days, here or in a pay group that follows this scope. */
export const pairRefused = (failure: ApiFailure | null | undefined): boolean => isRefused(failure, 'proration', 'PAIR_NOT_OFFERED');

/** The server takes BY_PARTS with this day basis (`pair_is_offered` in calculation_settings.rs). */
export const takesParts = (basis: string): boolean => (fixedDays(basis) ?? 30) >= 30;

/** What holds once `draft` is saved; `above`: the settings where it states nothing, null = not known. */
export function holdsWith(settings: CalculationSettings, draft: Stated, above: CalculationSettings | null, setting: Setting): string | null {
  return draft[setting] ?? (above ? valueOf(above, setting) : isInherited(settings, setting) ? valueOf(settings, setting) : null);
}

/** A run was opened with other values than its group's settings say now: it keeps its own. */
export const differsFrom = (rules: DayRules, settings: CalculationSettings): Setting[] =>
  SETTINGS.filter((setting) => valueOf(rules, setting) !== valueOf(settings, setting));

/** A fixed number of days, the same in every month. */
export const fixedDays = (basis: string): number | null => Number(/^DAYS_(\d+)$/.exec(basis)?.[1] ?? 0) || null;

/** Halalas: the full wage of the employee in the example. */
export const EXAMPLE_WAGE = 600_000;
const perDay = (days: number) => Math.round(EXAMPLE_WAGE / days);

export interface DayExample {
  /** Each length of month with its own amounts; `days` null = every month. */
  rows: Array<{ days: number | null; takenOff: number; added: number }>;
  /** The basis alone would take off more than 1 / 30 of the wage; the run lowers it. `months` null = in every month; `days` = the month of the amounts. */
  above: { months: number[] | null; days: number; divisor: number; high: number; low: number } | null;
  /** A day added and an hour of overtime are worth more than with 30 days; `months` as above. */
  dearer: boolean;
  /** In a month of 31 days a day taken off is less than with 30. */
  cheaper: boolean;
}

/** What a day costs and gives under a day basis, for the employee of the example: only the divisors the server sends. */
export function dayExample(settings: CalculationSettings, basis: string): DayExample | null {
  const cost = settings.day_basis_choices?.find((one) => one.day_basis === basis)?.day_cost;
  const months = cost?.by_month.filter(({ days_in_month: days }) => days !== 29) ?? [];
  const first = months[0];
  if (!cost || !first) return null;
  const same = cost.by_month.every((one) => one.taken_off === first.taken_off && one.added === first.added);
  const worst = cost.by_month.filter(({ days_in_month: days }) => cost.months.includes(days)).sort((a, b) => a.chosen - b.chosen)[0];
  return {
    rows: (same ? [first] : months).map((one) => ({ days: same ? null : one.days_in_month, takenOff: perDay(one.taken_off), added: perDay(one.added) })),
    above:
      cost.deducted_above_thirtieth && worst
        ? { months: cost.months.length === cost.by_month.length ? null : [...cost.months], days: worst.days_in_month, divisor: worst.chosen, high: perDay(worst.chosen), low: perDay(worst.taken_off) }
        : null,
    dearer: cost.by_month.some(({ added }) => added < 30),
    cheaper: cost.by_month.some(({ taken_off: off }) => off > 30),
  };
}

/** The work hours of a day in the example of an hour. */
export const EXAMPLE_HOURS = 8;
/** An hour of the example: the full wage by the days, by the hours. `days`: of the month, null = every month alike. */
export interface HourExample {
  days: number | null;
  /** An hour or a part of it taken off. */
  takenOff: { divisor: number; amount: number };
  /** An overtime hour, before what the law adds to it. */
  added: { divisor: number; amount: number };
}

/** What an hour costs and gives with the day basis that is in force: only the divisors the server sends. Empty: it sends none. */
export function hourExample(settings: CalculationSettings): HourExample[] {
  const months = settings.day_basis_choices?.find((one) => one.day_basis === settings.day_basis)?.day_cost.by_month ?? [];
  const hour = (divisor: number) => ({ divisor, amount: Math.round(EXAMPLE_WAGE / (divisor * EXAMPLE_HOURS)) });
  const rows = months.map((one) => ({ days: one.days_in_month, takenOff: hour(one.taken_off), added: hour(one.added) }));
  const [first] = rows;
  const same = first && rows.every((one) => one.takenOff.divisor === first.takenOff.divisor && one.added.divisor === first.added.divisor);
  return same ? [{ ...first, days: null }] : rows;
}

export type OpenRun = NonNullable<CalculationSettings['open_runs']>[number];
/** The settings an open run that was never locked takes; the others count for the runs created after the change. */
const FOLLOWED = { day_basis: 'follows_day_basis', proration: 'follows_proration' } as const;
const isFollowed = (setting: Setting): setting is keyof typeof FOLLOWED => setting in FOLLOWED;

/** What `change` does to open runs. `mixed`: one of them does not take every one of `settings`, because its group states its own. */
export interface Reach {
  runs: OpenRun[];
  settings: Setting[];
  mixed: boolean;
}

/** The open runs that `change` reaches, and what of it they take. `above`: the settings that hold where this scope states nothing; null = not known. */
export function reachedBy(now: CalculationSettings, change: Partial<Stated>, above: CalculationSettings | null): Reach {
  const moved = SETTINGS.filter((setting) => {
    if (!isFollowed(setting) || change[setting] === undefined) return false;
    const after = change[setting] ?? (above ? valueOf(above, setting) : null);
    return after !== valueOf(now, setting);
  });
  const takes = (run: OpenRun, setting: Setting) => isFollowed(setting) && run[FOLLOWED[setting]];
  const runs = (now.open_runs ?? []).filter((run) => moved.some((setting) => takes(run, setting)));
  const settings = moved.filter((setting) => runs.some((run) => takes(run, setting)));
  return { runs, settings, mixed: runs.some((run) => !settings.every((setting) => takes(run, setting))) };
}

/** This run takes the setting when it is calculated again. */
export const takesSetting = (settings: CalculationSettings, runId: string, setting: Setting): boolean =>
  isFollowed(setting) && (settings.open_runs ?? []).some((run) => run.run_id === runId && run[FOLLOWED[setting]]);
