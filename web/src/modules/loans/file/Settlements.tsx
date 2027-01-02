import { PlusIcon, WalletIcon } from 'lucide-react';
import { useId } from 'react';
import { RecordPapers } from '@/components/attachments/RecordPapers';
import { ApiFailureState, EmptyState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type LoadState, useApiLoad } from '@/lib/apiResult';
import { useDateFormatters } from '@/lib/date';
import { usePermissions } from '@/lib/permissions';
import { usePick } from '@/modules/approvals/approvalsUi';
import { formatSar } from '@/modules/payroll/payrollModel';
import { Sar } from '@/modules/payroll/payrollUi';
import { FileNames } from '@/modules/payroll/run/loans/OriginalRequest';
import { type Fact, FactRows } from '@/modules/payroll/run/SideDrawer';
import { mayOpenPapers } from '../LoanPapers';
import { loansApi } from '../loansApi';
import type { Loan, LoanSettlement } from '../loanTypes';
import { SETTLEMENT_FILE_OWNER_TYPE } from '../settlementFiles';
import { useLoansTranslation } from '../useLoansTranslation';

/** What he paid back early, the newest first, each with its notes and its file (K8). `manages`: his right, and never his own loan. */
export function Settlements({ loan, own, manages, may, requests, onReadRequests, waiting, revision, onAdd, onFiles }: { loan: Loan; own: boolean; manages: boolean; /** A payment can be recorded now. */ may: boolean; /** His requests: a payment closes the approved one, so it waits until they are read. */ requests: LoadState<unknown>['status']; onReadRequests: () => void; /** Changes of the schedule wait: the payment would meet another schedule. */ waiting: boolean; revision: number; onAdd: () => void; onFiles: () => void }) {
  const { t } = useLoansTranslation();
  const client = useApiClient();
  const heading = useId();
  const { state, reload } = useApiLoad(() => loansApi.settlements(client, loan.id), [client, loan.id, loan.schedule_version, revision]);
  const rows = state.status === 'ready' ? [...state.data.items].reverse() : [];
  return (
    <section aria-labelledby={heading} className="flex flex-col gap-3">
      <h3 id={heading} className="sr-only">
        {t('inFile.settlements.list')}
      </h3>
      {may ? (
        <>
          <Button type="button" variant="outline" className="w-fit max-md:h-11" aria-haspopup="dialog" disabled={waiting || requests !== 'ready'} onClick={onAdd}>
            <PlusIcon aria-hidden="true" />
            {t('inFile.settlements.add')}
          </Button>
          {requests === 'failed' ? (
            <InlineMessage tone="warning" role="alert">
              <p>{t('settle.unread')}</p>
              <Button type="button" size="sm" variant="outline" className="mt-2 max-md:h-11" onClick={onReadRequests}>
                {t('settle.readAgain')}
              </Button>
            </InlineMessage>
          ) : null}
          {waiting ? <p className="text-sm text-muted-foreground">{t('inFile.actions.first')}</p> : null}
        </>
      ) : null}
      {state.status === 'loading' ? <LoadingState lines={3} /> : null}
      {state.status === 'failed' ? <ApiFailureState failure={state.failure} onRetry={reload} headingLevel={3} /> : null}
      {state.status === 'ready' && rows.length === 0 ? <EmptyState icon={WalletIcon} title={t('inFile.settlements.emptyTitle')} description={t('inFile.settlements.empty')} headingLevel={3} /> : null}
      {rows.map((row) => (
        <Payment key={row.id} row={row} own={own} manages={manages} onFiles={onFiles} />
      ))}
    </section>
  );
}

function Payment({ row, own, manages, onFiles }: { row: LoanSettlement; own: boolean; manages: boolean; onFiles: () => void }) {
  const { t } = useLoansTranslation();
  const dates = useDateFormatters();
  const pick = usePick();
  const { can } = usePermissions();
  const heading = useId();
  const opens = own || mayOpenPapers(can);
  const files = row.file_count + row.unusable_file_count;
  const title = t('inFile.settlements.of', { amount: formatSar(row.amount), date: dates.civil(row.paid_on) });
  const facts: Fact[] = [
    { label: t('inFile.settlements.paidOn'), value: dates.civil(row.paid_on) },
    { label: t('inFile.settlements.method'), value: t(`method.${row.method}`) },
    ...(row.reference ? [{ label: t('inFile.settlements.reference'), value: <bdi dir="ltr">{row.reference}</bdi> }] : []),
    { label: t('inFile.settlements.effect'), value: row.effect ? t(`settle.effect.${row.effect}`) : t('inFile.settlements.all') },
  ];
  return (
    <section aria-labelledby={heading} data-settlement={row.id} className="flex flex-col gap-3 rounded-card border border-border p-3.5 text-sm">
      <h4 id={heading} aria-label={title} className="text-base font-semibold">
        <Sar halalas={row.amount} unit />
      </h4>
      <FactRows facts={facts} />
      {row.note ? (
        <div>
          <p className="text-muted-foreground">{t('inFile.settlements.note')}</p>
          <p className="wrap-anywhere">{row.note}</p>
        </div>
      ) : null}
      {files > 0 && opens ? <FileNames ownerType={SETTLEMENT_FILE_OWNER_TYPE} ownerId={row.id} count={files} /> : null}
      {manages || (files > 0 && !opens) ? (
        <RecordPapers
          ownerType={SETTLEMENT_FILE_OWNER_TYPE}
          ownerId={row.id}
          count={row.file_count}
          unusable={row.unusable_file_count}
          mayOpen={opens}
          mayAdd={manages}
          mayRemove={manages}
          title={title}
          description={t('inFile.settlements.audience')}
          field={t('inFile.settlements.file')}
          addLabel={t('inFile.settlements.addFile')}
          onClosed={onFiles}
        />
      ) : null}
      <p className="text-muted-foreground">
        {row.recorded_by
          ? t('inFile.settlements.by', { name: pick(row.recorded_by.full_name_ar, row.recorded_by.full_name_en), date: dates.instant(row.recorded_at) })
          : t('inFile.settlements.on', { date: dates.instant(row.recorded_at) })}
      </p>
    </section>
  );
}
