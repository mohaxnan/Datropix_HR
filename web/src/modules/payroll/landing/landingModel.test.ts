import { afterEach, describe, expect, it } from 'vitest';
import type { PayGroup } from '../payGroups/payGroupsModel';
import type { PayrollRun } from '../payrollTypes';
import { alertOf, barOf, currentMonthOf, daysOf, filterRuns, isPutOff, isWeekend, monthSteps, putOff, rowOf, rowsOf, startOf, statusOf } from './landingModel';

const TODAY = '2026-12-29';
const group = (id: string, active = true) => ({ id, legal_entity_id: 'e', name_ar: id, name_en: null, is_default: false, active }) as PayGroup;
const run = (month: string, over: Partial<PayrollRun> = {}) =>
  ({ id: `${over.pay_group_id ?? 'g'}-${month}`, month, status: 'LOCKED', is_trial: false, pay_group_id: 'g', period_start: `${month}-01`, period_end: `${month}-28`, calculated_at: 'x', ...over }) as PayrollRun;
const row = (runs: PayrollRun[], month = '2026-12', unrun: string | null = null) => rowOf(group('g'), runs, month, unrun);

describe('may the month be started', () => {
  it('follows the order of the server: earlier months first, never before a later one, never a month to come', () => {
    expect(startOf(row([]), '2026-12', TODAY)).toBe('open');
    expect(startOf(row([run('2026-11')]), '2026-12', TODAY)).toBe('open');
    expect(startOf(row([run('2026-11', { status: 'SKIPPED' })]), '2026-12', TODAY)).toBe('open');
    expect(startOf(row([run('2026-11', { status: 'APPROVED' })]), '2026-12', TODAY)).toBe('blocked');
    expect(startOf(row([run('2026-12')]), '2026-12', TODAY)).toBe('started');
    expect(startOf(row([run('2026-12')], '2026-10'), '2026-10', TODAY)).toBe('never');
    expect(startOf(row([], '2027-01'), '2027-01', TODAY)).toBe('never');
    expect(startOf(rowOf(group('g', false), [], '2026-12'), '2026-12', TODAY)).toBe('never');
  });

  it('a trial run holds its own month and no other', () => {
    expect(startOf(row([run('2026-11', { status: 'DRAFT', is_trial: true })]), '2026-12', TODAY)).toBe('open');
    expect(startOf(row([run('2026-12', { status: 'DRAFT', is_trial: true })]), '2026-12', TODAY)).toBe('started');
  });

  it('names the oldest month in the way, whether open or never run', () => {
    const open = [run('2026-10', { status: 'DRAFT' }), run('2026-11', { status: 'DRAFT' })];
    expect(alertOf(row(open), '2026-12')).toMatchObject({ kind: 'unfinished', run: { month: '2026-10' } });
    expect(alertOf(row(open, '2026-12', '2026-09'), '2026-12')).toEqual({ kind: 'unrun', month: '2026-09', closed: true });
    expect(alertOf(row([], '2026-12', '2026-11'), '2026-12')).toEqual({ kind: 'unrun', month: '2026-11', closed: false });
    // Only this month itself is unrun: that is what the start button is for.
    expect(alertOf(row([], '2026-12', '2026-12'), '2026-12')).toBeNull();
    expect(alertOf(row([...open, run('2026-12')]), '2026-12')).toBeNull();
  });
});

it('a group that is off is named only for a month it ran', () => {
  const groups = [group('g', false), group('h')];
  expect(rowsOf(groups, [run('2026-11')], '2026-12').map((item) => item.group.id)).toEqual(['h']);
  expect(rowsOf(groups, [run('2026-11')], '2026-11').map((item) => item.group.id)).toEqual(['g', 'h']);
});

it('the word of a run follows its status and its payment', () => {
  expect(statusOf(null)).toBe('none');
  expect(statusOf(null, true)).toBe('missing');
  expect(statusOf(run('2026-12', { status: 'CALCULATED' }))).toBe('preparing');
  expect(statusOf(run('2026-12', { status: 'REVIEWED' }))).toBe('review');
  expect(statusOf(run('2026-12', { status: 'SKIPPED' }))).toBe('skipped');
  expect(statusOf(run('2026-12', { nobody_to_pay: true }))).toBe('locked');
});

describe('the days', () => {
  it('four weeks around today, or around the end of another month', () => {
    const days = daysOf('2026-12', TODAY);
    expect(days).toHaveLength(28);
    expect([days[0], days[7]]).toEqual(['2026-12-22', TODAY]);
    expect(daysOf('2026-02', TODAY)[7]).toBe('2026-02-28');
    expect(days.filter(isWeekend).slice(0, 2)).toEqual(['2026-12-25', '2026-12-26']);
  });

  it('the bar is cut where the days end, and says so', () => {
    const days = daysOf('2026-12', TODAY);
    expect(barOf(days, '2026-12-01', '2026-12-31')).toEqual({ start: 1, end: 11, starts: false, ends: true });
    expect(barOf(days, '2026-12-23', '2027-03-01')).toEqual({ start: 2, end: 29, starts: true, ends: false });
  });
});

it('the month to work on, the list of a group and the months that can be shown', () => {
  const runs = [run('2026-10'), run('2026-11', { status: 'DRAFT' }), run('2026-12', { status: 'DRAFT' })];
  expect(currentMonthOf(runs, TODAY)).toBe('2026-11');
  expect(currentMonthOf([], TODAY)).toBe('2026-12');
  expect(filterRuns(runs, 'all').map(({ month }) => month)).toEqual(['2026-12', '2026-11', '2026-10']);
  expect(filterRuns(runs, 'finished').map(({ month }) => month)).toEqual(['2026-10']);
  // A skipped month was not confirmed.
  expect(filterRuns([...runs, run('2026-09', { status: 'SKIPPED' })], 'open').map(({ month }) => month)).toEqual(['2026-12', '2026-11', '2026-09']);
  expect(monthSteps('2026-12', runs, TODAY)).toEqual({ last: '2026-12', next: null, previous: '2026-11' });
  expect(monthSteps('2026-11', runs, TODAY).next).toBe('2026-12');
});

describe('"remind me later"', () => {
  afterEach(() => window.localStorage.clear());
  it('lasts for the day and for one reader', () => {
    putOff('me', TODAY);
    expect(isPutOff('me', TODAY)).toBe(true);
    expect(isPutOff('me', '2026-12-30')).toBe(false);
    expect(isPutOff('other', TODAY)).toBe(false);
    putOff('me', null);
    expect(isPutOff('me', TODAY)).toBe(false);
    putOff(null, TODAY);
    expect(isPutOff(null, TODAY)).toBe(false);
  });
});
