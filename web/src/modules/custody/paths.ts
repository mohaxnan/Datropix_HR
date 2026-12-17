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
  /** HR: damaged, lost and incomplete items, and what was decided. */
  damageCases: '/custody/damage-cases',
  /** One case: the employee and who may decide it open the same address. */
  damageCase: (id: string) => `/custody/damage-cases/${encodeURIComponent(id)}`,
  /** The signed-in employee's custody. */
  mine: '/custody/mine',
} as const;
