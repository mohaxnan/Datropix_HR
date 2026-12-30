import { type ReactNode, useEffect } from 'react';
import { useTranslation } from 'react-i18next';
import { useSelfServiceOnly } from '@/lib/selfService';
import { ThemeScopeProvider, isPaySettingsPath, themeScopeOf } from '@/lib/themeScope';
import { cn } from '@/lib/utils';
import { useLocationSearch } from '../router';
import { rememberPlace } from './cameFrom';
import { PayrollTabs } from './PayrollTabs';
import { PaySettingsBar, PaySettingsMenu } from './paySettingsMenu';
import { SideNav } from './SideNav';
import { TopBar } from './TopBar';

export const MAIN_CONTENT_ID = 'main-content';

/** Payroll settings pages of white cards on a tinted ground, as in the approved design. */
const TINTED = /^\/admin\/settings\/(pay-components|eos)(\/|$)/;

type AppShellProps = {
  children: ReactNode;
  /** Path of the page being shown (from the router once one exists). */
  currentPath?: string;
};

/** Layout every screen lives in: side nav (inline-start, md+) or drawer (below md) + top bar + main content. */
export function AppShell({ children, currentPath = window.location.pathname }: AppShellProps) {
  const { t } = useTranslation();
  const scope = themeScopeOf(currentPath);
  // The payroll settings have a menu of their own in the place of the side nav, with the way back (T-0280 S1). An employee
  // who is a payroll manager of a group opens the page of that group and none of the others: he keeps his menu.
  const paySettings = !useSelfServiceOnly() && isPaySettingsPath(currentPath);
  const search = useLocationSearch();
  useEffect(() => {
    if (!paySettings) rememberPlace(`${currentPath}${search}`);
  }, [paySettings, currentPath, search]);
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
        {paySettings ? <PaySettingsMenu currentPath={currentPath} /> : <SideNav currentPath={currentPath} />}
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
              {paySettings ? (
                <div className="contents print:hidden">
                  <PaySettingsBar currentPath={currentPath} />
                </div>
              ) : null}
              {scope ? (
                <div className="contents print:hidden">
                  <PayrollTabs currentPath={currentPath} />
                </div>
              ) : null}
              {children}
            </div>
          </main>
        </ThemeScopeProvider>
      </div>
    </div>
  );
}
