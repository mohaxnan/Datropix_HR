import { addDays, isCivilDate } from '@datropix/date-utils';

/** Attendance screen paths (one place; the app routes and every link use these). */
export const TIME_PATHS = {
  board: '/time/board',
  attendance: '/time/attendance',
  /** An employee's month (HR / manager view); `month` = `YYYY-MM`. */
  employeeMonth: (employeeId: string, month?: string) =>
    `/time/attendance?employee=${encodeURIComponent(employeeId)}${month ? `&month=${encodeURIComponent(month)}` : ''}`,
  punches: '/time/punches',
  /** The punches outside every punch window (T-0255), of one person and some days when given. */
  outsidePunches: (query: { employee: string; from: string; to: string }) => `/time/punches?${new URLSearchParams({ view: 'outside', ...query }).toString()}`,
  /** Short absences (T-0207): one's own, or one employee's (`employee`). `ask` opens the form, `date` is its day. */
  shortAbsences: ({ employee, date, ask }: { employee?: string; date?: string; ask?: boolean } = {}) => {
    const query = new URLSearchParams({
      ...(employee ? { employee } : {}),
      ...(date ? { date } : {}),
      ...(ask ? { ask: '1' } : {}),
    }).toString();
    return query ? `/time/short-absences?${query}` : '/time/short-absences';
  },
  /** Overtime requests (T-0207 slice 2): the same query as `shortAbsences`. */
  overtimeRequests: ({ employee, date, ask }: { employee?: string; date?: string; ask?: boolean } = {}) => {
    const query = new URLSearchParams({
      ...(employee ? { employee } : {}),
      ...(date ? { date } : {}),
      ...(ask ? { ask: '1' } : {}),
    }).toString();
    return query ? `/time/overtime-requests?${query}` : '/time/overtime-requests';
  },
  /** The monthly attendance sheet of one legal entity (T-0149), or of its pay group `group` (T-0288); `/time/summary?month=` leads here. `difference`: the line that is opened and gets the focus (T-0293). */
  sheet: (entity?: string | null, month?: string | null, group?: string | null, difference?: string | null) => {
    const query = new URLSearchParams({ ...(entity ? { entity } : {}), ...(group ? { group } : {}), ...(month ? { month } : {}), ...(difference ? { difference } : {}) }).toString();
    return query ? `/time/sheet?${query}` : '/time/sheet';
  },
  /**
   * The daily issues board of one legal entity (T-0256): `from` / `to` = the days shown (one day when equal),
   * `employee` = one person.
   */
  issues: ({ entity, group, month, from, to, employee }: { entity?: string | null; group?: string | null; month?: string | null; from?: string; to?: string; employee?: string } = {}) => {
    const query = new URLSearchParams({
      ...(entity ? { entity } : {}),
      ...(group ? { group } : {}),
      ...(month ? { month } : {}),
      ...(from ? { from } : {}),
      ...(to ? { to } : {}),
      ...(employee ? { employee } : {}),
    }).toString();
    return query ? `/time/issues?${query}` : '/time/issues';
  },
  shifts: '/admin/time',
  // Shifts & roster (T-0144w, spec ux/07).
  patterns: '/admin/time/patterns',
  newPattern: (kind: 'FIXED' | 'OPEN', copyOf?: string) =>
    `/admin/time/patterns/new?kind=${kind}${copyOf ? `&copy=${encodeURIComponent(copyOf)}` : ''}`,
  pattern: (id: string) => `/admin/time/patterns/${encodeURIComponent(id)}`,
  specialCases: '/admin/time/special-cases',
  /** Overtime, excuse and punch-correction policies (T-0237); `?kind=EXCUSE|PUNCH_CORRECTION` opens that tab. */
  policies: '/admin/time/policies',
  /** Punch places (T-0242 W1): fences, location policies, location groups, phone binding; `tab` opens one. */
  punchPlaces: (tab?: 'locations' | 'policies' | 'groups' | 'devices') => (tab && tab !== 'locations' ? `/admin/time/punch-places?tab=${tab}` : '/admin/time/punch-places'),
  roster: '/time/roster',
  /** One person's line of the roster on a day (the attendance sheet: a day without a work pattern). */
  rosterForPerson: (date: string, employeeCode: string) => `/time/roster?${new URLSearchParams({ date, q: employeeCode }).toString()}`,
  rosterForPattern: (shiftId: string) => `/time/roster?pattern=${encodeURIComponent(shiftId)}`,
} as const;

