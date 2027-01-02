import { useId } from 'react';
import { Attachments } from '@/components/attachments';
import { ApiFailureState, LoadingState } from '@/components/states';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { useApiLoad } from '@/lib/apiResult';
import type { ApprovalRequest } from '@/modules/approvals/approvalsTypes';
import { disciplineApi } from './disciplineApi';
import { VIOLATION_FILES } from './disciplineTypes';
import { ReportFacts, ReportMeaning } from './ReportPages';
import { useDisciplineTranslation } from './useDisciplineTranslation';

/** The request of a reported violation (T-0299): what was reported, its files, and what approving it does and does not do. */
export function ReportApprovalDetails({ request }: { request: ApprovalRequest }) {
  const { t } = useDisciplineTranslation();
  const client = useApiClient();
  const headingId = useId();
  const id = request.entity_ref ?? '';
  const { state, reload } = useApiLoad(() => disciplineApi.getReport(client, id), [client, id, request.status]);
  return (
    <section aria-labelledby={headingId} className="mb-6 flex flex-col gap-4 rounded-card border border-border bg-card p-4 sm:p-6">
      <h2 id={headingId} className="text-base font-semibold">
        {t('report.facts')}
      </h2>
      {state.status === 'loading' ? (
        <LoadingState lines={4} />
      ) : state.status === 'failed' ? (
        // Who reads the request without a part in it or a right on the person is told so; the request itself stays readable.
        state.failure.code === 'NOT_FOUND' || state.failure.kind === 'denied' ? (
          <InlineMessage tone="info">{t('report.notOpen')}</InlineMessage>
        ) : (
          <ApiFailureState failure={state.failure} onRetry={reload} />
        )
      ) : (
        <>
          <ReportMeaning report={state.data} />
          <div>
            <ReportFacts report={state.data} />
          </div>
          <Attachments ownerType={VIOLATION_FILES} ownerId={state.data.id} title={t('detail.files')} readOnly />
        </>
      )}
    </section>
  );
}
