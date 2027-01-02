import { HandCoinsIcon } from 'lucide-react';
import { useRef, useState } from 'react';
import { Link } from '@/app/router';
import { PageHeader } from '@/components/common/PageHeader';
import { ApiFailureState, EmptyState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Field, InlineMessage, Input, Select } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { callApi, useApiLoad } from '@/lib/apiResult';
import { useIsWide } from '@/lib/useIsWide';
import { cn } from '@/lib/utils';
import { FilterTabs, TableRegion } from '@/modules/approvals/approvalsUi';
import { useMonthLabel } from '@/modules/time/timeUi';
import { useRunRights, WhileInView } from '../groupRights';
import { useRunOwner } from '../payGroups/PayGroupUi';
import { PAYROLL_PATHS } from '../paths';
import { payrollApi } from '../payrollApi';
import type { PayrollRun } from '../payrollTypes';
import { moneyClasses, Sar, tdClasses, thClasses, useLegalEntities } from '../payrollUi';
import { PickBox } from '../RunSelection';
import { usePayrollTranslation } from '../usePayrollTranslation';
import { RecordByHandDialog, TakeBackDialog } from './OutsidePaymentDialogs';
import { OUTSIDE_TABS, type OutsidePaymentItem, type OutsidePayments, type OutsideTab, inOutsideTab, keyOfItem, mayOn, notPaidOf, stateOfItem, sumOfItems } from './outsidePaymentsModel';
import { ByHandBadge, ByHandFacts, useItemNames } from './outsidePaymentsUi';

const linkClasses = 'text-primary underline-offset-4 hover:underline';
type Step = 'record' | 'back';

/** `/payroll/runs/<run>/outside-payments`: what a locked run leaves to be paid by hand, and which of it was paid (T-0280 S3m-4). */
export function OutsidePaymentsPage({ runId }: { runId: string }) {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const monthLabel = useMonthLabel();
  const ownerOf = useRunOwner(useLegalEntities());
  const run = useApiLoad(() => payrollApi.getRun(client, runId), [client, runId]);
  if (run.state.status === 'loading') return <LoadingState lines={8} />;
  if (run.state.status === 'failed') return <ApiFailureState failure={run.state.failure} onRetry={run.reload} />;
  const current = run.state.data;
  return (
    <WhileInView payGroupId={current.pay_group_id}>
      <PageHeader title={t('byHand.title', { month: monthLabel(current.month) })} subtitle={ownerOf(current)} />
      <p className="mb-4 flex flex-wrap gap-x-6 gap-y-1 text-sm">
        <Link href={PAYROLL_PATHS.run(runId)} className={cn(linkClasses, 'max-md:py-3')}>
          {t('hs.openRun')}
        </Link>
        {current.status === 'LOCKED' ? (
          <Link href={PAYROLL_PATHS.payments(runId)} className={cn(linkClasses, 'max-md:py-3')}>
            {t('byHand.toSalaries')}
          </Link>
        ) : null}
      </p>
      {current.status === 'LOCKED' ? (
        <Amounts run={current} />
      ) : (
        <InlineMessage tone="info" role="status">
          {t('byHand.refused.RUN_NOT_LOCKED')}
        </InlineMessage>
      )}
    </WhileInView>
  );
}

function Amounts({ run }: { run: PayrollRun }) {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const { state, reload, setData } = useApiLoad(() => payrollApi.outsidePayments(client, run.id), [client, run.id]);
  if (state.status === 'loading') return <LoadingState lines={8} />;
  if (state.status === 'failed') return <ApiFailureState failure={state.failure} onRetry={reload} />;
  if (state.data.items.length === 0) return <EmptyState icon={HandCoinsIcon} title={t('byHand.nothing')} description={t('byHand.nothingText')} />;
  return (
    <AmountList
      run={run}
      list={state.data}
      onList={setData}
      onReread={async () => {
        const fresh = await callApi(() => payrollApi.outsidePayments(client, run.id));
        if (fresh.ok) setData(fresh.data);
        return fresh.ok;
      }}
      onReload={reload}
    />
  );
}

