/** Business trip screen paths (one place; the app routes and every link use these). */
export const TRIPS_PATHS = {
  mine: '/trips/mine',
  /** The reader's own page with the form open. */
  ask: '/trips/mine?ask=1',
  manage: '/trips/manage',
  /** The staff page with a request for this employee open. */
  manageFor: (employeeId: string) => `/trips/manage?for=${encodeURIComponent(employeeId)}`,
} as const;
