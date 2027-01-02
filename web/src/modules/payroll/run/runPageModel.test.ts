import { describe, expect, it } from 'vitest';
import type { PayrollRun, RunColumn, RunColumns, RunGroupTotals } from '../payrollTypes';
import { costItems, costOf, costTotals, differsFromRun, inPayOrder, inTab, pageCount, pageNumbers, pageOfRow, pageRows, percentChange, segmentsOf, sheetLookOf, shortSar, stagesOf } from './runPageModel';

const TOTALS: RunGroupTotals = { fixed_pay: 900, additions: 100, gross: 1_000, deductions: 250, net: 750, employer: 80 };

describe('the order of the pay items (T-0278 S2)', () => {
  const column = (code: string, amount: number, group: RunColumn['group'] = 'FIXED_PAY', name_ar = code) => ({ code, group, amount, name_ar, name_en: code, kind: 'EARNING' }) as RunColumn;

  it('basic, housing, transport, phone, the company\'s own, other last: whatever the amounts and the order they came in', () => {
    const came = [column('BASIC', 1), column('OTHER', 900), column('X1', 700), column('PHONE', 5), column('BONUS', 50, 'ADDITION'), column('X2', 800, 'FIXED_PAY', 'بدل مواصلات'), column('HOUSING', 2)];
    expect(inPayOrder(came).map(({ code }) => code)).toEqual(['BASIC', 'HOUSING', 'X2', 'PHONE', 'BONUS', 'X1', 'OTHER']);
    expect(inPayOrder(came.map((one) => ({ ...one, amount: 1_000 - one.amount }))).map(({ code }) => code)).toEqual(['BASIC', 'HOUSING', 'X2', 'PHONE', 'BONUS', 'X1', 'OTHER']);
  });
});

describe('stages of the run (T-0278 S2)', () => {
  const run = (over: Partial<PayrollRun>) => ({ status: 'CALCULATED', payment: undefined, is_trial: false, nobody_to_pay: false, ...over }) as PayrollRun;
  const said = (over: Partial<PayrollRun>) => stagesOf(run(over)).map(({ stage, state }) => `${stage}:${state}`);
  const payment = (state: NonNullable<PayrollRun['payment']>['state']) => ({ state }) as PayrollRun['payment'];

  it('one stage is current: calculated until it is sent, reviewed until it is locked, then paid', () => {
    for (const status of ['DRAFT', 'CALCULATED'] as const) expect(said({ status })).toEqual(['calculate:current', 'review:todo', 'pay:todo']);
    for (const status of ['REVIEWED', 'APPROVED'] as const) expect(said({ status })).toEqual(['calculate:done', 'review:current', 'pay:todo']);
    for (const state of ['NOT_STARTED', 'PARTLY'] as const) {
      expect(said({ status: 'LOCKED', payment: payment(state) })).toEqual(['calculate:done', 'review:done', 'pay:current']);
    }
    expect(said({ status: 'LOCKED', payment: payment('DONE') })).toEqual(['calculate:done', 'review:done', 'pay:done']);
  });

  it('claims no payment that is not known: nobody to pay, locked before payments were followed, a trial', () => {
    expect(said({ nobody_to_pay: true })).toEqual(['calculate:current', 'review:todo']);
    expect(said({ status: 'LOCKED', payment: payment('NOT_TRACKED') })).toEqual(['calculate:done', 'review:done']);
    expect(said({ status: 'LOCKED' })).toEqual(['calculate:done', 'review:done']);
    expect(said({ is_trial: true })).toEqual(['calculate:current']);
  });

  it('a confirmed sheet is one word, used already or not', () => {
    expect((['OPEN', 'READY', 'USED', 'CHANGED', 'LIVE', 'NONE'] as const).map(sheetLookOf)).toEqual(['OPEN', 'CONFIRMED', 'CONFIRMED', 'CHANGED', 'LIVE', 'NONE']);
  });
});

