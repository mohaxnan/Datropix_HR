/** Custody screens (T-0124 web). */
export const CUSTODY_PATHS = {
  /** HR: the asset catalog with assign / return / retire. */
  assets: '/custody/assets',
  /** HR: what employees asked for, in every status. */
  requests: '/custody/requests',
  /** The signed-in employee's custody. */
  mine: '/custody/mine',
} as const;
