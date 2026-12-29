import { useTranslation } from 'react-i18next';
import { NavLinks } from './NavLinks';

/**
 * Side navigation from `md` (48rem) up. Placed first in a flex row, so it sits at the inline-start edge:
 * right in Arabic (RTL), left in English (LTR). Below `md` (phones, or a laptop at 200% zoom)
 * the same links live in the MobileNav drawer.
 */
export function SideNav({ currentPath }: { currentPath: string }) {
  const { t } = useTranslation();
  return (
    <aside
      data-testid="side-nav"
      className="hidden w-(--sidebar-width) shrink-0 flex-col border-e border-sidebar-border bg-sidebar text-sidebar-foreground md:flex"
    >
      <div className="flex h-(--topbar-height) items-center border-b border-sidebar-border px-4 text-base font-semibold text-primary">
        {t('app.productName')}
      </div>
      <NavLinks currentPath={currentPath} />
    </aside>
  );
}
