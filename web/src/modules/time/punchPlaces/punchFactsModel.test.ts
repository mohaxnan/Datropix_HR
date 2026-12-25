import { describe, expect, it } from 'vitest';
import { notChecked } from '@/mocks/timeHandlers';
import type { PunchRecord } from '../timeTypes';
import { isReleasable, matchesPunchFilter, mayHavePosition, outsideByDay, placeLine, releaseReasonError } from './punchFactsModel';

const punch = (patch: Partial<PunchRecord>): PunchRecord => ({
  id: '81000000-0000-4000-8000-000000000001',
  employee_id: '82000000-0000-4000-8000-000000000001',
  punched_at: '2026-12-20T05:00:00Z',
  direction: 'IN',
  source: 'SELF_WEB',
  recorded_by_membership_id: null,
  created_at: '2026-12-20T05:00:00Z',
  ...notChecked(),
  ...patch,
});
const pick = (ar: string, en: string) => en || ar;

describe('punch place facts (T-0242 W3)', () => {
  it('the place line: inside by name, outside with or without distance, not checked', () => {
    expect(placeLine(punch({ verdict: 'INSIDE', location: { id: 'x', name_ar: 'المكتب', name_en: 'Office' } }), pick)).toEqual({
      key: 'punchView.verdict.INSIDE',
      values: { place: 'Office' },
    });
    expect(placeLine(punch({ verdict: 'INSIDE' }), pick).key).toBe('punchView.verdict.INSIDE_UNNAMED');
    expect(placeLine(punch({ verdict: 'OUTSIDE', distance_m: 420 }), pick)).toEqual({ key: 'punchView.verdict.OUTSIDE_DISTANCE', values: { n: 420 } });
    expect(placeLine(punch({ verdict: 'OUTSIDE' }), pick).key).toBe('punchView.verdict.OUTSIDE');
    expect(placeLine(punch({ source: 'MANUAL' }), pick).key).toBe('punchView.verdict.NOT_CHECKED');
  });

  it('a position may be kept only for a self-punch not plainly inside', () => {
    expect(mayHavePosition(punch({ verdict: 'OUTSIDE', flags: ['OUTSIDE_FENCE'] }))).toBe(true);
    expect(mayHavePosition(punch({ source: 'SELF_MOBILE', verdict: 'INSIDE', flags: ['LOW_ACCURACY'] }))).toBe(true);
    expect(mayHavePosition(punch({ verdict: 'INSIDE' }))).toBe(false);
    expect(mayHavePosition(punch({ source: 'MANUAL' }))).toBe(false);
    expect(mayHavePosition(punch({ source: 'IMPORT', verdict: 'OUTSIDE' }))).toBe(false);
  });

  it('filters and counts outside punches per Saudi day', () => {
    const outside = punch({ verdict: 'OUTSIDE' });
    const mocked = punch({ verdict: 'INSIDE', flags: ['MOCKED_POSITION'] });
    expect(matchesPunchFilter(outside, 'outside')).toBe(true);
    expect(matchesPunchFilter(mocked, 'outside')).toBe(false);
    expect(matchesPunchFilter(mocked, 'mocked')).toBe(true);
    expect(matchesPunchFilter(punch({}), 'all')).toBe(true);
    // 22:30 UTC is already the next day in Saudi time (UTC+3).
    expect(
      outsideByDay([
        outside,
        punch({ verdict: 'OUTSIDE', punched_at: '2026-12-20T22:30:00Z' }),
        punch({ verdict: 'OUTSIDE', punched_at: '2026-12-20T08:00:00Z' }),
        mocked,
      ]),
    ).toEqual([
      { date: '2026-12-20', count: 2 },
      { date: '2026-12-21', count: 1 },
    ]);
  });

  it('release: only the bound phone; the reason is required, 3–300 characters', () => {
    expect(isReleasable('ACTIVE')).toBe(true);
    expect(isReleasable('REPLACED')).toBe(false);
    expect(isReleasable('PENDING')).toBe(false);
    expect(releaseReasonError('   ')).toBe('reasonError');
    expect(releaseReasonError('ab')).toBe('reasonLength');
    expect(releaseReasonError('x'.repeat(301))).toBe('reasonLength');
    expect(releaseReasonError('Lost phone')).toBeNull();
  });
});
