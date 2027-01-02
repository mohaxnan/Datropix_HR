import { InfoIcon } from 'lucide-react';
import { useState, type ReactNode } from 'react';
import { ApiFailureState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { useApiClient } from '@/lib/api';
import { useApiLoad } from '@/lib/apiResult';
import { PERMISSION } from '@/lib/permissions';
import { cn } from '@/lib/utils';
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
export function useWorkingFacts(): (violation: PricedViolation, record: Pick<PayslipSource, 'amount' | 'code'>) => Fact[] {
  const { t } = usePayrunTranslation();
  return (violation, { amount, code }) => violationAmounts(violation, amount, code === 'DISCIPLINARY_REFUND').map(({ key, halalas }) => ({ label: t(`violation.${key}`), value: <Sar halalas={halalas} unit /> }));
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
  return records.map((record, index) => <ViolationCard key={`${record.record_id}-${index}`} record={record} n={index + 1} several={records.length > 1} label={label} whose={whose} />);
}

/** One alone is the amount of the drawer: its card needs no heading, and its button stands under it. Each of several has its own in the card. */
function ViolationCard({ record, n, several, label, whose }: { record: PayslipSource; n: number; several: boolean; label: string; whose: ReactNode }) {
  const { t } = usePayrollTranslation();
  const { t: words } = usePayrunTranslation();
  const mayRead = useRecordRights().can(PERMISSION.disciplineRead);
  const [open, setOpen] = useState(false);
  const ends = useEnds(record);
  const name = words('violation.card', { n, item: label });
  return (
    <section aria-label={name} className={cn('flex flex-col gap-3', several && 'rounded-card border border-border px-4 py-3.5')}>
      {several ? (
        <h3 className="flex items-center gap-2 text-sm font-semibold">
          <InfoIcon className="size-4 shrink-0" aria-hidden="true" />
          {name}
        </h3>
      ) : null}
      {mayRead ? <Worked record={record} bare={several} /> : <FactRows facts={[...ends.amount, ...ends.basis]} bare={several} />}
      {mayRead ? (
        <Button type="button" variant="outline" className="self-start max-md:h-11" aria-haspopup="dialog" onClick={() => setOpen(true)}>
          {t('record.open.VIOLATION')}
          {several ? ` (${n})` : null}
        </Button>
      ) : null}
      {open ? <ViolationDrawer record={record} whose={whose} onClose={() => setOpen(false)} /> : null}
    </section>
  );
}

function Worked({ record, bare }: { record: PayslipSource; bare: boolean }) {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const penalty = usePenaltyLabel();
  const working = useWorkingFacts();
  const ends = useEnds(record);
  const { state, reload } = useApiLoad(() => disciplineApi.get(client, record.record_id), [client, record.record_id]);
  if (state.status !== 'ready') {
    return (
      <>
        <FactRows facts={[...ends.amount, ...ends.basis]} bare={bare} />
        {state.status === 'loading' ? <LoadingState lines={2} /> : <ApiFailureState failure={state.failure} onRetry={reload} />}
      </>
    );
  }
  return (
    <>
      <FactRows facts={[...ends.amount, { label: t('record.penalty'), value: penalty(state.data.penalty) }, ...working(state.data, record), ...ends.basis]} bare={bare} />
      <DayNote violation={state.data} />
    </>
  );
}

/** What the payslip itself says about it: how much at the start, and at the end what that is calculated on. */
function useEnds({ amount }: PayslipSource): { amount: Fact[]; basis: Fact[] } {
  const { t } = usePayrollTranslation();
  const { t: words } = usePayrunTranslation();
  return {
    amount: amount === null ? [] : [{ label: t('drawer.amount'), value: <Sar halalas={amount} unit /> }],
    basis: [{ label: words('violation.basis'), value: words('violation.rules') }],
  };
}
