import { CircleCheckIcon, CircleXIcon, FileXIcon, PencilIcon } from 'lucide-react';
import { useState } from 'react';
import { Link, useLocationSearch } from '@/app/router';
import { PageHeader } from '@/components/common/PageHeader';
import { ApiFailureState, DeniedState, EmptyState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ClientResult, useApiLoad } from '@/lib/apiResult';
import { useDateFormatters, useTodayCivilDate } from '@/lib/date';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { Notice } from '@/modules/approvals/approvalsUi';
import { PEOPLE_PATHS } from '@/modules/people/paths';
import { peopleApi } from '@/modules/people/peopleApi';
import { ExitCasePlan } from '@/modules/tasks/exitPlans/ExitCasePlan';
import { useMyEmployee, usePersonName } from '@/modules/time/timeUi';
import { eosApi } from '../eosApi';
import { SettlementStatusBadge } from '../eosUi';
import { EOS_PATHS } from '../paths';
import { useEosTranslation } from '../useEosTranslation';
import { CancelDialog, ConfirmDialog } from './CaseDialogs';
import { CaseHistory, CaseSteps } from './CaseParts';
import { exitApi } from './exitApi';
import { type ExitCase, MISSING_TO_CONFIRM, cancelBlock, dueState, isOpen } from './exitModel';
import { ExitStatusBadge, Fact, FactCard } from './exitUi';

/** `/eos/exits/<id>`: one exit case: why, when, the notice, what follows, its history, and confirming, changing or cancelling it. */
export function ExitCasePage({ id }: { id: string }) {
  const { t } = useEosTranslation();
  const client = useApiClient();
  const mayRead = usePermissions().can(PERMISSION.eosExitRead);
  const load = useApiLoad(() => exitApi.get(client, id), [client, id]);
  if (!mayRead) return <DeniedState />;
  if (load.state.status === 'loading') return <LoadingState lines={8} />;
  if (load.state.status === 'failed') {
    return load.state.failure.code === 'NOT_FOUND' ? <EmptyState icon={FileXIcon} title={t('exit.case.notFoundTitle')} description={t('exit.case.notFound')} /> : <ApiFailureState failure={load.state.failure} onRetry={load.reload} />;
  }
  return <CaseView exitCase={load.state.data} onChange={load.setData} onReload={load.reload} />;
}

const NOTHING: ClientResult<null> = { data: null, response: new Response() };

