import { useState } from 'react';
import { Link } from '@/app/router';
import { useApiClient } from '@/lib/api';
import { FormDialog } from '@/modules/approvals/approvalsUi';
import { useMonthLabel } from '@/modules/time/timeUi';
import { BasisFields } from '../../NameBasis';
import { PAYROLL_PATHS } from '../../paths';
import { usePayrollTranslation } from '../../usePayrollTranslation';
import { changeItem, removeItem } from './itemChanges';
import { useItemName } from './itemName';
import { Alert, useTrouble } from './itemTrouble';
import { type DialogProps, type FormProps, REFUSED, useItemForm } from './useItemForm';

// The questions of a pay item (T-0280 S2): on / off and delete, and the form of an addition or a deduction.

/** The form of a new addition or deduction (`item` = null) and of one that is there. It asks for what the server keeps, and nothing else. */
export function ItemFormDialog({ item: opened, ...props }: FormProps) {
  const { t } = usePayrollTranslation();
  const nameOf = useItemName();
  /** The state the change starts from: read again when somebody else was faster. */
  const [item, setItem] = useState(opened);
  const { kind, onClose } = props;
  const form = useItemForm({ ...props, item, setItem });
  const { values, change, error, trouble, fields } = form;
  return (
    <FormDialog
      title={item ? t('paySettings.items.form.edit', { name: nameOf(item) }) : t(`paySettings.items.form.add.${kind}`)}
      saving={form.saving}
      failure={trouble.failure}
      hasErrors={form.hasErrors}
      onClose={onClose}
      onSubmit={form.submit}
      submitLabel={t(`paySettings.items.form.${item ? 'save' : 'addAction'}`)}
      stickyActions
    >
      {trouble.message}
      {form.named ? (
        <>
          {fields.arabicName}
          {fields.taking}
          {fields.englishName}
        </>
      ) : (
        <p className="text-sm text-muted-foreground">{t('paySettings.items.form.readyName')}</p>
      )}
      {fields.description}
      {form.withBasis ? <BasisFields required={form.basisNeeded} values={values} basisError={error('basis')} error={error('note')} onChange={({ basis, note }) => change({ basis, note })} /> : null}
      {item && form.named ? <p className="text-sm text-muted-foreground">{t('paySettings.items.form.renameEffect')}</p> : null}
      {!item ? <p className="text-sm text-muted-foreground">{t(`paySettings.items.form.next.${kind}`)}</p> : null}
    </FormDialog>
  );
}

/** Off or on, asked first: what the server does then, or which runs stand in the way. */
export function ItemSwitchDialog({ item: opened, items, stop, read, onClose, onSaved, onGone }: DialogProps & { stop: boolean }) {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const monthLabel = useMonthLabel();
  const nameOf = useItemName();
  const [item, setItem] = useState(opened);
  const [saving, setSaving] = useState(false);
  /** The months a refusal named, when the list could not be read after it. */
  const [months, setMonths] = useState<readonly string[]>([]);
  const trouble = useTrouble(REFUSED, items);
  const allowance = item.kind === 'ALLOWANCE';
  const blocked = stop && (item.open_runs.length > 0 || months.length > 0);
  const name = nameOf(item);

  async function look() {
    const now = await read();
    const found = now?.find(({ code }) => code === item.code);
    if (now && (!found || found.joined_into)) onGone(Boolean(found));
    else if (found) {
      setMonths([]);
      setItem(found);
      if (found.open_runs.length === 0) trouble.setNotice(t('paySettings.items.switch.free'));
    }
    return now !== null;
  }

  async function submit() {
    trouble.clear();
    setSaving(true);
    if (blocked) {
      if (!(await look())) trouble.setNotice(t('paySettings.items.lost.noList'));
      setSaving(false);
      return false;
    }
    const outcome = await changeItem(client, item, { stopped: stop }, read);
    if (outcome.kind === 'refused' && outcome.failure.details.some(({ code }) => code === 'IN_OPEN_RUN')) {
      const named = [...new Set(outcome.failure.details.filter(({ field }) => field.startsWith('open_run:')).map(({ code }) => code))];
      setMonths(named);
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

  const effects = !stop
    ? [t(allowance ? 'paySettings.items.switch.onAllowance' : 'paySettings.items.switch.onName'), t('paySettings.items.switch.onKeeps')]
    : allowance
      ? [
          t('paySettings.items.switch.offAllowance'),
          item.employee_count ? t('paySettings.items.switch.keepsAllowance', { n: item.employee_count }) : t('paySettings.items.switch.nobody'),
          t('paySettings.items.switch.again'),
        ]
      : [t('paySettings.items.switch.offName'), ...(item.use_count > 0 ? [t('paySettings.items.switch.keepsName', { n: item.use_count })] : []), t('paySettings.items.switch.again')];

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
          <p>{t('paySettings.items.refused.inOpenRun')}</p>
          <ul className="my-1.5 flex list-disc flex-col gap-1 ps-5">
            {item.open_runs.length > 0
              ? item.open_runs.map((run) => (
                  <li key={run.run_id}>
                    <Link href={PAYROLL_PATHS.run(run.run_id)} className="underline underline-offset-4 hover:no-underline">
                      {monthLabel(run.month)}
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

/** The question before an item goes for good. */
export function ItemDeleteDialog({ item: opened, items, read, onClose, onSaved, onGone }: DialogProps) {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const nameOf = useItemName();
  const [item, setItem] = useState(opened);
  const [saving, setSaving] = useState(false);
  const trouble = useTrouble(REFUSED, items);
  const used = item.use_count > 0;

  async function submit() {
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
      trouble.setFailure(outcome.failure);
      void read();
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
      submitLabel={t('paySettings.items.delete.action')}
      submitVariant="destructive"
      hideSubmit={used}
    >
      {used ? <Alert>{t('paySettings.items.refused.used')}</Alert> : <p className="text-sm">{t(item.kind === 'ALLOWANCE' ? 'paySettings.items.delete.aboutAllowance' : 'paySettings.items.delete.aboutName')}</p>}
      {trouble.message}
    </FormDialog>
  );
}
