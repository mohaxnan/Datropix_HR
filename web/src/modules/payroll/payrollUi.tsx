import {
  CheckIcon,
  CircleCheckIcon,
  FileEditIcon,
  CalculatorIcon,
  LockIcon,
  type LucideIcon,
  SendIcon,
} from 'lucide-react';
import { useState } from 'react';
import { Riyal } from '@/components/common/Riyal';
import { SaveFailureMessage } from '@/components/states';
import { Button } from '@/components/ui/button';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi, useApiLoad } from '@/lib/apiResult';
import { cn } from '@/lib/utils';
import { Badge, usePick } from '@/modules/approvals/approvalsUi';
import { useMonthLabel } from '@/modules/time/timeUi';
import { entryRefusalOf } from './entryMonth';
import { payrollApi } from './payrollApi';
import { formatHours, formatSar, isKnownLineCode, readableCode, RUN_STEPS } from './payrollModel';
import type { PayrollRun, Payslip, RunEntry, RunStatus } from './payrollTypes';
import { isCorrected } from './runEntries';
import { usePayrollTranslation } from './usePayrollTranslation';

export const thClasses = 'px-3 py-2.5 text-start font-medium';
export const tdClasses = 'px-3 py-2.5 text-start align-top';
/** Money columns: numbers line up on the end side, in tabular digits. */
export const moneyClasses = 'px-3 py-2.5 text-end align-top tabular-nums whitespace-nowrap';

const STATUS_LOOK: Record<RunStatus, { tone: 'muted' | 'info' | 'warning' | 'success'; icon: LucideIcon }> = {
  DRAFT: { tone: 'muted', icon: FileEditIcon },
  CALCULATED: { tone: 'info', icon: CalculatorIcon },
  REVIEWED: { tone: 'warning', icon: SendIcon },
  APPROVED: { tone: 'success', icon: CircleCheckIcon },
  LOCKED: { tone: 'muted', icon: LockIcon },
  SKIPPED: { tone: 'muted', icon: LockIcon },
};

/** Run status = icon shape + text (never colour alone). */
export function RunStatusBadge({ status }: { status: RunStatus }) {
  const { t } = usePayrollTranslation();
  const look = STATUS_LOOK[status] ?? STATUS_LOOK.DRAFT;
  return (
    <Badge tone={look.tone} icon={look.icon}>
      {t(`status.${status}`)}
    </Badge>
  );
}

/**
 * An amount in SAR from halalas: "12,345.67" kept left-to-right inside Arabic text. `unit` adds the
 * currency ("ر.س" / "SAR"); tables say it once in the caption instead.
 */
export function Sar({ halalas, unit = false, signed = false }: { halalas: number; unit?: boolean; signed?: boolean }) {
  const { t } = usePayrollTranslation();
  const amount = formatSar(halalas, { signed });
  if (unit) return <Riyal amount={amount} unit={t('common.sar')} />;
  return (
    <bdi dir="ltr" className="whitespace-nowrap tabular-nums">
      {amount}
    </bdi>
  );
}

/** A payslip line or an entry: its own free name comes first (T-0180). */
export interface NamedLine {
  code: string;
  name_ar?: string | null;
  name_en?: string | null;
}

/**
 * A payslip / entry line's name. A line with a free name shows that name as it was saved; without an
 * English name the Arabic one is shown everywhere. Any other line is a code, named from the one
 * shared list (payrollModel `isKnownLineCode`): system lines, loans and penalties, the one-off entry
 * types. Any other code (a company component, an older free entry code) shows readable, `_` as a
 * space. `names` = the company's own names that came with ONE payslip or with the run's columns.
 */
export function useLineLabel(names: readonly Payslip['component_names'][number][] = []) {
  const { t } = usePayrollTranslation();
  const pick = usePick();
  return (line: string | NamedLine) => {
    const { code, name_ar, name_en }: NamedLine = typeof line === 'string' ? { code: line } : line;
    if (name_ar) return pick(name_ar, name_en ?? '');
    if (isKnownLineCode(code)) return t(`line.${code}`);
    const own = names.find((name) => name.code === code);
    return own ? pick(own.name_ar, own.name_en) : readableCode(code);
  };
}

type Translate = ReturnType<typeof usePayrollTranslation>['t'];

/** What an entry is worth as text: hours, work days, or riyals. */
export function entryText(entry: Pick<RunEntry, 'kind' | 'amount' | 'overtime_minutes' | 'days'>, t: Translate): string {
  if (entry.kind === 'OVERTIME') return t('entries.hours', { h: formatHours(entry.overtime_minutes ?? 0) });
  if (entry.days) return t('payslip.days', { count: entry.days });
  return `${formatSar(entry.amount ?? 0)} ${t('common.sar')}`;
}

/** The same in a list; `signed` = riyals with their sign, a deduction below zero. */
export function EntryValue({ entry, signed = false }: { entry: RunEntry; signed?: boolean }) {
  const { t } = usePayrollTranslation();
  if (entry.kind === 'OVERTIME' || entry.days) return entryText(entry, t);
  const amount = entry.amount ?? 0;
  return <Sar halalas={signed && entry.kind === 'DEDUCTION' ? -amount : amount} signed={signed} unit />;
}

/** The net under the row's name on a phone, where the net column is off the screen (T-0184). Hidden when the column is in view. */
export function PhoneNet({ halalas }: { halalas: number }) {
  const { t } = usePayrollTranslation();
  return (
    <span className="block text-sm font-semibold whitespace-nowrap text-foreground md:hidden">
      {t('col.net')} <Sar halalas={halalas} unit />
    </span>
  );
}

