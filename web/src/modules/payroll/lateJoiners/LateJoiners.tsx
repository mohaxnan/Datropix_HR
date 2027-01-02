import { useState } from 'react';
import { Link } from '@/app/router';
import { ApiFailureState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, type ClientResult, callApi, isUnsure, useApiLoad } from '@/lib/apiResult';
import { useDateFormatters } from '@/lib/date';
import { FormDialog, usePick } from '@/modules/approvals/approvalsUi';
import { ReasonField } from '@/modules/people/reviews/ReasonField';
import { useMonthLabel } from '@/modules/time/timeUi';
import { PAYROLL_PATHS } from '../paths';
import { payrollApi } from '../payrollApi';
import type { PayrollRun } from '../payrollTypes';
import { Sar } from '../payrollUi';
import { LineButton, RunLine } from '../run/RunLine';
import { usePayrollTranslation } from '../usePayrollTranslation';
import { LATE_REASON, type LateJoiner, type RunDecision, byHandIn, keyOf, lateRefusal, leftUnpaid, reasonFits, waits, wasDone } from './lateJoinersModel';

export type LoadedLateJoiners = ReturnType<typeof useLateJoiners>;

/** The months of this run's people whose runs were locked without them. Read again after a calculation: it may pay one. */
export function useLateJoiners(run: PayrollRun) {
  const client = useApiClient();
  const trial = run.is_trial === true;
  const { state, reload } = useApiLoad(
    async (): Promise<ClientResult<{ items: LateJoiner[] }>> => (trial ? { data: { items: [] }, response: new Response() } : payrollApi.lateJoiners(client, run.id)),
    [client, run.id, run.status, run.calculated_at, trial],
  );
  return { state, reload, items: state.status === 'ready' ? state.data.items : [] };
}

/** On the run page: how many months wait for a decision; the decided ones stay within reach. */
export function LateJoinersLine({ late, onOpen }: { late: LoadedLateJoiners; onOpen: () => void }) {
  const { t } = usePayrollTranslation();
  if (late.state.status === 'failed') {
    // Who may not read it is told nothing: he has nothing to decide here.
    if (late.state.failure.kind === 'denied') return null;
    return (
      <RunLine tone="warning" actions={<LineButton onClick={late.reload}>{t('approval.retry')}</LineButton>}>
        {t('lateJoiners.unread')}
      </RunLine>
    );
  }
  if (late.items.length === 0) return null;
  const waiting = late.items.filter(waits).length;
  return (
    <RunLine tone={waiting > 0 ? 'warning' : 'info'} actions={<LineButton dialog onClick={onOpen}>{t(waiting > 0 ? 'lateJoiners.open' : 'lateJoiners.look')}</LineButton>}>
      {waiting > 0 ? t('lateJoiners.waiting', { count: waiting }) : t('lateJoiners.decided', { count: late.items.length })}
    </RunLine>
  );
}

type Asked = { kind: RunDecision | 'TAKE_BACK'; item: LateJoiner };
interface Said {
  tone: 'success' | 'warning';
  text: string;
}

/** In its panel: what each was owed, and what becomes of it. */
export function LateJoiners({ run, late, editable, onChanged }: { run: PayrollRun; late: LoadedLateJoiners; editable: boolean; onChanged: () => void }) {
  const { t } = usePayrollTranslation();
  const [asked, setAsked] = useState<Asked | null>(null);
  const [said, setSaid] = useState<Said | null>(null);

  /** Something was decided, or may have been, here or by somebody else: the list and the run are read again. */
  function done(next: Said) {
    setAsked(null);
    setSaid(next);
    late.reload();
    onChanged();
  }

  return (
    <div className="flex flex-col gap-4">
      <p className="text-sm text-muted-foreground">{t('lateJoiners.about')}</p>
      <div role="status" aria-live="polite" className="empty:hidden">
        {said ? <InlineMessage tone={said.tone}>{said.text}</InlineMessage> : null}
      </div>
      {late.state.status === 'loading' ? <LoadingState lines={4} /> : null}
      {late.state.status === 'failed' ? <ApiFailureState failure={late.state.failure} onRetry={late.reload} headingLevel={3} /> : null}
      {late.state.status === 'ready' && late.items.length === 0 ? <p className="text-sm">{t('lateJoiners.none')}</p> : null}
      <ul className="flex flex-col gap-4 empty:hidden">
        {late.items.map((item) => (
          <Row
            key={keyOf(item)}
            run={run}
            item={item}
            onAsk={
              editable
                ? (kind) => {
                    setSaid(null);
                    setAsked({ kind, item });
                  }
                : null
            }
          />
        ))}
      </ul>
      {asked ? <DecisionDialog run={run} {...asked} onClose={() => setAsked(null)} onDone={done} /> : null}
    </div>
  );
}

