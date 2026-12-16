/** Letters screen paths (one place; the app routes and every link use these). */
export const LETTERS_PATHS = {
  mine: '/letters/mine',
  manage: '/letters/manage',
  /** The staff screen with a request for this employee open. */
  manageFor: (employeeId: string) => `/letters/manage?for=${encodeURIComponent(employeeId)}`,
  templates: '/admin/letter-templates',
  /** The public check (no sign-in) — the QR code on a letter points here. */
  verify: '/verify',
  verifyCode: (code: string) => `/verify/${encodeURIComponent(code)}`,
} as const;

/** `/verify/<code>` → the code as typed in the URL ('' for `/verify`). */
export function readVerifyPath(pathname: string): string {
  const match = /^\/verify\/([^/]+)\/?$/.exec(pathname);
  if (!match) return '';
  try {
    return decodeURIComponent(match[1]!);
  } catch {
    return match[1]!;
  }
}

export function isPublicPath(pathname: string): boolean {
  return pathname === '/verify' || pathname.startsWith('/verify/');
}
