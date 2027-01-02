import { addDays, daysBetween } from '@datropix/date-utils';
import { http, HttpResponse, type RequestHandler } from 'msw';
import type {
  SheetBoardAction,
  SheetBoardActionInput,
  SheetBoardCount,
  SheetBoardIssue,
  SheetBoardKind,
  SheetBoardRefusalCode,
  SheetBoardRowInput,
  SheetBoardRowResult,
  SheetBoardState,
  SheetDecisionCode,
  SheetItem,
  SheetReadyDays,
} from '@/modules/time/sheet/sheetTypes';
import {
  type DecidableType,
  Refused,
  type Scope,
  type SheetDb,
  check,
  dayOf,
  decisionOf,
  guard,
  paged,
  refOf,
  rowsOf,
  scopeOf,
  store,
  typesOf,
  versionOf,
} from './sheetHandlers';

/**
 * MSW handlers for the T-0256 daily issues board and "ready for payroll" (same paths, shapes and refusals as
 * `contracts/openapi.yaml` and `backend/crates/attendance/src/sheet/{board,ready}.rs`). The board is a view of the
 * month sheet mock: its rows, its decisions (`store` / `decisionOf`), so a decision taken on one shows on the other.
 * Synthetic only.
 */

const KINDS: readonly SheetBoardKind[] = ['ABSENCE', 'LATE', 'EARLY_LEAVE', 'SHORT_HOURS', 'MISSING_PUNCH'];
const MAX_ROWS = 200;

const invalid = (field: string, code: string) => new Refused(400, 'VALIDATION_FAILED', [{ field, code }]);
const conflict = (field: string, code: string) => new Refused(409, 'CONFLICT', [{ field, code }]);

/** The sheet row an issue of `kind` is. */
function itemOf(kind: SheetBoardKind): DecidableType {
  if (kind === 'ABSENCE') return 'ABSENCE';
  if (kind === 'MISSING_PUNCH') return 'MISSING_PUNCH';
  return 'POLICY';
}

/** The kind of a sheet row when it is an issue: a leave that waits, a correction, overtime or no pattern are not. */
function kindOf(item: SheetItem): SheetBoardKind | null {
  if (item.type === 'ABSENCE') return 'ABSENCE';
  if (item.type === 'MISSING_PUNCH') return 'MISSING_PUNCH';
  if (item.type !== 'POLICY') return null;
  if (item.late_minutes > 0) return 'LATE';
  if (item.early_leave_minutes > 0) return 'EARLY_LEAVE';
  if (item.short_minutes > 0) return 'SHORT_HOURS';
  return null;
}

function stateOf(kind: SheetBoardKind, item: SheetItem): SheetBoardState {
  if (item.state === 'OPEN') return 'OPEN';
  if (item.deduction_exempt) return 'WAIVED';
  const row = itemOf(kind);
  if (row === 'ABSENCE') return item.decision?.decision === 'EXCUSED' ? 'WAIVED' : 'APPLIED';
  if (row === 'POLICY') return item.decision ? 'WAIVED' : 'APPLIED';
  return 'WAIVED';
}

function actionsOf(kind: SheetBoardKind, state: SheetBoardState, decided: boolean): SheetBoardAction[] {
  if (kind === 'ABSENCE' && state === 'OPEN') return ['APPLY', 'WAIVE'];
  if (state === 'OPEN') return ['WAIVE'];
  if (state === 'APPLIED' && !decided) return ['WAIVE'];
  return decided ? ['UNDO'] : [];
}

/** `from..to` inside the month, as the server checks it. */
function windowOf(scope: Scope, from: string | null, to: string | null): [string, string] {
  const first = from ?? scope.from;
  const last = to ?? scope.to;
  const inside = (day: string) => day >= scope.from && day <= scope.to;
  if (!inside(first)) throw invalid('from', 'OUT_OF_MONTH');
  if (!inside(last)) throw invalid('to', 'OUT_OF_MONTH');
  if (last < first) throw invalid('to', 'BEFORE_FROM');
  return [first, last];
}

interface Issue {
  kind: SheetBoardKind;
  state: SheetBoardState;
  item: SheetItem;
  person: number;
}