const BY_HAND = { run: 'lateJoiners.byHand', settlement: 'lateJoiners.byHandSettlement', nowhere: 'lateJoiners.byHandNowhere' } as const;

function Row({ run, item, onAsk }: { run: PayrollRun; item: LateJoiner; onAsk: ((kind: Asked['kind']) => void) | null }) {
  const { t } = usePayrollTranslation();
  const pick = usePick();
  const dates = useDateFormatters();
  const monthLabel = useMonthLabel();
  const { decision, problem } = item;
  const name = pick(item.employee.full_name_ar, item.employee.full_name_en);
  const month = monthLabel(item.month);
  const about = <span className="sr-only">({`${name}, ${month}`})</span>;
  const worked = item.items.length > 0;
  const byHand = byHandIn(item, run);
  return (
    <li className="flex flex-col gap-3 rounded-card border border-border bg-card p-4 text-sm" data-late-joiner={keyOf(item)}>
      <div>
        <h3 className="font-semibold wrap-anywhere">
          {name}{' '}
          <bdi dir="ltr" className="font-mono text-sm font-normal text-muted-foreground">
            {item.employee.employee_code}
          </bdi>
        </h3>
        <p className="text-muted-foreground">
          {t('lateJoiners.joined', { date: dates.civil(item.joined_on) })}
          {item.left_on ? ` ${t('lateJoiners.left', { date: dates.civil(item.left_on) })}` : null}
        </p>
        <p>
          <Link href={PAYROLL_PATHS.run(item.closed_run_id)} className="text-primary underline underline-offset-4">
            {t('lateJoiners.closedRun', { month })}
          </Link>
        </p>
      </div>
      {worked ? (
        <>
          <dl className="flex flex-col gap-1 border-t border-border pt-3">
            <div className="flex justify-between gap-3">
              <dt className="text-muted-foreground">{t('lateJoiners.days')}</dt>
              <dd>{t('payslip.days', { count: item.employed_days })}</dd>
            </div>
            {item.items.map((part) => (
              <div key={`${part.kind}-${part.code}`} className="flex justify-between gap-3">
                <dt className="wrap-anywhere">{pick(part.name_ar, part.name_en)}</dt>
                <dd>
                  <Sar halalas={part.kind === 'DEDUCTION' ? -part.amount : part.amount} signed={part.kind === 'DEDUCTION'} unit />
                </dd>
              </div>
            ))}
            <div className="flex justify-between gap-3 border-t border-border pt-1 font-semibold">
              <dt>{t('lateJoiners.total')}</dt>
              <dd>
                <Sar halalas={item.total} unit />
              </dd>
            </div>
          </dl>
          <ul className="flex list-disc flex-col gap-1 ps-5 text-muted-foreground">
            {item.attendance ? <li>{t(`lateJoiners.attendance.${item.attendance}`)}</li> : null}
            {byHand ? <li>{t(BY_HAND[byHand])}</li> : null}
            {item.insurable_wage === null ? null : (
              <li>
                {t('lateJoiners.insurance')} <Sar halalas={item.insurable_wage} unit />
              </li>
            )}
          </ul>
        </>
      ) : null}
      {problem ? <InlineMessage tone="warning">{t(`lateJoiners.problem.${problem}`)}</InlineMessage> : null}
      {decision ? (
        <div className="flex flex-col gap-1">
          <p className="font-semibold">{t(`lateJoiners.decision.${decision.decision}`)}</p>
          {decision.decision === 'PAY' && !decision.changed ? (
            <p>
              {decision.paid_in_run_id === run.id ? (
                t('lateJoiners.paidHere')
              ) : decision.paid_in_run_id ? (
                <Link href={PAYROLL_PATHS.run(decision.paid_in_run_id)} className="text-primary underline underline-offset-4">
                  {t('lateJoiners.paidThere')}
                </Link>
              ) : (
                t(leftUnpaid(item, run) ? 'lateJoiners.leftUnpaid' : 'lateJoiners.notYetPaid')
              )}
            </p>
          ) : null}
          {decision.reason ? (
            <p className="wrap-anywhere" dir="auto">
              {decision.reason}
            </p>
          ) : null}
          <p className="text-muted-foreground">
            {decision.decided_by ? t('lateJoiners.by', { name: pick(decision.decided_by.full_name_ar, decision.decided_by.full_name_en), at: dates.instant(decision.decided_at) }) : dates.instant(decision.decided_at)}
          </p>
          {decision.changed ? <InlineMessage tone="warning">{t('lateJoiners.changed')}</InlineMessage> : null}
        </div>
      ) : null}
      {onAsk ? (
        <div className="flex flex-wrap gap-2 empty:hidden">
          {!decision && !problem && item.check ? (
            <Button type="button" size="sm" className="max-md:h-11" onClick={() => onAsk('PAY')}>
              {t('lateJoiners.pay')} {about}
            </Button>
          ) : null}
          {decision ? null : (
            <Button type="button" size="sm" variant="outline" className="max-md:h-11" onClick={() => onAsk('PAID_OTHERWISE')}>
              {t('lateJoiners.otherwise')} {about}
            </Button>
          )}
          {decision?.can_take_back ? (
            <Button type="button" size="sm" variant="outline" className="max-md:h-11" onClick={() => onAsk('TAKE_BACK')}>
              {t('lateJoiners.takeBack')} {about}
            </Button>
          ) : null}
        </div>
      ) : null}
    </li>
  );
}

