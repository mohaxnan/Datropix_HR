import { describe, expect, it } from 'vitest';
import type { PayrollRun, RunEntry } from '../payrollTypes';
import {
  NOTE_MAX,
  cameFrom,
  couldStay,
  courtServerErrors,
  finishPlan,
  fromMark,
  halfMoves,
  laterMonths,
  loweredNote,
  markedNote,
  parseShare,
  partOf,
  restOf,
  toMark,
  unfinishedSource,
  validateCourt,
  withoutLinks,
} from './sendingModel';

// What HR can do about a run that cannot be sent (T-0229).

/** An entry as the server returns it; `over` may be a body sent to add one. */
const entry = (over: Partial<Omit<RunEntry, 'code'>> & { code?: string | null }) =>
  ({ id: 'e', run_id: 'r', employee_id: 'p', kind: 'DEDUCTION', code: 'PHONE_BILL', amount: 100_000, overtime_minutes: null, note: 'n', file_count: 0, created_at: '', ...over }) as RunEntry;

describe('a part now, the rest later', () => {
  it('starts from what would be enough when only this entry is changed', () => {
    expect(couldStay({ amount: 100_000 }, 30_000)).toBe(70_000);
    expect(couldStay({ amount: 100_000 }, 120_000)).toBe(0);
    // Whole days, rounded down: one day less is never too much.
    expect(couldStay({ amount: 100_000, days: 5 }, 30_000)).toBe(3);
    expect(couldStay({ amount: 0, days: 5 }, 1)).toBe(0);
  });

  it('the two parts are always the whole, to the halala', () => {
    const whole = entry({ consent_on: '2026-12-01' });
    expect(partOf(whole, '333.33')).toEqual({ stays: 33_333 });
    expect(restOf(whole, 33_333)).toEqual({ employee_id: 'p', kind: 'DEDUCTION', code: 'PHONE_BILL', amount: 66_667, note: 'n' });
    expect(restOf(entry({ amount: null, days: 5, code: 'WORK_DAYS_DEDUCTED' }), 2)).toEqual({ employee_id: 'p', kind: 'DEDUCTION', days: 3, note: 'n' });
  });

  it('refuses nothing, the whole and nonsense', () => {
    expect(partOf(entry({}), ' ')).toEqual({ error: 'form.required' });
    expect(partOf(entry({}), '0')).toEqual({ error: 'form.amount' });
    expect(partOf(entry({}), '1000')).toEqual({ error: 'move.error.notLess' });
    expect(partOf(entry({ amount: null, days: 5 }), '2.5')).toEqual({ error: 'entries.error.days' });
  });

  it('later months: the open runs of this legal entity, those of its own group first, and the first month its group has no run of', () => {
    const run = (month: string, status: PayrollRun['status'] = 'DRAFT', legal_entity_id = 'a', pay_group_id = 'g') => ({ id: `${month}-${pay_group_id}`, month, status, legal_entity_id, pay_group_id }) as PayrollRun;
    const now = run('2026-11', 'CALCULATED');
    expect(laterMonths(now, [now, run('2027-01'), run('2026-12', 'LOCKED'), run('2027-02', 'DRAFT', 'b'), run('2026-10')])).toEqual({ open: [run('2027-01')], own: true, next: '2027-02' });
    expect(laterMonths(now, [now])).toEqual({ open: [], own: false, next: '2026-12' });
    // A run of another group can pay him by then, but it holds no month of this group (q988-1).
    const other = run('2026-12', 'DRAFT', 'a', 'other');
    expect(laterMonths(now, [now, other])).toEqual({ open: [other], own: false, next: '2026-12' });
    expect(laterMonths(now, [now, other, run('2027-01')]).open).toEqual([run('2027-01'), other]);
  });

  it('a moved amount never goes to a trial run, which still holds its month (T-0244 S9)', () => {
    const run = (month: string, is_trial = false) => ({ id: month, month, status: 'DRAFT', legal_entity_id: 'a', is_trial }) as PayrollRun;
    const now = run('2026-11');
    expect(laterMonths(now, [now, run('2026-12', true), run('2027-01')])).toEqual({ open: [run('2027-01')], own: true, next: '2027-02' });
    expect(laterMonths(now, [now, run('2026-12', true)])).toEqual({ open: [], own: false, next: '2027-01' });
  });
});

