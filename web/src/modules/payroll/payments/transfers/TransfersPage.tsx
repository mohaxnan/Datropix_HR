import { ArrowLeftRightIcon, DownloadIcon, EyeIcon, ListFilterIcon, SearchIcon, XIcon } from 'lucide-react';
import { type MouseEvent, useEffect, useId, useRef, useState } from 'react';
import { Link, navigate, useLocationSearch, usePathname } from '@/app/router';
import { PageHeader } from '@/components/common/PageHeader';
import { ApiFailureState, EmptyState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Field, InlineMessage, Input, Select } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { callApi } from '@/lib/apiResult';
import { useDateFormatters } from '@/lib/date';
import { useIsWide } from '@/lib/useIsWide';
import { LoadMore, TableRegion, usePick } from '@/modules/approvals/approvalsUi';
import { usePaged } from '@/modules/approvals/usePaged';
import { NotFoundPage } from '@/modules/home/NotFoundPage';
import { useMonthLabel } from '@/modules/time/timeUi';
import '@/modules/payroll/words/run';
import { RolesGate } from '../../groupRights';
import { useGroupName, usePayGroups } from '../../payGroups/PayGroupUi';
import { PAYROLL_PATHS, isMonth, readTransferPath } from '../../paths';
import { payrollApi } from '../../payrollApi';
import { Sar, moneyClasses, tdClasses, thClasses, useLegalEntities } from '../../payrollUi';
import { WAY_ICON } from './blockLayout';
import { MAX_SEARCH, TRANSFER_STATES, type Transfer, type TransferFilters, type TransferState, WAYS, canDo, readTransferFilters, transferSearch, transfersQuery } from './transfersModel';
import { TransferPage } from './TransferPage';
import { TransferBadge } from './transfersUi';
import { useTransfersTranslation } from './useTransfersTranslation';
import { useTransferSteps } from './useTransferSteps';

/** `/payroll/transfers`: the log of transfers; `/payroll/transfers/<transfer>`: one of them. */
export function TransfersRoutePage() {
  const pathname = usePathname();
  const id = readTransferPath(pathname);
  if (!id && pathname.replace(/\/+$/, '') !== PAYROLL_PATHS.transfers()) return <NotFoundPage />;
  // One transfer is opened or refused by the server; the log needs a role somewhere.
  return (
    <RolesGate key={pathname} needsRole={!id}>
      {id ? <TransferPage transferId={id} /> : <TransferLog />}
    </RolesGate>
  );
}

function TransferLog() {
  const { t } = useTransfersTranslation();
  const client = useApiClient();
  const wide = useIsWide();
  const search = useLocationSearch();
  const filters = readTransferFilters(search);
  const query = transfersQuery(filters);
  const list = usePaged((cursor) => payrollApi.transfers(client, { ...query, cursor }), [client, search]);
  const [done, setDone] = useState<string | null>(null);
  const doneRef = useRef<HTMLDivElement>(null);
  const steps = useTransferSteps({
    onChanged: ({ transfer }, text) => {
      list.update((items) => items.map((one) => (one.id === transfer.id ? transfer : one)));
      setDone(text);
      requestAnimationFrame(() => doneRef.current?.focus());
    },
    // The rows that are shown, as they are now, without taking the page away under an open form.
    onReread: async () => {
      const fresh = await callApi(() => payrollApi.transfers(client, query));
      if (fresh.ok) list.update((items) => items.map((one) => fresh.data.items.find(({ id }) => id === one.id) ?? one));
    },
  });
  const filtered = Object.values(filters).some(Boolean);
  return (
    <>
      <PageHeader title={t('transfers.log.title')} subtitle={t('transfers.log.subtitle')} path={[{ label: t('runPage.path'), href: PAYROLL_PATHS.runs }, { label: t('transfers.log.title') }]} />
      <div ref={doneRef} tabIndex={-1} role="status" className="outline-none">
        {done ? <InlineMessage tone="success" className="mb-4">{done}</InlineMessage> : null}
      </div>
      <LogFilters filters={filters} />
      {list.state.status === 'loading' ? (
        <LoadingState lines={6} />
      ) : list.state.status === 'failed' ? (
        <ApiFailureState failure={list.state.failure} onRetry={list.reload} />
      ) : list.items.length === 0 ? (
        <EmptyState icon={ArrowLeftRightIcon} title={t(filtered ? 'transfers.log.noneTitle' : 'transfers.log.emptyTitle')} description={t(filtered ? 'transfers.log.none' : 'transfers.log.empty')} />
      ) : (
        <>
          {wide ? <LogTable items={list.items} menu={steps.menu} onFile={(transfer) => steps.start('file', transfer)} /> : <LogCards items={list.items} menu={steps.menu} />}
          <MoreInSight list={list} />
        </>
      )}
      {steps.dialog}
    </>
  );
}

