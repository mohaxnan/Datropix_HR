import { useState } from 'react';
import { Button } from '@/components/ui/button';
import { Field, InlineMessage, Input } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi } from '@/lib/apiResult';
import { useDateFormatters, useTodayCivilDate } from '@/lib/date';
import { FormDialog } from '@/modules/approvals/approvalsUi';
import { AssigneeChoice, TextArea } from './TaskDialogs';
import { tasksApi } from './tasksApi';
import { BULK_MAX, CANCEL_REASON_MAX, bulkFailures } from './tasksModel';
import type { TaskBulkAction, TaskBulkResult, TaskListItem } from './tasksTypes';
import { useTaskTitle } from './tasksUi';
import { useTaskDirectory } from './useTaskDirectory';
import { useTasksTranslation } from './useTasksTranslation';

/** The bar above the list while rows are ticked (spec 11 §1): reassign, change due date, cancel. */
export function BulkBar({
  count,
  onAction,
  onClear,
}: {
  count: number;
  onAction: (action: TaskBulkAction) => void;
  onClear: () => void;
}) {
  const { t } = useTasksTranslation();
  return (
    <div role="region" aria-label={t('bulk.region')} className="flex flex-wrap items-center gap-2 rounded-card border border-border bg-muted p-2">
      <span className="px-2 text-sm font-medium" aria-live="polite">
        {t('bulk.selected', { n: count })}
      </span>
      <Button type="button" size="sm" variant="outline" onClick={() => onAction('REASSIGN')}>
        {t('bulk.REASSIGN')}
      </Button>
      <Button type="button" size="sm" variant="outline" onClick={() => onAction('CHANGE_DUE')}>
        {t('bulk.CHANGE_DUE')}
      </Button>
      <Button type="button" size="sm" variant="outline" onClick={() => onAction('CANCEL')}>
        {t('bulk.CANCEL')}
      </Button>
      <Button type="button" size="sm" variant="ghost" onClick={onClear}>
        {t('bulk.clear')}
      </Button>
    </div>
  );
}

/** One dialog per bulk action; each task is checked on its own by the server (per-id result). */
export function BulkDialog({
  action,
  ids,
  onClose,
  onDone,
}: {
  action: TaskBulkAction;
  ids: readonly string[];
  onClose: () => void;
  onDone: (result: TaskBulkResult) => void;
}) {
  const { t } = useTasksTranslation();
  const client = useApiClient();
  const today = useTodayCivilDate();
  const dates = useDateFormatters();
  const directory = useTaskDirectory();
  const [kind, setKind] = useState<'person' | 'role'>('person');
  const [person, setPerson] = useState('');
  const [role, setRole] = useState('');
  const [dueOn, setDueOn] = useState('');
  const [reason, setReason] = useState('');
  const [errors, setErrors] = useState<Record<string, string>>({});
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);

  async function submit(): Promise<boolean> {
    const next: Record<string, string> = {};
    if (action === 'REASSIGN' && kind === 'person' && !person) next.person = 'required';
    if (action === 'REASSIGN' && kind === 'role' && !role) next.role = 'required';
    if (action === 'CHANGE_DUE' && !dueOn) next.due = 'required';
    if (action === 'CHANGE_DUE' && dueOn && dueOn < today) next.due = 'past';
    if (action === 'CANCEL' && !reason.trim()) next.reason = 'required';
    if (action === 'CANCEL' && reason.trim().length > CANCEL_REASON_MAX) next.reason = 'reason_long';
    setErrors(next);
    if (Object.keys(next).length) return true;
    setSaving(true);
    setFailure(null);
    const outcome = await callApi(() =>
      tasksApi.bulk(client, {
        ids: ids.slice(0, BULK_MAX),
        action,
        assignee_membership_id: action === 'REASSIGN' && kind === 'person' ? person : null,
        pool_role_id: action === 'REASSIGN' && kind === 'role' ? role : null,
        due_on: action === 'CHANGE_DUE' ? dueOn : null,
        reason: action === 'CANCEL' ? reason.trim() : null,
      }),
    );
    setSaving(false);
    if (!outcome.ok) {
      setFailure(outcome.failure);
      return false;
    }
    onDone(outcome.data);
    return false;
  }

  return (
    <FormDialog
      title={t(`bulk.dlg.${action}`, { n: ids.length })}
      description={ids.length > BULK_MAX ? t('bulk.limit', { max: BULK_MAX }) : t('bulk.dlg_text')}
      saving={saving}
      failure={failure}
      hasErrors={Object.keys(errors).length > 0}
      onClose={onClose}
      onSubmit={submit}
      submitLabel={t(`bulk.submit.${action}`)}
      submitVariant={action === 'CANCEL' ? 'destructive' : 'default'}
    >
      {action === 'REASSIGN' ? (
        <AssigneeChoice
          kind={kind}
          onKind={setKind}
          person={person}
          onPerson={setPerson}
          role={role}
          onRole={setRole}
          personError={errors.person ? t(`form.err.${errors.person}`) : undefined}
          roleError={errors.role ? t(`form.err.${errors.role}`) : undefined}
          directory={directory}
        />
      ) : null}
      {action === 'CHANGE_DUE' ? (
        <Field label={t('new.due')} hint={dueOn ? dates.civil(dueOn) : undefined} error={errors.due ? t(`form.err.${errors.due}`) : undefined} required>
          {(control) => <Input {...control} type="date" name="due_on" min={today} value={dueOn} onChange={(e) => setDueOn(e.target.value)} />}
        </Field>
      ) : null}
      {action === 'CANCEL' ? (
        <Field
          label={t('dlg.cancel.reason')}
          error={errors.reason ? t(`form.err.${errors.reason}`, { min: 1, max: CANCEL_REASON_MAX }) : undefined}
          required
        >
          {(control) => <TextArea {...control} name="reason" value={reason} onChange={(e) => setReason(e.target.value)} />}
        </Field>
      ) : null}
    </FormDialog>
  );
}

/** «تم تحديث 3 مهام، وتعذّر 1» + which ones failed and why. */
export function BulkResultMessage({
  result,
  items,
  onDismiss,
}: {
  result: TaskBulkResult;
  items: readonly TaskListItem[];
  onDismiss: () => void;
}) {
  const { t } = useTasksTranslation();
  const title = useTaskTitle();
  const failed = bulkFailures(result);
  return (
    <InlineMessage tone={result.failed_count ? 'warning' : 'success'}>
      <p>{t('bulk.result', { count: result.ok_count, failed: result.failed_count })}</p>
      {failed.length ? (
        <ul className="mt-2 list-inside list-disc">
          {failed.map((f) => {
            const item = items.find((i) => i.id === f.id);
            return (
              <li key={f.id}>
                {t('bulk.failed_line', { task: item ? title(item) : t('bulk.unknown_task'), reason: t(`bulk.code.${f.code}`, { defaultValue: t('bulk.code.OTHER') }) })}
              </li>
            );
          })}
        </ul>
      ) : null}
      <Button type="button" variant="ghost" size="sm" className="mt-2" onClick={onDismiss}>
        {t('bulk.dismiss')}
      </Button>
    </InlineMessage>
  );
}
