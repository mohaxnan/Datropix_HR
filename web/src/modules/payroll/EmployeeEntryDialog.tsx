import { useRef, useState } from 'react';
import { Link } from '@/app/router';
import { ApiFailureState, LoadingState, SaveFailureMessage } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Field, InlineMessage, Select } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi, useApiLoad } from '@/lib/apiResult';
import { useTodayCivilDate } from '@/lib/date';
import { monthOf } from '@/modules/leave/leaveModel';
import { useMonthLabel } from '@/modules/time/timeUi';
import { EntryDialog } from './EntryDialog';
import { ADD_TITLE, type EntryMonthPlan, type EntryRefusal, planEntryMonth } from './entryMonth';
import { PAYROLL_MAX_PAGE, payrollApi } from './payrollApi';
import type { EntryKind, PayrollRun, RunEntry } from './payrollTypes';
import { usePayrollTranslation } from './usePayrollTranslation';

/** The employee whose file is open, as the pay sections need him. */
export interface PayEmployee {
  id: string;
  legal_entity_id: string;
  /** Shown in the dialog title. */
  name: string;
  code: string;
}

/**
 * "Add deduction" in the employee's file: the employee is fixed and the month is always said before
 * saving (spec 14 §2.2). A month is chosen by the user or is the only open one; it is never changed
 * silently, and a missing month is created only by its own button.
 */
export function EmployeeEntryDialog({
  employee,
  initialKind,
  onClose,
  onSaved,
}: {
  employee: PayEmployee;
  initialKind: EntryKind;
  /** `unsure`: a save got no answer, so the entries must be read again. */
  onClose: (unsure: boolean) => void;
  onSaved: (entry: RunEntry, run: PayrollRun) => void;
}) {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const monthLabel = useMonthLabel();
  const thisMonth = monthOf(useTodayCivilDate());
  const runs = useApiLoad(
    () => payrollApi.listRuns(client, { legal_entity_id: employee.legal_entity_id, limit: PAYROLL_MAX_PAGE }),
    [client, employee.legal_entity_id],
  );
  /** A month the user chose or created; null = the plan's own proposal. */
  const [chosen, setChosen] = useState<string | null>(null);
  /** After a refusal the month is chosen again by hand: no proposal. */
  const [mustChoose, setMustChoose] = useState(false);
  const [missing, setMissing] = useState(false);
  /** The month whose run was made from this dialog. */
  const [created, setCreated] = useState<string | null>(null);
  const blockRef = useRef<HTMLDivElement>(null);

  const plan = runs.state.status === 'ready' ? planEntryMonth(runs.state.data.items, thisMonth) : null;
  const run =
    plan?.kind !== 'open'
      ? null
      : (plan.runs.find((candidate) => candidate.month === chosen) ?? (mustChoose || chosen !== null ? null : plan.preselected));
  const year = run?.month.slice(0, 4);
  // Only feeds the "same item twice" warning, so a failure is silent.
  const history = useApiLoad(
    () => payrollApi.payHistory(client, employee.id, year ? Number(year) : undefined),
    [client, employee.id, year],
  );
  const existing =
    history.state.status === 'ready' ? (history.state.data.months.find((month) => month.run_id === run?.id)?.entries ?? []) : [];

  function choose(month: string | null) {
    setChosen(month);
    setMissing(false);
    if (month) setMustChoose(false);
  }

  function refused(refusal: EntryRefusal) {
    if (refusal !== 'closed') return;
    setChosen(null);
    setMustChoose(true);
    runs.reload();
    requestAnimationFrame(() => blockRef.current?.focus());
  }

  return (
    <EntryDialog
      run={run}
      employeeId={employee.id}
      existing={existing}
      initialKind={initialKind}
      title={(kind) => `${t(ADD_TITLE[kind])} · ${employee.name} ${employee.code}`}
      submitLabel={(kind) => t(`add.save.${kind}`)}
      onMissingRun={() => {
        setMissing(true);
        blockRef.current?.focus();
      }}
      onRefused={refused}
      onClose={onClose}
      onSaved={onSaved}
      monthField={(refusal) => (
        <div ref={blockRef} tabIndex={-1} role="group" aria-label={t('add.month')} className="flex flex-col gap-2 rounded-input outline-none">
          {runs.state.status === 'loading' ? <LoadingState lines={1} /> : null}
          {runs.state.status === 'failed' ? <ApiFailureState failure={runs.state.failure} onRetry={runs.reload} headingLevel={3} /> : null}
          {plan?.kind === 'open' ? (
            <OpenMonths
              plan={plan}
              run={run}
              ask={plan.runs.length > 1 || run === null}
              error={refusal === 'notInRun' && run ? t('err.notInRun', { month: monthLabel(run.month) }) : missing ? t('add.needMonth') : undefined}
              onChoose={choose}
            />
          ) : null}
          {plan?.kind === 'create' ? (
            <CreateMonth
              plan={plan}
              legalEntityId={employee.legal_entity_id}
              error={missing ? t('add.needMonth') : undefined}
              onReady={(month, made) => {
                choose(month);
                if (made) setCreated(month);
                if (made && runs.state.status === 'ready') runs.setData({ ...runs.state.data, items: [made, ...runs.state.data.items] });
                else runs.reload();
                // The button that was pressed is gone: the month it made is the next thing to read.
                blockRef.current?.focus();
              }}
            />
          ) : null}
          <div role="status" aria-live="polite">
            {run && run.month === created ? (
              <InlineMessage tone="success">{t('open.created', { month: monthLabel(run.month) })}</InlineMessage>
            ) : null}
          </div>
        </div>
      )}
    />
  );
}

