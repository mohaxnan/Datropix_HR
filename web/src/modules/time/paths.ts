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
} as const;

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
