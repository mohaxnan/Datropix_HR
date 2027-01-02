import { CircleCheckIcon, InfoIcon, TriangleAlertIcon } from 'lucide-react';
import { type ReactNode, useState } from 'react';
import { Link } from '@/app/router';
import { Button, buttonVariants } from '@/components/ui/button';
import { InlineMessage } from '@/components/ui/field';
import { useDateFormatters } from '@/lib/date';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { cn } from '@/lib/utils';
import { usePick } from '@/modules/approvals/approvalsUi';
import { useMonthLabel } from '@/modules/time/timeUi';
import { AttendanceSourceHelp } from './AttendanceSourceHelp';
import { isOpenRun } from './entryMonth';
import { formatHours } from './payrollModel';
import type { PayrollRun, RunAttendance } from './payrollTypes';
import { ByHandPart } from './OutsideRun';
import { Sar, useLegalEntities } from './payrollUi';
import type { LoadedRunAttendance } from './runAttendance';
import { sheetLinks } from './sheetLinks';
import { ConsentDate, WaitingDifferences } from './sending/WaitingDifferences';
import { usePayrollTranslation } from './usePayrollTranslation';
import { useRecordRights } from './groupRights';

type Employee = RunAttendance['left_out'][number];

const LOOK = {
  OPEN: { tone: 'warning', icon: TriangleAlertIcon },
  CHANGED: { tone: 'warning', icon: TriangleAlertIcon },
  READY: { tone: 'success', icon: CircleCheckIcon },
  USED: { tone: 'success', icon: CircleCheckIcon },
  LIVE: { tone: 'info', icon: InfoIcon },
  NONE: { tone: 'info', icon: InfoIcon },
} as const;

type ConsentProps = {
  /** The date of a consent can be recorded: the run is open, and this user manages it. */
  editable: boolean;
  onRun: (run: PayrollRun) => void;
};

/** The state of the sheet while it is read, or when that failed. */
export function Unread({ attendance: { state, refresh } }: { attendance: LoadedRunAttendance }) {
  const { t } = usePayrollTranslation();
  if (state.status === 'ready') return null;
  return state.status === 'loading' ? (
    <p role="status" className="text-sm text-muted-foreground">
      {t('runAttendance.loading')}
    </p>
  ) : (
    <InlineMessage tone="warning" role="status">
      <p>{t('runAttendance.failed')}</p>
      <Button type="button" size="sm" variant="outline" className="mt-2 max-md:h-11" onClick={() => void refresh()}>
        {t('approval.retry')}
      </Button>
    </InlineMessage>
  );
}

/** What is known of each sheet of the run: who confirmed it, or left it out; and who agreed to pay without one that is open (T-0288). */
export function SheetsSaid({ data: { sheets, attendance_accepted: accepted }, className }: { data: RunAttendance; className?: string }) {
  const { t } = usePayrollTranslation();
  const pick = usePick();
  const dates = useDateFormatters();
  return (
    <>
      {sheets.map((sheet) =>
        sheet.confirmed_at ? (
          <p key={`${sheet.legal_entity_id}|${sheet.pay_group_id ?? ''}`} className={className}>
            {t(sheet.confirmed_by ? 'runAttendance.confirmedBy' : 'runAttendance.confirmedAt', {
              name: sheet.confirmed_by ? pick(sheet.confirmed_by.full_name_ar, sheet.confirmed_by.full_name_en) : '',
              date: dates.instant(sheet.confirmed_at),
              n: sheet.version_no ?? 1,
            })}
            {sheet.left_out ? ` ${t('runAttendance.leftOutSheet', { days: sheet.left_out.days_with_punches })}` : sheet.without_effect ? ` ${t('runAttendance.withoutEffect')}` : null}
          </p>
        ) : null,
      )}
      {accepted ? (
        <>
          <p className={className}>{t('withoutSheet.people', { count: accepted.people })}. {t(accepted.by ? 'withoutSheet.agreed' : 'withoutSheet.agreedAt', { name: accepted.by ? pick(accepted.by.full_name_ar, accepted.by.full_name_en) : '', date: dates.instant(accepted.at) })}</p>
          <p className={className}>{t('withoutSheet.later')}</p>
        </>
      ) : null}
    </>
  );
}

