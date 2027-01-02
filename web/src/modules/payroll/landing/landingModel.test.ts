import { afterEach, describe, expect, it } from 'vitest';
import type { PayGroup } from '../payGroups/payGroupsModel';
import type { PayrollRun } from '../payrollTypes';
import { GROUP_STATES, NO_FILTER, type StepPeople, alertOf, barOf, currentMonthOf, daysAfter, daysOf, daysToPay, employeesIn, employeesOf, filterRuns, hasState, isPutOff, mayBeLate, storedHealth, isWeekend, monthSteps, monthStepsOf, monthsOver, nextStartOf, putOff, readGroupState, rowOf, rowsOf, startOf, statusOf, stepPeopleOf } from './landingModel';

const TODAY = '2026-12-29';
const group = (id: string, active = true) => ({ id, legal_entity_id: 'e', name_ar: id, name_en: null, is_default: false, active }) as PayGroup;
const run = (month: string, over: Partial<PayrollRun> = {}) =>
  ({ id: `${over.pay_group_id ?? 'g'}-${month}`, month, status: 'LOCKED', is_trial: false, pay_group_id: 'g', period_start: `${month}-01`, period_end: `${month}-28`, calculated_at: 'x', ...over }) as PayrollRun;
const row = (runs: PayrollRun[], month = '2026-12', ...unrun: string[]) => rowOf(group('g'), runs, month, unrun);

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
    expect(alertOf(row(open, '2026-12', '2026-09'), '2026-12')).toEqual({ kind: 'unrun', month: '2026-09', closed: true, more: [] });
    expect(alertOf(row([], '2026-12', '2026-11'), '2026-12')).toEqual({ kind: 'unrun', month: '2026-11', closed: false, more: [] });
    // The later ones go with it.
    expect(alertOf(row([], '2026-12', '2026-10', '2026-11'), '2026-12')).toMatchObject({ month: '2026-10', more: ['2026-11'] });
    // Only this month itself is unrun: that is what the start button is for.
    expect(alertOf(row([], '2026-12', '2026-12'), '2026-12')).toBeNull();
    expect(alertOf(row([...open, run('2026-12')]), '2026-12')).toBeNull();
  });
});

