import { describe, expect, it } from 'vitest';
import { shiftMonth } from '@/modules/leave/leaveModel';
import type { Loan, LoanInstallment } from '@/modules/loans/loanTypes';
import { type LoanChange, type Plan, applyAll, applyChange, mostOf, named, onNewRows, planOf, sameSchedule, sumOf, withChange, withoutChange } from './loanPlan';

// The preview of a changed loan (T-0279 S2). The first block repeats the cases of the server's own tests, with their numbers:
// `backend/crates/loans/src/month_plan.rs`. When a case changes there, it changes here.

const m = (n: number) => shiftMonth('2027-01', n - 1);
const number = (month: string) => (Number(month.slice(0, 4)) - 2027) * 12 + Number(month.slice(5));

/** `amounts` from January 2027, seq from 1. */
const schedule = (amounts: number[]): Plan => ({
  open: amounts.map((amount, i) => ({ key: String(i + 1), month: m(i + 1), amount, skip: null, state: 'SCHEDULED', runId: null, seq: i + 1 })),
  skipped: [],
  skips: [],
  closed: [],
});
const rows = (plan: Plan) => plan.open.map(({ month, amount }) => [number(month), amount]);
/** `row` = the installment: from the start its number, else the change that wrote it. */
const skip = (n: number, id: string, row = String(n)): LoanChange => ({ id, kind: 'skip', month: m(n), row });
const undo = (n: number, skipId: string): LoanChange => ({ id: `undo-${skipId}`, kind: 'undo', month: m(n), skipId });
const amount = (n: number, halalas: number, row = String(n)): LoanChange => ({ id: `amount-${n}`, kind: 'amount', month: m(n), row, amount: halalas });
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
    const three = after(schedule(six), skip(3, 'march'), skip(5, 'may'), skip(8, 'eight', 'may'));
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
    expect(mostOf(plan, '1')).toBe(699);
    expect(mostOf(plan, '4')).toBeNull();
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
    expect(plan.closed).toEqual([m(1)]);
    expect(rows(after(plan, undo(2, 'x')))).toEqual([[2, 500], [3, 500]]);
  });

  it('puts the added month after the last closed one when only one is left', () => {
    const plan = after(planOf({ installments: [item(1, 'SCHEDULED', { state: 'CARRIED' }), item(2, 'DEDUCTED')], skipped_months: [] }), skip(1, 'a'));
    expect(rows(plan)).toEqual([[3, 500]]);
  });
});

/** `loan_months/closed_months.rs`: the money of an early payment stands in a month and is no installment of it. */
describe("the server's cases with an early payment", () => {
  const item = (seq: number, month: number, amount: number, status: LoanInstallment['status'], version: number): LoanInstallment => ({
    seq, due_month: m(month), amount, status, state: status === 'SCHEDULED' ? 'SCHEDULED' : status === 'SETTLED' ? 'SETTLED_EARLY' : 'RESCHEDULED', payroll_run_id: null, closed_at: null, postponed_from_month: null, schedule_version: version,
  });
  const plan = (...installments: LoanInstallment[]) => planOf({ installments, skipped_months: [] });
  const zero = (one: Plan) => one.skipped.map(({ month }) => number(month));

  it('a_month_with_an_early_payment_is_skipped_and_taken_back', () => {
    // 2,000 in four from January; 700 paid early, fewer installments.
    const stored = plan(...[1, 2, 3, 4].map((n) => item(n, n, 500, 'CANCELLED', 1)), item(5, 1, 700, 'SETTLED', 2), item(6, 1, 500, 'SCHEDULED', 2), item(7, 2, 500, 'SCHEDULED', 2), item(8, 3, 300, 'SCHEDULED', 2));
    const skipped = after(stored, skip(1, 'a', '6'));
    expect(rows(skipped)).toEqual([[2, 500], [3, 300], [4, 500]]);
    expect(zero(skipped)).toEqual([1]);
    expect(rows(after(skipped, undo(1, 'a')))).toEqual([[1, 500], [2, 500], [3, 300]]);
  });

  it('... and is not the last month: the added month follows the last installment', () => {
    // 600 in two from May; 300 paid early, smaller installments; then a new plan from February.
    const stored = plan(item(1, 5, 300, 'CANCELLED', 1), item(2, 6, 300, 'CANCELLED', 1), item(3, 5, 300, 'SETTLED', 2), item(4, 5, 150, 'CANCELLED', 2), item(5, 6, 150, 'CANCELLED', 2), item(6, 2, 150, 'SCHEDULED', 3), item(7, 3, 150, 'SCHEDULED', 3));
    const skipped = after(stored, skip(2, 'a', '6'));
    expect(rows(skipped)).toEqual([[3, 150], [4, 150]]);
    expect(zero(skipped)).toEqual([2]);
  });

  it('an installment that was settled as it stood does close its month', () => {
    const early = [item(5, 1, 700, 'SETTLED', 2), item(6, 1, 500, 'SETTLED', 2)];
    expect(plan(...early).closed).toEqual([m(1)]);
    const stored = plan(item(1, 1, 500, 'SCHEDULED', 1), item(2, 2, 500, 'SETTLED', 1));
    expect(rows(after(stored, skip(1, 'a')))).toEqual([[3, 500]]);
  });
});

