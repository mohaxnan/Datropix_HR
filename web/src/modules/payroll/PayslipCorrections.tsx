import { CheckIcon, DownloadIcon, PencilIcon, XIcon } from 'lucide-react';
import { useState } from 'react';
import { Link } from '@/app/router';
import { ApiFailureState, LoadingState, SaveFailureMessage } from '@/components/states';
import { Button } from '@/components/ui/button';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi, useApiLoad } from '@/lib/apiResult';
import { useDateFormatters } from '@/lib/date';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { FormDialog, Notice, usePick } from '@/modules/approvals/approvalsUi';
import { saveBlob } from '@/modules/letters/lettersModel';
import { usePdfLanguage } from '@/modules/me/meUi';
import { useMonthLabel } from '@/modules/time/timeUi';
import { isChangedLine, mayCorrect, onlyByHand, refusalOf, runInTheWay, waysToClose } from './correctionModel';
import { CorrectionBadge, DifferenceSentence, Quantity } from './correctionUi';
import { PAYROLL_PATHS } from './paths';
import { payrollApi } from './payrollApi';
import { formatSar } from './payrollModel';
import type { PayrollRun, PayslipCorrection, PayslipCorrectionCancelReason } from './payrollTypes';
import { RunStatusBadge, Sar, useLineLabel } from './payrollUi';
import { RiyalText } from './RiyalText';
import { usePayrollTranslation } from './usePayrollTranslation';

/** Under a locked payslip (T-0203): its corrections and the way to a new one. Nothing for a run that is not locked. */
export function PayslipCorrectionsSection({ run, employeeId, justSaved }: { run: PayrollRun; employeeId: string; justSaved: boolean }) {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const permissions = usePermissions();
  const mayRead = permissions.can(PERMISSION.payrollRunRead);
  // A correction moves money: both rights (T-0244 S3, s775-1).
  const manages = permissions.can(PERMISSION.payrollRunManage);
  const mayManage = mayCorrect(permissions);
  const list = useApiLoad(
    () => (mayRead ? payrollApi.corrections(client, run.id, employeeId) : Promise.resolve({ data: { items: [] }, response: new Response() })),
    [client, run.id, employeeId, mayRead],
  );
  const [notice, setNotice] = useState<string | null>(justSaved ? t('fix.saved') : null);
  const items = list.state.status === 'ready' ? list.state.data.items : [];
  if (!manages && list.state.status === 'ready' && items.length === 0) return null;
  return (
    <section aria-labelledby="payslip-corrections" className="mx-auto mb-6 max-w-3xl print:hidden">
      <div className="mb-3 flex flex-wrap items-center justify-between gap-2">
        <div>
          <h2 id="payslip-corrections" className="font-semibold">
            {t('fix.sectionTitle')}
          </h2>
          <p className="text-sm text-muted-foreground">{t('fix.sectionHelp')}</p>
          {manages && !mayManage ? <p className="text-sm text-muted-foreground">{t('amountsRight.noRightBoth')}</p> : null}
        </div>
        {mayManage ? (
          <Button asChild variant="outline">
            <Link href={PAYROLL_PATHS.correct(run.id, employeeId)}>
              <PencilIcon aria-hidden="true" />
              {t(items.length > 0 ? 'fix.startAgain' : 'fix.startNew')}
            </Link>
          </Button>
        ) : null}
      </div>
      <Notice text={notice} />
      {list.state.status === 'loading' ? (
        <LoadingState lines={2} />
      ) : list.state.status === 'failed' ? (
        <ApiFailureState failure={list.state.failure} onRetry={list.reload} headingLevel={3} />
      ) : items.length > 0 ? (
        <ul className="flex flex-col gap-3">
          {items.toReversed().map((one) => (
            <li key={one.id}>
              <CorrectionCard
                correction={one}
                all={items}
                onChanged={(message) => {
                  setNotice(message);
                  list.reload();
                }}
              />
            </li>
          ))}
        </ul>
      ) : null}
    </section>
  );
}

