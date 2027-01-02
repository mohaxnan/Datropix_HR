import { DownloadIcon, PrinterIcon } from 'lucide-react';
import { Fragment, useEffect, useState } from 'react';
import { Link, navigate, useLocationSearch } from '@/app/router';
import { ApiFailureState, LoadingState, SaveFailureMessage } from '@/components/states';
import { Button } from '@/components/ui/button';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi, useApiLoad } from '@/lib/apiResult';
import { useDateFormatters } from '@/lib/date';
import { usePick } from '@/modules/approvals/approvalsUi';
import { saveBlob } from '@/modules/letters/lettersModel';
import { usePdfLanguage } from '@/modules/me/meUi';
import { PEOPLE_PATHS } from '@/modules/people/paths';
import { useEmployeeDirectory, useMonthLabel } from '@/modules/time/timeUi';
import { OvertimeRow } from './OvertimeExplanation';
import { overtimeMinutes } from './overtimeHours';
import { BaseProblems, LineFormulaRow, WarningDetail } from './formula/LineFormula';
import { useRunOwner } from './payGroups/PayGroupUi';
import { PersonByHand } from './outsidePayments/outsidePaymentsUi';
import { OutsideRunSection } from './OutsideRun';
import { PAYROLL_PATHS } from './paths';
import { PaymentBlock } from './payments/PaymentBlock';
import { EarlierSalaries } from './payments/paymentsUi';
import { payrollApi } from './payrollApi';
import { AttendanceFacts } from './AttendanceFacts';
import { CarriedForwardSection, DamageLineNote } from './CarriedForward';
import { isOpenRun } from './entryMonth';
import { carriedOf, formatHours, linesOfKind, warningText } from './payrollModel';
import type { PayLine } from './payrollTypes';
import { Sar, useLegalEntities, useLineLabel } from './payrollUi';
import { RiyalText } from './RiyalText';
import { usePayrollTranslation } from './usePayrollTranslation';
import { CorrectionPaperButton, PayslipCorrectionsSection } from './PayslipCorrections';
import { useLeftPayslip } from './returnToRow';
import { WorkDaysSection } from './WorkDays';
import { WhileInView, useRecordRights } from './groupRights';
import { PERMISSION } from '@/lib/permissions';
import { useAllPayslips } from './run/payslips';

/**
 * `/payroll/runs/<run>/payslips/<employee>` — one employee's payslip, laid out to print on one A4
 * page (the app shell and the buttons are hidden in print). Arabic RTL first; amounts in SAR.
 */
