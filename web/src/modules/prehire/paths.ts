/** Pre-hire screen paths (T-0264 S1). */
export const PREHIRE_PATHS = {
  /** The company's new-hire form (HR, opened from the settings hub next to the employee fields). */
  form: '/people/prehire-form',
  /** The new hire's own space: the only page a pre-hire session opens. */
  space: '/prehire',
} as const;

/** True for the new hire's own page (with or without a trailing slash). */
export const isSpacePath = (pathname: string) => pathname.replace(/\/+$/, '') === PREHIRE_PATHS.space;
