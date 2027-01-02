import { useId } from 'react';
import { Link } from '@/app/router';
import { Button } from '@/components/ui/button';
import { TableRegion } from '@/modules/approvals/approvalsUi';
import { useMonthLabel } from '@/modules/time/timeUi';
import { PAYROLL_PATHS } from '../paths';
import { usePayrollTranslation } from '../usePayrollTranslation';
import { CutoffChip } from './AttendanceDays';
import { GroupMenu } from './GroupMenu';
import { type GroupRow, type StepPeople, alertOf, employeesOf, isOldCount, startOf, statusOf, stepPeopleOf } from './landingModel';
import { MonthAlert, PayDate, PayDayChip, RunFacts, StartButton, StatusChips, UnskipButton } from './parts';
import type { GroupTasks } from './useGroupTasks';

export const headCell = 'h-14 px-3.5 text-start text-sm font-semibold';
export const bodyCell = 'px-3.5 py-3 text-start align-middle';

/** The groups of a month as a list: how each stands, how many it pays, and the way to all its runs. */
export function GroupList({ rows, month, today, nameOf, people, payDates, withoutSheet, stepPeople, tasks }: { withoutSheet: ReadonlySet<string>;  rows: readonly GroupRow[]; month: string; today: string; nameOf: (row: GroupRow) => { name: string; beside: string | null }; /** The people of each group; null = not known. */ people: ReadonlyMap<string, number> | null; /** The day each group pays. */ payDates: ReadonlyMap<string, string>; stepPeople: ReadonlyMap<string, StepPeople>; tasks: GroupTasks }) {
  const { t } = usePayrollTranslation();
  const monthLabel = useMonthLabel();
  const caption = t('landing.groups', { month: monthLabel(month) });
  return (
    <TableRegion label={caption}>
      <table className="w-full text-sm">
        <caption className="sr-only">{caption}</caption>
        <thead className="bg-muted">
          <tr>
            <th scope="col" className={headCell}>{t('landing.col.group')}</th>
            <th scope="col" className={headCell}>{t('landing.col.status')}</th>
            <th scope="col" className={headCell}>{t('landing.col.employees')}</th>
            <th scope="col" className={headCell}><span className="sr-only">{t('landing.col.actions')}</span></th>
          </tr>
        </thead>
        {rows.map((row) => (
          <ListRow key={row.group.id} row={row} {...nameOf(row)} month={month} today={today} employees={employeesOf(row, people)} payDate={row.run?.pay_date ?? payDates.get(row.group.id) ?? null} decides={stepPeopleOf(row, month, today, stepPeople)?.decides ?? false} withoutSheet={withoutSheet.has(row.group.id)} tasks={tasks} />
        ))}
      </table>
    </TableRegion>
  );
}

function ListRow({ row, name, beside, month, today, employees, payDate, decides, withoutSheet, tasks }: { withoutSheet: boolean;  row: GroupRow; name: string; beside: string | null; month: string; today: string; employees: number | null; payDate: string | null; decides: boolean; tasks: GroupTasks }) {
  const { t } = usePayrollTranslation();
  const alertId = useId();
  const { group, run } = row;
  const alert = alertOf(row, month);
  return (
    // A body of its own: the alert is a part of its group.
    <tbody data-group-row={group.id}>
      <tr className="h-14.5 border-t border-border">
        <th scope="row" className={`${bodyCell} font-semibold`}>
          {name}
          {beside ? <span className="block text-xs font-normal text-muted-foreground">{beside}</span> : null}
          <PayDate date={payDate} />
        </th>
        <td className={bodyCell}>
          <span className="flex flex-wrap items-center gap-1.5">
            <StatusChips run={run} later={row.later} />
            <PayDayChip row={row} payDate={payDate} month={month} today={today} employees={employees} />
          </span>
          <CutoffChip run={run} group={group} name={name} tasks={tasks} />
          {run ? <RunFacts run={run} withoutSheet={withoutSheet} className="mt-1" /> : null}
        </td>
        <td className={`${bodyCell} tabular-nums`}>
          {employees ?? '—'}{' '}
          {isOldCount(row) ? <span className="block text-xs text-muted-foreground">{t('landing.count.oldRow')}</span> : null}
        </td>
        <td className={bodyCell}>
          <span className="flex items-center justify-end gap-2">
            {!run ? (
              <StartButton row={row} name={name} month={month} today={today} alertId={alertId} tasks={tasks} />
            ) : run.status === 'LOCKED' ? (
              <>
                {/* The payment first: it is what is left to do. A run without a payment to follow has no payment stage to open. */}
                {statusOf(run) === 'locked' ? null : <RowLink href={PAYROLL_PATHS.payments(run.id)} text={t('landing.payment')} name={name} />}
                <RowLink href={PAYROLL_PATHS.run(run.id)} text={t('landing.calculation')} name={name} />
              </>
            ) : (
              <>
                <UnskipButton run={run} later={row.later} group={group} name={name} tasks={tasks} />
                <RowLink href={PAYROLL_PATHS.run(run.id)} text={t('landing.open')} name={name} />
              </>
            )}
            <GroupMenu group={group} name={name} month={month} tasks={tasks} trial={startOf(row, month, today) === 'open'} run={run} later={row.later} decides={decides} />
          </span>
        </td>
      </tr>
      {alert ? (
        <tr>
          <td colSpan={4} className="px-1.5 pb-1.5">
            <MonthAlert id={alertId} alert={alert} group={group} name={name} month={month} tasks={tasks} className="max-md:sticky max-md:start-1.5 max-md:w-80" />
          </td>
        </tr>
      ) : null}
    </tbody>
  );
}

function RowLink({ href, text, name }: { href: string; text: string; name: string }) {
  return (
    <Button asChild variant="outline" className="max-md:h-11">
      <Link href={href}>
        {text} <span className="sr-only">({name})</span>
      </Link>
    </Button>
  );
}
