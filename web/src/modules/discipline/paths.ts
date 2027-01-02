/** Discipline screens (T-0124 web, T-0143 cases + objections). */
export const DISCIPLINE_PATHS = {
  /** HR: recorded violations with stage and money status. */
  violations: '/discipline/violations',
  violation: (id: string) => `/discipline/violations/${encodeURIComponent(id)}`,
  /** Reports that wait for approval before they are violations (T-0299); `?new=1` opens the form. */
  reports: '/discipline/reports',
  newReport: '/discipline/reports?new=1',
  report: (id: string) => `/discipline/reports/${encodeURIComponent(id)}`,
  /** The violations and penalties table (everyone reads; HR admin edits). */
  table: '/discipline/table',
  /** A view of the same page (T-0327). */
  severities: '/discipline/table?view=severities',
  /** Objections to answer (Labour Law Art. 72). `?overdue=1` = only the overdue ones. */
  objections: '/discipline/objections',
} as const;

const ID = '[0-9a-f-]{36}';

/** `/discipline/violations/<id>` → the id (null when the path is not one). */
export function readViolationPath(pathname: string): string | null {
  const match = new RegExp(`^/discipline/violations/(${ID})/?$`, 'i').exec(pathname);
  return match ? match[1]! : null;
}

/** `/discipline/reports/<id>` → the id (null when the path is not one). */
export function readReportPath(pathname: string): string | null {
  const match = new RegExp(`^/discipline/reports/(${ID})/?$`, 'i').exec(pathname);
  return match ? match[1]! : null;
}
