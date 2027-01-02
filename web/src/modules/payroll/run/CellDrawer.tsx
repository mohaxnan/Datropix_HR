import type { ReactNode } from 'react';
import { InlineMessage, focusRingClasses } from '@/components/ui/field';
import { cn } from '@/lib/utils';
import { usePick } from '@/modules/approvals/approvalsUi';
import type { Payslip, PayslipEmployee, RunEstablishment, RunGroupTotals } from '../payrollTypes';
import { Sar } from '../payrollUi';
import { factText, identityGap, identityText } from '../runSelectionModel';
import { usePayrollTranslation } from '../usePayrollTranslation';
import { WorkDaysSection } from '../WorkDays';
import type { DrawerPerson } from './AmountDrawer';
import { LoansApart } from './LoansApart';
import { NoValue } from './NoValue';
import { FileButton, Insurance, type TableNumbers, useNumbers } from './PersonDrawer';
import { type Fact, FactRows, PersonHead, SideDrawer, Steps } from './SideDrawer';
import { costTotals, loansOf, partTotal } from './runPageModel';

/** What stands behind the cells of the table that are no item and no sum of items (T-0280 S5). */
export type CellSubject = 'payment' | 'insurance' | 'days' | 'cost';

/** A cell of the table as the button that opens what is behind it: its name is what the cell says, whose it is describes it. */
export function CellButton({ about, onOpen, children }: { /** Column and person. */ about: string; onOpen: () => void; children: ReactNode }) {
  return (
    <button
      type="button"
      data-cell-button=""
      aria-haspopup="dialog"
      aria-description={about}
      className={cn('max-w-full cursor-pointer rounded-input text-start underline-offset-4 hover:underline focus-visible:underline', focusRingClasses)}
      onClick={onOpen}
    >
      {children}
    </button>
  );
}

/** One subject of one person, beside the table, with the way to the person before and after him. */
export function CellDrawer({
  subject,
  runId,
  person,
  payslip,
  facts,
  tableNumbers,
  establishment,
  sums,
  leftOut,
  before,
  after,
  onPerson,
  onClose,
}: {
  subject: CellSubject;
  runId: string;
  person: DrawerPerson;
  payslip: Payslip;
  facts: PayslipEmployee | undefined;
  tableNumbers: TableNumbers;
  establishment: RunEstablishment | undefined;
  sums: RunGroupTotals | undefined;
  /** Why the run does not pay him; null = it does. */
  leftOut: string | null;
  before: string | null;
  after: string | null;
  onPerson: (id: string) => void;
  onClose: () => void;
}) {
  const { t } = usePayrollTranslation();
  const step = (id: string | null) => (id === null ? null : () => onPerson(id));
  return (
    <SideDrawer title={t(`cellDrawer.${subject}`)} onClose={onClose}>
      <PersonHead {...person}>
        <Steps onPrevious={step(before)} onNext={step(after)} />
      </PersonHead>
      {leftOut !== null ? (
        <InlineMessage tone="warning">
          {t('person.leftOut')} {leftOut}
        </InlineMessage>
      ) : null}
      {subject === 'payment' ? (
        <>
          <Payment key={person.id} runId={runId} employeeId={person.id} facts={facts} tableNumbers={tableNumbers} />
          <FileButton employeeId={person.id} />
        </>
      ) : null}
      {subject === 'insurance' ? <Insurance payslip={payslip} establishment={establishment} /> : null}
      {subject === 'days' ? <Days payslip={payslip} /> : null}
      {subject === 'cost' ? <Cost sums={sums} /> : null}
    </SideDrawer>
  );
}

/** How he is paid and, for a bank, where to. The numbers only masked, and only for who may see them. */
export function Payment({ runId, employeeId, facts, tableNumbers }: { runId: string; employeeId: string; facts: PayslipEmployee | undefined; tableNumbers: TableNumbers }) {
  const { t } = usePayrollTranslation();
  const pick = usePick();
  const numbers = useNumbers(runId, employeeId, facts, tableNumbers, true);
  if (!facts) return <p className="text-sm text-muted-foreground">{t('cellDrawer.noData')}</p>;
  const cash = facts.salary_destination === 'CASH';
  const rows: Fact[] = [
    { label: t('person.fact.payment'), value: factText(facts, 'payment', pick, t) ?? '—' },
    ...(numbers && !cash
      ? (['bank', 'account'] as const).map((fact): Fact => {
          const text = identityText(numbers.person, fact, pick);
          return {
            label: t(`person.fact.${fact}`),
            value: text === null ? <NoValue why={t(`facts.none.${identityGap(numbers.person, fact, numbers.asked)}`)} /> : fact === 'bank' ? text : <bdi dir="ltr">{text}</bdi>,
          };
        })
      : []),
  ];
  return <FactRows facts={rows} />;
}

function Days({ payslip: { work_days: days } }: { payslip: Payslip }) {
  const { t } = usePayrollTranslation();
  if (!days) return <p className="text-sm text-muted-foreground">{t('cellDrawer.noData')}</p>;
  return <WorkDaysSection days={days} />;
}

/** The parts the server adds up to his cost; his loans are no part of it and stand under it. */
function Cost({ sums }: { sums: RunGroupTotals | undefined }) {
  const { t } = usePayrollTranslation();
  if (sums?.cost === undefined) return <p className="text-sm text-muted-foreground">{t('cellDrawer.noData')}</p>;
  const parts = costTotals(sums);
  return (
    <>
      <FactRows
        facts={[
          ...(['earnings', 'additions', 'deductions', 'employer'] as const).map((part): Fact => ({ label: t(`runPage.figures.${part}`), value: <Sar halalas={part === 'deductions' ? 0 - partTotal(part, parts) : partTotal(part, parts)} unit /> })),
          { label: t('runPage.figures.cost'), value: <strong><Sar halalas={sums.cost} unit /></strong> },
        ]}
      />
      <LoansApart loans={loansOf(sums)} />
    </>
  );
}
