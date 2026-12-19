import type { DryRunStep, RoleView } from '../approvalsTypes';
import { usePersonLabel, useRoleName, useStepActorLabel } from '../approvalsUi';
import { useApprovalsTranslation } from '../useApprovalsTranslation';

const FALLBACKS = ['no_department_head', 'self_actor', 'skipped', 'auto_approved', 'auto_rejected', 'auto_held'] as const;

export type FallbackKey =
  | (typeof FALLBACKS)[number]
  | 'skipped_department_head'
  | 'skipped_manager'
  | 'no_actor'
  | 'no_manager'
  | 'no_main_department_head'
  | 'skipped_main_department_head'
  | 'no_branch_manager'
  | 'skipped_branch_manager';

/** The sentence for a step without its own approver; a step that is passed over also says whom it looked for. */
export function fallbackKey(step: DryRunStep): FallbackKey {
  if (step.fallback_reason === 'skipped' && step.actor === 'DEPARTMENT_HEAD') return 'skipped_department_head';
  // T-0236: the server says `no_actor` for both; the sentence names the one it looked for.
  if (step.actor === 'MAIN_DEPARTMENT_HEAD' || step.actor === 'BRANCH_MANAGER') {
    const who = step.actor === 'MAIN_DEPARTMENT_HEAD' ? 'main_department_head' : 'branch_manager';
    if (step.fallback_reason === 'skipped') return `skipped_${who}`;
    if (step.fallback_reason === 'no_actor') return `no_${who}`;
  }
  // The employee's line is shorter than the level the step asks for.
  if (step.actor === 'DIRECT_MANAGER' && (step.manager_level ?? 1) > 1) {
    if (step.fallback_reason === 'skipped') return 'skipped_manager';
    if (step.fallback_reason === 'no_actor') return 'no_manager';
  }
  return FALLBACKS.find((reason) => reason === step.fallback_reason) ?? 'no_actor';
}

/** How a reason looks: the system's own decision is not a warning, a rejection is. */
export function fallbackTone(key: FallbackKey): 'success' | 'danger' | 'warning' {
  return key === 'auto_approved' ? 'success' : key === 'auto_rejected' ? 'danger' : 'warning';
}

/** Who decides a dry-run step: the person when known, else the role or the actor ("Direct manager"). */
export function useDryRunStepLabel(roles?: readonly RoleView[] | null) {
  const actor = useStepActorLabel(roles);
  const person = usePersonLabel();
  const roleName = useRoleName(roles);
  const { t } = useApprovalsTranslation();
  return (step: DryRunStep): string => {
    if (step.assignee) return person(step.assignee);
    if (step.assignee_role_code) {
      return t('actor.roleNamed', { role: roleName(step.assignee_role_code) });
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
