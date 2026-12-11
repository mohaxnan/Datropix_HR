import { LogOutIcon, TimerResetIcon } from 'lucide-react';
import { useState } from 'react';
import { useTranslation } from 'react-i18next';
import { navigate } from '@/app/router';
import { Button } from '@/components/ui/button';
import { AuthLayout } from './AuthLayout';
import { loginPath, safeReturnPath } from './returnTo';

/**
 * `/auth/signed-out` — our own page after signing out (never Keycloak's logout page, contract
 * `logout`), and `?reason=expired` when the session ended on its own (idle / absolute limit).
 */
export function SignedOutPage() {
  const { t } = useTranslation('auth');
  const [{ expired, next }] = useState(() => {
    const params = new URLSearchParams(window.location.search);
    return { expired: params.get('reason') === 'expired', next: safeReturnPath(params.get('next')) };
  });
  const Icon = expired ? TimerResetIcon : LogOutIcon;
  return (
    <AuthLayout title={expired ? t('signedOut.expiredTitle') : t('signedOut.title')}>
      <div role="status" className="flex items-start gap-3">
        <span
          aria-hidden="true"
          className="flex size-10 shrink-0 items-center justify-center rounded-badge bg-muted text-muted-foreground"
        >
          <Icon className="size-5" />
        </span>
        <p className="text-sm leading-relaxed text-muted-foreground">
          {expired ? t('signedOut.expiredDescription') : t('signedOut.description')}
        </p>
      </div>
      <Button className="self-start" onClick={() => navigate(loginPath(next))}>
        {t('signedOut.signIn')}
      </Button>
    </AuthLayout>
  );
}
