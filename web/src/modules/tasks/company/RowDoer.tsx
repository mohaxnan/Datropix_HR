import { useState } from 'react';
import { Button } from '@/components/ui/button';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi } from '@/lib/apiResult';
import { RuleFailure } from '../admin/RuleDialog';
import { serverRuleErrors } from '../admin/ruleModel';
import { DoerFields } from './DoerFields';
import { type CompanyTask, type Errors, companyTasksApi, doerDraft, doerErrors, withDoer } from './companyTasks';
import { useCompanyTasksWords } from './useCompanyTasksWords';

/** Choosing who does a task in its row: the one thing that changes often, without opening the whole task. */
export function RowDoer({ task, onClose, onSaved, onReload }: { task: CompanyTask; onClose: () => void; onSaved: (task: CompanyTask) => void; onReload: () => void }) {
  const { t, name } = useCompanyTasksWords();
  const client = useApiClient();
  const [doer, setDoer] = useState(() => {
    const now = doerDraft(task.assignee);
    // Whoever opens this for a task without an assignee wants to name one.
    return now.kind === 'NONE' ? { ...now, kind: 'PERSON' as const } : now;
  });
  const [errors, setErrors] = useState<Errors>({});
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const [saving, setSaving] = useState(false);

  async function save() {
    setFailure(null);
    const found = doerErrors(doer);
    setErrors(found);
    if (Object.keys(found).length > 0) return;
    setSaving(true);
    const outcome = await callApi(() => companyTasksApi.update(client, task.id, withDoer(task, doer)));
    setSaving(false);
    if (outcome.ok) {
      onSaved(outcome.data);
      return;
    }
    const refused = Object.fromEntries(Object.entries(serverRuleErrors(outcome.failure)).filter(([field]) => field.startsWith('assignee.')));
    setErrors(refused);
    if (Object.keys(refused).length === 0) setFailure(outcome.failure);
  }

  return (
    <div className="flex min-w-56 flex-col gap-3">
      {failure ? <RuleFailure failure={failure} onReload={onReload} staleText={t('stale')} /> : null}
      <DoerFields
        value={doer}
        onChange={(next) => {
          setDoer(next);
          setErrors({});
        }}
        errors={errors}
        current={task.assignee.person}
      />
      <div className="flex gap-2">
        <Button type="button" size="sm" disabled={saving} aria-label={t('save_named', { name: name(task) })} onClick={() => void save()}>
          {saving ? t('saving') : t('save')}
        </Button>
        <Button type="button" size="sm" variant="outline" disabled={saving} aria-label={t('cancel_named', { name: name(task) })} onClick={onClose}>
          {t('cancel')}
        </Button>
      </div>
    </div>
  );
}
