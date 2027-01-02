import { CheckCheckIcon, DownloadIcon, UsersIcon } from 'lucide-react';
import { type ReactNode, useRef, useState } from 'react';
import { Link } from '@/app/router';
import { PageHeader } from '@/components/common/PageHeader';
import { ApiFailureState, EmptyState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { callApi, useApiLoad } from '@/lib/apiResult';
import { useDateFormatters } from '@/lib/date';
import { useIsWide } from '@/lib/useIsWide';
import { TableRegion, usePick } from '@/modules/approvals/approvalsUi';
import { useMonthLabel } from '@/modules/time/timeUi';
import { PAYROLL_PATHS } from '../../paths';
import { payrollApi } from '../../payrollApi';
import { Sar, moneyClasses, tdClasses, thClasses } from '../../payrollUi';
import { PaymentBadge } from '../paymentsUi';
import { PeopleTools } from './PeopleTools';
import { type Transfer, type TransferPerson, canDo, ownInFile, stepsOf } from './transfersModel';
import { TransferBadge, usePeopleFilter, usePersonName } from './transfersUi';
import { useTransfersTranslation } from './useTransfersTranslation';
import { useTransferSteps } from './useTransferSteps';

const linkClasses = 'text-primary underline-offset-4 hover:underline';

/** One transfer: what it is, whom it pays or paid, what was done with it, and what can be done now. */
export function TransferPage({ transferId }: { transferId: string }) {
  const { t } = useTransfersTranslation();
  const client = useApiClient();
  const monthLabel = useMonthLabel();
  const { state, reload, setData } = useApiLoad(() => payrollApi.transfer(client, transferId), [client, transferId]);
  const [done, setDone] = useState<string | null>(null);
  const doneRef = useRef<HTMLDivElement>(null);
  const reread = async () => {
    const fresh = await callApi(() => payrollApi.transfer(client, transferId));
    if (fresh.ok) setData(fresh.data);
  };
  const steps = useTransferSteps({
    onChanged: ({ transfer }, text) => {
      if (state.status === 'ready') setData({ ...state.data, transfer });
      setDone(text);
      // Where each salary is now is not in the answer.
      void reread();
      requestAnimationFrame(() => doneRef.current?.focus());
    },
    onReread: reread,
  });
  if (state.status === 'loading') return <LoadingState lines={8} />;
  if (state.status === 'failed') return <ApiFailureState failure={state.failure} onRetry={reload} />;
  const { transfer, people } = state.data;
  const title = t('transfers.one.title', { number: transfer.number });
  return (
    <>
      <PageHeader
        title={title}
        subtitle={`${t(`transfers.way.${transfer.way}`)} · ${monthLabel(transfer.month)}`}
        path={[{ label: t('runPage.path'), href: PAYROLL_PATHS.runs }, { label: t('transfers.log.title'), href: PAYROLL_PATHS.transfers() }, { label: title }]}
        actions={
          <>
            {canDo(transfer, 'PAY') ? (
              <Button type="button" className="max-md:h-11" onClick={() => steps.start('pay', transfer)}>
                <CheckCheckIcon aria-hidden="true" />
                {t('transfers.pay.open')}
              </Button>
            ) : null}
            {canDo(transfer, 'EXPORT') ? (
              <Button type="button" variant="outline" className="max-md:h-11" onClick={() => steps.start('file', transfer)}>
                <DownloadIcon aria-hidden="true" />
                {t('transfers.file')}
              </Button>
            ) : null}
            {steps.menu(transfer, { page: false })}
          </>
        }
      />
      <div ref={doneRef} tabIndex={-1} role="status" className="outline-none">
        {done ? <InlineMessage tone="success" className="mb-4">{done}</InlineMessage> : null}
      </div>
      {ownInFile(transfer) ? <InlineMessage tone="info" className="mb-4">{t('transfers.refused.OWN_SALARY_IN_FILE')}</InlineMessage> : null}
      <Facts transfer={transfer} />
      <People transfer={transfer} people={people} />
      <History transfer={transfer} />
      {steps.dialog}
    </>
  );
}

function Facts({ transfer }: { transfer: Transfer }) {
  const { t } = useTransfersTranslation();
  const pick = usePick();
  const dates = useDateFormatters();
  const facts: Array<{ key: string; value: ReactNode }> = [
    { key: 'state', value: <TransferBadge state={transfer.state} /> },
    { key: 'amount', value: <Sar halalas={transfer.amount} unit /> },
    { key: 'people', value: t('hs.count', { count: transfer.people }) },
    ...(transfer.paid_on ? [{ key: 'paidOn', value: dates.civil(transfer.paid_on) }] : []),
    ...(transfer.planned_on ? [{ key: 'plannedOn', value: dates.civil(transfer.planned_on) }] : []),
    { key: 'group', value: pick(transfer.pay_group_name_ar, transfer.pay_group_name_en ?? '') },
    { key: 'entity', value: pick(transfer.legal_entity_name_ar, transfer.legal_entity_name_en) },
    ...(transfer.reference ? [{ key: 'reference', value: <bdi dir="ltr">{transfer.reference}</bdi> }] : []),
    ...(transfer.reason ? [{ key: 'reason', value: transfer.reason }] : []),
    ...(transfer.cancel_reason ? [{ key: 'cancelReason', value: transfer.cancel_reason }] : []),
  ];
  return (
    <section aria-labelledby="transfer-facts" className="mb-6 rounded-card border border-border bg-card p-5 text-sm">
      <h2 id="transfer-facts" className="sr-only">{t('transfers.one.facts')}</h2>
      <dl className="grid gap-4 sm:grid-cols-2 lg:grid-cols-4">
        {facts.map(({ key, value }) => (
          <div key={key} className="min-w-0">
            <dt className="text-muted-foreground">{t(`transfers.fact.${key}`)}</dt>
            <dd className="font-medium break-words">{value}</dd>
          </div>
        ))}
      </dl>
      <p className="mt-4 flex flex-wrap gap-x-4 gap-y-1">
        <Link href={PAYROLL_PATHS.payments(transfer.run_id)} className={linkClasses}>{t('transfers.one.toRun')}</Link>
        {transfer.recorded_singly ? <span className="text-muted-foreground">{t('transfers.one.singly')}</span> : null}
      </p>
    </section>
  );
}

function People({ transfer, people }: { transfer: Transfer; people: readonly TransferPerson[] }) {
  const { t } = useTransfersTranslation();
  const wide = useIsWide();
  const monthLabel = useMonthLabel();
  const dates = useDateFormatters();
  const nameOf = usePersonName();
  const list = usePeopleFilter(people);
  const place = (person: TransferPerson) =>
    person.left ? (
      <span className="text-muted-foreground">
        {t(`transfers.left.${person.left}`)}
        {person.left_at ? <span className="block text-xs">{dates.instant(person.left_at)}</span> : null}
      </span>
    ) : person.status ? (
      <PaymentBadge status={person.status} />
    ) : null;
  const who = (person: TransferPerson) => (
    <>
      <Link href={PAYROLL_PATHS.payslip(person.run_id, person.employee.employee_id)} className={`${linkClasses} font-medium`}>{nameOf(person)}</Link>
      <span className="block text-xs font-normal text-muted-foreground">
        <bdi dir="ltr" className="font-mono">{person.employee.employee_code}</bdi>
        {person.month === transfer.month ? null : ` · ${t('payments.earlier.line', { month: monthLabel(person.month) })}`}
      </span>
    </>
  );
  return (
    <section className="mb-6">
      <h2 className="mb-3 text-lg font-semibold">{t('transfers.one.people')}</h2>
      <PeopleTools list={list} />
      {list.shown.length === 0 ? (
        <EmptyState icon={UsersIcon} title={t('table.emptyTitle')} description={t('table.empty')} />
      ) : wide ? (
        <TableRegion label={t('transfers.one.people')}>
          <table className="w-full text-sm">
            <caption className="sr-only">{t('transfers.one.people')}</caption>
            <thead className="bg-muted text-muted-foreground">
              <tr>
                <th scope="col" className={thClasses}>{t('col.employee')}</th>
                <th scope="col" className={thClasses}>{t('facts.department')}</th>
                <th scope="col" className={thClasses}>{t('payments.statusLabel')}</th>
                <th scope="col" className={moneyClasses}>{t('col.net')}</th>
              </tr>
            </thead>
            <tbody>
              {list.shown.map((person) => (
                <tr key={person.payslip_id} className="border-t border-border">
                  <th scope="row" className={thClasses}>{who(person)}</th>
                  <td className={tdClasses}>{list.fact(person, 'department') ?? '—'}</td>
                  <td className={tdClasses}>{place(person)}</td>
                  <td className={`${moneyClasses} font-semibold`}><Sar halalas={person.amount} /></td>
                </tr>
              ))}
            </tbody>
          </table>
        </TableRegion>
      ) : (
        <ul aria-label={t('transfers.one.people')} className="flex flex-col gap-3">
          {list.shown.map((person) => (
            <li key={person.payslip_id} className="flex flex-wrap items-start justify-between gap-2 rounded-card border border-border bg-card p-3 text-sm">
              <div className="min-w-0">{who(person)}</div>
              <span className="text-base font-semibold"><Sar halalas={person.amount} unit /></span>
              <div className="basis-full">{place(person)}</div>
            </li>
          ))}
        </ul>
      )}
    </section>
  );
}

function History({ transfer }: { transfer: Transfer }) {
  const { t } = useTransfersTranslation();
  const dates = useDateFormatters();
  const nameOf = usePersonName();
  return (
    <section aria-labelledby="transfer-history" className="rounded-card border border-border bg-card p-5 text-sm">
      <h2 id="transfer-history" className="mb-3 text-base font-semibold">{t('transfers.one.history')}</h2>
      <ol className="flex flex-col gap-3">
        {stepsOf(transfer).map(({ kind, at, by }) => (
          <li key={kind}>
            <span className="font-medium">{t(`transfers.history.${kind}`)}</span>
            <span className="block text-muted-foreground">{[dates.instant(at), kind === 'EXPORTED' ? null : by ? nameOf({ employee: by }) : t('payments.someone')].filter(Boolean).join(' · ')}</span>
          </li>
        ))}
      </ol>
    </section>
  );
}