/** One correction: what it says, who settles it, its paper and the two ways to close it by hand. */
export function CorrectionCard({
  correction: one,
  all,
  named = false,
  onChanged,
}: {
  correction: PayslipCorrection;
  /** The corrections of the same payslip that are known. */
  all: readonly PayslipCorrection[];
  /** In a list of several people: whose it is, with the way to his payslip. */
  named?: boolean;
  onChanged: (message: string) => void;
}) {
  const { t } = usePayrollTranslation();
  const pick = usePick();
  const dates = useDateFormatters();
  const monthLabel = useMonthLabel();
  const lineLabel = useLineLabel();
  const permissions = usePermissions();
  const [closing, setClosing] = useState<PayslipCorrectionCancelReason | null>(null);
  const ways = mayCorrect(permissions) ? waysToClose(one, all) : { mistake: false, settled: false };
  const changed = one.figures.lines.filter(isChangedLine);
  const who = pick(one.employee.full_name_ar, one.employee.full_name_en);
  const difference = one.figures.net_difference;
  return (
    <article aria-label={t('fix.cardName', { n: one.seq, name: who })} className="flex flex-col gap-3 rounded-card border border-border bg-card p-4 text-sm">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div>
          {named ? (
            <p className="font-semibold">
              <Link href={PAYROLL_PATHS.payslip(one.run_id, one.employee.id)} className="text-primary underline-offset-4 hover:underline">
                {who}
              </Link>{' '}
              <bdi dir="ltr" className="font-mono text-xs font-normal text-muted-foreground">
                {one.employee.employee_code}
              </bdi>
            </p>
          ) : null}
          <p className={named ? 'text-muted-foreground' : 'font-semibold'}>
            {named ? t('fix.ofMonth', { month: monthLabel(one.month) }) : t('fix.number', { n: one.seq })}
          </p>
        </div>
        <CorrectionBadge status={one.status} />
      </div>

      <p className="font-medium">
        <DifferenceSentence amount={difference} />
      </p>
      <p>
        {t('fix.net.paid')}: <Sar halalas={one.figures.wrong_net} unit /> · {t('fix.net.right')}: <Sar halalas={one.figures.right_net} unit />
      </p>
      {one.still_owed > 0 && one.still_owed !== Math.abs(difference) ? <p><RiyalText>{t('fix.stillOwed', { amount: formatSar(one.still_owed) })}</RiyalText></p> : null}
      <RaiseNote correction={one} />
      {(one.still_owed > 0 || onlyByHand(one)) && one.waits_for ? (
        <InlineMessage tone={one.waits_for === 'FINAL_SETTLEMENT' ? 'warning' : 'info'}>{t(`fix.waits.${one.waits_for}`)}</InlineMessage>
      ) : null}
      {one.settlements.length > 0 ? (
        <ul aria-label={t('fix.settlements')} className="flex flex-col gap-1">
          {one.settlements.map((part) => (
            <li key={part.run_id} className="flex flex-wrap items-center gap-2">
              <Link href={PAYROLL_PATHS.payslip(part.run_id, one.employee.id)} className="text-primary underline underline-offset-4">
                {t('fix.inRun', { month: monthLabel(part.month) })}
              </Link>
              <Sar halalas={part.amount} unit />
              <RunStatusBadge status={part.run_status} />
            </li>
          ))}
        </ul>
      ) : null}
      {one.cancel_reason ? (
        <p className="text-muted-foreground">
          {t(`fix.closed.${one.cancel_reason}`)} {one.cancelled_at ? dates.instant(one.cancelled_at) : null}
        </p>
      ) : null}

      <details>
        <summary className="cursor-pointer py-1 font-medium">{t('fix.details')}</summary>
        <ul className="mt-2 flex flex-col divide-y divide-border">
          {changed.map((line) => (
            <li key={`${line.kind}-${line.code}`} className="flex flex-wrap items-baseline justify-between gap-x-4 py-2">
              <span>{lineLabel(line)}</span>
              <span className="flex gap-4 text-end">
                <span>
                  <span className="text-xs text-muted-foreground">{t('fix.col.paid')}</span> <Sar halalas={line.wrong_amount} />
                  <Quantity value={line.wrong_quantity} exact={line.wrong_quantity_x100} unit={line.unit} />
                </span>
                <span>
                  <span className="text-xs text-muted-foreground">{t('fix.col.right')}</span> <Sar halalas={line.right_amount} />
                  <Quantity value={line.right_quantity} exact={line.right_quantity_x100} unit={line.unit} />
                </span>
              </span>
            </li>
          ))}
        </ul>
        <p className="mt-2 break-words whitespace-pre-line">
          {t('fix.reason')}: {one.reason}
        </p>
        {one.consent_on ? <p>{t('fix.consentOn', { date: dates.civil(one.consent_on) })}</p> : null}
        {one.figures.employer_difference !== 0 ? (
          <p>
            {t('fix.employer')} <Sar halalas={one.figures.employer_difference} unit signed />
          </p>
        ) : null}
        <p className="text-muted-foreground">
          {one.created_by ? `${t('fix.madeBy', { name: pick(one.created_by.full_name_ar, one.created_by.full_name_en) })} · ` : null}
          {dates.instant(one.created_at)}
        </p>
      </details>

      <div className="flex flex-wrap gap-2">
        <CorrectionPaperButton id={one.id} month={one.month} />
        {ways.settled ? (
          <Button type="button" variant="outline" size="sm" onClick={() => setClosing('FINAL_SETTLEMENT')}>
            <CheckIcon aria-hidden="true" />
            {t('fix.settle.button')}
          </Button>
        ) : null}
        {ways.mistake ? (
          <Button type="button" variant="outline" size="sm" onClick={() => setClosing('MISTAKE')}>
            <XIcon aria-hidden="true" />
            {t('fix.mistake.button')}
          </Button>
        ) : null}
      </div>
      {closing ? (
        <CloseDialog
          correction={one}
          reason={closing}
          onClose={() => setClosing(null)}
          onClosed={(message) => {
            setClosing(null);
            onChanged(message);
          }}
        />
      ) : null}
    </article>
  );
}

