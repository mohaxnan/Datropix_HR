import { useTranslation } from 'react-i18next';
import { ApiStatus } from '@/components/common/ApiStatus';
import { LanguageSwitcher } from '@/components/common/LanguageSwitcher';
import { TodayDate } from '@/components/common/TodayDate';
import { AccountMenu } from '@/modules/auth/AccountMenu';
import { NotificationBell } from '@/modules/notifications/NotificationBell';
import { MobileNav } from './MobileNav';

/**
 * Top bar. It must fit a 360 px phone (T-0141, UAT L4): below `sm` the product name lives only in the
 * drawer, today's date moves into the drawer (TodayDate), and the language and account buttons show
 * their icon only (the text stays in their accessible names). Every control keeps its 44 px target.
 */
export function TopBar({ currentPath }: { currentPath: string }) {
  const { t } = useTranslation();
  return (
    <header className="flex h-(--topbar-height) min-w-0 shrink-0 items-center gap-1 border-b border-border bg-card px-2 sm:gap-2 sm:px-4">
      <MobileNav currentPath={currentPath} />
      <span className="hidden truncate text-base font-semibold text-primary sm:inline md:hidden">{t('app.productName')}</span>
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
