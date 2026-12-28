import { MenuIcon } from 'lucide-react';
import { useState } from 'react';
import { useTranslation } from 'react-i18next';
import { Button } from '@/components/ui/button';
import { TodayDate } from '@/components/common/TodayDate';
import { Sheet, SheetContent, SheetTitle, SheetTrigger } from '@/components/ui/sheet';
import { NavLinks } from './NavLinks';

/**
 * Below `md`: a menu button at the inline-start of the top bar opens a drawer from the
 * inline-start edge (right in Arabic) with the same links as the side nav. Below `sm` it also shows today's
 * date, which the top bar has no room for there (T-0060).
 */
export function MobileNav({ currentPath }: { currentPath: string }) {
  const { t } = useTranslation();
  const [open, setOpen] = useState(false);

  return (
    <Sheet open={open} onOpenChange={setOpen}>
      <SheetTrigger asChild>
        <Button variant="ghost" size="icon" className="md:hidden" aria-label={t('nav.openMenu')}>
          <MenuIcon aria-hidden="true" />
        </Button>
      </SheetTrigger>
      <SheetContent closeLabel={t('nav.close')} aria-describedby={undefined}>
        <div className="flex h-(--topbar-height) items-center border-b border-sidebar-border px-4">
          <SheetTitle className="text-lg font-semibold text-brand">{t('app.productName')}</SheetTitle>
        </div>
        <TodayDate placement="menu" />
        {/* As high as the window: a longer menu scrolls inside, between the title and the foot. */}
        <NavLinks currentPath={currentPath} onNavigate={() => setOpen(false)} />
      </SheetContent>
    </Sheet>
  );
}
