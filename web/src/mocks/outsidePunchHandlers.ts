import { addDays } from '@datropix/date-utils';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { saudiDateOf, toSaudiInstant } from '@/modules/time/timeModel';
import type { OutsidePunch, OutsidePunchReason, PunchRecord } from '@/modules/time/timeTypes';
import { MOCK_ME } from './approvalsHandlers';
import type { TimeDb } from './timeHandlers';

/**
 * Punches outside every punch window (T-0255 S1) as `contracts/openapi.yaml` tells: listed with the reason, accepted
 * for one work day, taken back. The mock reads no windows: which punch is outside stands in `db.outside`.
 */
export interface OutsideMark {
  /** Null: a window has the punch by now; then it is listed only while it is accepted. */
  reason: OutsidePunchReason | null;
  accepted: { work_date: string; at: string; by: string } | null;
}

/** The day a punch counts on: none while it waits outside the windows. */
export function countsOn(db: TimeDb, punch: PunchRecord): string | null {
  const mark = db.outside.get(punch.id);
  if (mark?.accepted) return mark.accepted.work_date;
  return mark?.reason ? null : saudiDateOf(punch.punched_at);
}

function view(punch: PunchRecord, mark: OutsideMark): OutsidePunch {
  const local = saudiDateOf(punch.punched_at);
  return {
    punch_id: punch.id,
    employee_id: punch.employee_id,
    punched_at: punch.punched_at,
    direction: punch.direction,
    source: punch.source,
    work_date: mark.accepted?.work_date ?? local,
    reason: mark.reason,
    state: mark.accepted ? 'ACCEPTED' : 'OPEN',
    accept_for: [local, addDays(local, -1)],
    accepted_at: mark.accepted?.at ?? null,
    accepted_by_membership_id: mark.accepted?.by ?? null,
  };
}

const refuse = (status: number, code: string, details: Array<{ field: string; code: string }> = []) =>
  HttpResponse.json({ error: { code, message: code, request_id: '0b8e6f5c-1d2a-4c3b-9e8f-7a6b5c4d3e2f', details } }, { status });

export function createOutsidePunchHandlers(db: TimeDb): RequestHandler[] {
  const find = (id: unknown) => {
    const punch = db.punches.find((one) => one.id === id);
    return punch ? { punch, mark: db.outside.get(punch.id) } : null;
  };
  return [
    http.get('*/v1/time/outside-punches', ({ request }) => {
      const query = new URL(request.url).searchParams;
      const [from, to] = [query.get('from') ?? '', query.get('to') ?? ''];
      if (to < from) return refuse(400, 'VALIDATION_FAILED', [{ field: 'to', code: 'BEFORE_FROM' }]);
      if (to > addDays(from, 30)) return refuse(400, 'VALIDATION_FAILED', [{ field: 'to', code: 'RANGE_TOO_LONG' }]);
      const person = query.get('employee_id');
      if (person && !db.employees.some((one) => one.id === person)) return refuse(404, 'NOT_FOUND');
      const state = query.get('state');
      const rows = db.punches
        .flatMap((punch) => {
          const mark = db.outside.get(punch.id);
          return mark && (mark.reason || mark.accepted) ? [view(punch, mark)] : [];
        })
        .filter((row) => (!person || row.employee_id === person) && row.work_date >= from && row.work_date <= to && (!state || row.state === state))
        .sort((a, b) => a.punched_at.localeCompare(b.punched_at) || a.punch_id.localeCompare(b.punch_id));
      // The cursor is the last row, not a count: a row that leaves the list moves nothing.
      const after = query.get('cursor');
      const rest = after ? rows.filter((row) => `${row.punched_at}_${row.punch_id}` > after) : rows;
      const items = rest.slice(0, Number(query.get('limit') ?? 50));
      const last = items.at(-1);
      const has_more = items.length < rest.length;
      return HttpResponse.json({ items, page: { has_more, next_cursor: has_more && last ? `${last.punched_at}_${last.punch_id}` : null } });
    }),
    http.post('*/v1/time/outside-punches/:id/acceptance', async ({ params, request }) => {
      const found = find(params.id);
      if (!found) return refuse(404, 'NOT_FOUND');
      if (found.mark?.accepted) return refuse(409, 'CONFLICT', [{ field: 'punch_id', code: 'ALREADY_ACCEPTED' }]);
      if (!found.mark?.reason) return refuse(409, 'CONFLICT', [{ field: 'punch_id', code: 'INSIDE_WINDOW' }]);
      const open = view(found.punch, found.mark);
      const day = ((await request.json()) as { work_date?: string }).work_date ?? open.work_date;
      if (!open.accept_for.includes(day)) return refuse(400, 'VALIDATION_FAILED', [{ field: 'work_date', code: 'NOT_A_DAY_OF_THE_PUNCH' }]);
      found.mark.accepted = { work_date: day, at: new Date().toISOString(), by: MOCK_ME };
      return HttpResponse.json(view(found.punch, found.mark), { status: 201 });
    }),
    http.delete('*/v1/time/outside-punches/:id/acceptance', ({ params }) => {
      const found = find(params.id);
      if (!found?.mark?.accepted) return refuse(404, 'NOT_FOUND');
      found.mark.accepted = null;
      return new HttpResponse(null, { status: 204 });
    }),
  ];
}

/** A check-out that no window took, one in the early morning, and one somebody accepted before the windows were widened. */
export function seedOutsidePunches(db: TimeDb) {
  const people = db.employees.filter((one) => one.status === 'ACTIVE');
  const last = (index: number) => {
    const own = db.punches.filter((punch) => punch.employee_id === people[index]?.id && punch.direction === 'OUT');
    return own.at(-1);
  };
  const midday = last(1);
  if (midday) {
    midday.punched_at = new Date(toSaudiInstant(saudiDateOf(midday.punched_at), '12:40')).toISOString();
    db.outside.set(midday.id, { reason: 'BETWEEN_WINDOWS', accepted: null });
  }
  const night = last(2);
  if (night) {
    night.punched_at = new Date(toSaudiInstant(addDays(saudiDateOf(night.punched_at), 1), '01:20')).toISOString();
    db.outside.set(night.id, { reason: 'OUTSIDE_DAY', accepted: null });
  }
  const widened = last(3);
  if (widened) {
    const day = saudiDateOf(widened.punched_at);
    db.outside.set(widened.id, { reason: null, accepted: { work_date: day, at: toSaudiInstant(addDays(day, 1), '09:15'), by: MOCK_ME } });
  }
}
