/** The parts of the settings page of a pay group, in the order of its menu. */
export const PAY_GROUP_PARTS = ['data', 'people', 'roles', 'calc'] as const;
export type PayGroupPart = (typeof PAY_GROUP_PARTS)[number];

/** Payroll screen paths (one place; the app routes and every link use these). */
/** What a link can open on the run page; the page itself decides whether this reader may. */
export const RUN_ASKS = ['send', 'approve', 'reject'] as const;
export type RunAsk = (typeof RUN_ASKS)[number];

export const PAYROLL_PATHS = {
  runs: '/payroll/runs',
  /** The groups of one month, of one legal entity or all, in one state or any; without a month this one. */
  monthRuns: ({ entity, month, view, state }: { entity?: string | null; month?: string | null; view?: 'time' | 'list'; state?: string | null }) => {
    const query = new URLSearchParams({ ...(entity ? { entity } : {}), ...(month ? { month } : {}), ...(view === 'list' ? { view } : {}), ...(state ? { state } : {}) }).toString();
    return query ? `/payroll/runs?${query}` : '/payroll/runs';
  },
  /** All runs of one pay group (T-0278 S5). */
  groupRuns: (group: string) => `/payroll/runs/groups/${encodeURIComponent(group)}`,
  /** A new pay group, step by step. */
  newGroup: '/payroll/runs/new-group',
  /** The pay groups of each legal entity (T-0250 S1). */
  payGroups: '/payroll/pay-groups',
  /** How the wage of a day and a part month are calculated (T-0251 S1), for every group without a setting of its own. */
  calculationSettings: '/payroll/calculation-settings',
  /** The settings of one pay group (T-0280 S1); without a part, its data and how its wages are calculated. */
  payGroup: (group: string, part?: PayGroupPart) => `/payroll/pay-groups/${encodeURIComponent(group)}${part && part !== 'data' ? `?part=${part}` : ''}`,
  /** The runs page with the dialog of a new run open (nothing is created before it is confirmed); `group` = for that pay group. */
  newRun: (entity: string, month: string, group?: string | null) =>
    `/payroll/runs?${new URLSearchParams({ entity, ...(group ? { group } : {}), new: month }).toString()}`,
  /** Before and around the run of one month (T-0202). */
  month: (entity?: string | null, month?: string | null) => {
    const query = new URLSearchParams({ ...(entity ? { entity } : {}), ...(month ? { month } : {}) }).toString();
    return query ? `/payroll/month?${query}` : '/payroll/month';
  },
  /** The company's own names for additions and deductions (T-0170). */
  names: '/payroll/names',
  /** Locked payslips that took too much for a sick leave (T-0228). */
  underpaidSick: '/payroll/underpaid-sick-leave',
  /** Locked payslips that took another unpaid leave than is right now, over all months, by person or legal entity (T-0294). */
  lateUnpaidLeave: ({ entity, employee }: { entity?: string | null; employee?: string | null } = {}) => {
    const query = new URLSearchParams({ ...(entity ? { entity } : {}), ...(employee ? { employee } : {}) }).toString();
    return query ? `/payroll/late-unpaid-leave?${query}` : '/payroll/late-unpaid-leave';
  },
  run: (runId: string) => `/payroll/runs/${encodeURIComponent(runId)}`,
  /** The run page with a question open, where the reader may ask it. */
  runAsk: (runId: string, ask: RunAsk) => `/payroll/runs/${encodeURIComponent(runId)}?ask=${ask}`,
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
  /** A locked run by way of payment (T-0261); with `tab` = `due`, `paid`, `none` or `all` its people one by one (T-0150). */
  payments: (runId: string, tab?: string) => `/payroll/runs/${encodeURIComponent(runId)}/payments${tab ? `?tab=${tab}` : ''}`,
  /** Whom of one block a transfer takes (T-0261). */
  choosePeople: (runId: string, way: string) => `/payroll/runs/${encodeURIComponent(runId)}/payments?choose=${way}`,
  /** The log of transfers of all runs; `search` = its filters. */
  transfers: (search = '') => `/payroll/transfers${search}`,
  transfer: (transferId: string) => `/payroll/transfers/${encodeURIComponent(transferId)}`,
  /** What a locked run leaves to be paid by hand, and which of it was paid (T-0280 S3m-4). */
  outsidePayments: (runId: string) => `/payroll/runs/${encodeURIComponent(runId)}/outside-payments`,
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

/** `/payroll/runs/<run>/outside-payments` → the run id, else null. */
export function readOutsidePaymentsPath(pathname: string): string | null {
  return new RegExp(`^/payroll/runs/(${ID})/outside-payments/*$`, 'i').exec(pathname)?.[1] ?? null;
}

/** `/payroll/runs/<run>/payments` → the run id, else null. */
export function readPaymentsPath(pathname: string): string | null {
  return new RegExp(`^/payroll/runs/(${ID})/payments/*$`, 'i').exec(pathname)?.[1] ?? null;
}

/** `/payroll/transfers/<transfer>` → the transfer id, else null. */
export function readTransferPath(pathname: string): string | null {
  return new RegExp(`^/payroll/transfers/(${ID})/*$`, 'i').exec(pathname)?.[1] ?? null;
}

/** `/payroll/runs/groups/<group>` → the group id, else null. */
export function readGroupRunsPath(pathname: string): string | null {
  return new RegExp(`^/payroll/runs/groups/(${ID})/*$`, 'i').exec(pathname)?.[1] ?? null;
}

/** `/payroll/pay-groups/<group>` → the group id, else null. */
export function readPayGroupPath(pathname: string): string | null {
  return new RegExp(`^/payroll/pay-groups/(${ID})/*$`, 'i').exec(pathname)?.[1] ?? null;
}

/** `?part=people` → the part; another value or none = the data of the group. */
export function readPayGroupPart(search: string): PayGroupPart {
  const part = new URLSearchParams(search).get('part');
  return PAY_GROUP_PARTS.find((one) => one === part) ?? 'data';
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

/** `?group=<id>` (an invalid value is ignored). */
export function readGroupQuery(search: string): string | null {
  const group = new URLSearchParams(search).get('group') ?? '';
  return new RegExp(`^${ID}$`, 'i').test(group) ? group : null;
}

/**
 * The landing page: `?entity=<id>` (one legal entity), `?month=YYYY-MM` and `?view=list` stay in the URL;
 * `?new=YYYY-MM` opens the dialog of a new run, for the pay group `?group=<id>`. A group without `new` has its own page.
 */
export function readRunsQuery(search: string): { entity: string | null; group: string | null; month: string | null; newMonth: string | null; view: 'time' | 'list' } {
  const params = new URLSearchParams(search);
  const month = params.get('new') ?? '';
  return {
    ...readMonthQuery(search),
    group: readGroupQuery(search),
    newMonth: isMonth(month) ? month : null,
    view: params.get('view') === 'list' ? 'list' : 'time',
  };
}
