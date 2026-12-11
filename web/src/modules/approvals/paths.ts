/** Approvals screen paths (one place; the app routes and every link use these). */
export const APPROVALS_PATHS = {
  myRequests: '/requests',
  request: (id: string) => `/requests/${encodeURIComponent(id)}`,
  inbox: '/approvals',
  types: '/admin/request-types',
  type: (id: string) => `/admin/request-types/${encodeURIComponent(id)}`,
} as const;

/** `/requests/<id>` → the id, else null. */
export function parseRequestRoute(pathname: string): string | null {
  const match = /^\/requests\/([^/]+)\/?$/.exec(pathname);
  return match ? decodeURIComponent(match[1]!) : null;
}

/** `/admin/request-types/<id>` → the id, else null. */
export function parseRequestTypeRoute(pathname: string): string | null {
  const match = /^\/admin\/request-types\/([^/]+)\/?$/.exec(pathname);
  return match ? decodeURIComponent(match[1]!) : null;
}
