import { Building2Icon, CheckIcon, ShieldCheckIcon } from 'lucide-react';
import { useEffect, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { navigate } from '@/app/router';
import { EmptyState, LoadingState } from '@/components/states';
import { useApiClient } from '@/lib/api';
import type { ApiFailure } from '@/lib/apiResult';
import { cn } from '@/lib/utils';
import { AuthFailureState } from './AuthFailureState';
import { AuthLayout } from './AuthLayout';
import { switchCompany } from './authFlow';
import { safeReturnPath } from './returnTo';
import { type MembershipView, type SessionView, companyName, useSession } from './session';

/**
 * `/auth/choose-company?next=…` — shown after sign-in when the user belongs to more than one company,
 * and from the account menu ("switch company"). Rendered inside the route guard (needs a session).
 * Choosing another company is `POST /v1/auth/switch`: a new session; a company that needs MFA the
 * current session lacks sends the browser to Keycloak first.
 */
export function ChooseCompanyPage() {
  const { t, i18n } = useTranslation('auth');
  const client = useApiClient();
  const { state, signedIn } = useSession();
  const [next] = useState(() => safeReturnPath(new URLSearchParams(window.location.search).get('next')));
  const [busy, setBusy] = useState<string | null>(null);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const session: SessionView | null = state.status === 'signed-in' ? state.session : null;
  const memberships = session?.memberships ?? [];
  const onlyOne = memberships.length === 1;

  useEffect(() => {
    if (onlyOne) navigate(next, { replace: true });
  }, [onlyOne, next]);

  if (!session || onlyOne) return <AuthLayout title={t('chooseCompany.title')}><LoadingState lines={2} /></AuthLayout>;

  async function choose(membership: MembershipView) {
    if (!session || busy) return;
    if (membership.tenant_id === session.tenant_id) {
      navigate(next, { replace: true });
      return;
    }
    setFailure(null);
    setBusy(membership.tenant_id);
    const step = await switchCompany(client, membership.tenant_id, next);
    if (step.kind === 'redirecting') return;
    setBusy(null);
    if (step.kind === 'failed') {
      setFailure(step.failure);
      return;
    }
    signedIn(step.session);
    navigate(next, { replace: true });
  }

  return (
    <AuthLayout title={t('chooseCompany.title')}>
      {memberships.length === 0 ? (
        <EmptyState title={t('chooseCompany.emptyTitle')} description={t('chooseCompany.emptyDescription')} />
      ) : (
        <>
          <p className="text-sm leading-relaxed text-muted-foreground">{t('chooseCompany.description')}</p>
          {failure ? (
            <AuthFailureState
              failure={failure}
              title={t('chooseCompany.failedTitle')}
              description={failure.code === 'NOT_FOUND' ? t('chooseCompany.notFound') : undefined}
            />
          ) : null}
          {busy ? <LoadingState lines={1} label={t('chooseCompany.switching')} /> : null}
          <ul className="flex flex-col gap-2">
            {memberships.map((membership) => {
              const current = membership.tenant_id === session.tenant_id;
              const noteId = `company-note-${membership.tenant_id}`;
              return (
                <li key={membership.tenant_id}>
                  <button
                    type="button"
                    disabled={busy !== null}
                    aria-describedby={noteId}
                    onClick={() => void choose(membership)}
                    className={cn(
                      'flex w-full items-center gap-3 rounded-input border border-border bg-card px-4 py-3 text-start outline-none transition-colors hover:bg-accent focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-offset-2 focus-visible:ring-offset-background disabled:opacity-50',
                      current && 'border-primary',
                    )}
                  >
                    <Building2Icon aria-hidden="true" className="size-5 shrink-0 text-muted-foreground" />
                    <span className="flex min-w-0 flex-1 flex-col gap-1">
                      <span className="font-medium">{companyName(membership, i18n.language)}</span>
                      <span id={noteId} className="flex flex-wrap gap-x-3 text-xs text-muted-foreground">
                        {current ? (
                          <span className="inline-flex items-center gap-1 text-primary">
                            <CheckIcon aria-hidden="true" className="size-3" />
                            {t('chooseCompany.current')}
                          </span>
                        ) : null}
                        {membership.mfa_required ? (
                          <span className="inline-flex items-center gap-1">
                            <ShieldCheckIcon aria-hidden="true" className="size-3" />
                            {t('chooseCompany.mfaRequired')}
                          </span>
                        ) : null}
                      </span>
                    </span>
                  </button>
                </li>
              );
            })}
          </ul>
        </>
      )}
    </AuthLayout>
  );
}
