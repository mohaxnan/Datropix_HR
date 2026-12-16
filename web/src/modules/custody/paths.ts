/** Custody screens (T-0124 web). */
export const CUSTODY_PATHS = {
  /** HR: the asset catalog with assign / return / retire. */
  assets: '/custody/assets',
  /** One item: what it is, where it is, who had it. */
  asset: (id: string) => `/custody/assets/${encodeURIComponent(id)}`,
  /** HR: everything that is with employees now. */
  assignments: '/custody/assignments',
  /** The company's own types and the undertaking. */
  types: '/custody/types',
  /** HR: what employees asked for, in every status. */
  requests: '/custody/requests',
  /** The signed-in employee's custody. */
  mine: '/custody/mine',
} as const;
