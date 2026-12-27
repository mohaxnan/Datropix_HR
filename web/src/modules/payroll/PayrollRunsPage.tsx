import { BanknoteIcon, PlusIcon } from 'lucide-react';
import { useState } from 'react';
import { Link, navigate, useLocationSearch } from '@/app/router';
import { PageHeader } from '@/components/common/PageHeader';
import { ApiFailureState, EmptyState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Field, Input, Select } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi } from '@/lib/apiResult';
import { useTodayCivilDate } from '@/lib/date';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { FormDialog, LoadMore, Notice, TableRegion } from '@/modules/approvals/approvalsUi';
import { usePaged } from '@/modules/approvals/usePaged';
import { monthOf } from '@/modules/leave/leaveModel';
import { useMonthLabel } from '@/modules/time/timeUi';
import { useDeletedRun } from './DeleteRun';
import { MonthCard } from './MonthCard';
import { PAYROLL_PATHS, isMonth, readRunsQuery } from './paths';
import { RunPaymentState } from './payments/paymentsUi';
import { monthOrderRefusal } from './skip/skipModel';
import { payrollApi } from './payrollApi';
import type { PayrollRun, RunStatus } from './payrollTypes';
import { PhoneNet, RunStatusBadge, Sar, moneyClasses, tdClasses, thClasses, useLegalEntities } from './payrollUi';
import { UnderpaidSickLine } from './UnderpaidSickLeave';
import { usePayrollTranslation } from './usePayrollTranslation';
import { WaitingMoneyLines } from './waiting/OpenSalaries';

