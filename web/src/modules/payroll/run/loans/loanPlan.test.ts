import { describe, expect, it } from 'vitest';
import { shiftMonth } from '@/modules/leave/leaveModel';
import type { Loan, LoanInstallment } from '@/modules/loans/loanTypes';
import { type LoanChange, type Plan, applyAll, applyChange, mostOf, planOf, sameSchedule, sumOf, withChange, withoutChange } from './loanPlan';

// The preview of a changed loan (T-0279 S2). The first block repeats the cases of the server's own tests, with their numbers:
// `backend/crates/loans/src/month_plan.rs`. When a case changes there, it changes here.

const m = (n: number) => shiftMonth('2027-01', n - 1);
const number = (month: string) => (Number(month.slice(0, 4)) - 2027) * 12 + Number(month.slice(5));

/** `amounts` from January 2027, seq from 1. */
const schedule = (amounts: number[]): Plan => ({
  open: amounts.map((amount, i) => ({ month: m(i + 1), amount, skip: null, state: 'SCHEDULED', runId: null, seq: i + 1 })),
  skipped: [],
  lastClosed: null,
});
const rows = (plan: Plan) => plan.open.map(({ month, amount }) => [number(month), amount]);
const skip = (n: number, id: string): LoanChange => ({ id, kind: 'skip', month: m(n) });
const undo = (n: number, skipId: string): LoanChange => ({ id: `undo-${skipId}`, kind: 'undo', month: m(n), skipId });
const amount = (n: number, halalas: number): LoanChange => ({ id: `amount-${n}`, kind: 'amount', month: m(n), amount: halalas });
const after = (plan: Plan, ...changes: LoanChange[]): Plan => {
  const result = applyAll(plan, changes);
  if (!result.ok) throw new Error(result.code);
  return result.plan;
};
const refused = (plan: Plan, change: LoanChange) => {
  const result = applyChange(plan, change);
  return result.ok ? null : result.code;
};
const six = [500, 500, 500, 500, 500, 500];

describe("the server's cases", () => {
  it('two_skips_and_the_undo_of_the_first_leave_no_gap', () => {
    const both = after(schedule(six), skip(3, 'march'), skip(6, 'june'));
    expect(rows(both)).toEqual([[1, 500], [2, 500], [4, 500], [5, 500], [7, 500], [8, 500]]);
    expect(rows(after(both, undo(3, 'march')))).toEqual([[1, 500], [2, 500], [3, 500], [4, 500], [5, 500], [7, 500]]);
  });

  it('a_skip_adds_exactly_the_amount_of_its_month', () => {
    expect(rows(after(schedule([500, 500, 200]), skip(1, 'a')))).toEqual([[2, 500], [3, 200], [4, 500]]);
    expect(rows(after(schedule([500, 500, 200]), skip(3, 'a')))).toEqual([[1, 500], [2, 500], [4, 200]]);
  });

  it('an_undo_never_moves_an_installment_into_a_skipped_month', () => {
    const three = after(schedule(six), skip(3, 'march'), skip(5, 'may'), skip(8, 'eight'));
    expect(refused(three, undo(3, 'march'))).toBe('UNDO_LATER_FIRST');
    expect(refused(three, undo(5, 'may'))).toBe('UNDO_LATER_FIRST');
    // The later one first. Whose added month the returned one is, the server's next answer says; here it is given.
    const back = after(three, undo(8, 'eight'));
    const named: Plan = { ...back, open: back.open.map((row) => (row.month === m(8) ? { ...row, skip: 'may' } : row)) };
    expect(rows(after(named, undo(3, 'march'), undo(5, 'may')))).toEqual(rows(schedule(six)));
  });

  it('an_undo_has_a_limit_in_time: the added month is gone', () => {
    const plan = after(schedule(six), skip(3, 'march'));
    expect(refused({ ...plan, open: plan.open.slice(0, -1) }, undo(3, 'march'))).toBe('UNDO_TOO_LATE');
  });

  it('an_amount_change_touches_one_month_and_the_last', () => {
    const plan = schedule([500, 500, 500, 200]);
    expect(rows(after(plan, amount(2, 300)))).toEqual([[1, 500], [2, 300], [3, 500], [4, 400]]);
    expect(rows(after(plan, amount(1, 699))).at(-1)).toEqual([4, 1]);
    expect(refused(plan, amount(1, 700))).toBe('LAST_INSTALLMENT_TOO_SMALL');
    expect(refused(plan, amount(1, 1_700))).toBe('LAST_INSTALLMENT_TOO_SMALL');
    expect(refused(plan, amount(1, 1_701))).toBe('ABOVE_BALANCE');
    expect(refused(plan, amount(1, 0))).toBe('ZERO_IS_SKIP');
    expect(refused(plan, amount(1, -1))).toBe('OUT_OF_RANGE');
    expect(refused(plan, amount(1, 500))).toBe('NOTHING_CHANGED');
    expect(refused(plan, amount(4, 100))).toBe('LAST_INSTALLMENT');
    expect(refused(plan, amount(9, 100))).toBe('NOT_OPEN');
    expect(refused(after(plan, skip(2, 'a')), amount(2, 100))).toBe('MONTH_SKIPPED');
    expect(mostOf(plan, m(1))).toBe(699);
    expect(mostOf(plan, m(4))).toBeNull();
  });

  it('an_undo_gives_the_difference_of_the_added_month_to_the_new_last_one', () => {
    const plan = after(schedule([500, 500, 500, 500]), skip(3, 'march'), amount(1, 400));
    expect(rows(plan)).toEqual([[1, 400], [2, 500], [4, 500], [5, 600]]);
    expect(rows(after(plan, undo(3, 'march')))).toEqual([[1, 400], [2, 500], [3, 500], [4, 600]]);
    // Only the returned month is left to take it.
    expect(rows(after(schedule([500, 500]), skip(2, 'a'), amount(1, 400), undo(2, 'a')))).toEqual([[1, 400], [2, 600]]);
  });

  it('twelve skips in one loan, and the undo of one in the middle', () => {
    const start = schedule(Array.from({ length: 24 }, () => 1_000));
    const skips = Array.from({ length: 12 }, (_, i) => skip(i * 2 + 1, `s${i}`));
    const plan = after(start, ...skips);
    expect(plan.skipped).toHaveLength(12);
    expect(plan.open).toHaveLength(24);
    expect(number(plan.open.at(-1)!.month)).toBe(36);
    const one = after(plan, undo(11, 's5'));
    expect(one.skipped).toHaveLength(11);
    expect(number(one.open.at(-1)!.month)).toBe(35);
    expect(sumOf(one.open)).toBe(24_000);
  });
});

