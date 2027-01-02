import { ClipboardListIcon, DownloadIcon, ListFilterIcon, UsersIcon } from 'lucide-react';
import { Suspense, type ReactNode, lazy, useId, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { Link, navigate, useLocationSearch } from '@/app/router';
import { PageHeader } from '@/components/common/PageHeader';
import { ApiFailureState, EmptyState, LoadingState, SaveFailureMessage } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Field, InlineMessage, Input } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { callApi, useApiLoad } from '@/lib/apiResult';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { useIsWide } from '@/lib/useIsWide';
import { cn } from '@/lib/utils';
import { FilterTabs, TableRegion, usePick } from '@/modules/approvals/approvalsUi';
import { useMonthLabel } from '@/modules/time/timeUi';
import { leaveHandoverPick } from '../handoverPick';
import { useRunOwner } from '../payGroups/PayGroupUi';
import { PAYROLL_PATHS } from '../paths';
import { payrollApi } from '../payrollApi';
import type { PayrollRun } from '../payrollTypes';
import { formatSar } from '../payrollModel';
import { Sar, moneyClasses, tdClasses, thClasses, useLegalEntities } from '../payrollUi';
import { PickBox, SelectionBar } from '../RunSelection';
import { factText } from '../runSelectionModel';
import { FilterFields } from '../RunTableView';
import { type FilterFact, type FilterOptions, type Filters, filterOptions, passes, validFilters } from '../tableView';
import { RiyalText } from '../RiyalText';
import { usePayrollTranslation } from '../usePayrollTranslation';
import { ByHandLine } from '../outsidePayments/outsidePaymentsUi';
import { Objections } from './Objections';
import { DIALOGS, type PaymentStep } from './paymentSteps';
import {
  BANK_ONLY, PAY_TABS, type PayTab, type RunPaymentItem, type RunPaymentSummary, type RunPayments, inTab, may, owedBack, readTab, sumOf, withChanged } from './paymentsModel';
import { BankFileResult, PaymentBadge, PaymentFact, ReceiptFact, useBankFile, usePaidName } from './paymentsUi';
import { WhileInView, useRunRights } from '../groupRights';

const BlocksView = lazy(() => import('./transfers/BlocksView').then((module) => ({ default: module.BlocksView })));

const linkClasses = 'text-primary underline-offset-4 hover:underline';

/** What the payments are filtered by, each by one value. */
const PAYMENT_FACTS: readonly FilterFact[] = ['department', 'jobTitle', 'nationality', 'payment'];

/**
 * `/payroll/runs/<run>/payments`: a locked run in blocks by way of payment (T-0261), and with `?tab=` its people one by one:
 * who was paid, who is still due and how much (T-0150).
 */
export function PaymentsPage({ runId }: { runId: string }) {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const monthLabel = useMonthLabel();
  const ownerOf = useRunOwner(useLegalEntities());
  const onePerson = new URLSearchParams(useLocationSearch()).has('tab');
  const run = useApiLoad(() => payrollApi.getRun(client, runId), [client, runId]);
  if (run.state.status === 'loading') return <LoadingState lines={8} />;
  if (run.state.status === 'failed') return <ApiFailureState failure={run.state.failure} onRetry={run.reload} />;
  const current = run.state.data;
  return (
    <WhileInView payGroupId={current.pay_group_id}>
      <PageHeader title={t('payments.title', { month: monthLabel(current.month) })} subtitle={ownerOf(current)} />
      <p className="mb-4 text-sm">
        <Link href={PAYROLL_PATHS.run(runId)} className={linkClasses}>
          {t('hs.openRun')}
        </Link>
      </p>
      {current.status === 'LOCKED' ? (
        <>
          <ByHandLine run={current} />
          <nav aria-label={t('payments.views')} className="mb-4 flex flex-wrap gap-2">
            {[
              { one: false, href: PAYROLL_PATHS.payments(runId), text: t('payments.view.ways') },
              { one: true, href: PAYROLL_PATHS.payments(runId, 'due'), text: t('payments.view.people') },
            ].map(({ one, href, text }) => (
              <Button key={href} asChild size="sm" variant={one === onePerson ? 'secondary' : 'ghost'} className="max-md:h-11">
                <Link href={href} aria-current={one === onePerson ? 'page' : undefined}>{text}</Link>
              </Button>
            ))}
          </nav>
          {onePerson ? (
            <Payments run={current} />
          ) : (
            <Suspense fallback={<LoadingState lines={8} />}>
              <BlocksView run={current} />
            </Suspense>
          )}
        </>
      ) : (
        <InlineMessage tone="info" role="status">
          {t('payments.refused.RUN_NOT_LOCKED')}
        </InlineMessage>
      )}
    </WhileInView>
  );
}