/** What is typed goes to the address after a short rest; what the address says (a link, "back", "clear") stands in the box. */
function LogSearch({ query, onSearch }: { query: string; onSearch: (query: string) => void }) {
  const { t } = useTransfersTranslation();
  const [typed, setTyped] = useState(query);
  const [known, setKnown] = useState(query);
  if (query !== known) {
    setKnown(query);
    if (query !== typed.trim()) setTyped(query);
  }
  useEffect(() => {
    const next = typed.trim();
    if (next === query) return;
    const rest = setTimeout(() => onSearch(next), 300);
    return () => clearTimeout(rest);
  });
  return (
    <span className="relative min-w-0 flex-1 md:max-w-96">
      <SearchIcon className="pointer-events-none absolute inset-y-0 start-3 my-auto size-4 text-muted-foreground" aria-hidden="true" />
      <Input type="search" name="q" maxLength={MAX_SEARCH} aria-label={t('transfers.log.search')} placeholder={t('transfers.log.search')} className="ps-9 max-md:h-11" value={typed} onChange={({ target }) => setTyped(target.value)} />
    </span>
  );
}

function LogFilters({ filters }: { filters: TransferFilters }) {
  const { t } = useTransfersTranslation();
  const entities = useLegalEntities();
  const { groups } = usePayGroups(filters.entity || null);
  const groupName = useGroupName();
  const monthLabel = useMonthLabel();
  const dates = useDateFormatters();
  const panel = useId();
  const [open, setOpen] = useState(false);
  const set = (change: Partial<TransferFilters>) => navigate(PAYROLL_PATHS.transfers(transferSearch({ ...filters, ...change })), { replace: true });
  const group = groups.find(({ id }) => id === filters.group);
  /** What is set, as it is said, and what takes it off again. A group or company whose name is not known yet is said by its kind. */
  const active: Array<{ key: string; text: string; off: Partial<TransferFilters> }> = [
    ...(filters.run ? [{ key: 'run', text: t('transfers.log.ofOneRun'), off: { run: '' } }] : []),
    ...(filters.entity ? [{ key: 'entity', text: entities.name(filters.entity) || t('runs.entity'), off: { entity: '', group: '' } }] : []),
    ...(filters.group ? [{ key: 'group', text: group ? groupName(group) : t('transfers.log.group'), off: { group: '' } }] : []),
    ...(filters.month ? [{ key: 'month', text: monthLabel(filters.month), off: { month: '' } }] : []),
    ...(filters.way ? [{ key: 'way', text: t(`transfers.way.${filters.way}`), off: { way: '' as const } }] : []),
    ...(filters.state ? [{ key: 'state', text: t(`transfers.state.${filters.state}`), off: { state: '' as const } }] : []),
    ...(filters.from ? [{ key: 'from', text: `${t('transfers.log.from')} ${dates.civil(filters.from)}`, off: { from: '' } }] : []),
    ...(filters.to ? [{ key: 'to', text: `${t('transfers.log.to')} ${dates.civil(filters.to)}`, off: { to: '' } }] : []),
  ];
  return (
    <div className="mb-4 flex flex-col gap-3">
      <div className="flex items-center justify-between gap-3">
        <LogSearch query={filters.q} onSearch={(q) => set({ q })} />
        <Button type="button" variant="outline" size="icon" className="max-md:size-11" aria-label={t('transfers.log.filter')} aria-expanded={open} aria-controls={panel} onClick={() => setOpen((was) => !was)}>
          <ListFilterIcon aria-hidden="true" />
        </Button>
      </div>
      <div id={panel} hidden={!open}>
        <div className="grid gap-4 sm:grid-cols-2 lg:grid-cols-4">
          {entities.list.length > 1 ? (
            <Field label={t('runs.entity')}>
              {(control) => (
                // A group belongs to one legal entity: another entity asks for the group again.
                <Select {...control} name="entity" value={filters.entity} onChange={({ target }) => set({ entity: target.value, group: '' })}>
                  <option value="">{t('runs.allEntities')}</option>
                  {entities.list.map(({ id }) => <option key={id} value={id}>{entities.name(id)}</option>)}
                </Select>
              )}
            </Field>
          ) : null}
          {groups.length > 1 ? (
            <Field label={t('transfers.log.group')}>
              {(control) => (
                <Select {...control} name="group" value={filters.group} onChange={({ target }) => set({ group: target.value })}>
                  <option value="">{t('view.all')}</option>
                  {groups.map((group) => <option key={group.id} value={group.id}>{groupName(group)}</option>)}
                </Select>
              )}
            </Field>
          ) : null}
          <Field label={t('runs.month')}>
            {(control) => (
              <Input {...control} type="month" name="month" value={filters.month} onChange={({ target }) => (target.value === '' || isMonth(target.value) ? set({ month: target.value }) : undefined)} />
            )}
          </Field>
          <Field label={t('transfers.log.way')}>
            {(control) => (
              <Select {...control} name="way" value={filters.way} onChange={({ target }) => set({ way: target.value as TransferFilters['way'] })}>
                <option value="">{t('view.all')}</option>
                {WAYS.filter((way) => way !== 'NO_WAY').map((way) => <option key={way} value={way}>{t(`transfers.way.${way}`)}</option>)}
              </Select>
            )}
          </Field>
          <Field label={t('transfers.log.state')}>
            {(control) => (
              <Select {...control} name="state" value={filters.state} onChange={({ target }) => set({ state: target.value as TransferState | '' })}>
                <option value="">{t('view.all')}</option>
                {TRANSFER_STATES.map((state) => <option key={state} value={state}>{t(`transfers.state.${state}`)}</option>)}
              </Select>
            )}
          </Field>
          <Field label={t('transfers.log.from')}>
            {(control) => <Input {...control} type="date" name="from" max={filters.to || undefined} value={filters.from} onChange={({ target }) => set({ from: target.value })} />}
          </Field>
          <Field label={t('transfers.log.to')}>
            {(control) => <Input {...control} type="date" name="to" min={filters.from || undefined} value={filters.to} onChange={({ target }) => set({ to: target.value })} />}
          </Field>
        </div>
      </div>
      {active.length > 0 || filters.q ? (
        <div className="flex flex-wrap items-center gap-2 text-sm">
          {active.length > 0 ? <span className="text-muted-foreground">{t('transfers.log.filteredBy')}</span> : null}
          {active.map(({ key, text, off }) => (
            <Button key={key} type="button" size="sm" variant="secondary" className="max-md:h-11" aria-label={t('transfers.log.drop', { name: text })} onClick={() => set(off)}>
              {text}
              <XIcon aria-hidden="true" />
            </Button>
          ))}
          <Button type="button" size="sm" variant="ghost" className="max-md:h-11" onClick={() => navigate(PAYROLL_PATHS.transfers(), { replace: true })}>
            {t('transfers.clear')}
          </Button>
          {filters.run ? (
            <Link href={PAYROLL_PATHS.payments(filters.run)} className="text-primary underline-offset-4 hover:underline max-md:inline-flex max-md:min-h-11 max-md:items-center">
              {t('transfers.log.toRun')}
            </Link>
          ) : null}
        </div>
      ) : null}
    </div>
  );
}

