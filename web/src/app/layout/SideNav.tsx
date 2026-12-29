import { ChevronLeftIcon } from 'lucide-react';
import { useId, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { focusRingClasses } from '@/components/ui/field';
import { cn } from '@/lib/utils';
import { keepChoice, readChoice } from './deviceChoice';
import { NavLinks } from './NavLinks';

export const NAV_STORAGE_KEY = 'datropix.nav';

/** Open or collapsed, as the reader left it on this device; read before the first paint, so nothing flashes. */
function useNavOpen(): [boolean, () => void] {
  const [open, setOpen] = useState(() => readChoice(NAV_STORAGE_KEY) !== 'collapsed');
  return [
    open,
    () => {
      setOpen(!open);
      keepChoice(NAV_STORAGE_KEY, open ? 'collapsed' : 'open');
    },
  ];
}

/**
 * Side menu from `md` (48rem) up. Placed first in a flex row, so it sits at the inline-start edge:
 * right in Arabic (RTL), left in English (LTR). Below `md` (phones, or a laptop at 200% zoom)
 * the same links live in the MobileNav drawer. Only its round button opens and collapses it, and the page
 * moves with it; collapsed, it shows the icons and the top bar shows the product name (T-0281).
 */
export function SideNav({ currentPath }: { currentPath: string }) {
  const { t } = useTranslation();
  const [open, toggle] = useNavOpen();
  const menuId = useId();
  return (
    <aside
      data-testid="side-nav"
      data-state={open ? 'open' : 'collapsed'}
      className={cn(
        'sticky top-0 z-20 hidden h-dvh shrink-0 flex-col border-e border-nav-border bg-sidebar text-nav-foreground md:flex',
        open ? 'w-62' : 'w-16',
      )}
    >
      <div className="flex h-(--topbar-height) shrink-0 items-center border-b border-border px-4 text-base font-semibold text-primary">
        {open ? t('app.productName') : null}
      </div>
      <div className="relative flex min-h-0 flex-1 flex-col">
        <button
          type="button"
          aria-expanded={open}
          aria-controls={menuId}
          aria-label={t('nav.fullMenu')}
          title={open ? t('nav.collapse') : t('nav.expand')}
          onClick={toggle}
          className={cn(
            'absolute -end-4 top-4 z-10 inline-flex size-8 items-center justify-center rounded-badge border border-nav-border bg-sidebar hover:bg-nav-accent',
            focusRingClasses,
          )}
        >
          {/* Points to where the edge will move. */}
          <ChevronLeftIcon className={cn('size-4', open ? 'rtl:rotate-180' : 'ltr:rotate-180')} aria-hidden="true" />
        </button>
        <div id={menuId} className="flex min-h-0 flex-1 flex-col">
          <NavLinks currentPath={currentPath} collapsed={!open} />
        </div>
      </div>
    </aside>
  );
}
