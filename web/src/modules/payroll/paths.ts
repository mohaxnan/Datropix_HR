/** Payroll screen paths (one place; the app routes and every link use these). */
export const PAYROLL_PATHS = {
  runs: '/payroll/runs',
  /** The runs page with the dialog of a new run open (nothing is created before it is confirmed). */
  newRun: (entity: string, month: string) => `/payroll/runs?${new URLSearchParams({ entity, new: month }).toString()}`,
  /** Before and around the run of one month (T-0202). */
  month: (entity?: string | null, month?: string | null) => {
    const query = new URLSearchParams({ ...(entity ? { entity } : {}), ...(month ? { month } : {}) }).toString();
    return query ? `/payroll/month?${query}` : '/payroll/month';
  },
  /** The company's own names for additions and deductions (T-0170). */
  names: '/payroll/names',
  /** Locked payslips that took too much for a sick leave (T-0228). */
  underpaidSick: '/payroll/underpaid-sick-leave',
  run: (runId: string) => `/payroll/runs/${encodeURIComponent(runId)}`,
  /** The differences no locked run has settled yet (T-0203). */
  corrections: '/payroll/corrections',
  correct: (runId: string, employeeId: string) =>
    `/payroll/runs/${encodeURIComponent(runId)}/payslips/${encodeURIComponent(employeeId)}/correct`,
  payslip: (runId: string, employeeId: string) =>
    `/payroll/runs/${encodeURIComponent(runId)}/payslips/${encodeURIComponent(employeeId)}`,
  /** The salary handover sheet; the department choice is kept as `?unit=`. */
  handover: (runId: string, unit?: string) =>
    `/payroll/runs/${encodeURIComponent(runId)}/handover${unit ? `?unit=${encodeURIComponent(unit)}` : ''}`,
  /** Attendance differences that no locked salary has paid or taken, over all months; `?employee=` of one person (T-0231). */
  openDifferences: (employee?: string | null) =>
    employee ? `/payroll/open-differences?${new URLSearchParams({ employee }).toString()}` : '/payroll/open-differences',
  /** Net pay of locked months that the employees do not have yet, over all months (T-0231). */
  openSalaries: '/payroll/open-payments',
  /** Who was paid from a locked run; `tab` = `paid`, `none` or `all`, without it who is still due (T-0150). */
  payments: (runId: string, tab?: string) => `/payroll/runs/${encodeURIComponent(runId)}/payments${tab ? `?tab=${tab}` : ''}`,
} as const;

const ID = '[0-9a-f-]{36}';

/** `/payroll/runs/<run>/handover` → the run id, else null. */
export function readHandoverPath(pathname: string): string | null {
  return new RegExp(`^/payroll/runs/(${ID})/handover/*$`, 'i').exec(pathname)?.[1] ?? null;
}

/** `/payroll/runs/<run>/payslips/<employee>/correct` → the ids, else null. */
export function readCorrectPath(pathname: string): { runId: string; employeeId: string } | null {
  const found = new RegExp(`^/payroll/runs/(${ID})/payslips/(${ID})/correct/*$`, 'i').exec(pathname);
  return found ? { runId: found[1]!, employeeId: found[2]! } : null;
}

/** `/payroll/runs/<run>/payments` → the run id, else null. */
export function readPaymentsPath(pathname: string): string | null {
  return new RegExp(`^/payroll/runs/(${ID})/payments/*$`, 'i').exec(pathname)?.[1] ?? null;
}

/** `/payroll/runs/<run>` or `/payroll/runs/<run>/payslips/<employee>` → the ids (null when the path is neither). */
export function readPayrollPath(pathname: string): { runId: string; employeeId: string | null } | null {
  const path = pathname.replace(/\/+$/, '');
  const payslip = new RegExp(`^/payroll/runs/(${ID})/payslips/(${ID})$`, 'i').exec(path);
  if (payslip) return { runId: payslip[1]!, employeeId: payslip[2]! };
  const run = new RegExp(`^/payroll/runs/(${ID})$`, 'i').exec(path);
  return run ? { runId: run[1]!, employeeId: null } : null;
}

export const isMonth = (value: string): boolean => /^\d{4}-(0[1-9]|1[0-2])$/.test(value);

/** `?entity=<id>&month=YYYY-MM` (invalid values are ignored). */
export function readMonthQuery(search: string): { entity: string | null; month: string | null } {
  const params = new URLSearchParams(search);
  const entity = params.get('entity') ?? '';
  const month = params.get('month') ?? '';
  return { entity: new RegExp(`^${ID}$`, 'i').test(entity) ? entity : null, month: isMonth(month) ? month : null };
}

/** `?entity=<id>` of the runs list (the chosen legal entity stays in the URL); `?new=YYYY-MM` opens the dialog of a new run. */
export function readRunsQuery(search: string): { entity: string | null; newMonth: string | null } {
  const month = new URLSearchParams(search).get('new') ?? '';
  return { entity: readMonthQuery(search).entity, newMonth: isMonth(month) ? month : null };
}