function issuesOf(db: SheetDb, scope: Scope, [from, to]: [string, string]): Issue[] {
  const order = new Map(scope.people.map((employee, index) => [employee.id, index]));
  return rowsOf(db, scope)
    .filter((item) => item.work_date >= from && item.work_date <= to)
    .flatMap((item) => {
      const kind = kindOf(item);
      return kind ? [{ kind, state: stateOf(kind, item), item, person: order.get(item.employee.id) ?? 0 }] : [];
    })
    .sort(
      (a, b) => a.item.work_date.localeCompare(b.item.work_date) || KINDS.indexOf(a.kind) - KINDS.indexOf(b.kind) || a.person - b.person,
    );
}

function wireOf(db: SheetDb, scope: Scope, { kind, state, item }: Issue): SheetBoardIssue {
  const may = !versionOf(db, scope) && (!item.own_record || db.owner) && !db.boardViewOnly;
  const unit = db.time.employees.find((employee) => employee.id === item.employee.id)?.org_unit_id ?? null;
  return {
    kind,
    state,
    employee: item.employee,
    org_unit_id: unit,
    work_date: item.work_date,
    own_record: item.own_record,
    facts_key: item.facts_key,
    day_status: item.day_status,
    check_in: item.check_in,
    check_out: item.check_out,
    late_minutes: item.late_minutes,
    early_leave_minutes: item.early_leave_minutes,
    short_minutes: item.short_minutes,
    deduction_exempt: item.deduction_exempt,
    deducted_minutes: itemOf(kind) === 'POLICY' ? item.deducted_minutes : 0,
    decision: item.decision,
    day_changed: item.day_changed,
    actions: may ? actionsOf(kind, state, item.decision !== null) : [],
  };
}

function decisionFor(action: SheetBoardAction, kind: SheetBoardKind): SheetDecisionCode | null {
  const item = itemOf(kind);
  if (action === 'APPLY') return item === 'ABSENCE' ? 'CONFIRMED' : null;
  if (action !== 'WAIVE') return null;
  return item === 'ABSENCE' ? 'EXCUSED' : item === 'POLICY' ? 'WAIVED' : 'KEPT';
}

/** The issue still is of `kind` on that day: same sheet row and, for minutes, the same first kind. */
function isKind(db: SheetDb, scope: Scope, row: SheetBoardRowInput): boolean {
  const employee = scope.people.find((person) => person.id === row.employee_id);
  if (!employee || !scope.computedTo || row.work_date < scope.from || row.work_date > scope.computedTo) return false;
  const day = dayOf(db, employee, row.work_date);
  if (day.exempt || !typesOf(day).includes(itemOf(row.kind))) return false;
  switch (row.kind) {
    case 'ABSENCE':
      return !db.pendingLeave.has(`${employee.id}|${row.work_date}`);
    case 'LATE':
      return day.late > 0;
    case 'EARLY_LEAVE':
      return day.late === 0 && day.early > 0;
    case 'SHORT_HOURS':
      return day.late === 0 && day.early === 0 && day.short > 0;
    default:
      return true;
  }
}

function reasonOf(input: SheetBoardActionInput): string | null {
  const reason = input.reason?.trim() ?? '';
  if (input.action === 'UNDO') {
    if (input.reason != null) throw invalid('reason', 'NOT_ALLOWED');
    return null;
  }
  if (!reason) {
    if (input.action === 'WAIVE') throw invalid('reason', 'REQUIRED');
    return null;
  }
  if (reason.length < 3 || reason.length > 300) throw invalid('reason', 'INVALID_LENGTH');
  return reason;
}

