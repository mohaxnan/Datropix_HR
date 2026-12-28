import { useTranslation } from 'react-i18next';
import { ApiStatus } from '@/components/common/ApiStatus';
import { TodayDate } from '@/components/common/TodayDate';
import { AccountMenu, LanguageSwitcher, MobileNav, NotificationBell } from './deferredControls';

/**
 * Top bar. It must fit a 360 px phone (T-0141, UAT L4): below `sm` the product name lives only in the
 * drawer, today's date moves into the drawer (TodayDate), and the language and account buttons show
 * their icon only (the text stays in their accessible names). Every control keeps its 44 px target.
 */
export function TopBar({ currentPath }: { currentPath: string }) {
  const { t } = useTranslation();
  return (
    <header className="sticky top-0 z-30 flex h-(--topbar-height) min-w-0 shrink-0 items-center gap-1 border-b border-border bg-card px-2 sm:gap-2 sm:px-6">
      <MobileNav currentPath={currentPath} />
      <span className="hidden truncate text-lg font-semibold text-brand sm:inline">{t('app.productName')}</span>
      <div className="ms-auto flex min-w-0 items-center gap-1 sm:gap-2">
        <TodayDate />
        <ApiStatus />
        <NotificationBell />
        <LanguageSwitcher />
        <AccountMenu />
      </div>
    </header>
  );
}
