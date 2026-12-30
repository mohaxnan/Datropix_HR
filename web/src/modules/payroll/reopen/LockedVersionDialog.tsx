import type { ApiClient, Schemas } from '@datropix/api-client';
import { Link } from '@/app/router';
import { ApiFailureState, EmptyState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogTitle } from '@/components/ui/dialog';
import { useApiClient } from '@/lib/api';
import { type ClientResult, useApiLoad } from '@/lib/apiResult';
import { useDateFormatters } from '@/lib/date';
import { TableRegion } from '@/modules/approvals/approvalsUi';
import { APPROVALS_PATHS } from '@/modules/approvals/paths';
import { useMonthLabel } from '@/modules/time/timeUi';
import { payrollApi } from '../payrollApi';
import type { PayrollRun } from '../payrollTypes';
import { Sar, tdClasses, thClasses } from '../payrollUi';
import { usePayrollTranslation } from '../usePayrollTranslation';
import { versionTotals } from './reopenModel';
import { useRunDirectory } from '../run/runDirectory';

type Copy = Schemas['ReopenedPayslip'];

/** Every page of the copies of one locked version, 200 per page: the totals are of all of them. */
async function readVersion(client: ApiClient, runId: string, count: number): Promise<ClientResult<Copy[]>> {
  const items: Copy[] = [];
  let cursor: string | undefined;
  for (;;) {
    const page = await payrollApi.reopenedPayslips(client, runId, count, cursor);
    if (!page.response.ok || !page.data) return { data: undefined, error: page.error, response: page.response };
    items.push(...page.data.items);
    cursor = page.data.page.next_cursor ?? undefined;
    if (!page.data.page.has_more || !cursor) return { data: items, response: page.response };
  }
}

/**
 * Read only: the payslips of a locked version of the run as they were when reopening number `count` took it apart
 * (what the approver approved and the employees saw). Needs `payroll.run.read`.
 */
export function LockedVersionDialog({ run, count, onClose }: { run: PayrollRun; count: number; onClose: () => void }) {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const monthLabel = useMonthLabel();
  const dates = useDateFormatters();
  const directory = useRunDirectory();
  const version = useApiLoad(() => readVersion(client, run.id, count), [client, run.id, count]);
  const items = version.state.status === 'ready' ? version.state.data : [];
  const first = items[0];
  const totals = versionTotals(items);

  return (
    <Dialog open onOpenChange={(open) => (!open ? onClose() : undefined)}>
      <DialogContent closeLabel={t('reopen.version.close')} className="max-w-4xl">
        <DialogTitle>{t('reopen.version.title', { n: count, month: monthLabel(run.month) })}</DialogTitle>
        <DialogDescription>{t('reopen.version.about', { n: count })}</DialogDescription>
        {version.state.status === 'loading' ? (
          <LoadingState lines={5} label={t('reopen.version.loading')} />
        ) : version.state.status === 'failed' ? (
          <ApiFailureState failure={version.state.failure} onRetry={version.reload} headingLevel={3} />
        ) : !first ? (
          <EmptyState title={t('reopen.version.empty')} headingLevel={3} />
        ) : (
          <div className="flex flex-col gap-4 text-sm">
            <dl className="grid grid-cols-2 gap-x-6 gap-y-3 sm:grid-cols-3">
              <div>
                <dt className="text-xs text-muted-foreground">{t('reopen.version.lockedAt')}</dt>
                <dd className="font-semibold">{dates.instant(first.locked_at)}</dd>
              </div>
              <div>
                <dt className="text-xs text-muted-foreground">{t('reopen.version.reopenedAt')}</dt>
                <dd className="font-semibold">{dates.instant(first.copied_at)}</dd>
              </div>
              <div>
                <dt className="text-xs text-muted-foreground">{t('reopen.version.people')}</dt>
                <dd className="font-semibold tabular-nums">{totals.people}</dd>
              </div>
              <div>
                <dt className="text-xs text-muted-foreground">{t('totals.gross')}</dt>
                <dd className="font-semibold">
                  <Sar halalas={totals.gross} unit />
                </dd>
              </div>
              <div>
                <dt className="text-xs text-muted-foreground">{t('totals.deductions')}</dt>
                <dd className="font-semibold">
                  <Sar halalas={totals.deductions} unit />
                </dd>
              </div>
              <div>
                <dt className="text-xs text-muted-foreground">{t('totals.net')}</dt>
                <dd className="font-semibold">
                  <Sar halalas={totals.net} unit />
                </dd>
              </div>
            </dl>
            {first.approval_request_id ? (
              <p>
                <Link href={APPROVALS_PATHS.request(first.approval_request_id)} className="text-primary underline-offset-4 hover:underline">
                  {t('reopen.version.request')}
                </Link>
              </p>
            ) : null}
            <TableRegion label={t('reopen.version.table')}>
              <table className="w-full text-sm">
                <caption className="sr-only">{t('reopen.version.caption', { n: count })}</caption>
                <thead className="bg-muted">
                  <tr>
                    <th scope="col" className={thClasses}>
                      {t('reopen.version.employee')}
                    </th>
                    <th scope="col" className={thClasses}>
                      {t('totals.gross')}
                    </th>
                    <th scope="col" className={thClasses}>
                      {t('totals.deductions')}
                    </th>
                    <th scope="col" className={thClasses}>
                      {t('totals.net')}
                    </th>
                    <th scope="col" className={thClasses}>
                      {t('totals.employer')}
                    </th>
                  </tr>
                </thead>
                <tbody className="divide-y divide-border">
                  {items.map((item) => (
                    <tr key={item.employee_id}>
                      <th scope="row" className={`${tdClasses} font-normal`}>
                        <span className="block">{directory.name(item.employee_id) || item.employee_code}</span>
                        {directory.name(item.employee_id) ? <span className="block text-xs text-muted-foreground">{item.employee_code}</span> : null}
                      </th>
                      <td className={tdClasses}>
                        <Sar halalas={item.gross_amount} />
                      </td>
                      <td className={tdClasses}>
                        <Sar halalas={item.deduction_amount} />
                      </td>
                      <td className={tdClasses}>
                        <Sar halalas={item.net_amount} />
                      </td>
                      <td className={tdClasses}>
                        <Sar halalas={item.employer_contribution} />
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </TableRegion>
          </div>
        )}
        <DialogFooter>
          <Button type="button" variant="outline" onClick={onClose}>
            {t('reopen.version.close')}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
