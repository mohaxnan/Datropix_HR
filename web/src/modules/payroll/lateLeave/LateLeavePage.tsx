import { CircleCheckIcon } from 'lucide-react';
import { useEffect, useRef, useState } from 'react';
import { Link, navigate, useLocationSearch } from '@/app/router';
import { PageHeader } from '@/components/common/PageHeader';
import { ApiFailureState, EmptyState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Field, InlineMessage, Input, Select } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { useDateFormatters } from '@/lib/date';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { NotFoundPage } from '@/modules/home/NotFoundPage';
import { LoadMore, Ltr, usePick } from '@/modules/approvals/approvalsUi';
import { usePaged } from '@/modules/approvals/usePaged';
import { useMonthLabel } from '@/modules/time/timeUi';
import { mayCorrect } from '../correctionModel';
import { FormSwitch } from '../landing/parts';
import { PAYROLL_PATHS, isMonth } from '../paths';
import { payrollApi } from '../payrollApi';
import { Sar, useLegalEntities } from '../payrollUi';
import { usePayrollTranslation } from '../usePayrollTranslation';
import { usePayrunTranslation } from '../usePayrunTranslation';
import { DifferenceSums, NameFilter } from '../waiting/OpenDifferences';
import { filtersSearch, hasFilter } from '../waiting/waitingModel';
import { LeaveDialog, TakeBackDialog } from './LateLeaveDialogs';
import { type DayRange, type LateLeave, type LateLeaveFilters, type LateLeavePage as Page, type Moved, lateLeaveQuery, paidRangesOf, paidWay, rangesOf, readLateLeaveFilters } from './lateLeaveModel';

/** `/payroll/late-unpaid-leave` (T-0294, T-0153): salaries whose unpaid or paid leave changed after the lock; HR corrects each payslip or leaves it with a reason. */
export function LateLeavePage() {
  return usePermissions().can(PERMISSION.payrollRunRead) ? <AllLateLeave /> : <NotFoundPage />;
}

interface Said {
  tone: 'success' | 'warning';
  text: string;
}