function AmountList({ run, list, onList, onReread, onReload }: { run: PayrollRun; list: OutsidePayments; onList: (next: OutsidePayments) => void; onReread: () => Promise<boolean>; onReload: () => void }) {
  const { t } = usePayrollTranslation();
  const wide = useIsWide();
  const names = useItemNames();
  const records = useRunRights(run)('PAY_OUTSIDE');
  const [tab, setTab] = useState<OutsideTab>('due');
  const [query, setQuery] = useState('');
  const [code, setCode] = useState('');
  /** By the amount, with what could be done with it when it was chosen: after the list is read again one that changed is out. */
  const [chosen, setChosen] = useState<ReadonlyMap<string, string>>(new Map());
  const [open, setOpen] = useState<{ step: Step; keys: readonly string[] } | null>(null);
  const [done, setDone] = useState<{ text: string; tone: 'success' | 'warning' } | null>(null);
  const doneRef = useRef<HTMLDivElement>(null);

  const { items } = list;
  const kinds = [...new Map(items.map((item) => [item.code, names.item(item)]))];
  const needle = query.trim().toLowerCase();
  const rows = items.filter(
    (item) => inOutsideTab(item, tab) && (!code || item.code === code) && (!needle || [names.person(item), item.employee.employee_code].some((text) => text.toLowerCase().includes(needle))),
  );
  const pickable = rows.filter((item) => item.allowed_actions.length > 0);
  const isChosen = (item: OutsidePaymentItem) => chosen.get(keyOfItem(item)) === stateOfItem(item);
  const picked = items.filter(isChosen);
  const hidden = picked.filter((item) => !rows.includes(item)).length;
  const toRecord = picked.filter((item) => mayOn(item, 'RECORD'));
  const toTakeBack = picked.filter((item) => mayOn(item, 'TAKE_BACK'));

  function choose(of: readonly OutsidePaymentItem[], on: boolean) {
    setChosen((prev) => {
      const next = new Map(prev);
      for (const item of of) {
        if (on) next.set(keyOfItem(item), stateOfItem(item));
        else next.delete(keyOfItem(item));
      }
      return next;
    });
  }

  function saved(answer: OutsidePayments, sent: readonly OutsidePaymentItem[]) {
    const step = open?.step ?? 'record';
    onList(answer);
    setOpen(null);
    setChosen(new Map());
    const missing = step === 'record' ? notPaidOf(sent, answer) : 0;
    setDone(missing > 0 ? { text: t('byHand.record.partly', { missing, n: sent.length }), tone: 'warning' } : { text: t(`byHand.${step}.done`, { n: sent.length, still: answer.due.items }), tone: 'success' });
    requestAnimationFrame(() => doneRef.current?.focus());
  }

  const box = (item: OutsidePaymentItem) =>
    item.allowed_actions.length > 0 ? (
      <PickBox label={t('byHand.pick', { name: names.person(item), item: names.item(item) })} checked={isChosen(item)} onChange={(on) => choose([item], on)} />
    ) : null;
  const all = (
    <PickBox
      label={t('byHand.pickAll', { n: pickable.length })}
      checked={pickable.length > 0 && pickable.every(isChosen)}
      some={pickable.some(isChosen)}
      onChange={(on) => choose(pickable, on)}
    />
  );
  const act = (step: Step, of: readonly OutsidePaymentItem[], label: string, variant: 'default' | 'outline' | 'ghost', who?: string) =>
    of.length > 0 ? (
      <Button type="button" size="sm" variant={variant} className="max-md:h-11" onClick={() => setOpen({ step, keys: of.map(keyOfItem) })}>
        {t(label)} {who ? <span className="sr-only">{who}</span> : null}
      </Button>
    ) : null;
  const action = (item: OutsidePaymentItem) => {
    const who = `${names.person(item)}: ${names.item(item)}`;
    return (
      <>
        {act('record', mayOn(item, 'RECORD') ? [item] : [], 'byHand.record.open', 'outline', who)}
        {act('back', mayOn(item, 'TAKE_BACK') ? [item] : [], 'byHand.back.open', 'ghost', who)}
      </>
    );
  };
  const person = (item: OutsidePaymentItem) => (
    <>
      <Link href={PAYROLL_PATHS.payslip(run.id, item.employee.employee_id)} className={cn(linkClasses, 'font-medium')}>
        {names.person(item)}
      </Link>
      <span className="block text-xs font-normal text-muted-foreground">
        <bdi dir="ltr" className="font-mono">
          {item.employee.employee_code}
        </bdi>
      </span>
    </>
  );
  const empty = tab !== 'due' || list.due.items > 0 ? 'noMatch' : list.paid.items > 0 ? 'dueEmpty' : 'noneDue';
  const caption = t(`byHand.tab.${tab}`);
  const Dialog = open?.step === 'back' ? TakeBackDialog : RecordByHandDialog;

  return (
    <>
      <p className="mb-4 text-sm">{t('byHand.lead')}</p>
      {records ? null : (
        <InlineMessage tone="info" className="mb-4">
          {t('byHand.readOnly')}
        </InlineMessage>
      )}
      <div ref={doneRef} tabIndex={-1} role="status" className="outline-none">
        {done ? (
          <InlineMessage tone={done.tone} className="mb-4">
            {done.text}
          </InlineMessage>
        ) : null}
      </div>
      <dl className="mb-4 grid max-w-xl grid-cols-2 gap-3">
        {(['due', 'paid'] as const).map((key) => (
          <div key={key} className={cn('rounded-card border p-3', key === 'paid' ? 'border-border bg-card' : list.due.items > 0 ? 'border-warning-border bg-warning-bg text-warning-fg' : 'border-success-border bg-success-bg text-success-fg')}>
            <dt className="text-sm">{t(`byHand.tab.${key}`)}</dt>
            <dd className="text-lg font-bold">
              <Sar halalas={list[key].amount} unit />
            </dd>
            <dd className="text-sm">{t('byHand.count', { count: list[key].items })}</dd>
          </div>
        ))}
      </dl>
      <FilterTabs<OutsideTab>
        label={t('byHand.tabs')}
        value={tab}
        onChange={(next) => {
          // A choice made in the other list would act out of sight.
          setChosen(new Map());
          setTab(next);
        }}
        tabs={OUTSIDE_TABS.filter((key) => key !== 'none' || items.some((item) => inOutsideTab(item, 'none'))).map((key) => ({
          key,
          label: `${t(`byHand.tab.${key}`)} (${items.filter((item) => inOutsideTab(item, key)).length})`,
        }))}
      />
      <div className="mb-3 flex flex-wrap items-end gap-3">
        <Field label={t('byHand.search')} className="w-72 max-md:w-full">
          {(control) => <Input {...control} type="search" value={query} onChange={({ target }) => setQuery(target.value)} />}
        </Field>
        {kinds.length > 1 ? (
          <Field label={t('byHand.item')} className="w-56 max-md:w-full">
            {(control) => (
              <Select {...control} value={code} onChange={({ target }) => setCode(target.value)}>
                <option value="">{t('byHand.allItems')}</option>
                {kinds.map(([value, name]) => (
                  <option key={value} value={value}>
                    {name}
                  </option>
                ))}
              </Select>
            )}
          </Field>
        ) : null}
      </div>
      {rows.length === 0 ? (
        <EmptyState icon={HandCoinsIcon} title={t(`byHand.${empty}`)} description={t(`byHand.${empty}Text`)} />
      ) : wide ? (
        <TableRegion label={caption}>
          <table className="w-full text-sm">
            <caption className="sr-only">{caption}</caption>
            <thead className="bg-muted text-muted-foreground">
              <tr>
                {pickable.length > 0 ? <td className="ps-2">{all}</td> : null}
                <th scope="col" className={thClasses}>{t('col.employee')}</th>
                <th scope="col" className={thClasses}>{t('byHand.item')}</th>
                <th scope="col" className={moneyClasses}>{t('byHand.amount')}</th>
                <th scope="col" className={thClasses}>{t('byHand.statusLabel')}</th>
                <th scope="col" className={thClasses}>
                  <span className="sr-only">{t('col.actions')}</span>
                </th>
              </tr>
            </thead>
            <tbody>
              {rows.map((item) => (
                <tr key={keyOfItem(item)} className="border-t border-border">
                  {pickable.length > 0 ? <td className="ps-2">{box(item)}</td> : null}
                  <th scope="row" className={thClasses}>{person(item)}</th>
                  <td className={cn(tdClasses, 'whitespace-normal')}>{names.item(item)}</td>
                  <td className={cn(moneyClasses, 'font-semibold')}>
                    <Sar halalas={item.amount} />
                  </td>
                  <td className={cn(tdClasses, 'max-w-96')}>
                    <ByHandBadge status={item.status} />
                    <ByHandFacts item={item} />
                  </td>
                  <td className={tdClasses}>{action(item)}</td>
                </tr>
              ))}
            </tbody>
            {rows.some(({ amount }) => amount > 0) ? <tfoot className="border-t-2 border-border font-semibold">
              <tr>
                {pickable.length > 0 ? <td /> : null}
                <th scope="row" colSpan={2} className={thClasses}>
                  {t('byHand.shown')}
                </th>
                <td className={moneyClasses}>
                  <Sar halalas={sumOfItems(rows)} />
                </td>
                <td colSpan={2} />
              </tr>
            </tfoot> : null}
          </table>
        </TableRegion>
      ) : (
        <>
          {pickable.length > 0 ? (
            <div className="mb-2 flex items-center gap-1 text-sm">
              {all}
              <span aria-hidden="true">{t('byHand.pickAllShort')}</span>
            </div>
          ) : null}
          <ul aria-label={caption} className="flex flex-col gap-3">
            {rows.map((item) => (
              <li key={keyOfItem(item)} className="flex items-start gap-1 rounded-card border border-border bg-card p-3 text-sm">
                {box(item)}
                <div className="min-w-0 flex-1">
                  <div className="flex flex-wrap items-baseline justify-between gap-2">
                    <div>{person(item)}</div>
                    <span className="text-base font-semibold">
                      <Sar halalas={item.amount} unit />
                    </span>
                  </div>
                  <p className="my-2 flex flex-wrap items-center gap-2">
                    {names.item(item)} <ByHandBadge status={item.status} />
                  </p>
                  <ByHandFacts item={item} />
                  <div className="mt-2 empty:hidden">{action(item)}</div>
                </div>
              </li>
            ))}
          </ul>
        </>
      )}
      {picked.length > 0 ? (
        <div className="sticky bottom-0 z-20 mt-4 bg-background pt-2 pb-3">
          <section aria-label={t('byHand.bar')} className="flex flex-wrap items-center gap-2 rounded-card border border-primary bg-card px-4 py-3 text-sm shadow-md">
            <p role="status" className="me-auto font-semibold">
              {t('byHand.count', { count: picked.length })} · <Sar halalas={sumOfItems(picked)} unit />
              {hidden > 0 ? <span className="block text-xs text-warning-fg">{t('byHand.hidden', { n: hidden })}</span> : null}
            </p>
            {act('record', toRecord, 'byHand.record.open', 'default')}
            {act('back', toTakeBack, 'byHand.back.open', 'outline')}
            <Button type="button" variant="ghost" size="sm" className="max-md:h-11" onClick={() => setChosen(new Map())}>
              {t('pick.clear')}
            </Button>
          </section>
        </div>
      ) : null}
      {open ? <Dialog run={run} items={items.filter((item) => open.keys.includes(keyOfItem(item)))} onClose={() => setOpen(null)} onSaved={saved} onReread={onReread} onReload={onReload} /> : null}
    </>
  );
}
