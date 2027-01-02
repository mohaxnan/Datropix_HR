import { ArchiveIcon, CircleCheckIcon, CircleXIcon, FileXIcon, HistoryIcon, PencilIcon } from 'lucide-react';
import { type ReactNode, useRef, useState } from 'react';
import { Link, useLocationSearch } from '@/app/router';
import { PageHeader } from '@/components/common/PageHeader';
import { ApiFailureState, DeniedState, EmptyState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ClientResult, type LoadState, callApi, useApiLoad } from '@/lib/apiResult';
import { useDateFormatters, useTodayCivilDate } from '@/lib/date';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { Notice, usePick } from '@/modules/approvals/approvalsUi';
import { PEOPLE_PATHS } from '@/modules/people/paths';
import { peopleApi } from '@/modules/people/peopleApi';
import { ExitCasePlan } from '@/modules/tasks/exitPlans/ExitCasePlan';
import { useEmployeeDirectory, useMyEmployee, usePersonName } from '@/modules/time/timeUi';
import { eosApi } from '../eosApi';
import type { Settlement } from '../eosTypes';
import { Money, SettlementStatusBadge } from '../eosUi';
import { EOS_PATHS } from '../paths';
import { PaymentBadge } from '../payment/PaymentSection';
import { useEosTranslation } from '../useEosTranslation';
import { CancelDialog, CloseDialog, ConfirmDialog } from './CaseDialogs';
import { CaseHistory, CaseProgress } from './CaseParts';
import { exitApi } from './exitApi';
import { type ExitCase, MISSING_TO_CONFIRM, cancelBlock, closing, dueState, editBlock, isOpen, outcomeOf, paymentOf, stagesOf } from './exitModel';
import { ExitStatusBadge, Fact, FactCard } from './exitUi';

/** `/eos/exits/<id>`: one exit case: why, when, the notice, what follows, its history, and confirming, changing or cancelling it. */
export function ExitCasePage({ id }: { id: string }) {
  const { t } = useEosTranslation();
  const client = useApiClient();
  const mayRead = usePermissions().can(PERMISSION.eosExitRead);
  const load = useApiLoad(() => exitApi.get(client, id), [client, id]);
  /** Of two quick steps only the reading after the newest counts. */
  const turn = useRef(0);
  if (!mayRead) return <DeniedState />;
  if (load.state.status === 'loading') return <LoadingState lines={8} />;
  if (load.state.status === 'failed') {
    return load.state.failure.code === 'NOT_FOUND' ? <EmptyState icon={FileXIcon} title={t('exit.case.notFoundTitle')} description={t('exit.case.notFound')} /> : <ApiFailureState failure={load.state.failure} onRetry={load.reload} />;
  }
  const before = load.state.data;
  // The answer of a step leaves out the tasks, which a confirmation has just opened: they are read after it.
  const change = (now: ExitCase) => {
    const asked = ++turn.current;
    load.setData({ ...now, tasks: now.tasks ?? before.tasks });
    void callApi(() => exitApi.get(client, id)).then((fresh) => (asked === turn.current && fresh.ok && fresh.data.version >= now.version ? load.setData(fresh.data) : undefined));
  };
  return <CaseView exitCase={before} onChange={change} onReload={load.reload} />;
}

const NOTHING: ClientResult<null> = { data: null, response: new Response() };