function Payments({ run }: { run: PayrollRun }) {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const { state, reload, setData } = useApiLoad(() => payrollApi.payments(client, run.id), [client, run.id]);
  if (state.status === 'loading') return <LoadingState lines={8} />;
  if (state.status === 'failed') return <ApiFailureState failure={state.failure} onRetry={reload} />;
  // Nobody is called unpaid in a month that nobody followed.
  if (state.data.summary.state === 'NOT_TRACKED') {
    return (
      <InlineMessage tone="info" role="status">
        {t('payments.notTracked')}
      </InlineMessage>
    );
  }
  return (
    <PaymentList
      run={run}
      list={state.data}
      onList={setData}
      onReread={async () => {
        const fresh = await callApi(() => payrollApi.payments(client, run.id));
        if (fresh.ok) setData(fresh.data);
      }}
    />
  );
}

function PaymentList({ run, list, onList, onReread }: { run: PayrollRun; list: RunPayments; onList: (next: RunPayments) => void; onReread: () => Promise<void> }) {
  const { t } = usePayrollTranslation();
  const { i18n } = useTranslation();
  const client = useApiClient();
  const pick = usePick();
  const wide = useIsWide();
  const permissions = usePermissions();
  const mayExport = useRunRights(run)('EXPORT');
  // What the whole company reads: the corrections it has open, and the handover sheet.
  const company = permissions.can(PERMISSION.payrollRunRead);
  const maySheet = company && permissions.can(PERMISSION.payrollReportRead);
  const tab = readTab(useLocationSearch());
  const [query, setQuery] = useState('');
  const [wanted, setWanted] = useState<Filters>({});
  const [filtering, setFiltering] = useState(false);
  const [chosen, setChosen] = useState<ReadonlySet<string>>(new Set());
  const [open, setOpen] = useState<{ what: PaymentStep; ids: readonly string[] } | null>(null);
  const [done, setDone] = useState<string | null>(null);
  const doneRef = useRef<HTMLDivElement>(null);
  const bank = useBankFile(run);
  const corrections = useApiLoad(async () => (company ? await payrollApi.openCorrections(client) : { data: { items: [] }, response: new Response() }), [client, company]);
  const against = owedBack(run.id, corrections.state.status === 'ready' ? corrections.state.data.items : []);

  const { items, summary } = list;
  const earlier = list.earlier ?? [];
  const nameOf = usePaidName();
  const fact = (item: RunPaymentItem, which: FilterFact) => factText(item.employee, which, pick, t);
  const options = Object.fromEntries(
    PAYMENT_FACTS.map((which) => [
      which,
      filterOptions(
        items.map((item) => item.employee),
        which,
        (person) => factText(person, which, pick, t),
        { notRecorded: t('view.notRecorded'), nonSaudi: t('view.nonSaudi') },
        i18n.language,
      ),
    ]),
  ) as FilterOptions;
  const filters = validFilters(wanted, options);
  const active = PAYMENT_FACTS.filter((which) => filters[which]).length;
  const needle = query.trim().toLowerCase();
  const matching = items.filter(
    (item) =>
      passes(item.employee, filters) &&
      (!needle || [nameOf(item), item.employee.employee_code, fact(item, 'department'), fact(item, 'jobTitle')].some((text) => text?.toLowerCase().includes(needle))),
  );
  const rows = matching.filter((item) => inTab(item, tab));
  const pickable = rows.filter((item) => item.allowed_actions.length > 0);
  const picked = items.filter((item) => chosen.has(item.payslip_id));
  const toRecord = picked.filter((item) => may(item, 'RECORD'));
  const toUndo = picked.filter((item) => may(item, 'UNDO'));
  const toReceipt = picked.filter((item) => may(item, 'RECORD_RECEIPT'));
  const toReceiptUndo = picked.filter((item) => may(item, 'UNDO_RECEIPT'));
  const toCarry = picked.filter((item) => may(item, 'CARRY'));
  const toUncarry = picked.filter((item) => may(item, 'UNDO_CARRY'));
  const later = items.filter((item) => item.carried);
  const denied = items.filter((item) => item.status === 'NOT_RECEIVED');
  const noAccount = toRecord.filter((item) => item.employee.payment_method === 'NO_BANK_ACCOUNT').length;

  function choose(ids: readonly string[], on: boolean) {
    bank.reset();
    setChosen((prev) => {
      const next = new Set(prev);
      for (const id of ids) {
        if (on) next.add(id);
        else next.delete(id);
      }
      return next;
    });
  }

  /** Another list of people: a choice made in the last one would act out of sight. */
  function show(next: PayTab) {
    choose([...chosen], false);
    navigate(PAYROLL_PATHS.payments(run.id, next), { replace: true });
  }

  function saved(answer: RunPayments, count: number) {
    const what = open?.what ?? 'record';
    onList(withChanged(list, answer));
    // A salary of an earlier month that moves on from this run is no longer in the answer: read the list again.
    if ((what === 'carry' || what === 'carryUndo') && earlier.length > 0) void onReread();
    setOpen(null);
    setChosen(new Set());
    setDone(t(`payments.${what}.${what === 'undo' ? 'doneMany' : 'done'}`, { n: count, still: answer.summary.due.people }));
    requestAnimationFrame(() => doneRef.current?.focus());
  }

  const step = (item: RunPaymentItem, what: PaymentStep, text: string, variant: 'outline' | 'ghost' = 'outline') => (
    <Button key={what} type="button" size="sm" variant={variant} className="max-md:h-11" onClick={() => setOpen({ what, ids: [item.payslip_id] })}>
      {t(text)} <span className="sr-only">{nameOf(item)}</span>
    </Button>
  );
  const action = (item: RunPaymentItem) => (
    <span className="flex flex-wrap gap-1 empty:hidden">
      {may(item, 'RECORD') ? step(item, 'record', 'payments.record.open') : null}
      {may(item, 'RECORD_RECEIPT') ? step(item, 'receipt', item.status === 'NOT_RECEIVED' ? 'payments.receipt.openNew' : 'payments.receipt.open') : null}
      {may(item, 'UNDO_RECEIPT') ? step(item, 'receiptUndo', 'payments.receiptUndo.open', 'ghost') : null}
      {may(item, 'UNDO') ? step(item, 'undo', item.status === 'NOT_RECEIVED' ? 'payments.undo.open' : 'payments.undo.short', 'ghost') : null}
      {may(item, 'CARRY') ? step(item, 'carry', 'payments.carry.open', 'ghost') : null}
      {may(item, 'UNDO_CARRY') ? step(item, 'carryUndo', 'payments.carryUndo.open') : null}
    </span>
  );
  /** The amount of the row is still the whole net: HR decides before paying. Nothing is netted by itself. */
  const correction = (item: RunPaymentItem) => {
    const owed = item.status === 'DUE' ? against.get(item.employee.employee_id) : undefined;
    if (!owed) return null;
    return (
      <span className="mt-1 block max-w-80 text-xs whitespace-normal text-warning-fg">
        <RiyalText>{t(owed.gone ? 'payments.against.gone' : 'payments.against.next', { amount: formatSar(owed.amount) })}</RiyalText>
      </span>
    );
  };
  const box = (item: RunPaymentItem) =>
    item.allowed_actions.length > 0 ? (
      <PickBox label={t('pick.one', { name: nameOf(item) })} checked={chosen.has(item.payslip_id)} onChange={(on) => choose([item.payslip_id], on)} />
    ) : null;
  const person = (item: RunPaymentItem) => (
    <Link href={PAYROLL_PATHS.payslip(run.id, item.employee.employee_id)} className={cn(linkClasses, 'font-medium')}>
      {nameOf(item)}
    </Link>
  );
  const all = (
    <PickBox
      label={t('pick.all', { n: pickable.length })}
      checked={pickable.length > 0 && pickable.every((item) => chosen.has(item.payslip_id))}
      some={pickable.some((item) => chosen.has(item.payslip_id))}
      onChange={(on) => choose(pickable.map((item) => item.payslip_id), on)}
    />
  );
  const dialogItems = open ? [...items, ...earlier].filter((item) => open.ids.includes(item.payslip_id)) : [];
  const Dialog = open ? DIALOGS[open.what] : null;
  const caption = t(`payments.tab.${tab}`);
  const nobody = tab === 'due' && summary.due.people === 0 ? 'payments.dueEmpty' : tab === 'denied' && denied.length === 0 ? 'payments.denied.empty' : null;

  return (
    <>
      <p className="mb-4 text-sm">{t('payments.lead')}</p>
      <div ref={doneRef} tabIndex={-1} role="status" className="outline-none">
        {done ? (
          <InlineMessage tone="success" className="mb-4">
            {done}
          </InlineMessage>
        ) : null}
      </div>
      {denied.length > 0 || tab === 'denied' ? <Objections items={denied} nameOf={nameOf} open={tab === 'denied'} onOpen={() => show('denied')} /> : null}
      {corrections.state.status === 'failed' ? (
        <InlineMessage tone="warning" role="status" className="mb-4">
          <p>{t('payments.against.unknown')}</p>
          <Button type="button" size="sm" variant="outline" className="mt-2 max-md:h-11" onClick={corrections.reload}>
            {t('approval.retry')}
          </Button>
        </InlineMessage>
      ) : null}
      {company ? null : (
        <InlineMessage tone="info" className="mb-4">
          {t('roles.corrections')}
        </InlineMessage>
      )}
      {earlier.length > 0 ? (
        <EarlierBlock run={run} items={earlier} summary={summary} nameOf={nameOf} action={action} />
      ) : null}
      <Tiles summary={summary} tab={tab} onTab={show} />
      <FilterTabs<PayTab>
        label={t('payments.tabs')}
        value={tab}
        onChange={show}
        tabs={PAY_TABS.filter((key) => (key !== 'denied' || denied.length > 0 || tab === 'denied') && (key !== 'later' || later.length > 0 || tab === 'later')).map((key) => ({
          key,
          label: `${t(`payments.tab.${key}`)} (${items.filter((item) => inTab(item, key)).length})`,
        }))}
      />
      <div className="mb-3 flex flex-wrap items-end gap-3">
        <Field label={t('facts.search')} className="w-72 max-md:w-full">
          {(control) => <Input {...control} type="search" value={query} onChange={({ target }) => setQuery(target.value)} />}
        </Field>
        <Button type="button" variant="outline" className="max-md:h-11" aria-expanded={filtering} onClick={() => setFiltering((was) => !was)}>
          <ListFilterIcon aria-hidden="true" />
          {t('view.filter')}
          {active > 0 ? ` (${active})` : null}
        </Button>
        {filtering ? <FilterFields facts={PAYMENT_FACTS} filters={filters} options={options} onFilters={setWanted} /> : null}
      </div>
      {rows.length === 0 ? (
        <EmptyState
          icon={UsersIcon}
          title={t(nobody ?? 'table.emptyTitle')}
          description={nobody ? undefined : t('table.empty')}
        />
      ) : wide ? (
        <TableRegion label={caption}>
          <table className="w-full text-sm">
            <caption className="sr-only">{caption}</caption>
            <thead className="bg-muted text-muted-foreground">
              <tr>
                {pickable.length > 0 ? <td className="ps-2">{all}</td> : null}
                <th scope="col" className={thClasses}>{t('col.employee')}</th>
                <th scope="col" className={thClasses}>{t('facts.department')}</th>
                <th scope="col" className={moneyClasses}>{t('col.net')}</th>
                <th scope="col" className={thClasses}>{t('payments.statusLabel')}</th>
                <th scope="col" className={thClasses}><span className="sr-only">{t('col.actions')}</span></th>
              </tr>
            </thead>
            <tbody>
              {rows.map((item) => (
                <tr key={item.payslip_id} className="border-t border-border">
                  {pickable.length > 0 ? <td className="ps-2">{box(item)}</td> : null}
                  <th scope="row" className={thClasses}>
                    {person(item)}
                    <span className="block text-xs font-normal text-muted-foreground">
                      <bdi dir="ltr" className="font-mono">{item.employee.employee_code}</bdi>
                    </span>
                  </th>
                  <td className={tdClasses}>{fact(item, 'department') ?? '—'}</td>
                  <td className={cn(moneyClasses, 'font-semibold')}>
                    <Sar halalas={item.amount} />
                  </td>
                  <td className={tdClasses}>
                    <PaymentBadge status={item.status} carried={item.carried} />
                    <span className="mt-1 block text-xs text-muted-foreground">
                      <PaymentFact item={item} />
                    </span>
                    <span className="mt-1 block max-w-80 text-xs whitespace-normal text-muted-foreground empty:hidden">
                      <ReceiptFact item={item} />
                    </span>
                    {correction(item)}
                  </td>
                  <td className={tdClasses}>{action(item)}</td>
                </tr>
              ))}
            </tbody>
            <tfoot className="border-t-2 border-border font-semibold">
              <tr>
                {pickable.length > 0 ? <td /> : null}
                <th scope="row" colSpan={2} className={thClasses}>
                  {t('table.totalShown', { n: rows.length })}
                </th>
                <td className={moneyClasses}>
                  <Sar halalas={sumOf(rows)} />
                </td>
                <td colSpan={2} />
              </tr>
            </tfoot>
          </table>
        </TableRegion>
      ) : (
        <>
          {pickable.length > 0 ? (
            <div className="mb-2 flex items-center gap-1 text-sm">
              {all}
              <span aria-hidden="true">{t('payments.pickAll')}</span>
            </div>
          ) : null}
          <ul aria-label={caption} className="flex flex-col gap-3">
            {rows.map((item) => (
              <li key={item.payslip_id} className="flex items-start gap-1 rounded-card border border-border bg-card p-3 text-sm">
                {box(item)}
                <div className="min-w-0 flex-1">
                  <p className="flex flex-wrap items-baseline justify-between gap-2">
                    {person(item)}
                    <span className="text-base font-semibold">
                      <Sar halalas={item.amount} unit />
                    </span>
                  </p>
                  <p className="text-xs text-muted-foreground">
                    <bdi dir="ltr" className="font-mono">{item.employee.employee_code}</bdi>
                    {fact(item, 'department') ? ` · ${fact(item, 'department')}` : null}
                  </p>
                  <p className="mt-2 flex flex-wrap items-center gap-x-2 gap-y-1">
                    <PaymentBadge status={item.status} carried={item.carried} />
                    <span className="text-xs text-muted-foreground">
                      <PaymentFact item={item} />
                    </span>
                  </p>
                  <div className="mt-1 text-xs text-muted-foreground empty:hidden">
                    <ReceiptFact item={item} />
                  </div>
                  {correction(item)}
                  <div className="mt-2">{action(item)}</div>
                </div>
              </li>
            ))}
          </ul>
        </>
      )}
      <SelectionBar
        chosen={new Map(picked.map((item) => [item.payslip_id, nameOf(item)]))}
        hidden={picked.filter((item) => !rows.includes(item)).length}
        onClear={() => choose([...chosen], false)}
        onAdd={null}
      >
        <div className="mt-2 flex flex-wrap items-center gap-2">
          <span className="me-auto font-semibold">
            {t('payments.chosenSum')} <Sar halalas={sumOf(picked)} unit />
          </span>
          {toRecord.length > 0 ? (
            <Button type="button" size="sm" className="max-md:h-11 max-md:w-full" onClick={() => setOpen({ what: 'record', ids: toRecord.map((item) => item.payslip_id) })}>
              {t('payments.record.open')}
            </Button>
          ) : null}
          {toReceipt.length > 0 ? (
            <Button type="button" size="sm" className="max-md:h-11 max-md:w-full" onClick={() => setOpen({ what: 'receipt', ids: toReceipt.map((item) => item.payslip_id) })}>
              {t('payments.receipt.open')}
            </Button>
          ) : null}
          {toReceiptUndo.length > 0 ? (
            <Button type="button" size="sm" variant="outline" className="max-md:h-11" onClick={() => setOpen({ what: 'receiptUndo', ids: toReceiptUndo.map((item) => item.payslip_id) })}>
              {t('payments.receiptUndo.open')}
            </Button>
          ) : null}
          {toUndo.length > 0 ? (
            <Button type="button" size="sm" variant="outline" className="max-md:h-11" onClick={() => setOpen({ what: 'undo', ids: toUndo.map((item) => item.payslip_id) })}>
              {t('payments.undo.open')}
            </Button>
          ) : null}
          {toCarry.length > 0 ? (
            <Button type="button" size="sm" variant="outline" className="max-md:h-11" onClick={() => setOpen({ what: 'carry', ids: toCarry.map((item) => item.payslip_id) })}>
              {t('payments.carry.open')}
            </Button>
          ) : null}
          {toUncarry.length > 0 ? (
            <Button type="button" size="sm" variant="outline" className="max-md:h-11" onClick={() => setOpen({ what: 'carryUndo', ids: toUncarry.map((item) => item.payslip_id) })}>
              {t('payments.carryUndo.open')}
            </Button>
          ) : null}
          {maySheet ? (
            <Button asChild size="sm" variant="outline" className="max-md:h-11">
              <Link href={PAYROLL_PATHS.handover(run.id)} onClick={() => leaveHandoverPick(run.id, picked.map((item) => item.employee.employee_id))}>
                <ClipboardListIcon aria-hidden="true" />
                {t('hs.title')}
              </Link>
            </Button>
          ) : null}
          {mayExport && toRecord.length > 0 ? (
            <Button type="button" size="sm" variant="outline" className="max-md:h-11" aria-disabled={bank.busy} onClick={() => void bank.download(toRecord.map((item) => item.employee.employee_id))}>
              <DownloadIcon aria-hidden="true" />
              {t(bank.busy ? 'run.preparing' : 'payments.bankFile')}
            </Button>
          ) : null}
        </div>
        {mayExport && noAccount > 0 ? <p className="mt-2 text-xs text-muted-foreground">{t('payments.noAccount', { n: noAccount })}</p> : null}
        {bank.failure ? <SaveFailureMessage failure={bank.failure} /> : null}
        {bank.file ? <BankFileResult file={bank.file} names={new Map(items.map((item) => [item.employee.employee_id, nameOf(item)]))} /> : null}
      </SelectionBar>
      {open && Dialog ? (
        <Dialog
          methods={list.methods ?? BANK_ONLY}
          run={run}
          items={dialogItems}
          nameOf={nameOf}
          onClose={() => setOpen(null)}
          onSaved={saved}
          onReread={onReread}
          onSwitch={(what) => setOpen({ what, ids: open.ids })}
        />
      ) : null}
    </>
  );
}

