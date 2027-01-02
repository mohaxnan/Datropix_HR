/** A trailing slash reaches the same page (`/admin/company/` → `/admin/company`). */
export function normalizePath(pathname: string): string {
  return pathname.length > 1 ? pathname.replace(/\/+$/, '') : pathname;
}
