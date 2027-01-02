import { ArrowRightIcon, ChevronDownIcon, SearchXIcon } from 'lucide-react';
import { type ReactNode, useState } from 'react';
import { Link, usePathname } from '@/app/router';
import { Attachments } from '@/components/attachments';
import { PageHeader } from '@/components/common/PageHeader';
import { ApiFailureState, EmptyState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Field, InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi, useApiLoad } from '@/lib/apiResult';
import { useDateFormatters, useTodayCivilDate } from '@/lib/date';
import { FormDialog } from '@/modules/approvals/approvalsUi';
import { textareaClasses } from '@/modules/discipline/CaseDialogs';
import {
  type EmployeeAction,
  OBJECTION_MAX,
  STATEMENT_MAX,
  caseStage,
  employeeActions,
  moneyState,
  objectionStep,
  stageDeadline,
  staysTaken,
  textError,
} from '@/modules/discipline/caseModel';
import { CaseTimeline, Countdown, StageBadge } from '@/modules/discipline/caseUi';
import { takesMoney } from '@/modules/discipline/disciplineModel';
import { type MyViolation, VIOLATION_FILES, type ViolationEvent, type ViolationTimeline } from '@/modules/discipline/disciplineTypes';
import { Money, usePenaltyLabel, useTypeName } from '@/modules/discipline/disciplineUi';
import { useMonthLabel } from '@/modules/time/timeUi';
import { useDisciplineTranslation } from '@/modules/discipline/useDisciplineTranslation';
import { NotFoundPage } from '@/modules/home/NotFoundPage';
import { formatSar } from '@/modules/payroll/payrollModel';
import { meApi } from './meApi';
import { ME_PATHS, readMyViolationPath } from './paths';
import { useMeTranslation } from './useMeTranslation';

/** `/me/violations/<id>`. */
export function MyViolationRoutePage() {
  const id = readMyViolationPath(usePathname());
  return id ? <MyViolationPage id={id} /> : <NotFoundPage />;
}

function Back() {
  const { t } = useMeTranslation();
  return (
    <Link href={ME_PATHS.violations} className="mb-4 inline-flex items-center gap-1 text-sm text-primary underline-offset-4 hover:underline">
      <ArrowRightIcon className="size-4 ltr:rotate-180" aria-hidden="true" />
      {t('disc.back')}
    </Link>
  );
}

/**
 * My violation (spec 09 §8): what was recorded, my rights in this stage, the one action I can take now
 * (statement / acknowledge / object / withdraw), the money line and the timeline. Never the investigation notes.
 */
export function MyViolationPage({ id }: { id: string }) {
  const { t } = useMeTranslation();
  const client = useApiClient();
  const { state, reload } = useApiLoad(() => meApi.violation(client, id), [client, id]);
  const timeline = useApiLoad(() => meApi.violationTimeline(client, id), [client, id]);
  const [notice, setNotice] = useState<{ tone: 'success' | 'danger'; text: string } | null>(null);
  const refresh = (message: { tone: 'success' | 'danger'; text: string }) => {
    setNotice(message);
    reload();
    timeline.reload();
  };

  if (state.status === 'loading') return <LoadingState lines={8} />;
  if (state.status === 'failed') {
    return (
      <>
        <Back />
        {state.failure.code === 'NOT_FOUND' ? (
          <EmptyState icon={SearchXIcon} title={t('disc.notFoundTitle')} description={t('disc.notFound')} />
        ) : (
          <ApiFailureState failure={state.failure} onRetry={reload} />
        )}
      </>
    );
  }
  const events = timeline.state.status === 'ready' ? timeline.state.data.events : [];
  return (
    <>
      <Back />
      {notice ? (
        <InlineMessage tone={notice.tone} role={notice.tone === 'danger' ? 'alert' : 'status'} className="mb-4">
          {notice.text}
        </InlineMessage>
      ) : null}
      <MyCase v={state.data} events={events} onChanged={refresh} />
      <TimelineBlock timeline={timeline} />
    </>
  );
}