function act(db: SheetDb, scope: Scope, input: SheetBoardActionInput) {
  const rows = input.rows ?? [];
  if (rows.length === 0) throw invalid('rows', 'REQUIRED');
  if (rows.length > MAX_ROWS) throw invalid('rows', 'TOO_MANY');
  const reason = reasonOf(input);
  if (input.action !== 'UNDO') {
    const index = rows.findIndex((row) => !row.facts_key);
    if (index >= 0) throw invalid(`rows[${index}].facts_key`, 'REQUIRED');
  }
  if (versionOf(db, scope)) throw conflict('month', 'SHEET_CONFIRMED');
  const seen = new Set<string>();
  const results: SheetBoardRowResult[] = rows.map((row) => {
    const refuse = (code: SheetBoardRefusalCode): SheetBoardRowResult => ({ ...pick(row), outcome: 'REFUSED', decision_id: null, code });
    const person = scope.people.find((employee) => employee.id === row.employee_id);
    if (!person) return refuse('NOT_FOUND');
    if (db.boardViewOnly) return refuse('OUT_OF_REACH');
    if (person.id === db.me && !db.owner) return refuse('OWN_RECORD');
    const key = `${row.employee_id}|${row.work_date}|${itemOf(row.kind)}`;
    if (seen.has(key)) return refuse('DUPLICATE');
    seen.add(key);
    if (input.action === 'UNDO') {
      const decision = decisionOf(db, scope, row.employee_id, row.work_date, itemOf(row.kind));
      if (!decision) return refuse('NOTHING_TO_UNDO');
      decision.ended = true;
      return { ...pick(row), outcome: 'DONE', decision_id: decision.id, code: null };
    }
    const code = decisionFor(input.action, row.kind);
    if (!code || !isKind(db, scope, row)) return refuse('NOT_APPLICABLE');
    const decision = { employee_id: row.employee_id, work_date: row.work_date, decision: code, facts_key: row.facts_key ?? '', reason };
    const refused = check(db, scope, decision, new Set());
    if (refused) {
      const known: readonly string[] = ['NOT_FOUND', 'OUT_OF_REACH', 'OWN_RECORD', 'DAY_CHANGED', 'ALREADY_DECIDED', 'DUPLICATE'];
      return refuse(known.includes(refused) ? (refused as SheetBoardRefusalCode) : 'NOT_APPLICABLE');
    }
    return { ...pick(row), outcome: 'DONE', decision_id: store(db, scope, decision), code: null };
  });
  const done = results.filter((result) => result.outcome === 'DONE').length;
  return { done, refused: results.length - done, results };
}

const pick = ({ employee_id, work_date, kind }: SheetBoardRowInput) => ({ employee_id, work_date, kind });

// --- ready for payroll ---------------------------------------------------------------------------

function readinessOf(db: SheetDb, scope: Scope): SheetReadyDays {
  const marks = db.readyMarks.get(scope.key) ?? new Map<string, string>();
  const open = new Map<string, number>();
  for (const item of rowsOf(db, scope)) {
    if (item.state === 'OPEN') open.set(item.work_date, (open.get(item.work_date) ?? 0) + 1);
  }
  const me = db.time.employees.find((employee) => employee.id === db.me);
  const judged = scope.computedTo ? Array.from({ length: daysBetween(scope.from, scope.computedTo) + 1 }, (_, i) => addDays(scope.from, i)) : [];
  const days = judged.map((date) => {
    const at = marks.get(date) ?? null;
    const open_items = open.get(date) ?? 0;
    return { date, marked: at !== null, ready: at !== null && open_items === 0, open_items, marked_by: at && me ? refOf(me) : null, marked_at: at };
  });
  return {
    legal_entity_id: scope.entity,
    month: scope.month,
    ready_days: days.filter((day) => day.ready).length,
    open_days: days.filter((day) => day.open_items > 0).length,
    days,
  };
}

/** The checks a mark and a clear share: an open sheet, everybody in reach, days inside the month. */
function writable(db: SheetDb, scope: Scope, from: string | null, to: string | null): [string, string] {
  if (versionOf(db, scope)) throw conflict('month', 'SHEET_CONFIRMED');
  if (db.narrowReach || db.boardViewOnly) throw new Refused(403, 'FORBIDDEN', [{ field: 'employees', code: 'OUT_OF_REACH' }]);
  if (!from) throw invalid('from', 'REQUIRED');
  if (!to) throw invalid('to', 'REQUIRED');
  return windowOf(scope, from, to);
}

function daysIn([from, to]: [string, string]): string[] {
  return Array.from({ length: daysBetween(from, to) + 1 }, (_, i) => addDays(from, i));
}

// --- handlers ------------------------------------------------------------------------------------

const BASE = '*/v1/time/sheets/:entity/:month';

