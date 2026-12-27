import { CircleCheckIcon } from 'lucide-react';
import { Link } from '@/app/router';
import { PageHeader } from '@/components/common/PageHeader';
import { ApiFailureState, EmptyState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { useApiLoad } from '@/lib/apiResult';
import { usePermissions } from '@/lib/permissions';
import { usePick } from '@/modules/approvals/approvalsUi';
import { useMonthLabel } from '@/modules/time/timeUi';
import { mayCorrect } from './correctionModel';
import { PAYROLL_PATHS } from './paths';
import { payrollApi } from './payrollApi';
import type { UnderpaidSickLeave } from './payrollTypes';
import { Sar } from './payrollUi';
import { usePayrollTranslation } from './usePayrollTranslation';

/** On the payroll page: how many locked payslips took too much for a sick leave (T-0228). Nothing when there are none. */
export function UnderpaidSickLine() {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const { state } = useApiLoad(() => payrollApi.underpaidSickLeave(client), [client]);
  if (state.status === 'loading' || (state.status === 'failed' && (state.failure.kind === 'denied' || state.failure.code === 'NOT_FOUND'))) return null;
  const count = state.status === 'ready' ? state.data.items.length : null;
  if (count === 0) return null;
  return (
    <InlineMessage tone="warning" className="mb-6">
      <Link href={PAYROLL_PATHS.underpaidSick} className="font-medium underline underline-offset-4">
        {count === null ? t('sickReview.lineUnknown') : t('sickReview.line', { count })}
      </Link>
    </InlineMessage>
  );
}

/** `/payroll/underpaid-sick-leave`: employee, month, amount and why. It only lists; HR corrects each payslip. */
export function UnderpaidSickPage() {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const { state, reload } = useApiLoad(() => payrollApi.underpaidSickLeave(client), [client]);
  return (
    <>
      <PageHeader
        title={t('sickReview.title')}
        subtitle={
          <Link href={PAYROLL_PATHS.runs} className="text-primary underline-offset-4 hover:underline">
            {t('run.back')}
          </Link>
        }
      />
      <InlineMessage className="mb-6 flex flex-col gap-1">
        <p>{t('sickReview.why')}</p>
        <p>{t('sickReview.todo')}</p>
      </InlineMessage>
      {state.status === 'loading' ? (
        <LoadingState lines={5} />
      ) : state.status === 'failed' ? (
        <ApiFailureState failure={state.failure} onRetry={reload} />
      ) : state.data.items.length === 0 ? (
        <EmptyState icon={CircleCheckIcon} title={t('sickReview.emptyTitle')} description={t('sickReview.empty')} />
      ) : (
        <>
          <p className="mb-3 text-sm">
            {t('sickReview.total')} <strong><Sar halalas={state.data.total_difference} unit /></strong>
          </p>
          <ul className="flex flex-col gap-3">
            {state.data.items.map((item) => (
              <UnderpaidCard key={`${item.run_id}/${item.employee.id}`} item={item} />
            ))}
          </ul>
        </>
      )}
    </>
  );
}

function UnderpaidCard({ item }: { item: UnderpaidSickLeave }) {
  const { t } = usePayrollTranslation();
  const pick = usePick();
  const monthLabel = useMonthLabel();
  const { can } = usePermissions();
  const name = pick(item.employee.full_name_ar, item.employee.full_name_en);
  const month = monthLabel(item.month);
  const amounts = [
    ['taken', item.paid_deduction],
    ['countedNow', item.right_deduction],
    ['difference', item.difference],
  ] as const;
  return (
    <li className="flex flex-col gap-3 rounded-card border border-border bg-card p-4 sm:flex-row sm:items-center sm:justify-between">
      <div className="flex min-w-0 flex-1 flex-col gap-2 text-sm">
        <h2 className="text-base font-semibold break-words">
          {name}{' '}
          <bdi dir="ltr" className="font-mono text-sm font-normal text-muted-foreground">
            {item.employee.employee_code}
          </bdi>
          <span className="block text-sm font-normal text-muted-foreground">{month}</span>
        </h2>
        <dl className="flex flex-wrap gap-x-8 gap-y-2">
          {amounts.map(([key, halalas]) => (
            <div key={key}>
              <dt className="text-xs text-muted-foreground">{t(`sickReview.${key}`)}</dt>
              <dd className={key === 'difference' ? 'font-semibold' : undefined}><Sar halalas={halalas} unit /></dd>
            </div>
          ))}
        </dl>
        <p className="text-muted-foreground">{t(`sickReview.waits.${item.waits_for}`)}</p>
      </div>
      <div className="flex flex-wrap gap-2">
        {mayCorrect({ can }) ? (
          <Button asChild>
            <Link href={PAYROLL_PATHS.correct(item.run_id, item.employee.id)}>
              {t('sickReview.correct')} <span className="sr-only">({name}، {month})</span>
            </Link>
          </Button>
        ) : null}
        <Button asChild variant="outline">
          <Link href={PAYROLL_PATHS.payslip(item.run_id, item.employee.id)}>
            {t('sickReview.open')} <span className="sr-only">({name}، {month})</span>
          </Link>
        </Button>
      </div>
    </li>
  );
}