/** The end of the list: the next rows are read when it comes into sight; after a failure the button asks again. */
function MoreInSight({ list }: { list: Pick<ReturnType<typeof usePaged<Transfer>>, 'hasMore' | 'loadingMore' | 'moreFailure' | 'loadMore'> }) {
  const end = useRef<HTMLDivElement>(null);
  const load = useRef(list.loadMore);
  useEffect(() => {
    load.current = list.loadMore;
  });
  const ready = list.hasMore && !list.loadingMore && !list.moreFailure;
  useEffect(() => {
    if (!ready || !end.current || typeof IntersectionObserver === 'undefined') return;
    const seen = new IntersectionObserver((entries) => {
      if (!entries.some(({ isIntersecting }) => isIntersecting)) return;
      seen.disconnect();
      void load.current();
    });
    seen.observe(end.current);
    return () => seen.disconnect();
  }, [ready]);
  return (
    <div ref={end}>
      <LoadMore hasMore={list.hasMore} loading={list.loadingMore} failure={list.moreFailure} onClick={() => void list.loadMore()} />
    </div>
  );
}

type RowsProps = { items: readonly Transfer[]; menu: ReturnType<typeof useTransferSteps>['menu'] };

function WayAndNumber({ transfer }: { transfer: Transfer }) {
  const { t } = useTransfersTranslation();
  const Icon = WAY_ICON[transfer.way] ?? WAY_ICON.DIRECT;
  return (
    <span className="flex items-start gap-2">
      <Icon className="mt-0.5 size-4 shrink-0 text-muted-foreground" aria-hidden="true" />
      <span>
        <Link href={PAYROLL_PATHS.transfer(transfer.id)} className="font-medium text-primary underline-offset-4 hover:underline">
          {t(`transfers.way.${transfer.way}`)} <span className="sr-only">{t('transfers.number', { number: transfer.number })}</span>
        </Link>
        <span className="block text-xs font-normal text-muted-foreground" aria-hidden="true">
          <bdi dir="ltr">#{transfer.number}</bdi>
        </span>
      </span>
    </span>
  );
}