/** Where the run takes attendance from, whether its sheet is confirmed and by whom, and the way to it (spec ux/15 §9). */
export function AttendanceState({ run, attendance }: { run: PayrollRun; attendance: LoadedRunAttendance }) {
  const { t } = usePayrollTranslation();
  const monthLabel = useMonthLabel();
  if (attendance.state.status !== 'ready') return <Unread attendance={attendance} />;
  const { source, state, sheets } = attendance.state.data;
  const { tone, icon: Icon } = LOOK[state];
  const sentence =
    state === 'CHANGED' && source !== 'CONFIRMED_SHEET' ? 'SOURCE_CHANGED' : state === 'LIVE' && !isOpenRun(run) ? 'KEPT_LIVE' : state === 'OPEN' && !isOpenRun(run) ? 'OPEN_SENT' : state;
  return (
    <>
      <InlineMessage tone={tone} role="status">
        <div className="flex items-start gap-2">
          <Icon className="mt-0.5 size-4 shrink-0" aria-hidden="true" />
          <div className="flex min-w-0 flex-col items-start gap-1">
            <p className="font-medium">{t(`runAttendance.state.${sentence}`, { month: monthLabel(run.month) })}</p>
            <SheetsSaid data={attendance.state.data} />
          </div>
        </div>
      </InlineMessage>
      {sheets.length > 0 ? <SheetLinks run={run} attendance={attendance.state.data} openOnly={state === 'OPEN'} asButtons /> : null}
    </>
  );
}

/** Everything the run takes from attendance, in the panel its chip opens: what the sheet pays by itself, and who is not in it. */
export function RunAttendanceDetails({ run, attendance, ...given }: { run: PayrollRun; attendance: LoadedRunAttendance } & ConsentProps) {
  const { t } = usePayrollTranslation();
  const monthLabel = useMonthLabel();
  const dates = useDateFormatters();
  const mayReadSettings = usePermissions().can(PERMISSION.settingsRead);
  if (attendance.state.status !== 'ready') return <Unread attendance={attendance} />;
  const { overtime, left_out: leftOut, differences, waiting_differences: waiting, days_left_alone: leftAlone = [] } = attendance.state.data;
  const consent = { ...given, onStale: () => void attendance.refresh() };
  return (
    <>
      <AttendanceState run={run} attendance={attendance} />
      <WaitingDifferences run={run} items={waiting ?? []} {...consent} />
      <SheetOvertime attendance={attendance.state.data} open={overtime.some(({ entered_minutes: entered }) => entered > 0)} />
      {leftOut.length > 0 ? (
        <Fold title={t('runAttendance.leftOut', { count: leftOut.length })}>
          <ul className="flex flex-col gap-1">
            {leftOut.map((employee) => (
              <li key={employee.id}>
                <Person employee={employee} />
              </li>
            ))}
          </ul>
        </Fold>
      ) : null}
      {differences.length > 0 ? (
        <Fold title={t('runAttendance.differences', { count: differences.length })}>
          <ul className="flex flex-col divide-y divide-border">
            {differences.map((difference) => {
              const { employee, month, amount, by_hand } = difference;
              return (
              <li key={`${employee.id}|${month}`} className="flex flex-wrap justify-between gap-x-4 py-1.5">
                <span>
                  <Person employee={employee} />{' '}
                  <span className="text-muted-foreground">{t('runAttendance.difference', { month: monthLabel(month) })}</span>
                </span>
                <Sar halalas={amount} signed unit />
                <ByHandPart amount={by_hand} />
                <ConsentDate run={run} difference={difference} {...consent} />
              </li>
              );
            })}
          </ul>
        </Fold>
      ) : null}
      {leftAlone.length > 0 ? (
        // Open at once: who looks for these days in the payslip does not find them there (T-0293).
        <Fold title={t('runAttendance.leftAlone.title', { count: leftAlone.length })} open>
          <p className="mb-2 text-muted-foreground">{t('runAttendance.leftAlone.about')}</p>
          <ul className="flex flex-col divide-y divide-border">
            {leftAlone.map(({ employee, date, status }) => (
              <li key={`${employee.id}|${date}`} className="flex flex-wrap justify-between gap-x-4 py-1.5">
                <span>
                  <Person employee={employee} /> <span className="text-muted-foreground">{dates.civil(date)}</span>
                </span>
                <span className={cn(status === 'PENDING' && 'font-medium text-warning-fg')}>{t(`runAttendance.leftAlone.status.${status}`, { defaultValue: '' })}</span>
              </li>
            ))}
          </ul>
        </Fold>
      ) : null}
      <Fold title={t('runAttendance.help')}>
        <AttendanceSourceHelp />
        {mayReadSettings ? (
          <p className="mt-2">
            <Link href="/admin/settings/attendance?focus=payroll.attendance_source" className="inline-flex min-h-11 items-center font-medium text-primary underline-offset-4 hover:underline sm:min-h-0">
              {t('source.setting')}
            </Link>
          </p>
        ) : null}
      </Fold>
    </>
  );
}

