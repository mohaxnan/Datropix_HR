/** End-of-service screen paths (one place; the app routes and every link use these). */
export const EOS_PATHS = {
  list: '/eos/settlements',
  calculator: '/eos/new',
  settlement: (id: string) => `/eos/settlements/${encodeURIComponent(id)}`,
} as const;

const ID = '[0-9a-f-]{36}';

/** `/eos/settlements/<id>` → the id (null when the path is not one). */
export function readSettlementPath(pathname: string): string | null {
  const match = new RegExp(`^/eos/settlements/(${ID})/?$`, 'i').exec(pathname);
  return match ? match[1]! : null;
}

/** `?employee=<id>` pre-selects the employee in the calculator (link from a profile). */
export function readCalculatorQuery(search: string): { employee: string | null } {
  const employee = new URLSearchParams(search).get('employee');
  return { employee: employee && new RegExp(`^${ID}$`, 'i').test(employee) ? employee : null };
}
