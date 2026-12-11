import { type ReactNode, useEffect } from 'react';
import { useTranslation } from 'react-i18next';
import { navigate } from '@/app/router';
import { ErrorState, LoadingState } from '@/components/states';
import { AuthLayout } from './AuthLayout';
import { currentLocation, loginPath, signedOutPath } from './returnTo';
import { type SessionState, useSession } from './session';

/** Where a visitor without a session must go, or null to stay. */
export function redirectFor(state: SessionState, here: string): string | null {
  if (state.status !== 'signed-out') return null;
  if (state.reason === 'none') return loginPath(here);
  return signedOutPath(state.reason, here);
}

/**
 * Route guard: the app's pages render only with a live session. No session → the sign-in page
 * (which starts the Keycloak round trip and comes back here); a session that ended while in use →
 * the "session ended" page, so the user sees why instead of being bounced away silently.
 * UI only — the server checks the session on every call.
 */
export function RequireSession({ children }: { children: ReactNode }) {
  const { t } = useTranslation('auth');
  const { state, reload } = useSession();
  const target = redirectFor(state, currentLocation());

  useEffect(() => {
    if (target) navigate(target, { replace: true });
  }, [target]);

  if (state.status === 'signed-in') return <>{children}</>;
  if (state.status === 'failed') {
    return (
      <AuthLayout title={t('session.failedTitle')}>
        <ErrorState code={state.failure.code} requestId={state.failure.requestId} onRetry={reload} />
      </AuthLayout>
    );
  }
  return (
    <div className="flex min-h-dvh items-center justify-center bg-background p-6">
      <LoadingState lines={3} label={t('session.checking')} className="w-full max-w-md" />
    </div>
  );
}