/**
 * «من أشهر سابقة» (spec 16 §9.6): unpaid salaries of earlier months that are paid with this one. Each has its own
 * payslip, month and version, and its own sums: they are in none of the numbers of this run.
 */
function EarlierBlock({
  run,
  items,
  summary,
  nameOf,
  action,
}: {
  run: PayrollRun;
  items: readonly RunPaymentItem[];
  summary: RunPaymentSummary;
  nameOf: (item: RunPaymentItem) => string;
  action: (item: RunPaymentItem) => ReactNode;
}) {
  const { t } = usePayrollTranslation();
  const monthLabel = useMonthLabel();
  const heading = useId();
  const sums = summary.earlier;
  return (
    <section aria-labelledby={heading} className="mb-4 rounded-card border border-border bg-card p-4">
      <h2 id={heading} className="text-base font-semibold">
        {t('payments.earlier.title')}
      </h2>
      <p className="mb-3 text-sm text-muted-foreground">{t('payments.earlier.lead', { month: monthLabel(run.month) })}</p>
      {sums ? (
        <p className="mb-3 flex flex-wrap gap-x-4 gap-y-1 text-sm">
          <span>
            {t('payments.toPay')} <Sar halalas={sums.to_pay.amount} unit />
          </span>
          <span className={sums.due.people > 0 ? 'text-warning-fg' : undefined}>
            {t('payments.tab.due')}: {sums.due.people} · <Sar halalas={sums.due.amount} unit />
          </span>
          <span>
            {t('payments.tab.paid')}: {sums.paid.people} · <Sar halalas={sums.paid.amount} unit />
          </span>
          {sums.not_received.people > 0 ? (
            <span className="text-danger-fg">
              {t('payments.tab.denied')}: {sums.not_received.people} · <Sar halalas={sums.not_received.amount} unit />
            </span>
          ) : null}
        </p>
      ) : null}
      <ul aria-label={t('payments.earlier.title')} className="flex flex-col divide-y divide-border">
        {items.map((item) => (
          <li key={item.payslip_id} className="flex flex-wrap items-start justify-between gap-x-4 gap-y-2 py-3 text-sm">
            <div className="min-w-0 flex-1 basis-60">
              <Link href={PAYROLL_PATHS.payslip(item.run_id ?? run.id, item.employee.employee_id)} className={cn(linkClasses, 'font-medium')}>
                {nameOf(item)}
              </Link>{' '}
              <span className="text-xs text-muted-foreground">
                <bdi dir="ltr" className="font-mono">{item.employee.employee_code}</bdi>
              </span>
              <span className="block">{item.month ? t('payments.earlier.line', { month: monthLabel(item.month) }) : null}</span>
              <span className="mt-1 flex flex-wrap items-center gap-x-2 gap-y-1">
                <PaymentBadge status={item.status} />
                <span className="text-xs text-muted-foreground">
                  <PaymentFact item={{ ...item, carried: null }} />
                </span>
              </span>
              <span className="mt-1 block text-xs text-muted-foreground empty:hidden">
                <ReceiptFact item={item} />
              </span>
            </div>
            <span className="font-semibold">
              <Sar halalas={item.amount} unit />
            </span>
            <div className="basis-full">{action(item)}</div>
          </li>
        ))}
      </ul>
    </section>
  );
}

