import { useState } from 'react';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi } from '@/lib/apiResult';
import { FormDialog } from '@/modules/approvals/approvalsUi';
import { UsedIn } from './UsedIn';
import { type CompanyTask, companyTasksApi, isAwaited, isInUse } from './companyTasks';
import { useCompanyTasksWords } from './useCompanyTasksWords';

/**
 * Asks before a task is deleted. One that an approval path opens cannot be, nor one that waiting requests still need: the reason is
 * said, and turning it off is offered.
 */
export function DeleteTask({
  task,
  busy,
  onClose,
  onTurnOff,
  onDeleted,
  onRefused,
}: {
  task: CompanyTask;
  /** It is being turned off. */
  busy: boolean;
  onClose: () => void;
  onTurnOff: () => void;
  onDeleted: () => void;
  /** The list this was decided on is old: it is read again. */
  onRefused: (failure: ApiFailure) => Promise<void>;
}) {
  const words = useCompanyTasksWords();
  const { t } = words;
  const client = useApiClient();
  const [deleting, setDeleting] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const name = words.name(task);
  const used = task.used_by.length > 0;
  const awaited = failure !== null && isAwaited(failure);
  const taken = failure !== null && isInUse(failure);

  async function remove(): Promise<boolean> {
    setFailure(null);
    setDeleting(true);
    const outcome = await callApi(() => companyTasksApi.remove(client, task));
    if (outcome.ok) {
      onDeleted();
      return false;
    }
    await onRefused(outcome.failure);
    setDeleting(false);
    setFailure(outcome.failure);
    return false;
  }

  if (used || awaited) {
    return (
      <FormDialog
        title={t('del.used_title', { name })}
        description={t(used ? 'del.used_text' : task.active ? 'del.waiting_text' : 'del.waiting_off_text')}
        saving={busy}
        failure={null}
        hasErrors={false}
        submitLabel={t('del.turn_off')}
        hideSubmit={!task.active}
        dismissLabel={t('close')}
        onClose={onClose}
        onSubmit={() => {
          onTurnOff();
          return false;
        }}
      >
        {taken ? <InlineMessage tone="warning">{t('del.in_use')}</InlineMessage> : null}
        {used ? (
          <div className="text-sm">
            <UsedIn uses={task.used_by} all />
          </div>
        ) : null}
      </FormDialog>
    );
  }
  return (
    <FormDialog
      title={t('del.title', { name })}
      description={t('del.text')}
      saving={deleting}
      failure={taken ? null : failure}
      hasErrors={false}
      submitLabel={t('del.confirm')}
      submitVariant="destructive"
      onClose={onClose}
      onSubmit={remove}
    />
  );
}
