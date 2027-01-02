import { useState } from 'react';
import { ApiFailureState, LoadingState } from '@/components/states';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { useApiLoad } from '@/lib/apiResult';
import { FormDialog } from '@/modules/approvals/approvalsUi';
import { holdsApi } from '../holds/holdsApi';
import { ReleaseHoldDialog } from '../holds/ReleaseHoldDialog';
import { HoldDialog } from '../holds/SalaryHolds';
import { usePayrollTranslation } from '../usePayrollTranslation';
import '@/modules/payroll/words/work';

/**
 * "Stop salary" and "pay his salary again" of a row (T-0278 S3). The rule stays the one of his file (T-0244 S7): pay is
 * held only as a court document orders, with its form, and ends with the form that ends the hold. His holds are read
 * first, so that no form is filled in vain.
 */
export function SalaryStop({
  person,
  month,
  resume,
  onClose: close,
  onDone: done,
}: {
  person: { id: string; name: string };
  /** `YYYY-MM` of the run: the hold is offered from it on. */
  month: string;
  /** The run holds his pay: the reader wants it back. */
  resume: boolean;
  onClose: () => void;
  /** The hold is recorded or ended; the text says so. */
  onDone: (message: string) => void;
}) {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const { state, reload } = useApiLoad(() => holdsApi.list(client, person.id), [client, person.id]);
  const [release, setRelease] = useState(resume);
  // One dialog follows another here, so the last one does not know where the focus came from: the menu of his row.
  const [opener] = useState(() => document.activeElement);
  const focusOpener = () => setTimeout(() => opener instanceof HTMLElement && opener.focus());
  const onClose = () => {
    close();
    focusOpener();
  };
  const onDone = (message: string) => {
    done(message);
    focusOpener();
  };
  const hold = state.status === 'ready' ? state.data.items.find((item) => item.released_at === null) : undefined;

  if (state.status === 'ready' && hold && release) {
    return (
      <ReleaseHoldDialog
        employeeId={person.id}
        hold={hold}
        onClose={(ended) => (ended ? onDone(t(ended === 'GIVE_BACK' ? 'holds.release.doneNoticeGiveBack' : 'holds.release.doneNoticeStop')) : onClose())}
      />
    );
  }
  if (state.status === 'ready' && !hold && !resume) {
    return <HoldDialog employeeId={person.id} name={person.name} month={month} onClose={onClose} onSaved={() => onDone(t('holds.saved'))} />;
  }
  // Still read, not readable, or something changed since the run was calculated.
  return (
    <FormDialog
      title={t(resume ? 'rowMenu.payAgainTitle' : 'holds.title', { name: person.name })}
      saving={false}
      failure={null}
      hasErrors={false}
      onClose={onClose}
      onSubmit={() => {
        setRelease(true);
        return false;
      }}
      submitLabel={t('holds.release.open')}
      hideSubmit={!hold}
      dismissLabel={t('holds.release.close')}
    >
      {state.status === 'loading' ? <LoadingState lines={2} label={t('holds.loading')} /> : null}
      {state.status === 'failed' ? <ApiFailureState failure={state.failure} onRetry={reload} headingLevel={3} /> : null}
      {state.status === 'ready' ? (
        <InlineMessage tone="info" role="status">
          {t(hold ? 'holds.error.alreadyHeld' : 'rowMenu.notHeld')}
        </InlineMessage>
      ) : null}
    </FormDialog>
  );
}
