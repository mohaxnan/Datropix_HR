import { ChevronLeftIcon } from 'lucide-react';
import type { ReactNode } from 'react';
import { Link } from '@/app/router';
import { focusRingClasses } from '@/components/ui/field';
import { useCurrentInView } from '@/lib/useCurrentInView';
import { cn } from '@/lib/utils';
import { usePayrollTranslation } from '../usePayrollTranslation';

export interface HeadTab {
  key: string;
  label: string;
  href: string;
}

/** The head of a payroll settings page: the path, the one `<h1>`, its actions and its tabs, over a line as wide as the page. */
export function SettingsHead({
  title,
  about,
  first = false,
  actions,
  tabs = [],
  tab,
}: {
  title: string;
  about?: ReactNode;
  /** The first page of the payroll settings: there is no path to it. */
  first?: boolean;
  actions?: ReactNode;
  tabs?: readonly HeadTab[];
  /** The key of the tab that is open. */
  tab?: string;
}) {
  const { t } = usePayrollTranslation();
  const strip = useCurrentInView<HTMLElement>(tab);
  return (
    <header className="-mx-4 mb-6 border-b border-border bg-card px-4 md:-mx-8 md:-mt-5 md:px-8">
      <div className={cn('flex flex-col gap-1.5 pt-3 pb-5', first ? 'md:pt-7' : 'md:pt-5')}>
        {first ? null : (
          <nav aria-label={t('paySettings.path')}>
            <ol className="flex flex-wrap items-center gap-x-2 gap-y-1 text-sm">
              <li className="flex items-center gap-2 text-muted-foreground">
                <Link href="/admin/settings" className={cn('rounded-input hover:underline', focusRingClasses)}>
                  {t('paySettings.menu.title')}
                </Link>
                <ChevronLeftIcon className="size-3.5 shrink-0 text-foreground ltr:rotate-180" aria-hidden="true" />
              </li>
              <li aria-current="page" className="min-w-0 text-muted-foreground wrap-anywhere">
                {title}
              </li>
            </ol>
          </nav>
        )}
        <div className="flex flex-wrap items-center justify-between gap-x-4 gap-y-3">
          <div className="min-w-0">
            <h1 className="text-2xl font-semibold wrap-anywhere">{title}</h1>
            {about ? <div className="max-w-prose text-sm text-muted-foreground">{about}</div> : null}
          </div>
          {actions ? <div className="flex flex-wrap items-center gap-3">{actions}</div> : null}
        </div>
      </div>
      {tabs.length > 1 ? (
        <nav ref={strip} aria-label={t('paySettings.tabs')} className="overflow-x-auto">
          <ul className="flex">
            {tabs.map(({ key, label, href }) => (
              <li key={key} className="shrink-0">
                <Link
                  href={href}
                  aria-current={key === tab ? 'page' : undefined}
                  className={cn(
                    'flex min-h-11 items-center border-b-2 px-3 text-sm whitespace-nowrap outline-none focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-inset',
                    key === tab ? 'border-foreground font-semibold' : 'border-transparent text-muted-foreground hover:text-foreground',
                  )}
                >
                  {label}
                </Link>
              </li>
            ))}
          </ul>
        </nav>
      ) : null}
    </header>
  );
}

/** A white card of the settings, with its title and what stands beside it. */
export function SettingsCard({ id, title, about, action, className, children }: { id: string; title: string; about?: ReactNode; action?: ReactNode; className?: string; children?: ReactNode }) {
  return (
    <section aria-labelledby={id} className={cn('flex flex-col gap-3 rounded-card border border-border bg-card p-4 md:p-6', className)}>
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div className="min-w-0">
          <h2 id={id} className="text-lg font-semibold">
            {title}
          </h2>
          {about ? <p className="text-sm text-muted-foreground">{about}</p> : null}
        </div>
        {action}
      </div>
      {children}
    </section>
  );
}

/** Rows of one fact each: its name at the start, its value at the end. */
export function FactStrips({ facts }: { facts: ReadonlyArray<{ label: string; value: ReactNode }> }) {
  return (
    <dl className="flex flex-col gap-2 text-sm">
      {facts.map(({ label, value }) => (
        <div key={label} className="flex flex-wrap items-center justify-between gap-x-4 gap-y-1 rounded-input bg-muted px-3.5 py-2">
          <dt className="text-muted-foreground">{label}</dt>
          <dd className="min-w-0 text-end font-semibold wrap-anywhere">{value}</dd>
        </div>
      ))}
    </dl>
  );
}
