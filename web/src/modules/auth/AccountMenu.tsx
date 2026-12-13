import {
  ArrowLeftRightIcon,
  ExternalLinkIcon,
  KeyRoundIcon,
  LogOutIcon,
  MonitorSmartphoneIcon,
  UserIcon,
  UserRoundIcon,
} from 'lucide-react';
import { useState } from 'react';
import { useTranslation } from 'react-i18next';
import { navigate } from '@/app/router';
import { Button } from '@/components/ui/button';
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogTitle } from '@/components/ui/dialog';
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuLabel,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu';
import { useApiClient } from '@/lib/api';
import type { ApiFailure } from '@/lib/apiResult';
import { logout } from './authFlow';
import { idpAccountLinks } from './idpAccount';
import { chooseCompanyPath, currentLocation, signedOutPath } from './returnTo';
import { companyName, currentMembership, useOptionalSession } from './session';

/**
 * Top-bar account menu: the company this session acts for, switch company (when there is more than
 * one), the Keycloak account pages (profile, password + verification code, devices) and sign out.
 * The trigger's accessible name contains its visible text (WCAG 2.5.3): "حسابي: <company>".
 */
export function AccountMenu() {
  const { t, i18n } = useTranslation('auth');
  const client = useApiClient();
  const session = useOptionalSession();
  const [signingOut, setSigningOut] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  if (!session || session.state.status !== 'signed-in') return null;
  const { signedOut } = session;
  const view = session.state.session;
  const membership = currentMembership(view);
  const name = membership ? companyName(membership, i18n.language) : '';
  const links = idpAccountLinks();

  async function signOut() {
    setFailure(null);
    setSigningOut(true);
    const result = await logout(client);
    setSigningOut(false);
    if (result) {
      setFailure(result);
      return;
    }
    signedOut('signed-out');
    navigate(signedOutPath('signed-out'), { replace: true });
  }

  const external = (href: string, label: string, Icon: typeof UserIcon) => (
    <DropdownMenuItem asChild>
      <a href={href} target="_blank" rel="noopener noreferrer">
        <Icon aria-hidden="true" />
        <span className="flex-1">{label}</span>
        <ExternalLinkIcon aria-hidden="true" className="text-muted-foreground" />
        <span className="sr-only"> {t('account.opensNewTab')}</span>
      </a>
    </DropdownMenuItem>
  );

  return (
    <>
      <DropdownMenu>
        <DropdownMenuTrigger asChild>
          <Button variant="ghost" className="max-sm:w-(--control-height) max-sm:px-0" disabled={signingOut} aria-busy={signingOut || undefined}>
            <UserRoundIcon aria-hidden="true" />
            {/* Below `sm` the icon only (T-0141: the top bar must fit 360 px); the company name is in the menu. */}
            <span className="max-w-40 truncate max-sm:sr-only">
              <span className="sr-only">{t('account.menuLabel')}:</span> {name}
            </span>
          </Button>
        </DropdownMenuTrigger>
        <DropdownMenuContent align="end" className="min-w-56">
          <DropdownMenuLabel>{t('account.company')}</DropdownMenuLabel>
          <div className="px-2 pb-1.5 text-sm font-medium">{name}</div>
          {view.memberships.length > 1 ? (
            <DropdownMenuItem onSelect={() => navigate(chooseCompanyPath(currentLocation()))}>
              <ArrowLeftRightIcon aria-hidden="true" />
              {t('account.switchCompany')}
            </DropdownMenuItem>
          ) : null}
          {links ? (
            <>
              <DropdownMenuSeparator />
              {external(links.profile, t('account.profile'), UserIcon)}
              {external(links.security, t('account.security'), KeyRoundIcon)}
              {external(links.devices, t('account.devices'), MonitorSmartphoneIcon)}
            </>
          ) : null}
          <DropdownMenuSeparator />
          <DropdownMenuItem onSelect={() => void signOut()}>
            <LogOutIcon aria-hidden="true" />
            {t('account.signOut')}
          </DropdownMenuItem>
        </DropdownMenuContent>
      </DropdownMenu>
      {signingOut ? (
        <span role="status" className="sr-only">
          {t('account.signingOut')}
        </span>
      ) : null}
      <Dialog open={failure !== null} onOpenChange={(open) => (open ? undefined : setFailure(null))}>
        <DialogContent closeLabel={t('account.close')} role="alertdialog">
          <DialogTitle>{t('account.signOutFailedTitle')}</DialogTitle>
          <DialogDescription>{t('account.signOutFailedDescription')}</DialogDescription>
          {failure?.requestId ? (
            <p className="text-xs text-muted-foreground">
              {t('state.error.reference', { ns: 'common' })}{' '}
              <bdi dir="ltr" className="font-mono select-all">
                {failure.requestId}
              </bdi>
            </p>
          ) : null}
          <DialogFooter>
            <Button variant="outline" onClick={() => setFailure(null)}>
              {t('account.close')}
            </Button>
            <Button onClick={() => void signOut()}>{t('account.retry')}</Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>
    </>
  );
}
