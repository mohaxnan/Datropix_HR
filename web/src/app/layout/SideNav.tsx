import { ChevronLeftIcon } from 'lucide-react';
import { useId, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { cn } from '@/lib/utils';
import { NavLinks } from './NavLinks';

export const NAV_STORAGE_KEY = 'datropix.nav';

/** Open or closed, as the reader left it on this device. Storage that is off or full only means it is not kept. */
function useNavOpen(): [boolean, () => void] {
  const [open, setOpen] = useState(() => {
    try {
      return window.localStorage.getItem(NAV_STORAGE_KEY) !== 'closed';
    } catch {
      return true;
    }
  });
  return [
    open,
    () => {
      setOpen(!open);
      try {
        window.localStorage.setItem(NAV_STORAGE_KEY, open ? 'closed' : 'open');
      } catch {
        // Not kept for the next visit.
      }
    },
  ];
}

/**
 * Side navigation from `md` (48rem) up. Placed first in a flex row, so it sits at the inline-start edge:
 * right in Arabic (RTL), left in English (LTR). Below `md` (phones, or a laptop at 200% zoom)
 * the same links live in the MobileNav drawer. Only its round button opens and closes it, and the page moves
 * with it; closed, it shows the icons (T-0278 S1).
 */
export function SideNav({ currentPath }: { currentPath: string }) {
  const { t } = useTranslation();
  const [open, toggle] = useNavOpen();
  const linksId = useId();
  return (
    <aside
      data-testid="side-nav"
      data-state={open ? 'open' : 'closed'}
      className={cn(
        'sticky top-(--topbar-height) z-20 hidden h-(--below-topbar-height) shrink-0 flex-col border-e border-sidebar-border bg-sidebar text-sidebar-foreground md:flex',
        open ? 'w-(--sidebar-width)' : 'w-(--sidebar-width-closed)',
      )}
    >
      <button
        type="button"
        aria-expanded={open}
        aria-controls={linksId}
        aria-label={open ? t('nav.collapse') : t('nav.expand')}
        onClick={toggle}
        className="absolute -end-4 top-4 z-10 inline-flex size-8 items-center justify-center rounded-badge border border-sidebar-border bg-sidebar outline-none hover:bg-sidebar-accent focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-offset-2 focus-visible:ring-offset-background"
      >
        {/* Points to where the edge will move. */}
        <ChevronLeftIcon className={cn('size-4', open ? 'rtl:rotate-180' : 'ltr:rotate-180')} aria-hidden="true" />
      </button>
      <div id={linksId} className="flex min-h-0 flex-1 flex-col">
        <NavLinks currentPath={currentPath} closed={!open} />
      </div>
    </aside>
  );
}
