import { http, HttpResponse, type RequestHandler } from 'msw';
import type { LeaverDay, SettlementAttendance, SheetRequest } from '@/modules/eos/attendance/attendanceModel';
import type { Settlement } from '@/modules/eos/eosTypes';
import type { EosDb } from './eosHandlers';

/**
 * The attendance review before a settlement (T-0290 S-SHEET, `eos/src/settlement_sheets.rs`). The days of a leaver are given by
 * a test; without them there is nothing to review. Synthetic data only.
 */
export interface MockSheet {
  days: LeaverDay[];
  /** Newest first, with the days each confirmation was for. */
  requests: Array<SheetRequest & { days_key?: string }>;
  /** Employees who can confirm his attendance. */
  reviewers: string[];
}

export function mockLeaverDay(work_date: string, patch: Partial<LeaverDay> = {}): LeaverDay {
  return { work_date, day_status: 'PRESENT', check_in: `${work_date}T05:00:00Z`, check_out: `${work_date}T14:00:00Z`, late_minutes: 0, early_leave_minutes: 0, short_minutes: 0, excused_minutes: 0, overtime_minutes: 0, deduction_exempt: false, items: [], ...patch };
}

export function giveMockSheet(db: EosDb, settlement: Settlement, sheet: Partial<MockSheet>): MockSheet {
  const full = { days: [], requests: [], reviewers: [], ...sheet };
  db.sheets.set(settlement.id, full);
  return full;
}

const person = (db: EosDb, id: string | null): SheetRequest['asked_by'] => {
  const one = db.loans.people.employees.find((employee) => employee.id === id);
  return one ? { id: one.id, employee_code: one.employee_code, full_name_ar: one.full_name_ar, full_name_en: one.full_name_en } : null;
};
const keyOf = (s: Settlement, sheet: MockSheet) => JSON.stringify([s.last_working_day, sheet.days]);
const isOpen = (s: Settlement) => s.status === 'DRAFT' || s.status === 'PENDING_APPROVAL';

function standing(db: EosDb, s: Settlement) {
  const sheet = db.sheets.get(s.id) ?? { days: [], requests: [], reviewers: [] };
  const newest = sheet.requests[0];
  const state = !newest || (newest.state === 'PENDING' && !isOpen(s)) ? 'NOT_ASKED' : newest.state;
  const changed = state === 'CONFIRMED' && newest?.days_key !== keyOf(s, sheet);
  const asker = newest?.asked_by?.id ?? null;
  const pending = state === 'PENDING';
  const could = pending ? [...new Set([...sheet.reviewers, ...(newest?.handed_to ? [newest.handed_to.id] : [])])].filter((id) => id !== s.employee_id && id !== asker) : [];
  const owner = pending && db.owner;
  return { sheet, newest, state, changed, pending, could, owner, satisfied: (sheet.days.length === 0 && s.last_working_day < db.loans.today) || (state === 'CONFIRMED' && !changed), decides: owner || (!!db.me && could.includes(db.me)),
    /** He confirms attendance of the leaver, or it was handed to him. */
    reaches: sheet.requests.length > 0 && !!db.me && db.me !== s.employee_id && (sheet.reviewers.includes(db.me) || newest?.handed_to?.id === db.me) } as const;
}

/** What the list and the settlement say of it. */
export function sheetOf(db: EosDb, s: Settlement): Settlement['attendance_sheet'] {
  const { state, changed } = standing(db, s);
  return { state, changed };
}
export function sheetWarnings(db: EosDb, s: Settlement): string[] {
  const now = standing(db, s);
  // Nobody gave this settlement any days: nothing is said of them.
  if (!db.sheets.has(s.id) || now.satisfied || s.status === 'CANCELLED') return [];
  return [...(now.changed ? ['ATTENDANCE_SHEET_CHANGED'] : isOpen(s) ? ['ATTENDANCE_SHEET_MISSING'] : []), ...(now.pending && now.could.length === 0 && !now.owner ? ['NO_SHEET_REVIEWER'] : [])];
}
/** Why it is not sent; null = nothing is in the way. */
export const sheetStops = (db: EosDb, s: Settlement): string | null => (db.needsSheet ? (sheetWarnings(db, s)[0] ?? null) : null);

const refuse = (status: number, field: string, code: string) => HttpResponse.json({ error: { code: status === 400 ? 'VALIDATION_FAILED' : 'CONFLICT', message: code, details: [{ field, code }] } }, { status });

const denied = () => HttpResponse.json({ error: { code: 'FORBIDDEN', message: 'Not allowed' } }, { status: 403 });

