import { describe, expect, it } from 'vitest';
import type { ApiFailure } from '@/lib/apiResult';
import type { PayrollRun } from '../../payrollTypes';
import type { Salary } from './salaryApi';
import { type Terms, type Typed, beforeTheDate, countsInRun, effectsOf, effectsOfMonths, goesOn, isChanged, movedEnds, movedParts, newParts, newTotal, partsOf, paysWhatWasSent, readAmount, refusalOf, toInput } from './salaryModel';

const transport = { id: 'a-1', code: 'TRANSPORT', name_ar: 'بدل النقل', name_en: 'Transport allowance', amount: 50_000, effective_from: '2026-01-01', effective_to: null };
const phone = { ...transport, id: 'a-2', code: 'PHONE', name_ar: 'بدل الاتصال', name_en: 'Phone allowance', amount: 30_000 };
const salary: Salary = {
  employee_id: 'e-1',
  on: '2027-03-10',
  contract_id: 'c-1',
  basic_salary: 800_000,
  housing_allowance: 200_000,
  other_allowances: 0,
  allowances: [transport, phone],
  monthly_total: 1_080_000,
  later: [],
  earliest_change: '2027-03-01',
  can_change_allowances: true,
  version: 'v1',
};
const refused = (details: ApiFailure['details'], code: ApiFailure['code'] = 'CONFLICT'): ApiFailure => ({ kind: 'error', code, requestId: 'r', details });

describe('what is typed', () => {
  it.each([
    ['12,50', null],
    ['1,250', 125_000],
    ['1,250.50', 125_050],
    ['١٢٫٥٠', 1_250],
    ['0', 0],
    ['', null],
    ['-5', null],
    ['12.505', null],
    ['1000000000', 100_000_000_000],
    ['1000000000.01', null],
  ])('%s', (text, halalas) => expect(readAmount(text)).toBe(halalas));

  it('basic, housing, his allowances, the rest; the total is their sum in halalas', () => {
    expect(partsOf(salary).map(({ key }) => key)).toEqual(['basic_salary', 'housing_allowance', 'allowance:TRANSPORT', 'allowance:PHONE', 'other_allowances']);
    expect(newTotal(newParts(salary, {}))).toBe(salary.monthly_total);
    expect(isChanged(newParts(salary, { basic_salary: '8,000.00' }))).toBe(false);
    const parts = newParts(salary, { basic_salary: '8000.10', 'allowance:PHONE': '0' });
    expect(newTotal(parts)).toBe(1_050_010);
    expect(isChanged(parts)).toBe(true);
    expect(newTotal(newParts(salary, { basic_salary: '12,50' }))).toBeNull();
  });

  it('sends every part, also what is the same, over the version that was read', () => {
    expect(toInput(salary, newParts(salary, { 'allowance:PHONE': '0' }), ' ترقية ', true)).toEqual({
      effective_from: '2027-03-10',
      basic_salary: 800_000,
      housing_allowance: 200_000,
      other_allowances: 0,
      allowances: [{ id: 'a-1', amount: 50_000 }, { id: 'a-2', amount: 0 }],
      reason: 'ترقية',
      expected_version: 'v1',
      keep_later_changes: true,
    });
  });
});

describe('what was sent, against what is paid', () => {
  const sent = toInput(salary, newParts(salary, { 'allowance:TRANSPORT': '600', 'allowance:PHONE': '0' }), 'سبب', false);
  const saved: Salary = { ...salary, version: 'v2', allowances: [{ ...transport, id: 'a-9', amount: 60_000 }] };

  it('knows it again though the allowance has another id', () => {
    expect(paysWhatWasSent(salary, sent, saved)).toBe(true);
    expect(paysWhatWasSent(salary, sent, salary)).toBe(false);
    expect(paysWhatWasSent(salary, sent, { ...saved, basic_salary: 1 })).toBe(false);
    expect(paysWhatWasSent(salary, sent, { ...saved, on: '2027-04-01' })).toBe(false);
    expect(paysWhatWasSent(salary, sent, { ...saved, allowances: [...saved.allowances, phone] })).toBe(false);
  });

  it('names what moved, came and went', () => {
    const meal = { ...transport, id: 'a-3', code: 'MEAL' };
    expect(movedParts(salary, { ...saved, allowances: [...saved.allowances, meal] }).map(({ part, was, now }) => [part.key, was, now])).toEqual([
      ['allowance:TRANSPORT', 50_000, 60_000],
      ['allowance:PHONE', 30_000, null],
      ['allowance:MEAL', null, 50_000],
    ]);
  });
});

