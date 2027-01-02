import { useId } from 'react';
import { LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { InlineMessage } from '@/components/ui/field';
import type { ApprovalRequest, RequestType } from './approvalsTypes';
import { RequestFactsList } from './requestFactsUi';
import { useApprovalsTranslation } from './useApprovalsTranslation';

/**
 * Who says what the request is about, when it is sent again (T-0186):
 * `record` = a built-in type: its module's record, the server ignores anything else;
 * `answers` = the request's form; `requester` = a company-defined type without a form;
 * `loading` / `unknown` = the type could not be read, so nothing is offered for editing.
 */
export type FactsSource = 'record' | 'answers' | 'requester' | 'loading' | 'unknown';

/** The server names the module that owns a built-in type; a company-defined type has none. */
export function factsSource(type: Pick<RequestType, 'module'> | undefined, hasForm: boolean, loading = false): FactsSource {
  if (type) return type.module !== null ? 'record' : hasForm ? 'answers' : 'requester';
  return hasForm ? 'answers' : loading ? 'loading' : 'unknown';
}

/** Is there anything to change before sending again? If not, the button must not say "edit". */
export function hasSomethingToEdit(request: Pick<ApprovalRequest, 'form_version'>, type: Pick<RequestType, 'module'> | undefined): boolean {
  return request.form_version !== null || type?.module === null;
}

/**
 * What to do after the request is cancelled, per type. Checked against each module's decision job and
 * the screens that exist: a cancelled settlement is a draft again, the others are entered anew. A type
 * that is not here gets no promise.
 */
const AFTER_CANCEL = [
  'leave',
  'leave_change',
  'attendance_correction',
  'short_absence',
  'overtime_request',
  'business_trip',
  'flight_ticket',
  'letter',
  'loan',
  'loan_change',
  'custody_request',
  'discipline_penalty',
  'eos_settlement',
] as const;

/** The facts of a built-in request, read only, and the way to correct them. */
export function RecordFacts({ request, mayCancel }: { request: ApprovalRequest; mayCancel: boolean }) {
  const { t } = useApprovalsTranslation();
  const id = useId();
  const after = AFTER_CANCEL.find((code) => code === request.request_type_code);
  return (
    <section aria-labelledby={id} className="flex flex-col gap-3">
      <h3 id={id} className="text-sm font-medium">
        {t('submit.facts')}
      </h3>
      <div className="rounded-card border border-border p-4">
        <RequestFactsList request={request} />
      </div>
      <InlineMessage tone="info">
        <p>{t('resubmit.fromRecord')}</p>
        {after ? (
          <p className="mt-2">
            {t(mayCancel ? 'resubmit.cancelFirst' : 'resubmit.askToCancel')} {t(`resubmit.after.${after}`)}
          </p>
        ) : null}
      </InlineMessage>
    </section>
  );
}

/** The type is not known (yet): the details stay as they are, and the person is told. */
export function UnknownFacts({ loading, onRetry }: { loading: boolean; onRetry?: () => void }) {
  const { t } = useApprovalsTranslation();
  if (loading) return <LoadingState lines={2} />;
  return (
    <InlineMessage tone="warning" role="alert">
      <p>{t('resubmit.typeFailed')}</p>
      {onRetry ? (
        <Button type="button" size="sm" variant="outline" className="mt-2" onClick={onRetry}>
          {t('resubmit.retry')}
        </Button>
      ) : null}
    </InlineMessage>
  );
}
