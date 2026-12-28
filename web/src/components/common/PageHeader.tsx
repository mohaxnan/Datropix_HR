import { ChevronLeftIcon } from 'lucide-react';
import type { ReactNode } from 'react';
import { useTranslation } from 'react-i18next';
import { Link } from '@/app/router';
import { focusRingClasses } from '@/components/ui/field';
import { cn } from '@/lib/utils';

/** One step of the way to a page. The page itself comes last and has no address. */
export type PathStep = { label: string; href?: string };

type PageHeaderProps = {
  title: string;
  subtitle?: ReactNode;
  /** The way here, from the section to this page (a page under another one). */
  path?: readonly PathStep[];
  /** The page's buttons, the main one among them. */
  actions?: ReactNode;
};

/** Head of a page: the path, the one `<h1>`, an optional line under it, and the page's actions at inline-end. */
export function PageHeader({ title, subtitle, path, actions }: PageHeaderProps) {
  const { t } = useTranslation();
  return (
    <header className="mb-6 flex flex-col gap-1.5">
      {path && path.length > 0 ? (
        <nav aria-label={t('nav.path')}>
          <ol className="flex flex-wrap items-center gap-x-2 gap-y-1 text-sm">
            {path.map((step, index) => (
              <li key={`${index}-${step.label}`} className="flex items-center gap-2">
                {index > 0 ? <ChevronLeftIcon className="size-3.5 shrink-0 ltr:rotate-180" aria-hidden="true" /> : null}
                {step.href ? (
                  <Link href={step.href} className={cn('rounded-input hover:underline', focusRingClasses)}>
                    {step.label}
                  </Link>
                ) : (
                  <span aria-current="page" className="text-muted-foreground">
                    {step.label}
                  </span>
                )}
              </li>
            ))}
          </ol>
        </nav>
      ) : null}
      <div className="flex flex-wrap items-center justify-between gap-x-4 gap-y-3">
        <div className="flex min-w-0 flex-col gap-1">
          <h1 className="text-2xl font-semibold">{title}</h1>
          {subtitle ? <p className="max-w-prose text-sm text-muted-foreground">{subtitle}</p> : null}
        </div>
        {actions ? <div className="flex flex-wrap items-center gap-3">{actions}</div> : null}
      </div>
    </header>
  );
}