describe('the figures', () => {
  it('the change in percent, with its sign; nothing when there is nothing to divide by', () => {
    expect(percentChange(110, 100)).toBe('+10.0%');
    expect(percentChange(995, 1_000)).toBe('\u22120.5%');
    expect(percentChange(100, 100)).toBe('0.0%');
    // Smaller than a tenth of a percent: no sign without a number behind it.
    expect(percentChange(100_001, 100_000)).toBe('0.0%');
    expect([percentChange(5, 0), percentChange(5, undefined), percentChange(5, null), percentChange(5, -10)]).toEqual([null, null, null, null]);
  });

  it('the cost is the server\'s, never added here: null without it, and with the employer\'s share among its parts', () => {
    const summary = { in_run: TOTALS, net_plus_employer: 1, counts: { included: 5, left_out: 2 }, previous: null } as Parameters<typeof costOf>[0];
    expect(costOf(summary)).toEqual({ totals: TOTALS, amount: 1, people: 3, loans: { paidOut: 0, takenBack: 0 }, before: null });
    expect([costOf(null), costOf({ ...summary!, in_run: null }), costOf({ ...summary!, net_plus_employer: undefined })]).toEqual([null, null, null]);
    expect(segmentsOf('cost', { columns: [] }, { ...TOTALS, employer: 70 }).map(({ key, amount }) => [key, amount])).toEqual([['earnings', 900], ['additions', 100], ['deductions', 250], ['employer', 70]]);
  });

  it('the parts of the cost are without the loans, now and before, so that they add up to it (T-0280)', () => {
    const now: RunGroupTotals = { fixed_pay: 10_000, additions: 3_000, gross: 13_000, deductions: 800, net: 12_200, employer: 1_175, loan_payouts: 3_000, loan_installments: 700 };
    const then: RunGroupTotals = { ...now, additions: 500, loan_payouts: 400, loan_installments: 0 };
    const summary = { in_run: now, net_plus_employer: 11_075, counts: { included: 1, left_out: 0 }, previous: { in_run: then, net_plus_employer: 10_475 } } as Parameters<typeof costOf>[0];
    const cost = costOf(summary)!;
    const sum = ({ fixed_pay, additions, deductions, employer }: RunGroupTotals) => fixed_pay + additions - deductions + employer;
    expect([sum(cost.totals), sum(cost.before!.totals)]).toEqual([cost.amount, cost.before!.amount]);
    expect(cost.loans).toEqual({ paidOut: 3_000, takenBack: 700 });
    expect(segmentsOf('cost', { columns: [] }, cost.totals).map(({ key, amount }) => [key, amount])).toEqual([['earnings', 10_000], ['deductions', 100], ['employer', 1_175]]);
    const items = [['EARNING', 'BASIC'], ['EARNING', 'LOAN_PAYOUT'], ['DEDUCTION', 'LOAN_INSTALLMENT'], ['DEDUCTION', 'ADVANCE_RECOVERY'], ['DEDUCTION', 'LATE']].map(([kind, code]) => ({ kind, code })) as RunColumns['columns'];
    expect(costItems(items, now).map(({ code }) => code)).toEqual(['BASIC', 'LATE']);
    // A server without the two sums has them in its cost: nothing is taken out.
    expect(costTotals(TOTALS)).toEqual(TOTALS);
    expect(costItems(items, TOTALS)).toEqual(items);
  });

  it('what a part is made of is the server\'s groups and sums; the net is made of the other three', () => {
    const item = (code: string, group: string, amount: number) => ({ code, kind: group === 'DEDUCTION' ? 'DEDUCTION' : 'EARNING', group, amount });
    const columns = { columns: [item('BASIC', 'FIXED_PAY', 900), item('BONUS', 'ADDITION', 100), item('LATE', 'DEDUCTION', 250), item('PHONE', 'DEDUCTION', 0)] } as RunColumns;
    expect(segmentsOf('net', columns, TOTALS).map(({ key, amount }) => [key, amount])).toEqual([['earnings', 900], ['additions', 100], ['deductions', 250]]);
    expect(segmentsOf('net', columns, { ...TOTALS, additions: 0 }).map(({ key }) => key)).toEqual(['earnings', 'deductions']);
    expect(segmentsOf('earnings', columns, TOTALS).map(({ key }) => key)).toEqual(['EARNING:BASIC']);
    expect(segmentsOf('additions', columns, TOTALS).map(({ key }) => key)).toEqual(['EARNING:BONUS']);
    expect(segmentsOf('deductions', columns, TOTALS).map(({ key }) => key)).toEqual(['DEDUCTION:LATE']);
  });

  it('notices figures of another calculation than the run', () => {
    const run = { net_total: 750, deduction_total: 250, gross_total: 1_000 };
    expect(differsFromRun(TOTALS, run)).toBe(false);
    for (const key of ['net_total', 'deduction_total', 'gross_total'] as const) expect(differsFromRun(TOTALS, { ...run, [key]: 1 })).toBe(true);
  });
});

describe('tabs and pages', () => {
  it('everybody, those in the run, those left out', () => {
    expect((['all', 'in', 'out'] as const).map((tab) => [inTab(tab, false), inTab(tab, true)])).toEqual([[true, true], [true, false], [false, true]]);
  });

  it('cuts the rows into pages; a page past the end is the last one', () => {
    const rows = Array.from({ length: 65 }, (_, index) => index);
    expect([pageCount(65, 30), pageCount(60, 30), pageCount(0, 30), pageCount(65, 'all')]).toEqual([3, 2, 1, 1]);
    expect(pageRows(rows, 30, 1)).toHaveLength(30);
    expect(pageRows(rows, 30, 3)).toEqual([60, 61, 62, 63, 64]);
    expect(pageRows(rows, 30, 9)).toEqual([60, 61, 62, 63, 64]);
    expect(pageRows(rows, 30, 0)[0]).toBe(0);
    expect(pageRows(rows, 'all', 2)).toHaveLength(65);
    expect([pageOfRow(29, 30), pageOfRow(30, 30), pageOfRow(-1, 30), pageOfRow(64, 'all')]).toEqual([1, 2, 1, 1]);
  });

  it('offers the first, the last and the near pages; a gap stands for two pages or more', () => {
    expect(pageNumbers(3, 7)).toEqual([1, 2, 3, 4, 5, 6, 7]);
    expect(pageNumbers(1, 20)).toEqual([1, 2, null, 20]);
    expect(pageNumbers(10, 20)).toEqual([1, null, 9, 10, 11, null, 20]);
    expect(pageNumbers(4, 20)).toEqual([1, 2, 3, 4, 5, null, 20]);
    expect(pageNumbers(20, 20)).toEqual([1, null, 19, 20]);
  });
});

describe('a long amount in the report', () => {
  it('is short from a million riyals on, with one decimal at most', () => {
    expect(shortSar(99_999_999)).toBeNull();
    expect(shortSar(100_000_000)).toBe('1.0M');
    expect(shortSar(123_456_789)).toBe('1.2M');
    expect(shortSar(123_456_789_000)).toBe('1234.6M');
    expect(shortSar(-250_000_000)).toBe('-2.5M');
    expect(shortSar(0)).toBeNull();
  });
});
