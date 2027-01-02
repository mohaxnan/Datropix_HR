import { DownloadIcon, ExternalLinkIcon } from 'lucide-react';
import { useState } from 'react';
import { Link } from '@/app/router';
import { LoadingState } from '@/components/states';
import { type FileRecord, createFilesApi, saveBlob } from '@/components/attachments/filesApi';
import { Button } from '@/components/ui/button';
import { InlineMessage, focusRingClasses } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { useApiLoad } from '@/lib/apiResult';
import { useDateFormatters } from '@/lib/date';
import { usePermissions } from '@/lib/permissions';
import { cn } from '@/lib/utils';
import { approvalsApi } from '@/modules/approvals/approvalsApi';
import { usePick } from '@/modules/approvals/approvalsUi';
import { APPROVALS_PATHS } from '@/modules/approvals/paths';
import { LOAN_PAPER_OWNER_TYPE, LOAN_REQUEST_FILE_OWNER_TYPE, mayOpenPapers } from '@/modules/loans/LoanPapers';
import type { Loan } from '@/modules/loans/loanTypes';
import { useLoansTranslation } from '@/modules/loans/useLoansTranslation';
import { Sar } from '../../payrollUi';
import { usePayrollTranslation } from '../../usePayrollTranslation';
import { type Fact, FactRows } from '../SideDrawer';

/** Who asked for the loan, who approved it and when, how it was paid out, and its papers by name. */
export function OriginalRequest({ loan, own }: { loan: Loan; own: boolean }) {
  const { t } = usePayrollTranslation();
  const { t: tLoans } = useLoansTranslation();
  const client = useApiClient();
  const dates = useDateFormatters();
  const pick = usePick();
  const id = loan.approval_request_id;
  const { state, reload } = useApiLoad(async () => (id ? approvalsApi.getRequest(client, id) : { data: null, response: new Response() }), [client, id]);
  if (state.status === 'loading') return <LoadingState lines={3} />;
  const detail = state.status === 'ready' ? state.data : null;
  // Not everybody who reads the loan reads its request; that is said, and what the loan itself knows stays.
  const hidden = state.status === 'failed' && (state.failure.kind === 'denied' || state.failure.code === 'NOT_FOUND');
  const nameOf = (person: { full_name_ar: string; full_name_en: string } | null | undefined) => (person ? pick(person.full_name_ar, person.full_name_en) : t('trail.someone'));
  const approvers = [...new Set((detail?.history ?? []).filter(({ event }) => event === 'APPROVE').map(({ actor }) => nameOf(actor)))];
  const paid = loan.disbursement;
  const facts: Fact[] = [
    ...(detail ? [{ label: t('runLoans.request.by'), value: nameOf(detail.request.requester) }] : []),
    { label: t('runLoans.request.on'), value: dates.instant(detail?.request.submitted_at ?? loan.created_at) },
    ...(approvers.length > 0 ? [{ label: t('runLoans.request.approvedBy'), value: approvers.join(t('common.comma')) }] : []),
    ...(loan.decided_at ? [{ label: t('runLoans.request.approvedOn'), value: dates.instant(loan.decided_at) }] : []),
    { label: t('runLoans.request.amount'), value: <Sar halalas={loan.principal} unit /> },
    ...(paid
      ? [
          { label: t('runLoans.request.paidOn'), value: dates.civil(paid.paid_on) },
          { label: t('runLoans.request.method'), value: tLoans(`method.${paid.method}`) },
          ...(paid.reference ? [{ label: t('runLoans.request.reference'), value: <bdi dir="ltr">{paid.reference}</bdi> }] : []),
        ]
      : []),
  ];
  return (
    <div className="flex flex-col gap-3 text-sm">
      <FactRows facts={facts} />
      {hidden ? <p className="text-muted-foreground">{t('runLoans.request.hidden')}</p> : null}
      {state.status === 'failed' && !hidden ? <Again text={t('runLoans.request.failed')} onRetry={reload} /> : null}
      {detail ? (
        <Link href={APPROVALS_PATHS.request(detail.request.id)} className={cn('flex w-fit items-center gap-2 underline underline-offset-4 max-md:min-h-11', focusRingClasses)}>
          <ExternalLinkIcon className="size-4" aria-hidden="true" />
          {t('runLoans.request.open')}
        </Link>
      ) : null}
      <Papers loan={loan} own={own} />
    </div>
  );
}