function Box({ title, children, tone = 'muted' }: { title?: string; children: ReactNode; tone?: 'muted' | 'info' }) {
  return (
    <section className={tone === 'info' ? 'rounded-card border border-info-border bg-info-bg p-4 text-sm text-info-fg' : 'rounded-card border border-border bg-card p-4 text-sm'}>
      {title ? <h2 className="mb-2 text-sm font-semibold">{title}</h2> : null}
      {children}
    </section>
  );
}

/** The company's latest answer to my objection (the timeline carries it; there is no `me` objection call). */
function answerOf(events: readonly ViolationEvent[]): ViolationEvent | null {
  return [...events].reverse().find((event) => event.kind === 'OBJECTION_ANSWERED') ?? null;
}

function MyCase({ v, events, onChanged }: { v: MyViolation; events: readonly ViolationEvent[]; onChanged: (notice: { tone: 'success' | 'danger'; text: string }) => void }) {
  const { t } = useMeTranslation();
  const { t: td } = useDisciplineTranslation();
  const dates = useDateFormatters();
  const today = useTodayCivilDate();
  const typeName = useTypeName();
  const penaltyLabel = usePenaltyLabel();
  const monthLabel = useMonthLabel();
  const [open, setOpen] = useState<EmployeeAction | null>(null);
  const stage = caseStage(v, today);
  const mayObject = objectionStep(v, today, staysTaken(v) > 0) === 'open';
  const due = mayObject ? v.objection_deadline : stageDeadline(stage, v);
  const actions = employeeActions(v, today);
  const money = takesMoney(v.penalty.kind);
  const amount = v.status === 'APPROVED' ? v.effective_amount : v.deduction_amount;
  const state = moneyState(v, v.refund_due);
  const answer = answerOf(events);
  const month = v.deduct_month ? monthLabel(v.deduct_month) : '';

  let moneyLine: string | null = null;
  if (money && v.exempted_at) {
    const stays = staysTaken(v);
    // One part may come back and the rest stay: each is said.
    const lines = [
      v.refund_due ? t('disc.money.refund', { amount: formatSar(v.refund_due) }) : null,
      v.refunded_amount ? t('disc.money.refunded', { amount: formatSar(v.refunded_amount) }) : null,
      stays > 0 ? t('disc.money.stays', { amount: formatSar(stays) }) : null,
    ].filter((line) => line !== null);
    moneyLine = lines.length > 0 ? lines.join(' ') : t('disc.money.nothing');
  } else if (money && v.status === 'APPROVED') {
    if (state.key === 'refund') moneyLine = t('disc.money.refund', { amount: formatSar(state.amount ?? 0) });
    else if (state.key === 'on_hold') moneyLine = t('disc.money.held');
    else if (state.key === 'deducted') moneyLine = t('disc.money.did', { month });
    else if (state.key === 'scheduled' || state.key === 'pending' || state.key === 'in_payroll') moneyLine = t('disc.money.will', { month });
  }

  return (
    <>
      <PageHeader title={typeName(v)} />
      <div className="flex flex-col gap-4">
        <p className="flex flex-wrap items-center gap-2 text-sm" aria-live="polite">
          <span className="sr-only">{t('disc.statusLabel')}</span>
          <StageBadge stage={stage} audience="employee" />
          {due && stage !== 'S2' ? <Countdown today={today} due={due} /> : null}
        </p>
        <Box title={t('disc.what')}>
          {v.number ? <p>{t('disc.number', { n: v.number })}</p> : null}
          <p>{v.occurred_time ? t('disc.occurredAt', { date: dates.civil(v.occurred_on), time: v.occurred_time }) : t('disc.occurred', { date: dates.civil(v.occurred_on) })}</p>
          {/* `occurrence` is the step of the rule and stops at its last one. */}
          <p>{t('disc.occurrence', { n: v.prior_count + 1 })}</p>
          <p className="mt-2 font-medium">
            {t(v.exempted_at ? 'disc.exemptedFrom' : v.status === 'PENDING_APPROVAL' ? 'disc.proposed' : 'disc.penalty', { penalty: penaltyLabel(v.penalty) })}
            {money && amount > 0 && !v.exempted_at ? (
              <>
                {' '}
                (<Money halalas={amount} unit />)
              </>
            ) : null}
          </p>
          {moneyLine ? <p className="mt-1 text-muted-foreground">{moneyLine}</p> : null}
        </Box>
        {v.exempted_at ? <InlineMessage tone="success">{t('disc.exempted', { date: dates.instant(v.exempted_at) })}</InlineMessage> : null}
        {v.shared_reason ? (
          <Box title={t('disc.shared')}>
            <p className="whitespace-pre-wrap break-words">{v.shared_reason}</p>
          </Box>
        ) : null}
        {v.attachment_owner_id ? (
          <div className="rounded-card border border-border bg-card p-4">
            <Attachments ownerType={VIOLATION_FILES} ownerId={v.attachment_owner_id} title={t('disc.files')} help={t('disc.filesHelp')} readOnly />
          </div>
        ) : null}
        {stage === 'S1' && v.statement_due_on ? (
          <Box title={t('disc.rights')} tone="info">
            <p>{t('disc.rightsS1', { date: dates.civil(v.statement_due_on) })}</p>
          </Box>
        ) : null}
        {mayObject && v.objection_deadline ? (
          <Box title={t('disc.rights')} tone="info">
            {v.exempted_at ? <p className="mb-1">{t('disc.rightsKept')}</p> : null}
            <p>{t('disc.rightsS3', { date: dates.civil(v.objection_deadline) })}</p>
          </Box>
        ) : null}
        {v.status === 'PENDING_APPROVAL' && !v.statement_submitted_at && v.statement_due_on && today > v.statement_due_on ? (
          <InlineMessage tone="info">{t('disc.windowClosed', { date: dates.civil(v.statement_due_on) })}</InlineMessage>
        ) : null}
        {v.statement && v.statement_submitted_at ? (
          <Box title={t('disc.myStatement')}>
            <p className="mb-1 text-xs text-muted-foreground">{dates.instant(v.statement_submitted_at)}</p>
            <p className="whitespace-pre-wrap break-words">{v.statement}</p>
          </Box>
        ) : null}
        {v.objection_status ? (
          <Box title={t('disc.myObjection')}>
            <p>{td(`obj.status.${v.objection_status}`)}</p>
            {answer?.text ? (
              <div className="mt-2">
                <h3 className="mb-1 text-xs font-medium text-muted-foreground">{t('disc.companyAnswer')}</h3>
                <p className="whitespace-pre-wrap break-words">{answer.text}</p>
              </div>
            ) : null}
          </Box>
        ) : null}
        {v.objection_status === 'ACCEPTED' ? <InlineMessage tone="success">{t('disc.accepted')}</InlineMessage> : null}
        {v.objection_status === 'REJECTED' || v.objection_status === 'AMENDED' ? <InlineMessage tone="info">{t('disc.court')}</InlineMessage> : null}
        {stage === 'S3' && v.acknowledged_at ? <p className="text-xs text-muted-foreground">{t('disc.ack.done', { date: dates.instant(v.acknowledged_at) })}</p> : null}
        {actions.length > 0 ? (
          <div className="flex flex-col gap-2 sm:flex-row">
            {actions.map((action, index) => (
              <Button key={action} type="button" variant={index === 0 ? 'default' : 'outline'} className="w-full sm:w-auto" onClick={() => setOpen(action)}>
                {t(`disc.action.${action}`)}
              </Button>
            ))}
          </div>
        ) : null}
      </div>
      {open ? (
        <ActionDialog
          action={open}
          violation={v}
          onClose={() => setOpen(null)}
          onDone={(text, tone) => {
            setOpen(null);
            onChanged({ tone, text });
          }}
        />
      ) : null}
    </>
  );
}

