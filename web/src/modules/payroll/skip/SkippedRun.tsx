import { CalendarOffIcon, Undo2Icon } from 'lucide-react';
import { useEffect, useId, useRef, useState } from 'react';
import { Button } from '@/components/ui/button';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi, useApiLoad } from '@/lib/apiResult';
import { useDateFormatters } from '@/lib/date';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { FormDialog } from '@/modules/approvals/approvalsUi';
import { useMonthLabel } from '@/modules/time/timeUi';
import { payrollApi } from '../payrollApi';
import type { PayrollRun, PayrollSkipItems } from '../payrollTypes';
import { usePayrollTranslation } from '../usePayrollTranslation';
import { SkipItemsList } from './SkipItems';
import { type UnskipRefusal, refusalClasses, unskipRefusal } from './skipModel';
import '@/modules/payroll/words/work';

/**
 * On the page of a SKIPPED run (T-0244 S5): that the month has no salary run, why and when, and, with
 * `payroll.run.manage`, the way to take the skip back while no later month has a run.
 */
export function SkippedRun({
  run,
  onUnskipped,
  onStale,
}: {
  run: PayrollRun;
  onUnskipped: (next: PayrollRun) => void;
  /** The run changed elsewhere: the page reads it again. */
  onStale: () => void;
}) {
  const { t } = usePayrollTranslation();
  const dates = useDateFormatters();
  const permissions = usePermissions();
  const client = useApiClient();
  const [undoing, setUndoing] = useState(false);
  const headingId = useId();
  const mayManage = permissions.can(PERMISSION.payrollRunManage);
  // The stored list of what the skip gave back (T-0244 S5 safeguards); it needs the same right.
  const items = useApiLoad<PayrollSkipItems | null>(
    async () => (mayManage ? await payrollApi.skipItems(client, run.id) : { data: null, response: new Response() }),
    [client, run.id, mayManage, run.skipped_at],
  );

  return (
    <section aria-labelledby={headingId} className="mb-6 flex flex-col gap-3 rounded-card border border-border bg-card p-4">
      <h2 id={headingId} className="inline-flex items-center gap-2 font-semibold">
        <CalendarOffIcon className="size-4" aria-hidden="true" />
        {t('skip.page.title')}
      </h2>
      <dl className="grid gap-3 text-sm sm:grid-cols-2">
        <div>
          <dt className="text-xs text-muted-foreground">{t('skip.page.reason')}</dt>
          <dd className="whitespace-pre-line" dir="auto">{run.skip_reason || t('skip.page.noReason')}</dd>
        </div>
        <div>
          <dt className="text-xs text-muted-foreground">{t('skip.page.at')}</dt>
          <dd>{run.skipped_at ? dates.instant(run.skipped_at) : '—'}</dd>
        </div>
      </dl>
      <p className="text-sm">{t('skip.notAdded')}</p>
      <p className="text-sm text-muted-foreground">{t('skip.page.next')}</p>
      {!mayManage ? null : items.state.status === 'loading' ? (
        <p className="text-sm text-muted-foreground" role="status">
          {t('skip.items.loading')}
        </p>
      ) : items.state.status === 'failed' ? (
        <InlineMessage tone="warning">
          <p>{t('skip.items.failed')}</p>
          <Button type="button" variant="outline" size="sm" className="mt-2" onClick={items.reload}>
            {t('skip.items.retry')}
          </Button>
        </InlineMessage>
      ) : items.state.data ? (
        <SkipItemsList
          items={items.state.data}
          mayClose
          onClosed={(closed) => {
            const data = items.state.status === 'ready' ? items.state.data : null;
            if (data) items.setData({ ...data, items: data.items.map((item) => (item.id === closed.id ? closed : item)) });
          }}
          onStale={items.reload}
        />
      ) : null}
      {mayManage ? (
        <div>
          <Button type="button" variant="outline" onClick={() => setUndoing(true)}>
            <Undo2Icon aria-hidden="true" />
            {t('skip.undo.button')}
          </Button>
        </div>
      ) : null}
      {undoing ? (
        <UnskipDialog
          run={run}
          onClose={() => setUndoing(false)}
          onUnskipped={(next) => {
            setUndoing(false);
            onUnskipped(next);
          }}
          onRefused={() => {
            setUndoing(false);
            onStale();
          }}
        />
      ) : null}
    </section>
  );
}

/** Also opened from the lists of the runs. */
export function UnskipDialog({
  run,
  onClose,
  onUnskipped,
  onRefused,
}: {
  run: PayrollRun;
  onClose: () => void;
  onUnskipped: (next: PayrollRun) => void;
  onRefused: () => void;
}) {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const monthLabel = useMonthLabel();
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const [refusal, setRefusal] = useState<UnskipRefusal | null>(null);
  const refusalRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (refusal) refusalRef.current?.focus();
  }, [refusal]);

  async function submit(): Promise<boolean> {
    setSaving(true);
    setFailure(null);
    const outcome = await callApi(() => payrollApi.unskip(client, run.id));
    setSaving(false);
    if (outcome.ok) {
      onUnskipped(outcome.data);
      return false;
    }
    const refused = unskipRefusal(outcome.failure);
    if (refused) setRefusal(refused);
    else setFailure(outcome.failure);
    return false;
  }

  return (
    <FormDialog
      title={t('skip.undo.title', { month: monthLabel(run.month) })}
      description={t('skip.undo.about')}
      saving={saving}
      savingLabel={t('skip.undo.saving')}
      failure={failure}
      hasErrors={false}
      onClose={refusal && refusal !== 'denied' ? onRefused : onClose}
      onSubmit={submit}
      submitLabel={t('skip.undo.confirm')}
      dismissLabel={refusal ? t('skip.close') : t('skip.undo.keep')}
      hideSubmit={refusal !== null}
    >
      {refusal ? (
        <div ref={refusalRef} tabIndex={-1} className={refusalClasses}>
          <InlineMessage tone="warning" role="alert">
            <p className="font-semibold">{t('skip.undo.refusedTitle')}</p>
            <p className="mt-1">{t(`skip.undo.refused.${refusal}`)}</p>
          </InlineMessage>
        </div>
      ) : (
        <InlineMessage tone="info">
          <p>{t('skip.undo.loansStay')}</p>
        </InlineMessage>
      )}
    </FormDialog>
  );
}
