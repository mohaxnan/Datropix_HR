import { MailIcon } from 'lucide-react';
import { useEffect, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { currentLocale } from '@/app/i18n';
import { navigate } from '@/app/router';
import { ErrorState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { useApiClient } from '@/lib/api';
import type { ApiFailure, CallOutcome } from '@/lib/apiResult';
import { useDateFormatters } from '@/lib/date';
import { AuthFailureState } from './AuthFailureState';
import { AuthLayout } from './AuthLayout';
import { type InviteAcceptStart, continueInvite, openInvite } from './authFlow';
import { AUTH_PATHS, INVITE_ACCEPT_PATH } from './returnTo';

/**
 * One POST per token for the life of the page load: React may run the effect twice (StrictMode) or remount
 * the page, and each POST starts a new sign-in round trip on the server.
 */
const inFlight = new Map<string, Promise<CallOutcome<InviteAcceptStart>>>();

/** Failures worth a retry (no answer, or the server / Keycloak is down). Every other refusal is the generic "no". */
const RETRYABLE = new Set(['NETWORK', 'INTERNAL', 'SERVICE_UNAVAILABLE']);

type View =
  | { kind: 'working' }
  | { kind: 'ready'; start: InviteAcceptStart }
  | { kind: 'invalid' }
  | { kind: 'failed'; failure: ApiFailure };

/** The token as the e-mail link carries it; read once, before the page removes it from the address bar. */
function readToken(): string | null {
  const token = new URLSearchParams(window.location.search).get('token');
  return token && token.trim() ? token.trim() : null;
}

/**
 * `/invite/accept?token=…` — where Keycloak sends the invited person after the account steps (T-0093 part 3).
 * The token leaves the address bar and the history at once (s707-5; `no-referrer` in index.html keeps it out
 * of any Referer), then goes to `POST /v1/auth/invite`. The page shows the company and the address to sign in
 * with; «متابعة» opens Keycloak with fresh credentials and the callback page opens the session there.
 * Any refused link — unknown, used, revoked, expired — gets ONE generic sentence: the page never says which.
 */
export function AcceptInvitePage() {
  const { t, i18n } = useTranslation('auth');
  const client = useApiClient();
  const formatters = useDateFormatters();
  const [token] = useState(readToken);
  const [view, setView] = useState<View>({ kind: 'working' });
  const [attempt, setAttempt] = useState(0);

  useEffect(() => {
    if (window.location.search || window.location.hash) {
      window.history.replaceState(null, '', INVITE_ACCEPT_PATH);
    }
  }, []);

  useEffect(() => {
    if (!token) {
      setView({ kind: 'invalid' });
      return;
    }
    let flight = inFlight.get(token);
    if (!flight) {
      flight = openInvite(client, token);
      inFlight.set(token, flight);
    }
    let active = true;
    setView({ kind: 'working' });
    void flight.then((outcome) => {
      if (!active) return;
      if (outcome.ok) {
        setView({ kind: 'ready', start: outcome.data });
        return;
      }
      // A retry must send the token again.
      inFlight.delete(token);
      const failure = outcome.failure;
      if (failure.code === 'RATE_LIMITED' || RETRYABLE.has(failure.code)) setView({ kind: 'failed', failure });
      else setView({ kind: 'invalid' });
    });
    return () => {
      active = false;
    };
  }, [client, token, attempt]);

  if (view.kind === 'ready') {
    const { start } = view;
    const company = currentLocale(i18n) === 'en' && start.tenant_name_en ? start.tenant_name_en : start.tenant_name_ar;
    return (
      <AuthLayout title={t('invite.titleOf', { company: `\u2068${company}\u2069` })}>
        <div className="flex items-start gap-3">
          <span
            aria-hidden="true"
            className="flex size-10 shrink-0 items-center justify-center rounded-badge bg-muted text-muted-foreground"
          >
            <MailIcon className="size-5" />
          </span>
          <div className="flex min-w-0 flex-col gap-2 text-sm leading-relaxed">
            <p>{t('invite.signInAs')}</p>
            <p>
              <bdi dir="ltr" className="break-all font-medium">
                {start.email}
              </bdi>
            </p>
            <p className="text-muted-foreground">{t('invite.fresh')}</p>
            <p className="text-muted-foreground">
              {t('invite.validUntil', { time: formatters.instant(start.expires_at) })}
            </p>
          </div>
        </div>
        <Button
          className="self-start"
          onClick={() => {
            const failure = continueInvite(start);
            if (failure) setView({ kind: 'failed', failure });
          }}
        >
          {t('invite.continue')}
        </Button>
      </AuthLayout>
    );
  }

  return (
    <AuthLayout title={t('invite.title')}>
      {view.kind === 'working' ? <LoadingState lines={2} label={t('invite.checking')} /> : null}
      {view.kind === 'invalid' ? (
        <>
          <ErrorState title={t('invite.invalidTitle')} description={t('invite.invalidDescription')} />
          <div className="flex justify-center">
            <Button variant="outline" onClick={() => navigate(AUTH_PATHS.login, { replace: true })}>
              {t('invite.signIn')}
            </Button>
          </div>
        </>
      ) : null}
      {view.kind === 'failed' ? (
        <AuthFailureState
          failure={view.failure}
          title={t('invite.failedTitle')}
          onRetry={token ? () => setAttempt((n) => n + 1) : undefined}
        />
      ) : null}
    </AuthLayout>
  );
}