/** The four employee actions; text actions (statement, objection) need 1–4000 characters; all confirm first. */
function ActionDialog({
  action,
  violation: v,
  onClose,
  onDone,
}: {
  action: EmployeeAction;
  violation: MyViolation;
  onClose: () => void;
  onDone: (message: string, tone: 'success' | 'danger') => void;
}) {
  const { t } = useMeTranslation();
  const client = useApiClient();
  const dates = useDateFormatters();
  const [text, setText] = useState('');
  const [error, setError] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const withText = action === 'statement' || action === 'object';
  const max = action === 'statement' ? STATEMENT_MAX : OBJECTION_MAX;

  async function submit() {
    if (withText) {
      const problem = textError(text, max);
      setError(problem);
      if (problem) return true;
    }
    setSaving(true);
    setFailure(null);
    const body = text.trim();
    const outcome = await callApi<unknown>(() => {
      switch (action) {
        case 'statement':
          return meApi.submitStatement(client, v.id, body);
        case 'acknowledge':
          return meApi.acknowledge(client, v.id);
        case 'object':
          return meApi.fileObjection(client, v.id, body);
        case 'withdraw':
          return meApi.withdrawObjection(client, v.id);
      }
    });
    setSaving(false);
    if (outcome.ok) {
      onDone(t(`disc.done.${action}`), 'success');
      return false;
    }
    // 409: the window / deadline passed or the case moved on → say why and reload the new stage.
    if (outcome.failure.code === 'CONFLICT') {
      const codes = outcome.failure.details.map((detail) => detail.code);
      const message = codes.includes('OBJECTION_DEADLINE_PASSED')
        ? t('disc.obj.tooLate', { date: dates.civil(v.objection_deadline ?? '') })
        : codes.includes('WINDOW_CLOSED')
          ? t('disc.windowClosed', { date: dates.civil(v.statement_due_on ?? '') })
          : t('disc.changed');
      onDone(message, 'danger');
      return false;
    }
    setFailure(outcome.failure);
    return false;
  }

  const description = {
    statement: t('disc.statement.confirm'),
    acknowledge: t('disc.ack.help'),
    object: t('disc.obj.confirm'),
    withdraw: t('disc.obj.withdrawConfirm'),
  }[action];

  return (
    <FormDialog
      title={t(`disc.action.${action}`)}
      description={description}
      saving={saving}
      failure={failure}
      hasErrors={!!error}
      onClose={onClose}
      onSubmit={submit}
      submitLabel={t(`disc.submit.${action}`)}
      submitVariant={action === 'withdraw' ? 'destructive' : 'default'}
    >
      {withText ? (
        <Field label={t(`disc.label.${action}`)} hint={t('disc.textHint', { max })} required error={error ? t(error === 'form.required' ? 'disc.err.required' : 'disc.err.tooLong') : undefined}>
          {(control) => <textarea {...control} name={action} rows={6} maxLength={max} className={textareaClasses} value={text} onChange={(event) => setText(event.target.value)} />}
        </Field>
      ) : null}
    </FormDialog>
  );
}

/** The case events, collapsed by default (spec 09 §8 mobile). */
function TimelineBlock({ timeline }: { timeline: ReturnType<typeof useApiLoad<ViolationTimeline>> }) {
  const { t } = useMeTranslation();
  const [open, setOpen] = useState(false);
  return (
    <section aria-labelledby="my-timeline" className="mt-6">
      <h2 id="my-timeline">
        <Button type="button" variant="ghost" aria-expanded={open} aria-controls="my-timeline-body" onClick={() => setOpen((value) => !value)}>
          {t('disc.timeline')}
          <ChevronDownIcon className={open ? 'rotate-180' : undefined} aria-hidden="true" />
        </Button>
      </h2>
      <div id="my-timeline-body" hidden={!open} className="pt-2">
        {timeline.state.status === 'loading' ? (
          <LoadingState lines={3} />
        ) : timeline.state.status === 'failed' ? (
          <ApiFailureState failure={timeline.state.failure} onRetry={timeline.reload} />
        ) : (
          <CaseTimeline events={timeline.state.data.events} />
        )}
      </div>
    </section>
  );
}
