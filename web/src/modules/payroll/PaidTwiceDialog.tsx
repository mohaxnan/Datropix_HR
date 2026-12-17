import { useEffect, useRef, useState } from 'react';
import { SaveFailureMessage } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Dialog, DialogContent, DialogFooter, DialogTitle } from '@/components/ui/dialog';
import { InlineMessage } from '@/components/ui/field';
import type { ApiFailure } from '@/lib/apiResult';
import { usePick } from '@/modules/approvals/approvalsUi';
import { useEmployeeDirectory, useMonthLabel } from '@/modules/time/timeUi';
import { isRunBusy } from './lateChanges';
import { RunBusy } from './LateChangesPanel';
import { formatHours } from './payrollModel';
import type { Payslip } from './payrollTypes';
import { Sar } from './payrollUi';
import { type PaidBeside, paidBeside } from './runAttendance';
import { usePayrollTranslation } from './usePayrollTranslation';

/**
 * Sending was refused because an entry by hand may pay what the attendance sheet pays too (409 MAY_PAY_TWICE):
 * who, with the amounts. The first button leads to the entries. "Both are right" only opens the second step,
 * which names them again and sends with `accept_repeats`.
 */
export function PaidTwiceDialog({
  codes,
  read,
  sending,
  failure,
  onReview,
  onSend,
  onClose,
}: {
  /** Employee codes, as the server named them. */
  codes: readonly string[];
  read: () => Promise<{ ok: true; data: { payslips: Payslip[] } } | { ok: false; failure: ApiFailure }>;
  sending: boolean;
  failure: ApiFailure | null;
  onReview: () => void;
  onSend: () => void;
  onClose: () => void;
}) {
  const { t } = usePayrollTranslation();
  const [people, setPeople] = useState<PaidBeside[] | 'reading' | 'failed'>('reading');
  const [sure, setSure] = useState(false);
  const [attempt, setAttempt] = useState(0);
  const title = useRef<HTMLHeadingElement>(null);
  const readNow = useRef(read);
  useEffect(() => {
    readNow.current = read;
  });
  useEffect(() => {
    let active = true;
    setPeople('reading');
    void readNow.current().then((outcome) => {
      if (!active) return;
      const found = outcome.ok ? paidBeside(outcome.data.payslips, codes) : [];
      // Nobody is paid twice on a half answer: every named person must be on the list.
      setPeople(found.length === codes.length ? found : 'failed');
    });
    return () => {
      active = false;
    };
  }, [codes, attempt]);
  // The other step replaces the buttons: the focus starts again at the top.
  useEffect(() => title.current?.focus(), [sure]);
  const known = Array.isArray(people) ? people : null;
  const count = codes.length;
  return (
    <Dialog open onOpenChange={(open) => (!open && !sending ? onClose() : undefined)}>
      <DialogContent closeLabel={t('panel.close')} aria-describedby={undefined} onCloseAutoFocus={(event) => event.preventDefault()}>
        <DialogTitle ref={title} tabIndex={-1} className="outline-none">
          {t(sure ? 'twice.sureTitle' : 'twice.title')}
        </DialogTitle>
        {isRunBusy(failure) ? <RunBusy at="send" /> : failure ? <SaveFailureMessage failure={failure} /> : null}
        {people === 'reading' ? (
          <p role="status" className="text-sm text-muted-foreground">
            {t('twice.reading')}
          </p>
        ) : null}
        {people === 'failed' ? (
          <InlineMessage tone="danger" role="alert">
            <p>{t('twice.unread')}</p>
            <Button type="button" size="sm" variant="outline" className="mt-2 max-sm:h-11" onClick={() => setAttempt((n) => n + 1)}>
              {t('approval.retry')}
            </Button>
          </InlineMessage>
        ) : null}
        {known ? (
          <>
            <p className="text-sm">{t(sure ? 'twice.sure' : 'twice.body', { count })}</p>
            <ul className="flex max-h-80 flex-col divide-y divide-border overflow-y-auto rounded-input border border-border text-sm">
              {known.map((person) => (
                <Beside key={person.code} person={person} />
              ))}
            </ul>
            {sure ? null : <p className="text-sm">{t('twice.fix')}</p>}
          </>
        ) : null}
        <DialogFooter>
          {sure ? (
            <>
              {/* "Back" takes the place of "Both are right": a double click there must not send the run. */}
              <Button type="button" className="max-sm:h-11 max-sm:w-full" disabled={sending} onClick={onSend}>
                {t('twice.send')}
              </Button>
              <Button type="button" variant="outline" className="max-sm:h-11 max-sm:w-full" disabled={sending} onClick={() => setSure(false)}>
                {t('twice.back')}
              </Button>
            </>
          ) : (
            <>
              <Button type="button" className="max-sm:h-11 max-sm:w-full" onClick={onReview}>
                {t('twice.review')}
              </Button>
              {known ? (
                <Button type="button" variant="outline" className="max-sm:h-11 max-sm:w-full" onClick={() => setSure(true)}>
                  {t('twice.both')}
                </Button>
              ) : null}
            </>
          )}
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}

function Beside({ person: { code, employeeId, overtime, days, differences } }: { person: PaidBeside }) {
  const { t } = usePayrollTranslation();
  const pick = usePick();
  const monthLabel = useMonthLabel();
  const found = useEmployeeDirectory().byId.get(employeeId);
  const hours = (minutes: number) => t('payslip.hours', { h: formatHours(minutes) });
  return (
    <li className="flex flex-col gap-0.5 px-4 py-2">
      <span className="font-semibold">
        {found ? `${pick(found.full_name_ar, found.full_name_en)} ` : null}
        <bdi dir="ltr" className="font-mono text-xs font-normal text-muted-foreground">{code}</bdi>
      </span>
      {overtime ? (
        <>
          {overtime.sheet > 0 ? <span>{t('twice.overtimeSheet', { h: hours(overtime.sheet) })}</span> : null}
          <span>{t('twice.overtimeEntered', { h: hours(overtime.entered) })}</span>
          <span>
            {t('twice.overtimeSum')} <Sar halalas={overtime.amount} unit />
          </span>
        </>
      ) : null}
      {days ? (
        <span>
          {t('twice.daysEntered', { days: t('payslip.days', { count: days.count }) })} <Sar halalas={days.amount} unit />
        </span>
      ) : null}
      {differences.map(({ month, amount }) => (
        <span key={month}>
          {t('runAttendance.difference', { month: monthLabel(month) })}: <Sar halalas={amount} signed unit />
        </span>
      ))}
    </li>
  );
}