describe('which months the new amounts reach', () => {
  const run = { month: '2026-12', status: 'CALCULATED' } as const;
  const on = (day: string, over: Partial<Salary> = {}): Salary => ({ ...salary, on: day, ...over });
  const terms = (over: Partial<Terms> = {}): Terms => ({ lastDay: null, contracts: [{ id: 'c-1', start_date: '2020-01-05', end_date: null, created_at: '2020-01-01T00:00:00Z' }], ...over });
  const amount = (part: 'BASIC_SALARY' | 'HOUSING_ALLOWANCE', halalas: number) => ({ part, code: null, name_ar: null, name_en: null, amount: halalas });
  const later = (effective_from: string, ...amounts: Salary['later'][number]['amounts']) => ({ effective_from, kind: 'SALARY_CHANGE' as const, amounts });
  const lines = (now: Salary, typed: Typed, known: Terms | null = terms()) => effectsOf(now, newParts(now, typed), run, known);

  it('housing entered for the 10th does not stop a raise of the basic from the 1st', () => {
    const now = on('2026-12-01', { later: [later('2026-12-10', amount('HOUSING_ALLOWANCE', 300_000))] });
    expect(lines(now, { basic_salary: '9000' })).toEqual([{ key: 'same', month: '2026-12' }, { key: 'calculate' }]);
    expect(lines(now, { basic_salary: '9000', housing_allowance: '2500' })).toEqual([
      { key: 'firstFor', parts: ['basic_salary'], month: '2026-12' },
      { key: 'never.entered', parts: ['housing_allowance'], date: '2026-12-10' },
      { key: 'inRun', parts: ['basic_salary'] },
      { key: 'calculate' },
    ]);
  });

  it('nor does an allowance that starts on the 15th', () => {
    const now = on('2026-12-01', { later: [{ effective_from: '2026-12-15', kind: 'ALLOWANCE', amounts: [{ part: 'ALLOWANCE', code: 'MEAL', name_ar: 'x', name_en: 'x', amount: 1 }] }] });
    expect(lines(now, { basic_salary: '9000' })[0]).toEqual({ key: 'same', month: '2026-12' });
  });

  it('a raise from November does not enter December, for which the basic was entered', () => {
    const now = on('2026-11-11', { later: [later('2026-12-01', amount('BASIC_SALARY', 850_000))] });
    expect(lines(now, { basic_salary: '9000' })).toEqual([
      { key: 'after', month: '2026-11' },
      { key: 'notInRun.entered', parts: ['basic_salary'], date: '2026-12-01' },
      { key: 'runSame' },
      { key: 'calculateAnyway' },
    ]);
    expect(countsInRun(now, newParts(now, { basic_salary: '9000' }), run, terms())).toBe('no');
    expect(lines(on('2026-11-11'), { basic_salary: '9000' })).toEqual([{ key: 'before', month: '2026-11' }, { key: 'calculate' }]);
  });

  it('an allowance that ends inside the month never pays its new amount (q978-2)', () => {
    const now = on('2026-12-01', { allowances: [{ ...transport, effective_to: '2026-12-15' }] });
    expect(lines(now, { 'allowance:TRANSPORT': '700' })).toEqual([{ key: 'never.ended', parts: ['allowance:TRANSPORT'], date: '2026-12-15' }, { key: 'runSame' }, { key: 'calculateAnyway' }]);
    // He leaves on the 10th: that is his last paid day, and the allowance is still paid on it.
    expect(lines(now, { 'allowance:TRANSPORT': '700' }, terms({ lastDay: '2026-12-10' }))[0]).toEqual({ key: 'same', month: '2026-12' });
  });

  it('an allowance that goes on with another amount does not end (q978-4)', () => {
    const next = (effective_from: string, amount: number) => ({ effective_from, kind: 'ALLOWANCE' as const, amounts: [{ part: 'ALLOWANCE' as const, code: 'TRANSPORT', name_ar: 'x', name_en: 'x', amount }] });
    const ending = { ...transport, effective_to: '2026-12-15' };
    const now = on('2026-12-01', { allowances: [ending], later: [next('2026-12-16', 80_000)] });
    expect(lines(now, { 'allowance:TRANSPORT': '700' })[0]).toEqual({ key: 'never.entered', parts: ['allowance:TRANSPORT'], date: '2026-12-16' });
    expect(goesOn(now, ending)).toBe('2026-12-16');
    // After a gap, or as another allowance, it ends first; an amount of 0 is an end.
    for (const later of [next('2026-12-20', 80_000), next('2026-12-16', 0), { ...next('2026-12-16', 1), amounts: [{ ...next('2026-12-16', 1).amounts[0]!, code: 'MEAL' }] }]) expect(goesOn({ later: [later] }, ending)).toBeNull();
    expect(lines({ ...now, later: [next('2026-12-16', 0)] }, { 'allowance:TRANSPORT': '700' })[0]).toEqual({ key: 'never.ended', parts: ['allowance:TRANSPORT'], date: '2026-12-15' });
    expect(movedEnds(on('2026-12-01', { allowances: [transport] }), now)).toEqual([]);
    expect(movedEnds(on('2026-12-01', { allowances: [transport] }), { ...now, later: [] })).toHaveLength(1);
  });

  it('a renewal inside the month pays the month, and a later month changes nothing here', () => {
    const renewed = terms({ contracts: [{ id: 'c-2', start_date: '2026-12-20', end_date: null, created_at: '2026-01-01T00:00:00Z' }, { id: 'c-1', start_date: '2025-12-20', end_date: '2026-12-19', created_at: '2025-01-01T00:00:00Z' }] });
    expect(lines(on('2026-12-01'), { basic_salary: '9000' }, renewed)[0]).toEqual({ key: 'never.contract', parts: ['basic_salary'], date: '2026-12-20' });
    expect(lines(on('2027-01-01'), { basic_salary: '9000' })).toEqual([{ key: 'after', month: '2027-01' }, { key: 'notThis' }]);
  });

  describe('a run that pays a change from its day', () => {
    const fromDay = { ...run, day_rules: { salary_change_in_month: 'FROM_ITS_DAY' } as PayrollRun['day_rules'] };
    const said = (now: Salary, typed: Typed, known: Terms, of: Parameters<typeof effectsOf>[2] = fromDay) => {
      const parts = newParts(now, typed);
      return { lines: effectsOf(now, parts, of, known), counts: countsInRun(now, parts, of, known), before: beforeTheDate(now, parts, of, known) };
    };
    const raised = { basic_salary: '9000' };
    const renewed = terms({ contracts: [{ id: 'c-2', start_date: '2026-12-20', end_date: null, created_at: '2026-01-01T00:00:00Z' }, { id: 'c-1', start_date: '2025-12-20', end_date: '2026-12-19', created_at: '2025-01-01T00:00:00Z' }] });

    it.each([
      ['another amount is recorded later in the month', on('2026-12-10', { later: [later('2026-12-20', amount('BASIC_SALARY', 1_100_000))] }), raised, terms()],
      ['the allowance ends inside the month', on('2026-12-10', { allowances: [{ ...transport, effective_to: '2026-12-25' }] }), { 'allowance:TRANSPORT': '700' } as Typed, terms()],
      ['another contract starts later in the month', on('2026-12-10'), raised, renewed],
    ])('%s: the days between may be paid, and nothing says that the run stays the same', (_, now, typed, known) => {
      const key = Object.keys(typed);
      const some = [{ key: 'someDays', parts: key, month: '2026-12' }];
      expect(said(now, typed, known)).toEqual({ lines: [...some, { key: 'calculateAnyway' }], counts: 'maybe', before: 'daysBefore' });
      expect(said(now, typed, known, { ...fromDay, status: 'DRAFT' }).lines).toEqual(some);
      // Paid whole, the month has one pay: the later one.
      expect(said(now, typed, known, run)).toMatchObject({ counts: 'no', before: null });
      // Of another month than this run's the rule is not known.
      expect(said(now, typed, known, { ...run, month: '2027-01' }).lines[0]).toEqual(some[0]);
    });

    it('the days before the date are spoken of only where there are some', () => {
      const before = (day: string, of: typeof fromDay | typeof run = fromDay, known: Terms | null = terms()) => beforeTheDate(on(day), newParts(on(day), raised), of, known);
      expect(before('2026-12-10')).toBe('daysBefore');
      expect(before('2026-12-10', run)).toBe('whole');
      // The first of the month, a date in the month before, one in the month after, his first day, and nothing known of him.
      expect(['2026-12-01', '2026-11-15', '2027-01-10'].map((day) => [before(day), before(day, run)])).toEqual([[null, null], [null, null], [null, null]]);
      const joined = '2026-12-10';
      expect(before(joined, fromDay, terms({ hired: joined }))).toBeNull();
      expect(before(joined, fromDay, terms({ contracts: [{ id: 'c-1', start_date: joined, created_at: '2020-01-01T00:00:00Z' }] }))).toBeNull();
      expect(before('2026-12-10', fromDay, null)).toBeNull();
    });

    it('from a 31st on it may pay nothing of it: the 30 days before can be the whole month', () => {
      const some = { key: 'someDays', parts: ['basic_salary'], month: '2026-12' };
      expect(said(on('2026-12-31'), raised, terms())).toEqual({ lines: [some, { key: 'calculateAnyway' }], counts: 'maybe', before: 'daysBefore' });
      expect(said(on('2026-12-30'), raised, terms())).toMatchObject({ lines: [{ key: 'same', month: '2026-12' }, { key: 'calculate' }], counts: 'yes' });
      // Paid whole, its last day says what it pays; of another month the rule is not known.
      expect(said(on('2026-12-31'), raised, terms(), run)).toMatchObject({ lines: [{ key: 'same', month: '2026-12' }, { key: 'calculate' }], counts: 'yes' });
      expect(said(on('2026-12-31'), raised, terms(), { ...run, month: '2027-01' }).lines[0]).toEqual(some);
    });

    it('days without a contract before the date are paid at the new pay: nothing is said of the days before', () => {
      const gap = (ended: string) => terms({ contracts: [{ id: 'c-1', start_date: '2026-12-11', end_date: null, created_at: '2026-01-01T00:00:00Z' }, { id: 'c-0', start_date: '2025-12-20', end_date: ended, created_at: '2025-01-01T00:00:00Z' }] });
      expect(said(on('2026-12-20'), raised, gap('2026-12-05'))).toMatchObject({ counts: 'yes', before: null });
      expect(said(on('2026-12-20'), raised, gap('2026-12-10'))).toMatchObject({ counts: 'yes', before: 'daysBefore' });
      // He joined on the day the contract starts: the days before are not his.
      expect(said(on('2026-12-20'), raised, { ...gap('2026-12-05'), contracts: gap('').contracts.slice(0, 1), hired: '2026-12-11' })).toMatchObject({ before: 'daysBefore' });
    });

    it('his contracts could not be read: the run may pay it, and an earlier run does not', () => {
      const parts = newParts(on('2026-12-10'), raised);
      expect(countsInRun(on('2026-12-10'), parts, fromDay, null)).toBe('maybe');
      expect(countsInRun(on('2026-12-10'), parts, { ...fromDay, month: '2026-11' }, null)).toBe('no');
    });
  });

  it('from his file, without a run: the first month, and nothing of a run', () => {
    const of = (now: Salary, known: Terms | null = terms()) => effectsOfMonths(now, newParts(now, { basic_salary: '9000' }), known);
    expect(of(on('2026-12-10'))).toEqual([{ key: 'after', month: '2026-12' }]);
    expect(of(on('2026-12-31'))).toEqual([{ key: 'someDays', parts: ['basic_salary'], month: '2026-12' }]);
    expect(of(on('2026-12-01', { later: [later('2026-12-01', amount('BASIC_SALARY', 850_000))] }))).toEqual([{ key: 'never.entered', parts: ['basic_salary'], date: '2026-12-01' }]);
    expect(of(on('2026-12-10'), null)).toEqual([{ key: 'unsure' }]);
    expect(effectsOfMonths(on('2026-12-10'), newParts(on('2026-12-10'), {}), terms())).toEqual([{ key: 'nothing' }]);
  });

  it('claims nothing without a change, or while his contracts cannot be read', () => {
    expect(lines(on('2026-12-01'), {})).toEqual([{ key: 'nothing' }]);
    expect(lines(on('2026-12-01'), { basic_salary: '9000' }, null)).toEqual([{ key: 'unsure' }, { key: 'calculateAnyway' }]);
    expect(lines(on('2027-01-01'), { basic_salary: '9000' }, null)).toEqual([{ key: 'unsure' }, { key: 'notThis' }]);
  });
});

