import { cva } from 'class-variance-authority';
import { HomeIcon, type LucideIcon } from 'lucide-react';
import { useTranslation } from 'react-i18next';

/** One style for every navigation item: hover, current page and a visible keyboard focus ring. */
export const navItemVariants = cva(
  'flex h-(--control-height) items-center gap-3 rounded-input px-3 text-sm font-medium outline-none transition-colors focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-offset-2 focus-visible:ring-offset-sidebar',
  {
    variants: {
      current: {
        true: 'bg-sidebar-accent text-sidebar-accent-foreground',
        false: 'text-sidebar-foreground hover:bg-sidebar-accent hover:text-sidebar-accent-foreground',
      },
    },
    defaultVariants: { current: false },
  },
);

type NavItem = { href: string; labelKey: string; icon: LucideIcon };

/** Navigation entries. Modules add theirs here as screens arrive (one list for side nav + mobile drawer). */
const NAV_ITEMS: NavItem[] = [{ href: '/', labelKey: 'nav.home', icon: HomeIcon }];

type NavLinksProps = {
  /** Path of the page being shown; marks the current item. */
  currentPath: string;
  /** Called after an item is chosen (the mobile drawer closes itself with it). */
  onNavigate?: () => void;
};

export function NavLinks({ currentPath, onNavigate }: NavLinksProps) {
  const { t } = useTranslation();
  return (
    <nav aria-label={t('nav.label')} className="flex flex-col gap-1 p-2">
      {NAV_ITEMS.map(({ href, labelKey, icon: Icon }) => {
        const current = href === currentPath;
        return (
          <a
            key={href}
            href={href}
            aria-current={current ? 'page' : undefined}
            className={navItemVariants({ current })}
            onClick={onNavigate}
          >
            <Icon className="size-4" aria-hidden="true" />
            {t(labelKey)}
          </a>
        );
      })}
    </nav>
  );
}