describe('a split or move left half-way (q546-1)', () => {
  const here = entry({ id: 'aaaaaaaa-1111-4111-8111-111111111111', amount: 100_000 });
  const laterRun = { id: 'next', month: '2026-12', status: 'DRAFT', legal_entity_id: 'a' } as PayrollRun;
  const rest = entry({ id: 'bbbbbbbb-2222-4222-8222-222222222222', run_id: 'next', ...restOf(here, 70_000, 'from 2026-11') });

  it('the note keeps what was there and adds one line, within what the server keeps', () => {
    expect(fromMark(here.id)).toBe('#from-aaaaaaaa');
    expect(toMark(here.id)).toBe('#to-aaaaaaaa');
    expect(rest).toMatchObject({ amount: 30_000, note: 'n\nfrom 2026-11 #from-aaaaaaaa' });
    expect(markedNote(null, 'x')).toBe('x');
    // Too long: the free text is shortened, the link lines stay whole.
    const long = markedNote(`${'y'.repeat(NOTE_MAX)}\nfrom x #from-aaaaaaaa`, 'to y #to-bbbbbbbb');
    expect(long).toHaveLength(NOTE_MAX);
    expect(long.endsWith('…\nfrom x #from-aaaaaaaa\nto y #to-bbbbbbbb')).toBe(true);
    expect(withoutLinks('a\nfrom x #from-aaaaaaaa\nb\nto y #to-bbbbbbbb')).toBe('a\nb');
    // Without a "from" text the rest gets the free text only.
    expect(restOf(rest, 10_000).note).toBe('n');
  });

  it('is found while the entry here does not name the later one', () => {
    expect(halfMoves([here], [{ run: laterRun, entries: [rest] }])).toEqual([{ entry: here, later: rest, laterRun }]);
    // Finished: the entry here names where its rest went.
    const lowered = { ...here, amount: 70_000, note: loweredNote(here, 'to 2026-12', rest) };
    expect(halfMoves([lowered], [{ run: laterRun, entries: [rest] }])).toEqual([]);
    // Moved whole and deleted here; another person's entry; an entry without a link; a "to" link is not a "from".
    expect(halfMoves([], [{ run: laterRun, entries: [rest] }])).toEqual([]);
    expect(halfMoves([{ ...here, employee_id: 'q' }], [{ run: laterRun, entries: [rest] }])).toEqual([]);
    expect(halfMoves([here], [{ run: laterRun, entries: [{ ...rest, note: 'n #aaaaaaaa' }] }])).toEqual([]);
    expect(halfMoves([here], [{ run: laterRun, entries: [{ ...rest, note: 'n #to-aaaaaaaa' }] }])).toEqual([]);
  });

  describe('a rest that is split or moved again (q552-1)', () => {
    // April A = 1,000 SAR; 300 stays and 700 goes to May (B); then B is moved, or split, to June (C). Both steps
    // finished. Seen from April nothing may be half-way: finishing or taking back would delete money in its place.
    const runOf = (month: string) => ({ id: month, month, status: 'DRAFT', legal_entity_id: 'a' }) as PayrollRun;
    const [april, may, june] = [runOf('2026-04'), runOf('2026-05'), runOf('2026-06')];
    const ids = { a: 'aaaaaaaa-1111-4111-8111-111111111111', b: 'bbbbbbbb-2222-4222-8222-222222222222', c: 'cccccccc-3333-4333-8333-333333333333' };
    /** The two steps as the dialogs make them: the rest in the later month, then the entry here lowered or deleted. */
    function step(from: RunEntry, stays: number, laterId: string, laterMonth: string) {
      const later = entry({ id: laterId, run_id: laterMonth, ...restOf(from, stays, `from ${from.run_id}`) });
      const left = stays === 0 ? null : { ...from, amount: stays, note: loweredNote(from, `to ${laterMonth}`, later) };
      return { later, left };
    }
    const a = entry({ id: ids.a, run_id: april.id, amount: 100_000, note: 'phone' });
    const first = step(a, 30_000, ids.b, may.id);

    it('split, then the rest moved: April is not half-way, May is not half-way', () => {
      const second = step(first.later, 0, ids.c, june.id);
      expect(second.left).toBeNull();
      expect(halfMoves([first.left!], [{ run: may, entries: [] }, { run: june, entries: [second.later] }])).toEqual([]);
      expect(halfMoves([], [{ run: june, entries: [second.later] }])).toEqual([]);
    });

    it('split, then the rest split again: no month is half-way', () => {
      const second = step(first.later, 20_000, ids.c, june.id);
      expect(halfMoves([first.left!], [{ run: may, entries: [second.left!] }, { run: june, entries: [second.later] }])).toEqual([]);
      expect(halfMoves([second.left!], [{ run: june, entries: [second.later] }])).toEqual([]);
    });

    it('each step is still found half-way on its own page', () => {
      // April not lowered yet: the May entry is its rest.
      expect(halfMoves([a], [{ run: may, entries: [first.later] }])).toEqual([{ entry: a, later: first.later, laterRun: may }]);
      // May not lowered yet after its own split: found on May, and only there.
      const second = step(first.later, 20_000, ids.c, june.id);
      expect(halfMoves([first.later], [{ run: june, entries: [second.later] }])).toEqual([{ entry: first.later, later: second.later, laterRun: june }]);
      expect(halfMoves([first.left!], [{ run: may, entries: [first.later] }, { run: june, entries: [second.later] }])).toEqual([]);
    });

    it('a rest whose earlier entry still holds the whole amount may not be split or moved again', () => {
      // April not lowered: refused, April named.
      expect(unfinishedSource(first.later, [{ run: april, entries: [a] }])).toEqual({ source: a, run: april });
      // April lowered (names May), or moved whole and deleted: allowed.
      expect(unfinishedSource(first.later, [{ run: april, entries: [first.left!] }])).toBeNull();
      expect(unfinishedSource(first.later, [{ run: april, entries: [] }])).toBeNull();
      // Not a rest at all; another person's entry with the same short id is not its source.
      expect(unfinishedSource(a, [])).toBeNull();
      expect(unfinishedSource(first.later, [{ run: april, entries: [{ ...a, employee_id: 'q' }] }])).toBeNull();
    });

    it('the new entry carries only its own link; the free text goes with it', () => {
      const second = step(first.later, 0, ids.c, june.id);
      expect(first.later.note).toBe('phone\nfrom 2026-04 #from-aaaaaaaa');
      expect(second.later.note).toBe('phone\nfrom 2026-05 #from-bbbbbbbb');
      // Lowered after it was itself a rest: both its links, and still only one "from".
      const lowered = step(first.later, 20_000, ids.c, june.id).left!;
      expect(lowered.note).toBe('phone\nfrom 2026-04 #from-aaaaaaaa\nto 2026-06 #to-cccccccc');
      expect(cameFrom(lowered)).toBe('aaaaaaaa');
    });
  });

  it('finishing is reckoned from the entries as they are now', () => {
    expect(finishPlan(here, rest)).toEqual({ stays: 70_000 });
    expect(finishPlan(here, { amount: 100_000 })).toEqual({ stays: null });
    // Somebody lowered the entry here below the rest, or one is in days: it cannot be finished, only taken back.
    expect(finishPlan({ amount: 20_000 }, rest)).toBeNull();
    expect(finishPlan({ amount: null, days: 5 }, rest)).toBeNull();
    expect(finishPlan({ amount: null, days: 5 }, { amount: null, days: 2 })).toEqual({ stays: 3 });
  });
});

