import { useId, useState, type ReactNode } from 'react';
import { ApiFailureState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { useApiClient } from '@/lib/api';
import { useApiLoad } from '@/lib/apiResult';
import { PERMISSION } from '@/lib/permissions';
import { disciplineApi } from '@/modules/discipline/disciplineApi';
import { usePenaltyLabel } from '@/modules/discipline/disciplineUi';
import { useRecordRights } from '../groupRights';
import type { Payslip, PayslipSource } from '../payrollTypes';
import { Sar } from '../payrollUi';
import { usePayrollTranslation } from '../usePayrollTranslation';
import { usePayrunTranslation } from '../usePayrunTranslation';
import { type Fact, FactRows } from './SideDrawer';
import { ViolationDrawer } from './SourceDrawer';
import { type PricedViolation, isDayRounded, violationAmounts } from './violationModel';

/** The violations behind one item of his pay, each with its part of it. */
export const violationsOf = (payslip: Pick<Payslip, 'facts'>, code: string): PayslipSource[] => (payslip.facts.sources ?? []).filter((one) => one.code === code && one.record_kind === 'VIOLATION');

/** The amounts that lead to what the run takes: a day's wage, the penalty, what an objection left of it, and what was taken before. */
export function useWorkingFacts(): (violation: PricedViolation, taken: number | null) => Fact[] {
  const { t } = usePayrunTranslation();
  return (violation, taken) => violationAmounts(violation, taken).map(({ key, halalas }) => ({ label: t(`violation.${key}`), value: <Sar halalas={halalas} unit /> }));
}

/** How a day's wage came about, for a penalty that takes money. */
export function DayNote({ violation }: { violation: PricedViolation }) {
  const { t } = usePayrunTranslation();
  if (violation.deduction_amount === 0) return null;
  return (
    <p className="text-sm text-muted-foreground">
      {t('violation.day')} {isDayRounded(violation) ? t('violation.rounded') : null}
    </p>
  );
}

/** One card for each violation: its amount, how it was worked out, and the way to the violation. */
export function ViolationCards({ records, label, whose }: { records: readonly PayslipSource[]; /** The name of the item. */ label: string; whose: ReactNode }) {
  return records.map((record, index) => <ViolationCard key={`${record.record_id}-${index}`} record={record} n={index + 1} of={records.length} label={label} whose={whose} />);
}

function ViolationCard({ record, n, of, label, whose }: { record: PayslipSource; n: number; of: number; label: string; whose: ReactNode }) {
  const { t } = usePayrollTranslation();
  const { t: words } = usePayrunTranslation();
  const mayRead = useRecordRights().can(PERMISSION.disciplineRead);
  const [open, setOpen] = useState(false);
  const heading = useId();
  return (
    <section aria-labelledby={heading} className="flex flex-col gap-2.5">
      <h3 id={heading} className="text-sm font-semibold">
        {words('violation.card', { n, item: label })}
      </h3>
      {mayRead ? <Worked record={record} /> : <FactRows facts={amountFact(record, t('drawer.amount'))} />}
      {mayRead ? (
        <Button type="button" variant="outline" className="self-start max-md:h-11" aria-haspopup="dialog" onClick={() => setOpen(true)}>
          {t('record.open.VIOLATION')}
          {of > 1 ? ` (${n})` : null}
        </Button>
      ) : null}
      {open ? <ViolationDrawer id={record.record_id} taken={record.amount} whose={whose} onClose={() => setOpen(false)} /> : null}
    </section>
  );
}

const amountFact = ({ amount }: PayslipSource, label: string): Fact[] => (amount === null ? [] : [{ label, value: <Sar halalas={amount} unit /> }]);

function Worked({ record }: { record: PayslipSource }) {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const penalty = usePenaltyLabel();
  const working = useWorkingFacts();
  const { state, reload } = useApiLoad(() => disciplineApi.get(client, record.record_id), [client, record.record_id]);
  const own = amountFact(record, t('drawer.amount'));
  if (state.status !== 'ready') {
    return (
      <>
        <FactRows facts={own} />
        {state.status === 'loading' ? <LoadingState lines={2} /> : <ApiFailureState failure={state.failure} onRetry={reload} />}
      </>
    );
  }
  return (
    <>
      <FactRows facts={[...own, { label: t('record.penalty'), value: penalty(state.data.penalty) }, ...working(state.data, record.amount)]} />
      <DayNote violation={state.data} />
    </>
  );
}