describe('why the server refused', () => {
  it.each(['NO_CONTRACT', 'BEFORE_CONTRACT_START', 'CONTRACT_ENDED', 'AFTER_LAST_WORKING_DAY'])('the date: %s', (code) =>
    expect(refusalOf(refused([{ field: 'effective_from', code }]))?.fields).toEqual({ effective_from: { key: `date.${code}` } }),
  );
  it.each([
    ['a closed month, by name', [{ field: 'effective_from', code: 'MONTH_CLOSED' }, { field: 'closed_month:2027-03', code: 'LOCKED' }], { effective_from: { key: 'date.closed', month: '2027-03', status: 'LOCKED' } }],
    ['a closed month without a name', [{ field: 'effective_from', code: 'MONTH_CLOSED' }], { effective_from: { key: 'date.closedSomewhere' } }],
    ['another date code', [{ field: 'effective_from', code: 'INVALID' }], { effective_from: { key: 'date.invalid' } }],
    ['the reason', [{ field: 'reason', code: 'LENGTH' }], { reason: { key: 'reasonLength' } }],
    ['an amount', [{ field: 'housing_allowance', code: 'OUT_OF_RANGE' }], { housing_allowance: { key: 'amount' } }],
    ['the amount of an allowance', [{ field: 'allowances[1].amount', code: 'NEGATIVE' }], { 'allowance:PHONE': { key: 'amount' } }],
  ])('%s', (_, details, fields) =>
    expect(refusalOf(refused(details), ['allowance:TRANSPORT', 'allowance:PHONE'])).toEqual({ fields, message: null, reread: false }),
  );
  it.each([
    [{ field: 'expected_version', code: 'STALE_VERSION' }],
    [{ field: 'allowances[0].id', code: 'NOT_PAID_THEN' }],
    [{ field: 'allowances[0].id', code: 'DUPLICATE' }],
    [{ field: 'allowances', code: 'MISSING' }],
    [{ field: 'allowances', code: 'TOO_MANY' }],
    [{ field: 'keep_later_changes', code: 'LATER_PAY_EXISTS' }],
  ])('reads his pay again: %o', (detail) => expect(refusalOf(refused([detail]))?.reread).toBe(true));
  it('a sentence for the whole form, or nothing we know', () => {
    expect(refusalOf(refused([{ field: 'salary', code: 'NO_CHANGE' }]))?.message).toEqual({ key: 'unchanged' });
    expect(refusalOf(refused([{ field: 'employee_id', code: 'OWN_RECORD' }]))?.message).toEqual({ key: 'refused.own' });
    expect(refusalOf(refused([{ field: 'run', code: 'PAYROLL_BUSY' }]))?.message).toEqual({ key: 'refused.busy' });
    expect(refusalOf(refused([], 'NOT_FOUND'))?.message).toEqual({ key: 'refused.notFound' });
    expect(refusalOf(refused([], 'INTERNAL'))).toBeNull();
  });
});