describe('a court decision', () => {
  const values = { reference: ' 44/1 ', decided_on: '2026-12-01', unit: 'SHARE' as const, amount: '', share: '62.5' };

  it('is an amount or a share of more than half', () => {
    expect(parseShare('٦٢٫٥٪')).toBe(6250);
    expect(parseShare('50')).toBeNull();
    expect(parseShare('100.01')).toBeNull();
    expect(validateCourt(values, '2026-12-17').body).toEqual({ reference: '44/1', decided_on: '2026-12-01', share_bp: 6250 });
    // What stands in the field that is hidden now is not sent.
    expect(validateCourt({ ...values, unit: 'AMOUNT', amount: '3,000' }, '2026-12-17').body).toEqual({ reference: '44/1', decided_on: '2026-12-01', month_amount: 300_000 });
    expect(validateCourt({ ...values, reference: '', decided_on: '2026-12-18', share: '50' }, '2026-12-17').errors).toEqual({
      reference: 'form.required',
      decided_on: 'court.error.future',
      share: 'court.error.share',
    });
  });

  it('a refusal about the person is not under a field', () => {
    expect(courtServerErrors([{ field: 'employee_id', code: 'DECISION_IN_FORCE' }])).toEqual({ errors: {}, whole: 'court.error.inForce' });
    expect(courtServerErrors([{ field: 'reference', code: 'TOO_LONG' }])).toEqual({ errors: { reference: 'form.tooLong' }, whole: null });
  });
});