function DecisionDialog({ run, kind, item, onClose, onDone }: Asked & { run: PayrollRun; onClose: () => void; onDone: (said: Said) => void }) {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const pick = usePick();
  const monthLabel = useMonthLabel();
  const [reason, setReason] = useState('');
  const [wrong, setWrong] = useState(false);
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  /** An answer was lost: nobody knows yet whether it was saved. */
  const [unsure, setUnsure] = useState(false);
  const words = { name: pick(item.employee.full_name_ar, item.employee.full_name_en), month: monthLabel(item.month) };

  /** After a lost answer the list tells whether it was done. */
  async function arrived(): Promise<boolean> {
    const now = await callApi(async () => payrollApi.lateJoiners(client, run.id));
    return now.ok && wasDone(now.data.items, item, kind, reason.trim());
  }

  async function submit(): Promise<boolean> {
    if (kind !== 'PAY' && !reasonFits(reason)) {
      setWrong(true);
      return true;
    }
    setSaving(true);
    setFailure(null);
    const text = reason.trim();
    const outcome =
      kind === 'TAKE_BACK'
        ? await callApi<unknown>(async () => payrollApi.takeBackLateJoiner(client, run.id, item.employee.id, { month: item.month, reason: text }))
        : await callApi<unknown>(async () =>
            payrollApi.decideLateJoiner(client, run.id, item.employee.id, kind === 'PAY' ? { month: item.month, decision: kind, check: item.check } : { month: item.month, decision: kind, reason: text }),
          );
    // Refused after a lost answer: the refusal can be about the reader's own decision.
    if (outcome.ok || ((unsure || isUnsure(outcome.failure)) && (await arrived()))) {
      onDone({ tone: 'success', text: t(`lateJoiners.done.${kind}`, words) });
      return false;
    }
    setSaving(false);
    const refusal = lateRefusal(outcome.failure);
    if (refusal) {
      onDone({ tone: 'warning', text: t(`lateJoiners.refused.${refusal}`, words) });
      return false;
    }
    if (outcome.failure.details.some(({ field }) => field === 'reason')) {
      setWrong(true);
      return true;
    }
    if (isUnsure(outcome.failure)) setUnsure(true);
    else setFailure(outcome.failure);
    return false;
  }

  return (
    <FormDialog
      title={t(`lateJoiners.ask.${kind}`, words)}
      description={t(`lateJoiners.askAbout.${kind}`)}
      saving={saving}
      failure={failure}
      denied={t('amountsRight.denied')}
      hasErrors={wrong}
      onClose={unsure ? () => onDone({ tone: 'warning', text: t('lateJoiners.unknown') }) : onClose}
      onSubmit={submit}
      submitLabel={t(`lateJoiners.confirm.${kind}`)}
    >
      {unsure ? (
        <InlineMessage tone="warning" role="alert">
          {t('lateJoiners.unsure')}
        </InlineMessage>
      ) : null}
      {kind === 'PAY' ? (
        <p>
          {t('lateJoiners.total')}: <Sar halalas={item.total} unit />
        </p>
      ) : (
        <ReasonField
          label={t('lateJoiners.reason')}
          hint={t(`lateJoiners.reasonHint.${kind}`)}
          error={wrong ? t('lateJoiners.reasonLength', LATE_REASON) : undefined}
          value={reason}
          maxLength={LATE_REASON.max}
          onChange={(value) => {
            setReason(value);
            setWrong(false);
          }}
        />
      )}
    </FormDialog>
  );
}
