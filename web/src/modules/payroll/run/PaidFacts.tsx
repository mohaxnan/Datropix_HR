import type { ReactNode } from 'react';
import { InlineMessage } from '@/components/ui/field';
import { useMonthLabel } from '@/modules/time/timeUi';
import { useGroupName } from '../payGroups/PayGroupUi';
import type { PayrollRun } from '../payrollTypes';
import { Sar } from '../payrollUi';
import { usePayrollTranslation } from '../usePayrollTranslation';
import type { PaidFigures } from './paidFigures';
import { LineButton } from './RunLine';
import type { Fact } from './SideDrawer';

// Whom the run pays and how much, for the two questions that decide on it: sending and approving (q1084-1, q1098-2).

/** Which run is asked about: its legal entity, its group where it is not the default one, and its month. */
export function WhichRun({ run, entityName }: { run: Pick<PayrollRun, 'month' | 'pay_group'>; entityName: string }) {
  const monthLabel = useMonthLabel();
  const groupName = useGroupName();
  const group = run.pay_group && !run.pay_group.is_default ? groupName(run.pay_group) : null;
  return (
    <p data-which-run="" className="text-sm font-medium wrap-anywhere">
      {[entityName, ...(group && group !== entityName ? [group] : []), monthLabel(run.month)].join(' · ')}
    </p>
  );
}

/** Whom the run pays and the net they get, then how many are left out; nothing while that is not known. */
export function paidFacts(paid: PaidFigures, t: ReturnType<typeof usePayrollTranslation>['t']): Fact[] {
  if (paid.state === 'checking' || paid.state === 'failed') return [];
  const count = (n: number): ReactNode => <span className="tabular-nums">{n}</span>;
  return [
    { label: t(paid.state === 'known' ? 'runPage.paid.people' : 'totals.employees'), value: count(paid.people) },
    { label: t('totals.net'), value: paid.net === null ? '—' : <Sar halalas={paid.net} unit /> },
    ...(paid.state === 'known' ? [{ label: t('runPage.paid.leftOut'), value: count(paid.leftOut) }] : []),
  ];
}

/** What is not known about those figures. */
export function PaidDoubt({ paid, failed, onRetry }: { paid: PaidFigures; /** What cannot be done while they could not be read. */ failed: string; onRetry: () => void }) {
  const { t } = usePayrollTranslation();
  if (paid.state === 'checking') return <p role="status" className="text-sm text-muted-foreground">{t('runPage.paid.checking')}</p>;
  if (paid.state === 'failed') {
    return (
      <InlineMessage tone="warning" role="alert" className="flex flex-wrap items-center justify-between gap-2">
        <p>{failed}</p>
        <LineButton onClick={onRetry}>{t('approval.retry')}</LineButton>
      </InlineMessage>
    );
  }
  const text = paid.state === 'whole' ? t('runPage.paid.whole') : paid.net === null ? t('runPage.paid.netHidden') : null;
  return text ? <p className="text-sm text-muted-foreground">{text}</p> : null;
}
