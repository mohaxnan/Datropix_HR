import { UsersIcon } from 'lucide-react';
import { Switch } from 'radix-ui';
import { type ReactNode, useId } from 'react';
import { useTranslation } from 'react-i18next';
import { currentLocale } from '@/app/i18n';
import { PageHeader } from '@/components/common/PageHeader';
import { Button } from '@/components/ui/button';
import { focusRingClasses } from '@/components/ui/field';
import { cn } from '@/lib/utils';
import { useMonthLabel } from '@/modules/time/timeUi';
import { PAYROLL_PATHS } from '../paths';
import type { PayGroup } from '../payGroups/payGroupsModel';
import { PayGroupBadge, useGroupName } from '../payGroups/PayGroupUi';
import type { PayrollRun } from '../payrollTypes';
import { RunStatusBadge } from '../payrollUi';
import type { TableDesign } from '../tableView';
import { TrialBadge } from '../trial/TrialUi';
import { usePayrollTranslation } from '../usePayrollTranslation';

/** Head of the run page: the way here, the month and its days, how the run stands, and its actions. */
export function RunHeader({ run, entityName, groups, actions }: { run: PayrollRun; entityName: string; groups: readonly PayGroup[]; actions?: ReactNode }) {
  const { t } = usePayrollTranslation();
  const monthLabel = useMonthLabel();
  const { i18n } = useTranslation();
  const locale = currentLocale(i18n) === 'ar' ? 'ar-SA-u-ca-gregory-nu-latn' : 'en-GB-u-ca-gregory';
  // The days of the run without the year, which the title says.
  const day = (date: string) => new Intl.DateTimeFormat(locale, { day: '2-digit', month: 'long', timeZone: 'UTC' }).format(new Date(`${date}T00:00:00Z`));
  const groupName = useGroupName();
  // A run of a group of its own belongs to that group's list; the default group is the legal entity itself.
  const own = run.pay_group && !run.pay_group.is_default ? run.pay_group : null;
  return (
    <PageHeader
      path={[
        { label: t('runPage.path'), href: PAYROLL_PATHS.runs },
        { label: own ? groupName(own) : entityName, href: PAYROLL_PATHS.runsOf(run.legal_entity_id, own ? run.pay_group_id : null) },
        { label: monthLabel(run.month) },
      ]}
      title={t('run.title', { month: monthLabel(run.month) })}
      subtitle={
        <span className="inline-flex flex-wrap items-center gap-x-3 gap-y-1">
          <span>{t('runPage.period', { from: day(run.period_start), to: day(run.period_end) })}</span>
          <RunStatusBadge status={run.status} />
          <TrialBadge run={run} />
          <PayGroupBadge run={run} groups={groups} />
        </span>
      }
      actions={actions}
    />
  );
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
      <UsersIcon aria-hidden="true" />
      {count === null ? t('runPage.leftOut') : t('runPage.leftOutCount', { n: count })}
    </Button>
  );
}