/** The way to the sheet of the run: to each one when somebody moved between legal entities in the month. */
export function SheetLinks({ run, attendance, openOnly, asButtons = false }: { run: PayrollRun; attendance: RunAttendance | null; openOnly: boolean; /** Where the link is the main thing to do. */ asButtons?: boolean }) {
  const { t } = usePayrollTranslation();
  const entities = useLegalEntities();
  const pick = usePick();
  const mayOpen = useRecordRights().can(PERMISSION.timeAttendanceRead);
  if (!mayOpen) return openOnly ? <p>{t('runAttendance.who')}</p> : null;
  const wanted = sheetLinks(run, (attendance?.sheets ?? []).filter((sheet) => !openOnly || sheet.status === 'OPEN'));
  return (
    <p className={cn('flex flex-wrap gap-x-4', asButtons && 'gap-y-2')}>
      {wanted.map(({ key, href, entity, group }) => (
        <Link
          key={key}
          href={href}
          className={asButtons ? buttonVariants({ className: 'grow max-md:h-11' }) : 'inline-flex min-h-11 items-center font-medium underline underline-offset-4 sm:min-h-0'}
        >
          {wanted.length > 1 ? t('runAttendance.openSheetOf', { entity: group && group === run.pay_group_id && run.pay_group ? pick(run.pay_group.name_ar, run.pay_group.name_en ?? '') : entities.name(entity) }) : t('runAttendance.openSheet')}
        </Link>
      ))}
    </p>
  );
}

/** Overtime the sheet pays by itself, read only, with what was entered by hand beside it (D9). */
export function SheetOvertime({ attendance, open }: { attendance: RunAttendance; open: boolean }) {
  const { t } = usePayrollTranslation();
  const { overtime } = attendance;
  if (overtime.length === 0) return null;
  return (
    <Fold title={t('runAttendance.overtime', { count: overtime.length })} open={open}>
      <p className="mb-2 text-muted-foreground">{t('runAttendance.overtimeNote')}</p>
      <ul className="flex flex-col divide-y divide-border">
        {overtime.map(({ employee, accepted_minutes: accepted, entered_minutes: entered }) => (
          <li key={employee.id} className="flex flex-wrap justify-between gap-x-4 py-1.5">
            <Person employee={employee} />
            <span>
              {t('runAttendance.accepted', { h: t('payslip.hours', { h: formatHours(accepted) }) })}
              {entered > 0 ? (
                <span className="font-semibold text-warning-fg">
                  {' · '}
                  {t('runAttendance.entered', { h: t('payslip.hours', { h: formatHours(entered) }) })} ({t('runAttendance.both')})
                </span>
              ) : null}
            </span>
          </li>
        ))}
      </ul>
    </Fold>
  );
}

function Person({ employee }: { employee: Employee }) {
  const pick = usePick();
  return (
    <span className="font-medium">
      {pick(employee.full_name_ar, employee.full_name_en)}{' '}
      <bdi dir="ltr" className="font-mono text-xs font-normal text-muted-foreground">{employee.employee_code}</bdi>
    </span>
  );
}

/** Closed, its content is not in the page at all: the run already has long tables. */
export function Fold({ title, open = false, children }: { title: string; open?: boolean; children: ReactNode }) {
  const [shown, setShown] = useState(open);
  return (
    <details open={shown} onToggle={(event) => event.target === event.currentTarget && setShown(event.currentTarget.open)} className="rounded-input border border-border px-4 text-sm">
      <summary className="cursor-pointer rounded-input py-2.5 font-medium outline-none focus-visible:ring-2 focus-visible:ring-ring">{title}</summary>
      {shown ? <div className="pb-3">{children}</div> : null}
    </details>
  );
}
