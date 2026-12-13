export const ME_PATHS = {
  home: '/me',
  payslips: '/me/payslips',
  schedule: '/me/schedule',
  violations: '/me/violations',
  violation: (id: string) => `/me/violations/${encodeURIComponent(id)}`,
} as const;

/** `/me/violations/<id>` → the id (null when the path is not one). */
export function readMyViolationPath(pathname: string): string | null {
  const match = /^\/me\/violations\/([0-9a-f-]{36})\/?$/i.exec(pathname);
  return match ? match[1]! : null;
}
