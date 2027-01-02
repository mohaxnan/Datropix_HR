import { type FormEvent, useEffect, useRef, useState } from 'react';
import { Link } from '@/app/router';
import { PageHeader } from '@/components/common/PageHeader';
import { ApiFailureState, DeniedState, EmptyState, LoadingState, SaveFailureMessage } from '@/components/states';
import { Button } from '@/components/ui/button';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { useApiLoad } from '@/lib/apiResult';
import { useTodayCivilDate } from '@/lib/date';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { useLeaveGuard } from '@/modules/people/drafts/useLeaveGuard';
import { useEmployeeDirectory, useMyEmployee, usePersonName } from '@/modules/time/timeUi';
import { EOS_PATHS } from '../paths';
import { useEosTranslation } from '../useEosTranslation';
import { exitApi } from './exitApi';
import { DetailFields, TypeFields } from './ExitFields';
import { type ExitCase, type ExitErrors, type ExitValues, changed, detailErrors, hasCode, isOpen, isSameCase, serverErrors, toInput, toPatch, typeErrors, valuesOf } from './exitModel';
import { LeaveDialog } from './LeaveDialog';
import { useCaseAction } from './useCaseAction';

/** `/eos/exits/<id>/edit`: what an open case says. Only what changed is sent, with the version that was read. */
export function EditExitCasePage({ id }: { id: string }) {
  const { t } = useEosTranslation();
  const client = useApiClient();
  const { can } = usePermissions();
  const may = can(PERMISSION.eosExitRead) && can(PERMISSION.eosExitManage);
  const me = useMyEmployee();
  const load = useApiLoad(() => exitApi.get(client, id), [client, id]);
  if (!may) return <DeniedState description={t('exit.form.denied')} />;
  if (load.state.status === 'loading' || me.state.status === 'loading') return <LoadingState lines={8} />;
  if (load.state.status === 'failed') return <ApiFailureState failure={load.state.failure} onRetry={load.reload} />;
  const c = load.state.data;
  const mine = me.state.status === 'ready' ? me.state.data.employee_id : null;
  if (mine === c.employee_id) return <DeniedState title={t('exit.form.ownTitle')} description={t('exit.form.own')} />;
  if (!isOpen(c.status)) {
    return (
      <EmptyState
        title={t('exit.edit.closedTitle')}
        description={t('exit.edit.closed')}
        action={
          <Button asChild variant="outline">
            <Link href={EOS_PATHS.exitCase(id)}>{t('exit.edit.back')}</Link>
          </Button>
        }
      />
    );
  }
  return <EditForm exitCase={c} mine={mine} />;
}

const LOCKED = ['SETTLEMENT_PENDING', 'SETTLEMENT_CONFIRMED', 'SELF_EXIT_CASE'];

function EditForm({ exitCase: c, mine }: { exitCase: ExitCase; mine: string | null }) {
  const { t } = useEosTranslation();
  const client = useApiClient();
  const today = useTodayCivilDate();
  const directory = useEmployeeDirectory({ activeOnly: true });
  const person = usePersonName(c.employee_id, false);
  const takeover = usePersonName(c.takeover_employee_id ?? c.employee_id, false);
  const name = person.name || t('common.unknownEmployee');
  const [values, setValues] = useState<ExitValues>(() => valuesOf(c));
  const [errors, setErrors] = useState<ExitErrors>({});
  const [refused, setRefused] = useState<string | null>(null);
  const [moved, setMoved] = useState<'moved' | 'movedMaybe' | null>(null);
  const [tried, setTried] = useState(0);
  const formRef = useRef<HTMLFormElement>(null);
  const page = EOS_PATHS.exitCase(c.id);
  const patch = toPatch(c, values);
  const reason = values.legal_reason;
  const guard = useLeaveGuard(patch !== null || !reason, page);
  const { saving, failure, doubt, run } = useCaseAction(c, { onDone: () => guard.goTo(`${page}?saved=1`, { replace: true }), onMoved: (_, maybeMine) => setMoved(maybeMine ? 'movedMaybe' : 'moved') });

  useEffect(() => {
    if (tried > 0) formRef.current?.querySelector<HTMLElement>('[aria-invalid="true"]')?.focus();
  }, [tried]);

  function change(next: Partial<ExitValues>) {
    setValues((now) => changed(now, next));
    setErrors((now) => Object.fromEntries(Object.entries(now).filter(([key]) => !(key in next))));
    setRefused(null);
  }
  function refuse(wrong: ExitErrors) {
    setErrors(wrong);
    setTried((count) => count + 1);
  }

  async function submit(event: FormEvent) {
    event.preventDefault();
    if (saving || moved) return;
    const wrong = { ...typeErrors(values), ...detailErrors(values, today, directory.byId.get(c.employee_id)?.hire_date ?? null) };
    if (Object.keys(wrong).length > 0) return refuse(wrong);
    setErrors({});
    setRefused(null);
    const input = toInput(values);
    if (!patch || !input) return guard.goTo(page);
    await run(
      () => exitApi.update(client, c.id, patch),
      (now) => isSameCase(now, input) && (now.internal_reason ?? null) === (input.internal_reason ?? null),
      (said) => {
        const fields = serverErrors(said);
        if (Object.keys(fields).length > 0) refuse(fields);
        else {
          const why = LOCKED.find((code) => hasCode(said, code));
          if (!why) return false;
          setRefused(`exit.edit.refused.${why}`);
        }
        return true;
      },
    );
  }

  return (
    <>
      <PageHeader title={t('exit.edit.title', { name })} subtitle={t(c.status === 'IN_PROGRESS' ? 'exit.edit.subtitleConfirmed' : 'exit.edit.subtitle')} />
      <form ref={formRef} noValidate onSubmit={(event) => void submit(event)} className="mx-auto flex max-w-160 flex-col gap-6">
        <TypeFields values={values} errors={errors} onChange={change} />
        {reason ? <DetailFields values={values} errors={errors} onChange={change} directory={directory} reason={reason} mine={mine} takeover={takeover.name} /> : null}
        {failure ? <SaveFailureMessage failure={failure} denied={t('exit.form.denied')} /> : null}
        {doubt ? (
          <InlineMessage tone="warning" role="alert">
            {t(`exit.edit.${doubt}`)}
          </InlineMessage>
        ) : null}
        {refused ? (
          <InlineMessage tone="danger" role="alert">
            {t(refused)}
          </InlineMessage>
        ) : null}
        {moved ? (
          <InlineMessage tone="danger" role="alert">
            {t(`exit.edit.${moved}`)}
          </InlineMessage>
        ) : null}
        <div className="flex flex-wrap items-center gap-2 border-t border-border pt-4">
          <Button type="submit" className="max-md:h-11" aria-disabled={saving || undefined} aria-busy={saving || undefined} disabled={moved !== null}>
            {t(saving ? 'exit.form.saving' : 'exit.edit.save')}
          </Button>
          <Button asChild variant="outline" className="max-md:h-11">
            <Link href={page}>{t('exit.edit.back')}</Link>
          </Button>
        </div>
      </form>
      <LeaveDialog guard={guard} />
    </>
  );
}