describe('how near the pay day is', () => {
  const left = (runs: PayrollRun[], payDate: string | null, month = '2026-12', unrun: string | null = null, employees: number | null = null) => daysToPay(row(runs, month, ...(unrun ? [unrun] : [])), payDate, month, TODAY, employees);
  const draft = [run('2026-12', { status: 'DRAFT' })];

  it('is said from three days before, on the day, and after it', () => {
    expect([left(draft, '2027-01-02'), left(draft, '2027-01-01'), left(draft, TODAY), left(draft, '2026-12-27')]).toEqual([null, 3, 0, -2]);
    expect(left(draft, null)).toBeNull();
  });

  it('is said of a month that is not finished or not paid, and of no other', () => {
    expect(left([], '2026-12-27')).toBe(-2);
    expect(left([run('2026-12', { status: 'REVIEWED' })], '2026-12-27')).toBe(-2);
    const paid = (state: string) => run('2026-12', { payment: { state } } as Partial<PayrollRun>);
    expect(left([paid('NOT_STARTED')], '2026-12-27')).toBe(-2);
    // Nothing is claimed about a payment nobody follows.
    for (const done of [paid('DONE'), run('2026-12'), run('2026-12', { nobody_to_pay: true }), run('2026-12', { status: 'SKIPPED' })]) expect(left([done], '2026-12-27')).toBeNull();
  });

  it('a month never run is late only when it has people to pay (q1084-3)', () => {
    expect(left([], '2026-11-27', '2026-11')).toBeNull();
    expect(left([], '2026-11-27', '2026-11', '2026-10')).toBeNull();
    expect(left([], '2026-11-27', '2026-11', '2026-11')).toBe(-32);
    expect(left([], '2026-12-27', '2026-12', null, 0)).toBeNull();
    expect(left([], '2026-12-27', '2026-12', null, 4)).toBe(-2);
    expect(daysToPay(rowOf(group('g'), [], '2026-12', [], true), '2026-12-27', '2026-12', TODAY)).toBeNull();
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
  it('about six weeks with today in the middle, or another month whole', () => {
    const days = daysOf('2026-12', TODAY);
    expect(days).toHaveLength(43);
    expect([days[0], days[21], days[42]]).toEqual(['2026-12-08', TODAY, '2027-01-19']);
    expect(daysOf('2026-02', TODAY)[12]).toBe('2026-02-01');
    // The longest month is whole in them too.
    expect(daysOf('2026-01', TODAY)).toEqual(expect.arrayContaining(['2026-01-01', '2026-01-31']));
    expect(days.filter(isWeekend).slice(0, 2)).toEqual(['2026-12-11', '2026-12-12']);
  });

  it('the bar is cut where the days end, and says so', () => {
    const days = daysOf('2026-12', TODAY);
    expect(barOf(days, '2026-12-01', '2026-12-31')).toEqual({ start: 1, end: 25, starts: false, ends: true });
    expect(barOf(days, '2026-12-23', '2027-03-01')).toEqual({ start: 16, end: 44, starts: true, ends: false });
    // What comes after a period begins the next day and has no end in sight; nothing where the period reaches over the days.
    const after = daysAfter(days, '2026-12-31')!;
    expect(barOf(days, after.from, after.to)).toEqual({ start: 25, end: 44, starts: true, ends: false });
    expect(daysAfter(days, '2027-01-19')).toBeNull();
  });
});

it('the month to work on, the list of a group and the months that can be shown', () => {
  const runs = [run('2026-10'), run('2026-11', { status: 'DRAFT' }), run('2026-12', { status: 'DRAFT' })];
  expect(currentMonthOf(runs, TODAY)).toBe('2026-11');
  expect(currentMonthOf([], TODAY)).toBe('2026-12');
  expect(filterRuns(runs, NO_FILTER).map(({ month }) => month)).toEqual(['2026-12', '2026-11', '2026-10']);
  expect(filterRuns(runs, { ...NO_FILTER, state: 'confirmed' }).map(({ month }) => month)).toEqual(['2026-10']);
  // A skipped month was not confirmed.
  expect(filterRuns([...runs, run('2026-09', { status: 'SKIPPED' })], { ...NO_FILTER, state: 'confirmed' }).map(({ month }) => month)).toEqual(['2026-10']);
  expect(filterRuns([...runs, run('2026-09', { status: 'SKIPPED' })], { ...NO_FILTER, state: 'skipped' }).map(({ month }) => month)).toEqual(['2026-09']);
  expect(monthSteps('2026-12', runs, TODAY)).toEqual({ last: '2026-12', next: null, previous: '2026-11' });
  expect(monthSteps('2026-11', runs, TODAY).next).toBe('2026-12');
});

it('runs are filtered by month too, both ends included', () => {
  const runs = ['2026-08', '2026-09', '2026-10', '2026-11'].map((month) => run(month));
  const of = (from: string, to: string) => filterRuns(runs, { ...NO_FILTER, from, to }).map(({ month }) => month);
  expect(of('2026-09', '2026-10')).toEqual(['2026-10', '2026-09']);
  expect(of('2026-10', '')).toEqual(['2026-11', '2026-10']);
  expect(of('2026-10', '2026-09')).toEqual([]);
});

it('the next month is offered once this one is finished, and no month further on', () => {
  const next = (runs: PayrollRun[], month = '2026-12') => nextStartOf(row(runs, month), month, TODAY);
  expect(next([run('2026-12')])).toBe('2027-01');
  expect(next([run('2026-12', { status: 'SKIPPED' })])).toBe('2027-01');
  expect(next([run('2026-12', { status: 'APPROVED' })])).toBeNull();
  expect(next([])).toBeNull();
  expect(next([run('2026-12'), run('2027-01', { status: 'DRAFT' })])).toBeNull();
  expect(next([run('2026-11')], '2026-11')).toBeNull();
});

it('the months stand over their own days', () => {
  expect(monthsOver(['2026-12-30', '2026-12-31', '2027-01-01'])).toEqual([{ month: '2026-12', start: 1, end: 3 }, { month: '2027-01', start: 3, end: 4 }]);
});

it('the steps of a month count only for the run they were said of', () => {
  const steps = new Map([['g', { runId: 'g-2026-12', attendance: 'DONE' as const, collected: true }]]);
  expect(monthStepsOf(row([run('2026-12')]), steps)?.collected).toBe(true);
  expect(monthStepsOf(row([]), steps)).toBeNull();
  expect(monthStepsOf(row([run('2026-12', { id: 'another' })]), steps)).toBeNull();
  // Since T-0280 the server speaks of a trial run too.
  expect(monthStepsOf(row([run('2026-12', { is_trial: true })]), steps)).not.toBeNull();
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

describe('the filter by state', () => {
  const statesOf = (...args: Parameters<typeof row>) => GROUP_STATES.filter((state) => hasState(row(...args), args[1] ?? '2026-12', state));

  it('takes the word of the chip, and beside it an earlier month that is not finished', () => {
    expect(statesOf([])).toEqual(['none']);
    expect(statesOf([run('2026-11', { status: 'DRAFT' })])).toEqual(['late', 'none']);
    expect(statesOf([], '2026-12', '2026-11')).toEqual(['late', 'none']);
    expect(statesOf([run('2026-12', { status: 'CALCULATED' })])).toEqual(['preparing']);
    expect(statesOf([run('2026-12', { status: 'APPROVED' })])).toEqual(['review']);
    // Three states behind one word.
    expect(statesOf([run('2026-12')])).toEqual(['confirmed']);
    expect(statesOf([run('2026-12', { nobody_to_pay: true })])).toEqual(['confirmed']);
    expect(statesOf([run('2026-12', { status: 'SKIPPED' })])).toEqual(['skipped']);
    expect(statesOf([run('2026-12')], '2026-10')).toEqual(['missing']);
  });

  it('a month that could not be read is not called late', () => {
    expect(hasState(rowOf(group('g'), [], '2026-12', [], true), '2026-12', 'late')).toBe(false);
  });

  it('is read from the address; an unknown one is none', () => {
    expect(readGroupState('?state=review')).toBe('review');
    expect(readGroupState('?state=x')).toBeNull();
    expect(readGroupState('')).toBeNull();
  });
});

it('late or not is unsure only without a run, without an earlier open month, and where the answer is missing', () => {
  expect(mayBeLate(row([]), '2026-12', true)).toBe(true);
  expect(mayBeLate(row([]), '2026-12', false)).toBe(false);
  expect(mayBeLate(row([run('2026-12')]), '2026-12', true)).toBe(false);
  expect(mayBeLate(row([run('2026-11', { status: 'DRAFT' })]), '2026-12', true)).toBe(false);
  expect(mayBeLate(row([run('2027-01')]), '2026-12', true)).toBe(true);
});

it('the people of a group: the calculation, else the count of the month; a sum says what is not in it', () => {
  const people = new Map([['g', 7]]);
  expect(employeesOf(row([]), people)).toBe(7);
  expect(employeesOf(row([run('2026-12', { status: 'DRAFT', calculated_at: null, employee_count: 0 })]), people)).toBe(7);
  expect(employeesOf(row([run('2026-12', { employee_count: 5 })]), people)).toBe(5);
  expect(employeesOf(row([]), null)).toBeNull();
  expect(employeesIn([row([]), row([run('2026-12', { employee_count: 5 })])], people)).toEqual({ count: 12, missing: [], old: 0, skipped: 0 });
  expect(employeesIn([], null).count).toBe(0);
  // What is not known is left out by name, and is never a zero.
  const off = rowOf(group('off', false), [], '2026-12');
  expect(employeesIn([row([]), off], people)).toEqual({ count: 7, missing: [off], old: 0, skipped: 0 });
  expect(employeesIn([off], people).count).toBeNull();
  // A skipped month pays nobody, whatever was calculated before.
  const skipped = row([run('2026-12', { status: 'SKIPPED', employee_count: 5 })]);
  expect(employeesOf(skipped, people)).toBeNull();
  expect(employeesIn([row([]), skipped], people)).toEqual({ count: 7, missing: [], old: 0, skipped: 1 });
  expect(employeesIn([row([run('2026-12', { status: 'CALCULATED', employee_count: 5, needs_recalculation: true })])], people)).toMatchObject({ count: 5, old: 1 });
});

it('the person of a step is named only for the run the server speaks of, and where something can be done', () => {
  const of = (runId: string | null) => new Map<string, StepPeople>([['g', { runId, people: [], count: 1 }]]);
  const draft = run('2026-12', { status: 'DRAFT' });
  expect(stepPeopleOf(row([]), '2026-12', TODAY, of(null))).not.toBeNull();
  expect(stepPeopleOf(row([draft]), '2026-12', TODAY, of(draft.id))).not.toBeNull();
  expect(stepPeopleOf(row([draft]), '2026-12', TODAY, of('another'))).toBeNull();
  expect(stepPeopleOf(row([{ ...draft, is_trial: true }]), '2026-12', TODAY, of(draft.id))).not.toBeNull();
  expect(stepPeopleOf(row([run('2026-11', { status: 'DRAFT' })]), '2026-12', TODAY, of(null))).toBeNull();
  expect(stepPeopleOf(row([]), '2026-12', TODAY, new Map())).toBeNull();
});

it('the salaries in order, over every group that is calculated: what is not in it is named, and a month behind counts (q1133-3)', () => {
  const at = (day: string) => `2026-12-${day}T08:00:00Z`;
  const one = (stopped: number, day: string) => ({ people_count: 10, stopped_count: stopped, calculated_at: at(day) });
  const draft = (id: string) => [run('2026-12', { pay_group_id: id, status: 'CALCULATED' })];
  const rows = [rowOf(group('a'), draft('a'), '2026-12'), rowOf(group('b'), draft('b'), '2026-12'), rowOf(group('c'), [], '2026-12', ['2026-12'])];
  const people = new Map([['a', 10], ['b', 10], ['c', 3]]);
  const health = new Map([['a', one(1, '20')], ['b', one(0, '12')], ['c', null]]);
  expect(storedHealth(rows, health, people, '2026-12')).toEqual({ people: 20, stopped: 1, at: at('12'), missing: [group('c')], trial: [], closed: [], behind: 0 });
  // A trial pays nobody, and a closed run is not counted any more: both are named, not counted (q1141-1, -3).
  const trial = rowOf(group('b'), [run('2026-12', { pay_group_id: 'b', status: 'CALCULATED', is_trial: true })], '2026-12');
  const locked = rowOf(group('c'), [run('2026-12', { pay_group_id: 'c' })], '2026-12');
  expect(storedHealth([rows[0]!, trial, locked], health, people, '2026-12')).toMatchObject({ people: 10, stopped: 1, missing: [], trial: [group('b')], closed: [group('c')] });
  expect(storedHealth([trial], health, people, '2026-12')).toBeNull();
  // Nobody is paid by it, so it is not missing; the month of the page itself is not an earlier one.
  expect(storedHealth(rows, health, new Map([['c', 0]]), '2026-12')?.missing).toEqual([]);
  expect(storedHealth([...rows.slice(0, 2), rowOf(group('c'), [], '2026-12', ['2026-10', '2026-12'])], health, people, '2026-12')?.behind).toBe(1);
  expect(storedHealth(rows, new Map([['a', null]]), people, '2026-12')).toBeNull();
});