function CaseView({ exitCase: c, onChange, onReload }: { exitCase: ExitCase; onChange: (now: ExitCase) => void; onReload: () => void }) {
  const { t } = useEosTranslation();
  const dates = useDateFormatters();
  const { can } = usePermissions();
  const me = useMyEmployee();
  const client = useApiClient();
  const today = useTodayCivilDate();
  const pick = usePick();
  const summary = useEmployeeDirectory().byId.get(c.employee_id);
  const [history, setHistory] = useState(false);
  const cancelled = c.status === 'CANCELLED';
  const level = cancelled ? 2 : 3;
  const maySettlements = can(PERMISSION.eosRead);
  const asked = new URLSearchParams(useLocationSearch());
  const first = asked.get('new') === '1' && c.status === 'DRAFT' ? 'exit.case.saved' : asked.get('saved') === '1' ? 'exit.edit.done' : null;
  const [said, setSaid] = useState<{ text: string; tone: 'success' | 'warning' } | null>(first ? { text: t(first), tone: 'success' } : null);
  const [dialog, setDialog] = useState<'confirm' | 'cancel' | 'close' | null>(null);
  const own = me.state.status === 'ready' && me.state.data.employee_id === c.employee_id;
  const employee = usePersonName(c.employee_id, false);
  const takeover = usePersonName(c.takeover_employee_id ?? c.employee_id, false);
  const name = employee.name || t('common.unknownEmployee');
  const day = (value: string | null | undefined) => (value ? dates.civil(value) : null);
  const label = (key: string) => t(`exit.field.${key}`);
  const missing = MISSING_TO_CONFIRM.filter((code) => c.warnings.includes(code));
  const handles = can(PERMISSION.eosExitManage) && me.state.status !== 'loading';
  const mayConfirm = handles && !own && c.status === 'DRAFT';
  const open = isOpen(c.status);
  const mayChange = handles && !own && open;
  const blocked = mayChange ? cancelBlock(c, today) : null;
  const locked = mayChange ? editBlock(c) : null;
  // One sentence covers both when the settlement holds up both.
  const held = [...(locked && locked !== blocked ? [`exit.edit.blocked.${locked}`] : []), ...(blocked ? [`exit.cancel.blocked.${blocked}`] : [])];
  const settled = maySettlements ? c.settlement_id : null;
  const settlement = useApiLoad(() => (settled ? eosApi.get(client, settled) : Promise.resolve(NOTHING)), [client, settled, c.version]);
  const paid = paymentOf(c, settlement.state.status === 'ready' ? settlement.state.data : null);
  const file = useApiLoad(() => peopleApi.getEmployee(client, c.employee_id), [client, c.employee_id]);
  const active = file.state.status === 'ready' ? file.state.data.status === 'ACTIVE' : undefined;
  const stages = stagesOf(c, paid, active);
  // No number is shown that changes a moment later.
  const known = file.state.status !== 'loading' && settlement.state.status !== 'loading';
  const requestId = c.resignation_request_id ?? null;
  const request = useApiLoad(() => (requestId ? exitApi.resignation(client, requestId) : Promise.resolve(NOTHING)), [client, requestId]);
  const resignation = request.state.status === 'ready' ? request.state.data : null;
  // Overdue is what the server says of the day alone: with the payment recorded there is nothing to note.
  const warnings = c.warnings.filter((code) => code !== 'PAYMENT_OVERDUE' || (settlement.state.status !== 'loading' && dueState(c, paid) !== null));
  // It closes by itself when it is paid; where no payment will, somebody closes it.
  const closes = mayChange && known ? closing(c, paid) : null;
  const outcome = outcomeOf(c, c.close_reason);
  // Whether it was paid is on the settlement, which he may not see: no button, and why.
  const closedByOthers = mayChange && !maySettlements && c.status === 'IN_PROGRESS' && c.settlement_status === 'CONFIRMED' && !c.employee_owes;
  const shown = { exitCase: c, name };
  const close = (unsure: boolean) => {
    setDialog(null);
    if (unsure) onReload();
  };
  const finish = (now: ExitCase, key: string, tone: 'success' | 'warning') => {
    setDialog(null);
    onChange(now);
    setSaid({ text: t(key), tone });
  };
  const start = (which: 'confirm' | 'cancel' | 'close') => {
    setSaid(null);
    setDialog(which);
  };
  const days = (count: number) => t('exit.days', { count });

  return (
    <>
      <nav aria-label={t('exit.case.ways')} className="mb-4 flex flex-wrap gap-x-6 gap-y-2 text-sm">
        <Link href={EOS_PATHS.exits} className="text-primary underline-offset-4 hover:underline">
          {t('exit.case.backToList')}
        </Link>
        <Link href={PEOPLE_PATHS.employee(c.employee_id)} className="text-primary underline-offset-4 hover:underline">
          {t('exit.form.backToFile')}
        </Link>
      </nav>
      <PageHeader
        title={t('exit.case.title', { name })}
        subtitle={<ExitStatusBadge status={c.status} />}
        actions={
          <>
            <Button type="button" variant="outline" className="max-md:h-11" onClick={() => setHistory(true)}>
              <HistoryIcon aria-hidden="true" />
              {t('exit.history.title')}
            </Button>
            {mayChange ? (
            <>
              {mayConfirm ? (
                <Button type="button" className="max-md:h-11" disabled={missing.length > 0} onClick={() => start('confirm')}>
                  <CircleCheckIcon aria-hidden="true" />
                  {t('exit.confirm.open')}
                </Button>
              ) : null}
              {closes ? (
                <Button type="button" className="max-md:h-11" onClick={() => start('close')}>
                  <ArchiveIcon aria-hidden="true" />
                  {t('exit.close.open')}
                </Button>
              ) : null}
              {blocked ? null : (
                <Button type="button" variant="outline" className="max-md:h-11" onClick={() => start('cancel')}>
                  <CircleXIcon aria-hidden="true" />
                  {t('exit.cancel.open')}
                </Button>
              )}
            </>
            ) : null}
          </>
        }
      />
      {said ? <Notice text={said.text} tone={said.tone} /> : null}
      <div className="flex max-w-4xl flex-col gap-4">
        {cancelled ? null : known ? <CaseProgress exitCase={c} stages={stages} /> : <LoadingState lines={2} />}
        {handles && own && open ? <InlineMessage tone="info">{t('exit.form.own')}</InlineMessage> : null}
        {c.status === 'DRAFT' ? <InlineMessage tone="info">{t('exit.case.draft')}</InlineMessage> : null}
        {c.status === 'COMPLETED' ? (
          <InlineMessage tone="success">
            <p>{c.completed_at ? t('exit.case.completedOn', { date: dates.instant(c.completed_at) }) : t('exit.case.completed')}</p>
            {c.close_reason ? <p>{outcome ? t('exit.case.closedByHand', { reason: t(`exit.close.reasons.${outcome}`) }) : t('exit.case.closedOnly')}</p> : null}
            {c.close_note ? <p className="whitespace-pre-line wrap-anywhere">{c.close_note}</p> : null}
          </InlineMessage>
        ) : null}
        {c.status === 'IN_PROGRESS' && active !== false ? <InlineMessage tone="info">{t('exit.case.inProgress')}</InlineMessage> : null}
        {closedByOthers ? <InlineMessage tone="info">{t('exit.close.others')}</InlineMessage> : null}
        {/* Completing a case pays nobody and closes no file. */}
        {c.status === 'COMPLETED' && active ? <InlineMessage tone="warning">{t('exit.case.stillActive')}</InlineMessage> : null}
        {held.length > 0 ? (
          <InlineMessage tone="info">
            {held.map((key) => (
              <p key={key}>{t(key)}</p>
            ))}
          </InlineMessage>
        ) : null}
        {c.status === 'CANCELLED' ? (
          <InlineMessage tone="warning">
            <p>{t('exit.case.cancelled')}</p>
            {c.cancel_reason ? <p>{t(`exit.cancelReason.${c.cancel_reason}`)}</p> : null}
            {c.cancel_note ? <p>{c.cancel_note}</p> : null}
          </InlineMessage>
        ) : null}
        {open && warnings.length > 0 ? (
          <section aria-labelledby="exit-warnings" className="rounded-card border border-warning-border bg-warning-bg p-4 text-sm text-warning-fg">
            <h2 id="exit-warnings" className="mb-2 text-base font-semibold">
              {t('exit.case.warnings')}
            </h2>
            <ul className="flex list-disc flex-col gap-1 ps-5">
              {warnings.map((code) => (
                <li key={code}>
                  {t(`exit.warning.${code}`, { defaultValue: code, date: dates.civil(c.due_by) })}
                  {code === 'EMPLOYEE_OWES' && c.employee_owes ? <> {t('exit.close.owes')} <Money halalas={c.employee_owes} unit /></> : null}
                </li>
              ))}
            </ul>
          </section>
        ) : null}

        <Part title={cancelled ? undefined : t('exit.case.checklist')} text={t('exit.case.checklistText')}>
          <FactCard
            level={level}
            title={t('exit.case.details')}
            action={
              mayChange && !locked ? (
                <Button asChild variant="outline" size="sm" className="max-md:h-11">
                  <Link href={EOS_PATHS.editExitCase(c.id)}>
                    <PencilIcon aria-hidden="true" />
                    {t('exit.edit.open')}
                  </Link>
                </Button>
              ) : undefined
            }
          >
            <Fact label={label('initiated_by')}>{t(`exit.by.${c.initiated_by}`)}</Fact>
            <Fact label={label('legal_reason')}>
              {t(`exit.reason.${c.legal_reason}`)}
              <span className="block font-normal text-muted-foreground">{t(`exit.articles.${c.legal_reason}`)}</span>
            </Fact>
            <Fact label={label('internal_reason')}>{c.internal_reason}</Fact>
            <Fact label={label('art87_case')}>{c.art87_case ? t(`exit.art87.${c.art87_case}`) : null}</Fact>
            <Fact label={label('art87_date')}>{day(c.art87_date)}</Fact>
            <Fact label={label('objection_heard_on')}>{day(c.objection_heard_on)}</Fact>
            <Fact label={label('consent_on')}>{day(c.consent_on)}</Fact>
            <Fact label={label('notice_date')}>{day(c.notice_date)}</Fact>
            <Fact label={label('last_working_day')}>{day(c.last_working_day)}</Fact>
            <Fact label={t('exit.case.dueBy')}>{cancelled ? null : day(c.due_by)}</Fact>
            <Fact label={t('exit.case.given')}>{days(c.notice_given_days)}</Fact>
            <Fact label={t('exit.case.required')}>{c.notice_owed_by ? days(c.notice_required_days) : t('exit.case.noNotice')}</Fact>
            {c.notice_owed_by && c.notice_shortfall_days > 0 ? (
              <Fact label={t('exit.case.shortfall')}>
                {days(c.notice_shortfall_days)}
                <span className="block font-normal text-muted-foreground">{t(`exit.case.owedBy.${c.notice_owed_by}`)}</span>
              </Fact>
            ) : null}
            <Fact label={label('access_ends')}>{t(`exit.access.${c.access_ends}`)}</Fact>
            <Fact label={label('takeover_employee_id')}>{c.takeover_employee_id ? takeover.name || t('common.unknownEmployee') : t('exit.form.takeoverNone')}</Fact>
            <Fact label={label('rehire_eligible')}>{t(`exit.rehire.${c.rehire_eligible === null ? 'unsaid' : c.rehire_eligible ? 'yes' : 'no'}`)}</Fact>
          </FactCard>
          {c.settlement_id ? <ExitCasePlan key={c.version} settlementId={c.settlement_id} employeeId={c.employee_id} /> : null}
          {maySettlements ? <SettlementCard exitCase={c} level={level} state={settlement.state} onRetry={settlement.reload} /> : null}
        </Part>

        <Part title={t('exit.case.about')} text={t('exit.case.aboutText')}>
          <FactCard
            level={3}
            title={t('exit.case.employee')}
            action={
              <Link href={PEOPLE_PATHS.employee(c.employee_id)} className="inline-flex items-center text-sm text-primary underline-offset-4 hover:underline max-md:min-h-11">
                {t('exit.case.openFile')}
              </Link>
            }
          >
            <Fact label={t('exit.list.col.employee')}>{name}</Fact>
            <Fact label={t('exit.case.code')}>{summary ? <bdi dir="ltr">{summary.employee_code}</bdi> : null}</Fact>
            <Fact label={t('exit.case.position')}>{pick(summary?.position_title_ar ?? '', summary?.position_title_en ?? '')}</Fact>
            <Fact label={t('exit.case.unit')}>{pick(summary?.org_unit_name_ar ?? '', summary?.org_unit_name_en ?? '')}</Fact>
            <Fact label={t('exit.case.manager')}>{pick(summary?.manager_name_ar ?? '', summary?.manager_name_en ?? '')}</Fact>
            <Fact label={t('exit.case.hired')}>{day(summary?.hire_date)}</Fact>
            <Fact label={t('exit.case.contract')}>{summary?.contract_type ? t(`exit.contract.${summary.contract_type}`) : null}</Fact>
            <Fact label={t('exit.case.contractEnd')}>{day(summary?.contract_end_date)}</Fact>
          </FactCard>
          {c.resignation_submitted_on ? (
            <FactCard level={3} title={t('exit.case.resignation')}>
              <Fact label={label('resignation_submitted_on')}>{day(c.resignation_submitted_on)}</Fact>
              <Fact label={t('exit.case.acceptedOn')}>{day(c.resignation_accepted_on)}</Fact>
              {c.resignation_accepted_on || c.status !== 'DRAFT' ? null : <Fact label={t('exit.case.deemedOn')}>{day(c.deemed_accepted_on)}</Fact>}
              {c.resignation_accepted_on || c.status !== 'DRAFT' ? null : <Fact label={t('exit.case.withdrawUntil')}>{day(c.withdrawal_open_until)}</Fact>}
              <Fact label={label('deferred_until')}>{day(c.deferred_until)}</Fact>
              <Fact label={label('deferral_reason')}>{c.deferral_reason}</Fact>
              <Fact label={t('exit.case.ownReason')}>{resignation ? t(`exit.requests.reason.${resignation.reason_code}`) : null}</Fact>
              <Fact label={t('exit.case.ownWords')}>{resignation?.reason_note}</Fact>
              {request.state.status === 'failed' ? <Fact label={t('exit.case.ownReason')}>{t('exit.case.ownReasonFailed')}</Fact> : null}
            </FactCard>
          ) : null}
        </Part>
      </div>
      {history ? <CaseHistory exitCase={c} onClose={() => setHistory(false)} /> : null}
      {dialog === 'confirm' ? <ConfirmDialog {...shown} onClose={close} onDone={(now) => finish(now, 'exit.confirm.done', 'success')} onMoved={(now, maybeMine) => finish(now, maybeMine ? 'exit.case.movedMaybe' : 'exit.confirm.changed', 'warning')} /> : null}
      {dialog === 'close' && closes ? <CloseDialog {...shown} why={closes} onClose={close} onDone={(now) => finish(now, 'exit.close.done', 'success')} onMoved={(now, maybeMine) => finish(now, maybeMine ? 'exit.case.movedMaybe' : 'exit.close.changed', 'warning')} /> : null}
      {dialog === 'cancel' ? <CancelDialog {...shown} onClose={close} onDone={(now) => finish(now, 'exit.cancel.done', 'success')} onMoved={(now, maybeMine) => finish(now, maybeMine ? 'exit.case.movedMaybe' : 'exit.cancel.changed', 'warning')} /> : null}
    </>
  );
}

