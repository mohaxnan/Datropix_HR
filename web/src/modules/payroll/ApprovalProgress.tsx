import { CircleCheckIcon, CircleMinusIcon, CircleXIcon, ClockIcon, type LucideIcon, Undo2Icon, UsersIcon } from 'lucide-react';
import { Link } from '@/app/router';
import { cn } from '@/lib/utils';
import { Badge, usePick, useRoleName, useRoleNamesFor, useStepActorLabel } from '@/modules/approvals/approvalsUi';
import { APPROVALS_PATHS } from '@/modules/approvals/paths';
import { type ApprovalProgress as Progress, type StepState, type StepView, approvalProgress, initials } from './approvalSteps';
import type { RunRequest } from './ReturnedRun';
import { usePayrollTranslation } from './usePayrollTranslation';

const LOOK: Record<StepState, { tone: 'success' | 'info' | 'warning' | 'danger' | 'muted'; icon: LucideIcon }> = {
  approved: { tone: 'success', icon: CircleCheckIcon },
  waiting: { tone: 'info', icon: ClockIcon },
  returned: { tone: 'warning', icon: Undo2Icon },
  rejected: { tone: 'danger', icon: CircleXIcon },
  skipped: { tone: 'muted', icon: CircleMinusIcon },
  later: { tone: 'muted', icon: ClockIcon },
};

/** The ring around the initials says the state too; the word beside it says it without colour. */
const RING: Record<StepState, string> = {
  approved: 'border-success-border bg-success-bg text-success-fg',
  waiting: 'border-info-border bg-info-bg text-info-fg',
  returned: 'border-warning-border bg-warning-bg text-warning-fg',
  rejected: 'border-danger-border bg-danger-bg text-danger-fg',
  skipped: 'border-border bg-muted text-muted-foreground',
  later: 'border-dashed border-border bg-background text-muted-foreground',
};

/** Null while the request is read, when the server does not let this reader see it, and when it is another request. */
export function progressOf({ id, state }: RunRequest): Progress | null {
  const detail = state.status === 'ready' ? state.data : null;
  return detail && detail.request.id === id ? approvalProgress(detail) : null;
}

/**
 * "Approved by N of M" with every step of the company's chain for this run (T-0235). Shown only to a reader the server lets
 * read the request; while it loads or when it is refused, the page says what the run itself shows and nothing more.
 */
export function ApprovalProgress({ request, bare = false }: { request: RunRequest; /** Without a frame of its own: inside something that has one. */ bare?: boolean }) {
  const { t } = usePayrollTranslation();
  const progress = progressOf(request);
  const roles = useRoleNamesFor(progress ? progress.steps.flatMap((step) => [step.roleCode, step.spec.role_code]) : []);
  if (!progress || progress.total === 0 || !request.id) return null;
  return (
    <section aria-labelledby="run-approval-progress" className={bare ? undefined : 'rounded-card border border-border bg-card p-3'}>
      <div className="flex flex-wrap items-baseline justify-between gap-x-4 gap-y-1">
        <h2 id="run-approval-progress" className="text-sm font-semibold">
          {t('approvalProgress.count', { approved: progress.approved, total: progress.total })}
        </h2>
        <Link href={APPROVALS_PATHS.request(request.id)} className="text-sm text-primary underline-offset-4 hover:underline">
          {t('approvalProgress.open')}
        </Link>
      </div>
      <ol className="mt-3 flex flex-wrap gap-x-6 gap-y-3" aria-label={t('approvalProgress.steps')}>
        {progress.steps.map((step) => (
          <StepItem key={step.step} step={step} roles={roles} />
        ))}
      </ol>
    </section>
  );
}

function StepItem({ step, roles }: { step: StepView; roles: ReturnType<typeof useRoleNamesFor> }) {
  const { t } = usePayrollTranslation();
  const pick = usePick();
  const roleName = useRoleName(roles);
  const actorLabel = useStepActorLabel(roles);
  const name = step.person ? pick(step.person.full_name_ar, step.person.full_name_en) : null;
  // Nobody by name: the role it waits for, else the step as the chain describes it.
  const who = name ?? (step.roleCode ? roleName(step.roleCode) : actorLabel(step.spec));
  const look = LOOK[step.state];
  return (
    <li className="flex items-center gap-2" data-step-state={step.state}>
      <span
        aria-hidden="true"
        className={cn('flex size-9 shrink-0 items-center justify-center rounded-full border-2 text-xs font-semibold', RING[step.state])}
      >
        {name ? initials(name) : <UsersIcon className="size-4" />}
      </span>
      <span className="flex flex-col gap-0.5 text-sm">
        <span>
          <span className="sr-only">{t('approvalProgress.step', { n: step.step })} </span>
          {who}
        </span>
        <Badge tone={look.tone} icon={look.icon}>
          {t(`approvalProgress.state.${step.state}`)}
        </Badge>
      </span>
    </li>
  );
}
