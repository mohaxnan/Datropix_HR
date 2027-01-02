import { http, HttpResponse, type RequestHandler } from 'msw';
import type { LeaverDay, SettlementAttendance, SheetRequest, SheetTotals } from '@/modules/eos/attendance/attendanceModel';
import type { SheetItem } from '@/modules/eos/attendance/sheetsModel';
import type { Settlement } from '@/modules/eos/eosTypes';
import type { EosDb } from './eosHandlers';

/**
 * The attendance review before a settlement (T-0290 S-SHEET, `eos/src/settlement_sheets.rs`). The days of a leaver are given by
 * a test; without them there is nothing to review. Synthetic data only.
 */
export interface MockSheet {
  days: LeaverDay[];
  /** Newest first, with the days each confirmation was for. */
  requests: Array<SheetRequest & { days_key?: string; /** What a dismissal left out. */ left_out?: SettlementAttendance['left_out'] }>;
  /** Employees who can confirm his attendance. */
  reviewers: string[];
  /** Where his pay group takes attendance from; the monthly sheet when it is not given. */
  source?: SettlementAttendance['attendance_source'];
  waiting?: SettlementAttendance['waiting_requests'];
  differences?: SettlementAttendance['differences'];
}

const totalsOf = (days: readonly LeaverDay[]): SheetTotals => {
  const sum = (key: 'planned_minutes' | 'worked_minutes' | 'late_minutes' | 'early_leave_minutes' | 'short_minutes' | 'excused_minutes' | 'overtime_approved_minutes' | 'overtime_waiting_minutes') => days.reduce((all, day) => all + day[key], 0);
  return {
    days: days.length,
    absent_days: days.filter((day) => day.day_status === 'ABSENT').length,
    planned_minutes: sum('planned_minutes'),
    worked_minutes: sum('worked_minutes'),
    late_minutes: sum('late_minutes'),
    early_leave_minutes: sum('early_leave_minutes'),
    short_minutes: sum('short_minutes'),
    excused_minutes: sum('excused_minutes'),
    overtime_approved_minutes: sum('overtime_approved_minutes'),
    overtime_waiting_minutes: sum('overtime_waiting_minutes'),
  };
};
const overtimeIn = (days: readonly LeaverDay[]) => days.reduce((all, day) => all + day.overtime_approved_minutes + day.overtime_waiting_minutes, 0);

export function mockLeaverDay(work_date: string, patch: Partial<LeaverDay> = {}): LeaverDay {
  return { work_date, day_status: 'PRESENT', check_in: `${work_date}T05:00:00Z`, check_out: `${work_date}T14:00:00Z`, late_minutes: 0, early_leave_minutes: 0, short_minutes: 0, excused_minutes: 0, overtime_minutes: 0, planned_minutes: 480, worked_minutes: 480, overtime_approved_minutes: 0, overtime_waiting_minutes: 0, deduction_exempt: false, items: [], ...patch };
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
  // A dismissal without its last day is from before it meant to go on without the days.
  const state = !newest || (newest.state === 'PENDING' && !isOpen(s)) || (newest.state === 'DISMISSED' && !newest.last_day) ? 'NOT_ASKED' : newest.state;
  const decided = state === 'CONFIRMED' || state === 'DISMISSED';
  // A decided day that a confirmed monthly sheet has by now is gone from here, and that is no change.
  const changed = decided && (newest?.last_day !== s.last_working_day || (sheet.days.length > 0 && newest?.days_key !== keyOf(s, sheet)));
  const asker = newest?.asked_by?.id ?? null;
  const pending = state === 'PENDING';
  const could = pending ? [...new Set([...sheet.reviewers, ...(newest?.handed_to ? [newest.handed_to.id] : [])])].filter((id) => id !== s.employee_id && id !== asker) : [];
  const owner = pending && db.owner;
  return { sheet, newest, state, changed, pending, could, owner, satisfied: (sheet.days.length === 0 && s.last_working_day < db.loans.today) || (decided && !changed), decides: owner || (!!db.me && could.includes(db.me)),
    /** He confirms attendance of the leaver, or it was handed to him. */
    reaches: sheet.requests.length > 0 && !!db.me && db.me !== s.employee_id && (sheet.reviewers.includes(db.me) || newest?.handed_to?.id === db.me) } as const;
}

/** Days nobody decided, or a dismissal to take back: also one whose days a confirmed monthly sheet has by now. */
const canBeAsked = (now: ReturnType<typeof standing>) => !now.pending && (!now.satisfied || (now.state === 'DISMISSED' && (now.newest?.day_count ?? 0) > 0));

