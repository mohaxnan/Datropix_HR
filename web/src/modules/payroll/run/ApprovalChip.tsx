import { Popover } from 'radix-ui';
import { badgeVariants } from '@/components/ui/badge';
import { focusRingClasses } from '@/components/ui/field';
import { cn } from '@/lib/utils';
import { usePick } from '@/modules/approvals/approvalsUi';
import { ApprovalProgress, progressOf } from '../ApprovalProgress';
import { initials } from '../approvalSteps';
import type { PayrollRun } from '../payrollTypes';
import { reopenedSinceSent } from '../reopen/reopenModel';
import type { RunRequest } from '../ReturnedRun';
import { usePayrollTranslation } from '../usePayrollTranslation';

/** So many approvers stand on the chip; the rest are a number. */
const MOST_FACES = 3;

/**
 * "Approved by 3 of 3" beside the stages, with the initials of those who approved; pressed, it shows every step
 * (T-0278 S9). Only for a run that is sent or past it, and for a reader whom the server lets read the request.
 */
export function ApprovalChip({ run, request }: { run: PayrollRun; request: RunRequest }) {
  const { t } = usePayrollTranslation();
  const pick = usePick();
  const sent = run.status === 'REVIEWED' || run.status === 'APPROVED' || run.status === 'LOCKED';
  const progress = sent && !reopenedSinceSent(run) ? progressOf(request) : null;
  if (!progress || progress.total === 0) return null;
  // Who approved two steps stands there once.
  const approvers = [...new Map(progress.steps.flatMap(({ state, person }) => (state === 'approved' && person ? [[person.id, person] as const] : []))).values()];
  const count = t('approvalProgress.count', { approved: progress.approved, total: progress.total });
  return (
    <Popover.Root>
      <Popover.Trigger asChild>
        <button type="button" className={cn('inline-flex cursor-pointer items-center rounded-badge max-md:min-h-11', focusRingClasses)}>
          <span className={badgeVariants({ tone: progress.approved === progress.total ? 'success' : 'muted' })}>
            {approvers.length > 0 ? (
              <span className="flex gap-0.5" aria-hidden="true">
                {approvers.slice(0, MOST_FACES).map((person) => (
                  <span key={person.id} data-approver="" className="flex size-6 items-center justify-center rounded-full bg-card text-xs font-semibold text-foreground">
                    {initials(pick(person.full_name_ar, person.full_name_en))}
                  </span>
                ))}
                {approvers.length > MOST_FACES ? <span className="ps-2">+{approvers.length - MOST_FACES}</span> : null}
              </span>
            ) : null}
            {count}
          </span>
        </button>
      </Popover.Trigger>
      <Popover.Portal>
        <Popover.Content
          data-theme-scope="payroll"
          align="start"
          sideOffset={8}
          collisionPadding={16}
          aria-label={count}
          className="z-40 w-96 max-w-(--radix-popover-content-available-width) rounded-card border border-border bg-popover p-4 text-sm text-popover-foreground shadow-lg outline-none"
        >
          <ApprovalProgress request={request} bare />
        </Popover.Content>
      </Popover.Portal>
    </Popover.Root>
  );
}
