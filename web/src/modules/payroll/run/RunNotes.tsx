import { type ReactNode, Suspense, lazy } from 'react';
import { InlineMessage } from '@/components/ui/field';
import { useMonthLabel } from '@/modules/time/timeUi';
import { ApprovalProgress } from '../ApprovalProgress';
import { RunDayRulesNote } from '../calcSettings/calcSettingsUi';
import { isOpenRun } from '../entryMonth';
import { LegalHintsNote } from '../LegalHints';
import { NobodyToPayNote, isNobodyToPay } from '../payGroups/PayGroupUi';
import { CarriedSalaries } from '../payments/CarriedSalaries';
import type { PayrollRun, RunEntry } from '../payrollTypes';
import { reopenedSinceSent } from '../reopen/reopenModel';
import type { RunRequest, RunReturn } from '../ReturnedRun';
import type { LoadedRunAttendance } from '../runAttendance';
import { ClosedNote } from '../RunTableEntries';
import { AllowedByCourt } from '../sending/AllowedByCourt';
import type { LoadedStops } from '../sending/SendingStops';
import { isTrial } from '../trial/trialModel';
import { TrialRunNote } from '../trial/TrialUi';
import { usePayrollTranslation } from '../usePayrollTranslation';
import { PayNotes, type PayNotesOfRun } from './payNotes';

/** Only for a reopened run, and only with its right (T-0244 S2): its own chunk. */
const ReopenHistory = lazy(() => import('../reopen/ReopenHistory').then((module) => ({ default: module.ReopenHistory })));

/**
 * Everything worth knowing about the run that asks for nothing now (T-0278 S2): it stands in a panel of the ⋮ menu, not
 * on the page. What stops the run or is refused is a line on the page; what one person's pay needs is beside his name.
 */
export function RunNotes({
  run,
  request,
  returned,
  notes,
  stops,
  entries,
  mayManage,
  mayEdit,
  onEntries,
  onWarned,
  children,
}: {
  run: PayrollRun;
  request: RunRequest;
  returned: RunReturn;
  notes: PayNotesOfRun;
  stops: LoadedStops;
  entries: readonly RunEntry[];
  mayManage: boolean;
  /** The right to change its amounts. */
  mayEdit: boolean;
  /** Leads to the entries of the month. */
  onEntries: () => void;
  /** Leads to the people with warnings. */
  onWarned: () => void;
  children?: ReactNode;
}) {
  const { t } = usePayrollTranslation();
  const monthLabel = useMonthLabel();
  const trial = isTrial(run);
  const open = isOpenRun(run);
  return (
    <>
      {/* The parts bring their own space for a page; here the panel spaces them. */}
      <div className="peer flex flex-col gap-4 text-sm *:my-0">
        {children}
        {/* Reopened and not sent since: the request on the run approved the version that was reopened. */}
        {reopenedSinceSent(run) ? null : <ApprovalProgress request={request} />}
        {run.status === 'REVIEWED' && returned.kind !== 'returned' && returned.kind !== 'rejected' ? <p>{t('run.waitingApproval')}</p> : null}
        <TrialRunNote run={run} />
        {/* Never sent, skipped or locked (T-0244 S9): one line says why. */}
        {trial ? <p>{t('trial.whyNoSend')}</p> : null}
        {trial && open ? <p>{t('trial.noEntries')}</p> : null}
        <NobodyToPayNote run={run} />
        {run.status === 'LOCKED' && run.payment && !isNobodyToPay(run) ? (
          <p>
            {t(run.payment.state === 'NOT_TRACKED' ? 'payments.notTracked' : run.payment.state === 'DONE' ? 'payments.dueEmpty' : run.payment.due.people === 0 ? 'payments.runDenied' : 'payments.runInfo')}
          </p>
        ) : null}
        {trial && open ? null : returned.kind === 'loading' ? null : <ClosedNote run={run} returned={returned} mayManage={mayManage} mayEdit={mayEdit} />}
        {run.previous_month_skipped ? <p>{t('skip.previousSkipped', { month: monthLabel(run.previous_month_skipped) })}</p> : null}
        <RunDayRulesNote run={run} />
        <PayNotes run={run} notes={notes} onWarned={onWarned} />
        <LegalHintsNote items={entries} onShow={onEntries} />
        <AllowedByCourt items={stops.allowed} />
        {/* In none of the figures (spec 16 §6.3); read again with every new state of the run. */}
        <CarriedSalaries key={`${run.status}-${run.calculated_at ?? ''}`} run={run} />
        {(run.reopen_count ?? 0) > 0 ? (
          <Suspense fallback={null}>
            <ReopenHistory run={run} />
          </Suspense>
        ) : null}
      </div>
      <p className="hidden text-sm text-muted-foreground peer-empty:block">{t('runPage.notes.empty')}</p>
    </>
  );
}

/** Before sending: everything that can change what is paid, in the dialog that asks (T-0278 S2). */
export function SendNotes({ run, notes, attendance, stops, entries }: { run: PayrollRun; notes: PayNotesOfRun; attendance: LoadedRunAttendance; stops: LoadedStops; entries: readonly RunEntry[] }) {
  const { t } = usePayrollTranslation();
  const warned = notes.warned ?? run.warning_count;
  const data = attendance.state.status === 'ready' ? attendance.state.data : null;
  const waiting = data?.waiting_differences?.length ?? 0;
  return (
    <>
      {warned > 0 ? <InlineMessage tone="warning">{t('run.openWarnings', { count: warned })}</InlineMessage> : null}
      <InlineMessage tone="warning" className="flex flex-col gap-2 empty:hidden">
        <PayNotes run={run} notes={notes} />
        {waiting > 0 ? <p>{t('waiting.title', { count: waiting })}</p> : null}
        {/* Agreed to a moment ago or by somebody else: said again where the run is sent (T-0288). */}
        {data?.unconfirmed ? (
          <p>
            {t('withoutSheet.people', { count: data.unconfirmed.people })}. {t('withoutSheet.later')}
          </p>
        ) : null}
      </InlineMessage>
      <div className="contents *:my-0">
        <AllowedByCourt items={stops.allowed} />
        <LegalHintsNote items={entries} onShow={null} />
        <CarriedSalaries run={run} readOnly />
      </div>
    </>
  );
}
