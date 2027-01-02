import { useEffect, useState } from 'react';
import { ApiFailureState, LoadingState } from '@/components/states';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi, useApiLoad } from '@/lib/apiResult';
import { CheckboxField, FormDialog } from '@/modules/approvals/approvalsUi';
import { useMonthLabel } from '@/modules/time/timeUi';
import { isOpenRun } from './entryMonth';
import { callDelete, payrollApi } from './payrollApi';
import type { PayrollRun, PayrollRunDeletion } from './payrollTypes';
import { RunStatusBadge, useLegalEntities } from './payrollUi';
import { usePayrollTranslation } from './usePayrollTranslation';

/** It was sent for approval at least once: such a run is kept, also when it is open again. */
export const wasSent = (run: Pick<PayrollRun, 'reviewed_at' | 'approval_request_id'>): boolean =>
  run.reviewed_at !== null || run.approval_request_id !== null;

/** The server's rule (`run_delete.rs`): open, and never sent. */
export const isDeletable = (run: Pick<PayrollRun, 'status' | 'reviewed_at' | 'approval_request_id'>): boolean =>
  isOpenRun(run) && !wasSent(run);

export type Deleted = Pick<PayrollRun, 'month' | 'legal_entity_id'>;

/** The run that was deleted last, until the list has said so. Kept in memory only, so a reload does not say it again. */
let deleted: Deleted | null = null;

export function rememberDeleted(run: Deleted): void {
  deleted = { month: run.month, legal_entity_id: run.legal_entity_id };
}

/** On the list of runs: the run whose page was just left because it was deleted. */
export function useDeletedRun(): Deleted | null {
  const [shown] = useState(deleted);
  useEffect(() => {
    deleted = null;
  }, []);
  return shown;
}

type Refusal = 'gone' | 'notOpen' | 'wasSent' | 'movedLoans' | 'closedItems';

/** Why the run cannot be deleted (any more); null: another failure. */
export function deletionRefusal(failure: ApiFailure | null): Refusal | null {
  if (!failure) return null;
  if (failure.code === 'NOT_FOUND') return 'gone';
  if (failure.details.some(({ code }) => code === 'WAS_SENT')) return 'wasSent';
  if (failure.details.some(({ code }) => code === 'SKIP_MOVED_LOANS')) return 'movedLoans';
  if (failure.details.some(({ code }) => code === 'SKIP_ITEMS_CLOSED')) return 'closedItems';
  return failure.details.some(({ code }) => code === 'RUN_NOT_OPEN') ? 'notOpen' : null;
}

const FOR_GOOD = ['people', 'entries', 'files'] as const;
const FREE_AGAIN = ['loan_installments', 'loan_payouts', 'penalties', 'refunds', 'corrections', 'late_joiners'] as const;

/**
 * Deletes a run that was never sent (T-0226). There is no way back, so HR first sees what goes, what becomes
 * free and which later runs notice it, and the same is read once more before anything is deleted.
 */
