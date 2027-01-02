import { PencilIcon, PlusIcon, Trash2Icon } from 'lucide-react';
import { useCallback, useRef, useState } from 'react';
import { ApiFailureState, LoadingState, SaveFailureMessage } from '@/components/states';
import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi, useApiLoad } from '@/lib/apiResult';
import { FormDialog, TableRegion, usePick } from '@/modules/approvals/approvalsUi';
import { useLeaveGuard } from '@/modules/people/drafts/useLeaveGuard';
import { cellClasses, headClasses } from '../../payGroups/peopleUi';
import { payrollApi } from '../../payrollApi';
import type { HourPolicy, HourPolicySaved } from '../../payrollTypes';
import { usePayrollTranslation } from '../../usePayrollTranslation';
import { SettingsCard } from '../SettingsHead';
import { HourExample } from './HourExample';
import { HourPolicyDrawer } from './HourPolicyDrawer';
import { type ReadHours, removePolicy } from './hourPolicy';

interface Said {
  text: string;
  moved?: HourPolicySaved['moved'];
}

/** The hour rate policies of the company (T-0285): how many hours a day has when an hour is priced, and for whom. Without a default the contract decides, which is the first row. */
export function HourPolicies() {
  const { t } = usePayrollTranslation();
  const pick = usePick();
  const client = useApiClient();
  const { state, reload, setData } = useApiLoad(() => payrollApi.hourPolicies(client), [client]);
  const [open, setOpen] = useState<{ policy: HourPolicy | null } | null>(null);
  const [deleting, setDeleting] = useState<HourPolicy | null>(null);
  const [said, setSaid] = useState<Said | null>(null);
  const [typed, setTyped] = useState(false);
  const saidRef = useRef<HTMLDivElement>(null);
  // Here and not in the drawer: the page is still there after the drawer closed, and tidies the history of the browser.
  const guard = useLeaveGuard(typed, '/admin/settings');
  const read = useCallback<ReadHours>(async () => {
    const now = await callApi(() => payrollApi.hourPolicies(client));
    if (now.ok) setData(now.data);
    return now.ok ? now.data.items : null;
  }, [client, setData]);

  const items = state.status === 'ready' ? state.data.items : [];
  const mayChange = state.status === 'ready' && state.data.may_change;
  const byDefault = items.find(({ is_default: isDefault }) => isDefault) ?? null;
  const nameOf = ({ name_ar: ar, name_en: en }: Pick<HourPolicy, 'name_ar' | 'name_en'>) => pick(ar, en ?? '') || ar;

  /** The change reached other policies too (their people, the default): they are read again. */
  async function done(next: Said) {
    setSaid(next);
    setOpen(null);
    setDeleting(null);
    requestAnimationFrame(() => saidRef.current?.focus());
    if (!(await read())) reload();
  }
  const start = (policy: HourPolicy | null) => {
    setSaid(null);
    setOpen({ policy });
  };

  return (
    <SettingsCard
      id="hour-policies"
      title={t('paySettings.hours.title')}
      about={t('paySettings.hours.about')}
      className="mb-7"
      action={
        mayChange ? (
          <Button type="button" variant="outline" className="max-md:h-11" aria-haspopup="dialog" onClick={() => start(null)}>
            <PlusIcon aria-hidden="true" />
            {t('paySettings.hours.add')}
          </Button>
        ) : null
      }
    >
      <div ref={saidRef} role="status" aria-live="polite" tabIndex={-1} className="outline-none empty:hidden">
        {said ? (
          <InlineMessage tone="success">
            <p>{said.text}</p>
            {said.moved && said.moved.length > 0 ? (
              <details className="mt-1">
                <summary className="cursor-pointer max-md:min-h-11">{t('paySettings.hours.moved', { n: said.moved.length })}</summary>
                <ul className="mt-1 max-h-48 list-disc overflow-y-auto ps-5">
                  {said.moved.map(({ employee, from }) => (
                    <li key={employee.id}>{t('paySettings.hours.movedFrom', { name: pick(employee.full_name_ar, employee.full_name_en), policy: nameOf(from) })}</li>
                  ))}
                </ul>
              </details>
            ) : null}
          </InlineMessage>
        ) : null}
      </div>
      {state.status === 'loading' ? (
        <LoadingState lines={3} />
      ) : state.status === 'failed' ? (
        <ApiFailureState failure={state.failure} onRetry={reload} headingLevel={3} />
      ) : (
        <>
          <HourExample />
          <TableRegion label={t('paySettings.hours.title')}>
            <table className="w-full text-sm">
              <caption className="sr-only">{t('paySettings.hours.title')}</caption>
              <thead className="bg-table-head">
                <tr>
                  {(['name', 'hours', 'people'] as const).map((key) => (
                    <th key={key} scope="col" className={headClasses}>{t(`paySettings.hours.${key}`)}</th>
                  ))}
                  {mayChange ? (
                    <th scope="col" className="md:w-24">
                      <span className="sr-only">{t('paySettings.hours.actions')}</span>
                    </th>
                  ) : null}
                </tr>
              </thead>
              <tbody>
                {byDefault ? null : (
                  <tr className="border-t border-border">
                    <th scope="row" className={`${cellClasses} py-3 text-start font-medium`}>
                      {t('paySettings.hours.contract')} <Badge tone="muted">{t('paySettings.hours.default')}</Badge>
                    </th>
                    <td className={cellClasses}>{t('paySettings.hours.contractHours')}</td>
                    <td className={cellClasses}>{t('paySettings.hours.everybodyElse')}</td>
                    {mayChange ? <td /> : null}
                  </tr>
                )}
                {items.map((policy) => (
                  <tr key={policy.id} className="border-t border-border">
                    <th scope="row" className={`${cellClasses} py-3 text-start font-medium wrap-anywhere`}>
                      {nameOf(policy)} {policy.is_default ? <Badge tone="muted">{t('paySettings.hours.default')}</Badge> : null}
                    </th>
                    <td className={`${cellClasses} tabular-nums`}>{policy.hours}</td>
                    <td className={`${cellClasses} tabular-nums`}>
                      {policy.member_count}
                      {policy.is_default ? <span className="block text-xs text-muted-foreground">{t('paySettings.hours.andEverybodyElse')}</span> : null}
                    </td>
                    {mayChange ? (
                      <td className="pe-2">
                        <div className="flex justify-end max-md:flex-col max-md:items-end">
                          <Button type="button" size="icon" variant="ghost" className="max-md:size-11" aria-haspopup="dialog" aria-label={t('paySettings.hours.editOf', { name: nameOf(policy) })} onClick={() => start(policy)}>
                            <PencilIcon aria-hidden="true" />
                          </Button>
                          {policy.is_default ? null : (
                            <Button
                              type="button"
                              size="icon"
                              variant="ghost"
                              className="max-md:size-11"
                              aria-haspopup="dialog"
                              aria-label={t('paySettings.hours.deleteOf', { name: nameOf(policy) })}
                              onClick={() => {
                                setSaid(null);
                                setDeleting(policy);
                              }}
                            >
                              <Trash2Icon aria-hidden="true" />
                            </Button>
                          )}
                        </div>
                      </td>
                    ) : null}
                  </tr>
                ))}
              </tbody>
            </table>
          </TableRegion>
          {mayChange && byDefault ? <p className="text-xs text-muted-foreground">{t('paySettings.hours.defaultStays')}</p> : null}
          <ul className="list-disc ps-5 text-xs text-muted-foreground">
            {(['overtime', 'lateness', 'formulas', 'wholeMonth', 'newPeople'] as const).map((key) => (
              <li key={key}>{t(`paySettings.hours.effect.${key}`)}</li>
            ))}
          </ul>
        </>
      )}
      {open ? (
        <HourPolicyDrawer
          policy={open.policy}
          policies={items}
          read={read}
          guard={guard}
          onTyped={setTyped}
          onClose={() => setOpen(null)}
          onSaved={(policy, moved) => void done({ text: t('paySettings.hours.saved', { name: nameOf(policy) }), moved: moved ?? undefined })}
        />
      ) : null}
      {deleting ? (
        <DeletePolicy
          policy={deleting}
          nameOf={nameOf}
          next={byDefault ? t('paySettings.hours.deleteToDefault', { policy: nameOf(byDefault) }) : t('paySettings.hours.deleteToContract')}
          read={read}
          onClose={() => setDeleting(null)}
          onDeleted={() => void done({ text: t('paySettings.hours.deleted', { name: nameOf(deleting) }) })}
        />
      ) : null}
    </SettingsCard>
  );
}

