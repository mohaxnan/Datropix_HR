/** Flight ticket screen paths (one place; the app routes and every link use these). */
export const TICKETS_PATHS = {
  mine: '/tickets/mine',
  /** The reader's own page with the form open. */
  ask: '/tickets/mine?ask=1',
  manage: '/tickets/manage',
  /** Where payroll comes from: the ticket policy leads to the requests and back. */
  policy: '/admin/settings/pay-components?tab=expenses&policy=ticket',
  /** The staff page with a request for this employee open. */
  manageFor: (employeeId: string) => `/tickets/manage?for=${encodeURIComponent(employeeId)}`,
} as const;
