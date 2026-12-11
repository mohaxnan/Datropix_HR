import { useEffect, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { navigate } from '@/app/router';
import { LoadingState } from '@/components/states';
import { useApiClient } from '@/lib/api';
import type { ApiFailure } from '@/lib/apiResult';
import { AuthFailureState } from './AuthFailureState';
import { AuthLayout } from './AuthLayout';
import { startLogin } from './authFlow';
import { safeReturnPath } from './returnTo';
import { useSession } from './session';

/**
 * `/auth/login?next=/somewhere` — where the route guard sends a visitor without a session.
 * It starts the Keycloak round trip at once (password, MFA, forgot/reset all live on Keycloak's
 * themed pages, ADR-0017); a signed-in visitor goes straight on to `next`.
 */
export function LoginPage() {
  const { t } = useTranslation('auth');
  const client = useApiClient();
  const { state } = useSession();
  const [next] = useState(() => safeReturnPath(new URLSearchParams(window.location.search).get('next')));
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const [attempt, setAttempt] = useState(0);
  const startedAttempt = useRef(-1);

  useEffect(() => {
    if (state.status === 'loading') return;
    if (state.status === 'signed-in') {
      navigate(next, { replace: true });
      return;
    }
    if (startedAttempt.current === attempt) return;
    startedAttempt.current = attempt;
    void startLogin(client, 'LOGIN', next).then((result) => setFailure(result));
  }, [state.status, attempt, client, next]);

  return (
    <AuthLayout title={t('login.title')}>
      {failure ? (
        <AuthFailureState
          failure={failure}
          title={t('login.failedTitle')}
          onRetry={() => {
            setFailure(null);
            setAttempt((n) => n + 1);
          }}
        />
      ) : (
        <LoadingState lines={2} label={t('login.redirecting')} />
      )}
      {failure ? null : <p className="text-sm text-muted-foreground">{t('login.redirecting')}</p>}
    </AuthLayout>
  );
}
