import type { LucideIcon } from 'lucide-react';
import type { ReactNode } from 'react';
import { cn } from '@/lib/utils';

export type StateTone = 'neutral' | 'danger' | 'warning';

const iconTone: Record<StateTone, string> = {
  neutral: 'bg-muted text-muted-foreground',
  danger: 'bg-danger-bg text-danger-fg',
  warning: 'bg-warning-bg text-warning-fg',
};

export interface StatePanelProps {
  icon: LucideIcon;
  tone?: StateTone;
  title: string;
  description?: ReactNode;
  /** Buttons or links: the next thing the user can do. */
  actions?: ReactNode;
  /** Heading level inside the page (h2 for a whole page area, h3 inside a section). */
  headingLevel?: 2 | 3;
  /** `alert` for errors (announced at once), `status` for the others. */
  role?: 'alert' | 'status';
  className?: string;
  children?: ReactNode;
}

/** Shared layout of every full-area state (empty, error, denied): icon, title, what to do next. */
export function StatePanel({
  icon: Icon,
  tone = 'neutral',
  title,
  description,
  actions,
  headingLevel = 2,
  role = 'status',
  className,
  children,
}: StatePanelProps) {
  const Heading = headingLevel === 2 ? 'h2' : 'h3';
  return (
    <div
      role={role}
      className={cn(
        'flex flex-col items-center gap-3 rounded-card border border-border bg-card px-6 py-10 text-center text-card-foreground',
        className,
      )}
    >
      <span className={cn('flex size-12 items-center justify-center rounded-badge', iconTone[tone])} aria-hidden="true">
        <Icon className="size-6" />
      </span>
      <Heading className="text-lg font-semibold">{title}</Heading>
      {description ? <p className="max-w-prose text-sm text-muted-foreground">{description}</p> : null}
      {children}
      {actions ? <div className="mt-2 flex flex-wrap items-center justify-center gap-2">{actions}</div> : null}
    </div>
  );
}
