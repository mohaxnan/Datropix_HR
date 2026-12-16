import { ArrowLeftIcon, BanIcon, CircleAlertIcon, CircleCheckIcon, ClockIcon, type LucideIcon } from 'lucide-react';
import type { ReactNode } from 'react';
import { Button } from '@/components/ui/button';
import { InlineMessage } from '@/components/ui/field';
import { useDateFormatters } from '@/lib/date';
import { Badge, useBilingual } from '../peopleUi';
import { usePeopleTranslation } from '../usePeopleTranslation';
import { DecisionPapers, papersOfChange } from './DecisionPapers';
import type { EmploymentChange, EmploymentChangeStatus, EmploymentField } from './jobApi';

const LOOK: Record<EmploymentChangeStatus, { tone: 'info' | 'success' | 'muted' | 'danger'; icon: LucideIcon }> = {
  SCHEDULED: { tone: 'info', icon: ClockIcon },
  APPLIED: { tone: 'success', icon: CircleCheckIcon },
  CANCELLED: { tone: 'muted', icon: BanIcon },
  FAILED: { tone: 'danger', icon: CircleAlertIcon },
};

interface Moved {
  field: EmploymentField;
  before: string | null;
  after: string | null;
}

/** "Department: Finance → Operations", one line per field. */
export function MovedFields({ changes, name }: { changes: readonly Moved[]; name: (field: EmploymentField, id: string | null) => string }) {
  const { t } = usePeopleTranslation();
  return (
    <ul className="flex flex-col gap-1 text-sm">
      {changes.map((change) => (
        <li key={change.field} className="flex flex-wrap items-center gap-x-2">
          <span className="text-muted-foreground">{t(`job.field.${change.field}`)}:</span>
          <bdi>{name(change.field, change.before)}</bdi>
          <ArrowLeftIcon className="size-4 shrink-0 text-muted-foreground ltr:rotate-180" aria-hidden="true" />
          <span className="sr-only">{t('job.to')}</span>
          <bdi className="font-medium">{name(change.field, change.after)}</bdi>
        </li>
      ))}
    </ul>
  );
}

/** One dated change: from when, what, why, who entered it, and what became of it. */
export function ChangeCard({
  change,
  name,
  heading,
  onCancel,
  papers,
}: {
  change: EmploymentChange;
  name: (field: EmploymentField, id: string | null) => string;
  /** The employee, where the list is not about one person. */
  heading?: ReactNode;
  onCancel?: () => void;
  /** The paper of the decision (T-0208): may this reader change it, and what to read again afterwards. */
  papers: { mayChange: boolean; onClosed: () => void };
}) {
  const { t } = usePeopleTranslation();
  const dates = useDateFormatters();
  const { pick } = useBilingual();
  const look = LOOK[change.status];
  const date = dates.civil(change.effective_date);
  return (
    <li className="flex flex-col gap-2 rounded-card border border-border bg-card p-4">
      {heading}
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="flex flex-wrap items-center gap-2">
          <span className="text-sm font-semibold">{t('job.from', { date })}</span>
          <Badge tone={look.tone} icon={look.icon}>
            {t(`job.status.${change.status}`)}
          </Badge>
        </div>
        {change.status === 'SCHEDULED' && onCancel ? (
          <Button variant="outline" size="sm" onClick={onCancel}>
            {t('job.cancel.action')} <span className="sr-only">{t('job.from', { date })}</span>
          </Button>
        ) : null}
      </div>
      {change.changes.length > 0 ? (
        <MovedFields changes={change.changes} name={name} />
      ) : (
        <p className="text-sm text-muted-foreground">{t('job.nothingLeft')}</p>
      )}
      {change.failure_code ? (
        <InlineMessage tone="danger">
          {t('job.failed')} {t(`job.error.${change.failure_code}`)}
        </InlineMessage>
      ) : null}
      <p className="text-sm">
        <span className="text-muted-foreground">{t('job.reason')}:</span> <bdi>{change.reason}</bdi>
      </p>
      {change.requested_by ? (
        <p className="text-xs text-muted-foreground">
          {t('job.enteredBy')} <bdi>{pick(change.requested_by.full_name_ar, change.requested_by.full_name_en)}</bdi>
          {' · '}
          {dates.instant(change.created_at)}
        </p>
      ) : null}
      <DecisionPapers papers={papersOfChange(change)} mayChange={papers.mayChange} of={t('job.from', { date })} onClosed={papers.onClosed} />
    </li>
  );
}
