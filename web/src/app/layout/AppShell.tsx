import type { ReactNode } from 'react';
import { useTranslation } from 'react-i18next';
import { SideNav } from './SideNav';
import { TopBar } from './TopBar';

export const MAIN_CONTENT_ID = 'main-content';

type AppShellProps = {
  children: ReactNode;
  /** Path of the page being shown (from the router once one exists). */
  currentPath?: string;
};

/** Layout every screen lives in: side nav (inline-start, md+) or drawer (below md) + top bar + main content. */
export function AppShell({ children, currentPath = window.location.pathname }: AppShellProps) {
  const { t } = useTranslation();
  return (
    <div className="flex min-h-dvh bg-background text-foreground">
      <a
        href={`#${MAIN_CONTENT_ID}`}
        className="sr-only focus:not-sr-only focus:absolute focus:start-4 focus:top-4 focus:z-50 focus:rounded-input focus:bg-primary focus:px-4 focus:py-2 focus:text-primary-foreground"
      >
        {t('app.skipToContent')}
      </a>
      {/* Not printed: a printed page (payslip) is the content only. */}
      <div className="contents print:hidden">
        <SideNav currentPath={currentPath} />
      </div>
      <div className="flex min-w-0 flex-1 flex-col">
        <div className="contents print:hidden">
          <TopBar currentPath={currentPath} />
        </div>
        <main id={MAIN_CONTENT_ID} tabIndex={-1} className="flex-1 p-4 outline-none md:p-6">
          <div className="mx-auto w-full max-w-(--content-max-width)">{children}</div>
        </main>
      </div>
    </div>
  );
}