function AllLateLeave() {
  const { t } = usePayrollTranslation();
  const { t: late } = usePayrunTranslation();
  const client = useApiClient();
  const pick = usePick();
  const search = useLocationSearch();
  const filters = readLateLeaveFilters(search);
  const entities = useLegalEntities();
  const list = usePaged((cursor) => payrollApi.lateUnpaidLeave(client, { ...lateLeaveQuery(filters), cursor }), [client, search]);
  // The sums of the first page cover every page (the contract).
  const first = list.state.status === 'ready' ? (list.state.data as Page) : null;
  const [asked, setAsked] = useState<LateLeave | null>(null);
  const [said, setSaid] = useState<Said | null>(null);
  const saidRef = useRef<HTMLDivElement>(null);
  const { state, ...others } = filters;
  const left = state === 'LEFT';
  const person = filters.employee ? list.items[0]?.employee : undefined;

  // The row, and the button in it, may be gone: the keyboard goes on from what was done.
  useEffect(() => {
    if (said) saidRef.current?.focus();
  }, [said]);

  function set(change: Partial<LateLeaveFilters>) {
    setSaid(null);
    navigate(`${PAYROLL_PATHS.lateUnpaidLeave()}${filtersSearch({ ...filters, ...change })}`, { replace: true });
  }
  function done(next: Said) {
    setAsked(null);
    setSaid(next);
    list.reload();
  }
  const moved = (why: Moved) => done({ tone: 'warning', text: late(`lateLeave.moved.${why}`) });

  return (
    <>
      <PageHeader title={late('lateLeave.title')} subtitle={late('lateLeave.subtitle')} />
      <p className="mb-4 text-sm">
        <Link href={PAYROLL_PATHS.runs} className="text-primary underline-offset-4 hover:underline">
          {t('run.back')}
        </Link>
      </p>
      <InlineMessage className="mb-4 flex flex-col gap-1">
        <p>{late('lateLeave.todo')}</p>
        <p>{late('lateLeave.amountAbout')}</p>
      </InlineMessage>
      <div ref={saidRef} role="status" tabIndex={-1} className="outline-none empty:hidden">
        {said ? (
          <InlineMessage tone={said.tone} className="mb-4">
            {said.text}
          </InlineMessage>
        ) : null}
      </div>
      {filters.employee ? (
        <InlineMessage tone="info" className="mb-4">
          {person ? late('lateLeave.ofPerson', { name: pick(person.full_name_ar, person.full_name_en) }) : late('lateLeave.ofOnePerson')}{' '}
          <Link href={PAYROLL_PATHS.lateUnpaidLeave()} className="font-medium underline underline-offset-4">
            {t('waiting.showAll')}
          </Link>
        </InlineMessage>
      ) : null}
      <div className="mb-4">
        <FormSwitch
          label={late('lateLeave.state.label')}
          value={left ? 'LEFT' : 'OPEN'}
          options={[
            { value: 'OPEN', label: late('lateLeave.state.OPEN') },
            { value: 'LEFT', label: late('lateLeave.state.LEFT') },
          ]}
          onChange={(next) => set({ state: next === 'LEFT' ? 'LEFT' : '' })}
        />
      </div>
      <div className="mb-4 grid gap-4 sm:grid-cols-2 lg:grid-cols-4">
        {entities.list.length > 1 ? (
          <Field label={t('runs.entity')}>
            {(control) => (
              <Select {...control} name="entity" value={filters.entity} onChange={({ target }) => set({ entity: target.value })}>
                <option value="">{t('runs.allEntities')}</option>
                {entities.list.map(({ id }) => (
                  <option key={id} value={id}>
                    {entities.name(id)}
                  </option>
                ))}
              </Select>
            )}
          </Field>
        ) : null}
        <Field label={late('lateLeave.month')}>
          {(control) => <Input {...control} type="month" name="month" value={filters.month} onChange={({ target }) => (target.value === '' || isMonth(target.value) ? set({ month: target.value }) : undefined)} />}
        </Field>
        <NameFilter key={filters.q} value={filters.q} onSearch={(q) => set({ q })} />
      </div>
      {list.state.status === 'loading' ? (
        <LoadingState lines={6} />
      ) : list.state.status === 'failed' ? (
        <ApiFailureState failure={list.state.failure} onRetry={list.reload} />
      ) : list.items.length === 0 ? (
        hasFilter(others) ? (
          <EmptyState icon={CircleCheckIcon} title={late('lateLeave.noneFoundTitle')} description={t('waiting.noneFound')} />
        ) : (
          <EmptyState icon={CircleCheckIcon} title={late(left ? 'lateLeave.emptyLeftTitle' : 'lateLeave.emptyTitle')} description={late(left ? 'lateLeave.emptyLeft' : 'lateLeave.empty')} />
        )
      ) : (
        <>
          {first ? <DifferenceSums sum={first.sum} byHand={late('lateLeave.byHand')} /> : null}
          <ul aria-label={late('lateLeave.title')} className="divide-y divide-border rounded-card border border-border bg-card">
            {list.items.map((item) => (
              <Row key={`${item.run_id}/${item.employee.id}`} item={item} entity={entities.list.length > 1 ? entities.name(item.legal_entity_id) : null} onAsk={() => { setSaid(null); setAsked(item); }} />
            ))}
          </ul>
          <LoadMore hasMore={list.hasMore} loading={list.loadingMore} failure={list.moreFailure} onClick={() => void list.loadMore()} />
        </>
      )}
      {asked?.state === 'OPEN' ? <LeaveDialog item={asked} onClose={() => setAsked(null)} onDone={(text) => done({ tone: 'success', text })} onMoved={moved} /> : null}
      {asked?.state === 'LEFT' ? <TakeBackDialog item={asked} onClose={() => setAsked(null)} onDone={(text) => done({ tone: 'success', text })} onMoved={moved} /> : null}
    </>
  );
}

