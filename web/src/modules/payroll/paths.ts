/** Payroll screen paths (one place; the app routes and every link use these). */
export const PAYROLL_PATHS = {
  runs: '/payroll/runs',
  /** The company's own names for additions and deductions (T-0170). */
  names: '/payroll/names',
  run: (runId: string) => `/payroll/runs/${encodeURIComponent(runId)}`,
  payslip: (runId: string, employeeId: string) =>
    `/payroll/runs/${encodeURIComponent(runId)}/payslips/${encodeURIComponent(employeeId)}`,
  /** The salary handover sheet; the department choice is kept as `?unit=`. */
  handover: (runId: string, unit?: string) =>
    `/payroll/runs/${encodeURIComponent(runId)}/handover${unit ? `?unit=${encodeURIComponent(unit)}` : ''}`,
  /** Who was paid from a locked run; `tab` = `paid`, `none` or `all`, without it who is still due (T-0150). */
  payments: (runId: string, tab?: string) => `/payroll/runs/${encodeURIComponent(runId)}/payments${tab ? `?tab=${tab}` : ''}`,
} as const;

const ID = '[0-9a-f-]{36}';

/** `/payroll/runs/<run>/handover` → the run id, else null. */
export function readHandoverPath(pathname: string): string | null {
  return new RegExp(`^/payroll/runs/(${ID})/handover/*$`, 'i').exec(pathname)?.[1] ?? null;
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

/** `?entity=<id>` of the runs list (the chosen legal entity stays in the URL). */
export function readRunsQuery(search: string): { entity: string | null } {
  const entity = new URLSearchParams(search).get('entity');
  return { entity: entity && new RegExp(`^${ID}$`, 'i').test(entity) ? entity : null };
}
