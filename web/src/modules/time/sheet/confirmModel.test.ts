import { describe, expect, it } from 'vitest';
import { acceptedMinutes, confirmBlockers, refusedBlockers, reopenProblem, summaryOf } from './confirmModel';
import type { SheetEmployee, TimeSheet } from './sheetTypes';

const sheet = (over: { counts?: object; policy?: object; differences?: object } & Record<string, unknown> = {}) =>
  ({
    status: 'OPEN',
    facts_key: 'k',
    closes_on: '2026-11-30',
    computed_to: '2026-11-30',
    no_punches: false,
    ...over,
    counts: { open_items: 0, must_items: 0, ...over.counts },
    policy: { open_exceptions: 'WARN', ...over.policy },
    differences: { earlier: 0, since_confirmed: 0, added: 0, ...over.differences },
  }) as unknown as TimeSheet;
const codes = (value: TimeSheet, today = '2026-12-01') => confirmBlockers(value, today).map((blocker) => blocker.code);

describe('confirmBlockers', () => {
  it('a finished month with nothing that must be decided can be confirmed from the day after it closes', () => {
    expect(codes(sheet())).toEqual([]);
    expect(codes(sheet(), '2026-11-30')).toEqual(['NOT_OVER']);
    expect(codes(sheet({ counts: { open_items: 3 } }))).toEqual([]);
  });

  it('names everything at once', () => {
    const all = sheet({ facts_key: null, counts: { open_items: 4, must_items: 2 }, differences: { earlier: 1 } });
    expect(confirmBlockers(all, '2026-11-20')).toEqual([
      { code: 'REACH' },
      { code: 'NOT_OVER' },
      { code: 'DIFFERENCES', count: 1 },
      { code: 'MUST', count: 2 },
    ]);
  });

  it('counts every open row when the company stops at any of them, and none in a month without punches', () => {
    const counts = { open_items: 4, must_items: 2 };
    expect(confirmBlockers(sheet({ counts, policy: { open_exceptions: 'STOP' } }), '2026-12-01')).toEqual([{ code: 'STOP', count: 4 }]);
    expect(codes(sheet({ counts, no_punches: true }))).toEqual([]);
  });

  it('a refusal the sheet does not explain still gives its reason', () => {
    const of = (field: string, code: string) => refusedBlockers(sheet(), '2026-12-01', { field, code }).map((blocker) => blocker.code);
    expect(of('differences', 'ITEMS_OPEN')).toEqual(['ELSEWHERE']);
    expect(of('items', 'ITEMS_OPEN')).toEqual(['ITEMS']);
    expect(of('month', 'NOT_OVER')).toEqual(['NOT_OVER']);
    expect(of('employees', 'OUT_OF_REACH')).toEqual(['REACH']);
  });
});

describe('the numbers and the fields', () => {
  it('adds up everyone who is not left out', () => {
    const person = (state: string, absent_days: number, overtime_accepted_minutes: number) =>
      ({ state, totals: { absent_days, overtime_accepted_minutes } }) as unknown as SheetEmployee;
    expect(summaryOf([person('CLEAR', 2, 0), person('CLEAR', 1, 60), person('EXCLUDED', 9, 99)])).toMatchObject({
      people: 3,
      excluded: 1,
      absent_days: 3,
      absent_people: 2,
      overtime_accepted_minutes: 60,
      overtime_people: 1,
    });
  });

  it('checks the reason of a reopening and the accepted minutes', () => {
    expect(reopenProblem(' 123456789 ', 300)).toBe('reopen.reasonLength');
    expect(reopenProblem('1234567890', 300)).toBeNull();
    expect(reopenProblem('x'.repeat(301), 300)).toBe('reopen.reasonLength');
    expect([acceptedMinutes('0', 60), acceptedMinutes('60', 60)]).toEqual([0, 60]);
    expect([acceptedMinutes('61', 60), acceptedMinutes('', 60), acceptedMinutes('1.5', 60), acceptedMinutes('-1', 60)]).toEqual([null, null, null, null]);
  });
});