/** One salary: whose, which days, what it took of them and what is right, what that is worth and for whom, and the answers. */
function Row({ item, entity, onAsk }: { item: LateLeave; /** null = the company has only one. */ entity: string | null; onAsk: () => void }) {
  const { t } = usePayrollTranslation();
  const { t: late } = usePayrunTranslation();
  const pick = usePick();
  const dates = useDateFormatters();
  const monthLabel = useMonthLabel();
  const { can } = usePermissions();
  const name = pick(item.employee.full_name_ar, item.employee.full_name_en);
  const month = monthLabel(item.month);
  const mayAnswer = can(PERMISSION.payrollRunManage) && !item.own_record;
  const whose = <span className="sr-only">({name}، {month})</span>;
  const daysOf = ({ from, to }: DayRange) => (from === to ? dates.civil(from) : t('payMonth.days', { from: dates.civil(from), until: dates.civil(to) }));
  const part = (x100: number) => (x100 === 0 ? late('lateLeave.part.none') : x100 === 100 ? late('lateLeave.part.whole') : x100 === 50 ? late('lateLeave.part.half') : t('payslip.days', { count: x100 / 100 }));
  return (
    <li className="grid gap-3 p-4 md:grid-cols-4">
      <p className="text-sm">
        <span className="font-semibold">{name}</span>
        <span className="block text-xs text-muted-foreground">
          <Ltr>{item.employee.employee_code}</Ltr>
        </span>
        <span className="block text-muted-foreground">{late('lateLeave.salaryOf', { month })}</span>
        {entity ? <span className="block text-xs text-muted-foreground">{entity}</span> : null}
      </p>
      <div className="flex flex-col gap-2 text-sm md:col-span-3">
        <p className={item.amount !== null && item.amount < 0 ? 'font-semibold text-warning-fg' : 'font-semibold'}>
          {item.amount === null ? (
            <span className="font-normal text-muted-foreground">{late('lateLeave.noAmount')}</span>
          ) : item.amount === 0 ? (
            late('lateLeave.noEffect')
          ) : (
            <>
              {t(item.amount > 0 ? 'waiting.diff.forHim' : 'waiting.diff.againstHim')} <Sar halalas={Math.abs(item.amount)} unit />
            </>
          )}
        </p>
        <ul aria-label={late('lateLeave.days')} className="flex flex-col gap-1">
          {rangesOf(item.days).map((range) => (
            <li key={range.from}>
              {daysOf(range)}
              <span className="block text-muted-foreground">{late(range.from === range.to ? 'lateLeave.dayWas' : 'lateLeave.daysWere', { taken: part(range.taken), due: part(range.due) })}</span>
            </li>
          ))}
          {paidRangesOf(item.paid_days).map((range) => (
            <li key={`paid ${range.from}`} data-paid-leave="">
              {daysOf(range)}
              <span className="block text-muted-foreground">
                {late(range.from === range.to ? 'lateLeave.paidWas' : 'lateLeave.paidWere', { then: part(range.taken), now: part(range.due) })} {late(`lateLeave.paidWay.${paidWay(range)}`)}
              </span>
            </li>
          ))}
        </ul>
        {item.left ? (
          <div className="rounded-input bg-muted px-3.5 py-2">
            <p className="wrap-anywhere">
              {late('lateLeave.reason')}: <bdi>{item.left.reason}</bdi>
            </p>
            <p className="text-xs text-muted-foreground">
              {item.left.by ? late('lateLeave.leftBy', { name: pick(item.left.by.full_name_ar, item.left.by.full_name_en), at: dates.instant(item.left.at) }) : dates.instant(item.left.at)}
            </p>
          </div>
        ) : (
          <p className="text-xs text-muted-foreground">{late(`lateLeave.waits.${item.amount === 0 ? 'NOTHING' : item.waits_for}`)}</p>
        )}
        {item.own_record ? <p className="text-xs text-muted-foreground">{late('lateLeave.own')}</p> : null}
        <div className="mt-1 flex flex-wrap gap-2">
          {item.state === 'OPEN' && !item.own_record && mayCorrect({ can }) ? (
            <Button asChild size="sm" className="max-md:h-11">
              <Link href={PAYROLL_PATHS.correct(item.run_id, item.employee.id)}>
                {t('sickReview.correct')} {whose}
              </Link>
            </Button>
          ) : null}
          {mayAnswer ? (
            <Button type="button" variant="outline" size="sm" className="max-md:h-11" aria-haspopup="dialog" onClick={onAsk}>
              {late(item.state === 'OPEN' ? 'lateLeave.leave.open' : 'lateLeave.back.open')} {whose}
            </Button>
          ) : null}
          <Button asChild variant="outline" size="sm" className="max-md:h-11">
            <Link href={PAYROLL_PATHS.payslip(item.run_id, item.employee.id)}>
              {t('sickReview.open')} {whose}
            </Link>
          </Button>
        </div>
      </div>
    </li>
  );
}
