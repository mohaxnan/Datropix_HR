/** People screen paths (one place; the app routes and every link use these). */
export const PEOPLE_PATHS = {
  employees: '/people/employees',
  newEmployee: '/people/employees/new',
  /** People whose entry is not finished (T-0210). */
  drafts: '/people/employee-drafts',
  newDraft: '/people/employee-drafts/new',
  /** Who was invited to sign in, and where that stands (T-0264 S4). */
  invitations: '/people/invitations',
  draft: (id: string) => `/people/employee-drafts/${encodeURIComponent(id)}`,
  employee: (id: string) => `/people/employees/${encodeURIComponent(id)}`,
  /** The employee's file opened on the pay tab (links from the payslip). */
  employeePay: (id: string) => `/people/employees/${encodeURIComponent(id)}?tab=pay`,
  /** The employee's file opened on his place and its changes (T-0200). */
  employeeJob: (id: string) => `/people/employees/${encodeURIComponent(id)}?tab=job`,
  /** The employee's file opened on his history: the papers of a decision, and telling people of it. */
  employeeHistory: (id: string) => `/people/employees/${encodeURIComponent(id)}?tab=history`,
  /** The employee's file opened on his contracts (T-0202). */
  employeeContract: (id: string) => `/people/employees/${encodeURIComponent(id)}?tab=contract`,
  /** The employee's file opened on the company's own fields; `unsaved` = the values typed on adding him were not saved. */
  employeeFields: (id: string, { unsaved = false }: { unsaved?: boolean } = {}) =>
    `/people/employees/${encodeURIComponent(id)}?tab=fields${unsaved ? '&values=unsaved' : ''}`,
  /** `field` = the field that gets the focus. */
  editEmployee: (id: string, field?: 'iban' | 'id_number') => `/people/employees/${encodeURIComponent(id)}/edit${field ? `?field=${field}` : ''}`,
  org: '/people/org',
  /** The structure in numbers and its gaps (T-0263 S1); one gap's list with `?gap=`. */
  structure: '/people/structure',
  structureGap: (gap: 'WITHOUT_MANAGER' | 'WITHOUT_ORG_UNIT' | 'WITHOUT_WORK_LOCATION') => `/people/structure/gaps?gap=${gap}`,
  /** People along the reporting line (T-0263 S2), from the top or from one person (`?person=`). */
  chart: '/people/chart',
  chartPerson: (id: string) => `/people/chart?person=${encodeURIComponent(id)}`,
  positions: '/people/positions',
  expiring: '/people/expiring-documents',
  /** Probation ends and contract ends to decide (T-0211 S1). */
  contractReviews: '/people/contract-reviews',
  /** Dated changes of everybody: what is coming, what could not be done (T-0200). */
  jobChanges: '/people/job-changes',
  workLocations: '/people/work-locations',
  /** The company's own business units and grade ladder (T-0249 S1). */
  businessUnits: '/people/business-units',
  grades: '/people/grades',
  /** The company's areas above its work locations (T-0249 S2). */
  areas: '/people/areas',
  /** The company's own employee fields (T-0238). */
  fields: '/people/fields',
  /** Employee groups (T-0172): the list, one group, a new one. */
  groups: '/people/groups',
  group: (id: string) => `/people/groups/${encodeURIComponent(id)}`,
  /** The group, opened at the people named in it. */
  groupPeople: (id: string) => `/people/groups/${encodeURIComponent(id)}?part=people`,
  newGroup: '/people/groups/new',
  importJisr: '/people/import',
  /** Many employee files completed from one Excel file (T-0151 S2); the list's filters come along in the address. */
  fileUpdate: '/people/file-update',
} as const;

export type EmployeeRoute = { kind: 'new' } | { kind: 'view'; id: string } | { kind: 'edit'; id: string };

/** `/people/employees/<id>[/edit]` and `/people/employees/new` → which employee screen. */
export function parseEmployeeRoute(pathname: string): EmployeeRoute | null {
  const match = /^\/people\/employees\/([^/]+)(\/edit)?\/?$/.exec(pathname);
  if (!match) return null;
  const id = decodeURIComponent(match[1]!);
  if (id === 'new' && !match[2]) return { kind: 'new' };
  return match[2] ? { kind: 'edit', id } : { kind: 'view', id };
}

/** `/people/employee-drafts/<id>` or `…/new` → the id (or `new`). */
export function parseDraftRoute(pathname: string): string | null {
  const match = /^\/people\/employee-drafts\/([^/]+)\/?$/.exec(pathname);
  return match ? decodeURIComponent(match[1]!) : null;
}
