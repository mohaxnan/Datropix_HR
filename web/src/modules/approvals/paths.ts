/** The designer tabs (deep-linkable with `?tab=`, spec 10 §3). */
export const DESIGNER_TABS = ['general', 'form', 'audience', 'paths', 'after', 'test'] as const;
export type DesignerTab = (typeof DESIGNER_TABS)[number];

/** Approvals screen paths (one place; the app routes and every link use these). */
export const APPROVALS_PATHS = {
  myRequests: '/requests',
  request: (id: string) => `/requests/${encodeURIComponent(id)}`,
  /** The employee's request picker (spec 10 §5); `subject` = on behalf of that employee. */
  newRequest: (subject?: string | null) => (subject ? `/requests/new?for=${encodeURIComponent(subject)}` : '/requests/new'),
  /** The generated request form of one type (spec 10 §6). */
  requestForm: (code: string, subject?: string | null) =>
    `/requests/new/${encodeURIComponent(code)}${subject ? `?for=${encodeURIComponent(subject)}` : ''}`,
  inbox: '/approvals',
  /** Every request in the reader's reach (T-0206); its filters are in the query. */
  all: '/all-requests',
  types: '/admin/request-types',
  type: (id: string, tab?: DesignerTab) =>
    `/admin/request-types/${encodeURIComponent(id)}${tab ? `?tab=${tab}` : ''}`,
} as const;

export type RequestRoute = { kind: 'detail'; id: string } | { kind: 'picker' } | { kind: 'form'; code: string };

/** `/requests/<id>`, `/requests/new`, `/requests/new/<code>` → what to show, else null. */
export function parseRequestRoute(pathname: string): RequestRoute | null {
  if (/^\/requests\/new\/?$/.test(pathname)) return { kind: 'picker' };
  const form = /^\/requests\/new\/([^/]+)\/?$/.exec(pathname);
  if (form) return { kind: 'form', code: decodeURIComponent(form[1]!) };
  const match = /^\/requests\/([^/]+)\/?$/.exec(pathname);
  return match ? { kind: 'detail', id: decodeURIComponent(match[1]!) } : null;
}

/** `/admin/request-types/<id>` → the id, else null. */
export function parseRequestTypeRoute(pathname: string): string | null {
  const match = /^\/admin\/request-types\/([^/]+)\/?$/.exec(pathname);
  return match ? decodeURIComponent(match[1]!) : null;
}

/** `?tab=form` → the tab, else null. */
export function parseDesignerTab(search: string): DesignerTab | null {
  const tab = new URLSearchParams(search).get('tab');
  return (DESIGNER_TABS as readonly string[]).includes(tab ?? '') ? (tab as DesignerTab) : null;
}

/** `?for=<employee id>` on the request picker / form. */
export function parseSubject(search: string): string | null {
  return new URLSearchParams(search).get('for') || null;
}
