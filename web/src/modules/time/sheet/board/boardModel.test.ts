import { describe, expect, it } from 'vitest';
import type { SheetBoardIssue, SheetBoardRowResult } from '../sheetTypes';
import {
  allowing,
  batchOf,
  countOf,
  defaultPeriod,
  lastJudgedDay,
  markablePeriod,
  minutesOfDay,
  offeredActions,
  reasonProblem,
  refusalsOf,
  skippedDays,
  toActionInput,
  waivedDays,
  wholeMonth,
} from './boardModel';
import { monthRange } from '@/modules/leave/leaveModel';

const issue = (over: Partial<SheetBoardIssue> = {}): SheetBoardIssue => ({
  kind: 'ABSENCE',
  state: 'OPEN',
  employee: { id: 'e1', employee_code: 'E-1', full_name_ar: 'أ', full_name_en: 'A' },
  org_unit_id: null,
  work_date: '2026-11-02',
  own_record: false,
  facts_key: 'f1',
  day_status: 'ABSENT',
  check_in: null,
  check_out: null,
  late_minutes: 0,
  early_leave_minutes: 0,
  short_minutes: 0,
  deducted_minutes: 0,
  decision: null,
  day_changed: false,
  actions: ['APPLY', 'WAIVE'],
  ...over,
});

describe('actions', () => {
  it('offers an action when one chosen issue allows it, and sends it only for those', () => {
    const absence = issue();
    const late = issue({ kind: 'LATE', employee: { ...absence.employee, id: 'e2' }, state: 'APPLIED', actions: ['WAIVE'] });
    const decided = issue({ employee: { ...absence.employee, id: 'e3' }, state: 'WAIVED', actions: ['UNDO'] });
    expect(offeredActions([absence, late, decided])).toEqual(['APPLY', 'WAIVE', 'UNDO']);
    expect(allowing([absence, late, decided], 'APPLY')).toEqual([absence]);
    expect(offeredActions([issue({ actions: [] })])).toEqual([]);
  });

  it('u695-1: counts the issues an action does not apply to apart from those over the 200 of one call', () => {
    const absences = Array.from({ length: 205 }, (_, n) => issue({ employee: { ...issue().employee, id: `e${n}` } }));
    const late = issue({ kind: 'LATE', state: 'APPLIED', actions: ['WAIVE'] });
    const apply = batchOf([...absences, late], 'APPLY');
    expect(apply.sent).toHaveLength(200);
    expect(apply.sent[0]).toBe(absences[0]);
    expect(apply).toMatchObject({ notApplicable: 1, later: 5 });
    expect(batchOf([late], 'WAIVE')).toMatchObject({ sent: [late], notApplicable: 0, later: 0 });
  });

  it('checks the reason as the server does', () => {
    expect(reasonProblem('WAIVE', '  ')).toBe('REQUIRED');
    expect(reasonProblem('WAIVE', 'ab')).toBe('LENGTH');
    expect(reasonProblem('WAIVE', 'x'.repeat(301))).toBe('LENGTH');
    expect(reasonProblem('WAIVE', 'عذر طبي')).toBeNull();
    expect(reasonProblem('APPLY', '')).toBeNull();
    expect(reasonProblem('APPLY', 'ab')).toBe('LENGTH');
    expect(reasonProblem('UNDO', '')).toBeNull();
  });

  it('sends the facts with APPLY and WAIVE, none and no reason with UNDO', () => {
    expect(toActionInput('WAIVE', [issue()], ' عذر طبي ')).toEqual({
      action: 'WAIVE',
      reason: 'عذر طبي',
      rows: [{ employee_id: 'e1', work_date: '2026-11-02', kind: 'ABSENCE', facts_key: 'f1' }],
    });
    expect(toActionInput('APPLY', [issue()], '')).not.toHaveProperty('reason');
    expect(toActionInput('UNDO', [issue()], 'ignored')).toEqual({
      action: 'UNDO',
      rows: [{ employee_id: 'e1', work_date: '2026-11-02', kind: 'ABSENCE', facts_key: null }],
    });
  });
});

describe('q687-4: a waiver covers every minute of the day', () => {
  it('lists each minute kind of a day', () => {
    expect(minutesOfDay(issue({ late_minutes: 12, early_leave_minutes: 30 }))).toEqual([
      { kind: 'LATE', minutes: 12 },
      { kind: 'EARLY_LEAVE', minutes: 30 },
    ]);
    const late = issue({ kind: 'LATE', late_minutes: 12, early_leave_minutes: 30 });
    expect(waivedDays([issue(), late, issue({ kind: 'MISSING_PUNCH' })])).toEqual([late]);
  });
});

describe('q687-7: refusals', () => {
  it('pairs each refused result with the issue sent, a single one too', () => {
    const one = issue();
    const results: SheetBoardRowResult[] = [
      { employee_id: 'e1', work_date: '2026-11-02', kind: 'ABSENCE', outcome: 'REFUSED', decision_id: null, code: 'DAY_CHANGED' },
    ];
    expect(refusalsOf([one], results)).toEqual([{ issue: one, code: 'DAY_CHANGED' }]);
    const done: SheetBoardRowResult = { ...results[0]!, outcome: 'DONE', decision_id: 'd1', code: null };
    expect(refusalsOf([one], [done])).toEqual([]);
    expect(refusalsOf([one], [{ ...results[0]!, code: null }])).toEqual([{ issue: one, code: 'other' }]);
  });
});

describe('counts and days', () => {
  const counts = [
    { kind: 'ABSENCE' as const, open: 2, applied: 1, waived: 0 },
    { kind: 'LATE' as const, open: 0, applied: 4, waived: 3 },
  ];

  it('counts a kind in one state or in all', () => {
    expect(countOf(counts, 'ALL', 'OPEN')).toBe(2);
    expect(countOf(counts, 'LATE', '')).toBe(7);
    expect(countOf(counts, 'LATE', 'WAIVED')).toBe(3);
  });

  it('starts on yesterday in the running month and on the whole month before it', () => {
    expect(defaultPeriod(monthRange('2026-12'), '2026-12-26')).toEqual({ from: '2026-12-25', to: '2026-12-25' });
    expect(defaultPeriod(monthRange('2026-11'), '2026-12-26')).toEqual({ from: '2026-11-01', to: '2026-11-30' });
    // On the first of the month nothing is judged yet.
    expect(lastJudgedDay(monthRange('2026-12'), '2026-12-01')).toBeNull();
    expect(defaultPeriod(monthRange('2026-12'), '2026-12-01')).toEqual({ from: '2026-12-01', to: '2026-12-01' });
    expect(wholeMonth(monthRange('2026-12'), '2026-12-26')).toEqual({ from: '2026-12-01', to: '2026-12-25' });
  });

  it('marks only days that are over', () => {
    expect(markablePeriod({ from: '2026-12-20', to: '2026-12-31' }, monthRange('2026-12'), '2026-12-26')).toEqual({ from: '2026-12-20', to: '2026-12-25' });
    expect(markablePeriod({ from: '2026-12-26', to: '2026-12-26' }, monthRange('2026-12'), '2026-12-26')).toBeNull();
  });

  it('q687-3: says how many open rows each skipped day still holds', () => {
    const readiness = {
      legal_entity_id: 'x',
      month: '2026-11',
      ready_days: 0,
      open_days: 1,
      days: [{ date: '2026-11-03', marked: false, ready: false, open_items: 2, marked_by: null, marked_at: null }],
    };
    expect(skippedDays({ changed: 0, skipped: ['2026-11-03'], readiness })).toEqual([{ date: '2026-11-03', open: 2 }]);
  });
});
