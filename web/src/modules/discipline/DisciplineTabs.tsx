import { Link } from '@/app/router';
import { focusRingClasses } from '@/components/ui/field';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { cn } from '@/lib/utils';
import { DISCIPLINE_PATHS } from './paths';
import { useDisciplineTranslation } from './useDisciplineTranslation';

/** The two lists of violations: the log, for who may read it, and the reports that still have to become one. */
export function DisciplineTabs({ current }: { current: 'log' | 'reports' }) {
  const { t } = useDisciplineTranslation();
  const { can } = usePermissions();
  const tabs = [
    ...(can(PERMISSION.disciplineRead) ? [{ key: 'log', href: DISCIPLINE_PATHS.violations, label: t('log.tabLog') }] : []),
    ...(can(PERMISSION.disciplineReport) || can(PERMISSION.disciplineRecord) ? [{ key: 'reports', href: DISCIPLINE_PATHS.reports, label: t('log.tabReports') }] : []),
  ];
  if (tabs.length < 2) return null;
  return (
    <nav aria-label={t('log.pages')} className="mb-4 flex gap-1 border-b border-border">
      {tabs.map(({ key, href, label }) => (
        <Link
          key={key}
          href={href}
          aria-current={key === current ? 'page' : undefined}
          className={cn(
            '-mb-px inline-flex min-h-11 items-center border-b-2 px-4 text-sm',
            key === current ? 'border-primary font-semibold' : 'border-transparent text-muted-foreground hover:text-foreground',
            focusRingClasses,
          )}
        >
          {label}
        </Link>
      ))}
    </nav>
  );
}