function Again({ text, onRetry }: { text: string; onRetry: () => void }) {
  const { t } = usePayrollTranslation();
  return (
    <InlineMessage tone="warning" role="alert">
      <p>{text}</p>
      <Button type="button" size="sm" variant="outline" className="mt-2 max-md:h-11" onClick={onRetry}>
        {t('trail.retry')}
      </Button>
    </InlineMessage>
  );
}

/** The files that came with the request, and the signed papers, each under its own name. */
function Papers({ loan, own }: { loan: Loan; own: boolean }) {
  const { t } = usePayrollTranslation();
  const { t: tLoans } = useLoansTranslation();
  const { can } = usePermissions();
  const groups = [
    { ownerType: LOAN_REQUEST_FILE_OWNER_TYPE, title: tLoans('request.files.field'), count: loan.request_file_count ?? 0, unusable: loan.unusable_request_file_count ?? 0 },
    { ownerType: LOAN_PAPER_OWNER_TYPE, title: tLoans('paper.title'), count: loan.file_count ?? 0, unusable: loan.unusable_file_count ?? 0 },
  ].filter(({ count, unusable }) => count + unusable > 0);
  if (groups.length === 0) return <p className="text-muted-foreground">{t('runLoans.files.none')}</p>;
  const mayOpen = own || mayOpenPapers(can);
  return groups.map(({ ownerType, title, count }) => (
    <div key={ownerType} className="flex flex-col gap-1.5">
      <p className="font-medium">{title}</p>
      {mayOpen ? (
        <FileNames ownerType={ownerType} ownerId={loan.id} count={count} title={title} />
      ) : (
        <p className="text-muted-foreground">
          {t('runLoans.files.count', { count })} {tLoans('paper.noAccess')}
        </p>
      )}
    </div>
  ));
}

/** The files of a record, each opened from its name. `count`: read again when there are more or fewer. */
export function FileNames({ ownerType, ownerId, count, title }: { ownerType: string; ownerId: string; count: number; title?: string }) {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const [opening, setOpening] = useState<string | null>(null);
  const [failed, setFailed] = useState<string | null>(null);
  const { state, reload } = useApiLoad(() => client.GET('/v1/files', { params: { query: { owner_type: ownerType, owner_id: ownerId } } }), [client, ownerType, ownerId, count]);
  if (state.status === 'loading') return <LoadingState lines={1} label={t('runLoans.files.loading')} />;
  if (state.status === 'failed') return <Again text={t('runLoans.files.failed')} onRetry={reload} />;
  const files = state.data.items.filter((file) => file.status !== 'REMOVED' && file.status !== 'AWAITING_UPLOAD');
  async function open(file: FileRecord) {
    setOpening(file.id);
    setFailed(null);
    const outcome = await createFilesApi(client, ownerType).open(file.id);
    setOpening(null);
    if (outcome.ok) saveBlob(outcome.data, file.file_name);
    else setFailed(file.file_name);
  }
  return (
    <>
      <ul className="flex flex-col gap-1.5" aria-label={title ?? t('runLoans.files.title')}>
        {files.map((file) => (
          <li key={file.id} className="flex items-center gap-2">
            {file.status === 'CLEAN' ? (
              <button
                type="button"
                className={cn('flex min-w-0 cursor-pointer items-center gap-2 text-start underline underline-offset-4 disabled:opacity-50 max-md:min-h-11', focusRingClasses)}
                disabled={opening !== null}
                onClick={() => void open(file)}
              >
                <DownloadIcon className="size-4 shrink-0" aria-hidden="true" />
                <bdi className="min-w-0 wrap-anywhere">{file.file_name}</bdi>
              </button>
            ) : (
              <span className="min-w-0 wrap-anywhere text-muted-foreground">
                <bdi>{file.file_name}</bdi> · {t(file.status === 'QUARANTINED' ? 'runLoans.files.checking' : 'runLoans.files.blocked')}
              </span>
            )}
          </li>
        ))}
      </ul>
      <p role="status" className="text-danger-fg empty:hidden">
        {failed ? t('runLoans.files.openFailed', { name: failed }) : null}
      </p>
    </>
  );
}