/** `/admin/time/patterns/<id>` → the id; `/admin/time/patterns/new` → 'new'; anything else → null. */
export function readPatternPath(pathname: string): string | null {
  const match = /^\/admin\/time\/patterns\/(new|[0-9a-f-]{36})\/?$/i.exec(pathname);
  return match ? match[1]! : null;
}

/** `?kind=FIXED|OPEN&copy=<id>` of the new-pattern page (invalid values are ignored). */
export function readNewPatternQuery(search: string): { kind: 'FIXED' | 'OPEN'; copy: string | null } {
  const params = new URLSearchParams(search);
  const copy = params.get('copy');
  return {
    kind: params.get('kind') === 'OPEN' ? 'OPEN' : 'FIXED',
    copy: copy && /^[0-9a-f-]{36}$/i.test(copy) ? copy : null,
  };
}

const UUID = /^[0-9a-f]{8}-(?:[0-9a-f]{4}-){3}[0-9a-f]{12}$/i;
const MONTH = /^\d{4}-(0[1-9]|1[0-2])$/;

/** `?difference=<id>` of a sheet, else null. */
export function readDifference(search: string): string | null {
  const id = new URLSearchParams(search).get('difference') ?? '';
  return /^[0-9a-f-]{36}$/i.test(id) ? id : null;
}

/** `?entity=…&group=…&month=…` of the monthly sheet (invalid values are ignored). */
export function readSheetQuery(search: string): { entity: string | null; group: string | null; month: string | null } {
  const params = new URLSearchParams(search);
  const entity = params.get('entity') ?? '';
  const group = params.get('group') ?? '';
  const month = params.get('month') ?? '';
  return { entity: UUID.test(entity) ? entity : null, group: UUID.test(entity) && UUID.test(group) ? group : null, month: MONTH.test(month) ? month : null };
}

/** `?date=…&q=…` of the roster: the day to open and the person to find (invalid values are ignored). */
export function readRosterLink(search: string): { date: string | null; q: string } {
  const params = new URLSearchParams(search);
  const date = params.get('date') ?? '';
  return { date: /^\d{4}-\d{2}-\d{2}$/.test(date) && isCivilDate(date) ? date : null, q: (params.get('q') ?? '').slice(0, 100) };
}

/** `?employee=…&date=…&ask=1` of the short absences page (invalid values are ignored). */
export function readShortAbsencesQuery(search: string): { employee: string | null; date: string | null; ask: boolean } {
  const params = new URLSearchParams(search);
  const employee = params.get('employee') ?? '';
  return { employee: UUID.test(employee) ? employee : null, date: readRosterLink(search).date, ask: params.get('ask') === '1' };
}

/** `?view=outside&employee=…&from=…&to=…` of the punches page (invalid values are ignored; the days only as a pair). */
export function readPunchesQuery(search: string): { outside: boolean; employee: string | null; days: { from: string; to: string } | null } {
  const params = new URLSearchParams(search);
  const employee = params.get('employee') ?? '';
  const [from, to] = [params.get('from') ?? '', params.get('to') ?? ''];
  const valid = [from, to].every((day) => /^\d{4}-\d{2}-\d{2}$/.test(day) && isCivilDate(day)) && from <= to;
  return { outside: params.get('view') === 'outside', employee: UUID.test(employee) ? employee : null, days: valid ? { from, to } : null };
}

/** `?employee=…&month=…` of the attendance page (invalid values are ignored). */
export function readAttendanceQuery(search: string): { employee: string | null; month: string | null } {
  const params = new URLSearchParams(search);
  const employee = params.get('employee');
  const month = params.get('month');
  return {
    employee: employee && /^[0-9a-f-]{36}$/i.test(employee) ? employee : null,
    month: month && /^\d{4}-(0[1-9]|1[0-2])$/.test(month) ? month : null,
  };
}

/** `?entity=…&group=…&month=…&from=…&to=…&employee=…` of the issues board (invalid values are ignored; days only inside the month, or for a pay group from the month before on). */
export function readIssuesQuery(search: string): { entity: string | null; group: string | null; month: string | null; from: string | null; to: string | null; employee: string | null } {
  const params = new URLSearchParams(search);
  const { entity, group, month } = readSheetQuery(search);
  const day = (name: string) => {
    const value = params.get(name) ?? '';
    const inside = month && (value.startsWith(`${month}-`) || (group !== null && value.startsWith(addDays(`${month}-01`, -1).slice(0, 8))));
    return inside && /^\d{4}-\d{2}-\d{2}$/.test(value) && isCivilDate(value) ? value : null;
  };
  const employee = params.get('employee') ?? '';
  return { entity, group, month, from: day('from'), to: day('to'), employee: UUID.test(employee) ? employee : null };
}
