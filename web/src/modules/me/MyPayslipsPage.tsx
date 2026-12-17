import { WalletIcon } from 'lucide-react';
import { PageHeader } from '@/components/common/PageHeader';
import { ApiFailureState, EmptyState, LoadingState, SaveFailureMessage } from '@/components/states';
import { useApiClient } from '@/lib/api';
import { useDateFormatters } from '@/lib/date';
import { LoadMore, TableRegion } from '@/modules/approvals/approvalsUi';
import { usePaged } from '@/modules/approvals/usePaged';
import { Sar } from '@/modules/payroll/payrollUi';
import { useMonthLabel } from '@/modules/time/timeUi';
import { meApi } from './meApi';
import { PayslipDownloadButton, usePayslipDownload } from './meUi';
import { useMeTranslation } from './useMeTranslation';

const th = 'px-3 py-2.5 text-start font-medium';
const td = 'px-3 py-2.5 text-start align-top';
const money = 'px-3 py-2.5 text-end align-top tabular-nums whitespace-nowrap';

/**
 * `/me/payslips` — my payslips of LOCKED months (newest first) with the PDF download. On phones the
 * table scrolls inside its own region (TableRegion); the month and the download stay first / last.
 */
export function MyPayslipsPage() {
  const { t } = useMeTranslation();
  const client = useApiClient();
  const dates = useDateFormatters();
  const monthLabel = useMonthLabel();
  const list = usePaged((cursor) => meApi.payslips(client, { cursor }), [client]);
  const downloads = usePayslipDownload();
  const caption = t('payslips.caption');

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
          <TableRegion label={caption}>
            <table className="stack-table w-full text-sm">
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
                      </th>
                      <td data-label={t('payslips.colGross')} className={money}>
                        <Sar halalas={slip.gross_amount} />
                      </td>
                      <td data-label={t('payslips.colDeductions')} className={money}>
                        <Sar halalas={slip.deduction_amount} />
                      </td>
                      <td data-label={t('payslips.colNet')} className={`${money} font-semibold`}>
                        <Sar halalas={slip.net_amount} unit />
                      </td>
                      <td className={td}>
                        <PayslipDownloadButton
                          monthLabel={label}
                          busy={downloads.busy === slip.run_id}
                          onClick={() => void downloads.download(slip)}
                        />
                        {downloads.failed?.runId === slip.run_id ? (
                          <div className="mt-2">
                            <SaveFailureMessage failure={downloads.failed.failure} />
                          </div>
                        ) : null}
                      </td>
                    </tr>
                  );
                })}
              </tbody>
            </table>
          </TableRegion>
          <LoadMore hasMore={list.hasMore} loading={list.loadingMore} failure={list.moreFailure} onClick={() => void list.loadMore()} />
        </>
      )}
    </>
  );
}
