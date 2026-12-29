import { useState } from 'react';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi } from '@/lib/apiResult';
import { FormDialog } from '@/modules/approvals/approvalsUi';
import { useMonthLabel } from '@/modules/time/timeUi';
import { usePayrollTranslation } from '../usePayrollTranslation';
import { useGroupForm } from './groupForm';
import { payGroupsApi } from './payGroupsApi';
import { type PayGroup, turnOffRefusal } from './payGroupsModel';
import { useGroupName } from './PayGroupUi';

/** Another name for a group. */
export function RenameGroupDialog({ group, onClose, onSaved }: { group: PayGroup; onClose: () => void; onSaved: (after: PayGroup) => void }) {
  const { t } = usePayrollTranslation();
  const groupName = useGroupName();
  const { fields, ...form } = useGroupForm({ group, entities: [], defaultEntity: group.legal_entity_id, onUnchanged: onClose, onSaved });
  return (
    <FormDialog
      title={t('groups.form.renameTitle', { name: groupName(group) })}
      description={t('groups.form.renameHint')}
      saving={form.saving}
      failure={form.failure}
      hasErrors={form.hasErrors}
      onClose={onClose}
      onSubmit={form.submit}
      submitLabel={t('groups.form.save')}
    >
      {fields}
    </FormDialog>
  );
}

/** Turning a group off or on again, said before it is done; a refusal names what stands in the way. */
export function SwitchGroupDialog({ group, onClose, onSaved }: { group: PayGroup; onClose: () => void; onSaved: (after: PayGroup) => void }) {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const groupName = useGroupName();
  const monthLabel = useMonthLabel();
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const turnOff = group.active;
  const refusal = turnOffRefusal(failure);

  async function submit() {
    setSaving(true);
    setFailure(null);
    const outcome = await callApi(() => payGroupsApi.update(client, group.id, { active: !turnOff }));
    if (outcome.ok) onSaved(outcome.data);
    else {
      setSaving(false);
      setFailure(outcome.failure);
    }
    return false;
  }

  return (
    <FormDialog
      title={t(turnOff ? 'groups.switch.offTitle' : 'groups.switch.onTitle', { name: groupName(group) })}
      saving={saving}
      // A refusal the screen knows has its own sentence below.
      failure={refusal ? null : failure}
      hasErrors={false}
      onClose={onClose}
      onSubmit={submit}
      submitLabel={t(turnOff ? 'groups.switch.confirmOff' : 'groups.switch.confirmOn')}
      submitVariant={turnOff ? 'destructive' : 'default'}
      dismissLabel={turnOff ? t('groups.switch.keep') : undefined}
    >
      {refusal ? (
        <InlineMessage tone="danger" role="alert">
          {refusal.code === 'GROUP_HAS_UNRUN_MONTHS'
            ? refusal.month
              ? t('groups.refused.GROUP_HAS_UNRUN_MONTHS', { month: monthLabel(refusal.month) })
              : t('groups.refused.unrunNoMonth')
            : t(`groups.refused.${refusal.code}`)}
        </InlineMessage>
      ) : null}
      <p className="text-sm">{t(turnOff ? 'groups.switch.offAbout' : 'groups.switch.onAbout')}</p>
      {turnOff ? <p className="text-sm text-muted-foreground">{t('groups.switch.offNeeds')}</p> : null}
    </FormDialog>
  );
}
