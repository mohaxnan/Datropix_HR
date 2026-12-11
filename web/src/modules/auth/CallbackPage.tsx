import { useEffect, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { navigate } from '@/app/router';
import { ErrorState, LoadingState, StatePanel } from '@/components/states';
import { Button } from '@/components/ui/button';
import { useApiClient } from '@/lib/api';
import type { ApiFailure } from '@/lib/apiResult';
import { CircleSlashIcon } from 'lucide-react';
import { AuthFailureState } from './AuthFailureState';
import { AuthLayout } from './AuthLayout';
import { type AuthStep, completeLogin } from './authFlow';
import { clearPendingLogin, readPendingLogin } from './pendingLogin';
import { AUTH_PATHS, chooseCompanyPath, loginPath } from './returnTo';
import { useSession } from './session';

interface InFlight {
  readonly step: Promise<AuthStep>;
  readonly returnTo: string;
  readonly tenantId: string | null;
}

/**
 * One POST per `state`: the code is single-use, and React may run the effect twice (StrictMode) or
 * remount the page. Kept for the life of the page load only.
 */
const inFlight = new Map<string, InFlight>();

type View =
  | { kind: 'working' }
  | { kind: 'cancelled'; returnTo: string }
  | { kind: 'invalid'; returnTo: string }
  | { kind: 'failed'; failure: ApiFailure; returnTo: string };

/**
 * `/auth/callback?code=…&state=…` — Keycloak sends the browser here. The code and state are removed
 * from the address bar and history at once (with `<meta name="referrer" content="no-referrer">` in
 * index.html they never leak), then POSTed to `/v1/auth/callback` with the pre-session CSRF token.
 */
export function CallbackPage() {
  const { t } = useTranslation('auth');
  const client = useApiClient();
  const { signedIn } = useSession();
  // Read once, before the effect below strips them from the URL.
  const [params] = useState(() => new URLSearchParams(window.location.search));
  const [view, setView] = useState<View>({ kind: 'working' });

  useEffect(() => {
    if (window.location.search || window.location.hash) {
      window.history.replaceState(null, '', AUTH_PATHS.callback);
    }
    const code = params.get('code');
    const state = params.get('state');
    let flight = state ? inFlight.get(state) : undefined;

    if (!flight) {
      const pending = readPendingLogin();
      // The CSRF token is single-use: drop it now; a REDIRECT stores a fresh one.
      clearPendingLogin();
      const returnTo = pending?.returnTo ?? '/';
      const keycloakError = params.get('error');
      if (keycloakError) {
        setView({ kind: keycloakError === 'access_denied' ? 'cancelled' : 'invalid', returnTo });
        return;
      }
      if (!code || !state || !pending) {
        setView({ kind: 'invalid', returnTo });
        return;
      }
      flight = {
        returnTo,
        tenantId: pending.tenantId,
        step: completeLogin(client, { code, state, csrfToken: pending.csrfToken, tenantId: pending.tenantId, returnTo }),
      };
      inFlight.set(state, flight);
    }

    let active = true;
    const { returnTo, tenantId } = flight;
    void flight.step.then((step) => {
      if (!active) return;
      if (step.kind === 'redirecting') return;
      if (step.kind === 'failed') {
        setView({ kind: 'failed', failure: step.failure, returnTo });
        return;
      }
      signedIn(step.session);
      const chooseFirst = step.session.memberships.length > 1 && !tenantId;
      navigate(chooseFirst ? chooseCompanyPath(returnTo) : returnTo, { replace: true });
    });
    return () => {
      active = false;
    };
  }, [client, params, signedIn]);

  const startAgain = (returnTo: string) => (
    <Button onClick={() => navigate(loginPath(returnTo), { replace: true })}>{t('callback.startAgain')}</Button>
  );

  return (
    <AuthLayout title={t('callback.title')}>
      {view.kind === 'working' ? <LoadingState lines={2} label={t('callback.working')} /> : null}
      {view.kind === 'cancelled' ? (
        <StatePanel
          icon={CircleSlashIcon}
          title={t('callback.cancelledTitle')}
          description={t('callback.cancelledDescription')}
          actions={startAgain(view.returnTo)}
        />
      ) : null}
      {view.kind === 'invalid' ? (
        <ErrorState title={t('callback.failedTitle')} description={t('callback.failedDescription')} />
      ) : null}
      {view.kind === 'invalid' ? <div className="flex justify-center">{startAgain(view.returnTo)}</div> : null}
      {view.kind === 'failed' ? (
        <AuthFailureState
          failure={view.failure}
          title={t('callback.failedTitle')}
          description={view.failure.code === 'UNAUTHENTICATED' ? t('callback.failedDescription') : undefined}
          action={startAgain(view.returnTo)}
        />
      ) : null}
    </AuthLayout>
  );
}
