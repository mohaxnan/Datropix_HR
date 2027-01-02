import { useEffect, useRef } from 'react';
import { Button } from '@/components/ui/button';
import { Dialog, DialogContent, DialogFooter, DialogTitle } from '@/components/ui/dialog';
import { InlineMessage } from '@/components/ui/field';
import { usePick } from '@/modules/approvals/approvalsUi';
import { usePeriod } from '../landing/parts';
import { formatHours } from '../payrollModel';
import type { PayrollRun, RunAttendance } from '../payrollTypes';
import { SheetLinks } from '../RunAttendanceBlock';
import type { LoadedRunAttendance } from '../runAttendance';
import { usePayrollTranslation } from '../usePayrollTranslation';
import { SheetWaits, waitsForSomebody } from './RunStages';

/**
 * Before a run is sent while the attendance sheet is open (T-0288): who is paid without attendance, what is not paid of
 * theirs, and what becomes of it. The one button that goes on is the yes: it calculates the run with the mark of exactly
 * these people, and sending is asked as always after it.
 */
export function UnconfirmedDialog({
  run,
  data,
  changed,
  calculating,
  onAgain,
  onProceed,
  onClose,
}: {
  run: PayrollRun;
  data: RunAttendance;
  /** How often the people were others by the time of the yes: they are shown and asked about again. */
  changed: number;
  calculating: boolean;
  onAgain: LoadedRunAttendance['refresh'];
  /** `mark` = that of the people on the screen. */
  onProceed: (mark: string) => void;
  onClose: () => void;
}) {
  const { t } = usePayrollTranslation();
  const pick = usePick();
  const period = usePeriod();
  const title = useRef<HTMLHeadingElement>(null);
  useEffect(() => title.current?.focus(), [changed]);
  const { unconfirmed, sheets } = data;
  if (!unconfirmed) return null;
  // The open sheets may judge other days than each other when somebody moved between groups: each range once.
  const days = [...new Set(sheets.flatMap(({ status, from, to }) => (status === 'OPEN' && from && to ? [period.full({ from, to })] : [])))];
  const more = unconfirmed.people - unconfirmed.employees.length;
  return (
    <Dialog open onOpenChange={(open) => (!open && !calculating ? onClose() : undefined)}>
      <DialogContent
        closeLabel={t('panel.close')}
        aria-describedby={undefined}
        // First what it says, not the bell in it.
        onOpenAutoFocus={(event) => {
          event.preventDefault();
          title.current?.focus();
        }}
        onCloseAutoFocus={(event) => event.preventDefault()}
      >
        <DialogTitle ref={title} tabIndex={-1} className="outline-none">
          {t('withoutSheet.title')}
        </DialogTitle>
        {changed > 0 ? (
          <InlineMessage key={changed} tone="warning" role="alert">
            {t('withoutSheet.changed')}
          </InlineMessage>
        ) : null}
        <div className="flex flex-col gap-1 text-sm">
          {days.map((range) => (
            <p key={range}>{t('withoutSheet.days', { days: range })}</p>
          ))}
          <p className="font-semibold">{t('withoutSheet.people', { count: unconfirmed.people })}</p>
        </div>
        <ul aria-label={t('withoutSheet.people', { count: unconfirmed.people })} className="max-h-48 list-disc overflow-y-auto rounded-input border border-border py-2 ps-8 pe-3 text-sm">
          {unconfirmed.employees.map((person) => (
            <li key={person.id} className="wrap-anywhere">{pick(person.full_name_ar, person.full_name_en)}</li>
          ))}
          {more > 0 ? <li className="text-muted-foreground">{t('withoutSheet.more', { count: more })}</li> : null}
        </ul>
        <InlineMessage tone="warning" className="flex flex-col gap-1">
          <p>{t('withoutSheet.nothing')}</p>
          {unconfirmed.overtime_minutes > 0 ? <p className="font-semibold">{t('withoutSheet.overtime', { h: t('payslip.hours', { h: formatHours(unconfirmed.overtime_minutes) }) })}</p> : null}
          <p>{t('withoutSheet.later')}</p>
        </InlineMessage>
        {waitsForSomebody(run, data) ? (
          <div className="flex flex-col gap-2 text-sm">
            {/* The list below carries these words for a screen reader. */}
            <p aria-hidden="true" className="font-semibold">{t('runPage.sheet.waitsFor')}</p>
            <SheetWaits run={run} data={data} onAgain={onAgain} onLost={() => undefined} />
          </div>
        ) : null}
        <div className="text-sm">
          <SheetLinks run={run} attendance={data} openOnly />
        </div>
        <DialogFooter>
          <Button type="button" className="max-sm:h-11 max-sm:w-full" disabled={calculating} onClick={() => onProceed(unconfirmed.check)}>
            {t(calculating ? 'withoutSheet.calculating' : 'withoutSheet.proceed')}
          </Button>
          <Button type="button" variant="outline" className="max-sm:h-11 max-sm:w-full" disabled={calculating} onClick={onClose}>
            {t('withoutSheet.cancel')}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
