import { type ComponentType, Suspense, lazy, useEffect } from 'react';
import { LoadingState } from '@/components/states';
import { RequireSession } from '@/modules/auth/RequireSession';
import { AUTH_PATHS, isAuthPath, isInvitePath } from '@/modules/auth/returnTo';
import { SessionProvider, useSession } from '@/modules/auth/session';
import { MyPermissionsProvider } from '@/lib/myPermissions';
import { PayGroupRolesProvider } from '@/lib/payGroupRoles';
import { isPublicPath } from '@/modules/letters/paths';
import { PREHIRE_PATHS, isSpacePath } from '@/modules/prehire/paths';
import { AppShell } from './layout/AppShell';
import { normalizePath } from './normalizePath';
import { navigate, usePathname } from './router';

/** One request for the pages of the shell, however often it is asked for; after a failure the next one tries again. */
let pages: Promise<typeof import('./pages')> | undefined;
function loadPages() {
  pages ??= import('./pages').catch((error: unknown) => {
    pages = undefined;
    throw error;
  });
  return pages;
}
const RoutedPage = lazy(() => loadPages().then((module) => ({ default: module.RoutedPage })));
// The pages without the shell, and the one that both sides show.
const NotFoundPage = lazy(() =>
  import('@/modules/home/NotFoundPage').then((module) => ({ default: module.NotFoundPage })),
);
// Only a pre-hire session uses this frame: kept out of the start-up JS (bundle budget, T-0134).
const PrehireShell = lazy(() => import('@/modules/prehire/PrehireShell').then((module) => ({ default: module.PrehireShell })));
const PrehireSpacePage = lazy(() =>
  import('@/modules/prehire/PrehireSpacePage').then((module) => ({ default: module.PrehireSpacePage })),
);
const VerifyLetterPage = lazy(() =>
  import('@/modules/letters/VerifyLetterPage').then((module) => ({ default: module.VerifyLetterPage })),
);
const LoginPage = lazy(() => import('@/modules/auth/LoginPage').then((module) => ({ default: module.LoginPage })));
const CallbackPage = lazy(() =>
  import('@/modules/auth/CallbackPage').then((module) => ({ default: module.CallbackPage })),
);
const SignedOutPage = lazy(() =>
  import('@/modules/auth/SignedOutPage').then((module) => ({ default: module.SignedOutPage })),
);
const ChooseCompanyPage = lazy(() =>
  import('@/modules/auth/ChooseCompanyPage').then((module) => ({ default: module.ChooseCompanyPage })),
);
const AcceptInvitePage = lazy(() =>
  import('@/modules/auth/AcceptInvitePage').then((module) => ({ default: module.AcceptInvitePage })),
);

/** Sign-in pages (T-0095): no app shell. `guarded` pages still need a session. */
export const AUTH_ROUTES: Readonly<Record<string, { page: ComponentType; guarded: boolean }>> = {
  [AUTH_PATHS.login]: { page: LoginPage, guarded: false },
  [AUTH_PATHS.callback]: { page: CallbackPage, guarded: false },
  [AUTH_PATHS.signedOut]: { page: SignedOutPage, guarded: false },
  [AUTH_PATHS.chooseCompany]: { page: ChooseCompanyPage, guarded: true },
};

function AuthRoute({ pathname }: { pathname: string }) {
  const route = AUTH_ROUTES[normalizePath(pathname)];
  const page = route ? <route.page /> : <NotFoundPage />;
  return (
    <Suspense fallback={<LoadingState />}>
      {route?.guarded ? <RequireSession>{page}</RequireSession> : page}
    </Suspense>
  );
}

function Routes() {
  const pathname = usePathname();
  if (isAuthPath(pathname)) return <AuthRoute key={pathname} pathname={pathname} />;
  return (
    <RequireSession>
      <SignedInRoutes pathname={pathname} />
    </RequireSession>
  );
}

function SignedInRoutes({ pathname }: { pathname: string }) {
  const { state } = useSession();
  if (state.status === 'signed-in' && state.session.membership_kind === 'PREHIRE') return <PrehireRoutes pathname={pathname} />;
  return (
    <MyPermissionsProvider>
      <PayGroupRolesProvider>
        <AppShell currentPath={pathname}>
          <Suspense fallback={<LoadingState />}>
            <RoutedPage pathname={pathname} />
          </Suspense>
        </AppShell>
      </PayGroupRolesProvider>
    </MyPermissionsProvider>
  );
}

/**
 * A pre-hire session (T-0264 S1) has one page: his own space. Every other address goes there (replaced, so Back
 * does not bounce), without the app's menu, top bar or permission lookups. UI only: the server answers 403
 * PREHIRE_ONLY on every other route.
 */
function PrehireRoutes({ pathname }: { pathname: string }) {
  const here = isSpacePath(pathname);
  useEffect(() => {
    if (!here) navigate(PREHIRE_PATHS.space, { replace: true });
  }, [here]);
  return (
    <Suspense fallback={<LoadingState />}>
      <PrehireShell>
        <Suspense fallback={<LoadingState />}>{here ? <PrehireSpacePage /> : <LoadingState />}</Suspense>
      </PrehireShell>
    </Suspense>
  );
}

/**
 * Public pages (no sign-in, no session request, no app shell): the letter check the QR code on an
 * HR letter opens (`/verify/<code>`, T-0123).
 */
function PublicRoute() {
  return (
    <Suspense fallback={<LoadingState />}>
      <VerifyLetterPage />
    </Suspense>
  );
}

/**
 * The invite link (`/invite/accept?token=…`, T-0093 part 3): no session request and no app shell — the person
 * is not a user of the company yet. The page starts a fresh sign-in; the callback page opens the session.
 */
function InviteRoute() {
  return (
    <Suspense fallback={<LoadingState />}>
      <AcceptInvitePage />
    </Suspense>
  );
}

export function App() {
  const pathname = usePathname();
  if (isPublicPath(pathname)) return <PublicRoute />;
  if (isInvitePath(pathname)) return <InviteRoute />;
  // Side by side with the session, so that the page does not wait for it afterwards. A failure shows where the page is.
  // Not on the sign-in pages, where nobody is signed in yet, except the one that opens the session (q1052-1).
  if (!isAuthPath(pathname) || normalizePath(pathname) === AUTH_PATHS.callback) loadPages().catch(() => undefined);
  return (
    <SessionProvider>
      <Routes />
    </SessionProvider>
  );
}