/** `/payroll/runs` — the monthly runs per legal entity, newest first; "New run" for one entity + month. */
export function PayrollRunsPage() {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const permissions = usePermissions();
  const search = useLocationSearch();
  const { entity, newMonth } = readRunsQuery(search);
  const today = useTodayCivilDate();
  const mayManage = permissions.can(PERMISSION.payrollRunManage);
  const entities = useLegalEntities();
  const monthLabel = useMonthLabel();
  const deleted = useDeletedRun();
  const [month, setMonth] = useState('');
  const [creating, setCreating] = useState(mayManage && newMonth !== null);
  const list = usePaged((cursor) => payrollApi.listRuns(client, { legal_entity_id: entity ?? undefined, cursor }), [client, entity]);

  const shown = list.items.filter((run) => !month || run.month === month);
  const caption = t('runs.caption');

  return (
    <>
      <PageHeader
        title={t('runs.title')}
        subtitle={t('runs.subtitle')}
        actions={
          mayManage ? (
            <Button type="button" onClick={() => setCreating(true)}>
              <PlusIcon aria-hidden="true" />
              {t('runs.new')}
            </Button>
          ) : null
        }
      />
      {permissions.can(PERMISSION.payrollRunRead) ? <UnderpaidSickLine /> : null}
      <WaitingMoneyLines />
      <Notice text={deleted ? t('drop.done', { month: monthLabel(deleted.month), entity: entities.name(deleted.legal_entity_id) }) : null} />
      {permissions.can(PERMISSION.payrollRunRead) ? (
        <MonthCard
          month={monthOf(today)}
          entities={entities.list.filter(({ id }) => !entity || id === entity).map(({ id }) => ({ id, name: entities.name(id) }))}
        />
      ) : null}
      <div className="mb-4 grid gap-4 sm:grid-cols-2 lg:max-w-2xl">
        <Field label={t('runs.entity')}>
          {(control) => (
            <Select
              {...control}
              value={entity ?? ''}
              onChange={(event) =>
                navigate(event.target.value ? `${PAYROLL_PATHS.runs}?entity=${event.target.value}` : PAYROLL_PATHS.runs, {
                  replace: true,
                })
              }
            >
              <option value="">{t('runs.allEntities')}</option>
              {entities.list.map((item) => (
                <option key={item.id} value={item.id}>
                  {entities.name(item.id)}
                </option>
              ))}
            </Select>
          )}
        </Field>
        <Field label={t('runs.month')} hint={t('runs.monthHint')}>
          {(control) => (
            <Input {...control} type="month" value={month} onChange={(event) => setMonth(event.target.value)} />
          )}
        </Field>
      </div>

      {list.state.status === 'loading' ? (
        <LoadingState lines={6} />
      ) : list.state.status === 'failed' ? (
        <ApiFailureState failure={list.state.failure} onRetry={list.reload} />
      ) : shown.length === 0 ? (
        <EmptyState
          icon={BanknoteIcon}
          title={month ? t('runs.emptyMonthTitle') : t('runs.emptyTitle')}
          description={mayManage ? t('runs.emptyManage') : t('runs.empty')}
          action={
            mayManage ? (
              <Button type="button" variant="outline" onClick={() => setCreating(true)}>
                {t('runs.new')}
              </Button>
            ) : undefined
          }
        />
      ) : (
        <>
          <TableRegion label={caption}>
            <table className="w-full text-sm">
              <caption className="sr-only">{caption}</caption>
              <thead className="bg-muted text-muted-foreground">
                <tr>
                  <th scope="col" className={thClasses}>{t('col.month')}</th>
                  <th scope="col" className={thClasses}>{t('col.entity')}</th>
                  <th scope="col" className={thClasses}>{t('col.status')}</th>
                  <th scope="col" className={moneyClasses}>{t('col.employees')}</th>
                  <th scope="col" className={moneyClasses}>{t('col.grossSar')}</th>
                  <th scope="col" className={moneyClasses}>{t('col.netSar')}</th>
                  <th scope="col" className={thClasses}>{t('payments.one')}</th>
                  <th scope="col" className={moneyClasses}>{t('col.warnings')}</th>
                </tr>
              </thead>
              <tbody>
                {shown.map((run) => (
                  <tr key={run.id} className="border-t border-border">
                    <th scope="row" className={thClasses}>
                      <Link
                        href={PAYROLL_PATHS.run(run.id)}
                        className="text-primary underline-offset-4 hover:underline max-md:inline-flex max-md:min-h-11 max-md:items-center"
                      >
                        {monthLabel(run.month)}
                      </Link>
                      {/* On a phone the net column is off the screen: it is said under the month. */}
                      {run.calculated_at ? <PhoneNet halalas={run.net_total} /> : null}
                      <span className="block text-xs font-normal md:hidden"><Payment run={run} /></span>
                    </th>
                    <td className={tdClasses}>{entities.name(run.legal_entity_id)}</td>
                    <td className={tdClasses}>
                      <RunStatusBadge status={run.status} />
                      {run.status === 'SKIPPED' && run.skip_reason ? (
                        <span className="mt-1 block text-xs text-muted-foreground" dir="auto">
                          <span className="sr-only">{t('skip.page.reason')}: </span>
                          {run.skip_reason}
                        </span>
                      ) : null}
                    </td>
                    <td className={moneyClasses}>{run.employee_count}</td>
                    <td className={moneyClasses}>{run.calculated_at ? <Sar halalas={run.gross_total} /> : '—'}</td>
                    <td className={moneyClasses}>{run.calculated_at ? <Sar halalas={run.net_total} /> : '—'}</td>
                    <td className={tdClasses}><Payment run={run} /></td>
                    <td className={`${moneyClasses} ${run.warning_count > 0 ? 'font-semibold text-warning-fg' : ''}`}>
                      {run.warning_count}
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </TableRegion>
          <LoadMore hasMore={list.hasMore} loading={list.loadingMore} failure={list.moreFailure} onClick={() => void list.loadMore()} />
        </>
      )}

      {creating ? (
        <NewRunDialog
          entities={entities.list.map((item) => ({ id: item.id, name: entities.name(item.id) }))}
          // With several entities HR chooses: a run of the wrong one is easy to miss (walk 8).
          defaultEntity={entity ?? (entities.list.length === 1 ? entities.list[0]!.id : '')}
          defaultMonth={newMonth}
          onClose={() => {
            setCreating(false);
            // The link asked for it once; a reload must not open it again.
            if (newMonth) navigate(entity ? `${PAYROLL_PATHS.runs}?entity=${entity}` : PAYROLL_PATHS.runs, { replace: true });
          }}
          onCreated={(run) => navigate(PAYROLL_PATHS.run(run.id))}
        />
      ) : null}
    </>
  );
}

/** The statuses a 409 detail may name (its code is the status of the run in the way). */
const KNOWN_STATUSES: readonly RunStatus[] = ['DRAFT', 'CALCULATED', 'REVIEWED', 'APPROVED', 'LOCKED', 'SKIPPED'];
const isRunStatus = (code: string): code is RunStatus => (KNOWN_STATUSES as readonly string[]).includes(code);

/** A sent run in the way cannot be skipped (WAS_SENT): only its approval and lock lead on (u831-4). */
function monthOrderKey(order: NonNullable<ReturnType<typeof monthOrderRefusal>>): string {
  if (order.kind === 'earlier') return 'runs.error.earlier';
  return order.status === 'REVIEWED' || order.status === 'APPROVED' ? 'runs.error.previousSent' : 'runs.error.previous';
}

/** Who is still due in a locked month, with the way there: an old month that is not finished stands out (T-0150). */
function Payment({ run }: { run: PayrollRun }) {
  const { t } = usePayrollTranslation();
  if (!run.payment) return <span className="max-md:hidden">—</span>;
  if (run.payment.state === 'NOT_TRACKED') return <RunPaymentState payment={run.payment} />;
  return (
    <Link href={PAYROLL_PATHS.payments(run.id)} className="underline-offset-4 hover:underline max-md:inline-flex max-md:min-h-11 max-md:items-center">
      <span className="sr-only">{t('payments.open')}</span> <RunPaymentState payment={run.payment} />
    </Link>
  );
}

function NewRunDialog({
  entities,
  defaultEntity,
  defaultMonth,
  onClose,
  onCreated,
}: {
  entities: ReadonlyArray<{ id: string; name: string }>;
  defaultEntity: string;
  /** Null: this month. */
  defaultMonth: string | null;
  onClose: () => void;
  onCreated: (run: PayrollRun) => void;
}) {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const today = useTodayCivilDate();
  const monthLabel = useMonthLabel();
  const [entityId, setEntityId] = useState(defaultEntity);
  const [month, setMonth] = useState(() => defaultMonth ?? monthOf(today));
  const [errors, setErrors] = useState<{ entity?: string; month?: string }>({});
  /** The month is out of order (T-0244 S5): which month is in the way, and its status. */
  const [order, setOrder] = useState<ReturnType<typeof monthOrderRefusal>>(null);
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);

  async function submit() {
    const next: typeof errors = {};
    if (!entityId) next.entity = 'form.required';
    if (!isMonth(month)) next.month = 'form.required';
    else if (month > monthOf(today)) next.month = 'runs.error.future';
    setErrors(next);
    setOrder(null);
    if (Object.keys(next).length > 0) return true;
    setSaving(true);
    setFailure(null);
    const outcome = await callApi(() => payrollApi.createRun(client, { legal_entity_id: entityId, month }));
    setSaving(false);
    if (outcome.ok) {
      onCreated(outcome.data);
      return false;
    }
    const outOfOrder = monthOrderRefusal(outcome.failure);
    if (outOfOrder) {
      setOrder(outOfOrder);
      setErrors({ month: monthOrderKey(outOfOrder) });
      return true;
    }
    if (outcome.failure.code === 'CONFLICT' || outcome.failure.details.some((detail) => detail.code === 'DUPLICATE')) {
      setErrors({ month: 'runs.error.exists' });
      return true;
    }
    setFailure(outcome.failure);
    return false;
  }

  return (
    <FormDialog
      title={t('runs.newTitle')}
      description={t('runs.newHint')}
      saving={saving}
      failure={failure}
      hasErrors={Object.keys(errors).length > 0}
      onClose={onClose}
      onSubmit={submit}
      submitLabel={t('runs.create')}
    >
      <Field label={t('runs.entity')} required error={errors.entity ? t(errors.entity) : undefined}>
        {(control) => (
          <Select {...control} value={entityId} onChange={(event) => {
              setEntityId(event.target.value);
              // Another entity may have no run in this month yet.
              setErrors({});
            }}
          >
            <option value="">{t('runs.pickEntity')}</option>
            {entities.map((item) => (
              <option key={item.id} value={item.id}>
                {item.name}
              </option>
            ))}
          </Select>
        )}
      </Field>
      <Field
        label={t('runs.month')}
        required
        error={
          errors.month
            ? t(errors.month, {
                month: order?.month ? monthLabel(order.month) : t(order?.kind === 'earlier' ? 'runs.error.laterMonth' : 'runs.error.earlierMonth'),
                status: order?.status && isRunStatus(order.status) ? t(`status.${order.status}`) : t('runs.error.notClosed'),
              })
            : undefined
        }
      >
        {(control) => (
          <Input
            {...control}
            type="month"
            value={month}
            max={monthOf(today)}
            onChange={(event) => {
              setMonth(event.target.value);
              setErrors(({ entity }) => (entity ? { entity } : {}));
            }}
          />
        )}
      </Field>
    </FormDialog>
  );
}
