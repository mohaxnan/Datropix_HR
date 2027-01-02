import { Switch } from 'radix-ui';
import { type ReactNode, useId } from 'react';
import { useTranslation } from 'react-i18next';
import { currentLocale } from '@/app/i18n';
import { PageHeader } from '@/components/common/PageHeader';
import { Button } from '@/components/ui/button';
import { focusRingClasses } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { useApiLoad } from '@/lib/apiResult';
import { useTodayCivilDate } from '@/lib/date';
import { cn } from '@/lib/utils';
import { useMonthLabel } from '@/modules/time/timeUi';
import { PAYROLL_PATHS } from '../paths';
import { useGroupName, useDayLabel } from '../payGroups/PayGroupUi';
import { ownDaysOf } from '../payGroups/cutoffModel';
import { payGroupsApi } from '../payGroups/payGroupsApi';
import type { PayrollRun } from '../payrollTypes';
import type { TableDesign } from '../tableView';
import { usePayrollTranslation } from '../usePayrollTranslation';

/** Head of the run page: the way here, the month and its days, and its actions. How the run stands is under it. */
export function RunHeader({ run, entityName, actions }: { run: PayrollRun; entityName: string; actions?: ReactNode }) {
  const { t } = usePayrollTranslation();
  const monthLabel = useMonthLabel();
  const period = useRunPeriod(run);
  const attendance = useRunAttendanceDays(run);
  const name = useRunName(run, entityName);
  return (
    <PageHeader
      path={[
        { label: t('runPage.path'), href: PAYROLL_PATHS.monthRuns({ month: run.month }) },
        { label: name, href: run.pay_group_id ? PAYROLL_PATHS.groupRuns(run.pay_group_id) : PAYROLL_PATHS.monthRuns({ entity: run.legal_entity_id, month: run.month }) },
        { label: monthLabel(run.month) },
      ]}
      title={t('run.title', { month: monthLabel(run.month) })}
      subtitle={
        <>
          <span className="block">{period}</span>
          {attendance ? <span className="block">{attendance}</span> : null}
          <RunDates run={run} />
        </>
      }
      actions={actions}
    />
  );
}

/** The day the salaries are transferred, and until it comes the day the payslips of a locked run are shared; nothing where the group has none. */
function RunDates({ run }: { run: PayrollRun }) {
  const { t } = usePayrollTranslation();
  const day = useDayLabel();
  const today = useTodayCivilDate();
  const { pay_date: payDate, payslips_shared_from: shared } = run;
  return (
    <>
      {payDate ? <span className="block">{t('paySettings.payDay.on', { date: day(payDate) })}</span> : null}
      {run.status === 'LOCKED' && run.pay_group_id && shared && shared > today ? <SharedFrom groupId={run.pay_group_id} date={day(shared)} /> : null}
    </>
  );
}

/** The day is written on the run also while its group shares no payslips: then no day is promised. */
function SharedFrom({ groupId, date }: { groupId: string; date: string }) {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const { state } = useApiLoad(() => payGroupsApi.settings(client, groupId), [client, groupId]);
  if (state.status !== 'ready') return null;
  return <span className="block">{state.data.payslip_sharing.enabled ? t('paySettings.sharing.fromDate', { date }) : t('paySettings.sharing.isOff')}</span>;
}

/** "From 01 May to 31 May": the days of the run without the year, which the title says. */
export function useRunPeriod(run: PayrollRun): string {
  const { t } = usePayrollTranslation();
  const day = useDayMonth();
  return t('runPage.period', { from: day(run.period_start), to: day(run.period_end) });
}

/** The days whose attendance the run counts, where they are not those it pays (T-0288). */
export function useRunAttendanceDays(run: PayrollRun): string | null {
  const { t } = usePayrollTranslation();
  const day = useDayMonth();
  const own = ownDaysOf(run);
  return own ? t('runPage.attendanceDays', { from: day(own.from), to: day(own.to) }) : null;
}

function useDayMonth(): (date: string) => string {
  const { i18n } = useTranslation();
  const locale = currentLocale(i18n) === 'ar' ? 'ar-SA-u-ca-gregory-nu-latn' : 'en-GB-u-ca-gregory';
  return (date) => new Intl.DateTimeFormat(locale, { day: '2-digit', month: 'long', timeZone: 'UTC' }).format(new Date(`${date}T00:00:00Z`));
}

/** Whose run it is: its pay group, and for the default one the legal entity whose name it carries. */
export function useRunName(run: PayrollRun, entityName: string): string {
  const groupName = useGroupName();
  return run.pay_group && !run.pay_group.is_default ? groupName(run.pay_group) : entityName;
}

/** Between the two looks of the page; the choice is remembered with the rest of the reader's view. */
export function DesignSwitch({ design, onDesign }: { design: TableDesign; onDesign: (next: TableDesign) => void }) {
  const { t } = usePayrollTranslation();
  const id = useId();
  return (
    <div className="flex items-center gap-2.5 max-md:min-h-11">
      <Switch.Root
        id={id}
        checked={design === 'new'}
        onCheckedChange={(on) => onDesign(on ? 'new' : 'old')}
        className={cn('inline-flex h-6 w-10 shrink-0 cursor-pointer items-center rounded-badge bg-input p-0.5 data-[state=checked]:bg-primary', focusRingClasses)}
      >
        <Switch.Thumb className="block size-5 rounded-badge bg-background transition-transform motion-reduce:transition-none data-[state=checked]:translate-x-4 rtl:data-[state=checked]:-translate-x-4" />
      </Switch.Root>
      <label htmlFor={id} className="cursor-pointer text-control">
        {t('runPage.newTable')}
      </label>
    </div>
  );
}

/** Opens the people the run does not pay; without a number when their list could not be read (the panel says so). */
export function LeftOutButton({ count, onOpen }: { count: number | null; onOpen: () => void }) {
  const { t } = usePayrollTranslation();
  return (
    <Button type="button" variant="outline" className="max-md:h-11" aria-haspopup="dialog" onClick={onOpen}>
      {count === null ? t('runPage.leftOut') : t('runPage.leftOutCount', { n: count })}
    </Button>
  );
}