/** Without a title the cards stand alone. */
function Part({ title, text, children }: { title?: string; text: string; children: ReactNode }) {
  return (
    <section className="flex flex-col gap-4 [&>section]:mt-0">
      {title ? (
        <div className="mt-4">
          <h2 className="text-lg font-semibold">{title}</h2>
          <p className="text-sm text-muted-foreground">{text}</p>
        </div>
      ) : null}
      {children}
    </section>
  );
}

/** What the settlement comes to. Its own page explains every amount. */
function SettlementCard({ exitCase: c, level, state, onRetry }: { exitCase: ExitCase; level: 2 | 3; state: LoadState<Settlement | null>; onRetry: () => void }) {
  const { t } = useEosTranslation();
  const title = t('exit.case.settlement');
  if (!c.settlement_id) return c.status === 'DRAFT' ? <FactCard level={level} title={title} note={<p className="text-sm text-muted-foreground">{t('exit.case.settlementLater')}</p>} /> : null;
  const s = state.status === 'ready' ? state.data : null;
  const money = (amount: number | null | undefined, negative = false) => (amount ? <Money halalas={amount} unit negative={negative} /> : null);
  const sum = (key: string) => t(`exit.case.sum.${key}`);
  return (
    <FactCard
      level={level}
      title={title}
      action={
        <Link href={EOS_PATHS.settlement(c.settlement_id)} className="inline-flex items-center text-sm text-primary underline-offset-4 hover:underline max-md:min-h-11">
          {t('exit.case.openSettlement')}
        </Link>
      }
      note={
        state.status === 'loading' ? (
          <LoadingState lines={2} />
        ) : state.status === 'failed' ? (
          <InlineMessage tone="warning" className="flex flex-wrap items-center gap-3">
            <p>{t('exit.case.settlementFailed')}</p>
            <Button type="button" variant="outline" size="sm" onClick={onRetry}>
              {t('exit.list.retry')}
            </Button>
          </InlineMessage>
        ) : undefined
      }
    >
      <Fact label={t('exit.list.col.status')}>
        <span className="flex flex-wrap gap-2">
          {c.settlement_status ? <SettlementStatusBadge status={c.settlement_status} /> : null}
          {s ? <PaymentBadge settlement={s} /> : null}
        </span>
      </Fact>
      {s ? (
        <>
          <Fact label={sum('award')}>
            <Money halalas={s.award_amount} unit />
          </Fact>
          <Fact label={sum('leave')}>{money(s.leave_encashment)}</Fact>
          <Fact label={sum('notice')}>{money(s.notice_pay)}</Fact>
          <Fact label={sum('compensation')}>{money(s.compensation)}</Fact>
          <Fact label={sum('loans')}>{money(s.loan_deduction, true)}</Fact>
          <Fact label={sum('custody')}>{money(s.custody_deduction, true)}</Fact>
          <Fact label={sum('noticeOwed')}>{money(s.notice_owed, true)}</Fact>
          <Fact label={sum('net')}>
            <Money halalas={s.net_amount} unit />
          </Fact>
        </>
      ) : null}
    </FactCard>
  );
}
