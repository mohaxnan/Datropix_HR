import { type ReactNode, useState } from 'react';
import { Field, Input, Select, controlClasses } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi } from '@/lib/apiResult';
import { cn } from '@/lib/utils';
import { RuleFailure } from '../admin/RuleDialog';
import { DETAILS_MAX, NAME_MAX, serverRuleErrors } from '../admin/ruleModel';
import { DoerFields } from './DoerFields';
import { SideForm } from './SideForm';
import { type CompanyTask, type CompanyTaskModule, type Errors, MODULES, type TaskDraft, companyTasksApi, draftErrors, draftOf, inputOf } from './companyTasks';
import { useCompanyTasksWords } from './useCompanyTasksWords';

/** The fields of the form; an error of the server on anything else is said above it. */
const FIELDS = ['name_en', 'name_ar', 'details', 'due_days', 'assignee.membership_id', 'assignee.role_id'];

function Card({ title, children }: { title: string; children: ReactNode }) {
  return (
    <fieldset className="flex min-w-0 flex-col gap-3 rounded-card border border-border p-4">
      <legend className="px-1 text-sm font-semibold">{title}</legend>
      {children}
    </fieldset>
  );
}

/** Adds a task of the company, or changes one. */
export function TaskDrawer({
  task,
  module = 'GENERAL',
  onClose,
  onSaved,
  onReload,
}: {
  task: CompanyTask | null;
  /** The group a new task starts in. */
  module?: CompanyTaskModule;
  onClose: () => void;
  onSaved: (task: CompanyTask) => void;
  /** Somebody else changed it meanwhile. */
  onReload: () => void;
}) {
  const words = useCompanyTasksWords();
  const { t, error } = words;
  const client = useApiClient();
  const [draft, setDraft] = useState(() => draftOf(task, module));
  const [errors, setErrors] = useState<Errors>({});
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const [saving, setSaving] = useState(false);

  function set(patch: Partial<TaskDraft>, ...fields: string[]) {
    setDraft((now) => ({ ...now, ...patch }));
    setErrors((now) => Object.fromEntries(Object.entries(now).filter(([field]) => !fields.includes(field))));
  }

  async function submit(): Promise<boolean> {
    setFailure(null);
    const found = draftErrors(draft);
    setErrors(found);
    if (Object.keys(found).length > 0) return true;
    setSaving(true);
    const body = inputOf(draft, task);
    const outcome = await callApi(() => (task ? companyTasksApi.update(client, task.id, body) : companyTasksApi.create(client, body)));
    setSaving(false);
    if (outcome.ok) {
      onSaved(outcome.data);
      return false;
    }
    const refused = Object.fromEntries(Object.entries(serverRuleErrors(outcome.failure)).filter(([field]) => FIELDS.includes(field)));
    setErrors(refused);
    if (Object.keys(refused).length > 0) return true;
    setFailure(outcome.failure);
    return false;
  }

  return (
    <SideForm title={t(task ? 'form.edit_title' : 'form.new_title')} submitLabel={t(task ? 'save' : 'form.submit_new')} saving={saving} onSubmit={submit} onClose={onClose}>
      {failure ? <RuleFailure failure={failure} onReload={onReload} staleText={t('stale')} /> : null}
      <Card title={t('form.name')}>
        <Field label={t('form.name_en')} error={error(errors.name_en)} required>
          {(control) => <Input {...control} name="name_en" dir="auto" maxLength={NAME_MAX} autoComplete="off" value={draft.nameEn} onChange={(event) => set({ nameEn: event.target.value }, 'name_en')} />}
        </Field>
        <Field label={t('form.name_ar')} hint={t('form.name_hint', { token: '{employee}' })} error={error(errors.name_ar)} required>
          {(control) => <Input {...control} name="name_ar" dir="auto" maxLength={NAME_MAX} autoComplete="off" value={draft.nameAr} onChange={(event) => set({ nameAr: event.target.value }, 'name_ar')} />}
        </Field>
      </Card>
      <Card title={t('form.details_group')}>
        <Field label={t('form.details')} hint={t('form.details_hint')} error={error(errors.details)}>
          {(control) => (
            <textarea
              {...control}
              name="details"
              rows={3}
              dir="auto"
              maxLength={DETAILS_MAX}
              className={cn(controlClasses, 'h-auto py-2')}
              value={draft.details}
              onChange={(event) => set({ details: event.target.value }, 'details')}
            />
          )}
        </Field>
      </Card>
      <Card title={t('form.doer_group')}>
        <DoerFields value={draft.doer} onChange={(doer) => set({ doer }, 'assignee.membership_id', 'assignee.role_id')} errors={errors} current={task?.assignee.person} />
        <Field label={t('form.days')} hint={t('form.days_hint')} error={error(errors.due_days)} required>
          {(control) => <Input {...control} name="due_days" inputMode="numeric" dir="ltr" maxLength={3} value={draft.days} onChange={(event) => set({ days: event.target.value }, 'due_days')} />}
        </Field>
        <Field label={t('form.module')}>
          {(control) => (
            <Select {...control} name="module" value={draft.module} onChange={(event) => set({ module: event.target.value as CompanyTaskModule })}>
              {(MODULES.includes(draft.module) ? MODULES : [...MODULES, draft.module]).map((code) => (
                <option key={code} value={code}>
                  {words.module(code)}
                </option>
              ))}
            </Select>
          )}
        </Field>
      </Card>
      {task ? <p className="text-xs text-muted-foreground">{t('form.from_now')}</p> : null}
    </SideForm>
  );
}
