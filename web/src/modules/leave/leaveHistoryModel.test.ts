import { describe, expect, it } from 'vitest';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { http, HttpResponse } from 'msw';
import { daysIn, filterHistory, inOrder, readLeaveHistory, timeOf, totalsOf, typesOf, yearsOf } from './leaveHistoryModel';
import type { LeaveRequest } from './leaveTypes';

const TODAY = '2027-05-10';
let n = 0;
function leave(start: string, end: string, extra: Partial<LeaveRequest> = {}): LeaveRequest {
  n += 1;
  const days = (Date.parse(end) - Date.parse(start)) / 86_400_000 + 1;
  return {
    id: `r${n}`,
    employee_id: 'e',
    leave_type_id: 't',
    leave_type_code: 'annual',
    start_date: start,
    end_date: end,
    days,
    days_x100: days * 100,
    pay_breakdown: [],
    status: 'APPROVED',
    approval_request_id: null,
    requested_by_membership_id: null,
    note: null,
    decided_at: null,
    created_at: '2026-01-01T00:00:00Z',
    ...extra,
  };
}

describe('leave history of one employee (T-0200)', () => {
  it('puts a leave where it stands today; a closed one is never a leave', () => {
    expect(timeOf(leave('2027-05-01', '2027-05-09'), TODAY)).toBe('past');
    expect(timeOf(leave('2027-05-01', '2027-05-10'), TODAY)).toBe('current');
    expect(timeOf(leave('2027-05-10', '2027-05-10'), TODAY)).toBe('current');
    expect(timeOf(leave('2027-05-11', '2027-05-12', { status: 'PENDING' }), TODAY)).toBe('planned');
    expect(timeOf(leave('2027-05-01', '2027-05-20', { status: 'CANCELLED' }), TODAY)).toBe('closed');
    expect(timeOf(leave('2027-06-01', '2027-06-20', { status: 'REJECTED' }), TODAY)).toBe('closed');
  });

  it('filters by year and type; a leave over the turn of the year is in both', () => {
    const turn = leave('2026-12-30', '2027-01-02');
    const sick = leave('2027-03-01', '2027-03-02', { leave_type_code: 'sick' });
    const items = [sick, turn, leave('2025-03-01', '2025-03-02')];
    expect(yearsOf(items)).toEqual(['2027', '2026', '2025']);
    expect(typesOf(items)).toEqual(['sick', 'annual']);
    expect(filterHistory(items, { year: '2026', type: '' })).toEqual([turn]);
    expect(filterHistory(items, { year: '2027', type: '' })).toEqual([sick, turn]);
    expect(filterHistory(items, { year: '2027', type: 'sick' })).toEqual([sick]);
  });

  it('lists what comes nearest first and everything else newest first', () => {
    const a = leave('2027-06-01', '2027-06-02');
    const b = leave('2027-08-01', '2027-08-02');
    expect(inOrder([b, a], 'planned')).toEqual([a, b]);
    expect(inOrder([a, b], 'all')).toEqual([b, a]);
  });

  it('divides a leave over the turn of the year by its counted dates, or says it cannot', () => {
    const dates = ['2026-12-30', '2026-12-31', '2027-01-03'];
    const turn = leave('2026-12-30', '2027-01-03', { days: 3, days_x100: 300, counted_dates: dates });
    expect([daysIn(turn, '2026'), daysIn(turn, '2027'), daysIn(turn, '')]).toEqual([200, 100, 300]);
    expect(daysIn({ ...turn, counted_dates: undefined }, '2027')).toBeNull();
    expect(daysIn(leave('2027-02-01', '2027-02-01', { days_x100: 50, counted_dates: ['2027-02-01'] }), '2027')).toBe(50);
  });

  it('counts days per type, and keeps begun, coming and pending apart', () => {
    const items = [
      leave('2027-05-09', '2027-05-12'),
      leave('2027-01-10', '2027-01-10', { days_x100: 50 }),
      leave('2027-07-01', '2027-07-05'),
      leave('2027-08-01', '2027-08-02', { status: 'PENDING' }),
      leave('2027-09-01', '2027-09-30', { status: 'REJECTED' }),
      leave('2027-02-01', '2027-02-02', { leave_type_code: 'sick', status: 'CANCELLED' }),
      leave('2026-12-30', '2027-01-02'),
    ];
    expect(totalsOf(items, '2027', TODAY)).toEqual([{ code: 'annual', takenX100: 450, comingX100: 500, pendingX100: 200, undivided: 1 }]);
  });

  it('reads every page, and says so when a later one does not load', async () => {
    const all = [leave('2027-03-01', '2027-03-02'), leave('2027-02-01', '2027-02-02'), leave('2027-01-01', '2027-01-02')];
    const asked: Array<string | null> = [];
    let broken = false;
    const client = createMockApiClient([
      http.get('*/v1/leave/requests', ({ request }) => {
        const query = new URL(request.url).searchParams;
        const cursor = query.get('cursor');
        asked.push(`${query.get('employee_id')}:${query.get('limit')}:${cursor}`);
        if (broken && cursor) return HttpResponse.error();
        const at = Number(cursor ?? 0);
        return HttpResponse.json({ items: [all[at]], page: { has_more: at < 2, next_cursor: at < 2 ? String(at + 1) : null } });
      }),
    ]);
    expect((await readLeaveHistory(client, 'e')).data).toEqual({ items: all, complete: true });
    expect(asked).toEqual(['e:200:null', 'e:200:1', 'e:200:2']);
    broken = true;
    expect((await readLeaveHistory(client, 'e')).data).toEqual({ items: [all[0]], complete: false });
  });
});