export function createSettlementSheetHandlers(db: EosDb): RequestHandler[] {
  const answer = (s: Settlement): SettlementAttendance => {
    const now = standing(db, s);
    const own = db.me === s.employee_id && !db.owner;
    const nobody = now.pending && now.could.length === 0 && !now.owner;
    return {
      settlement_id: s.id,
      employee: person(db, s.employee_id),
      last_working_day: s.last_working_day,
      state: now.state,
      changed: now.changed,
      required: db.needsSheet,
      satisfied: now.satisfied,
      days: now.sheet.days,
      days_key: keyOf(s, now.sheet),
      days_over: s.last_working_day < db.loans.today,
      may_ask: db.rights.manage && !own && s.status === 'DRAFT' && !now.pending && !now.satisfied,
      may_decide: now.decides,
      may_hand_over: db.rights.manage && nobody && !own,
      no_reviewer: nobody,
      waits_for: now.could.filter((id) => id !== db.me).map((id) => person(db, id)!),
      requests: now.sheet.requests.map((one) => ({ ...one, days_key: undefined })),
    };
  };
  const at = () => new Date().toISOString();
  const on = (path: string, run: (s: Settlement, body: Record<string, string>) => Response | null) =>
    http.post(`*/v1/eos/settlements/:id/attendance-sheet${path}`, async ({ params, request }) => {
      const s = db.settlements.find(({ id }) => id === params.id);
      if (!s) return HttpResponse.json({ error: { code: 'NOT_FOUND', message: 'Not found' } }, { status: 404 });
      const deciding = path === '/confirm' || path === '/dismiss';
      if (deciding ? !db.owner && !standing(db, s).reaches : !db.rights.manage) return denied();
      if (db.me === s.employee_id && !db.owner) return refuse(400, 'settlement_id', 'OWN_SETTLEMENT');
      const text = await request.text();
      return run(s, text ? (JSON.parse(text) as Record<string, string>) : {}) ?? HttpResponse.json(answer(s));
    });
  /** The request that waits, or why nothing can be done with it. */
  const waiting = (s: Settlement, decide: boolean) => {
    if (!isOpen(s)) return refuse(409, 'status', 'NOT_OPEN');
    const now = standing(db, s);
    if (!now.pending || !now.newest) return refuse(409, 'state', 'NOT_PENDING');
    return decide && !db.owner && !!db.me && now.newest.asked_by?.id === db.me ? refuse(409, 'member', 'PREPARED_THE_SHEET') : now.newest;
  };
  return [
    http.get('*/v1/eos/settlements/:id/attendance-sheet', ({ params }) => {
      const s = db.settlements.find(({ id }) => id === params.id);
      if (!db.rights.read && !(s && (standing(db, s).reaches || db.owner))) return denied();
      return s ? HttpResponse.json(answer(s)) : HttpResponse.json({ error: { code: 'NOT_FOUND', message: 'Not found' } }, { status: 404 });
    }),
    on('', (s) => {
      if (s.status !== 'DRAFT') return refuse(409, 'status', 'NOT_DRAFT');
      const { sheet, pending, satisfied } = standing(db, s);
      if (pending) return refuse(409, 'state', 'SHEET_PENDING');
      if (satisfied) return refuse(409, 'state', 'NOTHING_TO_REVIEW');
      db.seq += 1;
      const id = `d7000000-0000-4000-8000-${db.seq.toString(16).padStart(12, '0')}`;
      sheet.requests.unshift({ id, state: 'PENDING', asked_at: at(), asked_by: person(db, db.me), decided_at: null, decided_by: null, handed_to: null, reason: null, day_count: null, last_day: null });
      return null;
    }),
    on('/confirm', (s, body) => {
      const one = waiting(s, true);
      if (one instanceof Response) return one;
      const { sheet } = standing(db, s);
      if (s.last_working_day >= db.loans.today) return refuse(409, 'days', 'NOT_OVER');
      if (body.days_key !== keyOf(s, sheet)) return refuse(409, 'days_key', 'DAYS_CHANGED');
      Object.assign(one, { state: 'CONFIRMED', decided_at: at(), decided_by: person(db, db.me), day_count: sheet.days.length, last_day: s.last_working_day, days_key: body.days_key });
      return null;
    }),
    on('/dismiss', (s, body) => {
      const reason = (body.reason ?? '').trim();
      if ([...reason].length < 3 || [...reason].length > 500) return refuse(400, 'reason', 'LENGTH');
      const one = waiting(s, true);
      if (one instanceof Response) return one;
      Object.assign(one, { state: 'DISMISSED', decided_at: at(), decided_by: person(db, db.me), reason });
      return null;
    }),
    on('/hand-over', (s, body) => {
      const one = waiting(s, false);
      if (one instanceof Response) return one;
      const to = body.employee_id ?? '';
      if (standing(db, s).could.length > 0) return refuse(409, 'state', 'HAS_REVIEWER');
      if (to === s.employee_id) return refuse(400, 'employee_id', 'IS_LEAVER');
      if (!person(db, to)) return refuse(400, 'employee_id', 'NOT_FOUND');
      if (to === db.me || to === one.asked_by?.id) return refuse(400, 'employee_id', 'PREPARED_THE_SHEET');
      Object.assign(one, { handed_to: person(db, to) });
      return null;
    }),
  ];
}
