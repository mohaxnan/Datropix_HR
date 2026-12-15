import type { DryRunStep, RoleView } from '../approvalsTypes';
import { usePersonLabel, usePick, useStepActorLabel } from '../approvalsUi';
import { useApprovalsTranslation } from '../useApprovalsTranslation';

const FALLBACKS = ['no_department_head', 'self_actor', 'skipped'] as const;

/** The sentence for a step without its own approver; a step that is passed over also says whom it looked for. */
export function fallbackKey(step: DryRunStep): (typeof FALLBACKS)[number] | 'skipped_department_head' | 'no_actor' {
  if (step.fallback_reason === 'skipped' && step.actor === 'DEPARTMENT_HEAD') return 'skipped_department_head';
  return FALLBACKS.find((reason) => reason === step.fallback_reason) ?? 'no_actor';
}

/** Who decides a dry-run step: the person when known, else the role or the actor ("Direct manager"). */
export function useDryRunStepLabel(roles?: readonly RoleView[] | null) {
  const actor = useStepActorLabel(roles);
  const person = usePersonLabel();
  const pick = usePick();
  const { t } = useApprovalsTranslation();
  return (step: DryRunStep): string => {
    if (step.assignee) return person(step.assignee);
    if (step.assignee_role_code) {
      const role = roles?.find((candidate) => candidate.code === step.assignee_role_code);
      return t('actor.roleNamed', { role: role ? pick(role.name_ar, role.name_en) : step.assignee_role_code });
    }
    return actor({
      actor: step.actor,
      role_code: step.role_code,
      manager_level: step.manager_level,
      membership_id: step.assignee_membership_id,
      sla_days: 0,
      on_timeout: 'ESCALATE',
    });
  };
}

/** «المدير المباشر ← مسؤول الرواتب» (← in Arabic reading order, → in English), each item isolated. Steps passed over are left out. */
export function RouteLine({ steps, roles }: { steps: readonly DryRunStep[]; roles?: readonly RoleView[] | null }) {
  const { t, i18n } = useApprovalsTranslation();
  const label = useDryRunStepLabel(roles);
  const arrow = i18n.language === 'ar' ? ' ← ' : ' → ';
  return (
    <span>
      {steps.filter((step) => step.fallback_reason !== 'skipped').map((step, index) => (
        <span key={index}>
          {index > 0 ? <span aria-hidden="true">{arrow}</span> : null}
          {index > 0 ? <span className="sr-only">{t('rd.form.then')}</span> : null}
          <bdi>{label(step)}</bdi>
        </span>
      ))}
    </span>
  );
}
