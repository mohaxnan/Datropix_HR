/** Discipline screens (T-0124 web). */
export const DISCIPLINE_PATHS = {
  /** HR: recorded violations by status / employee. */
  violations: '/discipline/violations',
  violation: (id: string) => `/discipline/violations/${encodeURIComponent(id)}`,
  /** The violations and penalties table (everyone reads; HR admin edits). */
  table: '/discipline/table',
} as const;

const ID = '[0-9a-f-]{36}';

/** `/discipline/violations/<id>` → the id (null when the path is not one). */
export function readViolationPath(pathname: string): string | null {
  const match = new RegExp(`^/discipline/violations/(${ID})/?$`, 'i').exec(pathname);
  return match ? match[1]! : null;
}