/** Made by a salary change dated in this closed month (T-0280 S7): what comes with it and is in no amount here. */
function RaiseNote({ correction: { salary_change: change } }: { correction: PayslipCorrection }) {
  const { t } = usePayrollTranslation();
  if (!change) return null;
  const { insurable_wage_before: was, insurable_wage_now: now, outside_run: hand } = change;
  return (
    <div data-raise="" className="flex flex-col gap-1">
      <p>{t('fix.raise.title')}</p>
      {was !== null && now !== null && was !== now ? (
        <p>
          <RiyalText>{t('fix.raise.insured', { was: formatSar(was), now: formatSar(now) })}</RiyalText>
        </p>
      ) : null}
      {hand ? (
        <InlineMessage tone="warning">
          <RiyalText>{t(hand.difference < 0 ? 'fix.raise.handLess' : 'fix.raise.hand', { amount: formatSar(Math.abs(hand.difference)) })}</RiyalText>
        </InlineMessage>
      ) : null}
    </div>
  );
}

/** The paper of a correction: paid, right, difference, the reason and places to sign. Every download is audited. */
export function CorrectionPaperButton({ id, month }: { id: string; month: string }) {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const language = usePdfLanguage();
  const [busy, setBusy] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);

  async function download() {
    setBusy(true);
    setFailure(null);
    const outcome = await callApi(() => payrollApi.correctionPdf(client, id, language));
    setBusy(false);
    if (outcome.ok) saveBlob(`payslip-correction-${month}.pdf`, new Blob([outcome.data as BlobPart], { type: 'application/pdf' }));
    else setFailure(outcome.failure);
  }

  return (
    <>
      <Button type="button" variant="outline" size="sm" disabled={busy} aria-busy={busy || undefined} onClick={() => void download()}>
        <DownloadIcon aria-hidden="true" />
        {busy ? t('payslip.pdfBusy') : t('fix.paper')}
      </Button>
      {failure ? (
        <div className="basis-full">
          <SaveFailureMessage failure={failure} />
        </div>
      ) : null}
    </>
  );
}

/** MISTAKE = it never counted. FINAL_SETTLEMENT = it is right and HR entered the rest in his settlement. */
function CloseDialog({
  correction: one,
  reason,
  onClose,
  onClosed,
}: {
  correction: PayslipCorrection;
  reason: PayslipCorrectionCancelReason;
  onClose: () => void;
  onClosed: (message: string) => void;
}) {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const monthLabel = useMonthLabel();
  const refused = refusalOf(failure);
  const inTheWay = runInTheWay(failure);
  const texts = reason === 'MISTAKE' ? 'fix.mistake' : 'fix.settle';

  async function submit() {
    setSaving(true);
    setFailure(null);
    const outcome = await callApi(() => payrollApi.closeCorrection(client, one.id, reason));
    setSaving(false);
    if (outcome.ok) onClosed(t(`${texts}.done`));
    else setFailure(outcome.failure);
    return false;
  }

  return (
    <FormDialog
      title={t(`${texts}.title`)}
      description={<RiyalText>{t(reason === 'FINAL_SETTLEMENT' && onlyByHand(one) ? 'fix.settle.textHand' : `${texts}.text`, { amount: formatSar(one.still_owed) })}</RiyalText>}
      saving={saving}
      failure={refused ? null : failure}
      denied={t('amountsRight.deniedBoth')}
      hasErrors={false}
      // A refusal means that it changed elsewhere: the list behind is read again.
      onClose={() => (refused ? onClosed(t('fix.readAgain')) : onClose())}
      onSubmit={submit}
      submitLabel={t(`${texts}.confirm`)}
      submitVariant={reason === 'MISTAKE' ? 'destructive' : 'default'}
      dismissLabel={refused ? t('drop.close') : t('fix.notNow')}
      hideSubmit={refused !== null}
    >
      {reason === 'MISTAKE' && one.salary_change && !refused ? <InlineMessage>{t('fix.raise.kept')}</InlineMessage> : null}
      {refused ? (
        <InlineMessage tone="warning" role="alert">
          {t(`fix.refused.${refused}`, { month: inTheWay ? monthLabel(inTheWay.month) : '', status: inTheWay ? t(`editSalary.closed.${inTheWay.status}`, { defaultValue: '' }) : '' })}
        </InlineMessage>
      ) : null}
    </FormDialog>
  );
}