describe('the plan of a stored loan', () => {
  const item = (seq: number, status: LoanInstallment['status'], more: Partial<LoanInstallment> = {}): LoanInstallment => ({
    seq, due_month: m(seq), amount: 500, status, state: status === 'SCHEDULED' ? 'SCHEDULED' : 'DEDUCTED', payroll_run_id: null, closed_at: null, postponed_from_month: null, schedule_version: 1, ...more,
  });

  it('keeps what is closed out of it, and starts after it', () => {
    const loan: Pick<Loan, 'installments' | 'skipped_months'> = {
      installments: [item(1, 'DEDUCTED'), item(2, 'CANCELLED', { state: 'RESCHEDULED' }), item(3, 'SCHEDULED'), item(4, 'SCHEDULED', { added_by_skip_id: 'x' })],
      skipped_months: [{ id: 'x', month: m(2), skipped_amount: 500, counted: false, can_undo: true, skipped_at: '2027-01-01T00:00:00Z' }],
    };
    const plan = planOf(loan);
    expect(rows(plan)).toEqual([[3, 500], [4, 500]]);
    expect(plan.lastClosed).toBe(m(1));
    expect(rows(after(plan, undo(2, 'x')))).toEqual([[2, 500], [3, 500]]);
  });

  it('puts the added month after the last closed one when only one is left', () => {
    const plan = after(planOf({ installments: [item(1, 'SCHEDULED', { state: 'CARRIED' }), item(2, 'DEDUCTED')], skipped_months: [] }), skip(1, 'a'));
    expect(rows(plan)).toEqual([[3, 500]]);
  });
});

describe('changes that are not saved yet', () => {
  const plan = schedule(six);
  const ok = (result: ReturnType<typeof withChange>) => {
    if (!result.ok) throw new Error(result.code);
    return result.changes;
  };

  it('taking an unsaved skip back sends nothing', () => {
    const one = ok(withChange(plan, [], skip(3, 'a')));
    expect(ok(withChange(plan, one, undo(3, 'a')))).toEqual([]);
  });

  it('skipping again what was just taken back sends nothing', () => {
    const stored = after(plan, skip(3, 'stored'));
    const one = ok(withChange(stored, [], undo(3, 'stored')));
    expect(ok(withChange(stored, one, skip(3, 'b')))).toEqual([]);
  });

  it('a second amount for a month takes the place of the first, and the old amount removes it', () => {
    const one = ok(withChange(plan, [], amount(2, 300)));
    const two = ok(withChange(plan, one, { ...amount(2, 350), id: 'later' }));
    expect(two).toEqual([amount(2, 350)]);
    expect(rows(after(plan, ...two)).at(-1)).toEqual([6, 650]);
    expect(ok(withChange(plan, two, amount(2, 500)))).toEqual([]);
  });

  it('a change that another one is built on stays until that one goes', () => {
    // July exists only because March is skipped.
    const both = ok(withChange(plan, ok(withChange(plan, [], skip(3, 'a'))), skip(7, 'b')));
    expect(withoutChange(plan, both, 'a')).toEqual({ ok: false, code: 'BUILT_ON' });
    expect(withoutChange(plan, both, 'b')).toEqual({ ok: true, changes: [skip(3, 'a')] });
  });

  it('knows an equal schedule', () => {
    expect(sameSchedule(after(plan, skip(3, 'a')), after(plan, skip(3, 'b')))).toBe(true);
    expect(sameSchedule(plan, after(plan, amount(1, 499)))).toBe(false);
  });
});
