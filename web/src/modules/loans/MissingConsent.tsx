import { CircleCheckIcon, CircleXIcon, ClockIcon } from 'lucide-react';
import { Link } from '@/app/router';
import { PageHeader } from '@/components/common/PageHeader';
import { ApiFailureState, EmptyState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { useApiLoad } from '@/lib/apiResult';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { Badge, usePick } from '@/modules/approvals/approvalsUi';
import { formatSar } from '@/modules/payroll/payrollModel';
import { useMyEmployee } from '@/modules/time/timeUi';
import { AskConsent } from './ConsentAnswers';
import { loansApi } from './loansApi';
import { percentOf } from './loansModel';
import { LoanStageBadge, useMonthLabel } from './loansUi';
import type { LoanMissingConsent } from './loanTypes';
import { LOANS_PATHS } from './paths';
import { useLoanTypeName } from './useLoanTypeName';
import { useLoansTranslation } from './useLoansTranslation';

/** On the list of all loans: how many run without a needed consent. Nothing when there are none or it is not his to see. */
export function MissingConsentLine() {
  const { t } = useLoansTranslation();
  const client = useApiClient();
  const { state } = useApiLoad(() => loansApi.missingConsent(client), [client]);
  if (state.status === 'loading' || (state.status === 'failed' && (state.failure.kind === 'denied' || state.failure.code === 'NOT_FOUND'))) return null;
  const count = state.status === 'ready' ? state.data.items.length : null;
  if (count === 0) return null;
  return (
    <InlineMessage tone="warning" className="mb-4">
      <Link href={LOANS_PATHS.missingConsent} className="font-medium underline underline-offset-4">
        {count === null ? t('missing.lineUnknown') : t('missing.line', { count })}
      </Link>
    </InlineMessage>
  );
}

/** `/loans/missing-consent` (T-0228): approved loans above the limit without the employee's consent, and those he refused. HR asks from here; nothing on a loan changes. */
export function MissingConsentPage() {
  const { t } = useLoansTranslation();
  const client = useApiClient();
  const { state, reload } = useApiLoad(() => loansApi.missingConsent(client), [client]);
  const me = useMyEmployee();
  // Until it is known who he is, asking is not offered: nobody asks himself.
  const myId = me.state.status === 'ready' ? me.state.data.employee_id : undefined;
  return (
    <>
      <PageHeader
        title={t('missing.title')}
        subtitle={
          <Link href={LOANS_PATHS.manage} className="text-primary underline-offset-4 hover:underline">
            {t('detail.back')}
          </Link>
        }
      />
      <InlineMessage className="mb-6 flex flex-col gap-1">
        <p>{t('missing.about')}</p>
        <p>{t('missing.todo')}</p>
      </InlineMessage>
      {state.status === 'loading' ? (
        <LoadingState lines={5} />
      ) : state.status === 'failed' ? (
        <ApiFailureState failure={state.failure} onRetry={reload} />
      ) : state.data.items.length === 0 ? (
        <EmptyState icon={CircleCheckIcon} title={t('missing.emptyTitle')} description={t('missing.empty')} />
      ) : (
        <ul className="flex flex-col gap-3">
          {state.data.items.map((item) => (
            <MissingCard key={item.loan_id} item={item} myId={myId} onChanged={reload} />
          ))}
        </ul>
      )}
    </>
  );
}

function MissingCard({
  item,
  myId,
  onChanged,
}: {
  item: LoanMissingConsent;
  /** The reader's own employee; undefined = not known. */
  myId: string | null | undefined;
  onChanged: () => void;
}) {
  const { t } = useLoansTranslation();
  const typeName = useLoanTypeName();
  const pick = usePick();
  const monthLabel = useMonthLabel();
  const name = pick(item.employee.full_name_ar, item.employee.full_name_en);
  const { can } = usePermissions();
  const { check } = item;
  const refused = check.state === 'REFUSED';
  const toAnswer = !refused && myId === item.employee.id;
  const mayAsk = !refused && myId !== undefined && !toAnswer && can(PERMISSION.loansRequestOnBehalf);
  const way = toAnswer
    ? { href: LOANS_PATHS.consent(item.loan_id), label: 'consent.toAnswer' }
    : refused
      ? { href: LOANS_PATHS.loan(item.loan_id), label: 'missing.openLoan' }
      : { href: LOANS_PATHS.loanPapers(item.loan_id), label: 'consent.toPapers' };
  return (
    <li className="flex flex-col gap-3 rounded-card border border-border bg-card p-4 sm:flex-row sm:items-center sm:justify-between">
      <div className="flex min-w-0 flex-col gap-1.5 text-sm">
        <h2 className="text-base font-semibold break-words">
          <Link href={LOANS_PATHS.loan(item.loan_id)} className="text-primary underline-offset-4 hover:underline">
            {name}
          </Link>{' '}
          <bdi dir="ltr" className="font-mono text-sm font-normal text-muted-foreground">
            {item.employee.employee_code}
          </bdi>
        </h2>
        <p className="flex flex-wrap items-center gap-2">
          {typeName(item)} <LoanStageBadge stage={item.stage} />
          <Badge tone={refused ? 'danger' : 'warning'} icon={refused ? CircleXIcon : ClockIcon}>
            {t(refused ? 'missing.saidNo' : 'missing.noAnswer')}
          </Badge>
        </p>
        {check.share_band === null ? null : (
          <p>
            {t(check.together === null || check.share_bp === null ? 'consent.takes.shareOnly' : 'consent.takes.staff', {
              amount: check.together === null ? '' : formatSar(check.together),
              month: monthLabel(check.month),
              share: percentOf(check.share_bp),
              band: t(`consent.band.${check.share_band}`),
              limit: percentOf(check.limit_bp),
            })}
          </p>
        )}
        <p className="text-muted-foreground">{t('missing.open', { amount: formatSar(item.open_amount) })}</p>
        {refused ? (
          <p className="font-medium">{t(`consent.refused.${item.stage === 'AWAITING_PAYOUT' ? 'AWAITING_PAYOUT' : 'REPAYING'}.staff`)}</p>
        ) : item.stage === 'AWAITING_PAYOUT' ? (
          <p className="font-medium text-warning-fg">{t('missing.payoutStopped')}</p>
        ) : null}
        {check.ticked_for_him ? <p className="text-muted-foreground">{t('consent.ticked')}</p> : null}
      </div>
      <div className="flex flex-col gap-2 text-sm sm:max-w-64 sm:shrink-0">
        {mayAsk ? <AskConsent loanId={item.loan_id} name={name} onChanged={onChanged} /> : null}
        <Button asChild size="sm" variant="outline" className="self-start max-sm:h-11">
          <Link href={way.href}>
            {t(way.label)} <span className="sr-only">({name})</span>
          </Link>
        </Button>
      </div>
    </li>
  );
}
