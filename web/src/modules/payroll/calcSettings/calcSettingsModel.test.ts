import { describe, expect, it } from 'vitest';
import type { ApiFailure } from '@/lib/apiResult';
import { PAYROLL_PATHS, readGroupQuery } from '../paths';
import { type CalculationSettings, changeOf, differsFrom, hasChoice, hasWords, holdsWith, inputOf, notOffered, offeredOf, pairRefused, reachedBy, type Setting, SETTINGS, statedOf, takesParts } from './calcSettingsModel';

const GROUP = '9d100000-0000-4000-8000-000000000001';

const settings = (over: Partial<CalculationSettings> = {}): CalculationSettings => ({
  pay_group_id: null,
  day_basis: 'DAYS_30',
  day_basis_inherited: true,
  proration: 'CALENDAR_DAYS',
  proration_inherited: true,
  offered_day_bases: ['DAYS_30'],
  offered_prorations: ['CALENDAR_DAYS'],
  ...over,
});

const failure = (details: ApiFailure['details'], code = 'VALIDATION_FAILED'): ApiFailure => ({ kind: 'error', code, requestId: null, details });

describe('payroll calculation settings, as the server rules them (T-0251 S1)', () => {
  it('offers only what the answer lists, in its order, and never a value without words', () => {
    expect(offeredOf(settings(), 'day_basis')).toEqual(['DAYS_30']);
    const more = settings({ offered_day_bases: ['CALENDAR_DAYS', 'DAYS_30', 'CALENDAR_DAYS', 'WORKING_DAYS' as never] });
    expect(offeredOf(more, 'day_basis')).toEqual(['CALENDAR_DAYS', 'DAYS_30']);
    expect(hasWords('day_basis', 'WORKING_DAYS')).toBe(false);
    // The same code means another thing per setting.
    expect(hasWords('proration', 'DAY_BASIS')).toBe(true);
    expect(hasWords('day_basis', 'DAY_BASIS')).toBe(false);
  });

  it('asks for a choice only when there is one', () => {
    expect(hasChoice(settings(), 'day_basis')).toBe(false);
    expect(hasChoice(settings(), 'proration')).toBe(false);
    expect(hasChoice(settings({ offered_day_bases: ['DAYS_30', 'CALENDAR_DAYS'] }), 'day_basis')).toBe(true);
    // The value in force is not offered any more: the one offered value is a choice.
    expect(hasChoice(settings({ day_basis: 'CALENDAR_DAYS', day_basis_inherited: false }), 'day_basis')).toBe(true);
    expect(hasChoice(settings({ offered_prorations: [] }), 'proration')).toBe(false);
  });

  it('a save states both settings: what is inherited is sent as null and stays inherited', () => {
    const own = settings({ pay_group_id: GROUP, day_basis: 'CALENDAR_DAYS', day_basis_inherited: false });
    expect(statedOf(own)).toEqual({ day_basis: 'CALENDAR_DAYS', proration: null, joiner_difference: null, paid_leave_difference: null, salary_change_in_month: null });
    expect(inputOf(own, {})).toEqual({ day_basis: 'CALENDAR_DAYS', proration: null, joiner_difference: null, paid_leave_difference: null, salary_change_in_month: null, expected_version: 0 });
    expect(inputOf(own, { day_basis: null })).toEqual({ day_basis: null, proration: null, joiner_difference: null, paid_leave_difference: null, salary_change_in_month: null, expected_version: 0 });
    expect(changeOf(own, statedOf(own))).toEqual({});
    expect(changeOf(own, statedOf(settings()))).toEqual({ day_basis: null });
    // How the days before joining are shown goes along, or the save would clear it (s6b-2).
    const joiner = settings({ joiner_difference: 'OWN_LINES', joiner_difference_inherited: false });
    expect(inputOf(joiner, {})).toEqual({ day_basis: null, proration: null, joiner_difference: 'OWN_LINES', paid_leave_difference: null, salary_change_in_month: null, expected_version: 0 });
  });

  it('a setting this screen does not know goes back as it was read when the scope states it, and is left out when it is inherited', () => {
    const newer = { ...settings({ proration_inherited: false }), later_rule: 'X', later_rule_inherited: false, other_rule: 'Y', other_rule_inherited: true } as CalculationSettings;
    expect(inputOf(newer, { joiner_difference: 'OWN_LINES' })).toEqual({ day_basis: null, proration: 'CALENDAR_DAYS', joiner_difference: 'OWN_LINES', paid_leave_difference: null, salary_change_in_month: null, later_rule: 'X', expected_version: 0 });
  });

  it('reads the refusal of a value that is not offered from its field', () => {
    expect(notOffered(failure([{ field: 'day_basis', code: 'NOT_OFFERED' }]))).toEqual(['day_basis']);
    expect(notOffered(failure([{ field: 'proration', code: 'NOT_OFFERED' }, { field: 'day_basis', code: 'NOT_OFFERED' }]))).toEqual(['day_basis', 'proration']);
    expect(notOffered(failure([{ field: 'day_basis', code: 'INVALID' }]))).toEqual([]);
    expect(notOffered(null)).toEqual([]);
  });

  it('tells a run that kept other values from one that agrees with the settings', () => {
    expect(differsFrom({ day_basis: 'DAYS_30', proration: 'CALENDAR_DAYS' }, settings())).toEqual([]);
    expect(differsFrom({ day_basis: 'DAYS_30', proration: 'CALENDAR_DAYS' }, settings({ day_basis: 'CALENDAR_DAYS', proration: 'DAY_BASIS' }))).toEqual(['day_basis', 'proration']);
  });

  it('the way the worked days are counted is a part of the proration, and no other change drops it (T-0287)', () => {
    const fixed = (days: number) => ({ by: 'FIXED', days }) as const;
    const calendar = { by: 'CALENDAR', days: null } as const;
    const parts = settings({ proration: 'BY_PARTS', proration_inherited: false, worked_days: fixed(26), offered_prorations: ['CALENDAR_DAYS', 'BY_PARTS'], offered_worked_days: [calendar, fixed(26), fixed(99)] });
    // A number without words is not offered.
    expect(offeredOf(parts, 'proration')).toEqual(['CALENDAR_DAYS', 'BY_PARTS', 'BY_PARTS_26']);
    expect(statedOf(parts).proration).toBe('BY_PARTS_26');
    expect(inputOf(parts, { joiner_difference: 'OWN_LINES' })).toMatchObject({ proration: 'BY_PARTS', worked_days: fixed(26), joiner_difference: 'OWN_LINES' });
    expect(inputOf(parts, { proration: 'BY_PARTS' })).toMatchObject({ proration: 'BY_PARTS', worked_days: calendar });
    // The server takes them with BY_PARTS only.
    expect(inputOf(parts, { proration: 'CALENDAR_DAYS' })).not.toHaveProperty('worked_days');
    expect(inputOf(parts, { proration: null })).not.toHaveProperty('worked_days');
    // Another number alone is a change, for the run and for the open runs.
    const run = { run_id: 'r', follows_day_basis: true, follows_proration: true } as NonNullable<CalculationSettings['open_runs']>[number];
    expect(differsFrom({ day_basis: 'DAYS_30', proration: 'BY_PARTS', worked_days: calendar }, parts)).toEqual(['proration']);
    expect(reachedBy({ ...parts, open_runs: [run] }, { proration: 'BY_PARTS' }, null).settings).toEqual(['proration']);
  });

  it.each(SETTINGS)('a change of %s alone leaves every other setting as it was read (T-0287)', (setting) => {
    // Every setting stated by the scope, and another value for each.
    const other: Record<Setting, string> = { day_basis: 'CALENDAR_DAYS', proration: 'DAY_BASIS', joiner_difference: 'IN_PAY', paid_leave_difference: 'IN_PAY', salary_change_in_month: 'WHOLE_MONTH' };
    const stated = { day_basis: 'DAYS_30', proration: 'BY_PARTS', joiner_difference: 'OWN_LINES', paid_leave_difference: 'OWN_LINES', salary_change_in_month: 'FROM_ITS_DAY' } as const;
    const worked = { by: 'FIXED', days: 26 } as const;
    const read = settings({ ...stated, ...Object.fromEntries(SETTINGS.map((one) => [`${one}_inherited`, false])), worked_days: worked, version: 7 });
    for (const value of [other[setting], null]) {
      const { worked_days: days, ...sent } = inputOf(read, { [setting]: value });
      expect(sent).toEqual({ ...stated, [setting]: value, expected_version: 7 });
      // The count of the worked days goes along with BY_PARTS, and only with it.
      expect(days).toEqual(setting === 'proration' ? undefined : worked);
    }
  });

  it('by parts does not go with a day of 24 or 26 days, wherever each of them is stated (T-0287)', () => {
    expect(['DAYS_24', 'DAYS_26', 'DAYS_30', 'CALENDAR_DAYS'].map(takesParts)).toEqual([false, false, true, true]);
    const own = settings({ day_basis: 'DAYS_26', day_basis_inherited: false });
    const nothing = { ...statedOf(own), day_basis: null };
    expect(holdsWith(own, statedOf(own), null, 'day_basis')).toBe('DAYS_26');
    expect(holdsWith(own, nothing, settings({ day_basis: 'DAYS_24' }), 'day_basis')).toBe('DAYS_24');
    // The company's value is not known: nothing is claimed.
    expect(holdsWith(own, nothing, null, 'day_basis')).toBeNull();
    expect(pairRefused(failure([{ field: 'proration', code: 'PAIR_NOT_OFFERED' }]))).toBe(true);
    expect(notOffered(failure([{ field: 'proration', code: 'PAIR_NOT_OFFERED' }]))).toEqual([]);
    expect(notOffered(failure([{ field: 'worked_days', code: 'NOT_OFFERED' }]))).toEqual(['proration']);
  });

  it('keeps the pay group of the page in the address', () => {
    expect(PAYROLL_PATHS.payGroup(GROUP)).toBe(`/payroll/pay-groups/${GROUP}`);
    expect(PAYROLL_PATHS.payGroup(GROUP, 'people')).toBe(`/payroll/pay-groups/${GROUP}?part=people`);
    expect(readGroupQuery(`?group=${GROUP}`)).toBe(GROUP);
    expect(readGroupQuery('?group=x')).toBeNull();
    expect(PAYROLL_PATHS.newRun('e', '2026-11')).toBe('/payroll/runs?entity=e&new=2026-11');
    expect(PAYROLL_PATHS.newRun('e', '2026-11', GROUP)).toBe(`/payroll/runs?entity=e&group=${GROUP}&new=2026-11`);
  });
});
