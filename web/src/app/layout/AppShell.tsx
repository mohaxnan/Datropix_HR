import { type ReactNode, useEffect } from 'react';
import { useTranslation } from 'react-i18next';
import { usePermissions } from '@/lib/permissions';
import { useSelfServiceOnly } from '@/lib/selfService';
import { ControlLookProvider, ThemeScopeProvider, isPaySettingsPath, isSettingsPath, themeScopeOf } from '@/lib/themeScope';
import { cn } from '@/lib/utils';
import { mayListRoute } from '../routePermissions';
import { useLocationSearch } from '../router';
import { rememberPlace } from './cameFrom';
import { PayrollTabs } from './PayrollTabs';
import { PaySettingsBar, PaySettingsMenu } from './paySettingsMenu';
import { SideNav } from './SideNav';
import { TopBar } from './TopBar';

export const MAIN_CONTENT_ID = 'main-content';

/** Payroll settings pages of white cards on a tinted ground, as in the approved design. */
const TINTED = /^\/admin\/settings\/(pay-components|eos|social-insurance)(\/|$)/;

type AppShellProps = {
  children: ReactNode;
  /** Path of the page being shown (from the router once one exists). */
  currentPath?: string;
};

/** Layout every screen lives in: side nav (inline-start, md+) or drawer (below md) + top bar + main content. */
export function AppShell({ children, currentPath = window.location.pathname }: AppShellProps) {
  const { t } = useTranslation();
  const scope = themeScopeOf(currentPath);
  // The settings have a menu of their own in the place of the side nav, with the way back (T-0280).
  // A reader who has no "Settings" in the side nav and came to one of the lists by its address keeps the side nav (q985-9).
  // So does an employee who is a payroll manager of a group: he opens the page of that group and none of the others.
  const { can } = usePermissions();
  const ownPagesOnly = useSelfServiceOnly();
  const settings = !ownPagesOnly && (isPaySettingsPath(currentPath) || (isSettingsPath(currentPath) && mayListRoute('/admin/settings', can)));
  const search = useLocationSearch();
  useEffect(() => {
    if (!settings) rememberPlace(`${currentPath}${search}`);
  }, [settings, currentPath, search]);
  return (
    <div className="group/shell flex min-h-dvh bg-background text-foreground">
      <a
        href={`#${MAIN_CONTENT_ID}`}
        className="sr-only focus:not-sr-only focus:absolute focus:start-4 focus:top-4 focus:z-50 focus:rounded-input focus:bg-primary focus:px-4 focus:py-2 focus:text-primary-foreground"
      >
        {t('app.skipToContent')}
      </a>
      {/* Not printed: a printed page (payslip) is the content only. */}
      <div className="contents print:hidden">
        {settings ? <PaySettingsMenu currentPath={currentPath} /> : <SideNav currentPath={currentPath} />}
      </div>
      <div className="flex min-w-0 flex-1 flex-col">
        <div className="contents print:hidden">
          <TopBar currentPath={currentPath} />
        </div>
        <ThemeScopeProvider value={scope}>
          <main
            id={MAIN_CONTENT_ID}
            tabIndex={-1}
            data-theme-scope={scope}
            className={cn('flex-1 p-4 outline-none', scope ? 'md:px-8 md:pt-5 md:pb-12' : 'md:p-6', scope && (TINTED.test(currentPath) ? 'bg-backdrop' : 'bg-background'))}
          >
            <div className="mx-auto w-full max-w-(--content-max-width)">
              {settings ? (
                // The bar has the look of the menu, also over a page that has not.
                <div data-theme-scope="payroll" className="contents print:hidden">
                  <PaySettingsBar currentPath={currentPath} />
                </div>
              ) : null}
              {scope ? (
                <div className="contents print:hidden">
                  <PayrollTabs currentPath={currentPath} />
                </div>
              ) : null}
              <ControlLookProvider value={isPaySettingsPath(currentPath) ? 'settings' : undefined}>{children}</ControlLookProvider>
            </div>
          </main>
        </ThemeScopeProvider>
      </div>
    </div>
  );
}