describe('a month with more than one installment', () => {
  const row = (key: string, month: number, amount: number, more: Partial<Plan['open'][number]> = {}): Plan['open'][number] => ({ key, month: m(month), amount, skip: null, state: 'SCHEDULED', runId: null, seq: Number(key), ...more });
  /** March twice: one the run holds, one of a new plan. */
  const twice: Plan = { open: [row('3', 3, 500, { runId: 'run' }), row('9', 3, 200), row('10', 4, 200)], skipped: [], skips: [], closed: [] };

  it('each change is made to the installment it was chosen for', () => {
    expect(after(twice, skip(3, 'a', '9')).open.map(({ key, amount: takes }) => [key, takes])).toEqual([['3', 500], ['10', 200], ['a', 200]]);
    expect(rows(after(twice, amount(3, 150, '9'), amount(3, 400, '3')))).toEqual([[3, 150], [3, 400], [4, 350]]);
    // No 0 beside what is left in the month, as the server shows it.
    expect(after(twice, skip(3, 'a', '9')).skipped).toEqual([]);
  });

  it('a skip hidden behind the other installment reads 0 once that one goes too', () => {
    const one = after(twice, skip(3, 'a', '9'));
    expect(after(one, skip(3, 'b', '3')).skipped.map(({ id }) => id)).toEqual(['b']);
    // March was skipped, and a new plan put an installment there again: the added month was skipped behind it.
    const start = after(schedule([500, 500, 500]), skip(2, 'hidden'));
    const behind: Plan = { ...start, open: [...start.open, row('9', 2, 100)].sort((a, b) => a.month.localeCompare(b.month)), skipped: [] };
    expect(after(behind, skip(2, 'c', '9')).skipped.map(({ month }) => number(month))).toEqual([2]);
    expect(after(behind, amount(1, 400)).skipped).toEqual([]);
  });

  it('a second amount for one of them does not take the place of the other one', () => {
    const one = withChange(twice, [], amount(3, 400, '3'));
    const two = one.ok ? withChange(twice, one.changes, { ...amount(3, 150, '9'), id: 'second' }) : one;
    expect(two.ok && two.changes).toHaveLength(2);
  });

  it('what waits follows its installment when the server has given new numbers', () => {
    const shown = after(twice, amount(3, 400, '3'));
    const stored: Plan = { ...shown, open: [row('9', 3, 200), row('11', 3, 400), row('12', 4, 300)] };
    expect(onNewRows([skip(3, 'x', '3'), skip(3, 'y', '9'), amount(4, 100, '10'), skip(5, 'z', 'x')], shown, stored).map((change) => (change.kind === 'undo' ? '' : change.row))).toEqual(['11', '9', '12', 'x']);
  });

  it('two of one month with the same amount: the one that stands for a skipped month is told by that (q975-2)', () => {
    const shown: Plan = { open: [row('late', 4, 500, { seq: null }), row('added', 4, 500, { seq: null, skip: 'march' })], skipped: [], skips: [], closed: [] };
    const stored = (skip: string): Plan => ({ ...shown, open: [row('20', 4, 500, { skip }), row('21', 4, 500)] });
    const names = (plan: Plan) => onNewRows([amount(4, 400, 'late'), skip(4, 'x', 'added')], shown, plan).map((change) => (change.kind === 'undo' ? '' : change.row));
    expect(names(stored('march'))).toEqual(['21', '20']);
    // A skip that was saved just now has another id on the server.
    expect(names(stored('march-on-the-server'))).toEqual(['21', '20']);
  });

  it('an undo that would put a second installment into a month is refused', () => {
    // June was added for March and August follows; July was settled as a whole.
    const march = { id: 'march', month: m(3), amount: 500, canUndo: true, stored: null };
    const gap: Plan = { open: [row('5', 5, 500), row('6', 6, 500, { skip: 'march' }), row('8', 8, 500)], skipped: [march], skips: [march], closed: [m(7)] };
    expect(refused(gap, undo(3, 'march'))).toBe('MONTH_HAS_INSTALLMENT');
    // The skipped month itself was settled too: no 0 is shown there, and nothing comes back.
    expect(refused({ ...gap, open: gap.open.slice(0, 2), closed: [m(3)] }, undo(3, 'march'))).toBe('MONTH_HAS_INSTALLMENT');
  });

  it('a skipped month that also has a settled installment reads as settled, and the look-up does not need its 0', () => {
    const settled: Plan = { open: [row('3', 3, 500), row('4', 4, 500)], skipped: [], skips: [], closed: [m(3)] };
    const skipped = after(settled, skip(3, 'a'));
    expect(skipped.skipped).toEqual([]);
    expect(sameSchedule(skipped, { ...skipped, skipped: [{ id: 's', month: m(3), amount: 500, canUndo: false, stored: null }] })).toBe(true);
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
    expect(ok(withChange(stored, one, skip(3, 'b', 'undo-stored')))).toEqual([]);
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
    const both = ok(withChange(plan, ok(withChange(plan, [], skip(3, 'a'))), skip(7, 'b', 'a')));
    expect(withoutChange(plan, both, 'a')).toEqual({ ok: false, code: 'BUILT_ON' });
    expect(withoutChange(plan, both, 'b')).toEqual({ ok: true, changes: [skip(3, 'a')] });
  });

  it('the added month moves when an earlier skip is taken away, and the change of it is named by where it is now', () => {
    const add = (changes: LoanChange[], next: LoanChange) => ok(withChange(plan, changes, next));
    const three = add(add(add([], skip(3, 'march')), skip(5, 'may')), skip(8, 'august', 'may'));
    expect(three.map(({ month }) => number(month))).toEqual([3, 5, 8]);
    const two = ok(withoutChange(plan, three, 'march'));
    expect(two.map(({ id, month }) => [id, number(month)])).toEqual([['may', 5], ['august', 7]]);
    expect(after(plan, ...two).skipped.map(({ month }) => number(month))).toEqual([5, 7]);
    const paid = ok(withoutChange(plan, add(add(add(add([], skip(3, 'march')), skip(5, 'may')), skip(6, 'june')), amount(8, 300, 'may')), 'march'));
    expect(paid.map(({ month }) => number(month))).toEqual([5, 6, 7]);
  });

  it('names every change as the preview shows it, in any order of adding and removing', () => {
    // A small generator with a fixed start: the same orders in every run.
    let state = 20261229;
    const random = (n: number) => {
      state = (Math.imul(state, 1103515245) + 12345) & 0x7fffffff;
      return (state >> 8) % n;
    };
    let moved = 0;
    for (let round = 0; round < 1_500; round += 1) {
      const start = after(schedule([500, 400, 500, 300, 500, 200]), ...[skip(2, 'stored-a'), skip(4, 'stored-b')].slice(0, random(3)));
      let changes: LoanChange[] = [];
      for (let step = 0; step < 8; step += 1) {
        const now = after(start, ...changes);
        const id = `c${step}`;
        const row = now.open[random(now.open.length)]!;
        const gone = now.skipped[random(Math.max(now.skipped.length, 1))];
        const kind = random(4);
        const result =
          kind === 0 && changes.length > 0
            ? withoutChange(start, changes, changes[random(changes.length)]!.id)
            : kind === 1 && gone
              ? withChange(start, changes, { id, kind: 'undo', month: gone.month, skipId: gone.id })
              : withChange(start, changes, kind === 2 ? { id, kind: 'amount', month: row.month, row: row.key, amount: 100 + random(500) } : { id, kind: 'skip', month: row.month, row: row.key });
        if (!result.ok) continue;
        const before = new Map(changes.map((change) => [change.id, change.month]));
        changes = result.changes;
        const shown = after(start, ...changes);
        for (const change of changes) {
          if (before.has(change.id) && before.get(change.id) !== change.month) moved += 1;
          // Where the schedule on the page shows it; a month that was given its installment back shows no 0.
          const seen = change.kind === 'skip' ? shown.skips.find((one) => one.id === change.id)?.month : change.kind === 'amount' ? shown.open.find((one) => one.key === change.row)?.month : start.skips.find((one) => one.id === change.skipId)?.month;
          if (seen !== undefined) expect([round, step, change.id, change.month]).toEqual([round, step, change.id, seen]);
        }
        expect(sumOf(shown.open)).toBe(2_400);
        expect(named(start, changes)).toEqual(changes);
      }
    }
    expect(moved).toBeGreaterThan(20);
  });

  it('knows an equal schedule', () => {
    expect(sameSchedule(after(plan, skip(3, 'a')), after(plan, skip(3, 'b')))).toBe(true);
    expect(sameSchedule(plan, after(plan, amount(1, 499)))).toBe(false);
  });
});
