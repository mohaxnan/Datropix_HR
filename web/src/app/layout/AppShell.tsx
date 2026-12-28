import type { ReactNode } from 'react';
import { useTranslation } from 'react-i18next';
import { SectionTabs } from './SectionTabs';
import { SideNav } from './SideNav';
import { TopBar } from './TopBar';

export const MAIN_CONTENT_ID = 'main-content';

type AppShellProps = {
  children: ReactNode;
  /** Path of the page being shown (from the router once one exists). */
  currentPath?: string;
};

/** Layout every screen lives in: top bar, under it the side nav (inline-start, md+; a drawer below md) + the page. */
export function AppShell({ children, currentPath = window.location.pathname }: AppShellProps) {
  const { t } = useTranslation();
  return (
    <div className="flex min-h-dvh flex-col bg-background text-foreground">
      <a
        href={`#${MAIN_CONTENT_ID}`}
        className="sr-only focus:not-sr-only focus:absolute focus:start-4 focus:top-4 focus:z-50 focus:rounded-input focus:bg-primary focus:px-4 focus:py-2 focus:text-primary-foreground"
      >
        {t('app.skipToContent')}
      </a>
      {/* Not printed: a printed page (payslip) is the content only. */}
      <div className="contents print:hidden">
        <TopBar currentPath={currentPath} />
      </div>
      <div className="flex flex-1">
        <div className="contents print:hidden">
          <SideNav currentPath={currentPath} />
        </div>
        <main id={MAIN_CONTENT_ID} tabIndex={-1} className="min-w-0 flex-1 p-4 outline-none md:px-8 md:pt-5 md:pb-12">
          <div className="mx-auto w-full max-w-(--content-max-width)">
            <div className="contents print:hidden">
              <SectionTabs currentPath={currentPath} />
            </div>
            {children}
          </div>
        </main>
      </div>
    </div>
  );
}
