import { FileTextIcon } from 'lucide-react';
import { useState } from 'react';
import { useTranslation } from 'react-i18next';
import { currentLocale } from '@/app/i18n';
import { ApiFailureState, LoadingState } from '@/components/states';
import { useApiClient } from '@/lib/api';
import { useApiLoad } from '@/lib/apiResult';
import { useDateFormatters } from '@/lib/date';
import { FormDialog } from '@/modules/approvals/approvalsUi';
import { custodyApi } from './custodyApi';
import type { Assignment, CustodyUndertaking } from './custodyTypes';
import { RowButton } from './custodyUi';
import { useCustodyTranslation } from './useCustodyTranslation';

// Reading the wordings of the undertaking: the earlier ones, and the one an employee accepted.

/** Both languages of one wording, with its version and day. */
export function Wording({ undertaking }: { undertaking: CustodyUndertaking }) {
  const { t } = useCustodyTranslation();
  const dates = useDateFormatters();
  return (
    <>
      <div className="grid gap-3 lg:grid-cols-2">
        <p lang="ar" dir="rtl" className="rounded-input bg-muted p-3 text-sm whitespace-pre-line wrap-anywhere">
          {undertaking.text_ar}
        </p>
        <p lang="en" dir="ltr" className="rounded-input bg-muted p-3 text-sm whitespace-pre-line wrap-anywhere">
          {undertaking.text_en}
        </p>
      </div>
      <p className="text-xs text-muted-foreground">{t('undertaking.version', { n: undertaking.version, date: dates.instant(undertaking.created_at) })}</p>
    </>
  );
}

const nothing = () => false;

/** Every wording before the one in force; what an employee accepted stays what he accepted. */
export function EarlierWordingsDialog({ onClose }: { onClose: () => void }) {
  const { t } = useCustodyTranslation();
  const client = useApiClient();
  const { state, reload } = useApiLoad(() => custodyApi.undertakings(client), [client]);
  const earlier = state.status === 'ready' ? state.data.items.slice(1) : [];
  return (
    <FormDialog title={t('undertaking.earlier')} description={t('undertaking.earlierHint')} saving={false} failure={null} hasErrors={false} onClose={onClose} onSubmit={nothing} hideSubmit dismissLabel={t('undertaking.close')} wide>
      {state.status === 'loading' ? (
        <LoadingState lines={3} />
      ) : state.status === 'failed' ? (
        <ApiFailureState failure={state.failure} onRetry={reload} headingLevel={3} />
      ) : earlier.length === 0 ? (
        <p className="text-sm text-muted-foreground">{t('undertaking.noEarlier')}</p>
      ) : (
        <ul className="flex flex-col gap-4">
          {earlier.map((undertaking) => (
            <li key={undertaking.id} className="flex flex-col gap-2">
              <Wording undertaking={undertaking} />
            </li>
          ))}
        </ul>
      )}
    </FormDialog>
  );
}

/** "The undertaking he accepted": only where a receipt was confirmed with one. */
export function AcceptedWordingButton({ assignment }: { assignment: Pick<Assignment, 'undertaking_id' | 'asset_name'> }) {
  const { t } = useCustodyTranslation();
  const [open, setOpen] = useState(false);
  if (!assignment.undertaking_id) return null;
  return (
    <>
      <RowButton icon={FileTextIcon} label={t('undertaking.accepted')} of={assignment.asset_name} onClick={() => setOpen(true)} />
      {open ? <AcceptedWordingDialog id={assignment.undertaking_id} name={assignment.asset_name} onClose={() => setOpen(false)} /> : null}
    </>
  );
}

function AcceptedWordingDialog({ id, name, onClose }: { id: string; name: string; onClose: () => void }) {
  const { t } = useCustodyTranslation();
  const { i18n } = useTranslation();
  const client = useApiClient();
  const dates = useDateFormatters();
  const { state, reload } = useApiLoad(() => custodyApi.undertakingVersion(client, id), [client, id]);
  return (
    <FormDialog title={t('undertaking.acceptedTitle', { name })} saving={false} failure={null} hasErrors={false} onClose={onClose} onSubmit={nothing} hideSubmit dismissLabel={t('undertaking.close')}>
      {state.status === 'loading' ? (
        <LoadingState lines={2} />
      ) : state.status === 'failed' ? (
        <ApiFailureState failure={state.failure} onRetry={reload} headingLevel={3} />
      ) : (
        <>
          <p className="rounded-card border border-border bg-muted p-3 text-sm whitespace-pre-line wrap-anywhere">
            {currentLocale(i18n) === 'ar' ? state.data.text_ar : state.data.text_en}
          </p>
          <p className="text-xs text-muted-foreground">{t('undertaking.version', { n: state.data.version, date: dates.instant(state.data.created_at) })}</p>
        </>
      )}
    </FormDialog>
  );
}