/** The numbers before everything else: who says that nothing arrived, still due, and paid. Together they are what is to pay. */
function Tiles({ summary, tab, onTab }: { summary: RunPaymentSummary; tab: PayTab; onTab: (tab: PayTab) => void }) {
  const { t } = usePayrollTranslation();
  const denied = summary.not_received ?? { people: 0, amount: 0 };
  const tiles = [
    ...(denied.people > 0 ? [{ key: 'denied' as const, sum: denied, look: 'border-danger-border bg-danger-bg text-danger-fg' }] : []),
    { key: 'due' as const, sum: summary.due, look: summary.due.people > 0 ? 'border-warning-border bg-warning-bg text-warning-fg' : 'border-success-border bg-success-bg text-success-fg' },
    { key: 'paid' as const, sum: summary.paid, look: 'border-border bg-card' },
    // Part of what is to pay here, paid with a later salary (T-0150 slice 3).
    ...((summary.with_later?.people ?? 0) > 0 ? [{ key: 'later' as const, sum: summary.with_later!, look: 'border-border bg-card' }] : []),
  ];
  return (
    <div className="mb-4 flex flex-wrap items-center gap-x-6 gap-y-3">
      <div className={cn('grid gap-3 max-sm:w-full max-sm:grid-cols-2', tiles.length > 3 ? 'grid-cols-4' : tiles.length > 2 ? 'grid-cols-3' : 'grid-cols-2')}>
        {tiles.map(({ key, sum, look }) => (
          <button
            key={key}
            type="button"
            aria-pressed={tab === key}
            onClick={() => onTab(key)}
            className={cn('cursor-pointer rounded-card border p-3 text-start outline-none focus-visible:ring-2 focus-visible:ring-ring sm:min-w-48', look)}
          >
            <span className="block text-sm">{t(`payments.tab.${key}`)}</span>{' '}
            <span className="block text-lg font-bold">
              <Sar halalas={sum.amount} unit />
            </span>{' '}
            <span className="block text-sm">{t('hs.count', { count: sum.people })}</span>
          </button>
        ))}
      </div>
      <div className="min-w-0 flex-1 basis-60 text-sm">
        <p>
          {t('payments.toPay')} <Sar halalas={summary.to_pay.amount} unit /> · {t('hs.count', { count: summary.to_pay.people })}
        </p>
        {(summary.awaiting_receipt ?? 0) > 0 ? <p className="text-muted-foreground">{t('payments.receipt.awaiting', { count: summary.awaiting_receipt })}</p> : null}
        {summary.below_zero.people > 0 ? (
          <p className="text-muted-foreground">
            {t('payments.belowSum', { n: summary.below_zero.people })} <Sar halalas={summary.below_zero.amount} unit />
          </p>
        ) : null}
      </div>
    </div>
  );
}