/** When it was paid, or is to be; a cancelled one keeps its day. */
function useDayOf() {
  const { t } = useTransfersTranslation();
  const dates = useDateFormatters();
  return ({ paid_on: paid, planned_on: planned }: Transfer): string | null => (paid ? dates.civil(paid) : planned ? t('transfers.plannedFor', { date: dates.civil(planned) }) : null);
}

/** A press on a row opens it, unless it was on something of the row itself. */
const onRow = (event: MouseEvent<HTMLElement>, transfer: Transfer) => {
  const row = event.currentTarget;
  const on = event.target as HTMLElement;
  // The menu of the row stands elsewhere in the page, and its presses come here all the same.
  if (row.contains(on) && !on.closest('a, button') && !window.getSelection()?.toString()) navigate(PAYROLL_PATHS.transfer(transfer.id));
};

function LogTable({ items, menu, onFile }: RowsProps & { onFile: (transfer: Transfer) => void }) {
  const { t } = useTransfersTranslation();
  const pick = usePick();
  const monthLabel = useMonthLabel();
  const dayOf = useDayOf();
  return (
    <TableRegion label={t('transfers.log.title')}>
      <table className="w-full text-sm">
        <caption className="sr-only">{t('transfers.log.title')}</caption>
        <thead className="bg-muted text-muted-foreground">
          <tr>
            <th scope="col" className={thClasses}>{t('transfers.log.way')}</th>
            <th scope="col" className={thClasses}>{t('transfers.log.run')}</th>
            <th scope="col" className={thClasses}>{t('transfers.log.state')}</th>
            <th scope="col" className={thClasses}>{t('transfers.log.day')}</th>
            <th scope="col" className={thClasses}>{t('transfers.log.people')}</th>
            <th scope="col" className={moneyClasses}>{t('transfers.log.amount')}</th>
            <th scope="col" className={thClasses}><span className="sr-only">{t('col.actions')}</span></th>
          </tr>
        </thead>
        <tbody>
          {items.map((transfer) => (
            <tr key={transfer.id} className="group cursor-pointer border-t border-border hover:bg-muted" onClick={(event) => onRow(event, transfer)}>
              <th scope="row" className={thClasses}><WayAndNumber transfer={transfer} /></th>
              <td className={tdClasses}>
                <Link href={PAYROLL_PATHS.payments(transfer.run_id)} className="text-primary underline-offset-4 hover:underline">
                  {pick(transfer.pay_group_name_ar, transfer.pay_group_name_en ?? '')}
                </Link>
                <span className="block text-xs text-muted-foreground">{monthLabel(transfer.month)}</span>
              </td>
              <td className={tdClasses}><TransferBadge state={transfer.state} /></td>
              <td className={tdClasses}>{dayOf(transfer) ?? '—'}</td>
              <td className={tdClasses}>{t('hs.count', { count: transfer.people })}</td>
              <td className={`${moneyClasses} font-semibold`}><Sar halalas={transfer.amount} unit /></td>
              <td className={tdClasses}>
                <span className="flex items-center justify-end gap-1 pointer-fine:opacity-0 pointer-fine:group-focus-within:opacity-100 pointer-fine:group-hover:opacity-100 pointer-fine:has-aria-expanded:opacity-100">
                  <Button asChild variant="ghost" size="icon" className="size-8 max-md:size-11">
                    <Link href={PAYROLL_PATHS.transfer(transfer.id)} aria-label={t('transfers.log.view', { number: transfer.number })}>
                      <EyeIcon aria-hidden="true" />
                    </Link>
                  </Button>
                  {canDo(transfer, 'EXPORT') ? (
                    <Button type="button" variant="ghost" size="icon" className="size-8 max-md:size-11" aria-label={t('transfers.log.fileOf', { number: transfer.number })} onClick={() => onFile(transfer)}>
                      <DownloadIcon aria-hidden="true" />
                    </Button>
                  ) : null}
                  {menu(transfer)}
                </span>
              </td>
            </tr>
          ))}
        </tbody>
      </table>
    </TableRegion>
  );
}

function LogCards({ items, menu }: RowsProps) {
  const { t } = useTransfersTranslation();
  const pick = usePick();
  const monthLabel = useMonthLabel();
  const dayOf = useDayOf();
  return (
    <ul aria-label={t('transfers.log.title')} className="flex flex-col gap-3">
      {items.map((transfer) => (
        <li key={transfer.id} className="flex flex-col gap-2 rounded-card border border-border bg-card p-3 text-sm">
          <div className="flex items-start justify-between gap-2">
            <WayAndNumber transfer={transfer} />
            {menu(transfer)}
          </div>
          <p className="flex flex-wrap items-baseline justify-between gap-2">
            <span>{t('hs.count', { count: transfer.people })}</span>
            <span className="text-base font-semibold"><Sar halalas={transfer.amount} unit /></span>
          </p>
          <p className="flex flex-wrap items-center gap-x-2 gap-y-1">
            <TransferBadge state={transfer.state} />
            <span className="text-xs text-muted-foreground">{[pick(transfer.pay_group_name_ar, transfer.pay_group_name_en ?? ''), monthLabel(transfer.month), dayOf(transfer)].filter(Boolean).join(' · ')}</span>
          </p>
        </li>
      ))}
    </ul>
  );
}
