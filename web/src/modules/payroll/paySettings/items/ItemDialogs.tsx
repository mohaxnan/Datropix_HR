import { useState } from 'react';
import { Link } from '@/app/router';
import { useApiClient } from '@/lib/api';
import type { ApiFailure } from '@/lib/apiResult';
import { FormDialog, usePick } from '@/modules/approvals/approvalsUi';
import { useMonthLabel } from '@/modules/time/timeUi';
import { PAYROLL_PATHS } from '../../paths';
import type { PayItem } from '../../payrollTypes';
import { usePayrollTranslation } from '../../usePayrollTranslation';
import { changeItem, removeItem } from './itemChanges';
import { useItemName } from './itemName';
import { Alert, BUSINESS_TRIP, countIn, useTrouble } from './itemTrouble';
import { type DialogProps, REFUSED } from './useItemForm';
import { useAtOnce } from './useAtOnce';

// The questions of a pay item (T-0280 S2): on / off and delete.

/** Off or on: what the server does then, or which runs stand in the way. `atOnce`: without the question. */
export function ItemSwitchDialog({ item: opened, items, stop, atOnce, read, onClose, onSaved, onGone }: DialogProps & { stop: boolean; atOnce: boolean }) {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const monthLabel = useMonthLabel();
  const nameOf = useItemName();
  const pick = usePick();
  const [item, setItem] = useState(opened);
  const [saving, setSaving] = useState(false);
  /** The months a refusal named, when the list could not be read after it. */
  const [months, setMonths] = useState<readonly string[]>([]);
  /** The runs the last refusal named. Those of a pay group with a switch of its own do not stand in the way of the company. */
  const [inWay, setInWay] = useState<readonly string[]>([]);
  const trouble = useTrouble(REFUSED, items);
  const allowance = item.kind === 'ALLOWANCE';
  const blocked = stop && (item.open_runs.length > 0 || months.length > 0);
  const name = nameOf(item);

  async function look(quiet = false) {
    const now = await read();
    const found = now?.find(({ code }) => code === item.code);
    if (now && (!found || found.joined_into)) onGone(Boolean(found));
    else if (found) {
      setMonths([]);
      setItem(found);
      if (found.open_runs.length === 0 && !quiet) trouble.setNotice(t('paySettings.items.switch.free'));
    }
    return now && { found };
  }

  async function submit() {
    trouble.clear();
    setSaving(true);
    let sent = item;
    if (blocked) {
      const seen = await look(!allowance);
      if (!seen) trouble.setNotice(t('paySettings.items.lost.noList'));
      // The list does not say which pay groups have a switch of their own, so the server is asked whether the runs that are left stand in the way.
      if (!seen?.found || seen.found.joined_into || allowance) {
        setSaving(false);
        return false;
      }
      sent = seen.found;
    }
    const outcome = await changeItem(client, sent, { stopped: stop }, read);
    if (outcome.kind === 'refused' && outcome.failure.details.some(({ code }) => code === 'IN_OPEN_RUN')) {
      const named = [...new Set(outcome.failure.details.filter(({ field }) => field.startsWith('open_run:')).map(({ code }) => code))];
      setMonths(named);
      setInWay(outcome.failure.details.flatMap(({ field }) => (field.startsWith('open_run:') ? [field.slice('open_run:'.length)] : [])));
      const seen = await look();
      setSaving(false);
      if (!seen && named.length === 0) trouble.setFailure(outcome.failure);
      return false;
    }
    setSaving(false);
    if (outcome.kind === 'saved') onSaved(outcome.item);
    else if (outcome.kind === 'gone') onGone(outcome.joined);
    else if (outcome.kind === 'stale') {
      setItem(outcome.item);
      trouble.setNotice(t('paySettings.items.refused.stale'));
    } else if (outcome.kind === 'refused') trouble.setFailure(outcome.failure);
    else if (outcome.kind !== 'differs') trouble.lost(outcome.kind);
    return false;
  }

  const hidden = useAtOnce(atOnce, submit);
  if (hidden) return null;

  const everyone = allowance ? [] : [t('paySettings.items.turn.everyone')];
  /** Only the server knows whether the runs of the list stand in the way of a name: a pay group may have a switch of its own. */
  const refused = allowance || inWay.length > 0 || months.length > 0;
  const effects = !stop
    ? [t(allowance ? 'paySettings.items.switch.onAllowance' : 'paySettings.items.switch.onName'), t('paySettings.items.switch.onKeeps'), ...everyone]
    : allowance
      ? [
          t('paySettings.items.switch.offAllowance'),
          // Who has housing stands in the contracts: the list does not know it, the server says it when it refuses.
          ...(item.employee_count ? [t('paySettings.items.switch.keepsAllowance', { n: item.employee_count })] : item.employee_count === 0 ? [t('paySettings.items.switch.nobody')] : []),
          t('paySettings.items.switch.again'),
        ]
      : [t('paySettings.items.switch.offName'), ...(item.code === BUSINESS_TRIP ? [t('paySettings.items.switch.offTrips')] : []), ...everyone, ...(item.use_count > 0 ? [t('paySettings.items.switch.keepsName', { n: item.use_count })] : []), t('paySettings.items.switch.again')];

  return (
    <FormDialog
      title={t(stop ? 'paySettings.items.turn.off' : 'paySettings.items.turn.on', { name })}
      saving={saving}
      savingLabel={blocked ? t('paySettings.items.switch.checking') : undefined}
      failure={trouble.failure}
      hasErrors={false}
      onClose={onClose}
      onSubmit={submit}
      submitLabel={t(blocked ? 'paySettings.items.switch.checkAgain' : stop ? 'paySettings.items.turn.offAction' : 'paySettings.items.turn.onAction')}
    >
      {blocked ? (
        <Alert>
          <p>{t(refused ? 'paySettings.items.refused.inOpenRun' : 'paySettings.items.switch.haveAmounts')}</p>
          <ul className="my-1.5 flex list-disc flex-col gap-1 ps-5">
            {item.open_runs.length > 0
              ? item.open_runs.filter(({ run_id }) => inWay.length === 0 || inWay.includes(run_id)).map((run) => (
                  <li key={run.run_id}>
                    <Link href={PAYROLL_PATHS.run(run.run_id)} className="underline underline-offset-4 hover:no-underline">
                      {monthLabel(run.month)}
                      {run.pay_group_name_ar ? ` · ${pick(run.pay_group_name_ar, run.pay_group_name_en ?? '')}` : null}
                    </Link>{' '}
                    {t('paySettings.items.switch.people', { n: run.employee_count })}
                  </li>
                ))
              : months.map((month) => <li key={month}>{monthLabel(month)}</li>)}
          </ul>
          <p>{t(allowance ? 'paySettings.items.switch.freeAllowance' : 'paySettings.items.switch.freeName')}</p>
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

/** The question before an item goes: for good, or off the list for a ready one. One that is used stays: who has it, and the way to turn it off. */
export function ItemDeleteDialog({ item: opened, items, read, onClose, onSaved, onGone, onInstead }: DialogProps & { onInstead: (item: PayItem) => void }) {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const nameOf = useItemName();
  const [item, setItem] = useState(opened);
  const [saving, setSaving] = useState(false);
  /** What the server said of its use. */
  const [refusal, setRefusal] = useState<ApiFailure | null>(null);
  const trouble = useTrouble(REFUSED, items);
  const locked = item.switch_lock ?? null;
  const used = refusal !== null || item.use_count > 0;
  const people = refusal ? countIn(refusal, 'employee_count') : (item.employee_count ?? 0);
  const runs = refusal ? countIn(refusal, 'run_count') : 0;
  /** The list knows how often an addition or a deduction was entered; the server how many people and runs that is. */
  const entries = refusal || item.kind === 'ALLOWANCE' ? 0 : item.use_count;
  const counts = [people > 0 && t('paySettings.items.delete.people', { n: people }), runs > 0 && t('paySettings.items.delete.runs', { n: runs }), entries > 0 && t('paySettings.items.delete.entries', { n: entries })].filter(Boolean);
  /** What turning it off leaves as it is: the same words as beside the switch. */
  const kept = item.kind !== 'ALLOWANCE' ? item.use_count > 0 && t('paySettings.items.switch.keepsName', { n: item.use_count }) : (item.employee_count ?? 0) > 0 && t('paySettings.items.switch.keepsAllowance', { n: item.employee_count });
  const instead = used && !locked && (refusal ? refusal.details.some(({ field, code }) => field === 'instead' && code === 'SWITCH_OFF') : item.stopped_at === null);

  async function submit() {
    if (used) {
      if (instead) onInstead(item);
      return false;
    }
    trouble.clear();
    setSaving(true);
    const outcome = await removeItem(client, item, read);
    setSaving(false);
    if (outcome.kind === 'saved') onSaved(item);
    else if (outcome.kind === 'gone') onGone(outcome.joined);
    else if (outcome.kind === 'stale') {
      setItem(outcome.item);
      if (outcome.item.use_count === 0) trouble.setNotice(t('paySettings.items.refused.stale'));
    } else if (outcome.kind === 'refused') {
      if (outcome.failure.details.some(({ code }) => code === 'ITEM_USED')) setRefusal(outcome.failure);
      else trouble.setFailure(outcome.failure);
      void read().then((now) => setItem((before) => now?.find(({ code }) => code === before.code) ?? before));
    } else if (outcome.kind !== 'differs') trouble.lost(outcome.kind);
    return false;
  }

  return (
    <FormDialog
      title={t('paySettings.items.delete.title', { name: nameOf(item) })}
      saving={saving}
      failure={trouble.failure}
      hasErrors={false}
      onClose={onClose}
      onSubmit={submit}
      submitLabel={t(used ? 'paySettings.items.delete.instead' : 'paySettings.items.delete.action')}
      submitVariant={used ? 'default' : 'destructive'}
      hideSubmit={locked !== null || (used && !instead)}
    >
      {locked ? (
        <Alert>{t(`paySettings.items.lock.${locked}`)}</Alert>
      ) : used ? (
        <Alert>
          {/* Without a number the sentence says what else counts as use. */}
          <p>{t(`paySettings.items.${counts.length > 0 ? 'delete' : 'refused'}.${item.stopped_at ? 'usedOff' : 'used'}`)}</p>
          {counts.map((count) => (
            <p key={String(count)}>{count}</p>
          ))}
        </Alert>
      ) : (
        <p className="text-sm">{t(item.source === 'READY' ? 'paySettings.items.delete.aboutReady' : item.kind === 'ALLOWANCE' ? 'paySettings.items.delete.aboutAllowance' : 'paySettings.items.delete.aboutName')}</p>
      )}
      {instead && kept ? <p className="text-sm">{kept}</p> : null}
      {trouble.message}
    </FormDialog>
  );
}