function CaseView({ exitCase: c, onChange, onReload }: { exitCase: ExitCase; onChange: (now: ExitCase) => void; onReload: () => void }) {
  const { t } = useEosTranslation();
  const dates = useDateFormatters();
  const { can } = usePermissions();
  const me = useMyEmployee();
  const client = useApiClient();
  const today = useTodayCivilDate();
  const asked = new URLSearchParams(useLocationSearch());
  const first = asked.get('new') === '1' && c.status === 'DRAFT' ? 'exit.case.saved' : asked.get('saved') === '1' ? 'exit.edit.done' : null;
  const [said, setSaid] = useState<{ text: string; tone: 'success' | 'warning' } | null>(first ? { text: t(first), tone: 'success' } : null);
  const [dialog, setDialog] = useState<'confirm' | 'cancel' | null>(null);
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
  const locked = c.settlement_status === 'PENDING_APPROVAL' || c.settlement_status === 'CONFIRMED';
  const settled = can(PERMISSION.eosRead) ? c.settlement_id : null;
  const settlement = useApiLoad(() => (settled ? eosApi.get(client, settled) : Promise.resolve(NOTHING)), [client, settled, c.version]);
  const paid = settlement.state.status === 'ready' && settlement.state.data ? !!settlement.state.data.payment : undefined;
  const file = useApiLoad(() => peopleApi.getEmployee(client, c.employee_id), [client, c.employee_id]);
  const requestId = c.resignation_request_id ?? null;
  const request = useApiLoad(() => (requestId ? exitApi.resignation(client, requestId) : Promise.resolve(NOTHING)), [client, requestId]);
  const resignation = request.state.status === 'ready' ? request.state.data : null;
  // Overdue is what the server says of the day alone: with the payment recorded there is nothing to note.
  const warnings = c.warnings.filter((code) => code !== 'PAYMENT_OVERDUE' || (settlement.state.status !== 'loading' && dueState(c, paid) !== null));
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
  const start = (which: 'confirm' | 'cancel') => {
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
          mayChange ? (
            <>
              {mayConfirm ? (
                <Button type="button" className="max-md:h-11" disabled={missing.length > 0} onClick={() => start('confirm')}>
                  <CircleCheckIcon aria-hidden="true" />
                  {t('exit.confirm.open')}
                </Button>
              ) : null}
              {locked ? null : (
                <Button asChild variant="outline" className="max-md:h-11">
                  <Link href={EOS_PATHS.editExitCase(c.id)}>
                    <PencilIcon aria-hidden="true" />
                    {t('exit.edit.open')}
                  </Link>
                </Button>
              )}
              {blocked ? null : (
                <Button type="button" variant="outline" className="max-md:h-11" onClick={() => start('cancel')}>
                  <CircleXIcon aria-hidden="true" />
                  {t('exit.cancel.open')}
                </Button>
              )}
            </>
          ) : undefined
        }
      />
      {said ? <Notice text={said.text} tone={said.tone} /> : null}
      <div className="flex flex-col gap-4">
        {c.status === 'CANCELLED' ? null : (
          <CaseSteps
            steps={[
              { key: 'opened', done: true },
              { key: 'confirmed', done: c.status !== 'DRAFT' },
              { key: 'settlement', done: c.settlement_status === 'CONFIRMED' },
              { key: 'payment', done: settled ? paid : can(PERMISSION.eosRead) ? false : undefined },
              { key: 'fileClosed', done: file.state.status === 'ready' ? file.state.data.status !== 'ACTIVE' : undefined },
            ]}
          />
        )}
        {handles && own && open ? <InlineMessage tone="info">{t('exit.form.own')}</InlineMessage> : null}
        {c.status === 'DRAFT' ? <InlineMessage tone="info">{t('exit.case.draft')}</InlineMessage> : null}
        {c.status === 'IN_PROGRESS' && !(file.state.status === 'ready' && file.state.data.status !== 'ACTIVE') ? <InlineMessage tone="info">{t('exit.case.inProgress')}</InlineMessage> : null}
        {blocked ? <InlineMessage tone="info">{t(`exit.cancel.blocked.${blocked}`)}</InlineMessage> : null}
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
                <li key={code}>{t(`exit.warning.${code}`, { defaultValue: code, date: dates.civil(c.due_by) })}</li>
              ))}
            </ul>
          </section>
        ) : null}

        <FactCard title={t('exit.case.reason')}>
          <Fact label={label('initiated_by')}>{t(`exit.by.${c.initiated_by}`)}</Fact>
          <Fact label={label('legal_reason')}>
            {t(`exit.reason.${c.legal_reason}`)}
            <span className="block font-normal text-muted-foreground">{t(`exit.articles.${c.legal_reason}`)}</span>
          </Fact>
          <Fact label={label('art87_case')}>{c.art87_case ? t(`exit.art87.${c.art87_case}`) : null}</Fact>
          <Fact label={label('art87_date')}>{day(c.art87_date)}</Fact>
          <Fact label={label('objection_heard_on')}>{day(c.objection_heard_on)}</Fact>
          <Fact label={label('consent_on')}>{day(c.consent_on)}</Fact>
          <Fact label={label('internal_reason')}>{c.internal_reason}</Fact>
        </FactCard>

        {c.resignation_submitted_on ? (
          <FactCard title={t('exit.case.resignation')}>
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

        <FactCard title={t('exit.form.days')}>
          <Fact label={label('notice_date')}>{day(c.notice_date)}</Fact>
          <Fact label={label('last_working_day')}>{day(c.last_working_day)}</Fact>
          <Fact label={t('exit.case.dueBy')}>{c.status === 'CANCELLED' ? null : day(c.due_by)}</Fact>
          <Fact label={t('exit.case.given')}>{days(c.notice_given_days)}</Fact>
          <Fact label={t('exit.case.required')}>{c.notice_owed_by ? days(c.notice_required_days) : t('exit.case.noNotice')}</Fact>
          {c.notice_owed_by && c.notice_shortfall_days > 0 ? (
            <Fact label={t('exit.case.shortfall')}>
              {days(c.notice_shortfall_days)}
              <span className="block font-normal text-muted-foreground">{t(`exit.case.owedBy.${c.notice_owed_by}`)}</span>
            </Fact>
          ) : null}
        </FactCard>

        <FactCard title={t('exit.form.company')}>
          <Fact label={label('access_ends')}>{t(`exit.access.${c.access_ends}`)}</Fact>
          <Fact label={label('takeover_employee_id')}>{c.takeover_employee_id ? takeover.name || t('common.unknownEmployee') : t('exit.form.takeoverNone')}</Fact>
          <Fact label={label('rehire_eligible')}>{t(`exit.rehire.${c.rehire_eligible === null ? 'unsaid' : c.rehire_eligible ? 'yes' : 'no'}`)}</Fact>
        </FactCard>

        {c.settlement_id && can(PERMISSION.eosRead) ? (
          <section className="flex flex-wrap items-center gap-3 rounded-card border border-border bg-card p-4 text-sm">
            <h2 className="text-base font-semibold">{t('exit.case.settlement')}</h2>
            {c.settlement_status ? <SettlementStatusBadge status={c.settlement_status} /> : null}
            <Link href={EOS_PATHS.settlement(c.settlement_id)} className="inline-flex min-h-11 items-center text-primary underline-offset-4 hover:underline">
              {t('exit.case.openSettlement')}
            </Link>
          </section>
        ) : null}
      </div>
      {c.settlement_id ? <ExitCasePlan key={c.version} settlementId={c.settlement_id} employeeId={c.employee_id} /> : null}
      <div className="mt-4">
        <CaseHistory exitCase={c} />
      </div>
      {dialog === 'confirm' ? <ConfirmDialog {...shown} onClose={close} onDone={(now) => finish(now, 'exit.confirm.done', 'success')} onMoved={(now) => finish(now, 'exit.confirm.changed', 'warning')} /> : null}
      {dialog === 'cancel' ? <CancelDialog {...shown} onClose={close} onDone={(now) => finish(now, 'exit.cancel.done', 'success')} onMoved={(now) => finish(now, 'exit.cancel.changed', 'warning')} /> : null}
    </>
  );
}
