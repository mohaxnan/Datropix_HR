import { CircleAlertIcon, CircleCheckIcon, ClockIcon, XIcon } from 'lucide-react';
import { type Ref, useId } from 'react';
import { Button } from '@/components/ui/button';
import { useDateFormatters } from '@/lib/date';
import { cn } from '@/lib/utils';
import { usePeopleTranslation } from '../usePeopleTranslation';
import type { StructureAssignInput, StructureAssignResult } from './structureApi';
import { refusalKey } from './structureModel';

export interface Outcome {
  result: StructureAssignResult;
  input: StructureAssignInput;
  /** The names as they were on the list when the assignment was sent. */
  names: ReadonlyMap<string, string>;
}

/** What became of each chosen employee: a summary first, then the refused ones with why, then the done ones. */
export function AssignOutcome({ outcome, onDismiss, ref }: { outcome: Outcome; onDismiss: () => void; ref?: Ref<HTMLDivElement> }) {
  const { t } = usePeopleTranslation();
  const dates = useDateFormatters();
  const id = useId();
  const { result, input, names } = outcome;
  const refused = result.items.filter((row) => row.outcome === 'REFUSED');
  const done = result.items.filter((row) => row.outcome === 'DONE');
  const later = done.some((row) => row.change_status === 'SCHEDULED');
  const nameOf = (employeeId: string) => names.get(employeeId) ?? t('job.unknown');

  return (
    <div
      ref={ref}
      tabIndex={-1}
      role="status"
      aria-labelledby={`${id}-title`}
      className={cn(
        'mb-4 rounded-card border bg-card p-4 outline-none focus-visible:ring-2 focus-visible:ring-ring',
        refused.length > 0 ? 'border-warning-border' : 'border-success-border',
      )}
    >
      <div className="flex items-start justify-between gap-2">
        <h2 id={`${id}-title`} className="flex items-center gap-2 text-base font-semibold">
          {refused.length > 0 ? (
            <CircleAlertIcon className="size-4 shrink-0 text-warning-fg" aria-hidden="true" />
          ) : (
            <CircleCheckIcon className="size-4 shrink-0 text-success-fg" aria-hidden="true" />
          )}
          {refused.length === 0
            ? t(later ? 'structure.outcome.allWaiting' : 'structure.outcome.allDone', { n: result.done, date: dates.civil(input.effective_date) })
            : result.done === 0
              ? t('structure.outcome.noneDone', { n: result.refused })
              : t('structure.outcome.some', { done: result.done, refused: result.refused })}
        </h2>
        <Button type="button" size="sm" variant="ghost" onClick={onDismiss}>
          <XIcon aria-hidden="true" />
          <span className="sr-only">{t('structure.outcome.dismiss')}</span>
        </Button>
      </div>
      {refused.length > 0 ? (
        <>
          <p className="mt-1 text-sm text-muted-foreground">{t('structure.outcome.refusedHelp')}</p>
          <ul className="mt-2 flex flex-col gap-2 text-sm" aria-label={t('structure.outcome.refusedList')}>
            {refused.map((row) => (
              <li key={row.employee_id} className="flex flex-col">
                <span className="font-medium">{nameOf(row.employee_id)}</span>
                <span className="text-danger-fg">{t(refusalKey(row, input))}</span>
              </li>
            ))}
          </ul>
        </>
      ) : null}
      {done.length > 0 && refused.length > 0 ? (
        <ul className="mt-3 flex flex-col gap-1 text-sm" aria-label={t('structure.outcome.doneList')}>
          {done.map((row) => (
            <li key={row.employee_id} className="flex items-center gap-2">
              {row.change_status === 'SCHEDULED' ? (
                <ClockIcon className="size-4 shrink-0 text-info-fg" aria-hidden="true" />
              ) : (
                <CircleCheckIcon className="size-4 shrink-0 text-success-fg" aria-hidden="true" />
              )}
              {row.change_status === 'SCHEDULED'
                ? t('structure.outcome.rowWaits', { name: nameOf(row.employee_id), date: dates.civil(input.effective_date) })
                : t('structure.outcome.rowDone', { name: nameOf(row.employee_id) })}
            </li>
          ))}
        </ul>
      ) : null}
    </div>
  );
}
