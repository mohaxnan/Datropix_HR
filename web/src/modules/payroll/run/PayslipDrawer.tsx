import { DownloadIcon, EyeIcon } from 'lucide-react';
import { useState } from 'react';
import { Link } from '@/app/router';
import { SaveFailureMessage } from '@/components/states';
import { Button } from '@/components/ui/button';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi } from '@/lib/apiResult';
import { Badge } from '@/modules/approvals/approvalsUi';
import { saveBlob } from '@/modules/letters/lettersModel';
import { usePdfLanguage } from '@/modules/me/meUi';
import { useMonthLabel } from '@/modules/time/timeUi';
import { EarlierSalaries } from '../payments/paymentsUi';
import { isWithheld } from '../groupedTable';
import { PersonByHand } from '../outsidePayments/outsidePaymentsUi';
import { OutsideRunSection } from '../OutsideRun';
import { PAYROLL_PATHS } from '../paths';
import { payrollApi } from '../payrollApi';
import { linesOfKind } from '../payrollModel';
import type { PayLine, PayrollRun, Payslip, PayslipEmployee } from '../payrollTypes';
import { Sar } from '../payrollUi';
import { usePayrollTranslation } from '../usePayrollTranslation';
import type { DrawerPerson } from './AmountDrawer';
import { Payment } from './CellDrawer';
import type { TableNumbers } from './PersonDrawer';
import { PersonHead, SideDrawer, Steps } from './SideDrawer';

/** His payslip beside the table (T-0280 S5): both sides, the net and how it is paid. How each amount came about is on its page. */
export function PayslipDrawer({
  run,
  person,
  payslip,
  facts,
  tableNumbers,
  leftOut,
  lineLabel,
  before,
  after,
  onPerson,
  onClose,
}: {
  run: PayrollRun;
  person: DrawerPerson;
  payslip: Payslip;
  facts: PayslipEmployee | undefined;
  tableNumbers: TableNumbers;
  /** Why the run does not pay him; null = it does. */
  leftOut: string | null;
  lineLabel: (line: PayLine) => string;
  before: string | null;
  after: string | null;
  onPerson: (id: string) => void;
  onClose: () => void;
}) {
  const { t } = usePayrollTranslation();
  const monthLabel = useMonthLabel();
  const draft = run.status !== 'APPROVED' && run.status !== 'LOCKED';
  const step = (id: string | null) => (id === null ? null : () => onPerson(id));
  return (
    <SideDrawer
      title={t('payslipDrawer.title')}
      description={
        <span className="flex flex-wrap items-center gap-2">
          {monthLabel(run.month)}
          {draft ? <Badge tone="muted" icon={EyeIcon}>{t('payslipDrawer.preview')}</Badge> : null}
        </span>
      }
      onClose={onClose}
      action={<Download key={person.id} run={run} employeeId={person.id} />}
    >
      <PersonHead {...person}>
        <Steps onPrevious={step(before)} onNext={step(after)} />
      </PersonHead>
      {leftOut !== null ? (
        <InlineMessage tone="warning">
          {t('person.leftOut')} {leftOut}
        </InlineMessage>
      ) : null}
      {isWithheld(payslip) ? <InlineMessage tone="warning">{t('payslipDrawer.withheld')}</InlineMessage> : null}
      <Side title={t('payslip.earnings')} lines={linesOfKind(payslip.lines, 'EARNING')} total={payslip.gross_amount} lineLabel={lineLabel} />
      <Side title={t('payslip.deductions')} lines={linesOfKind(payslip.lines, 'DEDUCTION')} total={payslip.deduction_amount} lineLabel={lineLabel} />
      <p className="flex flex-wrap items-center justify-between gap-2 rounded-card bg-muted px-4 py-3.5 font-semibold" data-payslip-net="">
        <span>{t('payslip.net')}</span>{' '}
        <span className="text-xl font-bold">
          <Sar halalas={payslip.net_amount} unit />
        </span>
      </p>
      {payslip.held_amount ? (
        <p className="flex flex-wrap items-center justify-between gap-2 px-4 text-sm text-muted-foreground">
          <span>{t('holds.onPayslip')}</span>{' '}
          <Sar halalas={payslip.held_amount} unit />
        </p>
      ) : null}
      <OutsideRunSection facts={payslip.facts}>{run.status === 'LOCKED' ? <PersonByHand key={person.id} run={run} employeeId={person.id} /> : null}</OutsideRunSection>
      <EarlierSalaries net={payslip.net_amount} earlier={payslip.payment?.earlier} />
      <Payment key={person.id} runId={run.id} employeeId={person.id} facts={facts} tableNumbers={tableNumbers} />
      {draft ? <p className="text-sm text-muted-foreground">{t('payslipDrawer.mayChange')}</p> : null}
      <Link href={PAYROLL_PATHS.payslip(run.id, person.id)} className="w-fit text-sm text-primary underline-offset-4 hover:underline max-md:py-3">
        {t('payslipDrawer.page')}
      </Link>
    </SideDrawer>
  );
}

/** One side of the payslip with its sum, which the server worked out. */
function Side({ title, lines, total, lineLabel }: { title: string; lines: PayLine[]; total: number; lineLabel: (line: PayLine) => string }) {
  const { t } = usePayrollTranslation();
  return (
    <section aria-label={title} className="flex flex-col gap-2">
      <h3 className="text-sm font-semibold">{title}</h3>
      <dl className="flex flex-col gap-3 rounded-card border border-border px-3.5 py-3 text-sm">
        {lines.map((line, index) => (
          // One item can stand here twice, for example with its correction.
          <div key={`${line.code}-${index}`} className="flex items-baseline justify-between gap-4">
            <dt className="text-muted-foreground">{lineLabel(line)}</dt>
            <dd>
              <Sar halalas={line.amount} unit />
            </dd>
          </div>
        ))}
        <div className="flex items-baseline justify-between gap-4 font-semibold not-first:border-t not-first:border-border not-first:pt-3">
          <dt>{t('payslip.total')}</dt>
          <dd>
            <Sar halalas={total} unit />
          </dd>
        </div>
      </dl>
    </section>
  );
}

function Download({ run, employeeId }: { run: PayrollRun; employeeId: string }) {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const language = usePdfLanguage();
  const [busy, setBusy] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  async function download() {
    setBusy(true);
    setFailure(null);
    const outcome = await callApi(() => payrollApi.payslipPdf(client, run.id, employeeId, language));
    setBusy(false);
    if (outcome.ok) saveBlob(`payslip-${run.month}.pdf`, new Blob([outcome.data as BlobPart], { type: 'application/pdf' }));
    else setFailure(outcome.failure);
  }
  return (
    <>
      <Button type="button" className="max-md:h-11" disabled={busy} aria-busy={busy || undefined} onClick={() => void download()}>
        <DownloadIcon aria-hidden="true" />
        {busy ? t('payslip.pdfBusy') : t('payslip.pdf')}
      </Button>
      {failure ? (
        <div className="basis-full">
          <SaveFailureMessage failure={failure} />
        </div>
      ) : null}
    </>
  );
}