/**
 * "Items changed after the calculation": the run cannot be sent for approval until it is calculated
 * again (T-0168 G2). On the run page and on the month card of the employee's file.
 */
export function RecalculateNotice({
  run,
  mayManage,
  onRecalculated,
  onStale,
}: {
  run: PayrollRun;
  mayManage: boolean;
  onRecalculated: (run: PayrollRun) => void;
  /** The run closed meanwhile: the screen reads it again. */
  onStale?: () => void;
}) {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const monthLabel = useMonthLabel();
  const [busy, setBusy] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const closed = !!failure && entryRefusalOf(failure.details) === 'closed';

  async function recalculate() {
    setBusy(true);
    setFailure(null);
    const outcome = await callApi(() => payrollApi.calculate(client, run.id));
    setBusy(false);
    if (outcome.ok) return onRecalculated(outcome.data);
    setFailure(outcome.failure);
    if (entryRefusalOf(outcome.failure.details) === 'closed') onStale?.();
  }

  return (
    <div className="flex flex-col gap-2">
      <InlineMessage tone="warning" role="status">
        <p>{t('recalc.need', { month: monthLabel(run.month) })}</p>
        {mayManage ? (
          <>
            <Button type="button" size="sm" className="mt-2 max-sm:h-11 max-sm:w-full" disabled={busy} onClick={() => void recalculate()}>
              <CalculatorIcon aria-hidden="true" />
              {busy ? t('run.calculating') : t('recalc.now')}
            </Button>
            <p className="mt-1 text-xs">{t('recalc.hint')}</p>
          </>
        ) : null}
      </InlineMessage>
      {closed ? (
        <InlineMessage tone="danger" role="alert">
          {t('err.recalcClosed')}
        </InlineMessage>
      ) : failure ? (
        <SaveFailureMessage failure={failure} />
      ) : null}
    </div>
  );
}

/** The company's legal entities (a run is per entity). Failure leaves the list empty. */
export function useLegalEntities() {
  const client = useApiClient();
  const pick = usePick();
  const load = useApiLoad(() => client.GET('/v1/tenancy/legal-entities', { params: { query: { limit: 50 } } }), [client]);
  const list = load.state.status === 'ready' ? load.state.data.items : [];
  const name = (id: string | null | undefined) => {
    const entity = list.find((candidate) => candidate.id === id);
    return entity ? pick(entity.name_ar, entity.name_en) : '—';
  };
  return { load, list, name };
}

/** The run's progress: DRAFT → CALCULATED → REVIEWED → APPROVED → LOCKED, the current step marked. */
export function RunSteps({ run }: { run: Pick<PayrollRun, 'status' | 'payment' | 'is_trial' | 'nobody_to_pay'> }) {
  const { t } = usePayrollTranslation();
  // A trial run is never sent, approved or locked (T-0244 S9): only the steps it can reach.
  const steps = run.is_trial ? RUN_STEPS.filter((step) => step === 'DRAFT' || step === 'CALCULATED') : RUN_STEPS;
  const current = steps.indexOf(run.status);
  // After the lock the salaries are paid: a step that the server counts, not a status of the run (T-0150).
  // A run that pays nobody has no payment step (T-0250 S1).
  const payment = run.status === 'LOCKED' && !run.nobody_to_pay && run.payment && run.payment.state !== 'NOT_TRACKED' ? run.payment.state : null;
  return (
    <ol aria-label={t('run.steps')} className="mb-6 flex flex-wrap items-center gap-2 text-xs">
      {steps.map((step, index) => {
        const done = index < current || (index === current && payment !== null);
        const here = index === current && payment === null;
        return (
          <li
            key={step}
            aria-current={here ? 'step' : undefined}
            className={cn(
              'inline-flex items-center gap-1.5 rounded-badge border px-2 py-1',
              here
                ? 'border-primary bg-primary text-primary-foreground'
                : done
                  ? 'border-success-border bg-success-bg text-success-fg'
                  : 'border-border text-muted-foreground',
            )}
          >
            {done ? <CheckIcon className="size-3.5" aria-hidden="true" /> : null}
            {t(`status.${step}`)}{done ? ' ' : null}
            {done ? <span className="sr-only">{t('run.stepDone')}</span> : null}
          </li>
        );
      })}
      {payment ? (
        <li
          aria-current="step"
          className={cn(
            'inline-flex items-center gap-1.5 rounded-badge border px-2 py-1',
            payment === 'DONE' ? 'border-success-border bg-success-bg text-success-fg' : 'border-primary bg-primary text-primary-foreground',
          )}
        >
          {payment === 'DONE' ? <CheckIcon className="size-3.5" aria-hidden="true" /> : null}
          {t('payments.one')}: {t(`payments.state.${payment}`)}
        </li>
      ) : null}
    </ol>
  );
}

/**
 * An entry that was corrected (T-0197). `stale` = the run has changes after its calculation: this may
 * be one of them, which the server does not say; on the screen of the edit itself it is known.
 */
export function CorrectedNote({ entry, stale }: { entry: RunEntry; stale: boolean }) {
  const { t } = usePayrollTranslation();
  if (!isCorrected(entry)) return null;
  return <p className="text-xs text-muted-foreground">{t(stale ? 'edit.correctedStale' : 'edit.corrected')}</p>;
}
