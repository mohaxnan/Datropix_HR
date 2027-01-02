import { useState } from 'react';
import { Link } from '@/app/router';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { FormDialog } from '@/modules/approvals/approvalsUi';
import type { AttendanceItem } from '../../payrollTypes';
import { usePayrollTranslation } from '../../usePayrollTranslation';
import { changeAttendanceItem, statedOf } from './attendanceItemChanges';
import { Alert, useTrouble } from './itemTrouble';
import { useAtOnce } from './useAtOnce';

/** Turns a deduction on or off for one pay group, or absence for the company. What it is priced from stays. */
export function AttendanceSwitchDialog({ item: opened, atOnce, name, effects, formHref, onClose, onSaved, onGone }: { item: AttendanceItem; /** Without the question. */ atOnce: boolean; name: string; effects: readonly string[]; /** The form of the deduction, where its base is written. */ formHref: string; onClose: () => void; onSaved: (item: AttendanceItem) => void; /** The pay group is not there any more. */ onGone: () => void }) {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const [item, setItem] = useState(opened);
  const [saving, setSaving] = useState(false);
  const [doubt, setDoubt] = useState(false);
  /** The server no longer takes the stored base, and nothing of it can be changed here. */
  const [badBase, setBadBase] = useState(false);
  const trouble = useTrouble({});
  const on = !opened.enabled;

  async function submit() {
    trouble.clear();
    setBadBase(false);
    setSaving(true);
    const outcome = await changeAttendanceItem(client, item, { base: statedOf(item).base, enabled: on }, doubt);
    setSaving(false);
    setDoubt(outcome.kind === 'unknown');
    if (outcome.kind === 'saved') onSaved(outcome.item);
    else if (outcome.kind === 'gone') onGone();
    else if (outcome.kind === 'stale' || outcome.kind === 'closed') {
      setItem(outcome.item);
      trouble.setNotice(t('paySettings.items.refused.stale'));
    } else if (outcome.kind === 'refused') trouble.setFailure(outcome.failure);
    else if (outcome.kind === 'problems') setBadBase(true);
    else trouble.lost(outcome.kind);
    return false;
  }

  const hidden = useAtOnce(atOnce, submit);
  if (hidden) return null;

  return (
    <FormDialog
      title={t(on ? 'paySettings.items.turn.on' : 'paySettings.items.turn.off', { name })}
      saving={saving}
      failure={trouble.failure}
      hasErrors={false}
      onClose={onClose}
      onSubmit={submit}
      submitLabel={t(on ? 'paySettings.items.turn.onAction' : 'paySettings.items.turn.offAction')}
    >
      {on ? <InlineMessage tone="warning">{t('paySettings.items.turn.check')}</InlineMessage> : null}
      <ul className="flex list-disc flex-col gap-1.5 ps-5 text-sm">
        {effects.map((effect) => (
          <li key={effect}>{effect}</li>
        ))}
      </ul>
      {trouble.message}
      {badBase ? (
        <Alert tone="danger">
          <p>{t('paySettings.items.amount.badBase')}</p>
          <Link href={formHref} className="inline-flex items-center underline underline-offset-4 hover:no-underline max-md:min-h-11">
            {t('paySettings.items.amount.openForm', { name })}
          </Link>
        </Alert>
      ) : null}
    </FormDialog>
  );
}