interface DeleteProps {
  policy: HourPolicy;
  nameOf: (policy: HourPolicy) => string;
  /** What holds for its people afterwards. */
  next: string;
  read: ReadHours;
  onClose: () => void;
  onDeleted: () => void;
}

function DeletePolicy({ policy: opened, nameOf, next, read, onClose, onDeleted }: DeleteProps) {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  /** As it stands now: read again when somebody else was faster. */
  const [policy, setPolicy] = useState(opened);
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const [notice, setNotice] = useState<string | null>(null);

  async function submit() {
    setSaving(true);
    setFailure(null);
    setNotice(null);
    const outcome = await removePolicy(client, policy, read);
    setSaving(false);
    if (outcome.kind === 'deleted') onDeleted();
    else if (outcome.kind === 'refused') setFailure(outcome.failure);
    else if (outcome.kind === 'stale') {
      setPolicy(outcome.policy);
      setNotice(t('paySettings.hours.deleteStale'));
    } else if (outcome.kind === 'isDefault') setNotice(t('paySettings.hours.defaultStays'));
    else setNotice(t(`paySettings.items.lost.${outcome.kind}`));
    return false;
  }

  return (
    <FormDialog
      title={t('paySettings.hours.deleteTitle', { name: nameOf(policy) })}
      description={policy.member_count > 0 ? `${t('paySettings.hours.count', { n: policy.member_count })}. ${next}` : t('paySettings.hours.nobody')}
      saving={saving}
      failure={null}
      hasErrors={false}
      onClose={onClose}
      onSubmit={submit}
      submitLabel={t('paySettings.hours.delete')}
      submitVariant="destructive"
    >
      {failure ? <SaveFailureMessage failure={failure} /> : null}
      {notice ? (
        <InlineMessage tone="warning" role="alert">
          {notice}
        </InlineMessage>
      ) : null}
      <p className="text-sm text-muted-foreground">{t('paySettings.hours.runs')}</p>
    </FormDialog>
  );
}