export function createSheetBoardHandlers(db: SheetDb): RequestHandler[] {
  type Params = Record<string, string | readonly string[] | undefined>;
  const scope = (params: Params, request: Request) => scopeOf(db, String(params.entity), String(params.month), new URL(request.url).searchParams.get('pay_group_id'));
  const unitOf = (id: string) => db.time.employees.find((employee) => employee.id === id)?.org_unit_id ?? null;

  return [
    http.get(`${BASE}/board`, ({ params, request }) =>
      guard(() => {
        const current = scope(params, request);
        const url = new URL(request.url);
        const read = (name: string) => url.searchParams.get(name);
        const range = windowOf(current, read('from'), read('to'));
        const q = read('q')?.toLowerCase();
        const unit = read('org_unit_id');
        const place = read('work_location_id');
        const only = read('employee_id');
        const filtered = issuesOf(db, current, range).filter(({ item }) => {
          const words = `${item.employee.employee_code} ${item.employee.full_name_ar} ${item.employee.full_name_en}`.toLowerCase();
          return (
            (!q || words.includes(q)) &&
            (!unit || unitOf(item.employee.id) === unit) &&
            (!place || (db.placeOf?.(item.employee.id) ?? null) === place) &&
            (!only || item.employee.id === only)
          );
        });
        const counts: SheetBoardCount[] = KINDS.map((kind) => {
          const of = (state: SheetBoardState) => filtered.filter((issue) => issue.kind === kind && issue.state === state).length;
          return { kind, open: of('OPEN'), applied: of('APPLIED'), waived: of('WAIVED') };
        });
        const issues = filtered.filter((issue) => (!read('kind') || issue.kind === read('kind')) && (!read('state') || issue.state === read('state')));
        const page = paged(issues, url);
        return HttpResponse.json({
          legal_entity_id: current.entity,
          month: current.month,
          from: range[0],
          to: range[1],
          confirmed: versionOf(db, current) !== null,
          counts,
          items: page.items.map((issue) => wireOf(db, current, issue)),
          total: issues.length,
          page: page.page,
        });
      }),
    ),
    http.post(`${BASE}/board/actions`, ({ params, request }) =>
      guard(async () => {
        const current = scope(params, request);
        return HttpResponse.json(act(db, current, (await request.json()) as SheetBoardActionInput));
      }),
    ),
    http.get(`${BASE}/ready-days`, ({ params, request }) => guard(() => HttpResponse.json(readinessOf(db, scope(params, request))))),
    http.post(`${BASE}/ready-days`, ({ params, request }) =>
      guard(async () => {
        const current = scope(params, request);
        const body = (await request.json()) as { from?: string; to?: string };
        const range = writable(db, current, body.from ?? null, body.to ?? null);
        if (!current.computedTo || range[1] > current.computedTo) throw conflict('to', 'NOT_JUDGED');
        const before = readinessOf(db, current);
        const marks = db.readyMarks.get(current.key) ?? new Map<string, string>();
        const skipped: string[] = [];
        let changed = 0;
        for (const date of daysIn(range)) {
          if (marks.has(date)) continue;
          if ((before.days.find((day) => day.date === date)?.open_items ?? 0) > 0) skipped.push(date);
          else {
            marks.set(date, db.now());
            changed += 1;
          }
        }
        db.readyMarks.set(current.key, marks);
        return HttpResponse.json({ changed, skipped, readiness: readinessOf(db, current) });
      }),
    ),
    http.delete(`${BASE}/ready-days`, ({ params, request }) =>
      guard(() => {
        const current = scope(params, request);
        const url = new URL(request.url);
        const range = writable(db, current, url.searchParams.get('from'), url.searchParams.get('to'));
        const marks = db.readyMarks.get(current.key) ?? new Map<string, string>();
        let changed = 0;
        for (const date of daysIn(range)) if (marks.delete(date)) changed += 1;
        return HttpResponse.json({ changed, skipped: [], readiness: readinessOf(db, current) });
      }),
    ),
  ];
}

/** For tests and the demo: marks days ready as if HR had done it. */
export function markReadyDays(db: SheetDb, entity: string, month: string, dates: readonly string[]): void {
  const key = `${entity}|${month}`;
  const marks = db.readyMarks.get(key) ?? new Map<string, string>();
  dates.forEach((date) => marks.set(date, db.now()));
  db.readyMarks.set(key, marks);
}
