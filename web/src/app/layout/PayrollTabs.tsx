import { useTranslation } from 'react-i18next';
import { focusRingClasses } from '@/components/ui/field';
import { usePermissions } from '@/lib/permissions';
import { useSelfServiceOnly } from '@/lib/selfService';
import { cn } from '@/lib/utils';
import { Link } from '../router';
import { mayListRoute } from '../routePermissions';

const PAGES = [
  ['/payroll/runs', 'nav.payroll.runs'],
  ['/payroll/month', 'nav.payroll.month'],
  ['/payroll/corrections', 'nav.payroll.corrections'],
  ['/payroll/names', 'nav.payroll.names'],
] as const;

/** The payroll pages as tabs above the page: part of the look agreed for payroll. Only on these pages themselves, not on a page under one. */
export function PayrollTabs({ currentPath }: { currentPath: string }) {
  const { t } = useTranslation();
  const selfService = useSelfServiceOnly();
  const { can } = usePermissions();
  const at = currentPath.replace(/\/+$/, '');
  const pages = PAGES.filter(([href]) => mayListRoute(href, can));
  if (selfService || pages.length < 2 || !pages.some(([href]) => href === at)) return null;
  return (
    <nav aria-label={t('nav.sectionPages', { section: t('nav.payroll.group') })} className="mb-5 overflow-x-auto border-b border-border md:overflow-visible">
      <ul className="flex gap-x-5 md:flex-wrap">
        {pages.map(([href, labelKey]) => {
          const current = href === at;
          return (
            <li key={href} className="shrink-0">
              <Link
                href={href}
                aria-current={current ? 'page' : undefined}
                className={cn(
                  'flex min-h-(--tab-height) items-center border-b-2 text-sm whitespace-nowrap',
                  focusRingClasses,
                  current ? 'border-primary font-semibold text-foreground' : 'border-transparent text-muted-foreground hover:text-foreground',
                )}
              >
                {t(labelKey)}
              </Link>
            </li>
          );
        })}
      </ul>
    </nav>
  );
}
