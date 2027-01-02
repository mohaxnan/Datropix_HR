import { useState } from 'react';
import { Link } from '@/app/router';
import { useApiClient } from '@/lib/api';
import { FormDialog } from '@/modules/approvals/approvalsUi';
import { useMonthLabel } from '@/modules/time/timeUi';
import { PAYROLL_PATHS } from '../../paths';
import type { PayItem, PayItemSetting } from '../../payrollTypes';
import { usePayrollTranslation } from '../../usePayrollTranslation';
import { type GroupState, type GroupSwitch, changeGroupSwitch } from './groupSwitch';
import { Alert, offRequests, useTrouble } from './itemTrouble';
import { useAtOnce } from './useAtOnce';
import { REFUSED } from './useItemForm';

/** Turns an addition or a deduction on or off for one pay group, or follows the company again (`to` null). */
export function GroupSwitchDialog({ item: listed, atOnce, read, state: opened, to, name, group, onClose, onSaved, onGone }: { item: PayItem; /** Without the question. */ atOnce: boolean; /** The list of the company, read again. */ read: () => Promise<readonly PayItem[] | null>; /** How it stands in the list. */ state: GroupState; to: GroupSwitch; name: string; group: { id: string; name: string }; onClose: () => void; onSaved: (setting: PayItemSetting) => void; onGone: () => void }) {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const monthLabel = useMonthLabel();
  const [item, setItem] = useState(listed);
  const [state, setState] = useState(opened);
  const [saving, setSaving] = useState(false);
  const [runs, setRuns] = useState<ReadonlyArray<{ id: string; month: string }> | null>(null);
  const trouble = useTrouble({ SWITCH_LOCKED: REFUSED.SWITCH_LOCKED!, IN_OPEN_TRIPS: REFUSED.IN_OPEN_TRIPS!, IN_OPEN_TICKETS: REFUSED.IN_OPEN_TICKETS! });
  const company = item.stopped_at === null;
  const on = to ?? company;

  async function submit() {
    trouble.clear();
    setRuns(null);
    setSaving(true);
    const outcome = await changeGroupSwitch(client, item, group.id, state, to);
    if (outcome.kind !== 'stale') setSaving(false);
    if (outcome.kind === 'saved') onSaved(outcome.setting);
    else if (outcome.kind === 'gone') onGone();
    else if (outcome.kind === 'inRuns') setRuns(outcome.runs);
    else if (outcome.kind === 'stale') {
      setState(outcome.setting);
      // The company's switch may be what changed: the question names its state.
      const now = await read();
      setItem((before) => now?.find(({ code }) => code === before.code) ?? before);
      setSaving(false);
      trouble.setNotice(t('paySettings.items.refused.stale'));
    } else if (outcome.kind === 'refused') trouble.setFailure(outcome.failure);
    else trouble.lost(outcome.kind);
    return false;
  }

  const hidden = useAtOnce(atOnce, submit);
  if (hidden) return null;

  const effects = [
    to === null ? t(company ? 'paySettings.items.turn.asCompanyOn' : 'paySettings.items.turn.asCompanyOff', { group: group.name }) : t('paySettings.items.turn.onlyGroup', { group: group.name }),
    t(on ? 'paySettings.items.groupSwitch.on' : 'paySettings.items.groupSwitch.off'),
    ...(on ? [] : offRequests(item.code).map((key) => t(key))),
    t(on ? 'paySettings.items.switch.onKeeps' : 'paySettings.items.groupSwitch.keeps'),
  ];
  return (
    <FormDialog
      title={to === null ? t('paySettings.items.groupSwitch.followTitle', { name }) : t(to ? 'paySettings.items.turn.on' : 'paySettings.items.turn.off', { name })}
      saving={saving}
      failure={trouble.failure}
      hasErrors={false}
      onClose={onClose}
      onSubmit={submit}
      submitLabel={t(runs ? 'paySettings.items.switch.checkAgain' : to === null ? 'paySettings.items.groupSwitch.follow' : to ? 'paySettings.items.turn.onAction' : 'paySettings.items.turn.offAction')}
    >
      {runs ? (
        <Alert>
          <p>{t('paySettings.items.refused.inOpenRun')}</p>
          <ul className="my-1.5 flex list-disc flex-col gap-1 ps-5">
            {runs.map(({ id, month }) => (
              <li key={id}>
                <Link href={PAYROLL_PATHS.run(id)} className="underline underline-offset-4 hover:no-underline">
                  {monthLabel(month)}
                </Link>
              </li>
            ))}
          </ul>
          <p>{t('paySettings.items.groupSwitch.free')}</p>
        </Alert>
      ) : null}
      <ul className="flex list-disc flex-col gap-1.5 ps-5 text-sm">
        {effects.map((effect) => (
          <li key={effect}>{effect}</li>
        ))}
      </ul>
      {trouble.message}
    </FormDialog>
  );
}