export function DeleteRunDialog({
  run,
  onClose,
  onDeleted,
  onRefused,
}: {
  run: PayrollRun;
  onClose: () => void;
  onDeleted: () => void;
  /** The run moved on elsewhere: the page behind reads it again. */
  onRefused: () => void;
}) {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const monthLabel = useMonthLabel();
  const preview = useApiLoad(() => payrollApi.previewRunDeletion(client, run.id), [client, run.id]);
  const [sure, setSure] = useState(false);
  const [missing, setMissing] = useState(false);
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  /** Somebody added or removed something after it was shown. */
  const [changed, setChanged] = useState(false);
  const shown = preview.state.status === 'ready' ? preview.state.data : null;
  const refusal = deletionRefusal(failure) ?? (preview.state.status === 'failed' ? deletionRefusal(preview.state.failure) : null);

  function fail(next: ApiFailure) {
    setSaving(false);
    setFailure(next);
  }

  async function submit() {
    if (!shown) return false;
    if (!sure) {
      setMissing(true);
      return false;
    }
    setSaving(true);
    setFailure(null);
    setChanged(false);
    const now = await callApi(() => payrollApi.previewRunDeletion(client, run.id));
    if (!now.ok && now.failure.code !== 'NOT_FOUND') {
      fail(now.failure);
      return false;
    }
    if (now.ok && JSON.stringify(now.data) !== JSON.stringify(shown)) {
      setSaving(false);
      setSure(false);
      setChanged(true);
      preview.setData(now.data);
      return false;
    }
    const outcome = now.ok ? await callDelete(() => payrollApi.deleteRun(client, run.id)) : null;
    // Already gone (a lost answer, another tab) = the wanted result.
    if (!outcome || outcome.ok || outcome.failure.code === 'NOT_FOUND') {
      onDeleted();
      return false;
    }
    fail(outcome.failure);
    return false;
  }

  return (
    <FormDialog
      title={t('drop.title', { month: monthLabel(run.month) })}
      // A trial run was never paid nor seen by employees; deleting it frees the month for the live run (T-0244 S9).
      description={run.is_trial ? t('trial.dropAbout') : t('drop.about')}
      saving={saving}
      savingLabel={t('drop.deleting')}
      failure={refusal ? null : failure}
      hasErrors={false}
      onClose={refusal === 'gone' ? onDeleted : refusal ? onRefused : onClose}
      onSubmit={submit}
      submitLabel={t('drop.confirm')}
      submitVariant="destructive"
      dismissLabel={refusal ? t('drop.close') : t('drop.keep')}
      hideSubmit={refusal !== null || !shown}
      stickyActions
    >
      {refusal ? (
        <InlineMessage tone="warning" role="alert">
          {t(`drop.refused.${refusal}`)}
        </InlineMessage>
      ) : preview.state.status === 'loading' ? (
        <LoadingState lines={4} />
      ) : preview.state.status === 'failed' ? (
        <ApiFailureState failure={preview.state.failure} onRetry={preview.reload} headingLevel={3} />
      ) : shown ? (
        <>
          {changed ? (
            <InlineMessage tone="warning" role="alert">
              {t('drop.changed')}
            </InlineMessage>
          ) : null}
          <Effects effects={shown} />
          <div>
            <CheckboxField
              name="sure"
              label={t('drop.sure')}
              checked={sure}
              onChange={(next) => {
                setSure(next);
                setMissing(false);
              }}
            />
            {missing ? (
              <InlineMessage tone="danger" role="alert">
                {t('drop.tick')}
              </InlineMessage>
            ) : null}
          </div>
        </>
      ) : null}
    </FormDialog>
  );
}

/** What goes for good, what the next run takes again, and the later runs that notice it. */
function Effects({ effects }: { effects: PayrollRunDeletion }) {
  const { t } = usePayrollTranslation();
  const monthLabel = useMonthLabel();
  const entities = useLegalEntities();
  const gone = FOR_GOOD.filter((key) => effects[key] > 0);
  const free = FREE_AGAIN.filter((key) => (effects[key] ?? 0) > 0);
  return (
    <section aria-label={t('drop.effects')} className="flex flex-col gap-3 text-sm">
      <dl className="flex flex-col gap-3 rounded-card border border-border bg-muted p-3">
        <div>
          <dt className="font-semibold">{t('drop.gone')}</dt>
          {gone.length === 0 ? <dd>{t('drop.empty')}</dd> : gone.map((key) => <dd key={key}>{t(`drop.n.${key}`, { n: effects[key] })}</dd>)}
        </div>
        <div>
          <dt className="font-semibold">{t('drop.free')}</dt>
          <dd>{t('drop.month', { month: monthLabel(effects.month) })}</dd>
          {free.map((key) => (
            <dd key={key}>{t(`drop.n.${key}`, { n: effects[key] })}</dd>
          ))}
          {free.length > 0 ? <dd className="text-muted-foreground">{t('drop.freeHelp')}</dd> : null}
        </div>
        {(effects.attendance_differences ?? 0) > 0 ? (
          <div>
            <dt className="font-semibold">{t('drop.differences', { count: effects.attendance_differences })}</dt>
            <dd>{t('drop.differencesHelp', { month: monthLabel(effects.month) })}</dd>
          </div>
        ) : null}
        <div>
          <dt className="font-semibold">{t('drop.stays')}</dt>
          <dd>{t('drop.staysText')}</dd>
          <dd>{t('drop.noTransfer')}</dd>
        </div>
      </dl>
      {effects.later_runs.length > 0 ? (
        <div>
          <h3 className="mb-1 font-semibold">{t('drop.later')}</h3>
          <ul aria-label={t('drop.later')} className="divide-y divide-border rounded-card border border-border">
            {effects.later_runs.map((later) => (
              <li key={later.run_id} className="flex flex-col gap-1 px-3 py-2">
                <span className="flex flex-wrap items-center justify-between gap-x-3 gap-y-1">
                  <span>
                    {monthLabel(later.month)} · {entities.name(later.legal_entity_id)}
                  </span>
                  <RunStatusBadge status={later.status} />
                </span>
                <span>{t('drop.n.laterPeople', { n: later.people })}</span>
                <span className="text-muted-foreground">{t(isOpenRun(later) ? 'drop.laterOpen' : 'drop.laterSent')}</span>
              </li>
            ))}
          </ul>
        </div>
      ) : null}
    </section>
  );
}
