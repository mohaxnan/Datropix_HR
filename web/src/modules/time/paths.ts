/** Attendance screen paths (one place; the app routes and every link use these). */
export const TIME_PATHS = {
  board: '/time/board',
  attendance: '/time/attendance',
  /** An employee's month (HR / manager view); `month` = `YYYY-MM`. */
  employeeMonth: (employeeId: string, month?: string) =>
    `/time/attendance?employee=${encodeURIComponent(employeeId)}${month ? `&month=${encodeURIComponent(month)}` : ''}`,
  punches: '/time/punches',
  summary: '/time/summary',
  shifts: '/admin/time',
  // Shifts & roster (T-0144w, spec ux/07).
  patterns: '/admin/time/patterns',
  newPattern: (kind: 'FIXED' | 'OPEN', copyOf?: string) =>
    `/admin/time/patterns/new?kind=${kind}${copyOf ? `&copy=${encodeURIComponent(copyOf)}` : ''}`,
  pattern: (id: string) => `/admin/time/patterns/${encodeURIComponent(id)}`,
  specialCases: '/admin/time/special-cases',
  roster: '/time/roster',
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
