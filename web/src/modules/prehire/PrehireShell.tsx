import { LogOutIcon } from 'lucide-react';
import { type ReactNode, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { navigate } from '@/app/router';
import { LanguageSwitcher } from '@/components/common/LanguageSwitcher';
import { Button } from '@/components/ui/button';
import { Dialog, DialogContent, DialogFooter, DialogTitle } from '@/components/ui/dialog';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { errorMessageKey } from '@/components/states';
import { logout } from '@/modules/auth/authFlow';
import { signedOutPath } from '@/modules/auth/returnTo';
import { companyName, currentMembership, useSession } from '@/modules/auth/session';
import { usePeopleTranslation } from '@/modules/people/usePeopleTranslation';
import { hasUnsavedEntries } from './unsavedEntries';

export const PREHIRE_MAIN_ID = 'prehire-main';

/**
 * The frame of a pre-hire session (T-0264 S1): the company's name, the language and sign-out. No menu, no
 * notifications, no search: the person is not an employee yet and reaches only his own space (the server answers
 * 403 PREHIRE_ONLY anywhere else, so nothing here asks another route).
 */
export function PrehireShell({ children }: { children: ReactNode }) {
  const { t, i18n } = useTranslation();
  const auth = useTranslation('auth');
  const client = useApiClient();
  const session = useSession();
  const [signingOut, setSigningOut] = useState(false);
  const [failed, setFailed] = useState<string | null>(null);
  // Unsaved entries in his form: signing out asks first (u800-6); the browser asks on closing the tab.
  const [asking, setAsking] = useState(false);
  const people = usePeopleTranslation();
  const view = session.state.status === 'signed-in' ? session.state.session : null;
  const membership = view ? currentMembership(view) : undefined;

  async function signOut() {
    setAsking(false);
    setFailed(null);
    setSigningOut(true);
    const problem = await logout(client);
    setSigningOut(false);
    if (problem) {
      setFailed(problem.code);
      return;
    }
    session.signedOut('signed-out');
    navigate(signedOutPath('signed-out'), { replace: true });
  }

  return (
    <div className="flex min-h-dvh flex-col bg-background text-foreground">
      <a
        href={`#${PREHIRE_MAIN_ID}`}
        className="sr-only focus:not-sr-only focus:absolute focus:start-4 focus:top-4 focus:z-50 focus:rounded-input focus:bg-primary focus:px-4 focus:py-2 focus:text-primary-foreground"
      >
        {t('app.skipToContent')}
      </a>
      <header className="flex h-(--topbar-height) min-w-0 shrink-0 items-center gap-2 border-b border-border bg-card px-2 sm:px-4">
        <span className="min-w-0 truncate text-base font-semibold text-primary">
          {membership ? companyName(membership, i18n.language) : t('app.productName')}
        </span>
        <div className="ms-auto flex items-center gap-1 sm:gap-2">
          <LanguageSwitcher />
          <Button variant="ghost" disabled={signingOut} aria-busy={signingOut || undefined} onClick={() => (hasUnsavedEntries() ? setAsking(true) : void signOut())}>
            <LogOutIcon aria-hidden="true" />
            {auth.t('account.signOut')}
          </Button>
        </div>
      </header>
      {failed ? (
        <InlineMessage tone="danger" role="alert" className="m-4">
          {t(errorMessageKey(failed))}
        </InlineMessage>
      ) : null}
      {asking ? (
        <Dialog open onOpenChange={(open) => (!open ? setAsking(false) : undefined)}>
          <DialogContent closeLabel={people.t('common.cancel')} aria-describedby={undefined}>
            <DialogTitle>{people.t('prehire.space.dirty')}</DialogTitle>
            <DialogFooter>
              <Button type="button" variant="outline" onClick={() => setAsking(false)}>
                {people.t('common.cancel')}
              </Button>
              <Button type="button" variant="destructive" onClick={() => void signOut()}>
                {auth.t('account.signOut')}
              </Button>
            </DialogFooter>
          </DialogContent>
        </Dialog>
      ) : null}
      <main id={PREHIRE_MAIN_ID} tabIndex={-1} className="flex-1 p-4 outline-none md:p-6">
        <div className="mx-auto w-full max-w-3xl">{children}</div>
      </main>
    </div>
  );
}
