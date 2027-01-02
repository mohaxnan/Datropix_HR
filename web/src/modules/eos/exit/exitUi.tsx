import { CircleCheckIcon, CircleMinusIcon, ClockIcon, FileEditIcon, type LucideIcon } from 'lucide-react';
import type { ReactNode } from 'react';
import { Badge } from '@/modules/approvals/approvalsUi';
import { useEosTranslation } from '../useEosTranslation';
import type { ExitCaseStatus } from './exitModel';

const STATUS_LOOK: Record<ExitCaseStatus, { tone: 'muted' | 'info' | 'success'; icon: LucideIcon }> = {
  DRAFT: { tone: 'muted', icon: FileEditIcon },
  IN_PROGRESS: { tone: 'info', icon: ClockIcon },
  COMPLETED: { tone: 'success', icon: CircleCheckIcon },
  CANCELLED: { tone: 'muted', icon: CircleMinusIcon },
};

export function ExitStatusBadge({ status }: { status: ExitCaseStatus }) {
  const { t } = useEosTranslation();
  const look = STATUS_LOOK[status] ?? STATUS_LOOK.DRAFT;
  return (
    <Badge tone={look.tone} icon={look.icon}>
      {t(`exit.status.${status}`)}
    </Badge>
  );
}

/** A titled box of facts. */
export function FactCard({ title, children, note, action, level = 2 }: { title: string; children?: ReactNode; note?: ReactNode; action?: ReactNode; level?: 2 | 3 }) {
  const Heading = level === 2 ? 'h2' : 'h3';
  return (
    <section className="flex flex-col gap-3 rounded-card border border-border bg-card p-4">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <Heading className="text-base font-semibold">{title}</Heading>
        {action}
      </div>
      {children ? <dl className="grid gap-x-6 gap-y-3 text-sm sm:grid-cols-2 lg:grid-cols-3">{children}</dl> : null}
      {note}
    </section>
  );
}

/** One fact; nothing at all where there is nothing to say. */
export function Fact({ label, children }: { label: string; children: ReactNode }) {
  if (children === null || children === undefined || children === '') return null;
  return (
    <div className="min-w-0">
      <dt className="text-muted-foreground">{label}</dt>
      <dd className="font-medium wrap-anywhere whitespace-pre-line">{children}</dd>
    </div>
  );
}

/** A share as a bar; the label beside it says it in text. */
export function ProgressBar({ percent, label }: { percent: number; label: string }) {
  return (
    <div className="flex min-w-28 items-center gap-2">
      <div className="h-2 flex-1 overflow-hidden rounded-badge bg-muted" aria-hidden="true">
        <div className="h-full w-(--exit-progress) bg-primary" style={{ '--exit-progress': `${percent}%` }} />
      </div>
      <span className="text-xs whitespace-nowrap text-muted-foreground tabular-nums">{label}</span>
    </div>
  );
}

declare module 'react' {
  interface CSSProperties {
    /** Share done in `ProgressBar` (a percentage), read by the `w-(--exit-progress)` utility. */
    '--exit-progress'?: string;
  }
}
