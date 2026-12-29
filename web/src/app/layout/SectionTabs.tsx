import { useTranslation } from 'react-i18next';
import { focusRingClasses } from '@/components/ui/field';
import { usePermissions } from '@/lib/permissions';
import { useSelfServiceOnly } from '@/lib/selfService';
import { cn } from '@/lib/utils';
import { Link } from '../router';
import { mayListRoute } from '../routePermissions';
import { COMPANY_NAV, COMPANY_NAV_FOOT, positionOf, trimPath, visibleGroups } from './navModel';

/**
 * The pages of the current section as tabs above the page (T-0278 S1): the same pages
 * the navigation lists under the section. Shown only on those pages themselves: a page under one of them (an employee's file, a payroll run) has
 * its own path back.
 */
export function SectionTabs({ currentPath }: { currentPath: string }) {
  const { t } = useTranslation();
  const selfService = useSelfServiceOnly();
  const { can } = usePermissions();
  const position = positionOf(visibleGroups([...COMPANY_NAV, COMPANY_NAV_FOOT], (href) => mayListRoute(href, can)), currentPath);
  const place = position?.sub ?? position?.entry;
  const at = trimPath(currentPath);
  // A self-service user has every page of his in the menu itself.
  if (selfService || !place || place.pages.length < 2 || !place.pages.some((page) => page.href === at)) return null;
  return (
    <nav
      aria-label={t('nav.sectionPages', { section: t(place.labelKey) })}
      className="mb-5 overflow-x-auto border-b border-border md:overflow-visible"
    >
      <ul className="flex gap-x-5 md:flex-wrap">
        {place.pages.map(({ href, labelKey }) => {
          const current = href === at;
          return (
            <li key={href} className="shrink-0">
              <Link
                href={href}
                aria-current={current ? 'page' : undefined}
                className={cn(
                  'flex min-h-(--nav-item-height) items-center border-b-2 text-sm whitespace-nowrap',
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