export function PayslipPage({ runId, employeeId }: { runId: string; employeeId: string }) {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const pick = usePick();
  const dates = useDateFormatters();
  const monthLabel = useMonthLabel();
  const ownerOf = useRunOwner(useLegalEntities());
  const mayFile = useRecordRights().can(PERMISSION.employeeRead);
  const directory = useEmployeeDirectory();
  useLeftPayslip(runId, employeeId);
  const run = useApiLoad(() => payrollApi.getRun(client, runId), [client, runId]);
  // Without the employee list his name is with the payslips of the run (T-0280 S1c).
  const named = useAllPayslips(runId, !mayFile && run.state.status === 'ready' ? run.state.data.calculated_at : null);
  const payslip = useApiLoad(() => payrollApi.getPayslip(client, runId, employeeId), [client, runId, employeeId]);
  const shown = payslip.state.status === 'ready' ? payslip.state.data : undefined;
  const lineLabel = useLineLabel(shown?.component_names, shown?.facts);
  const language = usePdfLanguage();
  const [busy, setBusy] = useState(false);
  const [pdfFailure, setPdfFailure] = useState<ApiFailure | null>(null);

  const search = useLocationSearch();
  const [justCorrected] = useState(() => new URLSearchParams(search).has('corrected'));
  // Said once: a reload must not say it again.
  useEffect(() => {
    if (justCorrected) navigate(PAYROLL_PATHS.payslip(runId, employeeId), { replace: true });
  }, [justCorrected, runId, employeeId]);

  async function downloadPdf(month: string) {
    setBusy(true);
    setPdfFailure(null);
    const outcome = await callApi(() => payrollApi.payslipPdf(client, runId, employeeId, language));
    setBusy(false);
    if (outcome.ok) saveBlob(`payslip-${month}.pdf`, new Blob([outcome.data as BlobPart], { type: 'application/pdf' }));
    else setPdfFailure(outcome.failure);
  }

  if (run.state.status === 'loading' || payslip.state.status === 'loading') return <LoadingState lines={10} />;
  if (run.state.status === 'failed') return <ApiFailureState failure={run.state.failure} onRetry={run.reload} />;
  if (payslip.state.status === 'failed') return <ApiFailureState failure={payslip.state.failure} onRetry={payslip.reload} />;
  const current = run.state.data;
  const slip = payslip.state.data;
  const person = named.state.status === 'ready' ? named.state.data.people.get(employeeId) : undefined;
  const name = directory.name(employeeId) || (person?.full_name_ar ? pick(person.full_name_ar, person.full_name_en ?? '') : '') || t('common.unknownEmployee');
  const earnings = linesOfKind(slip.lines, 'EARNING');
  const deductions = linesOfKind(slip.lines, 'DEDUCTION');
  const employer = linesOfKind(slip.lines, 'EMPLOYER');
  const fromSheet = slip.facts.attendance?.overtime_minutes ?? 0;
  const { byHand } = overtimeMinutes(slip.facts);
  const draft = current.status !== 'APPROVED' && current.status !== 'LOCKED';

  const quantity = (line: PayLine) =>
    line.quantity === null || line.unit === null
      ? null
      : line.unit === 'DAYS'
        ? t('payslip.days', { count: line.quantity })
        : t('payslip.hours', { h: formatHours(line.quantity) });

  const section = (title: string, lines: PayLine[], total: number | null) => (
    <section className="break-inside-avoid">
      <h2 className="mb-2 text-sm font-semibold">{title}</h2>
      <table className="w-full text-sm">
        <caption className="sr-only">{title}</caption>
        <thead className="border-b border-border text-muted-foreground">
          <tr>
            <th scope="col" className="py-1.5 text-start font-medium">{t('payslip.item')}</th>
            <th scope="col" className="py-1.5 text-start font-medium">{t('payslip.quantity')}</th>
            <th scope="col" className="py-1.5 text-end font-medium"><RiyalText>{t('payslip.amount')}</RiyalText></th>
          </tr>
        </thead>
        <tbody>
          {lines.length === 0 ? (
            <tr>
              <td colSpan={3} className="py-1.5 text-muted-foreground">
                {t('payslip.none')}
              </td>
            </tr>
          ) : (
            lines.map((line, index) => (
              <Fragment key={`${line.code}-${index}`}>
                <tr className={line.overtime || line.formula ? undefined : 'border-b border-border'}>
                  <th scope="row" className="py-1.5 text-start font-normal">
                    {lineLabel(line)}
                    {line.correction ? (
                      <span className="mt-1 flex flex-wrap gap-2 print:hidden">
                        <CorrectionPaperButton id={line.correction.id} month={line.correction.month} />
                      </span>
                    ) : null}
                    {line.rate_bp !== null ? (
                      <span className="text-muted-foreground"> ({t('payslip.rate', { rate: (line.rate_bp / 100).toFixed(2) })})</span>
                    ) : null}
                    <DamageLineNote code={line.code} />
                  </th>
                  <td className="py-1.5 text-muted-foreground">{quantity(line) ?? '—'}</td>
                  <td className="py-1.5 text-end">
                    <Sar halalas={line.amount} />
                  </td>
                </tr>
                <OvertimeRow line={line} columns={3} />
                <LineFormulaRow line={line} columns={3} />
              </Fragment>
            ))
          )}
        </tbody>
        {total !== null ? (
          <tfoot className="font-semibold">
            <tr>
              <th scope="row" colSpan={2} className="py-1.5 text-start">
                {t('payslip.total')}
              </th>
              <td className="py-1.5 text-end">
                <Sar halalas={total} unit />
              </td>
            </tr>
          </tfoot>
        ) : null}
      </table>
    </section>
  );

  return (
    <WhileInView payGroupId={current.pay_group_id}>
      <div className="mb-4 flex flex-wrap items-center justify-between gap-2 print:hidden">
        <p className="flex flex-wrap gap-x-6 gap-y-1 text-sm">
          <Link href={PAYROLL_PATHS.run(runId)} className="text-primary underline-offset-4 hover:underline">
            {t('payslip.back')}
          </Link>
          {mayFile ? (
            <Link href={PEOPLE_PATHS.employeePay(employeeId)} className="text-primary underline-offset-4 hover:underline">
              {t('payslip.employeeFile')}
            </Link>
          ) : null}
        </p>
        <div className="flex flex-wrap gap-2">
          <Button type="button" variant="outline" disabled={busy} aria-busy={busy || undefined} onClick={() => void downloadPdf(current.month)}>
            <DownloadIcon aria-hidden="true" />
            {busy ? t('payslip.pdfBusy') : t('payslip.pdf')}
          </Button>
          <Button type="button" variant="outline" onClick={() => window.print()}>
            <PrinterIcon aria-hidden="true" />
            {t('payslip.print')}
          </Button>
        </div>
      </div>
      {pdfFailure ? (
        <div className="mb-4 print:hidden">
          <SaveFailureMessage failure={pdfFailure} />
        </div>
      ) : null}
      {draft ? (
        <InlineMessage tone="warning" role="status" className="mb-4">
          {t('payslip.draft')}
        </InlineMessage>
      ) : null}
      {current.status === 'LOCKED' ? <PayslipCorrectionsSection run={current} employeeId={employeeId} justSaved={justCorrected} /> : null}
      <article
        aria-labelledby="payslip-title"
        className="mx-auto flex max-w-3xl flex-col gap-6 rounded-card border border-border bg-card p-6 print:max-w-none print:border-0 print:p-0"
      >
        <header className="flex flex-wrap items-start justify-between gap-4 border-b border-border pb-4">
          <div>
            <p className="text-sm text-muted-foreground">{ownerOf(current)}</p>
            <h1 id="payslip-title" className="text-xl font-semibold">
              {t('payslip.title', { month: monthLabel(current.month) })}
            </h1>
          </div>
          <p className="text-sm text-muted-foreground">
            {t('payslip.period', { from: dates.civil(current.period_start), to: dates.civil(current.period_end) })}
          </p>
        </header>

        <dl className="grid grid-cols-2 gap-x-6 gap-y-2 text-sm sm:grid-cols-4">
          <div>
            <dt className="text-muted-foreground">{t('payslip.employee')}</dt>
            <dd className="font-medium">{name}</dd>
          </div>
          <div>
            <dt className="text-muted-foreground">{t('payslip.code')}</dt>
            <dd className="font-medium">
              <bdi dir="ltr" className="font-mono">{slip.employee_code}</bdi>
            </dd>
          </div>
          <div>
            <dt className="text-muted-foreground">{t('payslip.daysWorked')}</dt>
            <dd className="font-medium tabular-nums">
              {t('payslip.daysOf', { n: slip.employed_days, of: slip.days_in_period })}
            </dd>
          </div>
          <div>
            <dt className="text-muted-foreground">{t('payslip.gosi')}</dt>
            <dd className="font-medium">{slip.gosi_regime ? t(`gosi.${slip.gosi_regime}`) : '—'}</dd>
          </div>
        </dl>

        <div className="grid gap-6 md:grid-cols-2 print:grid-cols-2">
          {section(t('payslip.earnings'), earnings, slip.gross_amount)}
          {section(t('payslip.deductions'), deductions, slip.deduction_amount)}
        </div>

        <div className="flex flex-wrap items-center justify-between gap-2 rounded-card bg-muted p-4">
          <span className="text-base font-semibold">{t('payslip.net')}</span>
          <span className="text-xl font-bold">
            <Sar halalas={slip.net_amount} unit />
          </span>
        </div>

        {/* What a court-order hold kept back of this payslip (u811-17): one of the deductions, said once more under the net. */}
        {slip.held_amount ? (
          <p className="flex flex-wrap items-center justify-between gap-2 px-4 text-sm text-muted-foreground" data-payslip-held="">
            <span>{t('holds.onPayslip')}</span>
            <Sar halalas={slip.held_amount} unit />
          </p>
        ) : null}

        {/* Not part of the net either; on paper as in the server's PDF (T-0280 S3f). */}
        <OutsideRunSection facts={slip.facts} heading="h2">{current.status === 'LOCKED' ? <PersonByHand run={current} employeeId={slip.employee_id} /> : null}</OutsideRunSection>

        {/* Under the net and not part of it: unpaid salaries of earlier months that are handed over with this one. */}
        <EarlierSalaries net={slip.net_amount} earlier={slip.payment?.earlier} />

        {current.status === 'LOCKED' ? <PaymentBlock run={current} payslipId={slip.id} /> : null}

        <section className="break-inside-avoid">
          <h2 className="mb-2 text-sm font-semibold">{t('payslip.facts')}</h2>
          <dl className="grid grid-cols-2 gap-x-6 gap-y-1 text-sm sm:grid-cols-4">
            <div>
              <dt className="text-muted-foreground">{t('fact.absent')}</dt>
              <dd className="tabular-nums">{slip.facts.absent_days}</dd>
            </div>
            <div>
              <dt className="text-muted-foreground">{t('fact.late')}</dt>
              <dd className="tabular-nums">{slip.facts.late_minutes}</dd>
            </div>
            <div>
              <dt className="text-muted-foreground">{t('fact.unpaid')}</dt>
              <dd className="tabular-nums">{slip.facts.unpaid_leave_days}</dd>
            </div>
            <div>
              <dt className="text-muted-foreground">{t('fact.overtime')}</dt>
              <dd className="tabular-nums">
                <bdi dir="ltr">{formatHours(slip.facts.overtime_minutes + fromSheet)}</bdi>
                {fromSheet > 0 ? (
                  <span className="block text-xs text-muted-foreground">
                    {t('fact.fromSheet')}: <bdi dir="ltr">{formatHours(fromSheet)}</bdi>
                  </span>
                ) : null}
                {byHand > 0 ? (
                  <span className="block text-xs text-muted-foreground">
                    {t('fact.byHand')}: <bdi dir="ltr">{formatHours(byHand)}</bdi>
                  </span>
                ) : null}
              </dd>
            </div>
          </dl>
          {slip.facts.attendance_computed_to ? (
            <p className="mt-1 text-xs text-muted-foreground">
              {t('fact.computedTo', { date: dates.civil(slip.facts.attendance_computed_to) })}
            </p>
          ) : null}
          <AttendanceFacts payslip={slip} />
        </section>

        {slip.work_days ? <WorkDaysSection days={slip.work_days} /> : null}

        <CarriedForwardSection lines={carriedOf(slip)} />

        {employer.length > 0 ? section(t('payslip.employer'), employer, slip.employer_contribution) : null}

        {slip.warnings.length > 0 ? (
          <section className="print:hidden">
            <h2 className="mb-2 text-sm font-semibold">{t('payslip.warnings')}</h2>
            <ul className="list-disc ps-5 text-sm text-warning-fg">
              {slip.warnings.map((warning) => (
                <li key={warning}>
                  {warningText(t, slip, warning, isOpenRun(current))}
                  <WarningDetail payslip={slip} code={warning} />
                </li>
              ))}
            </ul>
          </section>
        ) : null}

        <BaseProblems payslip={slip} locked={current.status === 'LOCKED'} />

        <footer className="border-t border-border pt-3 text-xs text-muted-foreground">{t('payslip.footer')}</footer>
      </article>
    </WhileInView>
  );
}
