/** Business trip screen paths (one place; the app routes and every link use these). */
export const TRIPS_PATHS = {
  mine: '/trips/mine',
  /** The reader's own page with the form open. */
  ask: '/trips/mine?ask=1',
  manage: '/trips/manage',
  /** Where payroll comes from: the trip policies lead to the trips and back. */
  policies: '/admin/settings/pay-components?tab=expenses&policy=trip',
  /** The staff page with a request for this employee open. */
  manageFor: (employeeId: string) => `/trips/manage?for=${encodeURIComponent(employeeId)}`,
} as const;
