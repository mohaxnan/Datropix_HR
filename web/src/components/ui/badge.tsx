// The chip of the payroll look (it needs the tokens of that theme scope): a pill of 24 px with a fill of its status and text beside it.
import { cva, type VariantProps } from 'class-variance-authority';
import type { LucideIcon } from 'lucide-react';
import type { ReactNode } from 'react';

export const badgeVariants = cva(
  'inline-flex min-h-6 items-center gap-1.5 whitespace-nowrap rounded-badge border px-2 text-xs font-medium tabular-nums',
  {
    variants: {
      tone: {
        success: 'border-success-border bg-chip-success text-success-fg',
        warning: 'border-warning-border bg-chip-warning text-warning-fg',
        danger: 'border-danger-border bg-chip-danger text-danger-fg',
        info: 'border-info-border bg-chip-info text-info-fg',
        muted: 'border-transparent bg-chip-neutral text-foreground',
        /** Turned on, in a table beside the red of what is off. */
        active: 'border-input bg-border text-foreground',
      },
    },
    defaultVariants: { tone: 'muted' },
  },
);

/** The tones of a status; `active` is for the tables of settings alone. */
export type BadgeTone = Exclude<NonNullable<VariantProps<typeof badgeVariants>['tone']>, 'active'>;

/** A badge = icon SHAPE + text (never colour alone, WCAG 1.4.1). */
export function Badge({ tone, icon: Icon, children }: { tone: BadgeTone | 'active'; icon?: LucideIcon; children: ReactNode }) {
  return (
    <span className={badgeVariants({ tone })}>
      {Icon ? <Icon className="size-3.5" aria-hidden="true" /> : null}
      {children}
    </span>
  );
}
