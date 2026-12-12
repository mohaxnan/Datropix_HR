import { useTranslation } from 'react-i18next';
import { ApiStatus } from '@/components/common/ApiStatus';
import { LanguageSwitcher } from '@/components/common/LanguageSwitcher';
import { TodayDate } from '@/components/common/TodayDate';
import { AccountMenu } from '@/modules/auth/AccountMenu';
import { NotificationBell } from '@/modules/notifications/NotificationBell';
import { MobileNav } from './MobileNav';

export function TopBar({ currentPath }: { currentPath: string }) {
  const { t } = useTranslation();
  return (
    <header className="flex h-(--topbar-height) shrink-0 items-center gap-2 border-b border-border bg-card px-4">
      <MobileNav currentPath={currentPath} />
      <span className="text-base font-semibold text-primary md:hidden">{t('app.productName')}</span>
      <div className="ms-auto flex items-center gap-2">
        <TodayDate />
        <ApiStatus />
        <NotificationBell />
        <LanguageSwitcher />
        <AccountMenu />
      </div>
    </header>
  );
}
