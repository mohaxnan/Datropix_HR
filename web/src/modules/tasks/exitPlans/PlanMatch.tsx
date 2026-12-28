import { useId, useState } from 'react';
import { Button } from '@/components/ui/button';
import { Field, Select } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi } from '@/lib/apiResult';
import { usePick } from '@/modules/approvals/approvalsUi';
import { useTasksTranslation } from '../useTasksTranslation';
import { type ExitPlanMatch, exitPlansApi } from './planModel';
import type { PlanLookups } from './usePlanLookups';

type Answer = { employeeId: string } & ({ status: 'loading' } | { status: 'ready'; data: ExitPlanMatch } | { status: 'failed'; failure: ApiFailure });

/**
 * «Which plan would this employee's exit get today?» — the server's own answer (`GET /v1/exit-plan-match`),
 * never worked out here: it reads group members and roles the screen may not see. Only published plans count.
 */
export function PlanMatch({ lookups, preset }: { lookups: PlanLookups; preset: string | null }) {
  const { t } = useTasksTranslation();
  const client = useApiClient();
  const pick = usePick();
  const headingId = useId();
  const [employeeId, setEmployeeId] = useState(preset ?? '');
  const [answer, setAnswer] = useState<Answer | null>(null);
  const people = lookups.employees;
  const nameOf = (id: string) => people?.find((person) => person.id === id)?.plain ?? t('plan.form.person_unnamed');

  async function ask() {
    if (!employeeId) return;
    setAnswer({ employeeId, status: 'loading' });
    const outcome = await callApi(() => exitPlansApi.match(client, employeeId));
    setAnswer(outcome.ok ? { employeeId, status: 'ready', data: outcome.data } : { employeeId, status: 'failed', failure: outcome.failure });
  }

  // An answer about another employee than the one chosen now is not shown.
  const shown = answer && answer.employeeId === employeeId ? answer : null;
  const plan = shown?.status === 'ready' ? shown.data.plan : null;
  return (
    <section aria-labelledby={headingId} className="flex flex-col gap-3 rounded-card border border-border p-4">
      <div>
        <h2 id={headingId} className="text-sm font-semibold">
          {t('plan.match.title')}
        </h2>
        <p className="text-sm text-muted-foreground">{t('plan.match.text')}</p>
      </div>
      <div className="flex flex-wrap items-end gap-2">
        <Field className="min-w-0 flex-1 sm:max-w-sm" label={t('plan.match.employee')}>
          {(control) => (
            <Select {...control} name="match_employee" value={employeeId} disabled={people === undefined} onChange={(event) => setEmployeeId(event.target.value)}>
              <option value="">{t(people === undefined ? 'rule.names_loading' : 'plan.form.pick_person')}</option>
              {(people ?? []).map((person) => (
                <option key={person.id} value={person.id}>
                  {person.name}
                </option>
              ))}
              {employeeId && people && !people.some((person) => person.id === employeeId) ? <option value={employeeId}>{t('plan.form.person_unnamed')}</option> : null}
            </Select>
          )}
        </Field>
        <Button type="button" variant="outline" disabled={!employeeId || shown?.status === 'loading'} onClick={() => void ask()}>
          {t('plan.match.ask')}
        </Button>
      </div>
      {people === null ? <p className="text-sm text-muted-foreground">{t('plan.form.people_failed')}</p> : null}
      {lookups.employeesTruncated ? <p className="text-xs text-muted-foreground">{t('plan.form.people_truncated')}</p> : null}
      <div role="status" aria-live="polite" className="flex flex-col gap-1 text-sm empty:hidden">
        {shown?.status === 'loading' ? <p className="text-muted-foreground">{t('plan.match.loading')}</p> : null}
        {shown?.status === 'failed' ? (
          <p className="text-danger-fg">
            {t(shown.failure.kind === 'denied' ? 'plan.match.denied' : shown.failure.code === 'NOT_FOUND' ? 'plan.match.not_found' : 'plan.match.failed')}
          </p>
        ) : null}
        {shown?.status === 'ready' && plan ? (
          <>
            <p className="font-medium">{t('plan.match.gets', { employee: nameOf(shown.employeeId), plan: pick(plan.name_ar, plan.name_en) })}</p>
            <p>{t(`plan.match.by.${shown.data.matched_by ?? 'DEFAULT'}`)}</p>
            {shown.data.other_matches > 0 ? <p className="text-muted-foreground">{t('plan.match.others', { n: shown.data.other_matches })}</p> : null}
          </>
        ) : null}
        {shown?.status === 'ready' && !plan ? <p className="font-medium">{t('plan.match.none', { employee: nameOf(shown.employeeId) })}</p> : null}
      </div>
    </section>
  );
}
