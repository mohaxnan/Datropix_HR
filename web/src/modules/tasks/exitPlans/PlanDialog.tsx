import { useState } from 'react';
import { Field, InlineMessage, Input } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi } from '@/lib/apiResult';
import { CheckboxField, FormDialog } from '@/modules/approvals/approvalsUi';
import { RoleField } from '../admin/LineFields';
import { Group, RuleFailure } from '../admin/RuleDialog';
import { StepsEditor, errorsAt } from '../admin/StepsEditor';
import { ESCALATION_MAX, type LineDraft, NAME_MAX, type RuleErrors, newLine, reconcile, serverRuleErrors } from '../admin/ruleModel';
import { useTasksTranslation } from '../useTasksTranslation';
import { PlanAudience } from './PlanAudience';
import { EXIT_DEFAULT_DUE_DAYS, type ExitPlan, NO_REQUEST, PLAN_ASSIGNEE_KINDS, type PlanDraft, exitPlansApi, isStale, newPlan, planDraftOf, validatePlan } from './planModel';
import type { PlanLookups } from './usePlanLookups';

/**
 * One exit plan: its name, who it applies to, its tasks and what happens when one is late. The steps are
 * the task-rule steps, without what the server refuses on a plan (opens after, condition, receivers of the
 * result, the requester and the last approver). The dialog says when the change takes effect.
 */
