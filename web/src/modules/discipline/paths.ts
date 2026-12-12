/** Discipline screens (T-0124 web, T-0143 cases + objections). */
export const DISCIPLINE_PATHS = {
  /** HR: recorded violations with stage and money status. */
  violations: '/discipline/violations',
  violation: (id: string) => `/discipline/violations/${encodeURIComponent(id)}`,
  /** The violations and penalties table (everyone reads; HR admin edits). */
  table: '/discipline/table',
  /** Objections to answer (Labour Law Art. 72). `?overdue=1` = only the overdue ones. */
  objections: '/discipline/objections',
} as const;

const ID = '[0-9a-f-]{36}';

/** `/discipline/violations/<id>` → the id (null when the path is not one). */
export function readViolationPath(pathname: string): string | null {
  const match = new RegExp(`^/discipline/violations/(${ID})/?$`, 'i').exec(pathname);
  return match ? match[1]! : null;
}
