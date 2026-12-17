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
  /** The loan, opened at its signed papers. */
  loanPapers: (id: string) => `/loans/${encodeURIComponent(id)}#${LOAN_PAPERS_ID}`,
} as const;

const ID = '[0-9a-f-]{36}';

/** `/loans/<id>` → the id (null when the path is not one). */
export function readLoanPath(pathname: string): string | null {
  const match = new RegExp(`^/loans/(${ID})/?$`, 'i').exec(pathname);
  return match ? match[1]! : null;
}