export function PlanDialog({
  plan,
  lookups,
  onClose,
  onReload,
  onSaved,
}: {
  /** Null = a new plan (always saved as a draft). */
  plan: ExitPlan | null;
  lookups: PlanLookups;
  onClose: () => void;
  /** Someone else changed the plan: read the list again. */
  onReload: () => void;
  onSaved: (plan: ExitPlan) => void;
}) {
  const { t } = useTasksTranslation();
  const client = useApiClient();
  const [draft, setDraft] = useState<PlanDraft>(() => (plan ? planDraftOf(plan) : newPlan()));
  const [openStep, setOpenStep] = useState<number | null>(() => (draft.lines.length === 1 ? draft.lines[0]!.key : null));
  const [errors, setErrors] = useState<RuleErrors>({});
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);

  const set = (patch: Partial<PlanDraft>) => setDraft((prev) => ({ ...prev, ...patch }));
  const setLines = (change: (lines: readonly LineDraft[]) => LineDraft[]) =>
    setDraft((prev) => ({ ...prev, lines: reconcile(prev.lines, change(prev.lines), lookups.rule.templates) }));
  const message = (code: string | undefined, params: Record<string, unknown> = {}) =>
    code ? t(`rule.err.${code}`, { ...params, defaultValue: t('rule.err.INVALID_VALUE') }) : undefined;
  const err = (field: string, params?: Record<string, unknown>) => message(errors[field], params);
  const openFirstError = (found: RuleErrors) => {
    const line = draft.lines.find((_, index) => errorsAt(index, found));
    if (line) setOpenStep(line.key);
  };

  async function submit(): Promise<boolean> {
    setFailure(null);
    const checked = validatePlan(draft, plan?.version ?? null, lookups.rule.templates);
    setErrors(checked.errors);
    openFirstError(checked.errors);
    const { input } = checked;
    if (!input) return true;
    setSaving(true);
    const outcome = await callApi(() => (plan ? exitPlansApi.update(client, plan.id, input) : exitPlansApi.create(client, input)));
    setSaving(false);
    if (outcome.ok) {
      onSaved(outcome.data);
      return false;
    }
    // A stale or archived plan is not a problem of a field.
    const refused = outcome.failure.kind === 'error' && outcome.failure.code === 'VALIDATION_FAILED' ? serverRuleErrors(outcome.failure) : {};
    setErrors(refused);
    openFirstError(refused);
    setFailure(outcome.failure);
    return Object.keys(refused).length > 0;
  }

  const effect = !plan ? 'plan.form.effect_new' : plan.status === 'PUBLISHED' ? 'plan.form.effect_published' : 'plan.form.effect_draft';
  const archived = failure?.details.some((detail) => detail.field === 'status' && detail.code === 'ARCHIVED');
  return (
    <FormDialog
      title={t(plan ? 'plan.form.edit_title' : 'plan.form.new_title')}
      description={t('plan.form.description')}
      saving={saving}
      failure={failure && !isStale(failure) && !archived && Object.keys(errors).length === 0 ? failure : null}
      denied={draft.audience.groupIds.length > 0 ? t('plan.form.denied_group') : undefined}
      hasErrors={Object.keys(errors).length > 0}
      onClose={onClose}
      onSubmit={submit}
      submitLabel={t(plan?.status === 'PUBLISHED' ? 'plan.form.save_published' : 'plan.form.save_draft')}
      wide
      stickyActions
    >
      {failure && isStale(failure) ? <RuleFailure failure={failure} onReload={onReload} staleText={t('plan.stale')} /> : null}
      {archived ? (
        <InlineMessage tone="warning" role="alert">
          {t('plan.refused.ARCHIVED')}
        </InlineMessage>
      ) : null}
      <InlineMessage tone={plan?.status === 'PUBLISHED' ? 'warning' : 'info'}>{t(effect)}</InlineMessage>

      <Group title={t('plan.form.about')}>
        <div className="grid grid-cols-1 gap-4 sm:grid-cols-2">
          <Field label={t('rule.form.name_ar')} error={err('name_ar', { max: NAME_MAX })} required>
            {(control) => <Input {...control} name="name_ar" dir="rtl" autoComplete="off" value={draft.nameAr} onChange={(event) => set({ nameAr: event.target.value })} />}
          </Field>
          <Field label={t('rule.form.name_en')} error={err('name_en', { max: NAME_MAX })} required>
            {(control) => <Input {...control} name="name_en" dir="ltr" autoComplete="off" value={draft.nameEn} onChange={(event) => set({ nameEn: event.target.value })} />}
          </Field>
        </div>
      </Group>

      <Group title={t('plan.form.who')} hint={t('plan.form.who_hint')}>
        <PlanAudience value={draft.audience} onChange={(audience) => set({ audience })} lookups={lookups} errors={errors} />
      </Group>

      <Group title={t('plan.form.tasks')} hint={t('plan.form.tasks_hint')}>
        <StepsEditor
          lines={draft.lines}
          errors={errors}
          message={message}
          openStep={openStep}
          onOpenStep={setOpenStep}
          onChange={setLines}
          onReorder={(change) => {
            setErrors({});
            setLines(change);
          }}
          onAdd={() => {
            const line = newLine(EXIT_DEFAULT_DUE_DAYS);
            setDraft((prev) => ({ ...prev, lines: [...prev.lines, line] }));
            setOpenStep(line.key);
            requestAnimationFrame(() => document.querySelector<HTMLElement>(`[name="title-${draft.lines.length}"]`)?.focus());
          }}
          lookups={lookups.rule}
          request={NO_REQUEST}
          oneType
          limits={{ kinds: PLAN_ASSIGNEE_KINDS, noPath: true, noReceivers: true, daysHint: t('plan.form.days_hint') }}
        />
      </Group>

      <Group title={t('rule.form.late')} hint={t('rule.form.late_hint')}>
        <div className="grid grid-cols-1 gap-4 sm:grid-cols-2">
          <RoleField
            label={t('rule.form.late_role')}
            emptyLabel={t('rule.form.late_role_default')}
            value={draft.escalationRoleId}
            onChange={(escalationRoleId) => set({ escalationRoleId })}
            directory={lookups.rule.directory}
            error={err('escalation_role_id')}
            name="escalation_role"
          />
          <Field label={t('rule.form.late_days')} hint={t('rule.form.late_days_hint')} error={err('escalation_days', { min: 1, max: ESCALATION_MAX })}>
            {(control) => (
              <Input {...control} name="escalation_days" inputMode="numeric" dir="ltr" autoComplete="off" value={draft.escalationDays} onChange={(event) => set({ escalationDays: event.target.value })} />
            )}
          </Field>
        </div>
        <CheckboxField name="reassign" label={t('rule.form.reassign')} checked={draft.reassignAllowed} onChange={(reassignAllowed) => set({ reassignAllowed })} />
      </Group>
    </FormDialog>
  );
}
