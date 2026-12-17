import { WalletIcon } from 'lucide-react';
import { PageHeader } from '@/components/common/PageHeader';
import { ApiFailureState, EmptyState, LoadingState, SaveFailureMessage } from '@/components/states';
import { useApiClient } from '@/lib/api';
import { useDateFormatters } from '@/lib/date';
import { useIsWide } from '@/lib/useIsWide';
import { LoadMore, TableRegion } from '@/modules/approvals/approvalsUi';
import { usePaged } from '@/modules/approvals/usePaged';
import { Sar } from '@/modules/payroll/payrollUi';
import { useMonthLabel } from '@/modules/time/timeUi';
import { meApi } from './meApi';
import type { MyPayslipItem } from './meTypes';
import { PayslipDownloadButton, usePayslipDownload } from './meUi';
import { SalaryAnswer } from './SalaryAnswer';
import { useMeTranslation } from './useMeTranslation';

const th = 'px-3 py-2.5 text-start font-medium';
const td = 'px-3 py-2.5 text-start align-top';
const money = 'px-3 py-2.5 text-end align-top tabular-nums whitespace-nowrap';

/**
 * `/me/payslips` — my payslips of LOCKED months (newest first) with the PDF download. On a phone
 * each month is a card (T-0150).
 */
export function MyPayslipsPage() {
  const { t } = useMeTranslation();
  const client = useApiClient();
  const dates = useDateFormatters();
  const monthLabel = useMonthLabel();
  const list = usePaged((cursor) => meApi.payslips(client, { cursor }), [client]);
  const downloads = usePayslipDownload();
  const caption = t('payslips.caption');
  const wide = useIsWide();
  const download = (slip: MyPayslipItem) => (
    <>
      <PayslipDownloadButton monthLabel={monthLabel(slip.month)} busy={downloads.busy === slip.run_id} onClick={() => void downloads.download(slip)} />
      {downloads.failed?.runId === slip.run_id ? (
        <div className="mt-2">
          <SaveFailureMessage failure={downloads.failed.failure} />
        </div>
      ) : null}
    </>
  );

  return (
    <>
      <PageHeader title={t('payslips.pageTitle')} subtitle={t('payslips.pageSubtitle')} />
      {list.state.status === 'loading' ? (
        <LoadingState lines={5} />
      ) : list.state.status === 'failed' ? (
        <ApiFailureState failure={list.state.failure} onRetry={list.reload} />
      ) : list.items.length === 0 ? (
        <EmptyState icon={WalletIcon} title={t('payslips.emptyTitle')} description={t('payslips.empty')} />
      ) : (
        <>
          {wide ? null : (
            <ul aria-label={caption} className="flex flex-col gap-3">
              {list.items.map((slip) => (
                <li key={slip.run_id} className="flex flex-col gap-2 rounded-card border border-border bg-card p-4 text-sm">
                  <p className="flex flex-wrap items-baseline justify-between gap-2">
                    <span className="font-medium">{monthLabel(slip.month)}</span>
                    <span className="text-lg font-semibold">
                      <Sar halalas={slip.net_amount} unit />
                    </span>
                  </p>
                  <SalaryAnswer slip={slip} />
                  <p className="flex flex-wrap gap-x-4 text-xs text-muted-foreground">
                    <span>{t('payslips.colGross')} <Sar halalas={slip.gross_amount} /></span>
                    <span>{t('payslips.colDeductions')} <Sar halalas={slip.deduction_amount} /></span>
                  </p>
                  <div>{download(slip)}</div>
                </li>
              ))}
            </ul>
          )}
          {wide ? <TableRegion label={caption}>
            <table className="w-full text-sm">
              <caption className="sr-only">{caption}</caption>
              <thead className="bg-muted text-muted-foreground">
                <tr>
                  <th scope="col" className={th}>{t('payslips.colMonth')}</th>
                  <th scope="col" className={money}>{t('payslips.colGross')}</th>
                  <th scope="col" className={money}>{t('payslips.colDeductions')}</th>
                  <th scope="col" className={money}>{t('payslips.colNet')}</th>
                  <th scope="col" className={th}>{t('payslips.colActions')}</th>
                </tr>
              </thead>
              <tbody>
                {list.items.map((slip) => {
                  const label = monthLabel(slip.month);
                  return (
                    <tr key={slip.run_id} className="border-t border-border">
                      <th scope="row" className={th}>
                        {label}
                        <span className="block text-xs font-normal text-muted-foreground">
                          {t('payslips.period', { from: dates.civil(slip.period_start), to: dates.civil(slip.period_end) })}
                        </span>
                        <div className="max-w-80 whitespace-normal"><SalaryAnswer slip={slip} /></div>
                      </th>
                      <td className={money}>
                        <Sar halalas={slip.gross_amount} />
                      </td>
                      <td className={money}>
                        <Sar halalas={slip.deduction_amount} />
                      </td>
                      <td className={`${money} font-semibold`}>
                        <Sar halalas={slip.net_amount} unit />
                      </td>
                      <td className={td}>
                        {download(slip)}
                      </td>
                    </tr>
                  );
                })}
              </tbody>
            </table>
          </TableRegion> : null}
          <LoadMore hasMore={list.hasMore} loading={list.loadingMore} failure={list.moreFailure} onClick={() => void list.loadMore()} />
        </>
      )}
    </>
  );
}
