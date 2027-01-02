import { describe, expect, it } from 'vitest';
import { paidFiguresOf } from './paidFigures';

const AT = '2026-12-29T10:00:00Z';
const run = { calculated_at: AT, employee_count: 6, net_total: 600 };
type Summary = Parameters<typeof paidFiguresOf>[1];
type Exclusions = Parameters<typeof paidFiguresOf>[2];
const answer = (over: object = {}): Summary =>
  ({ problem: null, state: { status: 'ready', data: { calculated_at: AT, counts: { included: 6, left_out: 2 }, in_run: { net: 450 }, totals: { net: 600 }, ...over } } }) as unknown as Summary;
const hidden = { problem: 'hidden', state: { status: 'failed' } } as unknown as Summary;
const list = (total: number | null, status = 'ready', failed = false) => ({ total, failed, state: { status } }) as unknown as Exclusions;

describe('whom the run pays', () => {
  it('is what the server says of the people it pays, never of the whole run', () => {
    expect(paidFiguresOf(run, answer(), list(2))).toEqual({ state: 'known', people: 4, net: 450, leftOut: 2 });
  });

  it('the net is not guessed where the server withholds it, and is that of the run when nobody is left out', () => {
    expect(paidFiguresOf(run, answer({ in_run: null }), list(2))).toEqual({ state: 'known', people: 4, net: null, leftOut: 2 });
    expect(paidFiguresOf(run, answer({ in_run: null, counts: { included: 6, left_out: 0 } }), list(0))).toEqual({ state: 'known', people: 6, net: 600, leftOut: 0 });
  });

  it('is not known while it is read, when it failed, or when it is of another calculation', () => {
    expect(paidFiguresOf(run, { problem: null, state: { status: 'loading' } } as Summary, list(2)).state).toBe('checking');
    expect(paidFiguresOf(run, { ...hidden, problem: 'failed' }, list(2)).state).toBe('failed');
    expect(paidFiguresOf(run, answer({ calculated_at: '2026-12-29T11:00:00Z' }), list(2)).state).toBe('failed');
    expect(paidFiguresOf(run, answer({ calculated_at: '2026-12-29T13:00:00+03:00' }), list(2)).state).toBe('known');
  });

  it('a reader without the summary is told by the list of the left-out people, or that the figures are of the whole run', () => {
    expect(paidFiguresOf(run, hidden, list(2))).toEqual({ state: 'known', people: 4, net: null, leftOut: 2 });
    expect(paidFiguresOf(run, hidden, list(0))).toEqual({ state: 'known', people: 6, net: 600, leftOut: 0 });
    expect(paidFiguresOf(run, hidden, list(null, 'loading')).state).toBe('checking');
    expect(paidFiguresOf(run, hidden, list(null, 'failed', true)).state).toBe('failed');
    expect(paidFiguresOf(run, hidden, list(null, 'failed'))).toEqual({ state: 'whole', people: 6, net: 600 });
  });
});