/** What the list and the settlement say of it. */
export function sheetOf(db: EosDb, s: Settlement): Settlement['attendance_sheet'] {
  const { state, changed, newest } = standing(db, s);
  const left_out = state === 'DISMISSED' ? (newest?.left_out ?? null) : null;
  return { state, changed, left_out, overtime_unpaid_minutes: left_out ? left_out.overtime_approved_minutes + left_out.overtime_waiting_minutes : 0 };
}
export function sheetWarnings(db: EosDb, s: Settlement): string[] {
  const now = standing(db, s);
  // Nobody gave this settlement any days: nothing is said of them.
  if (!db.sheets.has(s.id) || s.status === 'CANCELLED') return [];
  const said = sheetOf(db, s)!;
  const without = [...(said.left_out ? ['ATTENDANCE_LEFT_OUT'] : []), ...(said.overtime_unpaid_minutes > 0 ? ['ATTENDANCE_OVERTIME_UNPAID'] : [])];
  if (now.satisfied) return without;
  return [
    ...without,
    ...(now.changed ? ['ATTENDANCE_SHEET_CHANGED'] : isOpen(s) ? ['ATTENDANCE_SHEET_MISSING'] : []), ...(now.pending && now.could.length === 0 && !now.owner ? ['NO_SHEET_REVIEWER'] : []),
  ];
}
/** Why it is not sent; null = nothing is in the way. */
export const sheetStops = (db: EosDb, s: Settlement): string | null => (db.needsSheet ? (sheetWarnings(db, s).find((code) => code === 'ATTENDANCE_SHEET_MISSING' || code === 'ATTENDANCE_SHEET_CHANGED') ?? null) : null);

const refuse = (status: number, field: string, code: string) => HttpResponse.json({ error: { code: status === 400 ? 'VALIDATION_FAILED' : 'CONFLICT', message: code, details: [{ field, code }] } }, { status });

const denied = () => HttpResponse.json({ error: { code: 'FORBIDDEN', message: 'Not allowed' } }, { status: 403 });

