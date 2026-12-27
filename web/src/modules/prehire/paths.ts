/** Pre-hire screen paths (T-0264 S1 + S2). */
export const PREHIRE_PATHS = {
  /** The company's new-hire form (HR, opened from the settings hub next to the employee fields). */
  form: '/people/prehire-form',
  /** The new hire's own space: the only page a pre-hire session opens. */
  space: '/prehire',
  /** HR's review of the file a new hire sent, and its publishing into the employee file (S2). */
  review: (draftId: string) => `/people/employee-drafts/${encodeURIComponent(draftId)}/review`,
} as const;

/** True for the new hire's own page (with or without a trailing slash). */
export const isSpacePath = (pathname: string) => pathname.replace(/\/+$/, '') === PREHIRE_PATHS.space;

/** `/people/employee-drafts/<id>/review` → the draft id; anything else → null. */
export function parseReviewRoute(pathname: string): string | null {
  const match = /^\/people\/employee-drafts\/([^/]+)\/review\/?$/.exec(pathname);
  return match ? decodeURIComponent(match[1]!) : null;
}
