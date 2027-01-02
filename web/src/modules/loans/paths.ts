/** The section with the signed papers on the page of a loan. */
export const LOAN_PAPERS_ID = 'papers';

/** Loans screen paths (one place; the app routes and every link use these). */
export const LOANS_PATHS = {
  mine: '/loans/mine',
  manage: '/loans/manage',
  /** The staff screen with a request for this employee open. */
  manageFor: (employeeId: string) => `/loans/manage?for=${encodeURIComponent(employeeId)}`,
  /** Running loans above the limit without the employee's consent (T-0228). */
  missingConsent: '/loans/missing-consent',
  loan: (id: string) => `/loans/${encodeURIComponent(id)}`,
  /** The page of a request that was just sent; a repeated one says that it was there already, and `changed` that it has not what was sent last. */
  requested: ({ id, repeated }: { id: string; repeated?: boolean }, changed = false) => `/loans/${encodeURIComponent(id)}${repeated ? `?repeated=${changed ? 'changed' : '1'}` : ''}`,
  /** The loan, opened at its signed papers. */
  loanPapers: (id: string) => `/loans/${encodeURIComponent(id)}#${LOAN_PAPERS_ID}`,
  /** The question to the employee whether he agrees to the deduction (T-0228). */
  consent: (id: string) => `/loans/${encodeURIComponent(id)}/consent`,
} as const;

const ID = '[0-9a-f-]{36}';

/** `/loans/<id>/consent` → the id. */
export function readConsentPath(pathname: string): string | null {
  const match = new RegExp(`^/loans/(${ID})/consent/?$`, 'i').exec(pathname);
  return match ? match[1]! : null;
}

/** `/loans/<id>` → the id (null when the path is not one). */
export function readLoanPath(pathname: string): string | null {
  const match = new RegExp(`^/loans/(${ID})/?$`, 'i').exec(pathname);
  return match ? match[1]! : null;
}