export function createSettlementSheetHandlers(db: EosDb): RequestHandler[] {
  const answer = (s: Settlement): SettlementAttendance => {
    const now = standing(db, s);
    const own = db.me === s.employee_id && !db.owner;
    const nobody = now.pending && now.could.length === 0 && !now.owner;
    return {
      settlement_id: s.id,
      kind: 'FINAL',
      attendance_source: now.sheet.source ?? 'CONFIRMED_SHEET',
      pay_group: null,
      from: now.sheet.days[0]?.work_date ?? s.last_working_day,
      left_out: sheetOf(db, s)!.left_out,
      totals: totalsOf(now.sheet.days),
      waiting_requests: now.sheet.waiting ?? [],
      differences: now.sheet.differences ?? [],
      employee: person(db, s.employee_id),
      last_working_day: s.last_working_day,
      state: now.state,
      changed: now.changed,
      required: db.needsSheet,
      satisfied: now.satisfied,
      days: now.sheet.days,
      days_key: keyOf(s, now.sheet),
      days_over: s.last_working_day < db.loans.today,
      may_ask: db.rights.manage && !own && s.status === 'DRAFT' && canBeAsked(now),
      may_decide: now.decides,
      may_hand_over: db.rights.manage && nobody && !own,
      no_reviewer: nobody,
      waits_for: now.could.filter((id) => id !== db.me).map((id) => person(db, id)!),
      requests: now.sheet.requests.map((one) => ({ ...one, days_key: undefined, left_out: undefined })),
    };
  };
  const at = () => new Date().toISOString();
  const on = (path: string, run: (s: Settlement, body: Record<string, unknown>) => Response | null) =>
    http.post(`*/v1/eos/settlements/:id/attendance-sheet${path}`, async ({ params, request }) => {
      const s = db.settlements.find(({ id }) => id === params.id);
      if (!s) return HttpResponse.json({ error: { code: 'NOT_FOUND', message: 'Not found' } }, { status: 404 });
      const deciding = path === '/confirm' || path === '/dismiss';
      if (deciding ? !db.owner && !standing(db, s).reaches : !db.rights.manage) return denied();
      if (db.me === s.employee_id && !db.owner) return refuse(400, 'settlement_id', 'OWN_SETTLEMENT');
      const text = await request.text();
      return run(s, text ? (JSON.parse(text) as Record<string, unknown>) : {}) ?? HttpResponse.json(answer(s));
    });
  /** The request that waits, or why nothing can be done with it. */
  const waiting = (s: Settlement, decide: boolean) => {
    if (!isOpen(s)) return refuse(409, 'status', 'NOT_OPEN');
    const now = standing(db, s);
    if (!now.pending || !now.newest) return refuse(409, 'state', 'NOT_PENDING');
    return decide && !db.owner && !!db.me && now.newest.asked_by?.id === db.me ? refuse(409, 'member', 'PREPARED_THE_SHEET') : now.newest;
  };
  return [
    http.get('*/v1/eos/settlement-sheets', ({ request }) => {
      const query = new URL(request.url).searchParams;
      const states = (query.get('state') ?? 'PENDING,CONFIRMED,DISMISSED').split(',');
      const q = query.get('q')?.toLowerCase() ?? '';
      const items = db.settlements.flatMap((s) => {
        const now = standing(db, s);
        const employee = person(db, s.employee_id);
        if (s.status === 'CANCELLED' || now.state === 'NOT_ASKED' || !now.newest || (!db.rights.read && !now.reaches)) return [];
        if (!states.includes(now.state) || query.get('kind') === 'LEAVE' || query.has('pay_group_id')) return [];
        if (q && !`${employee?.full_name_ar} ${employee?.full_name_en} ${employee?.employee_code}`.toLowerCase().includes(q)) return [];
        if (s.last_working_day < (query.get('last_day_from') ?? '') || s.last_working_day > (query.get('last_day_to') ?? '9999')) return [];
        const { asked_at, by_system, decided_by, decided_at } = now.newest;
        return [{ settlement_id: s.id, kind: 'FINAL', employee, pay_group: null, state: now.state, from: now.sheet.days[0]?.work_date ?? s.last_working_day, to: s.last_working_day, asked_at, by_system, waits_for: now.could.map((id) => person(db, id)!), decided_by, decided_at, may_decide: now.decides } satisfies SheetItem];
      });
      items.sort((a, b) => b.asked_at.localeCompare(a.asked_at));
      const [limit, offset] = [Number(query.get('limit') ?? 50), Number(query.get('cursor') ?? 0)];
      const more = offset + limit < items.length;
      return HttpResponse.json({ items: items.slice(offset, offset + limit), total: items.length, page: { has_more: more, next_cursor: more ? String(offset + limit) : null } });
    }),
    http.get('*/v1/eos/settlements/:id/attendance-sheet', ({ params }) => {
      const s = db.settlements.find(({ id }) => id === params.id);
      if (!db.rights.read && !(s && (standing(db, s).reaches || db.owner))) return denied();
      return s ? HttpResponse.json(answer(s)) : HttpResponse.json({ error: { code: 'NOT_FOUND', message: 'Not found' } }, { status: 404 });
    }),
    on('', (s) => {
      if (s.status !== 'DRAFT') return refuse(409, 'status', 'NOT_DRAFT');
      const now = standing(db, s);
      const { sheet } = now;
      if (now.pending) return refuse(409, 'state', 'SHEET_PENDING');
      if (!canBeAsked(now)) return refuse(409, 'state', 'NOTHING_TO_REVIEW');
      db.seq += 1;
      const id = `d7000000-0000-4000-8000-${db.seq.toString(16).padStart(12, '0')}`;
      sheet.requests.unshift({ id, state: 'PENDING', asked_at: at(), asked_by: person(db, db.me), by_system: false, decided_at: null, decided_by: null, handed_to: null, reason: null, day_count: null, last_day: null });
      return null;
    }),
    on('/confirm', (s, body) => {
      const one = waiting(s, true);
      if (one instanceof Response) return one;
      const { sheet } = standing(db, s);
      if (s.last_working_day >= db.loans.today) return refuse(409, 'days', 'NOT_OVER');
      if (body.days_key !== keyOf(s, sheet)) return refuse(409, 'days_key', 'DAYS_CHANGED');
      Object.assign(one, { state: 'CONFIRMED', decided_at: at(), decided_by: person(db, db.me), day_count: sheet.days.length, last_day: s.last_working_day, days_key: keyOf(s, sheet) });
      return null;
    }),
    on('/dismiss', (s, body) => {
      const reason = String(body.reason ?? '').trim();
      if ([...reason].length < 3 || [...reason].length > 500) return refuse(400, 'reason', 'LENGTH');
      const one = waiting(s, true);
      if (one instanceof Response) return one;
      const { sheet } = standing(db, s);
      if (s.last_working_day >= db.loans.today) return refuse(409, 'days', 'NOT_OVER');
      if (body.days_key !== keyOf(s, sheet)) return refuse(409, 'days_key', 'DAYS_CHANGED');
      if (overtimeIn(sheet.days) > 0 && body.leave_overtime_unpaid !== true) return refuse(409, 'leave_overtime_unpaid', 'OVERTIME_UNPAID');
      const { absent_days, late_minutes, early_leave_minutes, short_minutes, overtime_approved_minutes, overtime_waiting_minutes, days } = totalsOf(sheet.days);
      const [decided_at, by] = [at(), person(db, db.me)];
      const left_out = { by, at: decided_at, reason, days, absent_days, late_minutes, early_leave_minutes, short_minutes, overtime_approved_minutes, overtime_waiting_minutes };
      Object.assign(one, { state: 'DISMISSED', decided_at, decided_by: by, reason, day_count: days, last_day: s.last_working_day, days_key: keyOf(s, sheet), left_out });
      return null;
    }),
    on('/hand-over', (s, body) => {
      const one = waiting(s, false);
      if (one instanceof Response) return one;
      const to = String(body.employee_id ?? '');
      if (standing(db, s).could.length > 0) return refuse(409, 'state', 'HAS_REVIEWER');
      if (to === s.employee_id) return refuse(400, 'employee_id', 'IS_LEAVER');
      if (!person(db, to)) return refuse(400, 'employee_id', 'NOT_FOUND');
      if (to === db.me || to === one.asked_by?.id) return refuse(400, 'employee_id', 'PREPARED_THE_SHEET');
      Object.assign(one, { handed_to: person(db, to) });
      return null;
    }),
  ];
}
