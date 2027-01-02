import { CircleCheckIcon, FileXIcon } from 'lucide-react';
import { useState } from 'react';
import { Link, useLocationSearch } from '@/app/router';
import { PageHeader } from '@/components/common/PageHeader';
import { ApiFailureState, DeniedState, EmptyState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi, isUnsure, useApiLoad } from '@/lib/apiResult';
import { useDateFormatters } from '@/lib/date';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { FormDialog, Notice } from '@/modules/approvals/approvalsUi';
import { PEOPLE_PATHS } from '@/modules/people/paths';
import { ExitCasePlan } from '@/modules/tasks/exitPlans/ExitCasePlan';
import { useMyEmployee, usePersonName } from '@/modules/time/timeUi';
import { SettlementStatusBadge } from '../eosUi';
import { EOS_PATHS } from '../paths';
import { useEosTranslation } from '../useEosTranslation';
import { exitApi } from './exitApi';
import { type ExitCase, MISSING_TO_CONFIRM, confirmRefusal, hasCode, isOpen } from './exitModel';
import { ExitStatusBadge, Fact, FactCard } from './exitUi';

/** `/eos/exits/<id>`: one exit case: why, when, the notice, what follows, and confirming a draft. */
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

function CaseView({ exitCase: c, onChange, onReload }: { exitCase: ExitCase; onChange: (now: ExitCase) => void; onReload: () => void }) {
  const { t } = useEosTranslation();
  const dates = useDateFormatters();
  const { can } = usePermissions();
  const me = useMyEmployee();
  const isNew = new URLSearchParams(useLocationSearch()).get('new') === '1';
  const [said, setSaid] = useState<{ text: string; tone: 'success' | 'warning' } | null>(isNew && c.status === 'DRAFT' ? { text: t('exit.case.saved'), tone: 'success' } : null);
  const [confirming, setConfirming] = useState(false);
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
  const days = (count: number) => t('exit.days', { count });

  return (
    <>
      <Link href={PEOPLE_PATHS.employee(c.employee_id)} className="mb-4 inline-block text-sm text-primary underline-offset-4 hover:underline">
        {t('exit.form.backToFile')}
      </Link>
      <PageHeader
        title={t('exit.case.title', { name })}
        subtitle={<ExitStatusBadge status={c.status} />}
        actions={
          mayConfirm ? (
            <Button
              type="button"
              className="max-md:h-11"
              disabled={missing.length > 0}
              onClick={() => {
                setSaid(null);
                setConfirming(true);
              }}
            >
              <CircleCheckIcon aria-hidden="true" />
              {t('exit.confirm.open')}
            </Button>
          ) : undefined
        }
      />
      {said ? <Notice text={said.text} tone={said.tone} /> : null}
      <div className="flex flex-col gap-4">
        {handles && own && open ? <InlineMessage tone="info">{t('exit.form.own')}</InlineMessage> : null}
        {c.status === 'DRAFT' ? <InlineMessage tone="info">{t('exit.case.draft')}</InlineMessage> : null}
        {c.status === 'IN_PROGRESS' ? <InlineMessage tone="info">{t('exit.case.inProgress')}</InlineMessage> : null}
        {c.status === 'CANCELLED' ? (
          <InlineMessage tone="warning">
            <p>{t('exit.case.cancelled')}</p>
            {c.cancel_reason ? <p>{t(`exit.cancelReason.${c.cancel_reason}`)}</p> : null}
            {c.cancel_note ? <p>{c.cancel_note}</p> : null}
          </InlineMessage>
        ) : null}
        {open && c.warnings.length > 0 ? (
          <section aria-labelledby="exit-warnings" className="rounded-card border border-warning-border bg-warning-bg p-4 text-sm text-warning-fg">
            <h2 id="exit-warnings" className="mb-2 text-base font-semibold">
              {t('exit.case.warnings')}
            </h2>
            <ul className="flex list-disc flex-col gap-1 ps-5">
              {c.warnings.map((code) => (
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
      {confirming ? (
        <ConfirmDialog
          exitCase={c}
          name={name}
          onClose={(unsure) => {
            setConfirming(false);
            if (unsure) onReload();
          }}
          onDone={(now) => {
            setConfirming(false);
            onChange(now);
            setSaid({ text: t('exit.confirm.done'), tone: 'success' });
          }}
          onMoved={(now) => {
            setConfirming(false);
            onChange(now);
            setSaid({ text: t('exit.confirm.changed'), tone: 'warning' });
          }}
        />
      ) : null}
    </>
  );
}

/** DRAFT → IN_PROGRESS. The version goes with it, so a second try never confirms anything twice. */
function ConfirmDialog({ exitCase: c, name, onClose, onDone, onMoved }: { exitCase: ExitCase; name: string; onClose: (unsure: boolean) => void; onDone: (now: ExitCase) => void; /** Somebody changed it meanwhile. */ onMoved: (now: ExitCase) => void }) {
  const { t } = useEosTranslation();
  const client = useApiClient();
  const dates = useDateFormatters();
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const [refused, setRefused] = useState<string | null>(null);
  const [doubt, setDoubt] = useState<'unknown' | 'notSaved' | null>(null);

  async function submit() {
    setSaving(true);
    setFailure(null);
    setRefused(null);
    const outcome = await callApi(() => exitApi.confirm(client, c.id, c.version));
    if (outcome.ok) {
      onDone(outcome.data);
      return false;
    }
    const lost = isUnsure(outcome.failure);
    const moved = ['STALE_VERSION', 'NOT_DRAFT', 'NOT_OPEN'].some((code) => hasCode(outcome.failure, code));
    if (lost || moved) {
      const now = await callApi(() => exitApi.get(client, c.id));
      setSaving(false);
      if (!now.ok) setDoubt('unknown');
      // One version further and under way: this confirmation arrived. Anything else is somebody's change.
      else if ((lost || doubt !== null) && now.data.status === 'IN_PROGRESS' && now.data.version === c.version + 1) onDone(now.data);
      else if (now.data.version === c.version) setDoubt('notSaved');
      else onMoved(now.data);
      return false;
    }
    setSaving(false);
    setDoubt(null);
    const why = confirmRefusal(outcome.failure);
    if (why) setRefused(`exit.confirm.refused.${why}`);
    else if (outcome.failure.code === 'VALIDATION_FAILED') setRefused('exit.confirm.refused.incomplete');
    else setFailure(outcome.failure);
    return false;
  }

  return (
    <FormDialog
      title={t('exit.confirm.title', { name })}
      description={t('exit.confirm.text', { date: dates.civil(c.last_working_day) })}
      saving={saving}
      failure={failure}
      denied={t('exit.form.denied')}
      hasErrors={false}
      onClose={() => onClose(doubt !== null)}
      onSubmit={submit}
      submitLabel={t('exit.confirm.submit')}
    >
      <ul className="flex list-disc flex-col gap-1.5 ps-5 text-sm">
        {(['settlement', 'plan', 'loans', ...(c.resignation_submitted_on ? (['accept'] as const) : [])] as const).map((key) => (
          <li key={key}>{t(`exit.confirm.does.${key}`)}</li>
        ))}
      </ul>
      <InlineMessage tone="warning">{t('exit.confirm.doesNot')}</InlineMessage>
      {doubt ? (
        <InlineMessage tone="warning" role="alert">
          {t(`exit.confirm.${doubt}`)}
        </InlineMessage>
      ) : null}
      {refused ? (
        <InlineMessage tone="danger" role="alert">
          {t(refused)}
        </InlineMessage>
      ) : null}
    </FormDialog>
  );
}