function OpenMonths({
  plan,
  run,
  ask,
  error,
  onChoose,
}: {
  plan: Extract<EntryMonthPlan, { kind: 'open' }>;
  run: PayrollRun | null;
  /** More than one open month, or the month must be chosen again: a field. Otherwise plain text. */
  ask: boolean;
  error: string | undefined;
  onChoose: (month: string | null) => void;
}) {
  const { t } = usePayrollTranslation();
  const monthLabel = useMonthLabel();
  const label = (item: PayrollRun) => `${monthLabel(item.month)} · ${t(`status.${item.status}`)}${item.is_trial ? ` · ${t('trial.badge')}` : ''}`;
  // A trial run is never paid and its entries go with it (T-0244 S9): said under the month when it is the chosen one.
  const trialWarning = run?.is_trial ? <InlineMessage tone="warning">{t('trial.target')}</InlineMessage> : null;
  const enters = run ? t(run.status === 'DRAFT' ? 'add.entersDraft' : 'add.entersCalculated') : undefined;
  if (!ask && run) {
    return (
      <div className="text-sm">
        <p className="font-medium">{t('add.month')}</p>
        <p>{label(run)}</p>
        <p className="text-xs text-muted-foreground">{enters}</p>
        {error ? (
          <p role="alert" className="text-xs font-medium text-danger-fg">
            {error}
          </p>
        ) : null}
        {trialWarning}
      </div>
    );
  }
  return (
    <>
      <Field label={t('add.month')} required hint={enters} error={error}>
        {(control) => (
          <Select {...control} value={run?.month ?? ''} onChange={(event) => onChoose(event.target.value || null)}>
            {run ? null : <option value="">{t('add.pickMonth')}</option>}
            {plan.runs.map((item) => (
              <option key={item.id} value={item.month}>
                {label(item)}
              </option>
            ))}
          </Select>
        )}
      </Field>
      {trialWarning}
    </>
  );
}

/** M3–M6: no open run. Says why, and offers the one month that works. */
function CreateMonth({
  plan,
  legalEntityId,
  error,
  onReady,
}: {
  plan: Extract<EntryMonthPlan, { kind: 'create' }>;
  legalEntityId: string;
  error: string | undefined;
  /** `created` is null when someone else made the run first: the runs are read again. */
  onReady: (month: string, created: PayrollRun | null) => void;
}) {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const monthLabel = useMonthLabel();
  const [busy, setBusy] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const next = monthLabel(plan.month);
  const { newest } = plan;
  const why =
    newest === null
      ? t('open.none', { month: next })
      : t(newest.status === 'REVIEWED' ? 'open.reviewed' : newest.status === 'APPROVED' ? 'open.approved' : 'open.locked', {
          month: monthLabel(newest.month),
          next,
        });

  async function create() {
    setBusy(true);
    setFailure(null);
    const outcome = await callApi(() => payrollApi.createRun(client, { legal_entity_id: legalEntityId, month: plan.month }));
    setBusy(false);
    if (outcome.ok) return onReady(plan.month, outcome.data);
    if (outcome.failure.details.some((detail) => detail.code === 'DUPLICATE')) return onReady(plan.month, null);
    setFailure(outcome.failure);
  }

  return (
    <div className="flex flex-col gap-2">
      <p className="text-sm font-medium">{t('add.month')}</p>
      <InlineMessage tone="info">
        <p>{why}</p>
        <div className="mt-2 flex flex-wrap items-center gap-3">
          <Button type="button" variant="outline" className="max-sm:w-full" disabled={busy} onClick={() => void create()}>
            {busy ? t('open.creating') : t('open.create', { month: next })}
          </Button>
          {newest?.status === 'REVIEWED' && newest.approval_request_id ? (
            <Link href={`/requests/${newest.approval_request_id}`} className="font-medium underline underline-offset-4">
              {t('run.openRequest')}
            </Link>
          ) : null}
        </div>
      </InlineMessage>
      {error ? (
        <p role="alert" className="text-xs font-medium text-danger-fg">
          {error}
        </p>
      ) : null}
      {failure ? <SaveFailureMessage failure={failure} denied={t('amountsRight.denied')} /> : null}
    </div>
  );
}
